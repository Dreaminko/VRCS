//! Platform-neutral IPv4/UDP framing for VRChat Photon voice traffic.
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

pub(crate) const PHOTON_PORT: u16 = 27002;
const MIN_PACKET: usize = 40;
const MAX_PACKET: usize = 65_507;
const MAX_REASSEMBLED_UDP: usize = 65_535;
const MAX_FRAG_ASSEMBLIES: usize = 64;
const MAX_FRAG_PARTS: usize = 16;
const FRAG_TTL: Duration = Duration::from_secs(2);

pub(crate) struct Datagram<'a> {
    pub source: SocketAddrV4,
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos")),
        expect(dead_code)
    )]
    pub destination: SocketAddrV4,
    pub payload: &'a [u8],
}

/// Parse one unfragmented IPv4/UDP datagram, preserving its payload slice.
pub(crate) fn ipv4_udp(bytes: &[u8]) -> Option<Datagram<'_>> {
    if bytes.len() < 28 || bytes[0] >> 4 != 4 || bytes[9] != 17 {
        return None;
    }
    let header = usize::from(bytes[0] & 15) * 4;
    if header < 20 || bytes.len() < header + 8 {
        return None;
    }
    let total = u16::from_be_bytes([bytes[2], bytes[3]]) as usize;
    let fragments = u16::from_be_bytes([bytes[6], bytes[7]]);
    if total < header + 8 || total > bytes.len() || fragments & 0x3fff != 0 {
        return None;
    }
    let udp = &bytes[header..total];
    let size = u16::from_be_bytes([udp[4], udp[5]]) as usize;
    if size < 8 || size > udp.len() {
        return None;
    }
    Some(Datagram {
        source: SocketAddrV4::new(
            Ipv4Addr::new(bytes[12], bytes[13], bytes[14], bytes[15]),
            u16::from_be_bytes([udp[0], udp[1]]),
        ),
        destination: SocketAddrV4::new(
            Ipv4Addr::new(bytes[16], bytes[17], bytes[18], bytes[19]),
            u16::from_be_bytes([udp[2], udp[3]]),
        ),
        payload: &udp[8..size],
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct FragKey {
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    ip_id: u16,
}

struct FragAssembly {
    created: Instant,
    total_len: Option<usize>,
    parts: Vec<(usize, Vec<u8>)>,
}

/// Bounded IPv4/UDP fragment reassembler for low-MTU TUN / VPN / accelerator
/// interfaces. Unfragmented packets take a zero-allocation fast path.
#[derive(Default)]
pub(crate) struct Ipv4Reassembler {
    assemblies: HashMap<FragKey, FragAssembly>,
    output: Vec<u8>,
}

impl Ipv4Reassembler {
    pub(crate) fn reassemble<'a>(
        &'a mut self,
        bytes: &'a [u8],
        now: Instant,
    ) -> Option<Datagram<'a>> {
        if bytes.len() < 20 || bytes[0] >> 4 != 4 || bytes[9] != 17 {
            return None;
        }
        let fragments = u16::from_be_bytes([bytes[6], bytes[7]]);
        if fragments & 0x3fff == 0 {
            return ipv4_udp(bytes);
        }
        if !self.assemblies.is_empty() {
            self.assemblies
                .retain(|_, assembly| now.saturating_duration_since(assembly.created) < FRAG_TTL);
        }
        let header = usize::from(bytes[0] & 15) * 4;
        let total = u16::from_be_bytes([bytes[2], bytes[3]]) as usize;
        if header < 20 || total <= header || total > bytes.len() {
            return None;
        }
        let frag_data = &bytes[header..total];
        let more_fragments = (fragments & 0x2000) != 0;
        let offset = usize::from(fragments & 0x1fff) * 8;
        if more_fragments && !frag_data.len().is_multiple_of(8) {
            return None;
        }
        let end = offset.checked_add(frag_data.len())?;
        if end > MAX_REASSEMBLED_UDP {
            return None;
        }
        let key = FragKey {
            src_ip: [bytes[12], bytes[13], bytes[14], bytes[15]],
            dst_ip: [bytes[16], bytes[17], bytes[18], bytes[19]],
            ip_id: u16::from_be_bytes([bytes[4], bytes[5]]),
        };
        if offset == 0 {
            if frag_data.len() < 8 {
                self.assemblies.remove(&key);
                return None;
            }
            let src_port = u16::from_be_bytes([frag_data[0], frag_data[1]]);
            let dst_port = u16::from_be_bytes([frag_data[2], frag_data[3]]);
            if src_port != PHOTON_PORT && dst_port != PHOTON_PORT {
                self.assemblies.remove(&key);
                return None;
            }
        }
        if !self.assemblies.contains_key(&key) && self.assemblies.len() >= MAX_FRAG_ASSEMBLIES {
            return None;
        }
        let assembly = self.assemblies.entry(key).or_insert_with(|| FragAssembly {
            created: now,
            total_len: None,
            parts: Vec::new(),
        });
        if !more_fragments {
            match assembly.total_len {
                Some(existing) if existing != end => {
                    self.assemblies.remove(&key);
                    return None;
                }
                _ => assembly.total_len = Some(end),
            }
        }
        for (existing_offset, existing_bytes) in &assembly.parts {
            let existing_end = existing_offset + existing_bytes.len();
            if *existing_offset == offset && existing_bytes.as_slice() == frag_data {
                break;
            }
            if offset < existing_end && *existing_offset < end {
                // Reject overlapping or conflicting fragments.
                self.assemblies.remove(&key);
                return None;
            }
        }
        if !assembly
            .parts
            .iter()
            .any(|(existing_offset, _)| *existing_offset == offset)
        {
            if assembly.parts.len() >= MAX_FRAG_PARTS {
                self.assemblies.remove(&key);
                return None;
            }
            assembly.parts.push((offset, frag_data.to_vec()));
        }
        let expected = assembly.total_len?;
        if expected < 8 {
            self.assemblies.remove(&key);
            return None;
        }
        assembly.parts.sort_unstable_by_key(|(at, _)| *at);
        let mut cursor = 0usize;
        for (at, part) in &assembly.parts {
            if *at != cursor {
                return None;
            }
            cursor += part.len();
        }
        if cursor != expected {
            return None;
        }
        let assembly = self.assemblies.remove(&key)?;
        self.output.clear();
        self.output.reserve(expected);
        for (_, part) in assembly.parts {
            self.output.extend_from_slice(&part);
        }
        let udp = self.output.as_slice();
        let src_port = u16::from_be_bytes([udp[0], udp[1]]);
        let dst_port = u16::from_be_bytes([udp[2], udp[3]]);
        if src_port != PHOTON_PORT && dst_port != PHOTON_PORT {
            return None;
        }
        let size = u16::from_be_bytes([udp[4], udp[5]]) as usize;
        if size < 8 || size > udp.len() {
            return None;
        }
        Some(Datagram {
            source: SocketAddrV4::new(Ipv4Addr::from(key.src_ip), src_port),
            destination: SocketAddrV4::new(Ipv4Addr::from(key.dst_ip), dst_port),
            payload: &self.output[8..size],
        })
    }
}

