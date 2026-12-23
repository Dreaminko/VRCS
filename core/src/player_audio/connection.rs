use std::net::SocketAddrV4;

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(super) struct Connection {
    pub local: SocketAddrV4,
    pub remote: SocketAddrV4,
    pub challenge: [u8; 4],
}

/// Flow identity resilient to asymmetric NAT / virtual-adapter IP rewrites:
/// the local UDP port belongs exclusively to VRChat, and `challenge` is the
/// 4-byte Photon session salt authenticated in every datagram's AEAD AAD.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct FlowKey {
    pub local_port: u16,
    pub challenge: [u8; 4],
}

impl Connection {
    pub(super) fn flow_key(&self) -> FlowKey {
        FlowKey {
            local_port: self.local.port(),
            challenge: self.challenge,
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Debug)]
pub(super) struct Datagram {
    pub connection: Connection,
    pub incoming: bool,
    pub payload: Vec<u8>,
    pub at: std::time::Instant,
}

/// Tracks per-direction Photon activity on Windows raw-capture interfaces so a
/// single-direction stream (e.g. inbound only under a proxy/accelerator) never
/// locks out other interfaces that carry the missing direction.
#[cfg(any(windows, test))]
pub(super) struct InterfaceTracker {
    stale_after: std::time::Duration,
    last_inbound: Option<(std::net::Ipv4Addr, std::time::Instant)>,
    last_outbound: Option<(std::net::Ipv4Addr, std::time::Instant)>,
}

#[cfg(any(windows, test))]
impl InterfaceTracker {
    pub(super) fn new(stale_after: std::time::Duration) -> Self {
        Self {
            stale_after,
            last_inbound: None,
            last_outbound: None,
        }
    }

    pub(super) fn record(
        &mut self,
        ip: std::net::Ipv4Addr,
        incoming: bool,
        now: std::time::Instant,
    ) {
        if incoming {
            self.last_inbound = Some((ip, now));
        } else {
            self.last_outbound = Some((ip, now));
        }
    }

    fn fresh(
        &self,
        sample: Option<(std::net::Ipv4Addr, std::time::Instant)>,
        now: std::time::Instant,
    ) -> Option<std::net::Ipv4Addr> {
        sample.and_then(|(ip, at)| {
            (now.saturating_duration_since(at) < self.stale_after).then_some(ip)
        })
    }

    /// Returns true when either direction has not been seen within `stale_after`,
    /// signalling that all interfaces should stay open / be re-enumerated.
    pub(super) fn needs_interface_rescan(&self, now: std::time::Instant) -> bool {
        self.fresh(self.last_inbound, now).is_none()
            || self.fresh(self.last_outbound, now).is_none()
    }

    /// Only narrow raw sockets to a single interface once BOTH inbound and
    /// outbound Photon packets have recently arrived on that same interface.
    pub(super) fn narrow_target(&self, now: std::time::Instant) -> Option<std::net::Ipv4Addr> {
        let inbound_ip = self.fresh(self.last_inbound, now)?;
        let outbound_ip = self.fresh(self.last_outbound, now)?;
        (inbound_ip == outbound_ip).then_some(inbound_ip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use std::time::{Duration, Instant};

    #[test]
    fn flow_key_matches_across_asymmetric_local_and_remote_ips() {
        let outbound = Connection {
            local: "198.18.0.1:53000".parse().unwrap(),
            remote: "198.18.0.2:27002".parse().unwrap(),
            challenge: [1, 2, 3, 4],
        };
        let inbound = Connection {
            local: "192.168.1.5:53000".parse().unwrap(),
            remote: "34.120.1.2:27002".parse().unwrap(),
            challenge: [1, 2, 3, 4],
        };
        assert_eq!(outbound.flow_key(), inbound.flow_key());
        let other = Connection {
            challenge: [5, 6, 7, 8],
            ..inbound
        };
        assert_ne!(outbound.flow_key(), other.flow_key());
    }

    #[test]
    fn interface_tracker_requires_both_directions_on_same_ip_before_narrowing() {
        let ttl = Duration::from_secs(5);
        let mut tracker = InterfaceTracker::new(ttl);
        let t0 = Instant::now();
        let nic_a = Ipv4Addr::new(192, 168, 1, 10);
        let nic_b = Ipv4Addr::new(198, 18, 0, 1);

        assert!(tracker.needs_interface_rescan(t0));
        assert_eq!(tracker.narrow_target(t0), None);

        // Inbound-only traffic must NOT lock to nic_a.
        tracker.record(nic_a, true, t0);
        assert!(tracker.needs_interface_rescan(t0));
        assert_eq!(tracker.narrow_target(t0), None);

        // Asymmetric routing (inbound on A, outbound on B) keeps both open
        // without triggering constant rescans.
        tracker.record(nic_b, false, t0);
        assert!(!tracker.needs_interface_rescan(t0));
        assert_eq!(tracker.narrow_target(t0), None);

        // Symmetric bidirectional traffic on nic_b allows narrowing to nic_b.
        tracker.record(nic_b, true, t0 + Duration::from_millis(100));
        assert!(!tracker.needs_interface_rescan(t0 + Duration::from_millis(100)));
        assert_eq!(
            tracker.narrow_target(t0 + Duration::from_millis(100)),
            Some(nic_b)
        );

        // If outbound stalls while inbound continues, rescan re-opens other NICs.
        let t_stale = t0 + ttl + Duration::from_millis(1);
        tracker.record(nic_b, true, t_stale);
        assert!(tracker.needs_interface_rescan(t_stale));
        assert_eq!(tracker.narrow_target(t_stale), None);
    }
}
