//! Classic BPF filter construction for macOS /dev/bpf* capture.

use std::ffi::c_uint;

use super::super::packet;

pub(super) const DLT_NULL: c_uint = 0;
pub(super) const DLT_EN10MB: c_uint = 1;
pub(super) const DLT_RAW: c_uint = 12;

const BPF_LD: u16 = 0x00;
const BPF_LDX: u16 = 0x01;
const BPF_ALU: u16 = 0x04;
const BPF_JMP: u16 = 0x05;
const BPF_RET: u16 = 0x06;
const BPF_W: u16 = 0x00;
const BPF_H: u16 = 0x08;
const BPF_B: u16 = 0x10;
const BPF_ABS: u16 = 0x20;
const BPF_IND: u16 = 0x40;
const BPF_MSH: u16 = 0xa0;
const BPF_AND: u16 = 0x50;
const BPF_JEQ: u16 = 0x10;
const BPF_JSET: u16 = 0x40;
const BPF_K: u16 = 0x00;
const BPF_SNAP_LEN: u32 = 262_144;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BpfInsn {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

const _: () = assert!(std::mem::size_of::<BpfInsn>() == 8);

#[repr(C)]
pub(super) struct BpfProgram {
    pub(super) bf_len: c_uint,
    pub(super) bf_insns: *const BpfInsn,
}

const _: () = assert!(std::mem::size_of::<BpfProgram>() == 16);

const fn bpf_insn(code: u16, jt: u8, jf: u8, k: u32) -> BpfInsn {
    BpfInsn { code, jt, jf, k }
}

/// 12-instruction IPv4 + UDP + `PHOTON_PORT` check starting at `ip_off`.
/// Non-first IPv4 UDP fragments (`offset > 0`) are passed to the helper's
/// bounded reassembler; offset-0 fragments still enforce `PHOTON_PORT`.
///
/// Expects `RET 0` at `end_to_reject` instructions past the end of this block,
/// immediately followed by `RET BPF_SNAP_LEN`.
fn ipv4_udp_photon_checks(ip_off: u32, end_to_reject: u8) -> [BpfInsn; 12] {
    let photon_port = u32::from(packet::PHOTON_PORT);
    [
        bpf_insn(BPF_LD | BPF_B | BPF_ABS, 0, 0, ip_off),
        bpf_insn(BPF_ALU | BPF_AND | BPF_K, 0, 0, 0xf0),
        bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 0, 9 + end_to_reject, 0x40), // IPv4
        bpf_insn(BPF_LD | BPF_B | BPF_ABS, 0, 0, ip_off + 9),
        bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 0, 7 + end_to_reject, 17), // UDP
        bpf_insn(BPF_LD | BPF_H | BPF_ABS, 0, 0, ip_off + 6),
        bpf_insn(BPF_JMP | BPF_JSET | BPF_K, 6 + end_to_reject, 0, 0x1fff), // pass non-first fragments
        bpf_insn(BPF_LDX | BPF_B | BPF_MSH, 0, 0, ip_off),                  // X = 4 * IHL
        bpf_insn(BPF_LD | BPF_H | BPF_IND, 0, 0, ip_off + 2),               // UDP destination port
        bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 3 + end_to_reject, 0, photon_port),
        bpf_insn(BPF_LD | BPF_H | BPF_IND, 0, 0, ip_off), // UDP source port
        bpf_insn(
            BPF_JMP | BPF_JEQ | BPF_K,
            1 + end_to_reject,
            end_to_reject,
            photon_port,
        ),
    ]
}

