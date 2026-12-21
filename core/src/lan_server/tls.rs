use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error as RustlsError, ServerConfig, SignatureScheme};
use sha2::{Digest, Sha256};

const CERT_FILENAME: &str = "cert.der";
const KEY_FILENAME: &str = "key.pk8";
const MAX_CACHED_CLIENTS: usize = 16;

pub(crate) struct LoadedTlsIdentity {
    pub(crate) server_config: Arc<ServerConfig>,
    pub(crate) fingerprint_hex: String,
}

pub(crate) fn load_or_create_identity(config_path: &Path) -> Result<LoadedTlsIdentity, String> {
    let dir = config_path.with_file_name("lan_tls");
    let cert_path = dir.join(CERT_FILENAME);
    let key_path = dir.join(KEY_FILENAME);

    let (cert_der, key_pk8) = if cert_path.is_file() && key_path.is_file() {
        let cert = std::fs::read(&cert_path)
            .map_err(|e| format!("Failed to read LAN TLS certificate: {e}"))?;
        let key = std::fs::read(&key_path)
            .map_err(|e| format!("Failed to read LAN TLS private key: {e}"))?;
        if build_server_config(&cert, &key).is_ok() {
            (cert, key)
        } else {
            generate_and_store(&dir, &cert_path, &key_path)?
        }
    } else {
        generate_and_store(&dir, &cert_path, &key_path)?
    };

    let server_config = build_server_config(&cert_der, &key_pk8)?;
    let fingerprint_hex = cert_sha256_hex(&cert_der);
    Ok(LoadedTlsIdentity {
        server_config,
        fingerprint_hex,
    })
}

fn generate_and_store(
    dir: &Path,
    cert_path: &Path,
    key_path: &Path,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (cert_der, key_pk8) = generate_self_signed_cert()?;
    create_private_dir(dir)?;
    write_private_file(cert_path, &cert_der)?;
    write_private_file(key_path, &key_pk8)?;
    Ok((cert_der, key_pk8))
}

fn create_private_dir(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| format!("Failed to create LAN TLS directory: {e}"))
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir).map_err(|e| format!("Failed to create LAN TLS directory: {e}"))
    }
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("Failed to write LAN TLS file: {e}"))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write LAN TLS file: {e}"))
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes).map_err(|e| format!("Failed to write LAN TLS file: {e}"))
    }
}

fn build_server_config(cert_der: &[u8], key_pk8: &[u8]) -> Result<Arc<ServerConfig>, String> {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("Invalid TLS protocol versions: {e}"))?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert_der.to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_pk8.to_vec())),
        )
        .map_err(|e| format!("Invalid LAN TLS certificate or key: {e}"))?;
    Ok(Arc::new(config))
}

pub(crate) fn cert_sha256_hex(cert_der: &[u8]) -> String {
    crate::hex_lower(Sha256::digest(cert_der))
}

pub(crate) fn normalize_fingerprint(input: &str) -> Result<String, String> {
    let normalized: String = input
        .chars()
        .filter(|c| !matches!(c, ':' | ' ' | '\t' | '\n' | '\r' | '-'))
        .collect::<String>()
        .to_ascii_lowercase();
    if normalized.len() != 64 || !normalized.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("TLS certificate SHA-256 fingerprint must be 64 hex characters".into());
    }
    Ok(normalized)
}

fn parse_fingerprint(input: &str) -> Result<[u8; 32], String> {
    let hex = normalize_fingerprint(input)?;
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| "Invalid TLS certificate fingerprint hex".to_string())?;
    }
    Ok(out)
}

