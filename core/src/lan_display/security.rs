use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use ring::hmac;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::watch;

use super::{LanDisplayError, LanDisplayResult, LanDisplayState, json_error};

pub(super) const SESSION_COOKIE_NAME: &str = "vrcs_display_session";
pub(super) const COMPANION_HEADER: &str = "x-vrcs-companion";
const SESSION_MAX_AGE_SECONDS: u64 = 30 * 24 * 60 * 60;
const AUTH_RATE_WINDOW: Duration = Duration::from_secs(60);
const AUTH_MAX_FAILED_ATTEMPTS: usize = 5;

struct AuthInner {
    secret: String,
    require_auth: bool,
    environment_override: bool,
    generation: u64,
    qr_token: String,
    access_pin: String,
    cookie_token: String,
}

impl AuthInner {
    fn new(secret: &str, require_auth: bool, environment_override: bool, generation: u64) -> Self {
        let qr_token = derive_qr_token(secret, generation);
        let access_pin = derive_access_pin(secret, generation);
        let cookie_token = derive_cookie_token(secret, generation);
        Self {
            secret: secret.to_string(),
            require_auth,
            environment_override,
            generation,
            qr_token,
            access_pin,
            cookie_token,
        }
    }
}

pub(super) struct AuthManager {
    inner: RwLock<AuthInner>,
    epoch_tx: watch::Sender<u64>,
    failed_attempts: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
}

