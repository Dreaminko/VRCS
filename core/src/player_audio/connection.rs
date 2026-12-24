#[cfg(any(windows, test))]
use std::collections::VecDeque;
use std::net::SocketAddrV4;

#[cfg(any(windows, test))]
pub(super) const MAX_FALLBACK_CHALLENGES: usize = 8;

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

/// Result of correlating an authenticated outbound packet to an engine flow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OutboundFlowResolution {
    /// Primary exact `(local_port, challenge)` match (or new direct flow).
    Exact(FlowKey),
    /// Uniquely bound to an active inbound flow sharing the same `challenge`.
    ChallengeFallback(FlowKey),
    /// Multiple active inbound flows share `challenge`; reject to avoid misbinding.
    Ambiguous,
}

/// Correlates an authenticated outbound packet to a flow key.
///
/// Exact `(local_port, challenge)` matching is always the primary path when
/// that flow has already observed inbound traffic (or when Enhanced Capture
/// Mode is disabled). When `enhanced_capture_mode` is enabled and no inbound
/// traffic has been seen on `exact` yet, binds to the unique active inbound
/// flow sharing `exact.challenge`, rejecting ambiguous matches if two or more
/// active inbound flows share it.
pub(super) fn resolve_outbound_flow<'a>(
    exact: FlowKey,
    exact_has_inbound: bool,
    enhanced_capture_mode: bool,
    active_inbound_keys: impl Iterator<Item = &'a FlowKey>,
) -> OutboundFlowResolution {
    if exact_has_inbound || !enhanced_capture_mode {
        return OutboundFlowResolution::Exact(exact);
    }
    let mut matched: Option<FlowKey> = None;
    for key in active_inbound_keys {
        if key.challenge == exact.challenge {
            if matched.is_some() {
                return OutboundFlowResolution::Ambiguous;
            }
            matched = Some(*key);
        }
    }
    match matched {
        Some(key) => OutboundFlowResolution::ChallengeFallback(key),
        None => OutboundFlowResolution::Exact(exact),
    }
}

/// Tracks a bounded set of recently decrypted inbound session challenges so
/// Windows Enhanced Capture Mode can accept challenge-matched outbound proxy
/// packets while direct VRChat PID outbound packets are absent.
#[cfg(any(windows, test))]
pub(super) struct OutboundFallback {
    enabled: bool,
    stale_after: std::time::Duration,
    challenges: VecDeque<[u8; 4]>,
    last_inbound_decrypted: Option<std::time::Instant>,
    last_direct_outbound: Option<std::time::Instant>,
}

#[cfg(any(windows, test))]
impl OutboundFallback {
    pub(super) fn new(enabled: bool, stale_after: std::time::Duration) -> Self {
        Self {
            enabled,
            stale_after,
            challenges: VecDeque::with_capacity(MAX_FALLBACK_CHALLENGES),
            last_inbound_decrypted: None,
            last_direct_outbound: None,
        }
    }

    pub(super) fn record_direct_outbound(&mut self, now: std::time::Instant) {
        self.last_direct_outbound = Some(now);
    }

    pub(super) fn sync_inbound_challenges(
        &mut self,
        challenges: &[[u8; 4]],
        last_inbound_decrypted: Option<std::time::Instant>,
    ) {
        self.challenges.clear();
        let start = challenges.len().saturating_sub(MAX_FALLBACK_CHALLENGES);
        for &challenge in &challenges[start..] {
            if !self.challenges.contains(&challenge) {
                self.challenges.push_back(challenge);
            }
        }
        self.last_inbound_decrypted = (!self.challenges.is_empty())
            .then_some(last_inbound_decrypted)
            .flatten();
    }

    fn is_fresh(&self, sample: Option<std::time::Instant>, now: std::time::Instant) -> bool {
        sample.is_some_and(|at| now.saturating_duration_since(at) < self.stale_after)
    }

    pub(super) fn is_active(&self, now: std::time::Instant) -> bool {
        self.enabled
            && !self.challenges.is_empty()
            && self.is_fresh(self.last_inbound_decrypted, now)
            && !self.is_fresh(self.last_direct_outbound, now)
    }