/// Pure-Rust ECDSA P-256 self-signed X.509 v3 DER certificate builder using `ring`.
pub(crate) fn generate_self_signed_cert() -> Result<(Vec<u8>, Vec<u8>), String> {
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng)
        .map_err(|_| "Failed to generate ECDSA P-256 keypair".to_string())?;
    let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
        .map_err(|_| "Failed to parse generated ECDSA P-256 keypair".to_string())?;

    // Serial number (random positive 128-bit integer).
    let mut serial = [0u8; 16];
    ring::rand::SecureRandom::fill(&rng, &mut serial)
        .map_err(|_| "Failed to generate certificate serial".to_string())?;
    serial[0] &= 0x7f;
    if serial[0] == 0 {
        serial[0] = 0x01;
    }

    // ecdsa-with-SHA256: 1.2.840.10045.4.3.2
    let sig_alg = der_seq(&[&der_oid(&[1, 2, 840, 10045, 4, 3, 2])]);
    // CN = "VRCS LAN Server"
    let rdn = der_set(&[&der_seq(&[
        &der_oid(&[2, 5, 4, 3]),
        &der_utf8("VRCS LAN Server"),
    ])]);
    let name = der_seq(&[&rdn]);

    // Validity: 2025-01-01 to 2040-01-01 UTC (avoids clock skew issues on fresh nodes).
    let validity = der_seq(&[
        &der_utc_time("250101000000Z"),
        &der_utc_time("400101000000Z"),
    ]);

    // SubjectPublicKeyInfo: id-ecPublicKey (1.2.840.10045.2.1) + prime256v1 (1.2.840.10045.3.1.7)
    let spki = der_seq(&[
        &der_seq(&[
            &der_oid(&[1, 2, 840, 10045, 2, 1]),
            &der_oid(&[1, 2, 840, 10045, 3, 1, 7]),
        ]),
        &der_bit_string(key_pair.public_key().as_ref()),
    ]);

    // v3 [0] EXPLICIT INTEGER 2
    let version = der_tlv(0xa0, &der_int(&[2]));
    let tbs = der_seq(&[
        &version,
        &der_int(&serial),
        &sig_alg,
        &name,
        &validity,
        &name,
        &spki,
    ]);

    let sig = key_pair
        .sign(&rng, &tbs)
        .map_err(|_| "Failed to sign LAN TLS certificate".to_string())?;
    let cert_der = der_seq(&[&tbs, &sig_alg, &der_bit_string(sig.as_ref())]);
    Ok((cert_der, pkcs8.as_ref().to_vec()))
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 5);
    out.push(tag);
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xff {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xff) as u8);
    }
    out.extend_from_slice(content);
    out
}

fn der_seq(items: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_set(items: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x31, &body)
}

fn der_int(bytes: &[u8]) -> Vec<u8> {
    if bytes.first().is_some_and(|b| b & 0x80 != 0) {
        let mut body = Vec::with_capacity(bytes.len() + 1);
        body.push(0);
        body.extend_from_slice(bytes);
        der_tlv(0x02, &body)
    } else {
        der_tlv(0x02, bytes)
    }
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(0); // unused bits = 0
    body.extend_from_slice(bytes);
    der_tlv(0x03, &body)
}

fn der_utf8(s: &str) -> Vec<u8> {
    der_tlv(0x0c, s.as_bytes())
}

fn der_utc_time(s: &str) -> Vec<u8> {
    der_tlv(0x17, s.as_bytes())
}

fn der_oid(arcs: &[u32]) -> Vec<u8> {
    let mut body = Vec::new();
    body.push((arcs[0] * 40 + arcs[1]) as u8);
    for &arc in &arcs[2..] {
        if arc < 0x80 {
            body.push(arc as u8);
        } else {
            let mut stack = [0u8; 5];
            let mut i = 0;
            let mut v = arc;
            stack[i] = (v & 0x7f) as u8;
            v >>= 7;
            while v > 0 {
                i += 1;
                stack[i] = (v & 0x7f) as u8 | 0x80;
                v >>= 7;
            }
            for idx in (0..=i).rev() {
                body.push(stack[idx]);
            }
        }
    }
    der_tlv(0x06, &body)
}

#[derive(Debug)]
struct PinnedFingerprintVerifier {
    expected_sha256: [u8; 32],
    algs: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedFingerprintVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let actual: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        let diff = actual
            .iter()
            .zip(self.expected_sha256.iter())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b));
        if diff == 0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::General(
                "LAN server TLS certificate SHA-256 fingerprint mismatch".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

pub(crate) fn pinned_http_client(
    cert_sha256: &str,
    timeout: Duration,
) -> Result<reqwest::Client, String> {
    static CACHE: OnceLock<Mutex<HashMap<(String, u64), reqwest::Client>>> = OnceLock::new();
    let fp_hex = normalize_fingerprint(cert_sha256)?;
    let timeout_ms = timeout.as_millis() as u64;
    let key = (fp_hex.clone(), timeout_ms);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(client) = cache.lock().expect("lan client cache lock").get(&key) {
        return Ok(client.clone());
    }

    let expected = parse_fingerprint(&fp_hex)?;
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinnedFingerprintVerifier {
        expected_sha256: expected,
        algs: provider.signature_verification_algorithms,
    });
    let tls_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("Invalid TLS protocol versions: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();

    let client = crate::http_client_builder()
        .use_preconfigured_tls(tls_config)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(timeout)
        .build()
        .map_err(|e| format!("Failed to build pinned LAN HTTP client: {e}"))?;

    let mut guard = cache.lock().expect("lan client cache lock");
    if guard.len() >= MAX_CACHED_CLIENTS {
        guard.clear();
    }
    guard.insert(key, client.clone());
    Ok(client)
}
