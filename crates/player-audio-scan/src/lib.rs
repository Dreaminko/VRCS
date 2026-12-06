//! Hot pagefile search path, optimized independently of the desktop debug build.
//! Only a key authenticating every supplied session packet can leave the scanner.
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use zeroize::{Zeroize, Zeroizing};

/// Keep allocation and secure cleanup optimized even when the caller is a debug
/// build. The initialized length never shrinks, so cleanup includes unused tails.
#[derive(Default)]
pub struct ScanBuffer(Vec<u8>);

impl ScanBuffer {
    pub fn bytes(&mut self) -> &mut Vec<u8> {
        &mut self.0
    }
}

impl Drop for ScanBuffer {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ScanAbort {
    Cancelled,
    Deadline,
}

pub struct ScanControl<'a> {
    pub stop: &'a AtomicBool,
    pub deadline: Instant,
    pub candidates: u64,
}

impl ScanControl<'_> {
    pub fn check(&self) -> Result<(), ScanAbort> {
        if self.stop.load(Ordering::Relaxed) {
            Err(ScanAbort::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(ScanAbort::Deadline)
        } else {
            Ok(())
        }
    }
}

// Filter candidates for a randomly generated AES-256 session key. Most
// length-32 byte arrays are strings, padding, or other low-diversity structures.
// This heuristic intentionally does not support arbitrary low-diversity keys.
#[inline(always)]
fn plausible_key(bytes: &[u8; 32]) -> bool {
    let mut seen = [0u64; 4];
    for &byte in bytes {
        seen[(byte >> 6) as usize] |= 1u64 << (byte & 63);
    }
    (seen[0].count_ones() + seen[1].count_ones() + seen[2].count_ones() + seen[3].count_ones())
        >= 20
}

pub struct PreparedScanner<'a> {
    ordered: Vec<&'a [u8]>,
    #[cfg(target_arch = "x86_64")]
    use_avx2: bool,
    #[cfg(target_arch = "x86_64")]
    use_aes_ni: bool,
}

impl<'a> PreparedScanner<'a> {
    pub fn new(packets: &'a [Vec<u8>]) -> Option<Self> {
        if packets.len() < 2
            || packets
                .iter()
                .any(|p| !(40..=65_507).contains(&p.len()) || p[2] != 1)
        {
            return None;
        }
        let mut ordered: Vec<&'a [u8]> = packets.iter().map(Vec::as_slice).collect();
        ordered.sort_unstable_by_key(|p| p.len());
        Some(Self {
            ordered,
            #[cfg(target_arch = "x86_64")]
            use_avx2: std::arch::is_x86_feature_detected!("avx2"),
            #[cfg(target_arch = "x86_64")]
            use_aes_ni: std::arch::is_x86_feature_detected!("aes")
                && std::arch::is_x86_feature_detected!("pclmulqdq")
                && std::arch::is_x86_feature_detected!("ssse3"),
        })
    }

