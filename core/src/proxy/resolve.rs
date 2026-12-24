use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use percent_encoding::percent_decode_str;
use reqwest::Url;

pub(crate) const HTTP_PROXY_ENV_VARS: [&str; 2] = ["HTTP_PROXY", "http_proxy"];
pub(crate) const HTTPS_PROXY_ENV_VARS: [&str; 2] = ["HTTPS_PROXY", "https_proxy"];
pub(crate) const ALL_PROXY_ENV_VARS: [&str; 2] = ["ALL_PROXY", "all_proxy"];
pub(crate) const NO_PROXY_ENV_VARS: [&str; 2] = ["NO_PROXY", "no_proxy"];

#[derive(Debug, Default)]
pub(super) struct ProxyEnv {
    pub(super) http_proxy: Option<String>,
    pub(super) https_proxy: Option<String>,
    pub(super) all_proxy: Option<String>,
    pub(super) no_proxy: Option<String>,
}

impl ProxyEnv {
    pub(super) fn from_process() -> Self {
        Self {
            http_proxy: read_non_empty_env(&HTTP_PROXY_ENV_VARS),
            https_proxy: read_non_empty_env(&HTTPS_PROXY_ENV_VARS),
            all_proxy: read_non_empty_env(&ALL_PROXY_ENV_VARS),
            no_proxy: read_non_empty_env(&NO_PROXY_ENV_VARS),
        }
    }

    pub(super) fn proxy_hosts(&self) -> Vec<String> {
        [
            self.http_proxy.as_deref(),
            self.https_proxy.as_deref(),
            self.all_proxy.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter_map(|raw| parse_proxy_url(raw, "http"))
        .filter_map(|url| url.host_str().map(normalize_host))
        .collect()
    }
}

pub(super) fn resolve_proxy_inner(
    scheme: &str,
    host: &str,
    port: Option<u16>,
    env: &ProxyEnv,
    system_proxy: Option<Url>,
) -> Option<Url> {
    // Loopback targets always connect directly so local services (core, Anki, VRCX,
    // OSCQuery, managed local models) never break when a system proxy is toggled on.
    if is_loopback_host(host) {
        return None;
    }

    if let Some(no_proxy) = env.no_proxy.as_deref()
        && matches_no_proxy(host, port, no_proxy)
    {
        return None;
    }

    let is_secure = matches!(scheme, "https" | "wss");
    let env_candidate = if is_secure {
        env.https_proxy.as_deref().or(env.all_proxy.as_deref())
    } else {
        env.http_proxy.as_deref().or(env.all_proxy.as_deref())
    };

    if let Some(raw) = env_candidate
        && let Some(parsed) = parse_proxy_url(raw, "http")
    {
        return Some(parsed);
    }

    system_proxy
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    let bare = normalize_host(host);
    if bare == "localhost" || bare.ends_with(".localhost") {
        return true;
    }
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback(),
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
        Err(_) => false,
    }
}

pub(super) fn normalize_host(host: &str) -> String {
    strip_ipv6_brackets(host.trim())
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

pub(super) fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host)
}

pub(super) fn parse_proxy_url(raw: &str, default_scheme: &str) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let normalized = if let Some((scheme, rest)) = trimmed.split_once("://") {
        if scheme.eq_ignore_ascii_case("socks") {
            format!("socks5h://{rest}")
        } else {
            trimmed.to_owned()
        }
    } else {
        format!("{default_scheme}://{trimmed}")
    };

    let mut parsed = Url::parse(&normalized).ok()?;
    parsed.host_str()?;
    if !matches!(
        parsed.scheme(),
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
    ) {
        return None;
    }
    if parsed.port().is_none()
        && matches!(parsed.scheme(), "socks4" | "socks4a" | "socks5" | "socks5h")
    {
        let _ = parsed.set_port(Some(1080));
    }
    Some(parsed)
}

pub(super) fn decoded_credentials(proxy_url: &Url) -> Option<(String, String)> {
    if proxy_url.username().is_empty() && proxy_url.password().is_none() {
        return None;
    }
    let user = percent_decode_str(proxy_url.username())
        .decode_utf8_lossy()
        .into_owned();
    let pass = proxy_url
        .password()
        .map(|raw| percent_decode_str(raw).decode_utf8_lossy().into_owned())
        .unwrap_or_default();
    Some((user, pass))
}

pub(super) fn default_port_for_scheme(scheme: &str) -> u16 {
    match scheme {
        "https" | "wss" => 443,
        "socks4" | "socks4a" | "socks5" | "socks5h" | "socks" => 1080,
        _ => 80,
    }
}

pub(super) fn redact_proxy_url(proxy_url: &Url) -> String {
    let host = proxy_url.host_str().unwrap_or("<unknown>");
    let port = proxy_url
        .port_or_known_default()
        .unwrap_or_else(|| default_port_for_scheme(proxy_url.scheme()));
    format!("{}://{}:{}", proxy_url.scheme(), host, port)
}

