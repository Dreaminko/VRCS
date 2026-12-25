use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast, mpsc, watch};
use tokio::task::JoinHandle;

use crate::config::{AppConfig, McpConfig};
use crate::runtime::{AppState, McpBoxFuture, McpServerHandle};

#[cfg(test)]
use crate::runtime::McpRuntimeStatus;

mod protocol;
mod resources;
pub(crate) mod settings_patch;
pub(crate) mod stdio;
pub(crate) mod tools;

#[cfg(test)]
pub(crate) use settings_patch::get_settings_payload;

#[cfg(test)]
mod tests;

const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_SESSIONS: usize = 16;
const SESSION_CHANNEL_CAPACITY: usize = 64;
const SUBTITLE_NOTIFY_DEBOUNCE: Duration = Duration::from_millis(500);
const SESSION_HEADER: &str = "mcp-session-id";
/// How long in-flight requests may keep running once the server is stopping.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// How long `McpServer::stop` waits for connections to close. Longer than `STOP_GRACE`, so only
/// connections without a complete request can outlast it.
const STOP_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) fn active_tool_count(config: &AppConfig) -> usize {
    tools::active_tool_count(config)
}

pub(super) fn is_read_allowed(state: &AppState) -> bool {
    state
        .config
        .config
        .read()
        .expect("config lock")
        .mcp
        .permissions
        .allow_read
}

pub(super) fn require_read_permission(
    state: &AppState,
) -> Result<(), settings_patch::McpToolError> {
    if is_read_allowed(state) {
        Ok(())
    } else {
        Err(settings_patch::McpToolError::new(
            "mcp.permission_denied",
            "MCP allow_read permission is disabled",
        ))
    }
}

struct McpSession {
    last_active: Instant,
    subscriptions: HashSet<String>,
    sse_tx: Option<mpsc::Sender<String>>,
}

pub(crate) struct SessionStore {
    inner: Mutex<HashMap<String, McpSession>>,
}

impl SessionStore {
    fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) async fn len(&self) -> usize {
        self.inner.lock().await.len()
    }

    pub(crate) async fn create_session(&self) -> String {
        let mut map = self.inner.lock().await;
        if map.len() >= MAX_SESSIONS
            && let Some(oldest_id) = map
                .iter()
                .min_by_key(|(_, s)| s.last_active)
                .map(|(id, _)| id.clone())
        {
            map.remove(&oldest_id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        map.insert(
            id.clone(),
            McpSession {
                last_active: Instant::now(),
                subscriptions: HashSet::new(),
                sse_tx: None,
            },
        );
        id
    }

    async fn touch(&self, id: &str) -> bool {
        let mut map = self.inner.lock().await;
        if let Some(session) = map.get_mut(id) {
            session.last_active = Instant::now();
            true
        } else {
            false
        }
    }

    async fn attach_sse(&self, id: &str) -> Option<mpsc::Receiver<String>> {
        let mut map = self.inner.lock().await;
        let session = map.get_mut(id)?;
        session.last_active = Instant::now();
        let (tx, rx) = mpsc::channel(SESSION_CHANNEL_CAPACITY);
        session.sse_tx = Some(tx);
        Some(rx)
    }

    pub(crate) async fn subscribe(&self, id: &str, uri: &str) {
        let mut map = self.inner.lock().await;
        if let Some(session) = map.get_mut(id) {
            session.last_active = Instant::now();
            if session.subscriptions.len() < 32 {
                session.subscriptions.insert(uri.to_owned());
            }
        }
    }

    pub(crate) async fn unsubscribe(&self, id: &str, uri: &str) {
        let mut map = self.inner.lock().await;
        if let Some(session) = map.get_mut(id) {
            session.last_active = Instant::now();
            session.subscriptions.remove(uri);
        }
    }

    async fn remove(&self, id: &str) -> bool {
        self.inner.lock().await.remove(id).is_some()
    }

    async fn broadcast_notification(&self, payload: &str, required_uri: Option<&str>) {
        let mut map = self.inner.lock().await;
        for session in map.values_mut() {
            if let Some(uri) = required_uri
                && !session.subscriptions.contains(uri)
            {
                continue;
            }
            if let Some(tx) = &session.sse_tx
                && matches!(
                    tx.try_send(payload.to_owned()),
                    Err(mpsc::error::TrySendError::Closed(_))
                )
            {
                session.sse_tx = None;
            }
        }
    }
}

#[derive(Clone)]
struct McpHttpState {
    app: Arc<AppState>,
    sessions: Arc<SessionStore>,
    token: Option<String>,
    loopback_only: bool,
    stop: watch::Receiver<bool>,
}

pub struct McpServer {
    pub address: SocketAddr,
    pub task: JoinHandle<Result<(), String>>,
    notifier_task: JoinHandle<()>,
    config: McpConfig,
    token: Option<String>,
    stop: watch::Sender<bool>,
    sessions: Arc<SessionStore>,
}

impl McpServer {
    pub(crate) async fn active_sessions(&self) -> usize {
        self.sessions.len().await
    }

    pub(crate) async fn stop(self) {
        let _ = self.stop.send(true);
        self.notifier_task.abort();
        let _ = self.notifier_task.await;
        let mut task = self.task;
        match tokio::time::timeout(STOP_TIMEOUT, &mut task).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(error))) => tracing::warn!(%error, "MCP listener stopped with an error"),
            Ok(Err(error)) => tracing::warn!(%error, "MCP listener task exited unexpectedly"),
            Err(_) => {
                tracing::warn!("MCP connections were still open when the listener stopped");
                task.abort();
                let _ = task.await;
            }
        }
    }
}