impl AuthManager {
    pub(super) fn new(
        secret: Option<String>,
        environment_override: bool,
        require_auth: bool,
    ) -> Self {
        let effective_secret =
            secret.unwrap_or_else(crate::app_ops::settings::generate_lan_display_secret);
        let (epoch_tx, _) = watch::channel(1u64);
        Self {
            inner: RwLock::new(AuthInner::new(
                &effective_secret,
                require_auth,
                environment_override,
                1,
            )),
            epoch_tx,
            failed_attempts: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn subscribe_epoch(&self) -> watch::Receiver<u64> {
        self.epoch_tx.subscribe()
    }

    pub(super) fn summary(&self, require_auth: bool) -> (Option<String>, Option<String>, bool) {
        let inner = self.inner.read().expect("LAN display auth lock");
        if require_auth {
            (
                Some(inner.access_pin.clone()),
                Some(inner.qr_token.clone()),
                inner.environment_override,
            )
        } else {
            (None, None, inner.environment_override)
        }
    }

    pub(super) fn rotate(&self, new_secret: String, environment_override: bool) {
        let next_gen = {
            let mut inner = self.inner.write().expect("LAN display auth lock");
            let next_gen = inner.generation.wrapping_add(1);
            let require_auth = inner.require_auth;
            *inner = AuthInner::new(&new_secret, require_auth, environment_override, next_gen);
            next_gen
        };
        self.failed_attempts
            .lock()
            .expect("LAN display rate limit lock")
            .clear();
        let _ = self.epoch_tx.send(next_gen);
    }

    pub(super) fn sync(
        &self,
        secret: Option<String>,
        environment_override: bool,
        require_auth: bool,
    ) {
        let maybe_bump = {
            let mut inner = self.inner.write().expect("LAN display auth lock");
            let auth_escalated = !inner.require_auth && require_auth;
            let next_secret = secret.unwrap_or_else(|| inner.secret.clone());
            let secret_changed = !constant_time_eq(inner.secret.as_bytes(), next_secret.as_bytes());
            if auth_escalated || secret_changed {
                let next_gen = inner.generation.wrapping_add(1);
                *inner = AuthInner::new(&next_secret, require_auth, environment_override, next_gen);
                Some(next_gen)
            } else {
                inner.require_auth = require_auth;
                inner.environment_override = environment_override;
                None
            }
        };
        if let Some(next_gen) = maybe_bump {
            let _ = self.epoch_tx.send(next_gen);
        }
    }

    pub(super) fn is_authenticated(&self, headers: &HeaderMap) -> bool {
        let expected = {
            let inner = self.inner.read().expect("LAN display auth lock");
            inner.cookie_token.clone()
        };
        extract_cookie(headers, SESSION_COOKIE_NAME)
            .is_some_and(|cookie| constant_time_eq(cookie.as_bytes(), expected.as_bytes()))
    }

    fn verify_credential(&self, key: Option<&str>, pin: Option<&str>) -> Option<String> {
        let inner = self.inner.read().expect("LAN display auth lock");
        let matched = if let Some(key) = key.map(str::trim).filter(|s| !s.is_empty()) {
            constant_time_eq(key.as_bytes(), inner.qr_token.as_bytes())
        } else if let Some(pin) = pin {
            let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
            constant_time_eq(digits.as_bytes(), inner.access_pin.as_bytes())
        } else {
            false
        };
        matched.then(|| inner.cookie_token.clone())
    }

    fn check_rate_limit(&self, peer_ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut map = self
            .failed_attempts
            .lock()
            .expect("LAN display rate limit lock");
        let queue = map.entry(peer_ip).or_default();
        while queue
            .front()
            .is_some_and(|ts| now.saturating_duration_since(*ts) >= AUTH_RATE_WINDOW)
        {
            queue.pop_front();
        }
        queue.len() < AUTH_MAX_FAILED_ATTEMPTS
    }

    fn record_failure(&self, peer_ip: IpAddr) {
        let now = Instant::now();
        let mut map = self
            .failed_attempts
            .lock()
            .expect("LAN display rate limit lock");
        if map.len() > 256 {
            map.retain(|_, q| {
                q.back()
                    .is_some_and(|ts| now.saturating_duration_since(*ts) < AUTH_RATE_WINDOW)
            });
        }
        let queue = map.entry(peer_ip).or_default();
        queue.push_back(now);
    }

    fn clear_failures(&self, peer_ip: IpAddr) {
        self.failed_attempts
            .lock()
            .expect("LAN display rate limit lock")
            .remove(&peer_ip);
    }
}

fn hmac_hex(secret: &str, context: &str) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, context.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

fn derive_qr_token(secret: &str, generation: u64) -> String {
    let digest = hmac_hex(secret, &format!("vrcs-lan-display-qr-v1:{generation}"));
    crate::hex_lower(&digest[..16])
}

fn derive_access_pin(secret: &str, generation: u64) -> String {
    let digest = hmac_hex(secret, &format!("vrcs-lan-display-pin-v1:{generation}"));
    let raw = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{raw:06}")
}

fn derive_cookie_token(secret: &str, generation: u64) -> String {
    let digest = hmac_hex(secret, &format!("vrcs-lan-display-cookie-v1:{generation}"));
    format!("g{generation}.{}", crate::hex_lower(digest))
}

pub(super) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for header_val in headers.get_all(header::COOKIE) {
        let Ok(raw) = header_val.to_str() else {
            continue;
        };
        for pair in raw.split(';') {
            if let Some((k, v)) = pair.trim().split_once('=')
                && k.trim() == name
            {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}

pub(super) fn is_valid_host_header(headers: &HeaderMap) -> bool {
    let Some(raw) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let host_only = extract_host_without_port(raw.trim());
    if host_only.is_empty() {
        return false;
    }
    if host_only.eq_ignore_ascii_case("localhost")
        || host_only.to_ascii_lowercase().ends_with(".local")
    {
        return true;
    }
    host_only.parse::<IpAddr>().is_ok()
}

fn extract_host_without_port(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once(']').map_or("", |(ipv6, _)| ipv6)
    } else if let Some((host, port)) = authority.rsplit_once(':')
        && !host.contains(':')
        && port.chars().all(|c| c.is_ascii_digit())
    {
        host
    } else {
        authority
    }
}

pub(super) fn is_same_http_origin(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let expected = format!("http://{}", host.trim());
    origin.trim().eq_ignore_ascii_case(&expected)
}

pub(super) async fn boundary_guard(
    State(state): State<Arc<LanDisplayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let cfg = state.effective_lan_display_config();
    if cfg.allow_private_networks_only && !crate::lan_server::net::is_allowed_lan_ip(peer.ip()) {
        return json_error(
            StatusCode::FORBIDDEN,
            "lan_display.forbidden_network",
            "Connections from public networks are not allowed",
        );
    }
    if !is_valid_host_header(request.headers()) {
        return json_error(
            StatusCode::FORBIDDEN,
            "lan_display.invalid_host",
            "Rejected non-local Host header",
        );
    }
    let method = request.method();
    if !matches!(method, &Method::GET | &Method::HEAD) {
        if !is_same_http_origin(request.headers()) {
            return json_error(
                StatusCode::FORBIDDEN,
                "lan_display.origin_forbidden",
                "Cross-origin requests are not allowed",
            );
        }
        let has_companion_header = request
            .headers()
            .get(COMPANION_HEADER)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim() == "1");
        if !has_companion_header {
            return json_error(
                StatusCode::FORBIDDEN,
                "lan_display.csrf_blocked",
                "Missing companion security header",
            );
        }
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

pub(super) fn ensure_authenticated(
    state: &LanDisplayState,
    headers: &HeaderMap,
) -> LanDisplayResult<()> {
    let cfg = state.effective_lan_display_config();
    if !cfg.require_auth || state.auth.is_authenticated(headers) {
        Ok(())
    } else {
        Err(LanDisplayError::new(
            StatusCode::UNAUTHORIZED,
            "lan_display.unauthorized",
            "Access code authentication is required",
        ))
    }
}

pub(super) fn ensure_chatbox_permission(
    state: &LanDisplayState,
    headers: &HeaderMap,
) -> LanDisplayResult<()> {
    ensure_authenticated(state, headers)?;
    let cfg = state.effective_lan_display_config();
    if !cfg.require_auth {
        return Err(LanDisplayError::new(
            StatusCode::FORBIDDEN,
            "lan_display.auth_required_for_control",
            "Interactive controls are disabled when access code verification is off",
        ));
    }
    if !cfg.permissions.allow_chatbox_send {
        return Err(LanDisplayError::new(
            StatusCode::FORBIDDEN,
            "lan_display.chatbox_disabled",
            "Chatbox sending from the secondary screen is disabled on the host",
        ));
    }
    Ok(())
}

pub(super) fn ensure_translation_control_permission(
    state: &LanDisplayState,
    headers: &HeaderMap,
) -> LanDisplayResult<()> {
    ensure_authenticated(state, headers)?;
    let cfg = state.effective_lan_display_config();
    if !cfg.require_auth {
        return Err(LanDisplayError::new(
            StatusCode::FORBIDDEN,
            "lan_display.auth_required_for_control",
            "Interactive controls are disabled when access code verification is off",
        ));
    }
    if !cfg.permissions.allow_translation_control {
        return Err(LanDisplayError::new(
            StatusCode::FORBIDDEN,
            "lan_display.translation_control_disabled",
            "Translation settings control from the secondary screen is disabled on the host",
        ));
    }
    Ok(())
}

pub(super) async fn auth_status(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
) -> Response {
    let cfg = state.effective_lan_display_config();
    let authenticated = !cfg.require_auth || state.auth.is_authenticated(&headers);
    let mut response = Json(json!({
        "require_auth": cfg.require_auth,
        "authenticated": authenticated,
        "effective_permissions": {
            "allow_chatbox_send": authenticated && cfg.permissions.allow_chatbox_send,
            "allow_translation_control": authenticated && cfg.permissions.allow_translation_control,
        }
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SessionInput {
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    pin: Option<String>,
}

pub(super) async fn create_session(
    State(state): State<Arc<LanDisplayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(input): Json<SessionInput>,
) -> Response {
    let cfg = state.effective_lan_display_config();
    if !cfg.require_auth {
        return Json(json!({ "authenticated": true })).into_response();
    }
    if !state.auth.check_rate_limit(peer.ip()) {
        return json_error(
            StatusCode::TOO_MANY_REQUESTS,
            "lan_display.rate_limited",
            "Too many failed access code attempts; please wait a minute and try again",
        );
    }
    let Some(cookie_token) = state
        .auth
        .verify_credential(input.key.as_deref(), input.pin.as_deref())
    else {
        state.auth.record_failure(peer.ip());
        return json_error(
            StatusCode::UNAUTHORIZED,
            "lan_display.invalid_access_code",
            "Invalid access code or expired QR link",
        );
    };
    state.auth.clear_failures(peer.ip());
    let cookie = format!(
        "{SESSION_COOKIE_NAME}={cookie_token}; Path=/; Max-Age={SESSION_MAX_AGE_SECONDS}; HttpOnly; SameSite=Strict"
    );
    let mut response = Json(json!({ "authenticated": true })).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(cookie_header) = HeaderValue::from_str(&cookie) {
        response
            .headers_mut()
            .insert(header::SET_COOKIE, cookie_header);
    }
    response
}
