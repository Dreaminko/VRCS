//! Cross-platform system proxy and environment proxy resolution for HTTP and WebSocket clients.

mod platform;
mod resolve;
mod tunnel;

#[cfg(test)]
mod tests;

use reqwest::Url;

#[cfg(test)]
pub(crate) use resolve::{
    ALL_PROXY_ENV_VARS, HTTP_PROXY_ENV_VARS, HTTPS_PROXY_ENV_VARS, NO_PROXY_ENV_VARS,
};
pub(crate) use tunnel::{ProxyWebSocket, connect_websocket};

/// Dynamic proxy callback for `reqwest::Proxy::custom`.
pub(crate) fn resolve_http_proxy(url: &Url) -> Option<Url> {
    let proxy = resolve_proxy_for_url(url)?;
    matches!(
        proxy.scheme(),
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
    )
    .then_some(proxy)
}

/// Resolves the active proxy URL for an outbound HTTP or WebSocket target URL.
pub(crate) fn resolve_proxy_for_url(url: &Url) -> Option<Url> {
    let host = url.host_str()?;
    let port = url.port_or_known_default();
    let env = resolve::ProxyEnv::from_process();
    let system_proxy = platform::resolve_system_proxy(url.scheme(), host, port);
    resolve::resolve_proxy_inner(url.scheme(), host, port, &env, system_proxy)
}

/// Reports whether `host` matches a currently configured environment or system proxy host.
///
/// Used by SSRF-guarded HTTP clients (such as remote glossary subscriptions) so connecting
/// to a local or LAN proxy host is not mistakenly rejected by target-host IP filtering.
pub(crate) fn is_active_proxy_host(host: &str) -> bool {
    let normalized = resolve::normalize_host(host);
    if normalized.is_empty() {
        return false;
    }
    let env = resolve::ProxyEnv::from_process();
    if env.proxy_hosts().iter().any(|entry| entry == &normalized) {
        return true;
    }
    platform::active_system_proxy_hosts()
        .iter()
        .any(|entry| entry == &normalized)
}
