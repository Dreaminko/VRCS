//! TLS-pinned HTTPS LAN inference server for sharing local VRCS models.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use futures_util::stream;
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use hyper_util::server::conn::auto::Builder as HttpBuilder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tower::Service as _;

use crate::asr::{self, ModelManager, QwenRuntime};
use crate::config::{AppConfig, LanServerConfig, ReasoningSetting};
use crate::glossary::ResolvedGlossaryRule;
use crate::llm::local_runtime::LocalLlamaRuntime;
use crate::llm::{LlmClient, LlmRequest};
use crate::models::SpeakerIdentity;
use crate::providers::{VRCS_LAN_PLAMO_MODEL_ID, managed_llama_profile};
use crate::translation::{
    LocalTranslationModels, PlamoRuntime, RoomTranslationContext, SUPPORTED_LANGUAGE_CODES,
    TranslationContextEntry,
};

pub(crate) mod client;
pub(crate) mod net;
pub(crate) mod tls;

pub(crate) use net::{DiscoveredLanServer, discover_lan_servers};

pub(crate) const API_VERSION: u32 = 1;
const MAX_AUDIO_BYTES: usize = 16 * 1024 * 1024;
const MAX_LLM_BYTES: usize = 16 * 1024 * 1024;
const MAX_PLAMO_BYTES: usize = 256 * 1024;
const MAX_PAIR_BYTES: usize = 4 * 1024;
const PAIR_PIN_TTL: Duration = Duration::from_secs(120);
const PAIR_PIN_MAX_ATTEMPTS: u8 = 5;

#[derive(Debug, Clone, Serialize)]
pub struct LanServerRuntimeStatus {
    pub state: &'static str,
    pub address: Option<String>,
    pub lan_addresses: Vec<String>,
    pub cert_fingerprint: Option<String>,
    pub mdns_active: bool,
    pub active_requests: usize,
    pub error: Option<String>,
}

impl LanServerRuntimeStatus {
    pub fn disabled() -> Self {
        Self {
            state: "disabled",
            address: None,
            lan_addresses: Vec::new(),
            cert_fingerprint: None,
            mdns_active: false,
            active_requests: 0,
            error: None,
        }
    }

    pub fn failed(error: String) -> Self {
        Self {
            state: "failed",
            address: None,
            lan_addresses: Vec::new(),
            cert_fingerprint: None,
            mdns_active: false,
            active_requests: 0,
            error: Some(error),
        }
    }
}

