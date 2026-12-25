//! Platform-neutral link-layer framing, BPF filter selection, and backend
//! selection helpers for the opt-in Windows Npcap read-only capture backend.
use std::ffi::CStr;
use std::path::{Path, PathBuf};

pub(super) const DLT_NULL: i32 = 0;
pub(super) const DLT_EN10MB: i32 = 1;
pub(super) const DLT_RAW: i32 = 12;
pub(super) const DLT_LINKTYPE_RAW: i32 = 101;
pub(super) const DLT_LINUX_SLL: i32 = 113;
pub(super) const DLT_IPV4: i32 = 228;

pub(super) const PCAP_IF_LOOPBACK: u32 = 0x0000_0001;

const AF_INET_HOST: u32 = 2;
const ETHERTYPE_IPV4: u16 = 0x0800;
const ETHERTYPE_VLAN_8021Q: u16 = 0x8100;
const ETHERTYPE_VLAN_8021AD: u16 = 0x88a8;

pub(super) const BACKEND_NPCAP: &str = "npcap";
pub(super) const BACKEND_SIO_RCVALL: &str = "sio_rcvall";
pub(super) const BACKEND_SIO_RCVALL_FALLBACK: &str = "sio_rcvall_fallback";

pub(super) fn is_supported_dlt(dlt: i32) -> bool {
    matches!(
        dlt,
        DLT_NULL | DLT_EN10MB | DLT_RAW | DLT_LINKTYPE_RAW | DLT_LINUX_SLL | DLT_IPV4
    )
}

/// Extract the IPv4 packet slice from a captured link-layer frame according to
/// the libpcap/Npcap data link type (`pcap_datalink`).
pub(super) fn extract_ipv4(dlt: i32, frame: &[u8]) -> Option<&[u8]> {
    match dlt {
        DLT_EN10MB => {
            if frame.len() < 14 {
                return None;
            }
            let mut offset = 12usize;
            let mut ethertype = u16::from_be_bytes([frame[offset], frame[offset + 1]]);
            offset += 2;
            let mut vlan_depth = 0usize;
            while matches!(ethertype, ETHERTYPE_VLAN_8021Q | ETHERTYPE_VLAN_8021AD)
                && vlan_depth < 2
            {
                if frame.len() < offset + 4 {
                    return None;
                }
                ethertype = u16::from_be_bytes([frame[offset + 2], frame[offset + 3]]);
                offset += 4;
                vlan_depth += 1;
            }
            if ethertype != ETHERTYPE_IPV4 {
                return None;
            }
            let ip = &frame[offset..];
            (ip.len() >= 20 && (ip[0] >> 4) == 4).then_some(ip)
        }
        DLT_NULL => {
            // Npcap Loopback Adapter uses a 4-byte host-order address family
            // header (AF_INET == 2) immediately followed by the IPv4 header.
            if frame.len() < 24 {
                return None;
            }
            let family = u32::from_ne_bytes([frame[0], frame[1], frame[2], frame[3]]);
            if family != AF_INET_HOST {
                return None;
            }
            let ip = &frame[4..];
            ((ip[0] >> 4) == 4).then_some(ip)
        }
        DLT_RAW | DLT_LINKTYPE_RAW | DLT_IPV4 => {
            (frame.len() >= 20 && (frame[0] >> 4) == 4).then_some(frame)
        }
        DLT_LINUX_SLL => {
            if frame.len() < 16 {
                return None;
            }
            let mut ethertype = u16::from_be_bytes([frame[14], frame[15]]);
            let mut offset = 16usize;
            let mut vlan_depth = 0usize;
            while matches!(ethertype, ETHERTYPE_VLAN_8021Q | ETHERTYPE_VLAN_8021AD)
                && vlan_depth < 2
            {
                if frame.len() < offset + 4 {
                    return None;
                }
                ethertype = u16::from_be_bytes([frame[offset + 2], frame[offset + 3]]);
                offset += 4;
                vlan_depth += 1;
            }
            if ethertype != ETHERTYPE_IPV4 {
                return None;
            }
            let ip = &frame[offset..];
            (ip.len() >= 20 && (ip[0] >> 4) == 4).then_some(ip)
        }
        _ => None,
    }
}

