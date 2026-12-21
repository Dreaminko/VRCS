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

fn is_benchmark_or_fake_ip(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    // 198.18.0.0/15 (RFC 2544 benchmark / common TUN Fake-IP pool)
    o[0] == 198 && (o[1] == 18 || o[1] == 19)
}

fn lan_ipv4_priority(v4: Ipv4Addr) -> Option<u8> {
    if v4.is_loopback()
        || v4.is_unspecified()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_broadcast()
        || is_benchmark_or_fake_ip(v4)
    {
        return None;
    }
    let o = v4.octets();
    if o[0] == 192 && o[1] == 168 {
        Some(0)
    } else if o[0] == 10 {
        Some(1)
    } else if o[0] == 172 && (16..=31).contains(&o[1]) {
        Some(2)
    } else if o[0] == 100 && (64..=127).contains(&o[1]) {
        Some(3)
    } else {
        Some(4)
    }
}

pub(crate) fn select_lan_ipv4_addresses(
    candidates: impl IntoIterator<Item = Ipv4Addr>,
) -> Vec<Ipv4Addr> {
    let mut seen = HashSet::new();
    let mut ranked: Vec<(u8, Ipv4Addr)> = candidates
        .into_iter()
        .filter_map(|ip| {
            let priority = lan_ipv4_priority(ip)?;
            seen.insert(ip).then_some((priority, ip))
        })
        .collect();
    ranked.sort_by_key(|(priority, ip)| (*priority, ip.octets()));
    ranked.into_iter().map(|(_, ip)| ip).collect()
}

pub(crate) fn detect_lan_ipv4_addresses() -> Vec<String> {
    let mut candidates = Vec::new();
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            if iface.is_loopback() {
                continue;
            }
            if let IpAddr::V4(v4) = iface.ip() {
                candidates.push(v4);
            }
        }
    }
    if candidates.is_empty() {
        for probe in ["192.168.1.1:80", "10.255.255.255:80", "172.16.0.1:80"] {
            if let Ok(socket) = UdpSocket::bind("0.0.0.0:0")
                && socket.connect(probe).is_ok()
                && let Ok(local) = socket.local_addr()
                && let IpAddr::V4(v4) = local.ip()
            {
                candidates.push(v4);
            }
        }
    }
    select_lan_ipv4_addresses(candidates)
        .into_iter()
        .map(|ip| ip.to_string())
        .collect()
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
            "LAN Server"
        } else {
            node_name.trim()
        };
        let suffix = &cert_fingerprint[..cert_fingerprint.len().min(8)];
        let instance = format!("vrcs-{suffix}");
        let host = format!("{instance}.local.");
        let ips = detect_lan_ipv4_addresses();
        let ip_arg = if ips.is_empty() {
            "127.0.0.1".to_owned()
        } else {
            ips.join(",")
        };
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
            ip_arg.as_str(),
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
                let addr = select_lan_ipv4_addresses(info.get_addresses_v4())
                    .into_iter()
                    .next()
                    .map(|ip| ip.to_string())
                    .or_else(|| {
                        info.get_addresses()
                            .iter()
                            .find(|ip| !ip.is_loopback())
                            .map(|ip| ip.to_string())
                    });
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