impl McpServerHandle for McpServer {
    fn address(&self) -> SocketAddr {
        self.address
    }

    fn active_sessions(&self) -> McpBoxFuture<'_, usize> {
        Box::pin(McpServer::active_sessions(self))
    }

    fn active_tools(&self, config: &AppConfig) -> usize {
        active_tool_count(config)
    }

    fn stop(self: Box<Self>) -> McpBoxFuture<'static, ()> {
        Box::pin(McpServer::stop(*self))
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

pub(crate) fn reconfigure_handle<'a>(
    server: &'a mut Option<Box<dyn McpServerHandle>>,
    config: &'a McpConfig,
    app: Arc<AppState>,
    token: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> McpBoxFuture<'a, Result<(), String>> {
    Box::pin(async move {
        let mut concrete = match server.take() {
            Some(handle) => match handle.into_any().downcast::<McpServer>() {
                Ok(concrete) => Some(*concrete),
                Err(_) => {
                    return Err("Unexpected MCP server handle implementation".into());
                }
            },
            None => None,
        };
        let result = reconfigure(&mut concrete, config, app, token, shutdown).await;
        *server = concrete.map(|srv| Box::new(srv) as Box<dyn McpServerHandle>);
        result
    })
}

pub async fn start(
    config: &McpConfig,
    app: Arc<AppState>,
    token: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> Result<Option<McpServer>, String> {
    if !config.enabled {
        return Ok(None);
    }
    let host: IpAddr = config
        .host
        .parse()
        .map_err(|_| format!("Invalid MCP listen address: {}", config.host))?;
    if (!host.is_loopback() || config.require_token) && token.is_none() {
        return Err("MCP token is required for the configured listener".into());
    }
    let requested = SocketAddr::new(host, config.port);
    let listener = tokio::net::TcpListener::bind(requested)
        .await
        .map_err(|error| format!("Failed to listen for MCP on {requested}: {error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("Failed to read the MCP listen address: {error}"))?;
    let active_token = config.require_token.then_some(token.clone()).flatten();
    let (stop, stop_rx) = watch::channel(false);
    let sessions = Arc::new(SessionStore::new());
    let http_state = McpHttpState {
        app: Arc::clone(&app),
        sessions: Arc::clone(&sessions),
        token: active_token,
        loopback_only: host.is_loopback(),
        stop: stop_rx.clone(),
    };
    let router = Router::new()
        .route(
            "/mcp",
            post(handle_post)
                .get(handle_sse)
                .delete(handle_delete)
                .layer(DefaultBodyLimit::max(MAX_BODY_BYTES)),
        )
        .layer(middleware::from_fn_with_state(
            http_state.clone(),
            end_requests_on_stop,
        ))
        .with_state(http_state);

    let mut core_shutdown = shutdown.clone();
    let mut server_stop = stop_rx.clone();
    let connection_stop = stop.clone();
    let task = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                if !*core_shutdown.borrow() && !*server_stop.borrow() {
                    tokio::select! {
                        _ = core_shutdown.changed() => {}
                        _ = server_stop.changed() => {}
                    }
                }
                let _ = connection_stop.send(true);
            })
            .await
            .map_err(|error| format!("MCP server failed: {error}"))
    });
    let notifier_task = tokio::spawn(run_notifier(app, Arc::clone(&sessions), shutdown, stop_rx));
    tracing::info!(%address, "MCP HTTP server listening");
    Ok(Some(McpServer {
        address,
        task,
        notifier_task,
        config: config.clone(),
        token,
        stop,
        sessions,
    }))
}

