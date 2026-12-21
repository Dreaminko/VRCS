use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::Serialize;

pub(crate) const MDNS_SERVICE_TYPE: &str = "_vrcs-infer._tcp.local.";

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredLanServer {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub base_url: String,
    pub tls_cert_sha256: String,
    pub caps: Vec<String>,
}

/// Allows loopback, RFC 1918 private ranges, link-local, IPv6 ULA, and
/// CGNAT `100.64.0.0/10` (Tailscale / ZeroTier virtual LANs).
pub(crate) fn is_allowed_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_allowed_lan_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_allowed_lan_ipv4(mapped);
            }
            if v6.is_loopback() {
                return true;
            }
            let first = v6.segments()[0];
            // ULA fc00::/7 or link-local fe80::/10
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

fn is_allowed_lan_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        // 100.64.0.0/10 (RFC 6598 CGNAT — Tailscale / ZeroTier)
        || (o[0] == 100 && (64..=127).contains(&o[1]))
}

pub(crate) fn detect_lan_ipv4_addresses() -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for probe in ["192.0.2.1:80", "10.255.255.255:80"] {
        if let Ok(socket) = UdpSocket::bind("0.0.0.0:0")
            && socket.connect(probe).is_ok()
            && let Ok(local) = socket.local_addr()
            && let IpAddr::V4(v4) = local.ip()
            && !v4.is_loopback()
            && !v4.is_unspecified()
        {
            let s = v4.to_string();
            if seen.insert(s.clone()) {
                out.push(s);
            }
        }
    }
    out
}

pub(crate) struct MdnsAdvertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl MdnsAdvertiser {
    pub(crate) fn start(
        node_name: &str,
        port: u16,
        cert_fingerprint: &str,
        caps: &[&str],
    ) -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|e| format!("mDNS daemon failed: {e}"))?;
        let display = if node_name.trim().is_empty() {
            "VRCS LAN Server"
        } else {
            node_name.trim()
        };
        let suffix = &cert_fingerprint[..cert_fingerprint.len().min(8)];
        let instance = format!("vrcs-{suffix}");
        let host = format!("{instance}.local.");
        let ip = detect_lan_ipv4_addresses()
            .into_iter()
            .next()
            .unwrap_or_else(|| "127.0.0.1".into());
        let caps_value = caps.join(",");
        let properties = [
            ("v", "1"),
            ("name", display),
            ("fp", cert_fingerprint),
            ("caps", caps_value.as_str()),
        ];
        let info = ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance,
            &host,
            &ip,
            port,
            &properties[..],
        )
        .map_err(|e| format!("Failed to build mDNS service record: {e}"))?;
        let fullname = info.get_fullname().to_owned();
        daemon
            .register(info)
            .map_err(|e| format!("Failed to register mDNS service: {e}"))?;
        Ok(Self { daemon, fullname })
    }

    pub(crate) fn stop(self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

pub(crate) async fn discover_lan_servers(
    timeout: Duration,
) -> Result<Vec<DiscoveredLanServer>, String> {
    let daemon = ServiceDaemon::new().map_err(|e| format!("mDNS daemon failed: {e}"))?;
    let receiver = daemon
        .browse(MDNS_SERVICE_TYPE)
        .map_err(|e| format!("mDNS browse failed: {e}"))?;
    let deadline = Instant::now() + timeout;
    let mut found: Vec<DiscoveredLanServer> = Vec::new();
    let mut seen_fp = HashSet::new();
    while Instant::now() < deadline {
        let wait = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(wait, receiver.recv_async()).await {
            Ok(Ok(ServiceEvent::ServiceResolved(info))) => {
                let fp = info
                    .get_properties()
                    .get("fp")
                    .map(|p| p.val_str().to_ascii_lowercase())
                    .unwrap_or_default();
                if fp.len() != 64 || !seen_fp.insert(fp.clone()) {
                    continue;
                }
                let name = info
                    .get_properties()
                    .get("name")
                    .map(|p| p.val_str().to_owned())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| info.get_fullname().to_owned());
                let caps = info
                    .get_properties()
                    .get("caps")
                    .map(|p| {
                        p.val_str()
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let addr = info
                    .get_addresses_v4()
                    .iter()
                    .next()
                    .map(|ip| ip.to_string())
                    .or_else(|| info.get_addresses().iter().next().map(|ip| ip.to_string()));
                let Some(host) = addr else { continue };
                let port = info.get_port();
                let url_host = if host.contains(':') {
                    format!("[{host}]")
                } else {
                    host.clone()
                };
                found.push(DiscoveredLanServer {
                    name,
                    host,
                    port,
                    base_url: format!("https://{url_host}:{port}"),
                    tls_cert_sha256: fp,
                    caps,
                });
            }
            Ok(Ok(_)) => {}
            Ok(Err(_)) | Err(_) => break,
        }
    }
    let _ = daemon.stop_browse(MDNS_SERVICE_TYPE);
    let _ = daemon.shutdown();
    Ok(found)
}
