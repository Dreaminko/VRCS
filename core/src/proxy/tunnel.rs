use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine as _;
use reqwest::Url;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::tungstenite::http::Request;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::resolve::{
    decoded_credentials, default_port_for_scheme, redact_proxy_url, strip_ipv6_brackets,
};
use super::resolve_proxy_for_url;

const MAX_CONNECT_RESPONSE_BYTES: usize = 16 * 1024;
const PROXY_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub(crate) enum ProxyStream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for ProxyStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ProxyStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

pub(crate) type ProxyWebSocket = WebSocketStream<MaybeTlsStream<ProxyStream>>;

/// Connects a WebSocket request directly or through the active system/environment proxy.
pub(crate) async fn connect_websocket(request: Request<()>) -> Result<ProxyWebSocket, WsError> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let target_url = Url::parse(&request.uri().to_string())
        .map_err(|error| WsError::Io(io::Error::new(io::ErrorKind::InvalidInput, error)))?;

    if let Some(proxy_url) = resolve_proxy_for_url(&target_url) {
        return connect_websocket_via_proxy(request, &target_url, &proxy_url).await;
    }

    let (target_host, target_port) = endpoint_from_url(&target_url, "WebSocket")?;
    let stream = TcpStream::connect((target_host.as_str(), target_port))
        .await
        .map_err(WsError::Io)?;
    tokio_tungstenite::client_async_tls(request, ProxyStream::Plain(stream))
        .await
        .map(|(socket, _)| socket)
}

pub(super) async fn connect_websocket_via_proxy(
    request: Request<()>,
    target_url: &Url,
    proxy_url: &Url,
) -> Result<ProxyWebSocket, WsError> {
    connect_websocket_via_proxy_with_timeout(
        request,
        target_url,
        proxy_url,
        PROXY_HANDSHAKE_TIMEOUT,
    )
    .await
}

pub(super) async fn connect_websocket_via_proxy_with_timeout(
    request: Request<()>,
    target_url: &Url,
    proxy_url: &Url,
    handshake_timeout: Duration,
) -> Result<ProxyWebSocket, WsError> {
    let (target_host, target_port) = endpoint_from_url(target_url, "WebSocket")?;

    tracing::debug!(
        proxy = %redact_proxy_url(proxy_url),
        target_host = %target_host,
        target_port,
        "Connecting WebSocket via proxy"
    );

    let tunnel = tokio::time::timeout(
        handshake_timeout,
        open_tunnel(proxy_url, &target_host, target_port),
    )
    .await
    .map_err(|_| {
        WsError::Io(io::Error::new(
            io::ErrorKind::TimedOut,
            "Proxy tunnel handshake timed out",
        ))
    })??;

    tokio_tungstenite::client_async_tls(request, tunnel)
        .await
        .map(|(socket, _)| socket)
}

async fn open_tunnel(
    proxy_url: &Url,
    target_host: &str,
    target_port: u16,
) -> Result<ProxyStream, WsError> {
    match proxy_url.scheme() {
        "http" => {
            let (proxy_host, proxy_port) = endpoint_from_url(proxy_url, "Proxy")?;
            let mut stream = TcpStream::connect((proxy_host.as_str(), proxy_port))
                .await
                .map_err(WsError::Io)?;
            perform_http_connect(&mut stream, proxy_url, target_host, target_port).await?;
            Ok(ProxyStream::Plain(stream))
        }
        "https" => {
            let (proxy_host, proxy_port) = endpoint_from_url(proxy_url, "Proxy")?;
            let tcp = TcpStream::connect((proxy_host.as_str(), proxy_port))
                .await
                .map_err(WsError::Io)?;
            let server_name = ServerName::try_from(proxy_host.clone()).map_err(|_| {
                WsError::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Invalid HTTPS proxy host",
                ))
            })?;
            let connector = TlsConnector::from(proxy_tls_config()?);
            let mut tls = connector
                .connect(server_name, tcp)
                .await
                .map_err(WsError::Io)?;
            perform_http_connect(&mut tls, proxy_url, target_host, target_port).await?;
            Ok(ProxyStream::Tls(Box::new(tls)))
        }
        "socks5" | "socks5h" | "socks" => {
            let stream = open_socks5_tunnel(proxy_url, target_host, target_port).await?;
            Ok(ProxyStream::Plain(stream))
        }
        other => Err(WsError::Io(io::Error::other(format!(
            "Unsupported proxy scheme for WebSocket: {other}"
        )))),
    }
}

fn proxy_tls_config() -> Result<Arc<rustls::ClientConfig>, WsError> {
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            let native = rustls_native_certs::load_native_certs();
            let (added, _) = roots.add_parsable_certificates(native.certs);
            if added == 0 {
                return Err("No native root certificates available for HTTPS proxy".into());
            }
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|error| error.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth();
            Ok(Arc::new(config))
        })
        .clone()
        .map_err(|detail| WsError::Io(io::Error::other(detail)))
}