pub fn reconfigure<'a>(
    server: &'a mut Option<McpServer>,
    config: &'a McpConfig,
    app: Arc<AppState>,
    token: Option<String>,
    shutdown: watch::Receiver<bool>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
    Box::pin(async move {
        if !config.enabled {
            if let Some(previous) = server.take() {
                previous.stop().await;
            }
            return Ok(());
        }

        let stop_first = server
            .as_ref()
            .is_some_and(|current| current.config.port == config.port);
        if !stop_first {
            let candidate = start(config, app, token, shutdown)
                .await?
                .expect("enabled MCP returns a server");
            if let Some(previous) = server.replace(candidate) {
                previous.stop().await;
            }
            return Ok(());
        }

        let previous = server.take().expect("stop-first requires a server");
        let previous_config = previous.config.clone();
        let previous_token = previous.token.clone();
        previous.stop().await;
        match start(config, Arc::clone(&app), token, shutdown.clone()).await {
            Ok(Some(candidate)) => {
                *server = Some(candidate);
                Ok(())
            }
            Ok(None) => unreachable!("enabled MCP returns a server"),
            Err(error) => match start(&previous_config, app, previous_token, shutdown).await {
                Ok(Some(restored)) => {
                    *server = Some(restored);
                    Err(error)
                }
                Ok(None) => unreachable!("previous MCP configuration was enabled"),
                Err(recovery) => Err(format!(
                    "{error}; previous listener could not be restored: {recovery}"
                )),
            },
        }
    })
}

async fn run_notifier(
    app: Arc<AppState>,
    sessions: Arc<SessionStore>,
    mut core_shutdown: watch::Receiver<bool>,
    mut server_stop: watch::Receiver<bool>,
) {
    let mut room_rx = app.content.room_context.subscribe();
    let mut events_rx = app.integrations.domain_events.subscribe();
    let mut config_rx = app.config.config_changed.subscribe();
    let mut features_rx = app.config.features_tx.subscribe();
    let mut capture_rx = app.capture.subscribe_capture_requested();

    let mut subtitle_pending = false;
    let subtitle_timer = tokio::time::sleep(Duration::from_secs(86400));
    tokio::pin!(subtitle_timer);

    loop {
        tokio::select! {
            _ = core_shutdown.changed() => break,
            _ = server_stop.changed() => break,
            res = room_rx.changed() => {
                if res.is_err() { break; }
                if is_read_allowed(&app) {
                    let note = resource_updated_json("vrcs://context/room");
                    sessions.broadcast_notification(&note, Some("vrcs://context/room")).await;
                }
            }
            res = config_rx.changed() => {
                if res.is_err() { break; }
                if is_read_allowed(&app) {
                    let settings_note = resource_updated_json("vrcs://settings/current");
                    sessions.broadcast_notification(&settings_note, Some("vrcs://settings/current")).await;
                    let glossary_note = resource_updated_json("vrcs://glossaries/active");
                    sessions.broadcast_notification(&glossary_note, Some("vrcs://glossaries/active")).await;
                }
                let tools_note = json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/tools/list_changed"
                }).to_string();
                sessions.broadcast_notification(&tools_note, None).await;
                let resources_note = json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/resources/list_changed"
                }).to_string();
                sessions.broadcast_notification(&resources_note, None).await;
            }
            res = features_rx.changed() => {
                if res.is_err() { break; }
                let tools_note = json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/tools/list_changed"
                }).to_string();
                sessions.broadcast_notification(&tools_note, None).await;
                let resources_note = json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/resources/list_changed"
                }).to_string();
                sessions.broadcast_notification(&resources_note, None).await;
            }
            res = capture_rx.changed() => {
                if res.is_err() { break; }
                if is_read_allowed(&app) {
                    let note = resource_updated_json("vrcs://status/runtime");
                    sessions.broadcast_notification(&note, Some("vrcs://status/runtime")).await;
                }
            }
            event = events_rx.recv() => {
                match event {
                    Ok(ev) if matches!(ev.event_type.as_str(), "asr.final" | "translation.completed") => {
                        if !subtitle_pending {
                            subtitle_pending = true;
                            subtitle_timer.as_mut().reset(tokio::time::Instant::now() + SUBTITLE_NOTIFY_DEBOUNCE);
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        if !subtitle_pending {
                            subtitle_pending = true;
                            subtitle_timer.as_mut().reset(tokio::time::Instant::now() + SUBTITLE_NOTIFY_DEBOUNCE);
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = &mut subtitle_timer, if subtitle_pending => {
                subtitle_pending = false;
                if is_read_allowed(&app) {
                    let note = resource_updated_json("vrcs://conversations/active/subtitles");
                    sessions.broadcast_notification(&note, Some("vrcs://conversations/active/subtitles")).await;
                }
            }
        }
    }
}

fn resource_updated_json(uri: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/resources/updated",
        "params": { "uri": uri }
    })
    .to_string()
}