/// Encrypted Photon v5 voice payload.
pub(crate) fn encrypted(packet: &[u8]) -> bool {
    (MIN_PACKET..=MAX_PACKET).contains(&packet.len()) && packet[2] == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ihl: usize, fragment: u16) -> Vec<u8> {
        let mut payload = [7u8; 40];
        payload[2] = 1;
        let mut packet = vec![0; ihl * 4];
        packet[0] = 0x40 | ihl as u8;
        packet[9] = 17;
        packet[12..16].copy_from_slice(&[192, 0, 2, 2]);
        packet[16..20].copy_from_slice(&[203, 0, 113, 1]);
        packet[6..8].copy_from_slice(&fragment.to_be_bytes());
        let mut udp = vec![0; 8];
        udp[0..2].copy_from_slice(&27002u16.to_be_bytes());
        udp[2..4].copy_from_slice(&53_000u16.to_be_bytes());
        udp[4..6].copy_from_slice(&((payload.len() + 8) as u16).to_be_bytes());
        packet.extend(udp);
        packet.extend(payload);
        let total = packet.len() as u16;
        packet[2..4].copy_from_slice(&total.to_be_bytes());
        packet
    }

    fn raw_fragment(ip_id: u16, offset_bytes: usize, more: bool, body: &[u8]) -> Vec<u8> {
        let mut packet = vec![0u8; 20];
        packet[0] = 0x45;
        packet[4..6].copy_from_slice(&ip_id.to_be_bytes());
        let frag = ((offset_bytes / 8) as u16) | if more { 0x2000 } else { 0 };
        packet[6..8].copy_from_slice(&frag.to_be_bytes());
        packet[9] = 17;
        packet[12..16].copy_from_slice(&[192, 0, 2, 2]);
        packet[16..20].copy_from_slice(&[203, 0, 113, 1]);
        packet.extend_from_slice(body);
        let total = packet.len() as u16;
        packet[2..4].copy_from_slice(&total.to_be_bytes());
        packet
    }

    #[test]
    fn follows_ip_header_length_and_rejects_fragments() {
        let bytes = frame(6, 0);
        let parsed = ipv4_udp(&bytes).unwrap();
        assert_eq!(parsed.source.port(), PHOTON_PORT);
        assert_eq!(parsed.payload.len(), 40);
        assert!(encrypted(parsed.payload));
        assert!(ipv4_udp(&frame(6, 0x2000)).is_none());
        let mut short = frame(5, 0);
        short[0] = 0x44;
        assert!(ipv4_udp(&short).is_none());
    }

    #[test]
    fn reassembles_out_of_order_photon_ipv4_fragments_and_rejects_overlaps() {
        let mut payload = vec![0u8; 48];
        payload[2] = 1;
        payload[3..7].copy_from_slice(&[9, 8, 7, 6]);
        for (i, byte) in payload[7..].iter_mut().enumerate() {
            *byte = (i as u8).wrapping_mul(3);
        }
        let mut udp = vec![0u8; 8];
        udp[0..2].copy_from_slice(&PHOTON_PORT.to_be_bytes());
        udp[2..4].copy_from_slice(&53_000u16.to_be_bytes());
        udp[4..6].copy_from_slice(&((payload.len() + 8) as u16).to_be_bytes());
        udp.extend_from_slice(&payload);

        let f1 = raw_fragment(42, 0, true, &udp[..24]);
        let f2 = raw_fragment(42, 24, false, &udp[24..]);
        let mut reassembler = Ipv4Reassembler::default();
        let now = Instant::now();

        // Out-of-order: second fragment arrives before first.
        assert!(reassembler.reassemble(&f2, now).is_none());
        let dgram = reassembler.reassemble(&f1, now).expect("reassembled");
        assert_eq!(dgram.source.port(), PHOTON_PORT);
        assert_eq!(dgram.destination.port(), 53_000);
        assert_eq!(dgram.payload, payload.as_slice());

        // Overlapping fragment must abort the assembly.
        let overlap_a = raw_fragment(43, 0, true, &udp[..24]);
        let overlap_b = raw_fragment(43, 16, false, &udp[16..]);
        assert!(reassembler.reassemble(&overlap_a, now).is_none());
        assert!(reassembler.reassemble(&overlap_b, now).is_none());
        assert!(reassembler.assemblies.is_empty());

        // Expired fragments are evicted.
        assert!(reassembler.reassemble(&f1, now).is_none());
        assert!(
            reassembler
                .reassemble(&f2, now + FRAG_TTL + Duration::from_millis(1))
                .is_none()
        );
    }
}