    pub(super) fn matches_challenge(&self, challenge: &[u8; 4], now: std::time::Instant) -> bool {
        self.is_active(now) && self.challenges.contains(challenge)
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

    #[test]
    fn resolve_outbound_flow_preserves_primary_and_rejects_ambiguous_fallback() {
        let inbound_a = FlowKey {
            local_port: 53000,
            challenge: [1, 2, 3, 4],
        };
        let inbound_b = FlowKey {
            local_port: 53001,
            challenge: [1, 2, 3, 4],
        };
        let proxy_out = FlowKey {
            local_port: 61234,
            challenge: [1, 2, 3, 4],
        };

        // Disabled mode always stays on exact key.
        assert_eq!(
            resolve_outbound_flow(proxy_out, false, false, [inbound_a].iter()),
            OutboundFlowResolution::Exact(proxy_out)
        );
        // Primary exact match always wins even when multiple flows share challenge.
        assert_eq!(
            resolve_outbound_flow(inbound_a, true, true, [inbound_a, inbound_b].iter()),
            OutboundFlowResolution::Exact(inbound_a)
        );
        // Unique active inbound flow binds via challenge fallback.
        assert_eq!(
            resolve_outbound_flow(proxy_out, false, true, [inbound_a].iter()),
            OutboundFlowResolution::ChallengeFallback(inbound_a)
        );
        // Duplicate active inbound flows with same challenge are rejected as ambiguous.
        assert_eq!(
            resolve_outbound_flow(proxy_out, false, true, [inbound_a, inbound_b].iter()),
            OutboundFlowResolution::Ambiguous
        );
    }

    #[test]
    fn outbound_fallback_bounds_challenges_and_disables_when_direct_resumes() {
        let ttl = Duration::from_secs(5);
        let t0 = Instant::now();
        let mut fallback = OutboundFallback::new(true, ttl);
        assert!(!fallback.is_active(t0));

        // Feed 10 distinct challenges; only the most recent 8 are kept.
        let challenges: Vec<[u8; 4]> = (0u8..10).map(|i| [i, 0, 0, 1]).collect();
        fallback.sync_inbound_challenges(&challenges, Some(t0));
        assert!(fallback.is_active(t0));
        assert!(!fallback.matches_challenge(&challenges[0], t0));
        assert!(!fallback.matches_challenge(&challenges[1], t0));
        assert!(fallback.matches_challenge(&challenges[2], t0));
        assert!(fallback.matches_challenge(&challenges[9], t0));

        // Direct outbound packet immediately disables fallback.
        fallback.record_direct_outbound(t0);
        assert!(!fallback.is_active(t0));
        assert!(!fallback.matches_challenge(&challenges[9], t0));

        // Once direct outbound goes stale while inbound is still fresh, fallback re-activates.
        let t1 = t0 + ttl + Duration::from_millis(1);
        fallback.sync_inbound_challenges(&[challenges[9]], Some(t1));
        assert!(fallback.is_active(t1));
        assert!(fallback.matches_challenge(&challenges[9], t1));
    }

    #[test]
    fn direct_connection_disables_fallback_and_narrows_interface_tracker() {
        let ttl = Duration::from_secs(5);
        let t0 = Instant::now();
        let nic = Ipv4Addr::new(192, 168, 1, 10);
        let challenge = [0x11, 0x22, 0x33, 0x44];

        let mut tracker = InterfaceTracker::new(ttl);
        let mut fallback = OutboundFallback::new(true, ttl);

        // Normal direct inbound + direct outbound on the same NIC.
        tracker.record(nic, true, t0);
        fallback.sync_inbound_challenges(&[challenge], Some(t0));
        assert!(fallback.is_active(t0));

        tracker.record(nic, false, t0 + Duration::from_millis(10));
        fallback.record_direct_outbound(t0 + Duration::from_millis(10));

        let t1 = t0 + Duration::from_millis(20);
        assert!(!fallback.is_active(t1));
        assert!(!tracker.needs_interface_rescan(t1));
        assert_eq!(tracker.narrow_target(t1), Some(nic));
    }
}