/// Keeps a stopped server from acting on requests: the caller of `McpServer::stop` may be revoking
/// a token or permission, and may hold the locks that an in-flight tool call is waiting for.
async fn end_requests_on_stop(
    State(state): State<McpHttpState>,
    request: Request,
    next: Next,
) -> Response {
    let mut stop = state.stop;
    let stopping = || {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "MCP server is stopping" })),
        )
            .into_response()
    };
    if *stop.borrow() {
        return stopping();
    }
    let grace_elapsed = async move {
        let _ = stop.wait_for(|stopped| *stopped).await;
        tokio::time::sleep(STOP_GRACE).await;
    };
    tokio::select! {
        response = next.run(request) => response,
        () = grace_elapsed => stopping(),
    }
}

fn verify_request_security(state: &McpHttpState, headers: &HeaderMap) -> Option<Response> {
    if headers.contains_key(header::ORIGIN) {
        return Some(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "Browser Origin requests to MCP are forbidden" })),
            )
                .into_response(),
        );
    }
    if state.loopback_only
        && let Some(host_val) = headers.get(header::HOST).and_then(|v| v.to_str().ok())
        && !is_loopback_host_header(host_val)
    {
        return Some(
            (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "Invalid Host header for loopback MCP server" })),
            )
                .into_response(),
        );
    }
    if let Some(expected) = state.token.as_deref() {
        let supplied = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .unwrap_or("");
        if !token_eq(supplied, expected) {
            return Some(
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "Unauthorized" })),
                )
                    .into_response(),
            );
        }
    }
    None
}

fn is_loopback_host_header(raw: &str) -> bool {
    let trimmed = raw.trim();
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
}

fn token_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |difference, (left, right)| difference | (left ^ right))
        == 0
}

async fn handle_post(
    State(state): State<McpHttpState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Some(rejection) = verify_request_security(&state, &headers) {
        return rejection;
    }
    let session_id = headers
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(sid) = session_id
        && !state.sessions.touch(sid).await
    {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Unknown or expired MCP session" })),
        )
            .into_response();
    }

    match protocol::handle_jsonrpc_message(&state.app, &state.sessions, session_id, body).await {
        Ok(outcome) => {
            let mut response = match outcome.response {
                Some(payload) => (StatusCode::OK, Json(payload)).into_response(),
                None => StatusCode::ACCEPTED.into_response(),
            };
            if let Some(new_sid) = outcome.created_session_id
                && let Ok(val) = HeaderValue::from_str(&new_sid)
            {
                response.headers_mut().insert(SESSION_HEADER, val);
            }
            response
        }
        Err((code, message)) => (
            StatusCode::BAD_REQUEST,
            Json(protocol::jsonrpc_error(Value::Null, code, message)),
        )
            .into_response(),
    }
}

async fn handle_sse(State(state): State<McpHttpState>, headers: HeaderMap) -> Response {
    if let Some(rejection) = verify_request_security(&state, &headers) {
        return rejection;
    }
    let Some(sid) = headers
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing Mcp-Session-Id header" })),
        )
            .into_response();
    };
    let Some(rx) = state.sessions.attach_sse(sid).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Unknown or expired MCP session" })),
        )
            .into_response();
    };

    let mapped = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|payload| {
            (
                Ok::<Event, Infallible>(Event::default().event("message").data(payload)),
                rx,
            )
        })
    });
    // Clients keep this stream open indefinitely, so graceful shutdown has to end it.
    let mut stop = state.stop.clone();
    let mapped = mapped.take_until(async move {
        let _ = stop.wait_for(|stopped| *stopped).await;
    });
    Sse::new(mapped)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn handle_delete(State(state): State<McpHttpState>, headers: HeaderMap) -> Response {
    if let Some(rejection) = verify_request_security(&state, &headers) {
        return rejection;
    }
    let Some(sid) = headers
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if state.sessions.remove(sid).await {
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}