    pub fn scan(
        &self,
        data: &[u8],
        control: &mut ScanControl<'_>,
    ) -> Result<Option<Zeroizing<[u8; 32]>>, ScanAbort> {
        control.check()?;
        if data.len() < 40 {
            return Ok(None);
        }
        let mut ring_scratch: Option<Zeroizing<Vec<u8>>> = None;
        #[cfg(target_arch = "x86_64")]
        if self.use_avx2 {
            // SAFETY: `self.use_avx2` was verified via `is_x86_feature_detected!("avx2")`.
            let found = unsafe { self.scan_avx2(data, control, &mut ring_scratch)? };
            control.check()?;
            return Ok(found);
        }
        let finder = memchr::memmem::Finder::new(&[32, 0, 0, 0, 0, 0, 0, 0]);
        for (index, offset) in finder.find_iter(data).enumerate() {
            if index & 1023 == 0 {
                control.check()?;
            }
            if let Some(found) = self.test_offset(data, offset, control, &mut ring_scratch) {
                return Ok(Some(found));
            }
        }
        control.check()?;
        Ok(None)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn scan_avx2(
        &self,
        data: &[u8],
        control: &mut ScanControl<'_>,
        ring_scratch: &mut Option<Zeroizing<Vec<u8>>>,
    ) -> Result<Option<Zeroizing<[u8; 32]>>, ScanAbort> {
        use std::arch::x86_64::*;
        unsafe {
            let c32 = _mm256_set1_epi8(32);
            let zero = _mm256_setzero_si256();
            let ptr = data.as_ptr();
            let len = data.len();
            let mut i = 0usize;
            let mut hits = 0usize;
            while i + 39 <= len {
                let v0 = _mm256_loadu_si256(ptr.add(i).cast::<__m256i>());
                let v1 = _mm256_loadu_si256(ptr.add(i + 1).cast::<__m256i>());
                let v2 = _mm256_loadu_si256(ptr.add(i + 2).cast::<__m256i>());
                let m0 = _mm256_cmpeq_epi8(v0, c32);
                let m1 = _mm256_cmpeq_epi8(v1, zero);
                let m2 = _mm256_cmpeq_epi8(v2, zero);
                let mut mask =
                    _mm256_movemask_epi8(_mm256_and_si256(m0, _mm256_and_si256(m1, m2))) as u32;
                while mask != 0 {
                    let bit = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let offset = i + bit;
                    if offset + 40 <= len
                        && u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap()) == 32
                    {
                        if hits & 1023 == 0 {
                            control.check()?;
                        }
                        hits += 1;
                        if let Some(found) = self.test_offset(data, offset, control, ring_scratch) {
                            return Ok(Some(found));
                        }
                    }
                }
                i += 32;
            }
            for offset in i..=len - 40 {
                if u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap()) == 32 {
                    if hits & 1023 == 0 {
                        control.check()?;
                    }
                    hits += 1;
                    if let Some(found) = self.test_offset(data, offset, control, ring_scratch) {
                        return Ok(Some(found));
                    }
                }
            }
            Ok(None)
        }
    }

    #[inline(always)]
    fn test_offset(
        &self,
        data: &[u8],
        offset: usize,
        control: &mut ScanControl<'_>,
        ring_scratch: &mut Option<Zeroizing<Vec<u8>>>,
    ) -> Option<Zeroizing<[u8; 32]>> {
        let bytes: &[u8; 32] = data.get(offset + 8..offset + 40)?.try_into().ok()?;
        if !plausible_key(bytes) {
            return None;
        }
        control.candidates += 1;
        #[cfg(target_arch = "x86_64")]
        if self.use_aes_ni {
            // SAFETY: `self.use_aes_ni` checked `aes`, `pclmulqdq`, and `ssse3`.
            let tag_ok = unsafe { verify_packets_tag_x86(bytes, &self.ordered) };
            if !tag_ok {
                return None;
            }
            // Confirm tag match with `ring` (at most once per scan) before returning.
            if verify_packets_ring(bytes, &self.ordered, ring_scratch) {
                return Some(Zeroizing::new(*bytes));
            }
            return None;
        }
        if verify_packets_ring(bytes, &self.ordered, ring_scratch) {
            return Some(Zeroizing::new(*bytes));
        }
        None
    }
}