struct ActivePairingPin {
    pin: String,
    expires_at: std::time::Instant,
    failed_attempts: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanPairingPinStatus {
    pub active: bool,
    pub pin: Option<String>,
    pub expires_in_seconds: u64,
}

impl LanPairingPinStatus {
    pub fn inactive() -> Self {
        Self {
            active: false,
            pin: None,
            expires_in_seconds: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanPairClaimRequest {
    pub(crate) pin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanPairClaimResponse {
    pub token: String,
    pub node_name: String,
    pub api_version: u32,
}

pub struct LanInferenceServer {
    pub address: SocketAddr,
    pub cert_fingerprint: String,
    pub mdns_active: bool,
    pub active_requests: Arc<AtomicUsize>,
    pairing_pin: Arc<std::sync::Mutex<Option<ActivePairingPin>>>,
    config: LanServerConfig,
    token: Option<String>,
    mdns: Option<net::MdnsAdvertiser>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl LanInferenceServer {
    pub(crate) fn status(&self) -> LanServerRuntimeStatus {
        LanServerRuntimeStatus {
            state: "running",
            address: Some(self.address.to_string()),
            lan_addresses: net::detect_lan_ipv4_addresses(),
            cert_fingerprint: Some(self.cert_fingerprint.clone()),
            mdns_active: self.mdns_active,
            active_requests: self.active_requests.load(Ordering::Acquire),
            error: None,
        }
    }

    pub(crate) fn create_pairing_pin(&self) -> Result<LanPairingPinStatus, String> {
        let pin = generate_pairing_pin()?;
        let expires_at = std::time::Instant::now() + PAIR_PIN_TTL;
        *self.pairing_pin.lock().expect("pairing pin lock") = Some(ActivePairingPin {
            pin: pin.clone(),
            expires_at,
            failed_attempts: 0,
        });
        Ok(LanPairingPinStatus {
            active: true,
            pin: Some(pin),
            expires_in_seconds: PAIR_PIN_TTL.as_secs(),
        })
    }

    pub(crate) fn pairing_pin_status(&self) -> LanPairingPinStatus {
        let mut guard = self.pairing_pin.lock().expect("pairing pin lock");
        let now = std::time::Instant::now();
        let Some(active) = guard.as_ref() else {
            return LanPairingPinStatus::inactive();
        };
        if now >= active.expires_at {
            *guard = None;
            return LanPairingPinStatus::inactive();
        }
        let remaining = active.expires_at.saturating_duration_since(now);
        let secs = remaining
            .as_secs()
            .saturating_add(u64::from(remaining.subsec_nanos() > 0))
            .max(1);
        LanPairingPinStatus {
            active: true,
            pin: Some(active.pin.clone()),
            expires_in_seconds: secs,
        }
    }

    pub(crate) fn cancel_pairing_pin(&self) {
        *self.pairing_pin.lock().expect("pairing pin lock") = None;
    }

    pub(crate) async fn stop(mut self) {
        let _ = self.stop.send(true);
        if let Some(mdns) = self.mdns.take() {
            mdns.stop();
        }
        let _ = self.task.await;
    }
}

#[derive(Clone)]
pub(crate) struct LanServerDeps {
    pub(crate) config_path: std::path::PathBuf,
    pub(crate) config: Arc<RwLock<AppConfig>>,
    pub(crate) model_manager: Arc<ModelManager>,
    pub(crate) qwen_runtime: Arc<QwenRuntime>,
    pub(crate) local_translation_models: Arc<LocalTranslationModels>,
    pub(crate) plamo_runtime: Arc<PlamoRuntime>,
    pub(crate) local_llama_runtime: Arc<LocalLlamaRuntime>,
}

#[derive(Clone)]
struct LanHandlerState {
    deps: LanServerDeps,
    token: String,
    active_requests: Arc<AtomicUsize>,
    pairing_pin: Arc<std::sync::Mutex<Option<ActivePairingPin>>>,
}

struct ActiveRequestGuard(Arc<AtomicUsize>);

impl ActiveRequestGuard {
    fn enter(counter: &Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(counter))
    }
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanCatalogResponse {
    pub(crate) api_version: u32,
    pub(crate) node_name: String,
    pub(crate) asr: LanAsrCatalog,
    pub(crate) plamo: LanPlamoCatalog,
    pub(crate) llama_models: Vec<LanLlamaModelEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanAsrCatalog {
    pub(crate) available: bool,
    pub(crate) package_id: Option<String>,
    pub(crate) models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanPlamoCatalog {
    pub(crate) available: bool,
    pub(crate) model_id: String,
    pub(crate) supported_languages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanLlamaModelEntry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) capabilities: Vec<String>,
    pub(crate) has_vision: bool,
    pub(crate) ctx_size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanAsrResponse {
    pub(crate) text: String,
    pub(crate) language: Option<String>,
    pub(crate) model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanTranslationContextEntry {
    pub(crate) source: String,
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) created_at: String,
    #[serde(default)]
    pub(crate) speaker: Option<SpeakerIdentity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanGlossaryRule {
    pub(crate) source: String,
    #[serde(default)]
    pub(crate) target: Option<String>,
    #[serde(default)]
    pub(crate) case_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanRoomSpeaker {
    pub(crate) label: String,
    pub(crate) display_name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct LanRoomContext {
    #[serde(default)]
    pub(crate) world_name: Option<String>,
    #[serde(default)]
    pub(crate) current_speaker: Option<LanRoomSpeaker>,
    #[serde(default)]
    pub(crate) participants: Vec<LanRoomSpeaker>,
    #[serde(default)]
    pub(crate) speaker_labels: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanPlamoRequest {
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) source_language: Option<String>,
    pub(crate) target_language: String,
    #[serde(default)]
    pub(crate) context: Vec<LanTranslationContextEntry>,
    #[serde(default)]
    pub(crate) glossary: Vec<LanGlossaryRule>,
    #[serde(default = "default_max_chars")]
    pub(crate) max_chars: usize,
    #[serde(default)]
    pub(crate) room_context: Option<LanRoomContext>,
    #[serde(default)]
    pub(crate) stream: bool,
}

fn default_max_chars() -> usize {
    4_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LanChatRequest {
    pub(crate) capability: String,
    pub(crate) model: String,
    pub(crate) instructions: String,
    pub(crate) input: String,
    #[serde(default)]
    pub(crate) image_png_base64: Option<String>,
    #[serde(default)]
    pub(crate) max_output_tokens: Option<u32>,
    #[serde(default)]
    pub(crate) thinking_enabled: bool,
    #[serde(default)]
    pub(crate) reasoning_control: Option<ReasoningSetting>,
    #[serde(default)]
    pub(crate) stream: bool,
}

#[derive(Deserialize)]
struct AsrQuery {
    #[serde(default = "default_auto")]
    language: String,
}

fn default_auto() -> String {
    "auto".into()
}

pub(crate) async fn start(
    config: &LanServerConfig,
    deps: LanServerDeps,
    token: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<Option<LanInferenceServer>, String> {
    if !config.enabled {
        return Ok(None);
    }
    let token = token
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "LAN server token is required before starting the listener".to_string())?;
    let host: IpAddr = config
        .host
        .parse()
        .map_err(|_| format!("Invalid LAN server listen address: {}", config.host))?;

    let identity = tls::load_or_create_identity(&deps.config_path)?;
    let requested = SocketAddr::new(host, config.port);
    let listener = TcpListener::bind(requested)
        .await
        .map_err(|e| format!("Failed to listen for LAN server on {requested}: {e}"))?;
    let address = listener
        .local_addr()
        .map_err(|e| format!("Failed to read LAN server listen address: {e}"))?;

    let active_requests = Arc::new(AtomicUsize::new(0));
    let pairing_pin = Arc::new(std::sync::Mutex::new(None));
    let state = LanHandlerState {
        deps: deps.clone(),
        token: token.clone(),
        active_requests: Arc::clone(&active_requests),
        pairing_pin: Arc::clone(&pairing_pin),
    };
    let router = build_router(state);
    let acceptor = TlsAcceptor::from(identity.server_config);
    let allow_private_only = config.allow_private_networks_only;
    let (stop, stop_rx) = watch::channel(false);

    let task = tokio::spawn(serve_loop(
        listener,
        acceptor,
        router,
        allow_private_only,
        shutdown,
        stop_rx,
    ));

    let mut caps = Vec::new();
    if config.exports.asr_qwen {
        caps.push("asr");
    }
    if config.exports.translation_plamo {
        caps.push("plamo");
    }
    if config.exports.llm_llama {
        caps.push("llama");
    }
    let mdns = if config.mdns_enabled {
        match net::MdnsAdvertiser::start(
            &config.node_name,
            address.port(),
            &identity.fingerprint_hex,
            &caps,
        ) {
            Ok(advertiser) => Some(advertiser),
            Err(error) => {
                tracing::warn!(%error, "LAN server mDNS advertisement failed");
                None
            }
        }
    } else {
        None
    };
    let mdns_active = mdns.is_some();

    tracing::info!(
        %address,
        fingerprint = %identity.fingerprint_hex,
        mdns_active,
        "LAN inference server listening (TLS)"
    );

    Ok(Some(LanInferenceServer {
        address,
        cert_fingerprint: identity.fingerprint_hex,
        mdns_active,
        active_requests,
        pairing_pin,
        config: config.clone(),
        token: Some(token),
        mdns,
        stop,
        task,
    }))
}

pub(crate) async fn reconfigure(
    server: &mut Option<LanInferenceServer>,
    config: &LanServerConfig,
    deps: LanServerDeps,
    token: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    if !config.enabled {
        if let Some(prev) = server.take() {
            prev.stop().await;
        }
        return Ok(());
    }
    let stop_first = server
        .as_ref()
        .is_some_and(|current| current.config.port == config.port);
    if !stop_first {
        let candidate = start(config, deps, token, shutdown)
            .await?
            .expect("enabled LAN server returns a server");
        if let Some(prev) = server.replace(candidate) {
            prev.stop().await;
        }
        return Ok(());
    }
    let previous = server.take().expect("stop-first requires a server");
    let prev_config = previous.config.clone();
    let prev_token = previous.token.clone();
    previous.stop().await;
    match start(config, deps.clone(), token, shutdown.clone()).await {
        Ok(Some(candidate)) => {
            *server = Some(candidate);
            Ok(())
        }
        Ok(None) => unreachable!("enabled LAN server returns a server"),
        Err(error) => match start(&prev_config, deps, prev_token, shutdown).await {
            Ok(Some(restored)) => {
                *server = Some(restored);
                Err(error)
            }
            Ok(None) => unreachable!("previous LAN server configuration was enabled"),
            Err(recovery) => Err(format!(
                "{error}; previous LAN listener could not be restored: {recovery}"
            )),
        },
    }
}

fn build_router(state: LanHandlerState) -> Router {
    let protected = Router::new()
        .route("/v1/lan/catalog", get(catalog_handler))
        .route(
            "/v1/lan/asr/transcriptions",
            post(asr_handler).layer(DefaultBodyLimit::max(MAX_AUDIO_BYTES)),
        )
        .route(
            "/v1/lan/plamo/translate",
            post(plamo_handler).layer(DefaultBodyLimit::max(MAX_PLAMO_BYTES)),
        )
        .route(
            "/v1/lan/llm/chat/completions",
            post(llm_handler).layer(DefaultBodyLimit::max(MAX_LLM_BYTES)),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_bearer,
        ));

    Router::new()
        .route("/v1/lan/health", get(health_handler))
        .route(
            "/v1/lan/pair/claim",
            post(pair_claim_handler).layer(DefaultBodyLimit::max(MAX_PAIR_BYTES)),
        )
        .merge(protected)
        .with_state(state)
}

async fn serve_loop(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    router: Router,
    allow_private_only: bool,
    mut core_shutdown: watch::Receiver<bool>,
    mut server_stop: watch::Receiver<bool>,
) {
    loop {
        if *core_shutdown.borrow() || *server_stop.borrow() {
            break;
        }
        let accepted = tokio::select! {
            result = listener.accept() => result,
            _ = core_shutdown.changed() => break,
            _ = server_stop.changed() => break,
        };
        let Ok((tcp, peer)) = accepted else {
            continue;
        };
        if allow_private_only && !net::is_allowed_lan_ip(peer.ip()) {
            tracing::warn!(peer = %peer.ip(), "Rejected LAN inference connection from non-private IP");
            drop(tcp);
            continue;
        }
        let acceptor = acceptor.clone();
        let router = router.clone();
        let mut conn_stop = server_stop.clone();
        let mut app_stop = core_shutdown.clone();
        tokio::spawn(async move {
            let Ok(Ok(tls_stream)) =
                tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await
            else {
                return;
            };
            let io = TokioIo::new(tls_stream);
            let service = hyper::service::service_fn(move |req: hyper::Request<Incoming>| {
                let mut svc = router.clone();
                async move {
                    let req = req.map(axum::body::Body::new);
                    svc.call(req).await
                }
            });
            let builder = HttpBuilder::new(hyper_util::rt::TokioExecutor::new());
            let conn = builder.serve_connection(io, service);
            tokio::pin!(conn);
            tokio::select! {
                _ = &mut conn => {}
                _ = conn_stop.changed() => conn.as_mut().graceful_shutdown(),
                _ = app_stop.changed() => conn.as_mut().graceful_shutdown(),
            }
        });
    }
}

async fn require_bearer(
    State(state): State<LanHandlerState>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Response {
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if provided.is_some_and(|v| token_eq(v, &state.token)) {
        next.run(request).await
    } else {
        json_error(
            StatusCode::UNAUTHORIZED,
            "llm.auth_failed",
            "Unauthorized",
            false,
        )
    }
}

fn token_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |diff, (l, r)| diff | (l ^ r))
        == 0
}

fn json_error(status: StatusCode, code: &str, detail: &str, retryable: bool) -> Response {
    (
        status,
        Json(json!({ "code": code, "detail": detail, "retryable": retryable })),
    )
        .into_response()
}

fn sse_response(rx: mpsc::Receiver<Value>) -> Response {
    let s = stream::unfold(rx, |mut rx| async move {
        let value = rx.recv().await?;
        let data = serde_json::to_string(&value).unwrap_or_else(|_| "{}".into());
        Some((Ok::<Event, Infallible>(Event::default().data(data)), rx))
    });
    Sse::new(s)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

fn generate_pairing_pin() -> Result<String, String> {
    use ring::rand::SecureRandom as _;
    let rng = ring::rand::SystemRandom::new();
    const LIMIT: u32 = 4_294_000_000; // Largest multiple of 1_000_000 <= u32::MAX
    let mut bytes = [0u8; 4];
    loop {
        rng.fill(&mut bytes)
            .map_err(|_| "Failed to generate random pairing PIN".to_string())?;
        let value = u32::from_ne_bytes(bytes);
        if value < LIMIT {
            return Ok(format!("{:06}", value % 1_000_000));
        }
    }
}

async fn pair_claim_handler(
    State(state): State<LanHandlerState>,
    Json(input): Json<LanPairClaimRequest>,
) -> Response {
    let pin: String = input
        .pin
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .collect();
    if pin.len() != 6 || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return json_error(
            StatusCode::BAD_REQUEST,
            "lan_pair.invalid_pin",
            "Pairing PIN must be 6 digits",
            false,
        );
    }

    let now = std::time::Instant::now();
    let matched = {
        let mut guard = state.pairing_pin.lock().expect("pairing pin lock");
        let Some(active) = guard.as_mut() else {
            return json_error(
                StatusCode::GONE,
                "lan_pair.not_active",
                "No active pairing PIN on the server",
                false,
            );
        };
        if now >= active.expires_at {
            *guard = None;
            return json_error(
                StatusCode::GONE,
                "lan_pair.not_active",
                "No active pairing PIN on the server",
                false,
            );
        }
        if token_eq(&pin, &active.pin) {
            *guard = None;
            true
        } else {
            active.failed_attempts = active.failed_attempts.saturating_add(1);
            if active.failed_attempts >= PAIR_PIN_MAX_ATTEMPTS {
                *guard = None;
                return json_error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "lan_pair.too_many_attempts",
                    "Too many incorrect PIN attempts; generate a new PIN on the server",
                    false,
                );
            }
            false
        }
    };

    if !matched {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "lan_pair.wrong_pin",
            "Incorrect pairing PIN",
            false,
        );
    }

    let node_name = {
        let name = state
            .deps
            .config
            .read()
            .expect("config lock")
            .lan_server
            .node_name
            .trim()
            .to_owned();
        if name.is_empty() {
            "LAN Server".to_owned()
        } else {
            name
        }
    };
    Json(LanPairClaimResponse {
        token: state.token.clone(),
        node_name,
        api_version: API_VERSION,
    })
    .into_response()
}

async fn health_handler(State(state): State<LanHandlerState>) -> Json<Value> {
    let node_name = state
        .deps
        .config
        .read()
        .expect("config lock")
        .lan_server
        .node_name
        .clone();
    Json(json!({
        "status": "ok",
        "api_version": API_VERSION,
        "node_name": node_name,
    }))
}

async fn catalog_handler(State(state): State<LanHandlerState>) -> Json<LanCatalogResponse> {
    let cfg = state.deps.config.read().expect("config lock").clone();
    let exports = &cfg.lan_server.exports;

    let runtime_available = state
        .deps
        .qwen_runtime
        .executable_path()
        .is_ok_and(|p| p.is_file());

    let asr = if exports.asr_qwen && runtime_available {
        let package_id = cfg.asr.managed_qwen.package_id.clone();
        let ready = state
            .deps
            .model_manager
            .list_qwen()
            .ok()
            .is_some_and(|list| {
                list.iter()
                    .any(|item| item.id == package_id && item.status == "installed")
            });
        LanAsrCatalog {
            available: ready,
            package_id: ready.then_some(package_id.clone()),
            models: if ready { vec![package_id] } else { Vec::new() },
        }
    } else {
        LanAsrCatalog {
            available: false,
            package_id: None,
            models: Vec::new(),
        }
    };

    let plamo_ready = exports.translation_plamo
        && runtime_available
        && state
            .deps
            .local_translation_models
            .verified_model_path()
            .is_ok();
    let plamo = LanPlamoCatalog {
        available: plamo_ready,
        model_id: VRCS_LAN_PLAMO_MODEL_ID.to_owned(),
        supported_languages: if plamo_ready {
            SUPPORTED_LANGUAGE_CODES
                .iter()
                .map(|s| (*s).to_owned())
                .collect()
        } else {
            Vec::new()
        },
    };

    let llama_models = if exports.llm_llama && runtime_available {
        let models = state.deps.local_llama_runtime.models().list();
        models
            .into_iter()
            .filter(|view| {
                crate::llm::gguf::verify_model_files_exist(
                    &view.record.model_path,
                    &view.record.shard_files,
                    view.record.mmproj_path.as_deref(),
                )
            })
            .map(|view| LanLlamaModelEntry {
                id: view.record.id,
                name: view.record.name,
                has_vision: view.record.mmproj_path.is_some(),
                capabilities: view.record.capabilities,
                ctx_size: view.record.options.ctx_size,
            })
            .collect()
    } else {
        Vec::new()
    };

    Json(LanCatalogResponse {
        api_version: API_VERSION,
        node_name: cfg.lan_server.node_name,
        asr,
        plamo,
        llama_models,
    })
}

async fn asr_handler(
    State(state): State<LanHandlerState>,
    Query(query): Query<AsrQuery>,
    body: Bytes,
) -> Response {
    let _guard = ActiveRequestGuard::enter(&state.active_requests);
    let mut asr_cfg = state.deps.config.read().expect("config lock").asr.clone();
    let exports = state
        .deps
        .config
        .read()
        .expect("config lock")
        .lan_server
        .exports
        .clone();
    if !exports.asr_qwen {
        return json_error(
            StatusCode::FORBIDDEN,
            "llm.unsupported_provider",
            "LAN Qwen3 ASR sharing is disabled on this server",
            false,
        );
    }
    let samples = match decode_pcm16_wav(&body) {
        Ok(samples) => samples,
        Err(detail) => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "llm.request_failed",
                &detail,
                false,
            );
        }
    };
    asr_cfg.backend = crate::config::QWEN_MANAGED_BACKEND.into();
    let _lease = state.deps.qwen_runtime.acquire_lease();
    let connection = match asr::prepare_managed_qwen(
        &asr_cfg,
        &state.deps.qwen_runtime,
        &state.deps.model_manager,
    )
    .await
    {
        Ok(conn) => conn,
        Err(detail) => {
            return json_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "llm.request_failed",
                &detail,
                true,
            );
        }
    };
    let _permit = match tokio::time::timeout(
        Duration::from_secs(30),
        state.deps.qwen_runtime.requests.acquire(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(detail)) => {
            return json_error(
                StatusCode::TOO_MANY_REQUESTS,
                "llm.rate_limited",
                detail,
                true,
            );
        }
        Err(_) => {
            return json_error(
                StatusCode::GATEWAY_TIMEOUT,
                "llm.timeout",
                "Server ASR queue timed out",
                true,
            );
        }
    };
    match asr::transcribe_managed_qwen(&connection, &query.language, &samples).await {
        Ok(t) => Json(LanAsrResponse {
            text: t.text,
            language: t.language,
            model: asr_cfg.managed_qwen.package_id,
        })
        .into_response(),
        Err(detail) => json_error(StatusCode::BAD_GATEWAY, "llm.request_failed", &detail, true),
    }
}

async fn plamo_handler(
    State(state): State<LanHandlerState>,
    Json(req): Json<LanPlamoRequest>,
) -> Response {
    let exports = state
        .deps
        .config
        .read()
        .expect("config lock")
        .lan_server
        .exports
        .clone();
    if !exports.translation_plamo {
        return json_error(
            StatusCode::FORBIDDEN,
            "translation.unsupported_provider",
            "LAN PLaMo translation sharing is disabled on this server",
            false,
        );
    }
    let model_path = match state.deps.local_translation_models.verified_model_path() {
        Ok(path) => path,
        Err(detail) => {
            return json_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "translation.local_runtime_unavailable",
                &detail,
                false,
            );
        }
    };
    if let Err(err) = state.deps.plamo_runtime.ensure_started(&model_path).await {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            err.code,
            &err.detail,
            err.retryable,
        );
    }

    let context: Vec<TranslationContextEntry> = req.context.into_iter().map(Into::into).collect();
    let glossary: Vec<ResolvedGlossaryRule> = req.glossary.into_iter().map(Into::into).collect();
    let room_context: Option<RoomTranslationContext> = req.room_context.map(Into::into);
    let active_counter = Arc::clone(&state.active_requests);
    let plamo_runtime = Arc::clone(&state.deps.plamo_runtime);

    if req.stream {
        let (tx, rx) = mpsc::channel::<Value>(32);
        tokio::spawn(async move {
            let _guard = ActiveRequestGuard::enter(&active_counter);
            let progress_tx = tx.clone();
            let on_progress = move |text: &str| {
                let _ = progress_tx.try_send(json!({ "text": text, "done": false }));
            };
            let result = plamo_runtime
                .translate(
                    crate::translation::plamo::CompletionRequest {
                        text: &req.text,
                        source: req.source_language.as_deref(),
                        target: &req.target_language,
                        context: &context,
                        glossary: &glossary,
                        max_chars: req.max_chars,
                        room_context: room_context.as_ref(),
                    },
                    Some(&on_progress),
                )
                .await;
            let final_event = match result {
                Ok(text) => json!({ "text": text, "done": true }),
                Err(err) => json!({
                    "done": true,
                    "error": { "code": err.code, "detail": err.detail, "retryable": err.retryable }
                }),
            };
            let _ = tx.send(final_event).await;
        });
        sse_response(rx)
    } else {
        let _guard = ActiveRequestGuard::enter(&active_counter);
        match plamo_runtime
            .translate(
                crate::translation::plamo::CompletionRequest {
                    text: &req.text,
                    source: req.source_language.as_deref(),
                    target: &req.target_language,
                    context: &context,
                    glossary: &glossary,
                    max_chars: req.max_chars,
                    room_context: room_context.as_ref(),
                },
                None,
            )
            .await
        {
            Ok(text) => Json(json!({ "text": text, "done": true })).into_response(),
            Err(err) => json_error(
                StatusCode::BAD_GATEWAY,
                err.code,
                &err.detail,
                err.retryable,
            ),
        }
    }
}

async fn llm_handler(
    State(state): State<LanHandlerState>,
    Json(req): Json<LanChatRequest>,
) -> Response {
    let exports = state
        .deps
        .config
        .read()
        .expect("config lock")
        .lan_server
        .exports
        .clone();
    if !exports.llm_llama {
        return json_error(
            StatusCode::FORBIDDEN,
            "llm.unsupported_provider",
            "LAN custom GGUF sharing is disabled on this server",
            false,
        );
    }
    let image_bytes = match req.image_png_base64.as_deref() {
        Some(encoded) if !encoded.is_empty() => match crate::base64_standard().decode(encoded) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    "llm.request_failed",
                    &format!("Invalid image_png_base64: {e}"),
                    false,
                );
            }
        },
        _ => None,
    };