pub(super) fn is_loopback_adapter(flags: u32, name: &str) -> bool {
    (flags & PCAP_IF_LOOPBACK) != 0
        || name.eq_ignore_ascii_case(r"\Device\NPF_Loopback")
        || name.to_ascii_lowercase().contains("loopback")
}

/// Returns a fragment-safe libpcap BPF filter expression.
///
/// - Loopback adapters carry pre-proxy local UDP traffic whose destination port
///   is typically a local proxy/accelerator port (not 27002), so we accept all
///   IPv4 UDP (including fragments).
/// - Non-loopback adapters filter to IPv4 UDP on Photon port 27002 plus any
///   non-first IPv4 UDP fragments (`ip[6:2] & 0x1fff != 0`) so low-MTU TUN /
///   accelerator fragments reach `Ipv4Reassembler`.
pub(super) fn bpf_filter(is_loopback: bool) -> &'static CStr {
    if is_loopback {
        c"ip and udp"
    } else {
        c"ip and udp and (port 27002 or (ip[6:2] & 0x1fff != 0))"
    }
}

/// Returns ordered absolute candidate paths for dynamically loading `wpcap.dll`
/// strictly from the Windows `System32` directory tree.
///
/// Npcap installs `wpcap.dll` and `Packet.dll` into `<System32>\Npcap\` even
/// when WinPcap API-compatible mode is disabled, and WinPcap-compatible
/// installations place `wpcap.dll` directly in `<System32>\`.
pub(super) fn wpcap_candidate_paths(system32_dir: &Path) -> Vec<PathBuf> {
    let mut npcap_path = system32_dir.to_path_buf();
    npcap_path.push("Npcap");
    npcap_path.push("wpcap.dll");

    let mut system32_path = system32_dir.to_path_buf();
    system32_path.push("wpcap.dll");

    vec![npcap_path, system32_path]
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct BackendSelectionReport {
    pub backend_id: &'static str,
    pub fallback_note: Option<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum SelectedBackend<N, S> {
    Npcap(N),
    SioRcvall(S),
}

/// Selects between Npcap (only when `enhanced_capture_mode == true`) and the
/// default `SIO_RCVALL` backend, falling back cleanly to `SIO_RCVALL` with a
/// diagnostic report when Npcap is unavailable.
pub(super) fn select_capture_backend<N, S>(
    enhanced_capture_mode: bool,
    try_npcap: impl FnOnce() -> Result<N, String>,
    open_sio: impl FnOnce() -> Result<S, String>,
) -> Result<(SelectedBackend<N, S>, BackendSelectionReport), String> {
    if !enhanced_capture_mode {
        let sio = open_sio()?;
        return Ok((
            SelectedBackend::SioRcvall(sio),
            BackendSelectionReport {
                backend_id: BACKEND_SIO_RCVALL,
                fallback_note: None,
            },
        ));
    }
    match try_npcap() {
        Ok(npcap) => Ok((
            SelectedBackend::Npcap(npcap),
            BackendSelectionReport {
                backend_id: BACKEND_NPCAP,
                fallback_note: None,
            },
        )),
        Err(npcap_error) => {
            tracing::warn!(
                reason = %npcap_error,
                "Enhanced capture mode: Npcap unavailable, falling back to SIO_RCVALL"
            );
            let sio = open_sio().map_err(|sio_error| {
                format!("{sio_error} (Npcap fallback failed: {npcap_error})")
            })?;
            Ok((
                SelectedBackend::SioRcvall(sio),
                BackendSelectionReport {
                    backend_id: BACKEND_SIO_RCVALL_FALLBACK,
                    fallback_note: Some(npcap_error),
                },
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_audio::helper::packet;
    use std::time::Instant;

    fn ipv4_udp_packet(
        src_ip: [u8; 4],
        dst_ip: [u8; 4],
        src_port: u16,
        dst_port: u16,
        payload: &[u8],
    ) -> Vec<u8> {
        let mut ip = vec![0u8; 28];
        ip[0] = 0x45;
        ip[9] = 17;
        ip[12..16].copy_from_slice(&src_ip);
        ip[16..20].copy_from_slice(&dst_ip);
        ip[20..22].copy_from_slice(&src_port.to_be_bytes());
        ip[22..24].copy_from_slice(&dst_port.to_be_bytes());
        ip[24..26].copy_from_slice(&((payload.len() + 8) as u16).to_be_bytes());
        ip.extend_from_slice(payload);
        let total = ip.len() as u16;
        ip[2..4].copy_from_slice(&total.to_be_bytes());
        ip
    }

    fn ipv4_fragment(ip_id: u16, offset_bytes: usize, more: bool, body: &[u8]) -> Vec<u8> {
        let mut ip = vec![0u8; 20];
        ip[0] = 0x45;
        ip[4..6].copy_from_slice(&ip_id.to_be_bytes());
        let frag = ((offset_bytes / 8) as u16) | if more { 0x2000 } else { 0 };
        ip[6..8].copy_from_slice(&frag.to_be_bytes());
        ip[9] = 17;
        ip[12..16].copy_from_slice(&[192, 168, 1, 10]);
        ip[16..20].copy_from_slice(&[34, 120, 1, 2]);
        ip.extend_from_slice(body);
        let total = ip.len() as u16;
        ip[2..4].copy_from_slice(&total.to_be_bytes());
        ip
    }

    fn ethernet_frame(ethertype: u16, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0u8; 14];
        frame[12..14].copy_from_slice(&ethertype.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    fn vlan_ethernet_frame(tags: &[(u16, u16)], inner_ethertype: u16, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0u8; 12];
        for (tpid, tci) in tags {
            frame.extend_from_slice(&tpid.to_be_bytes());
            frame.extend_from_slice(&tci.to_be_bytes());
        }
        frame.extend_from_slice(&inner_ethertype.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    fn dlt_null_frame(family: u32, payload: &[u8]) -> Vec<u8> {
        let mut frame = family.to_ne_bytes().to_vec();
        frame.extend_from_slice(payload);
        frame
    }

    fn linux_sll_frame(ethertype: u16, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0u8; 16];
        frame[14..16].copy_from_slice(&ethertype.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    #[test]
    fn extract_ipv4_handles_ethernet_vlan_loopback_raw_and_sll_into_ipv4_udp() {
        let mut payload = vec![0u8; 44];
        payload[2] = 1;
        payload[3..7].copy_from_slice(&[1, 2, 3, 4]);
        let ip = ipv4_udp_packet([127, 0, 0, 1], [127, 0, 0, 1], 53000, 10808, &payload);

        // Plain Ethernet (DLT_EN10MB)
        let eth = ethernet_frame(ETHERTYPE_IPV4, &ip);
        let parsed = packet::ipv4_udp(extract_ipv4(DLT_EN10MB, &eth).unwrap()).unwrap();
        assert_eq!(parsed.source.port(), 53000);
        assert_eq!(parsed.destination.port(), 10808);
        assert_eq!(parsed.payload, payload.as_slice());

        // 802.1Q single VLAN and 802.1ad QinQ Ethernet
        let vlan = vlan_ethernet_frame(&[(ETHERTYPE_VLAN_8021Q, 100)], ETHERTYPE_IPV4, &ip);
        let parsed_vlan = packet::ipv4_udp(extract_ipv4(DLT_EN10MB, &vlan).unwrap()).unwrap();
        assert_eq!(parsed_vlan.payload, payload.as_slice());

        let qinq = vlan_ethernet_frame(
            &[(ETHERTYPE_VLAN_8021AD, 200), (ETHERTYPE_VLAN_8021Q, 100)],
            ETHERTYPE_IPV4,
            &ip,
        );
        let parsed_qinq = packet::ipv4_udp(extract_ipv4(DLT_EN10MB, &qinq).unwrap()).unwrap();
        assert_eq!(parsed_qinq.payload, payload.as_slice());

        // Npcap Loopback Adapter (DLT_NULL, AF_INET = 2)
        let loopback = dlt_null_frame(AF_INET_HOST, &ip);
        let parsed_lo = packet::ipv4_udp(extract_ipv4(DLT_NULL, &loopback).unwrap()).unwrap();
        assert_eq!(parsed_lo.source.port(), 53000);
        assert_eq!(parsed_lo.destination.port(), 10808);
        assert_eq!(parsed_lo.payload, payload.as_slice());

        // Raw IPv4 (DLT_RAW / DLT_LINKTYPE_RAW / DLT_IPV4)
        for dlt in [DLT_RAW, DLT_LINKTYPE_RAW, DLT_IPV4] {
            let parsed_raw = packet::ipv4_udp(extract_ipv4(dlt, &ip).unwrap()).unwrap();
            assert_eq!(parsed_raw.payload, payload.as_slice());
        }

        // Linux SLL (DLT_LINUX_SLL)
        let sll = linux_sll_frame(ETHERTYPE_IPV4, &ip);
        let parsed_sll = packet::ipv4_udp(extract_ipv4(DLT_LINUX_SLL, &sll).unwrap()).unwrap();
        assert_eq!(parsed_sll.payload, payload.as_slice());
    }

    #[test]
    fn extract_ipv4_rejects_ipv6_non_ipv4_truncated_and_unknown_dlts() {
        let mut ipv6 = vec![0u8; 40];
        ipv6[0] = 0x60;

        assert!(extract_ipv4(DLT_EN10MB, &[0u8; 13]).is_none());
        assert!(extract_ipv4(DLT_EN10MB, &ethernet_frame(0x86dd, &ipv6)).is_none());
        assert!(extract_ipv4(DLT_EN10MB, &ethernet_frame(0x0806, &[0u8; 28])).is_none());
        assert!(extract_ipv4(DLT_EN10MB, &ethernet_frame(ETHERTYPE_IPV4, &ipv6)).is_none());
        assert!(extract_ipv4(DLT_EN10MB, &ethernet_frame(ETHERTYPE_IPV4, &[0x45; 19])).is_none());

        // Truncated VLAN header
        let short_vlan = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0x00, 0x00];
        assert!(extract_ipv4(DLT_EN10MB, &short_vlan).is_none());

        // DLT_NULL with AF_INET6 (23 on Windows / 10 on Linux) or truncated
        assert!(extract_ipv4(DLT_NULL, &dlt_null_frame(23, &ipv6)).is_none());
        assert!(extract_ipv4(DLT_NULL, &dlt_null_frame(AF_INET_HOST, &[0x45; 19])).is_none());

        // DLT_RAW with IPv6 or short buffer
        assert!(extract_ipv4(DLT_RAW, &ipv6).is_none());
        assert!(extract_ipv4(DLT_RAW, &[0x45; 19]).is_none());

        // Unsupported DLT
        assert!(!is_supported_dlt(999));
        assert!(extract_ipv4(999, &[0x45; 40]).is_none());
        assert!(is_supported_dlt(DLT_EN10MB));
        assert!(is_supported_dlt(DLT_NULL));
        assert!(is_supported_dlt(DLT_RAW));
        assert!(is_supported_dlt(DLT_LINKTYPE_RAW));
        assert!(is_supported_dlt(DLT_LINUX_SLL));
    }

    #[test]
    fn extract_ipv4_feeds_fragmented_frames_into_ipv4_reassembler() {
        let mut payload = vec![0u8; 48];
        payload[2] = 1;
        payload[3..7].copy_from_slice(&[7, 6, 5, 4]);
        let mut udp = vec![0u8; 8];
        udp[0..2].copy_from_slice(&53_000u16.to_be_bytes());
        udp[2..4].copy_from_slice(&packet::PHOTON_PORT.to_be_bytes());
        udp[4..6].copy_from_slice(&((payload.len() + 8) as u16).to_be_bytes());
        udp.extend_from_slice(&payload);

        let f1 = ethernet_frame(ETHERTYPE_IPV4, &ipv4_fragment(77, 0, true, &udp[..24]));
        let f2 = ethernet_frame(ETHERTYPE_IPV4, &ipv4_fragment(77, 24, false, &udp[24..]));

        let mut reassembler = packet::Ipv4Reassembler::default();
        let now = Instant::now();
        assert!(
            reassembler
                .reassemble(extract_ipv4(DLT_EN10MB, &f1).unwrap(), now)
                .is_none()
        );
        let reassembled = reassembler
            .reassemble(extract_ipv4(DLT_EN10MB, &f2).unwrap(), now)
            .expect("reassembled datagram");
        assert_eq!(reassembled.source.port(), 53_000);
        assert_eq!(reassembled.destination.port(), packet::PHOTON_PORT);
        assert_eq!(reassembled.payload, payload.as_slice());
    }

    #[test]
    fn bpf_filter_and_candidate_paths_cover_loopback_fragments_and_native_npcap_dir() {
        assert_eq!(bpf_filter(true).to_str().unwrap(), "ip and udp");
        let non_loopback = bpf_filter(false).to_str().unwrap();
        assert!(non_loopback.contains("27002"));
        assert!(non_loopback.contains("0x1fff"));

        assert!(is_loopback_adapter(PCAP_IF_LOOPBACK, r"\Device\NPF_{1234}"));
        assert!(is_loopback_adapter(0, r"\Device\NPF_Loopback"));
        assert!(!is_loopback_adapter(0, r"\Device\NPF_{1234}"));

        let system32 = Path::new(r"D:\Windows\System32");
        let paths = wpcap_candidate_paths(system32);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], system32.join("Npcap").join("wpcap.dll"));
        assert_eq!(paths[1], system32.join("wpcap.dll"));
        for path in &paths {
            assert_ne!(path, Path::new("wpcap.dll"));
            assert!(path.starts_with(system32));
            assert!(path.to_string_lossy().ends_with("wpcap.dll"));
            #[cfg(windows)]
            assert!(path.is_absolute());
        }

        #[cfg(not(windows))]
        {
            let unix_system32 = Path::new("/Windows/System32");
            let unix_paths = wpcap_candidate_paths(unix_system32);
            assert!(unix_paths.iter().all(|path| path.is_absolute()));
            assert!(
                unix_paths
                    .iter()
                    .all(|path| path.starts_with(unix_system32))
            );
        }
    }

    #[test]
    fn select_capture_backend_never_loads_npcap_when_disabled_and_falls_back_cleanly() {
        // Default mode (enhanced_capture_mode = false): never invokes try_npcap.
        let mut npcap_attempted = false;
        let (backend, report) = select_capture_backend(
            false,
            || -> Result<&'static str, String> {
                npcap_attempted = true;
                Ok("npcap")
            },
            || Ok("sio"),
        )
        .unwrap();
        assert!(!npcap_attempted);
        assert_eq!(backend, SelectedBackend::SioRcvall("sio"));
        assert_eq!(report.backend_id, BACKEND_SIO_RCVALL);
        assert_eq!(report.fallback_note, None);

        // Enhanced mode with Npcap available: selects Npcap and skips SIO_RCVALL.
        let mut sio_attempted = false;
        let (backend, report) = select_capture_backend(
            true,
            || Ok("npcap"),
            || -> Result<&'static str, String> {
                sio_attempted = true;
                Ok("sio")
            },
        )
        .unwrap();
        assert!(!sio_attempted);
        assert_eq!(backend, SelectedBackend::Npcap("npcap"));
        assert_eq!(report.backend_id, BACKEND_NPCAP);
        assert_eq!(report.fallback_note, None);

        // Enhanced mode with Npcap unavailable: falls back cleanly to SIO_RCVALL with note.
        let (backend, report) = select_capture_backend(
            true,
            || -> Result<&'static str, String> { Err("wpcap.dll not installed".into()) },
            || Ok("sio"),
        )
        .unwrap();
        assert_eq!(backend, SelectedBackend::SioRcvall("sio"));
        assert_eq!(report.backend_id, BACKEND_SIO_RCVALL_FALLBACK);
        assert_eq!(
            report.fallback_note.as_deref(),
            Some("wpcap.dll not installed")
        );

        // Both fail: returns combined error.
        let err = select_capture_backend(
            true,
            || -> Result<&'static str, String> { Err("wpcap.dll missing".into()) },
            || -> Result<&'static str, String> { Err("SIO_RCVALL needs admin".into()) },
        )
        .unwrap_err();
        assert!(err.contains("SIO_RCVALL needs admin"));
        assert!(err.contains("wpcap.dll missing"));
    }

    #[test]
    fn status_omits_optional_capture_backend_fields_when_unset_and_serializes_when_set() {
        let mut status = crate::player_audio::Status::default();
        let default_json = serde_json::to_value(&status).unwrap();
        assert!(default_json.get("capture_backend").is_none());
        assert!(default_json.get("capture_backend_note").is_none());

        status.capture_backend = Some(BACKEND_SIO_RCVALL_FALLBACK);
        status.capture_backend_note = Some("wpcap.dll not found".into());
        let fallback_json = serde_json::to_value(&status).unwrap();
        assert_eq!(
            fallback_json["capture_backend"],
            serde_json::json!("sio_rcvall_fallback")
        );
        assert_eq!(
            fallback_json["capture_backend_note"],
            serde_json::json!("wpcap.dll not found")
        );
    }
}
