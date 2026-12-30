mod bootstrap;
mod handlers_chatbox;
mod handlers_translation;
mod security;
mod web;
mod ws;

#[cfg(test)]
mod tests;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::json;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::config::{LanDisplayConfig, apply_feature_gates};
use crate::runtime::AppState;

use security::AuthManager;

pub(crate) const MAX_DISPLAY_CLIENTS: usize = 8;
const STOP_TIMEOUT: Duration = Duration::from_secs(3);

pub(in crate::lan_display) struct LanDisplayState {
    pub(in crate::lan_display) app: Arc<AppState>,
    pub(in crate::lan_display) auth: AuthManager,
    pub(in crate::lan_display) connected_clients: AtomicUsize,
    pub(in crate::lan_display) stop_rx: watch::Receiver<bool>,
}

impl LanDisplayState {
    pub(in crate::lan_display) fn effective_lan_display_config(&self) -> LanDisplayConfig {
        let cfg = self.app.config.config.read().expect("config lock").clone();
        apply_feature_gates(&cfg).lan_display
    }
}

pub(in crate::lan_display) struct LanDisplayError {
    status: StatusCode,
    code: String,
    detail: String,
}

impl LanDisplayError {
    pub(in crate::lan_display) fn new(
        status: StatusCode,
        code: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            status,
            code: code.into(),
            detail: detail.into(),
        }
    }
}

impl IntoResponse for LanDisplayError {
    fn into_response(self) -> Response {
        json_error(self.status, &self.code, &self.detail)
    }
}

pub(in crate::lan_display) type LanDisplayResult<T> = Result<T, LanDisplayError>;

pub(in crate::lan_display) fn json_error(
    status: StatusCode,
    code: &str,
    detail: impl Into<String>,
) -> Response {
    (
        status,
        Json(json!({
            "code": code,
            "detail": detail.into(),
        })),
    )
        .into_response()
}

pub(in crate::lan_display) fn map_op_error(error: crate::app_ops::AppOpError) -> LanDisplayError {
    let status = match error.kind {
        crate::app_ops::AppOpErrorKind::UnprocessableEntity => StatusCode::UNPROCESSABLE_ENTITY,
        crate::app_ops::AppOpErrorKind::Conflict => StatusCode::CONFLICT,
        crate::app_ops::AppOpErrorKind::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        crate::app_ops::AppOpErrorKind::GatewayTimeout => StatusCode::GATEWAY_TIMEOUT,
        crate::app_ops::AppOpErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    };
    LanDisplayError::new(status, error.code, error.detail)
}

#[derive(Debug, Clone, Serialize)]
pub struct LanDisplayRuntimeStatus {
    pub state: &'static str,
    pub address: Option<String>,
    pub lan_addresses: Vec<String>,
    pub connected_clients: usize,
    pub access_pin: Option<String>,
    pub qr_token: Option<String>,
    pub environment_override: bool,
    pub error: Option<String>,
}

impl LanDisplayRuntimeStatus {
    pub fn disabled() -> Self {
        Self {
            state: "disabled",
            address: None,
            lan_addresses: Vec::new(),
            connected_clients: 0,
            access_pin: None,
            qr_token: None,
            environment_override: false,
            error: None,
        }
    }

    pub fn failed(error: String) -> Self {
        Self {
            state: "failed",
            address: None,
            lan_addresses: Vec::new(),
            connected_clients: 0,
            access_pin: None,
            qr_token: None,
            environment_override: false,
            error: Some(error),
        }
    }
}

pub(crate) struct LanDisplayServer {
    pub(crate) address: SocketAddr,
    state: Arc<LanDisplayState>,
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<Result<(), String>>,
}

impl LanDisplayServer {
    pub(crate) async fn stop(self) {
        let _ = self.stop_tx.send(true);
        let _ = tokio::time::timeout(STOP_TIMEOUT, self.task).await;
    }

    pub(crate) fn status(&self) -> LanDisplayRuntimeStatus {
        let cfg = self.state.effective_lan_display_config();
        let (access_pin, qr_token, environment_override) =
            self.state.auth.summary(cfg.require_auth);
        LanDisplayRuntimeStatus {
            state: "running",
            address: Some(self.address.to_string()),
            lan_addresses: crate::lan_server::net::detect_lan_ipv4_addresses(),
            connected_clients: self.state.connected_clients.load(Ordering::Relaxed),
            access_pin,
            qr_token,
            environment_override,
            error: None,
        }
    }

    pub(crate) fn rotate_secret(
        &self,
        secret: String,
        environment_override: bool,
    ) -> LanDisplayRuntimeStatus {
        self.state.auth.rotate(secret, environment_override);
        self.status()
    }