pub(super) fn bpf_filter_for_dlt(dlt: c_uint) -> Option<Vec<BpfInsn>> {
    match dlt {
        DLT_EN10MB => {
            let mut insns = Vec::with_capacity(32);
            insns.extend_from_slice(&[
                bpf_insn(BPF_LD | BPF_H | BPF_ABS, 0, 0, 12), // EtherType
                bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 4, 0, 0x0800), // untagged IPv4 -> 6
                bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 1, 0, 0x8100), // 802.1Q -> 4
                bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 0, 26, 0x88A8), // 802.1ad -> 4; else -> 30
                bpf_insn(BPF_LD | BPF_H | BPF_ABS, 0, 0, 16), // inner EtherType
                bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 12, 24, 0x0800), // VLAN IPv4 -> 18; else -> 30
            ]);
            insns.extend_from_slice(&ipv4_udp_photon_checks(14, 12));
            insns.extend_from_slice(&ipv4_udp_photon_checks(18, 0));
            insns.push(bpf_insn(BPF_RET | BPF_K, 0, 0, 0));
            insns.push(bpf_insn(BPF_RET | BPF_K, 0, 0, BPF_SNAP_LEN));
            Some(insns)
        }
        DLT_NULL => {
            // DLT_NULL stores AF_INET in host byte order, while classic BPF
            // BPF_LD|BPF_W|BPF_ABS loads 4 bytes in big-endian order.
            let af_inet_wire_be = u32::from_be_bytes((libc::AF_INET as u32).to_ne_bytes());
            let mut insns = Vec::with_capacity(16);
            insns.push(bpf_insn(BPF_LD | BPF_W | BPF_ABS, 0, 0, 0));
            insns.push(bpf_insn(BPF_JMP | BPF_JEQ | BPF_K, 0, 12, af_inet_wire_be));
            insns.extend_from_slice(&ipv4_udp_photon_checks(4, 0));
            insns.push(bpf_insn(BPF_RET | BPF_K, 0, 0, 0));
            insns.push(bpf_insn(BPF_RET | BPF_K, 0, 0, BPF_SNAP_LEN));
            Some(insns)
        }
        DLT_RAW => {
            let mut insns = Vec::with_capacity(14);
            insns.extend_from_slice(&ipv4_udp_photon_checks(0, 0));
            insns.push(bpf_insn(BPF_RET | BPF_K, 0, 0, 0));
            insns.push(bpf_insn(BPF_RET | BPF_K, 0, 0, BPF_SNAP_LEN));
            Some(insns)
        }
        _ => None,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn validate_bpf(insns: &[BpfInsn]) {
        assert!(!insns.is_empty(), "BPF program must not be empty");
        assert!(insns.len() <= 512, "BPF program exceeds BPF_MAXINSNS");
        assert_eq!(
            insns.last().unwrap().code,
            BPF_RET | BPF_K,
            "BPF program must end with BPF_RET"
        );
        for (idx, insn) in insns.iter().enumerate() {
            match insn.code {
                c if c == BPF_LD | BPF_B | BPF_ABS
                    || c == BPF_LD | BPF_H | BPF_ABS
                    || c == BPF_LD | BPF_W | BPF_ABS
                    || c == BPF_LD | BPF_H | BPF_IND
                    || c == BPF_LDX | BPF_B | BPF_MSH
                    || c == BPF_ALU | BPF_AND | BPF_K
                    || c == BPF_RET | BPF_K => {}
                c if c == BPF_JMP | BPF_JEQ | BPF_K || c == BPF_JMP | BPF_JSET | BPF_K => {
                    let next = idx + 1;
                    assert!(
                        next + usize::from(insn.jt) < insns.len(),
                        "jt out of bounds at pc={idx}"
                    );
                    assert!(
                        next + usize::from(insn.jf) < insns.len(),
                        "jf out of bounds at pc={idx}"
                    );
                }
                other => panic!("unexpected BPF opcode 0x{other:04x} at pc={idx}"),
            }
        }
    }

    pub(in super::super) fn eval_bpf(insns: &[BpfInsn], frame: &[u8]) -> u32 {
        validate_bpf(insns);
        let mut a: u32 = 0;
        let mut x: u32 = 0;
        let mut pc: usize = 0;
        while pc < insns.len() {
            let insn = insns[pc];
            pc += 1;
            match insn.code {
                c if c == BPF_LD | BPF_B | BPF_ABS => {
                    let off = insn.k as usize;
                    let Some(&b) = frame.get(off) else {
                        return 0;
                    };
                    a = u32::from(b);
                }
                c if c == BPF_LD | BPF_H | BPF_ABS => {
                    let off = insn.k as usize;
                    let Some(bytes) = frame.get(off..off + 2) else {
                        return 0;
                    };
                    a = u32::from(u16::from_be_bytes([bytes[0], bytes[1]]));
                }
                c if c == BPF_LD | BPF_W | BPF_ABS => {
                    let off = insn.k as usize;
                    let Some(bytes) = frame.get(off..off + 4) else {
                        return 0;
                    };
                    a = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                }
                c if c == BPF_LD | BPF_H | BPF_IND => {
                    let Some(off) = x.checked_add(insn.k).map(|v| v as usize) else {
                        return 0;
                    };
                    let Some(bytes) = frame.get(off..off + 2) else {
                        return 0;
                    };
                    a = u32::from(u16::from_be_bytes([bytes[0], bytes[1]]));
                }
                c if c == BPF_LDX | BPF_B | BPF_MSH => {
                    let off = insn.k as usize;
                    let Some(&b) = frame.get(off) else {
                        return 0;
                    };
                    x = u32::from(b & 0x0f) << 2;
                }
                c if c == BPF_ALU | BPF_AND | BPF_K => {
                    a &= insn.k;
                }
                c if c == BPF_JMP | BPF_JEQ | BPF_K => {
                    pc += if a == insn.k {
                        usize::from(insn.jt)
                    } else {
                        usize::from(insn.jf)
                    };
                }
                c if c == BPF_JMP | BPF_JSET | BPF_K => {
                    pc += if (a & insn.k) != 0 {
                        usize::from(insn.jt)
                    } else {
                        usize::from(insn.jf)
                    };
                }
                c if c == BPF_RET | BPF_K => {
                    return insn.k;
                }
                other => panic!("unsupported BPF opcode 0x{other:04x}"),
            }
        }
        panic!("BPF program terminated without RET");
    }

    pub(in super::super) fn ipv4_udp_packet(ihl: usize, src_port: u16, dst_port: u16) -> Vec<u8> {
        let mut payload = vec![0u8; 40];
        payload[2] = 1;
        payload[3..7].copy_from_slice(&[7, 8, 9, 10]);
        let mut pkt = vec![0u8; ihl * 4];
        pkt[0] = 0x40 | (ihl as u8);
        pkt[9] = 17;
        pkt[12..16].copy_from_slice(&[192, 0, 2, 2]);
        pkt[16..20].copy_from_slice(&[203, 0, 113, 1]);
        if ihl > 5 {
            // Decoy PHOTON_PORT inside IPv4 options to verify BPF_MSH skips options.
            pkt[20..22].copy_from_slice(&packet::PHOTON_PORT.to_be_bytes());
        }
        let mut udp = vec![0u8; 8];
        udp[0..2].copy_from_slice(&src_port.to_be_bytes());
        udp[2..4].copy_from_slice(&dst_port.to_be_bytes());
        udp[4..6].copy_from_slice(&((payload.len() + 8) as u16).to_be_bytes());
        pkt.extend_from_slice(&udp);
        pkt.extend_from_slice(&payload);
        let total = pkt.len() as u16;
        pkt[2..4].copy_from_slice(&total.to_be_bytes());
        pkt
    }

    pub(in super::super) fn wrap_eth(ethertype: u16, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0u8; 14];
        frame[12..14].copy_from_slice(&ethertype.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    fn wrap_vlan(tpid: u16, inner_ethertype: u16, payload: &[u8]) -> Vec<u8> {
        let mut frame = vec![0u8; 18];
        frame[12..14].copy_from_slice(&tpid.to_be_bytes());
        frame[16..18].copy_from_slice(&inner_ethertype.to_be_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    pub(in super::super) fn wrap_null(af: u32, payload: &[u8]) -> Vec<u8> {
        let mut frame = af.to_ne_bytes().to_vec();
        frame.extend_from_slice(payload);
        frame
    }

    fn assert_ipv4_cases(insns: &[BpfInsn], wrap: impl Fn(&[u8]) -> Vec<u8>) {
        // IHL 5, incoming (src = PHOTON_PORT) and outgoing (dst = PHOTON_PORT).
        assert_ne!(
            eval_bpf(
                insns,
                &wrap(&ipv4_udp_packet(5, packet::PHOTON_PORT, 53000))
            ),
            0
        );
        assert_ne!(
            eval_bpf(
                insns,
                &wrap(&ipv4_udp_packet(5, 53000, packet::PHOTON_PORT))
            ),
            0
        );

        // IHL 6 (IPv4 options present), both directions and unrelated ports.
        assert_ne!(
            eval_bpf(
                insns,
                &wrap(&ipv4_udp_packet(6, packet::PHOTON_PORT, 53000))
            ),
            0
        );
        assert_ne!(
            eval_bpf(
                insns,
                &wrap(&ipv4_udp_packet(6, 53000, packet::PHOTON_PORT))
            ),
            0
        );
        assert_eq!(eval_bpf(insns, &wrap(&ipv4_udp_packet(6, 28000, 41000))), 0);

        // DF (Don't-Fragment, 0x4000) is normal for UDP and must pass.
        let mut df = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        df[6] = 0x40;
        df[7] = 0x00;
        assert_ne!(eval_bpf(insns, &wrap(&df)), 0);

        // Non-zero fragment offset passes BPF for user-space UDP reassembly.
        let mut frag_off = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        frag_off[6] = 0x00;
        frag_off[7] = 0x01;
        assert_ne!(eval_bpf(insns, &wrap(&frag_off)), 0);

        // More-Fragments (MF, 0x2000) at offset 0 still enforces the Photon port check.
        let mut frag_mf = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        frag_mf[6] = 0x20;
        frag_mf[7] = 0x00;
        assert_ne!(eval_bpf(insns, &wrap(&frag_mf)), 0);

        let mut frag_mf_other = ipv4_udp_packet(5, 443, 53000);
        frag_mf_other[6] = 0x20;
        frag_mf_other[7] = 0x00;
        assert_eq!(eval_bpf(insns, &wrap(&frag_mf_other)), 0);

        // Non-UDP (TCP protocol 6) must be rejected.
        let mut tcp = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        tcp[9] = 6;
        assert_eq!(eval_bpf(insns, &wrap(&tcp)), 0);

        // Non-IPv4 version (IPv6 nibble 0x60) must be rejected.
        let mut ipv6_ver = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        ipv6_ver[0] = 0x65;
        assert_eq!(eval_bpf(insns, &wrap(&ipv6_ver)), 0);

        // Unrelated UDP ports must be rejected.
        assert_eq!(eval_bpf(insns, &wrap(&ipv4_udp_packet(5, 443, 53000))), 0);

        // Truncated frame must be rejected cleanly.
        assert_eq!(eval_bpf(insns, &wrap(&[0x45, 0x00])), 0);
    }

    #[test]
    fn bpf_filter_en10mb_matches_untagged_and_single_vlan_photon_udp() {
        let insns = bpf_filter_for_dlt(DLT_EN10MB).expect("DLT_EN10MB filter");

        // Untagged IPv4 over Ethernet.
        assert_ipv4_cases(&insns, |pkt| wrap_eth(0x0800, pkt));

        // 802.1Q (0x8100) and 802.1ad (0x88A8) single-VLAN-tagged IPv4.
        assert_ipv4_cases(&insns, |pkt| wrap_vlan(0x8100, 0x0800, pkt));
        assert_ipv4_cases(&insns, |pkt| wrap_vlan(0x88A8, 0x0800, pkt));

        // Non-IPv4 EtherTypes (IPv6, ARP) and VLAN-wrapped non-IPv4 must be rejected.
        let photon = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        assert_eq!(eval_bpf(&insns, &wrap_eth(0x86DD, &photon)), 0);
        assert_eq!(eval_bpf(&insns, &wrap_eth(0x0806, &photon)), 0);
        assert_eq!(eval_bpf(&insns, &wrap_vlan(0x8100, 0x86DD, &photon)), 0);
        assert_eq!(eval_bpf(&insns, &wrap_vlan(0x88A8, 0x86DD, &photon)), 0);
        assert_eq!(eval_bpf(&insns, &[0u8; 10]), 0);
    }

    #[test]
    fn bpf_filter_null_matches_host_endian_af_inet_photon_udp() {
        let insns = bpf_filter_for_dlt(DLT_NULL).expect("DLT_NULL filter");
        let af_inet = libc::AF_INET as u32;
        assert_ipv4_cases(&insns, |pkt| wrap_null(af_inet, pkt));

        let photon = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        assert_eq!(
            eval_bpf(&insns, &wrap_null(libc::AF_INET6 as u32, &photon)),
            0
        );
        assert_eq!(eval_bpf(&insns, &[0u8; 2]), 0);
    }

    #[test]
    fn bpf_filter_raw_matches_ipv4_photon_udp() {
        let insns = bpf_filter_for_dlt(DLT_RAW).expect("DLT_RAW filter");
        assert_ipv4_cases(&insns, |pkt| pkt.to_vec());
        assert_eq!(eval_bpf(&insns, &[]), 0);
    }
}