fn verify_packets_ring(
    bytes: &[u8; 32],
    ordered: &[&[u8]],
    ring_scratch: &mut Option<Zeroizing<Vec<u8>>>,
) -> bool {
    let scratch = ring_scratch.get_or_insert_with(|| {
        let max_len = ordered.last().map_or(0, |p| p.len());
        Zeroizing::new(Vec::with_capacity(max_len))
    });
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, bytes).expect("AES key length"));
    ordered.iter().all(|packet| {
        let length = packet.len() - 19;
        if scratch.len() < length {
            scratch.resize(length, 0);
        }
        scratch[..length].copy_from_slice(&packet[19..]);
        key.open_in_place(
            Nonce::try_assume_unique_for_key(&packet[7..19]).expect("nonce length"),
            Aad::from(&packet[..19]),
            &mut scratch[..length],
        )
        .is_ok()
    })
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "aes,pclmulqdq,ssse3")]
unsafe fn verify_packets_tag_x86(key: &[u8; 32], ordered: &[&[u8]]) -> bool {
    use std::arch::x86_64::*;

    #[inline(always)]
    unsafe fn aes256_assist_even(t1: __m128i, t2: __m128i) -> __m128i {
        unsafe {
            let t2 = _mm_shuffle_epi32::<0xFF>(t2);
            let mut t3 = _mm_slli_si128::<4>(t1);
            let mut t1 = _mm_xor_si128(t1, t3);
            t3 = _mm_slli_si128::<4>(t3);
            t1 = _mm_xor_si128(t1, t3);
            t3 = _mm_slli_si128::<4>(t3);
            t1 = _mm_xor_si128(t1, t3);
            _mm_xor_si128(t1, t2)
        }
    }

    #[inline(always)]
    unsafe fn aes256_assist_odd(t1: __m128i, t3_in: __m128i) -> __m128i {
        unsafe {
            let t4 = _mm_aeskeygenassist_si128::<0x00>(t1);
            let t2 = _mm_shuffle_epi32::<0xAA>(t4);
            let mut t4 = _mm_slli_si128::<4>(t3_in);
            let mut t3 = _mm_xor_si128(t3_in, t4);
            t4 = _mm_slli_si128::<4>(t4);
            t3 = _mm_xor_si128(t3, t4);
            t4 = _mm_slli_si128::<4>(t4);
            t3 = _mm_xor_si128(t3, t4);
            _mm_xor_si128(t3, t2)
        }
    }

    #[inline(always)]
    unsafe fn expand_aes256(key: &[u8; 32]) -> [__m128i; 15] {
        unsafe {
            let mut rk = [_mm_setzero_si128(); 15];
            let mut t1 = _mm_loadu_si128(key.as_ptr().cast::<__m128i>());
            let mut t3 = _mm_loadu_si128(key.as_ptr().add(16).cast::<__m128i>());
            rk[0] = t1;
            rk[1] = t3;

            macro_rules! step {
                ($rcon:expr, $even_idx:expr, $odd_idx:expr) => {
                    let t2 = _mm_aeskeygenassist_si128::<$rcon>(t3);
                    t1 = aes256_assist_even(t1, t2);
                    rk[$even_idx] = t1;
                    t3 = aes256_assist_odd(t1, t3);
                    rk[$odd_idx] = t3;
                };
            }
            step!(0x01, 2, 3);
            step!(0x02, 4, 5);
            step!(0x04, 6, 7);
            step!(0x08, 8, 9);
            step!(0x10, 10, 11);
            step!(0x20, 12, 13);
            let t2 = _mm_aeskeygenassist_si128::<0x40>(t3);
            rk[14] = aes256_assist_even(t1, t2);
            rk
        }
    }

    #[inline(always)]
    unsafe fn aes256_encrypt(rk: &[__m128i; 15], block: __m128i) -> __m128i {
        unsafe {
            let mut x = _mm_xor_si128(block, rk[0]);
            x = _mm_aesenc_si128(x, rk[1]);
            x = _mm_aesenc_si128(x, rk[2]);
            x = _mm_aesenc_si128(x, rk[3]);
            x = _mm_aesenc_si128(x, rk[4]);
            x = _mm_aesenc_si128(x, rk[5]);
            x = _mm_aesenc_si128(x, rk[6]);
            x = _mm_aesenc_si128(x, rk[7]);
            x = _mm_aesenc_si128(x, rk[8]);
            x = _mm_aesenc_si128(x, rk[9]);
            x = _mm_aesenc_si128(x, rk[10]);
            x = _mm_aesenc_si128(x, rk[11]);
            x = _mm_aesenc_si128(x, rk[12]);
            x = _mm_aesenc_si128(x, rk[13]);
            _mm_aesenclast_si128(x, rk[14])
        }
    }

    // GF(2^128) multiplication in big-endian byte-swapped representation
    // following Intel's PCLMULQDQ GCM whitepaper.
    #[inline(always)]
    unsafe fn gfmul(a: __m128i, b: __m128i) -> __m128i {
        unsafe {
            let mut tmp3 = _mm_clmulepi64_si128::<0x00>(a, b);
            let mut tmp4 = _mm_clmulepi64_si128::<0x10>(a, b);
            let tmp5 = _mm_clmulepi64_si128::<0x01>(a, b);
            let mut tmp6 = _mm_clmulepi64_si128::<0x11>(a, b);

            tmp4 = _mm_xor_si128(tmp4, tmp5);
            let tmp5_lo = _mm_slli_si128::<8>(tmp4);
            tmp4 = _mm_srli_si128::<8>(tmp4);
            tmp3 = _mm_xor_si128(tmp3, tmp5_lo);
            tmp6 = _mm_xor_si128(tmp6, tmp4);

            let tmp7 = _mm_srli_epi32::<31>(tmp3);
            let tmp8 = _mm_srli_epi32::<31>(tmp6);
            tmp3 = _mm_slli_epi32::<1>(tmp3);
            tmp6 = _mm_slli_epi32::<1>(tmp6);
            let tmp9 = _mm_srli_si128::<12>(tmp7);
            let tmp8 = _mm_slli_si128::<4>(tmp8);
            let tmp7 = _mm_slli_si128::<4>(tmp7);
            tmp3 = _mm_or_si128(tmp3, tmp7);
            tmp6 = _mm_or_si128(tmp6, _mm_or_si128(tmp8, tmp9));

            let tmp7 = _mm_slli_epi32::<31>(tmp3);
            let tmp8 = _mm_slli_epi32::<30>(tmp3);
            let tmp9 = _mm_slli_epi32::<25>(tmp3);
            let tmp7 = _mm_xor_si128(tmp7, _mm_xor_si128(tmp8, tmp9));
            let tmp8 = _mm_srli_si128::<4>(tmp7);
            let tmp7 = _mm_slli_si128::<12>(tmp7);
            tmp3 = _mm_xor_si128(tmp3, tmp7);

            let tmp2 = _mm_srli_epi32::<1>(tmp3);
            let tmp4 = _mm_srli_epi32::<2>(tmp3);
            let tmp5 = _mm_srli_epi32::<7>(tmp3);
            let mut tmp2 = _mm_xor_si128(tmp2, _mm_xor_si128(tmp4, tmp5));
            tmp2 = _mm_xor_si128(tmp2, tmp8);
            tmp3 = _mm_xor_si128(tmp3, tmp2);
            _mm_xor_si128(tmp6, tmp3)
        }
    }

    unsafe {
        let bswap = _mm_set_epi8(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
        let rk = expand_aes256(key);
        let h = aes256_encrypt(&rk, _mm_setzero_si128());
        let h_ref = _mm_shuffle_epi8(h, bswap);

        for &packet in ordered {
            let ct_len = packet.len() - 35;
            let aad = &packet[..19];
            let nonce = &packet[7..19];
            let ct = &packet[19..19 + ct_len];
            let expected_tag = &packet[19 + ct_len..];

            // AAD is always 19 bytes: 1 full block + 3-byte padded block.
            let aad0 = _mm_shuffle_epi8(_mm_loadu_si128(aad.as_ptr().cast::<__m128i>()), bswap);
            let mut tail = [0u8; 16];
            tail[..3].copy_from_slice(&aad[16..19]);
            let aad1 = _mm_shuffle_epi8(_mm_loadu_si128(tail.as_ptr().cast::<__m128i>()), bswap);
            let mut ghash = gfmul(aad0, h_ref);
            ghash = gfmul(_mm_xor_si128(ghash, aad1), h_ref);

            let mut offset = 0usize;
            while offset + 16 <= ct_len {
                let block = _mm_shuffle_epi8(
                    _mm_loadu_si128(ct.as_ptr().add(offset).cast::<__m128i>()),
                    bswap,
                );
                ghash = gfmul(_mm_xor_si128(ghash, block), h_ref);
                offset += 16;
            }
            if offset < ct_len {
                let mut ct_tail = [0u8; 16];
                let rem = ct_len - offset;
                ct_tail[..rem].copy_from_slice(&ct[offset..]);
                let block =
                    _mm_shuffle_epi8(_mm_loadu_si128(ct_tail.as_ptr().cast::<__m128i>()), bswap);
                ghash = gfmul(_mm_xor_si128(ghash, block), h_ref);
            }

            let mut len_bytes = [0u8; 16];
            len_bytes[..8].copy_from_slice(&((19u64) * 8).to_be_bytes());
            len_bytes[8..].copy_from_slice(&((ct_len as u64) * 8).to_be_bytes());
            let len_block =
                _mm_shuffle_epi8(_mm_loadu_si128(len_bytes.as_ptr().cast::<__m128i>()), bswap);
            ghash = gfmul(_mm_xor_si128(ghash, len_block), h_ref);

            let mut j0_bytes = [0u8; 16];
            j0_bytes[..12].copy_from_slice(nonce);
            j0_bytes[15] = 1;
            let j0 = _mm_loadu_si128(j0_bytes.as_ptr().cast::<__m128i>());
            let e_j0 = aes256_encrypt(&rk, j0);
            let computed = _mm_xor_si128(_mm_shuffle_epi8(ghash, bswap), e_j0);
            let expected = _mm_loadu_si128(expected_tag.as_ptr().cast::<__m128i>());
            if _mm_movemask_epi8(_mm_cmpeq_epi8(computed, expected)) != 0xFFFF {
                return false;
            }
        }
        true
    }
}

pub fn scan_candidates(
    data: &[u8],
    packets: &[Vec<u8>],
    control: &mut ScanControl<'_>,
) -> Result<Option<Zeroizing<[u8; 32]>>, ScanAbort> {
    control.check()?;
    let Some(scanner) = PreparedScanner::new(packets) else {
        return Ok(None);
    };
    scanner.scan(data, control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn seal_len(key: &[u8; 32], counter: u8, payload_len: usize) -> Vec<u8> {
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).unwrap());
        let mut header = vec![0, 1, 1, 4, 3, 2, 1];
        let nonce = [counter; 12];
        header.extend(nonce);
        let mut data: Vec<u8> = (0..payload_len)
            .map(|i| (i as u8).wrapping_mul(13))
            .collect();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&header),
            &mut data,
        )
        .unwrap();
        header.extend(data);
        header
    }

    fn seal(key: &[u8; 32], counter: u8) -> Vec<u8> {
        seal_len(key, counter, 512)
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn x86_tag_only_verifier_matches_ring_across_lengths_and_tampering() {
        if !(std::arch::is_x86_feature_detected!("aes")
            && std::arch::is_x86_feature_detected!("pclmulqdq")
            && std::arch::is_x86_feature_detected!("ssse3"))
        {
            return;
        }
        let secret: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(11).wrapping_add(7));
        let wrong: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(17).wrapping_add(3));

        // Packet minimum length is 40 (19 header + 5 payload + 16 tag), plus verify 0..=128 at tag level.
        let mut lengths: Vec<usize> = (0..=128).collect();
        lengths.extend([255, 256, 512, 1200]);
        for len in lengths {
            let p1 = seal_len(&secret, 1, len);
            let p2 = seal_len(&secret, 2, len + 5);
            let ordered = [p1.as_slice(), p2.as_slice()];
            unsafe {
                assert!(
                    verify_packets_tag_x86(&secret, &ordered),
                    "expected match for payload len {len}"
                );
                assert!(
                    !verify_packets_tag_x86(&wrong, &ordered),
                    "expected mismatch with wrong key for len {len}"
                );
                for bit_pos in [0usize, 7, 15, 19, p1.len() - 16, p1.len() - 1] {
                    let mut tampered = p1.clone();
                    tampered[bit_pos] ^= 0x01;
                    assert!(
                        !verify_packets_tag_x86(&secret, &[tampered.as_slice(), p2.as_slice()]),
                        "expected mismatch when flipping byte {bit_pos} at len {len}"
                    );
                }
            }
        }
    }

    #[test]
    fn finds_keys_at_unaligned_and_boundary_offsets() {
        let secret: [u8; 32] = std::array::from_fn(|i| i as u8 + 40);
        let packets = [seal(&secret, 10), seal(&secret, 11)];
        let stop = AtomicBool::new(false);
        let scanner = PreparedScanner::new(&packets).unwrap();
        let data_len = 192usize;
        for offset in [0usize, 1, 3, 7, 31, 32, 33, 63, 64, data_len - 40] {
            let mut data = vec![0xAAu8; data_len];
            // Sprinkle partial false headers (`32, 0, 0`) to exercise SIMD filtering.
            data[5..8].copy_from_slice(&[32, 0, 0]);
            data[offset..offset + 8].copy_from_slice(&32u64.to_le_bytes());
            data[offset + 8..offset + 40].copy_from_slice(&secret);
            let mut control = ScanControl {
                stop: &stop,
                deadline: Instant::now() + Duration::from_secs(5),
                candidates: 0,
            };
            let found = scanner.scan(&data, &mut control).unwrap().unwrap();
            assert_eq!(*found, secret, "failed at offset {offset}");
        }
    }

    #[test]
    fn filters_non_keys_and_authenticates_every_packet() {
        let secret = std::array::from_fn(|i| i as u8 + 32);
        let mut data = vec![0; 128];
        data[..8].copy_from_slice(&32u64.to_le_bytes());
        data[64..72].copy_from_slice(&32u64.to_le_bytes());
        data[72..104].copy_from_slice(&secret);
        let packets = [seal(&secret, 1), seal(&secret, 2)];
        let stop = AtomicBool::new(false);
        let mut control = ScanControl {
            stop: &stop,
            deadline: Instant::now() + Duration::from_secs(5),
            candidates: 0,
        };
        let found = scan_candidates(&data, &packets, &mut control)
            .unwrap()
            .unwrap();
        assert_eq!(*found, secret);
        assert_eq!(control.candidates, 1);
        let mut corrupt = packets;
        corrupt[1][5] ^= 1;
        assert!(
            scan_candidates(&data, &corrupt, &mut control)
                .unwrap()
                .is_none()
        );
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            scan_candidates(&data, &corrupt, &mut control).err(),
            Some(ScanAbort::Cancelled)
        );
        stop.store(false, Ordering::Relaxed);
        control.deadline = Instant::now();
        assert_eq!(
            scan_candidates(&data, &corrupt, &mut control).err(),
            Some(ScanAbort::Deadline)
        );
    }

    #[test]
    #[ignore = "Explicit 8.3 GiB CPU-only scan benchmark; no real pagefile or secrets"]
    fn benchmark_scan_8455_mib() {
        let mut data = vec![0; 64 * 1024 * 1024];
        for (index, object) in data.as_chunks_mut::<512>().0.iter_mut().enumerate() {
            object[..8].copy_from_slice(&32u64.to_le_bytes());
            // Mostly low-diversity objects, with one random-looking false key
            // every 64 KiB. Neither fixture nor packet uses real session data.
            if index % 128 == 0 {
                for (i, byte) in object[8..40].iter_mut().enumerate() {
                    *byte = (i as u8).wrapping_add(index as u8);
                }
            } else {
                object[8..40].fill(9);
            }
        }
        let secret = std::array::from_fn(|i| (i as u8).wrapping_mul(7));
        let packets = [seal(&secret, 1), seal(&secret, 2)];
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        let mut control = ScanControl {
            stop: &stop,
            deadline: started + Duration::from_secs(60),
            candidates: 0,
        };
        let mut scanned = 0usize;
        let total = 8455usize * 1024 * 1024;
        while scanned < total {
            let count = data.len().min(total - scanned);
            assert!(
                scan_candidates(std::hint::black_box(&data[..count]), &packets, &mut control)
                    .unwrap()
                    .is_none()
            );
            scanned += count;
        }
        let elapsed = started.elapsed().as_secs_f64();
        println!(
            "CPU scan: {scanned} bytes in {elapsed:.3}s, {:.1} MiB/s, {} candidate authentications",
            scanned as f64 / 1048576.0 / elapsed,
            control.candidates
        );
    }
}
