#[cfg(any(windows, target_os = "macos"))]
use std::sync::{Mutex, OnceLock};
#[cfg(any(windows, target_os = "macos"))]
use std::time::{Duration, Instant};

use reqwest::Url;

#[cfg(any(windows, target_os = "macos", test))]
use super::resolve::{is_simple_hostname, matches_bypass_rule, normalize_host, parse_proxy_url};

#[cfg(any(windows, target_os = "macos"))]
const SYSTEM_PROXY_CACHE_TTL: Duration = Duration::from_millis(1500);

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Debug, Clone, Default)]
pub(super) struct SystemProxySnapshot {
    pub(super) http: Option<Url>,
    pub(super) https: Option<Url>,
    pub(super) socks: Option<Url>,
    pub(super) bypass_rules: Vec<String>,
    pub(super) exclude_simple_hostnames: bool,
}

#[cfg(any(windows, target_os = "macos", test))]
impl SystemProxySnapshot {
    pub(super) fn resolve(&self, scheme: &str, host: &str, port: Option<u16>) -> Option<Url> {
        let normalized_host = normalize_host(host);
        if self.exclude_simple_hostnames && is_simple_hostname(&normalized_host) {
            return None;
        }
        if self
            .bypass_rules
            .iter()
            .any(|rule| matches_bypass_rule(host, port, rule))
        {
            return None;
        }

        let is_secure = matches!(scheme, "https" | "wss");
        if is_secure {
            self.https
                .clone()
                .or_else(|| self.http.clone())
                .or_else(|| self.socks.clone())
        } else {
            self.http.clone().or_else(|| self.socks.clone())
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn proxy_hosts(&self) -> Vec<String> {
        [self.http.as_ref(), self.https.as_ref(), self.socks.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|url| url.host_str().map(normalize_host))
            .collect()
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn cached_snapshot() -> SystemProxySnapshot {
    static CACHE: OnceLock<Mutex<Option<(Instant, SystemProxySnapshot)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let now = Instant::now();
    if let Ok(guard) = cache.lock()
        && let Some((captured_at, snapshot)) = guard.as_ref()
        && now.saturating_duration_since(*captured_at) < SYSTEM_PROXY_CACHE_TTL
    {
        return snapshot.clone();
    }

    let fresh = read_platform_snapshot();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((now, fresh.clone()));
    }
    fresh
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn resolve_system_proxy(scheme: &str, host: &str, port: Option<u16>) -> Option<Url> {
    cached_snapshot().resolve(scheme, host, port)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn resolve_system_proxy(_scheme: &str, _host: &str, _port: Option<u16>) -> Option<Url> {
    None
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn active_system_proxy_hosts() -> Vec<String> {
    cached_snapshot().proxy_hosts()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn active_system_proxy_hosts() -> Vec<String> {
    Vec::new()
}

#[cfg(any(windows, test))]
pub(super) fn parse_windows_proxy_snapshot(
    server: &str,
    override_list: Option<&str>,
) -> SystemProxySnapshot {
    let mut snapshot = SystemProxySnapshot::default();
    if let Some(overrides) = override_list {
        snapshot.bypass_rules = overrides
            .split(';')
            .map(str::trim)
            .filter(|rule| !rule.is_empty())
            .map(str::to_owned)
            .collect();
    }

    let trimmed = server.trim();
    if trimmed.is_empty() {
        return snapshot;
    }

    if !trimmed.contains('=') {
        let parsed = parse_proxy_url(trimmed, "http");
        snapshot.http = parsed.clone();
        snapshot.https = parsed;
        return snapshot;
    }

    for part in trimmed.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "http" => snapshot.http = parse_proxy_url(value, "http"),
            "https" => snapshot.https = parse_proxy_url(value, "http"),
            "socks" | "socks5" => snapshot.socks = parse_proxy_url(value, "socks5h"),
            _ => {}
        }
    }

    snapshot
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn format_host_port(host: &str, port: Option<u16>) -> Option<String> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return None;
    }
    let formatted_host = if trimmed.contains(':') && !trimmed.starts_with('[') {
        format!("[{trimmed}]")
    } else {
        trimmed.to_owned()
    };
    Some(match port.filter(|value| *value > 0) {
        Some(port) => format!("{formatted_host}:{port}"),
        None => formatted_host,
    })
}

#[cfg(windows)]
fn read_platform_snapshot() -> SystemProxySnapshot {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn encode_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn query_dword(hkey: HKEY, name: &str) -> Option<u32> {
        let wide_name = encode_wide(name);
        let mut value_type = REG_VALUE_TYPE::default();
        let mut buf = [0u8; 4];
        let mut size = buf.len() as u32;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut value_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status == ERROR_SUCCESS && value_type == REG_DWORD && size == 4 {
            Some(u32::from_le_bytes(buf))
        } else {
            None
        }
    }

    fn query_string(hkey: HKEY, name: &str) -> Option<String> {
        let wide_name = encode_wide(name);
        let mut value_type = REG_VALUE_TYPE::default();
        let mut size: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut value_type),
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS
            || size == 0
            || (value_type != REG_SZ && value_type != REG_EXPAND_SZ)
        {
            return None;
        }

        let mut buf = vec![0u8; size as usize];
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut value_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(size as usize);

        let utf16: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&chunk| u16::from_le_bytes(chunk))
            .collect();
        let text = String::from_utf16_lossy(&utf16);
        let trimmed = text.trim_end_matches('\0').trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    let subkey = encode_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return SystemProxySnapshot::default();
    }
    let _guard = RegKeyGuard(hkey);

    if query_dword(hkey, "ProxyEnable") != Some(1) {
        return SystemProxySnapshot::default();
    }

    let Some(server) = query_string(hkey, "ProxyServer") else {
        return SystemProxySnapshot::default();
    };
    let override_list = query_string(hkey, "ProxyOverride");
    parse_windows_proxy_snapshot(&server, override_list.as_deref())
}

#[cfg(target_os = "macos")]
fn read_platform_snapshot() -> SystemProxySnapshot {
    use system_configuration::core_foundation::array::CFArray;
    use system_configuration::core_foundation::base::{CFType, TCFType};
    use system_configuration::core_foundation::dictionary::CFDictionary;
    use system_configuration::core_foundation::number::CFNumber;
    use system_configuration::core_foundation::string::{CFString, CFStringRef};
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;
    use system_configuration::sys::schema_definitions::{
        kSCPropNetProxiesExceptionsList, kSCPropNetProxiesExcludeSimpleHostnames,
        kSCPropNetProxiesHTTPEnable, kSCPropNetProxiesHTTPPort, kSCPropNetProxiesHTTPProxy,
        kSCPropNetProxiesHTTPSEnable, kSCPropNetProxiesHTTPSPort, kSCPropNetProxiesHTTPSProxy,
        kSCPropNetProxiesSOCKSEnable, kSCPropNetProxiesSOCKSPort, kSCPropNetProxiesSOCKSProxy,
    };

    fn parse_entry(
        map: &CFDictionary<CFString, CFType>,
        enable_key: CFStringRef,
        host_key: CFStringRef,
        port_key: CFStringRef,
        default_scheme: &str,
    ) -> Option<Url> {
        let enabled = map
            .find(enable_key)
            .and_then(|value| value.downcast::<CFNumber>())
            .and_then(|value| value.to_i32())
            .unwrap_or(0)
            == 1;
        if !enabled {
            return None;
        }
        let host = map
            .find(host_key)
            .and_then(|value| value.downcast::<CFString>())
            .map(|value| value.to_string())?;
        let port = map
            .find(port_key)
            .and_then(|value| value.downcast::<CFNumber>())
            .and_then(|value| value.to_i32())
            .and_then(|value| u16::try_from(value).ok());
        let formatted = format_host_port(&host, port)?;
        parse_proxy_url(&formatted, default_scheme)
    }

    let Some(store) = SCDynamicStoreBuilder::new("vrcs-proxy").build() else {
        return SystemProxySnapshot::default();
    };
    let Some(proxies) = store.get_proxies() else {
        return SystemProxySnapshot::default();
    };

    let exclude_simple_hostnames = proxies
        .find(unsafe { kSCPropNetProxiesExcludeSimpleHostnames })
        .and_then(|value| value.downcast::<CFNumber>())
        .and_then(|value| value.to_i32())
        .unwrap_or(0)
        == 1;

    let mut bypass_rules = Vec::new();
    if let Some(list) = proxies
        .find(unsafe { kSCPropNetProxiesExceptionsList })
        .and_then(|value| value.downcast::<CFArray>())
    {
        for ptr in list.iter() {
            if ptr.is_null() {
                continue;
            }
            let item = unsafe { CFType::wrap_under_get_rule(*ptr) };
            if let Some(rule) = item.downcast::<CFString>() {
                let text = rule.to_string();
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    bypass_rules.push(trimmed.to_owned());
                }
            }
        }
    }

    SystemProxySnapshot {
        http: parse_entry(
            &proxies,
            unsafe { kSCPropNetProxiesHTTPEnable },
            unsafe { kSCPropNetProxiesHTTPProxy },
            unsafe { kSCPropNetProxiesHTTPPort },
            "http",
        ),
        https: parse_entry(
            &proxies,
            unsafe { kSCPropNetProxiesHTTPSEnable },
            unsafe { kSCPropNetProxiesHTTPSProxy },
            unsafe { kSCPropNetProxiesHTTPSPort },
            "http",
        ),
        socks: parse_entry(
            &proxies,
            unsafe { kSCPropNetProxiesSOCKSEnable },
            unsafe { kSCPropNetProxiesSOCKSProxy },
            unsafe { kSCPropNetProxiesSOCKSPort },
            "socks5h",
        ),
        bypass_rules,
        exclude_simple_hostnames,
    }
}