    pub(crate) fn sync_auth(
        &self,
        secret: Option<String>,
        environment_override: bool,
        require_auth: bool,
    ) {
        self.state
            .auth
            .sync(secret, environment_override, require_auth);
    }
}

pub(crate) async fn start(
    config: &LanDisplayConfig,
    app: Arc<AppState>,
    secret: Option<String>,
    environment_override: bool,
    shutdown: watch::Receiver<bool>,
) -> Result<Option<LanDisplayServer>, String> {
    if !config.enabled {
        return Ok(None);
    }
    let host: IpAddr = config
        .host
        .parse()
        .map_err(|_| format!("Invalid LAN display listen address: {}", config.host))?;
    let requested = SocketAddr::new(host, config.port);
    let listener = tokio::net::TcpListener::bind(requested)
        .await
        .map_err(|error| format!("Failed to listen for LAN display on {requested}: {error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("Failed to read the LAN display listen address: {error}"))?;

    let (stop_tx, stop_rx) = watch::channel(false);
    let state = Arc::new(LanDisplayState {
        app,
        auth: AuthManager::new(secret.clone(), environment_override, config.require_auth),
        connected_clients: AtomicUsize::new(0),
        stop_rx: stop_rx.clone(),
    });

    let router = build_router(Arc::clone(&state));
    let mut core_shutdown = shutdown;
    let mut server_stop = stop_rx;
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            if !*core_shutdown.borrow() && !*server_stop.borrow() {
                tokio::select! {
                    _ = core_shutdown.changed() => {}
                    _ = server_stop.changed() => {}
                }
            }
        })
        .await
        .map_err(|error| format!("LAN display server failed: {error}"))
    });

    tracing::info!(%address, "LAN secondary screen server listening");
    Ok(Some(LanDisplayServer {
        address,
        state,
        stop_tx,
        task,
    }))
}

fn build_router(state: Arc<LanDisplayState>) -> Router {
    let auth_routes = Router::new()
        .route("/api/v1/auth/status", get(security::auth_status))
        .route(
            "/api/v1/session",
            post(security::create_session).layer(DefaultBodyLimit::max(4 * 1024)),
        );

    let data_routes = Router::new()
        .route("/api/v1/bootstrap", get(bootstrap::get_bootstrap))
        .route("/api/v1/subtitles", get(bootstrap::get_subtitles_page))
        .route("/api/v1/ws", get(ws::ws_handler))
        .route(
            "/api/v1/ruby",
            post(handlers_translation::annotate_ruby).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/api/v1/chatbox/preferences",
            put(handlers_chatbox::update_preferences).layer(DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/v1/chatbox/translate",
            post(handlers_chatbox::translate_draft).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/api/v1/chatbox/preview",
            post(handlers_chatbox::preview_draft).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/api/v1/chatbox/send",
            post(handlers_chatbox::send_message).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route(
            "/api/v1/chatbox/clear-unitext",
            post(handlers_chatbox::clear_unitext).layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .route(
            "/api/v1/subtitles/{subtitle_id}/translate",
            post(handlers_translation::translate_subtitle).layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .route(
            "/api/v1/language-session",
            post(handlers_translation::switch_language_session)
                .layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/v1/translation-settings",
            patch(handlers_translation::patch_translation_settings)
                .layer(DefaultBodyLimit::max(32 * 1024)),
        );

    Router::new()
        .route("/", get(web::index_html))
        .route("/assets/{file}", get(web::static_asset))
        .merge(auth_routes)
        .merge(data_routes)
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            security::boundary_guard,
        ))
        .with_state(state)
}

pub(crate) async fn reconfigure(
    server: &mut Option<LanDisplayServer>,
    config: &LanDisplayConfig,
    app: Arc<AppState>,
    secret: Option<String>,
    environment_override: bool,
    shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    if !config.enabled {
        if let Some(previous) = server.take() {
            previous.stop().await;
        }
        return Ok(());
    }

    let same_bind = server.as_ref().is_some_and(|current| {
        config
            .host
            .parse::<IpAddr>()
            .is_ok_and(|ip| SocketAddr::new(ip, config.port) == current.address)
    });

    if !same_bind {
        let candidate = start(config, app, secret, environment_override, shutdown)
            .await?
            .expect("enabled LAN display returns a server");
        if let Some(previous) = server.replace(candidate) {
            previous.stop().await;
        }
        return Ok(());
    }

    // Same bind address: keep listener running with zero downtime and sync auth state.
    if let Some(current) = server.as_ref() {
        current.sync_auth(secret, environment_override, config.require_auth);
    }
    Ok(())
}