    let mut profile = managed_llama_profile();
    profile.enabled_capabilities = vec![req.capability.clone()];
    let llm_client = LlmClient::with_local_llama(
        crate::http_client(),
        Arc::clone(&state.deps.local_llama_runtime),
    );
    let active_counter = Arc::clone(&state.active_requests);

    if req.stream {
        let (tx, rx) = mpsc::channel::<Value>(32);
        tokio::spawn(async move {
            let _guard = ActiveRequestGuard::enter(&active_counter);
            let progress_tx = tx.clone();
            let on_progress = move |text: &str| {
                let _ = progress_tx.try_send(json!({ "text": text, "done": false }));
            };
            let llm_req = LlmRequest {
                model: &req.model,
                instructions: &req.instructions,
                input: &req.input,
                max_output_tokens: req.max_output_tokens,
                thinking_enabled: req.thinking_enabled,
                reasoning_control: req.reasoning_control,
            };
            let result = match image_bytes.as_deref() {
                Some(bytes) => {
                    llm_client
                        .generate_with_image_with_progress(
                            &profile,
                            "",
                            llm_req,
                            bytes,
                            Some(&on_progress),
                        )
                        .await
                }
                None => {
                    llm_client
                        .generate_for_capability(
                            &profile,
                            "",
                            &req.capability,
                            llm_req,
                            Some(&on_progress),
                        )
                        .await
                }
            };
            let final_event = match result {
                Ok(text) => json!({ "text": text, "done": true }),
                Err(err) => json!({
                    "done": true,
                    "error": { "code": err.code, "detail": err.detail, "retryable": err.retryable }
                }),
            };
            let _ = tx.send(final_event).await;
        });
        sse_response(rx)
    } else {
        let _guard = ActiveRequestGuard::enter(&active_counter);
        let llm_req = LlmRequest {
            model: &req.model,
            instructions: &req.instructions,
            input: &req.input,
            max_output_tokens: req.max_output_tokens,
            thinking_enabled: req.thinking_enabled,
            reasoning_control: req.reasoning_control,
        };
        let result = match image_bytes.as_deref() {
            Some(bytes) => {
                llm_client
                    .generate_with_image(&profile, "", llm_req, bytes)
                    .await
            }
            None => {
                llm_client
                    .generate_for_capability(&profile, "", &req.capability, llm_req, None)
                    .await
            }
        };
        match result {
            Ok(text) => Json(json!({ "text": text, "done": true })).into_response(),
            Err(err) => json_error(
                StatusCode::BAD_GATEWAY,
                err.code,
                &err.detail,
                err.retryable,
            ),
        }
    }
}