pub(super) fn matches_no_proxy(host: &str, port: Option<u16>, no_proxy: &str) -> bool {
    no_proxy
        .split(',')
        .any(|rule| matches_bypass_rule(host, port, rule))
}

pub(super) fn matches_bypass_rule(host: &str, port: Option<u16>, raw_rule: &str) -> bool {
    let rule = raw_rule.trim().to_ascii_lowercase();
    if rule.is_empty() {
        return false;
    }
    if rule == "*" {
        return true;
    }

    let target_host = normalize_host(host);
    if rule == "<local>" {
        return is_simple_hostname(&target_host);
    }

    let without_scheme = rule
        .split_once("://")
        .map_or(rule.as_str(), |(_, rest)| rest);

    if without_scheme.contains('/') {
        return matches_cidr(&target_host, without_scheme);
    }

    let (rule_host, rule_port) = split_rule_host_port(without_scheme);
    if let Some(expected_port) = rule_port
        && port != Some(expected_port)
    {
        return false;
    }

    let normalized_rule = strip_ipv6_brackets(rule_host).trim_end_matches('.');
    if normalized_rule.is_empty() {
        return false;
    }
    if normalized_rule.contains('*') {
        return wildcard_match(normalized_rule, &target_host);
    }

    let suffix = normalized_rule.trim_start_matches('.');
    target_host == suffix || target_host.ends_with(&format!(".{suffix}"))
}

pub(super) fn is_simple_hostname(normalized_host: &str) -> bool {
    !normalized_host.contains('.') && !normalized_host.contains(':')
}

fn split_rule_host_port(rule: &str) -> (&str, Option<u16>) {
    if let Some(rest) = rule.strip_prefix('[')
        && let Some((ipv6, tail)) = rest.split_once(']')
    {
        let port = tail
            .strip_prefix(':')
            .and_then(|value| value.parse::<u16>().ok());
        return (ipv6, port);
    }
    if rule.matches(':').count() == 1
        && let Some((host, port_str)) = rule.split_once(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return (host, Some(port));
    }
    (rule, None)
}

fn matches_cidr(target_host: &str, cidr: &str) -> bool {
    let Some((net_str, prefix_str)) = cidr.split_once('/') else {
        return false;
    };
    let Ok(prefix_len) = prefix_str.parse::<u32>() else {
        return false;
    };
    let Ok(target_ip) = target_host.parse::<IpAddr>() else {
        return false;
    };
    let Ok(net_ip) = strip_ipv6_brackets(net_str).parse::<IpAddr>() else {
        return false;
    };

    match (target_ip, net_ip) {
        (IpAddr::V4(t), IpAddr::V4(n)) => ipv4_in_cidr(t, n, prefix_len),
        (IpAddr::V6(t), IpAddr::V6(n)) => ipv6_in_cidr(t, n, prefix_len),
        (IpAddr::V6(t), IpAddr::V4(n)) => t
            .to_ipv4_mapped()
            .is_some_and(|mapped| ipv4_in_cidr(mapped, n, prefix_len)),
        _ => false,
    }
}

fn ipv4_in_cidr(target: Ipv4Addr, network: Ipv4Addr, prefix_len: u32) -> bool {
    if prefix_len > 32 {
        return false;
    }
    let mask = if prefix_len == 0 {
        0
    } else {
        u32::MAX << (32 - prefix_len)
    };
    (u32::from(target) & mask) == (u32::from(network) & mask)
}

fn ipv6_in_cidr(target: Ipv6Addr, network: Ipv6Addr, prefix_len: u32) -> bool {
    if prefix_len > 128 {
        return false;
    }
    let mask = if prefix_len == 0 {
        0
    } else {
        u128::MAX << (128 - prefix_len)
    };
    (u128::from(target) & mask) == (u128::from(network) & mask)
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == text;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let mut remainder = text;

    if let Some(first) = parts.first()
        && !first.is_empty()
    {
        let Some(rest) = remainder.strip_prefix(first) else {
            return false;
        };
        remainder = rest;
    }

    if let Some(last) = parts.last()
        && !last.is_empty()
    {
        let Some(rest) = remainder.strip_suffix(last) else {
            return false;
        };
        remainder = rest;
    }

    if parts.len() <= 2 {
        return true;
    }

    for middle in &parts[1..parts.len() - 1] {
        if middle.is_empty() {
            continue;
        }
        let Some(pos) = remainder.find(middle) else {
            return false;
        };
        remainder = &remainder[pos + middle.len()..];
    }

    true
}

fn read_non_empty_env(names: &[&str]) -> Option<String> {
    for name in names {
        if let Ok(value) = std::env::var(name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}