async fn perform_http_connect<S>(
    stream: &mut S,
    proxy_url: &Url,
    target_host: &str,
    target_port: u16,
) -> Result<(), WsError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let authority = format_authority(target_host, target_port);
    let mut connect_request = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: Keep-Alive\r\n"
    );

    if let Some((user, pass)) = decoded_credentials(proxy_url) {
        let encoded = crate::base64_standard().encode(format!("{user}:{pass}").as_bytes());
        connect_request.push_str("Proxy-Authorization: Basic ");
        connect_request.push_str(&encoded);
        connect_request.push_str("\r\n");
    }
    connect_request.push_str("\r\n");

    stream
        .write_all(connect_request.as_bytes())
        .await
        .map_err(WsError::Io)?;
    stream.flush().await.map_err(WsError::Io)?;

    // Read byte-by-byte until `\r\n\r\n` so we never over-read into the tunneled stream.
    let mut response = Vec::with_capacity(128);
    let mut byte = [0u8; 1];
    while !response.ends_with(b"\r\n\r\n") {
        if response.len() >= MAX_CONNECT_RESPONSE_BYTES {
            return Err(WsError::Io(io::Error::other(
                "HTTP proxy CONNECT response header exceeded limit",
            )));
        }
        let read = stream.read(&mut byte).await.map_err(WsError::Io)?;
        if read == 0 {
            return Err(WsError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "HTTP proxy closed connection before CONNECT completed",
            )));
        }
        response.push(byte[0]);
    }

    let header_text = String::from_utf8_lossy(&response);
    let status_line = header_text.lines().next().unwrap_or("");
    let status_code = status_line.split_whitespace().nth(1).unwrap_or("");
    if status_code != "200" {
        return Err(WsError::Io(io::Error::other(format!(
            "HTTP proxy CONNECT failed: {status_line}"
        ))));
    }
    Ok(())
}

async fn open_socks5_tunnel(
    proxy_url: &Url,
    target_host: &str,
    target_port: u16,
) -> Result<TcpStream, WsError> {
    let (proxy_host, proxy_port) = endpoint_from_url(proxy_url, "Proxy")?;
    let mut stream = TcpStream::connect((proxy_host.as_str(), proxy_port))
        .await
        .map_err(WsError::Io)?;

    let credentials = decoded_credentials(proxy_url);
    let greeting: &[u8] = if credentials.is_some() {
        &[0x05, 0x02, 0x00, 0x02]
    } else {
        &[0x05, 0x01, 0x00]
    };
    stream.write_all(greeting).await.map_err(WsError::Io)?;

    let mut method_reply = [0u8; 2];
    stream
        .read_exact(&mut method_reply)
        .await
        .map_err(WsError::Io)?;
    if method_reply[0] != 0x05 {
        return Err(WsError::Io(io::Error::other(
            "Invalid SOCKS5 proxy version response",
        )));
    }

    match method_reply[1] {
        0x00 => {}
        0x02 => {
            let Some((user, pass)) = credentials else {
                return Err(WsError::Io(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "SOCKS5 proxy requires authentication",
                )));
            };
            let user_bytes = user.as_bytes();
            let pass_bytes = pass.as_bytes();
            if user_bytes.len() > 255 || pass_bytes.len() > 255 {
                return Err(WsError::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "SOCKS5 proxy credentials exceed 255 bytes",
                )));
            }
            let mut auth_req = Vec::with_capacity(3 + user_bytes.len() + pass_bytes.len());
            auth_req.push(0x01);
            auth_req.push(user_bytes.len() as u8);
            auth_req.extend_from_slice(user_bytes);
            auth_req.push(pass_bytes.len() as u8);
            auth_req.extend_from_slice(pass_bytes);
            stream.write_all(&auth_req).await.map_err(WsError::Io)?;

            let mut auth_reply = [0u8; 2];
            stream
                .read_exact(&mut auth_reply)
                .await
                .map_err(WsError::Io)?;
            if auth_reply[1] != 0x00 {
                return Err(WsError::Io(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "SOCKS5 proxy authentication failed",
                )));
            }
        }
        method => {
            return Err(WsError::Io(io::Error::other(format!(
                "SOCKS5 proxy rejected authentication method: 0x{method:02x}"
            ))));
        }
    }

    let bare_host = strip_ipv6_brackets(target_host);
    let mut connect_req = Vec::with_capacity(6 + bare_host.len() + 2);
    connect_req.extend_from_slice(&[0x05, 0x01, 0x00]);
    match bare_host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            connect_req.push(0x01);
            connect_req.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            connect_req.push(0x04);
            connect_req.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            // Send domain name (ATYP 0x03) so the proxy performs DNS resolution remotely.
            let domain = bare_host.as_bytes();
            if domain.len() > 255 {
                return Err(WsError::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Target hostname exceeds SOCKS5 255-byte limit",
                )));
            }
            connect_req.push(0x03);
            connect_req.push(domain.len() as u8);
            connect_req.extend_from_slice(domain);
        }
    }
    connect_req.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&connect_req).await.map_err(WsError::Io)?;

    let mut reply_head = [0u8; 4];
    stream
        .read_exact(&mut reply_head)
        .await
        .map_err(WsError::Io)?;
    if reply_head[0] != 0x05 {
        return Err(WsError::Io(io::Error::other(
            "Invalid SOCKS5 CONNECT response version",
        )));
    }
    if reply_head[1] != 0x00 {
        return Err(WsError::Io(io::Error::other(format!(
            "SOCKS5 proxy CONNECT failed with code 0x{:02x}",
            reply_head[1]
        ))));
    }

    let remaining = match reply_head[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut domain_len = [0u8; 1];
            stream
                .read_exact(&mut domain_len)
                .await
                .map_err(WsError::Io)?;
            usize::from(domain_len[0]) + 2
        }
        atyp => {
            return Err(WsError::Io(io::Error::other(format!(
                "Invalid SOCKS5 reply address type: 0x{atyp:02x}"
            ))));
        }
    };
    let mut discard = vec![0u8; remaining];
    stream.read_exact(&mut discard).await.map_err(WsError::Io)?;

    Ok(stream)
}

fn endpoint_from_url(url: &Url, label: &str) -> Result<(String, u16), WsError> {
    let host = url.host_str().ok_or_else(|| {
        WsError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{label} URL missing host"),
        ))
    })?;
    let port = url
        .port_or_known_default()
        .unwrap_or_else(|| default_port_for_scheme(url.scheme()));
    Ok((strip_ipv6_brackets(host).to_owned(), port))
}

fn format_authority(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}