/// Decodes a standard 16 kHz mono 16-bit PCM WAV payload into `f32` samples.
pub(crate) fn decode_pcm16_wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Invalid WAV header".into());
    }
    let mut offset = 12usize;
    let mut fmt_ok = false;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_len =
            u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;
        if offset + chunk_len > bytes.len() {
            return Err("Truncated WAV chunk".into());
        }
        let data = &bytes[offset..offset + chunk_len];
        if chunk_id == b"fmt " {
            if data.len() < 16 {
                return Err("Invalid WAV fmt chunk".into());
            }
            let audio_format = u16::from_le_bytes([data[0], data[1]]);
            let channels = u16::from_le_bytes([data[2], data[3]]);
            let sample_rate = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
            let bits = u16::from_le_bytes([data[14], data[15]]);
            if audio_format != 1 || channels != 1 || sample_rate != 16_000 || bits != 16 {
                return Err("WAV must be 16 kHz mono PCM16".into());
            }
            fmt_ok = true;
        } else if chunk_id == b"data" {
            if !fmt_ok {
                return Err("WAV data chunk appeared before fmt chunk".into());
            }
            let samples = data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32_768.0)
                .collect();
            return Ok(samples);
        }
        offset += chunk_len + (chunk_len & 1);
    }
    Err("WAV data chunk is missing".into())
}

pub(crate) fn load_status_fingerprint(config_path: &Path) -> Option<String> {
    let cert_path = config_path.with_file_name("lan_tls").join("cert.der");
    std::fs::read(cert_path)
        .ok()
        .map(|bytes| tls::cert_sha256_hex(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LanServerExportsConfig;

    #[test]
    fn allowed_lan_ip_policy_covers_private_virtual_lan_and_blocks_public() {
        for addr in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.1.2",
            "192.168.1.10",
            "169.254.1.2",
            "100.64.0.1",
            "100.127.255.254",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.1.10",
            "::ffff:100.100.100.2",
        ] {
            assert!(
                net::is_allowed_lan_ip(addr.parse().unwrap()),
                "expected allowed: {addr}"
            );
        }
        for addr in [
            "8.8.8.8",
            "1.1.1.1",
            "100.63.255.255",
            "100.128.0.1",
            "2001:4860:4860::8888",
        ] {
            assert!(
                !net::is_allowed_lan_ip(addr.parse().unwrap()),
                "expected rejected: {addr}"
            );
        }
    }

    #[test]
    fn wav_decode_roundtrips_encoded_pcm16() {
        let input = [0.0_f32, 0.25, -0.5, 0.75];
        let wav = crate::asr::encode_wav(&input);
        let decoded = decode_pcm16_wav(&wav).unwrap();
        assert_eq!(decoded.len(), input.len());
        for (a, b) in input.iter().zip(decoded.iter()) {
            assert!((a - b).abs() < 0.001, "expected {a}, got {b}");
        }
    }

    #[tokio::test]
    async fn tls_server_enforces_pinning_auth_and_catalog_redaction() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let app_cfg = AppConfig {
            lan_server: LanServerConfig {
                enabled: true,
                host: "127.0.0.1".into(),
                port: 0,
                node_name: "Test Node".into(),
                mdns_enabled: false,
                allow_private_networks_only: true,
                exports: LanServerExportsConfig {
                    asr_qwen: false,
                    translation_plamo: false,
                    llm_llama: true,
                },
            },
            ..AppConfig::default()
        };
        let deps = LanServerDeps {
            config_path: config_path.clone(),
            config: Arc::new(RwLock::new(app_cfg.clone())),
            model_manager: Arc::new(ModelManager::new(dir.path().join("models")).unwrap()),
            qwen_runtime: Arc::new(QwenRuntime::new(dir.path().join("runtime"))),
            local_translation_models: Arc::new(
                LocalTranslationModels::new(
                    dir.path().join("models"),
                    Arc::new(crate::downloads::DownloadSources::new(Default::default())),
                )
                .unwrap(),
            ),
            plamo_runtime: Arc::new(PlamoRuntime::new(dir.path().join("runtime"))),
            local_llama_runtime: Arc::new(LocalLlamaRuntime::new(
                dir.path().join("runtime"),
                Arc::new(
                    crate::llm::local_models::CustomLocalModels::load(dir.path().join("llms.json"))
                        .unwrap(),
                ),
            )),
        };
        let (_stop_tx, stop_rx) = watch::channel(false);
        let server = start(
            &app_cfg.lan_server,
            deps,
            Some("secret-token".into()),
            stop_rx,
        )
        .await
        .unwrap()
        .unwrap();
        let origin = format!("https://{}", server.address);

        // Wrong fingerprint must fail TLS handshake.
        let wrong_client =
            tls::pinned_http_client(&"0".repeat(64), Duration::from_secs(5)).unwrap();
        assert!(
            wrong_client
                .get(format!("{origin}/v1/lan/health"))
                .send()
                .await
                .is_err()
        );

        // Right fingerprint succeeds for health, rejects missing token (401), accepts Bearer token.
        let client =
            tls::pinned_http_client(&server.cert_fingerprint, Duration::from_secs(5)).unwrap();
        let health = client
            .get(format!("{origin}/v1/lan/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);

        let unauth = client
            .get(format!("{origin}/v1/lan/catalog"))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let profile = crate::config::ApiProfile {
            provider: crate::providers::VRCS_LAN_PROVIDER.into(),
            base_url: Some(origin.clone()),
            tls_cert_sha256: Some(server.cert_fingerprint.clone()),
            enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
            is_local: true,
            ..crate::config::ApiProfile::default()
        };
        let catalog = client::fetch_catalog(&profile, "secret-token")
            .await
            .unwrap();
        assert_eq!(catalog.node_name, "Test Node");
        assert!(!catalog.asr.available);
        assert!(!catalog.plamo.available);
        assert!(catalog.llama_models.is_empty());

        // Ephemeral 6-digit PIN pairing: inactive -> 410, wrong -> 401, right -> 200 (single-use),
        // replay -> 410, 5 wrong attempts -> 429 and clears PIN.
        let inactive = client::claim_pairing_pin(&origin, &server.cert_fingerprint, "123456")
            .await
            .unwrap_err();
        assert_eq!(inactive.0, StatusCode::GONE);

        let pin_status = server.create_pairing_pin().unwrap();
        assert!(pin_status.active);
        let pin = pin_status.pin.unwrap();
        assert_eq!(pin.len(), 6);
        let wrong_pin = if pin == "000000" { "111111" } else { "000000" };
        let wrong = client::claim_pairing_pin(&origin, &server.cert_fingerprint, wrong_pin)
            .await
            .unwrap_err();
        assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);

        let claimed = client::claim_pairing_pin(&origin, &server.cert_fingerprint, &pin)
            .await
            .unwrap();
        assert_eq!(claimed.token, "secret-token");
        assert_eq!(claimed.node_name, "Test Node");
        assert_eq!(claimed.api_version, API_VERSION);

        let replay = client::claim_pairing_pin(&origin, &server.cert_fingerprint, &pin)
            .await
            .unwrap_err();
        assert_eq!(replay.0, StatusCode::GONE);

        let pin2 = server.create_pairing_pin().unwrap().pin.unwrap();
        let bad2 = if pin2 == "000000" { "111111" } else { "000000" };
        for attempt in 1..=PAIR_PIN_MAX_ATTEMPTS {
            let err = client::claim_pairing_pin(&origin, &server.cert_fingerprint, bad2)
                .await
                .unwrap_err();
            let expected = if attempt == PAIR_PIN_MAX_ATTEMPTS {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::UNAUTHORIZED
            };
            assert_eq!(err.0, expected);
        }
        assert!(!server.pairing_pin_status().active);

        server.stop().await;
    }

    #[test]
    fn lan_ipv4_selection_excludes_tun_fake_ip_and_prioritizes_private_lan() {
        let input = [
            "127.0.0.1",
            "169.254.1.2",
            "198.18.0.1",
            "198.19.10.1",
            "100.64.0.5",
            "172.24.0.1",
            "10.0.0.2",
            "192.168.1.208",
        ]
        .into_iter()
        .map(|s| s.parse().unwrap());
        let selected: Vec<String> = net::select_lan_ipv4_addresses(input)
            .into_iter()
            .map(|ip| ip.to_string())
            .collect();
        assert_eq!(
            selected,
            vec!["192.168.1.208", "10.0.0.2", "172.24.0.1", "100.64.0.5"]
        );
    }
}
