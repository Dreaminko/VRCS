//! Core Audio capture worker: passive AUHAL microphone + macOS 14.2+ Process Taps.

use std::cell::UnsafeCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering, fence};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use super::super::tap::{TAP_RATE, TapResampler};
use super::super::{AudioError, CHUNK_FRAMES};
use super::devices::{
    AGGREGATE_UID_PREFIX, ProcessMatchCache, device_is_alive, resolve_device,
    translate_pid_to_process_object,
};
use super::ffi::*;
use super::{CaptureTarget, DeviceDirection};
use crate::models::AudioDevice;
use crate::vision::MicrophoneTap;

const RING_CAPACITY_SAMPLES: usize = 131_072; // 2^17 samples (~2.7s @ 48 kHz)
const WAKE_INTERVAL: Duration = Duration::from_millis(50);
const RECOVERY_DELAY: Duration = Duration::from_millis(150);
const MAX_RECOVERY_DELAY: Duration = Duration::from_secs(5);
const EXPLICIT_RECONNECT_WINDOW: Duration = Duration::from_millis(1800);
const EXPLICIT_RETRY_DELAY: Duration = Duration::from_millis(250);
const HEALTHY_RESET_AGE: Duration = Duration::from_secs(5);
const PROCESS_LIVENESS_INTERVAL: Duration = Duration::from_secs(3);
const MAX_TIMING_GAP: Duration = Duration::from_millis(250);
const DEFAULT_MAX_CALLBACK_FRAMES: usize = 8192;

#[derive(Clone, Copy, Debug)]
pub(super) enum PcmSampleFormat {
    Float32 { non_interleaved: bool },
    SignedInt16 { non_interleaved: bool },
    SignedInt32 { non_interleaved: bool },
}

impl PcmSampleFormat {
    fn from_asbd(asbd: &AudioStreamBasicDescription) -> Result<Self, AudioError> {
        if asbd.mFormatID != kAudioFormatLinearPCM || asbd.mChannelsPerFrame == 0 {
            return Err(AudioError::with_code(
                "audio.unsupported_format",
                "Core Audio stream did not provide linear PCM audio",
            ));
        }
        let non_interleaved = (asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0;
        let is_float = (asbd.mFormatFlags & kAudioFormatFlagIsFloat) != 0;
        let is_signed_int = (asbd.mFormatFlags & kAudioFormatFlagIsSignedInteger) != 0;
        let is_big_endian = (asbd.mFormatFlags & kAudioFormatFlagIsBigEndian) != 0;
        if is_big_endian {
            return Err(AudioError::with_code(
                "audio.unsupported_format",
                "Big-endian Core Audio streams are unsupported",
            ));
        }
        match (is_float, is_signed_int, asbd.mBitsPerChannel) {
            (true, _, 32) => Ok(Self::Float32 { non_interleaved }),
            (false, true, 16) => Ok(Self::SignedInt16 { non_interleaved }),
            (false, true, 32) => Ok(Self::SignedInt32 { non_interleaved }),
            _ => Err(AudioError::with_code(
                "audio.unsupported_format",
                format!(
                    "Unsupported Core Audio PCM format ({}-bit, flags={:#x})",
                    asbd.mBitsPerChannel, asbd.mFormatFlags
                ),
            )),
        }
    }
}

#[repr(align(64))]
struct CachePadded<T>(T);

/// Wait-free single-producer, single-consumer (SPSC) PCM ring buffer.
///
/// The real-time Core Audio callback thread is the sole producer and writes samples
/// without taking any mutex or allocating memory. The capture worker thread is the
/// sole consumer and drains contiguous slices via `Acquire`/`Release` atomic indices.
pub(super) struct PcmRing {
    buffer: Box<[UnsafeCell<f32>]>,
    mask: usize,
    capacity: usize,
    write: CachePadded<AtomicUsize>,
    read: CachePadded<AtomicUsize>,
    epoch: Instant,
    /// `0` means no write yet; `n + 1` means `epoch + Duration::from_nanos(n)`.
    last_write_nanos: AtomicU64,
    dropped: AtomicU64,
    consumer_waiting: AtomicBool,
    wait_lock: Mutex<()>,
    ready: Condvar,
}

// SAFETY: `PcmRing` upholds SPSC disjointness via `Acquire`/`Release` synchronization on
// `read` and `write`. Producer threads only mutate slots in `[write, read + capacity)`,
// while the consumer thread only reads slots in `[read, write)`.
unsafe impl Sync for PcmRing {}

struct SpscWriter<'a> {
    ring: &'a PcmRing,
    write: usize,
    free: usize,
}

impl<'a> SpscWriter<'a> {
    #[inline]
    fn new(ring: &'a PcmRing) -> Self {
        let write = ring.write.0.load(Ordering::Relaxed);
        let read = ring.read.0.load(Ordering::Acquire);
        let used = write.wrapping_sub(read);
        let free = ring.capacity.saturating_sub(used);
        Self { ring, write, free }
    }

    #[inline]
    fn push_sample(&mut self, sample: f32) -> bool {
        if self.free == 0 {
            return false;
        }
        let slot = self.write & self.ring.mask;
        // SAFETY: `self.free > 0` guarantees `slot` is outside the consumer's readable range
        // `[read, write)`, and SPSC discipline guarantees no other producer writes concurrently.
        unsafe {
            *self.ring.buffer[slot].get() = sample;
        }
        self.write = self.write.wrapping_add(1);
        self.free -= 1;
        true
    }

    #[inline]
    fn commit(self) {
        self.ring.write.0.store(self.write, Ordering::Release);
    }
}

impl PcmRing {
    fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        let slot_count = capacity.next_power_of_two();
        let mut buffer = Vec::with_capacity(slot_count);
        buffer.resize_with(slot_count, || UnsafeCell::new(0.0));
        Self {
            buffer: buffer.into_boxed_slice(),
            mask: slot_count - 1,
            capacity,
            write: CachePadded(AtomicUsize::new(0)),
            read: CachePadded(AtomicUsize::new(0)),
            epoch: Instant::now(),
            last_write_nanos: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            consumer_waiting: AtomicBool::new(false),
            wait_lock: Mutex::new(()),
            ready: Condvar::new(),
        }
    }

    #[inline]
    fn available_len(&self) -> usize {
        let read = self.read.0.load(Ordering::Relaxed);
        let write = self.write.0.load(Ordering::Acquire);
        write.wrapping_sub(read)
    }

    #[cfg(test)]
    #[inline]
    fn free_len(&self) -> usize {
        let write = self.write.0.load(Ordering::Relaxed);
        let read = self.read.0.load(Ordering::Acquire);
        self.capacity.saturating_sub(write.wrapping_sub(read))
    }

    #[inline]
    fn record_last_write(&self, now: Instant) {
        let elapsed_nanos = now
            .saturating_duration_since(self.epoch)
            .as_nanos()
            .min(u128::from(u64::MAX - 1)) as u64;
        self.last_write_nanos
            .store(elapsed_nanos + 1, Ordering::Release);
    }

    #[inline]
    fn last_write(&self) -> Option<Instant> {
        let raw = self.last_write_nanos.load(Ordering::Acquire);
        (raw != 0).then(|| self.epoch + Duration::from_nanos(raw - 1))
    }

    /// Real-time audio callback entry point: wait-free, never allocates, never blocks.
    fn try_push_buffer_list(
        &self,
        list: &AudioBufferList,
        format: PcmSampleFormat,
        expected_channels: u32,
        now: Instant,
    ) {
        let buffer_count = list.mNumberBuffers as usize;
        if buffer_count == 0 {
            return;
        }
        let buffers = unsafe { std::slice::from_raw_parts(list.mBuffers.as_ptr(), buffer_count) };
        let pushed_ok = push_mono_downmix(self, buffers, format, expected_channels);
        if !pushed_ok {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        self.record_last_write(now);
        // Pair with the consumer's `SeqCst` store to `consumer_waiting` before re-checking
        // `available_len()` so wakeups are not missed when the consumer is about to sleep.
        fence(Ordering::SeqCst);
        if self.consumer_waiting.load(Ordering::Relaxed) {
            self.ready.notify_one();
        }
    }

    fn drain_into(&self, out: &mut Vec<f32>) -> Option<Instant> {
        let read = self.read.0.load(Ordering::Relaxed);
        let write = self.write.0.load(Ordering::Acquire);
        let available = write.wrapping_sub(read);
        if available > 0 {
            let slot_count = self.mask + 1;
            let start = read & self.mask;
            let first_len = available.min(slot_count - start);
            let second_len = available - first_len;

            out.reserve(available);
            // SAFETY: `write.load(Acquire)` synchronizes with the producer's `write.store(Release)`,
            // ensuring all slots in `[read, write)` are initialized and will not be overwritten
            // until `self.read` is advanced below. `UnsafeCell<f32>` is `#[repr(transparent)]`.
            let first_slice = unsafe {
                std::slice::from_raw_parts(self.buffer.as_ptr().add(start).cast::<f32>(), first_len)
            };
            out.extend_from_slice(first_slice);
            if second_len > 0 {
                let second_slice = unsafe {
                    std::slice::from_raw_parts(self.buffer.as_ptr().cast::<f32>(), second_len)
                };
                out.extend_from_slice(second_slice);
            }
            self.read
                .0
                .store(read.wrapping_add(available), Ordering::Release);
        }
        self.last_write()
    }
}

fn drain_ring_wait(
    ring: &PcmRing,
    timeout: Duration,
    out: &mut Vec<f32>,
) -> (u64, Option<Instant>) {
    out.clear();
    let mut last_write = ring.drain_into(out);
    if out.is_empty() {
        {
            let guard = ring.wait_lock.lock().expect("coreaudio ring wait lock");
            ring.consumer_waiting.store(true, Ordering::SeqCst);
            if ring.available_len() == 0 {
                let _ = ring
                    .ready
                    .wait_timeout(guard, timeout)
                    .expect("coreaudio ring wait");
            }
            ring.consumer_waiting.store(false, Ordering::Relaxed);
        }
        last_write = ring.drain_into(out);
    }
    let dropped = ring.dropped.swap(0, Ordering::AcqRel);
    (dropped, last_write)
}

#[inline]
fn decode_f32_le(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[inline]
fn decode_i16_le(bytes: &[u8], offset: usize) -> f32 {
    const INV_I16: f32 = 1.0 / 32768.0;
    f32::from(i16::from_le_bytes([bytes[offset], bytes[offset + 1]])) * INV_I16
}

#[inline]
fn decode_i32_le(bytes: &[u8], offset: usize) -> f32 {
    const INV_I32: f64 = 1.0 / 2_147_483_648.0;
    (i32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]) as f64
        * INV_I32) as f32
}

fn push_mono_downmix(
    ring: &PcmRing,
    buffers: &[AudioBuffer],
    format: PcmSampleFormat,
    expected_channels: u32,
) -> bool {
    let mut writer = SpscWriter::new(ring);
    let mut all_fit = true;
    match format {
        PcmSampleFormat::Float32 {
            non_interleaved: true,
        }
        | PcmSampleFormat::SignedInt16 {
            non_interleaved: true,
        }
        | PcmSampleFormat::SignedInt32 {
            non_interleaved: true,
        } => {
            let sample_bytes = match format {
                PcmSampleFormat::SignedInt16 { .. } => 2usize,
                _ => 4usize,
            };
            let valid_buffers = buffers
                .iter()
                .filter(|buf| !buf.mData.is_null() && buf.mDataByteSize > 0)
                .count();
            if valid_buffers == 0 {
                return true;
            }
            let frames = buffers
                .iter()
                .filter(|buf| !buf.mData.is_null() && buf.mDataByteSize > 0)
                .map(|buf| (buf.mDataByteSize as usize) / sample_bytes)
                .min()
                .unwrap_or(0);
            let inv = 1.0 / valid_buffers as f32;
            for frame_idx in 0..frames {
                let mut sum = 0.0f32;
                let offset = frame_idx * sample_bytes;
                for buf in buffers {
                    if buf.mData.is_null() || (buf.mDataByteSize as usize) < offset + sample_bytes {
                        continue;
                    }
                    let slice = unsafe {
                        std::slice::from_raw_parts(
                            buf.mData.cast::<u8>(),
                            buf.mDataByteSize as usize,
                        )
                    };
                    sum += match format {
                        PcmSampleFormat::Float32 { .. } => decode_f32_le(slice, offset),
                        PcmSampleFormat::SignedInt16 { .. } => decode_i16_le(slice, offset),
                        PcmSampleFormat::SignedInt32 { .. } => decode_i32_le(slice, offset),
                    };
                }
                if !writer.push_sample(sum * inv) {
                    all_fit = false;
                    break;
                }
            }
        }
        PcmSampleFormat::Float32 {
            non_interleaved: false,
        } => {
            for buf in buffers {
                if buf.mData.is_null() || buf.mDataByteSize == 0 {
                    continue;
                }
                let channels = buf.mNumberChannels.max(expected_channels).max(1) as usize;
                let frame_bytes = channels * 4;
                let slice = unsafe {
                    std::slice::from_raw_parts(buf.mData.cast::<u8>(), buf.mDataByteSize as usize)
                };
                let inv = 1.0 / channels as f32;
                for frame in slice.chunks_exact(frame_bytes) {
                    let mut sum = 0.0f32;
                    for ch in 0..channels {
                        sum += decode_f32_le(frame, ch * 4);
                    }
                    if !writer.push_sample(sum * inv) {
                        all_fit = false;
                        break;
                    }
                }
            }
        }
        PcmSampleFormat::SignedInt16 {
            non_interleaved: false,
        } => {
            for buf in buffers {
                if buf.mData.is_null() || buf.mDataByteSize == 0 {
                    continue;
                }
                let channels = buf.mNumberChannels.max(expected_channels).max(1) as usize;
                let frame_bytes = channels * 2;
                let slice = unsafe {
                    std::slice::from_raw_parts(buf.mData.cast::<u8>(), buf.mDataByteSize as usize)
                };
                let inv = 1.0 / channels as f32;
                for frame in slice.chunks_exact(frame_bytes) {
                    let mut sum = 0.0f32;
                    for ch in 0..channels {
                        sum += decode_i16_le(frame, ch * 2);
                    }
                    if !writer.push_sample(sum * inv) {
                        all_fit = false;
                        break;
                    }
                }
            }
        }
        PcmSampleFormat::SignedInt32 {
            non_interleaved: false,
        } => {
            for buf in buffers {
                if buf.mData.is_null() || buf.mDataByteSize == 0 {
                    continue;
                }
                let channels = buf.mNumberChannels.max(expected_channels).max(1) as usize;
                let frame_bytes = channels * 4;
                let slice = unsafe {
                    std::slice::from_raw_parts(buf.mData.cast::<u8>(), buf.mDataByteSize as usize)
                };
                let inv = 1.0 / channels as f32;
                for frame in slice.chunks_exact(frame_bytes) {
                    let mut sum = 0.0f32;
                    for ch in 0..channels {
                        sum += decode_i32_le(frame, ch * 4);
                    }
                    if !writer.push_sample(sum * inv) {
                        all_fit = false;
                        break;
                    }
                }
            }
        }
    }
    writer.commit();
    all_fit
}

struct ChunkEmitter {
    output_rate: u32,
    resampler: TapResampler,
    tap_resampler: TapResampler,
    pending: VecDeque<f32>,
    origin: Option<Instant>,
    emitted_frames: u64,
}

impl ChunkEmitter {
    fn new(input_rate: u32, output_rate: u32) -> Self {
        Self {
            output_rate,
            resampler: TapResampler::with_output_rate(input_rate.max(1), output_rate.max(1)),
            tap_resampler: TapResampler::new(output_rate.max(1)),
            pending: VecDeque::with_capacity(CHUNK_FRAMES * 4),
            origin: None,
            emitted_frames: 0,
        }
    }

    fn duration(&self, frames: u64) -> Duration {
        Duration::from_nanos(
            frames.saturating_mul(1_000_000_000) / u64::from(self.output_rate.max(1)),
        )
    }

    fn reset_timeline(&mut self, tap: Option<&MicrophoneTap>, reason: &str) {
        self.resampler.reset();
        self.tap_resampler.reset();
        self.pending.clear();
        self.origin = None;
        self.emitted_frames = 0;
        if let Some(tap) = tap {
            tap.discontinuity(reason);
        }
    }

    fn push_and_publish(
        &mut self,
        mono_input: &[f32],
        now: Instant,
        dropped_callbacks: u64,
        tx: &mpsc::Sender<Vec<f32>>,
        tap: Option<&MicrophoneTap>,
    ) {
        if dropped_callbacks != 0 {
            tracing::warn!(dropped_callbacks, "Core Audio callback ring overflowed");
            self.reset_timeline(tap, "Core Audio input experienced a buffer drop");
        }
        if mono_input.is_empty() {
            return;
        }
        let resampled = self.resampler.resample(mono_input);
        if resampled.is_empty() {
            return;
        }
        let chunk_duration = self.duration(resampled.len() as u64);
        if let Some(origin) = self.origin {
            let expected_end = origin
                + self
                    .duration(self.emitted_frames + (self.pending.len() + resampled.len()) as u64);
            if now.saturating_duration_since(expected_end) > MAX_TIMING_GAP
                || expected_end.saturating_duration_since(now) > MAX_TIMING_GAP
            {
                self.reset_timeline(tap, "Core Audio timing jumped");
            }
        }
        let origin = *self
            .origin
            .get_or_insert_with(|| now.checked_sub(chunk_duration).unwrap_or(now));
        self.pending.extend(resampled);

        while self.pending.len() >= CHUNK_FRAMES {
            let mut chunk = Vec::with_capacity(CHUNK_FRAMES);
            for _ in 0..CHUNK_FRAMES {
                if let Some(sample) = self.pending.pop_front() {
                    chunk.push(sample);
                }
            }
            let start = origin + self.duration(self.emitted_frames);
            self.emitted_frames += CHUNK_FRAMES as u64;
            let end = origin + self.duration(self.emitted_frames);
            if let Some(tap) = tap {
                if self.output_rate == TAP_RATE {
                    tap.push(&chunk, start, end);
                } else {
                    let tap_samples = self.tap_resampler.resample(&chunk);
                    if !tap_samples.is_empty() {
                        tap.push(&tap_samples, start, end);
                    }
                }
            }
            match tx.try_send(chunk) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    tracing::warn!("Core Audio PCM consumer queue overflowed");
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    self.pending.clear();
                    break;
                }
            }
        }
    }
}

struct ListenerFlags {
    default_changed: AtomicBool,
    device_dead: AtomicBool,
    format_changed: AtomicBool,
    process_list_changed: AtomicBool,
    process_running_changed: AtomicBool,
}

impl ListenerFlags {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            default_changed: AtomicBool::new(false),
            device_dead: AtomicBool::new(false),
            format_changed: AtomicBool::new(false),
            process_list_changed: AtomicBool::new(false),
            process_running_changed: AtomicBool::new(false),
        })
    }
}

unsafe extern "C" fn property_listener_proc(
    _object_id: AudioObjectID,
    count: u32,
    addresses: *const AudioObjectPropertyAddress,
    client_data: *mut c_void,
) -> i32 {
    if client_data.is_null() || addresses.is_null() {
        return 0;
    }
    let flags = unsafe { &*(client_data as *const ListenerFlags) };
    let addrs = unsafe { std::slice::from_raw_parts(addresses, count as usize) };
    for addr in addrs {
        match addr.mSelector {
            x if x == kAudioHardwarePropertyDefaultInputDevice
                || x == kAudioHardwarePropertyDefaultOutputDevice =>
            {
                flags.default_changed.store(true, Ordering::Release);
            }
            x if x == kAudioDevicePropertyDeviceIsAlive => {
                flags.device_dead.store(true, Ordering::Release);
            }
            x if x == kAudioDevicePropertyNominalSampleRate => {
                flags.format_changed.store(true, Ordering::Release);
            }
            x if x == kAudioHardwarePropertyProcessObjectList => {
                flags.process_list_changed.store(true, Ordering::Release);
            }
            x if x == kAudioProcessPropertyIsRunningOutput => {
                flags.process_running_changed.store(true, Ordering::Release);
            }
            _ => {}
        }
    }
    0
}

struct ListenerRegistration {
    object_id: AudioObjectID,
    address: AudioObjectPropertyAddress,
    flags_ptr: *mut c_void,
}

impl ListenerRegistration {
    fn register(
        object_id: AudioObjectID,
        address: AudioObjectPropertyAddress,
        flags: &Arc<ListenerFlags>,
    ) -> Option<Self> {
        let flags_ptr = Arc::into_raw(Arc::clone(flags)).cast_mut().cast();
        let status = unsafe {
            AudioObjectAddPropertyListener(object_id, &address, property_listener_proc, flags_ptr)
        };
        if status == 0 {
            Some(Self {
                object_id,
                address,
                flags_ptr,
            })
        } else {
            unsafe { drop(Arc::from_raw(flags_ptr.cast::<ListenerFlags>())) };
            None
        }
    }
}

impl Drop for ListenerRegistration {
    fn drop(&mut self) {
        unsafe {
            let _ = AudioObjectRemovePropertyListener(
                self.object_id,
                &self.address,
                property_listener_proc,
                self.flags_ptr,
            );
            drop(Arc::from_raw(self.flags_ptr.cast::<ListenerFlags>()));
        }
    }
}

struct AuhalCallbackState {
    audio_unit: AudioUnit,
    ring: Arc<PcmRing>,
    channels: u32,
    format: PcmSampleFormat,
    max_frames: usize,
    scratch: Vec<u8>,
    abl_storage: Vec<u64>,
}

unsafe extern "C" fn auhal_input_callback(
    ref_con: *mut c_void,
    action_flags: *mut u32,
    time_stamp: *const AudioTimeStamp,
    bus_number: u32,
    number_frames: u32,
    _io_data: *mut AudioBufferList,
) -> i32 {
    if ref_con.is_null() {
        return 0;
    }
    let state = unsafe { &mut *(ref_con as *mut AuhalCallbackState) };
    let frames = number_frames as usize;
    if frames == 0 || frames > state.max_frames {
        return 0;
    }
    let byte_len = frames * (state.channels as usize) * 4;
    if byte_len > state.scratch.len() {
        return 0;
    }
    let abl = unsafe { &mut *(state.abl_storage.as_mut_ptr() as *mut AudioBufferList) };
    abl.mNumberBuffers = 1;
    abl.mBuffers[0] = AudioBuffer {
        mNumberChannels: state.channels,
        mDataByteSize: byte_len as u32,
        mData: state.scratch.as_mut_ptr().cast(),
    };
    let status = unsafe {
        AudioUnitRender(
            state.audio_unit,
            action_flags,
            time_stamp,
            bus_number,
            number_frames,
            abl,
        )
    };
    if status == 0 {
        state
            .ring
            .try_push_buffer_list(abl, state.format, state.channels, Instant::now());
    }
    0
}

struct AuhalSession {
    unit: AudioUnit,
    started: bool,
    initialized: bool,
    callback_state: *mut AuhalCallbackState,
}

impl Drop for AuhalSession {
    fn drop(&mut self) {
        if self.started {
            unsafe {
                let _ = AudioOutputUnitStop(self.unit);
            }
        }
        if self.initialized {
            unsafe {
                let _ = AudioUnitUninitialize(self.unit);
            }
        }
        if !self.unit.is_null() {
            unsafe {
                let _ = AudioComponentInstanceDispose(self.unit);
            }
        }
        if !self.callback_state.is_null() {
            unsafe {
                drop(Box::from_raw(self.callback_state));
            }
        }
    }
}

fn open_auhal_input(
    device_id: AudioObjectID,
    ring: Arc<PcmRing>,
) -> Result<(AuhalSession, u32), AudioError> {
    let desc = AudioComponentDescription {
        componentType: kAudioUnitType_Output,
        componentSubType: kAudioUnitSubType_HALOutput,
        componentManufacturer: kAudioUnitManufacturer_Apple,
        componentFlags: 0,
        componentFlagsMask: 0,
    };
    let component = unsafe { AudioComponentFindNext(ptr::null_mut(), &desc) };
    if component.is_null() {
        return Err(AudioError::new("Core Audio AUHAL component was not found"));
    }
    let mut unit: AudioUnit = ptr::null_mut();
    let status = unsafe { AudioComponentInstanceNew(component, &mut unit) };
    if status != 0 || unit.is_null() {
        return Err(osstatus_err("Failed to open Core Audio AUHAL unit", status));
    }
    let mut session = AuhalSession {
        unit,
        started: false,
        initialized: false,
        callback_state: ptr::null_mut(),
    };

    let enable_io: u32 = 1;
    let disable_io: u32 = 0;
    let status = unsafe {
        AudioUnitSetProperty(
            unit,
            kAudioOutputUnitProperty_EnableIO,
            kAudioUnitScope_Input,
            1,
            (&enable_io as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if status != 0 {
        return Err(osstatus_err("Failed to enable AUHAL input bus", status));
    }
    let status = unsafe {
        AudioUnitSetProperty(
            unit,
            kAudioOutputUnitProperty_EnableIO,
            kAudioUnitScope_Output,
            0,
            (&disable_io as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if status != 0 {
        return Err(osstatus_err("Failed to disable AUHAL output bus", status));
    }
    let status = unsafe {
        AudioUnitSetProperty(
            unit,
            kAudioOutputUnitProperty_CurrentDevice,
            kAudioUnitScope_Global,
            0,
            (&device_id as *const AudioObjectID).cast(),
            std::mem::size_of::<AudioObjectID>() as u32,
        )
    };
    if status != 0 {
        return Err(AudioError::retryable_with_code(
            "audio.device_unavailable",
            format!("Failed to bind AUHAL input device (OSStatus {status})"),
        ));
    }

    let mut hw_asbd = AudioStreamBasicDescription::default();
    let mut asbd_size = std::mem::size_of::<AudioStreamBasicDescription>() as u32;
    let status = unsafe {
        AudioUnitGetProperty(
            unit,
            kAudioUnitProperty_StreamFormat,
            kAudioUnitScope_Input,
            1,
            (&mut hw_asbd as *mut AudioStreamBasicDescription).cast(),
            &mut asbd_size,
        )
    };
    if status != 0 || hw_asbd.mSampleRate <= 0.0 {
        return Err(osstatus_err(
            "Failed to query AUHAL hardware format",
            status,
        ));
    }
    let channels = hw_asbd.mChannelsPerFrame.max(1);
    let client_asbd = AudioStreamBasicDescription {
        mSampleRate: hw_asbd.mSampleRate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: channels * 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: channels * 4,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    let status = unsafe {
        AudioUnitSetProperty(
            unit,
            kAudioUnitProperty_StreamFormat,
            kAudioUnitScope_Output,
            1,
            (&client_asbd as *const AudioStreamBasicDescription).cast(),
            std::mem::size_of::<AudioStreamBasicDescription>() as u32,
        )
    };
    if status != 0 {
        return Err(osstatus_err(
            "Failed to configure AUHAL Float32 stream format",
            status,
        ));
    }

    let should_allocate: u32 = 0;
    let _ = unsafe {
        AudioUnitSetProperty(
            unit,
            kAudioUnitProperty_ShouldAllocateBuffer,
            kAudioUnitScope_Output,
            1,
            (&should_allocate as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };

    let mut max_frames = DEFAULT_MAX_CALLBACK_FRAMES as u32;
    let mut max_frames_size = std::mem::size_of::<u32>() as u32;
    let _ = unsafe {
        AudioUnitGetProperty(
            unit,
            kAudioUnitProperty_MaximumFramesPerSlice,
            kAudioUnitScope_Global,
            0,
            (&mut max_frames as *mut u32).cast(),
            &mut max_frames_size,
        )
    };
    let max_frames = (max_frames as usize).max(DEFAULT_MAX_CALLBACK_FRAMES);
    let scratch_bytes = max_frames * (channels as usize) * 4;
    let abl_words = std::mem::size_of::<AudioBufferList>().div_ceil(std::mem::size_of::<u64>());
    let cb_state = Box::into_raw(Box::new(AuhalCallbackState {
        audio_unit: unit,
        ring,
        channels,
        format: PcmSampleFormat::Float32 {
            non_interleaved: false,
        },
        max_frames,
        scratch: vec![0u8; scratch_bytes],
        abl_storage: vec![0u64; abl_words.max(4)],
    }));
    session.callback_state = cb_state;

    let callback_struct = AURenderCallbackStruct {
        inputProc: Some(auhal_input_callback),
        inputProcRefCon: cb_state.cast(),
    };
    let status = unsafe {
        AudioUnitSetProperty(
            unit,
            kAudioOutputUnitProperty_SetInputCallback,
            kAudioUnitScope_Global,
            0,
            (&callback_struct as *const AURenderCallbackStruct).cast(),
            std::mem::size_of::<AURenderCallbackStruct>() as u32,
        )
    };
    if status != 0 {
        return Err(osstatus_err(
            "Failed to attach AUHAL input callback",
            status,
        ));
    }

    let status = unsafe { AudioUnitInitialize(unit) };
    if status != 0 {
        return Err(osstatus_err("Failed to initialize AUHAL unit", status));
    }
    session.initialized = true;

    let status = unsafe { AudioOutputUnitStart(unit) };
    if status != 0 {
        return Err(AudioError::retryable_with_code(
            "audio.unavailable",
            format!("Failed to start AUHAL microphone capture (OSStatus {status})"),
        ));
    }
    session.started = true;

    Ok((session, hw_asbd.mSampleRate.round().max(8_000.0) as u32))
}

struct IoProcCallbackState {
    ring: Arc<PcmRing>,
    format: PcmSampleFormat,
    channels: u32,
}

unsafe extern "C" fn aggregate_device_io_proc(
    _device: AudioObjectID,
    _now: *const AudioTimeStamp,
    input_data: *const AudioBufferList,
    _input_time: *const AudioTimeStamp,
    _output_data: *mut AudioBufferList,
    _output_time: *const AudioTimeStamp,
    client_data: *mut c_void,
) -> i32 {
    if client_data.is_null() || input_data.is_null() {
        return 0;
    }
    let state = unsafe { &*(client_data as *const IoProcCallbackState) };
    let list = unsafe { &*input_data };
    state
        .ring
        .try_push_buffer_list(list, state.format, state.channels, Instant::now());
    0
}

struct TapSession {
    io_proc_id: AudioDeviceIOProcID,
    aggregate: AggregateDeviceHandle,
    _tap: ProcessTapHandle,
    callback_state: *mut IoProcCallbackState,
    started: bool,
}

impl Drop for TapSession {
    fn drop(&mut self) {
        if self.started && !self.io_proc_id.is_null() {
            unsafe {
                let _ = AudioDeviceStop(self.aggregate.device_id, self.io_proc_id);
            }
        }
        if !self.io_proc_id.is_null() {
            unsafe {
                let _ = AudioDeviceDestroyIOProcID(self.aggregate.device_id, self.io_proc_id);
            }
        }
        if !self.callback_state.is_null() {
            unsafe {
                drop(Box::from_raw(self.callback_state));
            }
        }
    }
}

fn start_tap_session(
    mode: TapMode<'_>,
    ring: Arc<PcmRing>,
) -> Result<(TapSession, u32), AudioError> {
    let tap = create_process_tap(mode)?;
    let agg_uid = format!("{AGGREGATE_UID_PREFIX}{}", uuid::Uuid::new_v4());
    let aggregate = create_tap_aggregate_device("VRCS Audio Tap", &agg_uid, &tap.uid)?;

    let asbd = get_property_value::<AudioStreamBasicDescription>(
        aggregate.device_id,
        &property_address(
            kAudioDevicePropertyStreamFormat,
            kAudioObjectPropertyScopeInput,
        ),
    )
    .ok()
    .filter(|fmt| fmt.mSampleRate > 0.0 && fmt.mChannelsPerFrame > 0)
    .unwrap_or(tap.format);
    let sample_rate = asbd.mSampleRate.round().max(8_000.0) as u32;
    let format = PcmSampleFormat::from_asbd(&asbd)?;
    let channels = asbd.mChannelsPerFrame.max(1);

    let cb_state = Box::into_raw(Box::new(IoProcCallbackState {
        ring,
        format,
        channels,
    }));
    let mut io_proc_id: AudioDeviceIOProcID = ptr::null_mut();
    let status = unsafe {
        AudioDeviceCreateIOProcID(
            aggregate.device_id,
            aggregate_device_io_proc,
            cb_state.cast(),
            &mut io_proc_id,
        )
    };
    if status != 0 || io_proc_id.is_null() {
        unsafe { drop(Box::from_raw(cb_state)) };
        return Err(AudioError::retryable_with_code(
            "audio.unavailable",
            format!("AudioDeviceCreateIOProcID failed (OSStatus {status})"),
        ));
    }

    let mut session = TapSession {
        io_proc_id,
        aggregate,
        _tap: tap,
        callback_state: cb_state,
        started: false,
    };
    let status = unsafe { AudioDeviceStart(session.aggregate.device_id, session.io_proc_id) };
    if status != 0 {
        return Err(AudioError::retryable_with_code(
            "audio.unavailable",
            format!("AudioDeviceStart for tap failed (OSStatus {status})"),
        ));
    }
    session.started = true;
    Ok((session, sample_rate))
}

fn process_audio_device(pid: u32, rate: u32) -> AudioDevice {
    let key = format!("coreaudio:process:{pid}");
    AudioDevice {
        id: crate::audio::device_id(&key),
        device_key: Some(key),
        name: "VRChat".into(),
        is_default: false,
        is_loopback: true,
        sample_rate: rate,
        channels: 1,
    }
}

fn publish_ready(
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    first_ready: &mut bool,
    mut device: AudioDevice,
    output_rate: u32,
) -> Result<(), AudioError> {
    if !*first_ready {
        device.sample_rate = output_rate;
        device.channels = 1;
        ready
            .send(Ok(device))
            .map_err(|_| AudioError::new("Capture startup receiver was closed"))?;
        *first_ready = true;
    }
    Ok(())
}

fn run_microphone(
    backend_id: Option<&str>,
    output_rate: u32,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Vec<f32>>,
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    tap: Option<&MicrophoneTap>,
    first_ready: &mut bool,
) -> Result<(), AudioError> {
    if microphone_authorization_denied() {
        return Err(AudioError::with_code(
            "audio.permission_denied",
            "Microphone access was denied by macOS Privacy & Security settings",
        ));
    }
    let resolved = resolve_device(backend_id, DeviceDirection::Capture)?;
    let ring = Arc::new(PcmRing::new(RING_CAPACITY_SAMPLES));
    let (_session, native_rate) = open_auhal_input(resolved.device_id, Arc::clone(&ring))?;

    let flags = ListenerFlags::new();
    let _default_listener = if backend_id.is_none() {
        ListenerRegistration::register(
            kAudioObjectSystemObject,
            property_address(
                kAudioHardwarePropertyDefaultInputDevice,
                kAudioObjectPropertyScopeGlobal,
            ),
            &flags,
        )
    } else {
        None
    };
    let _alive_listener = ListenerRegistration::register(
        resolved.device_id,
        property_address(
            kAudioDevicePropertyDeviceIsAlive,
            kAudioObjectPropertyScopeGlobal,
        ),
        &flags,
    );
    let _rate_listener = ListenerRegistration::register(
        resolved.device_id,
        property_address(
            kAudioDevicePropertyNominalSampleRate,
            kAudioObjectPropertyScopeGlobal,
        ),
        &flags,
    );

    if let Some(tap) = tap {
        tap.started();
    }
    publish_ready(ready, first_ready, resolved.device, output_rate)?;

    let mut emitter = ChunkEmitter::new(native_rate, output_rate);
    let mut scratch = Vec::with_capacity(8192);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if flags.device_dead.load(Ordering::Acquire) || !device_is_alive(resolved.device_id) {
            return Err(AudioError::retryable_with_code(
                "audio.device_unavailable",
                "Core Audio microphone device disconnected",
            ));
        }
        if flags.default_changed.load(Ordering::Acquire) {
            emitter.reset_timeline(tap, "Default macOS microphone switched");
            return Err(AudioError::retryable_with_code(
                "audio.device_unavailable",
                "Default macOS microphone switched",
            ));
        }
        if flags.format_changed.load(Ordering::Acquire) {
            emitter.reset_timeline(tap, "Core Audio microphone sample rate changed");
            return Err(AudioError::retryable_with_code(
                "audio.device_unavailable",
                "Core Audio microphone sample rate changed",
            ));
        }
        let (dropped, last_write) = drain_ring_wait(&ring, WAKE_INTERVAL, &mut scratch);
        emitter.push_and_publish(
            &scratch,
            last_write.unwrap_or_else(Instant::now),
            dropped,
            tx,
            tap,
        );
        if tx.is_closed() && tap.is_none() {
            return Ok(());
        }
    }
}

fn run_output_tap(
    backend_id: Option<&str>,
    output_rate: u32,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Vec<f32>>,
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    first_ready: &mut bool,
) -> Result<(), AudioError> {
    let resolved = resolve_device(backend_id, DeviceDirection::Render)?;
    let self_obj = translate_pid_to_process_object(std::process::id());
    let excluded: Vec<AudioObjectID> = self_obj.into_iter().collect();

    let ring = Arc::new(PcmRing::new(RING_CAPACITY_SAMPLES));
    let mode = if backend_id.is_some() {
        TapMode::DeviceExcluding {
            excluded_process_objects: &excluded,
            device_uid: &resolved.uid,
            stream: 0,
        }
    } else {
        TapMode::GlobalExcluding {
            excluded_process_objects: &excluded,
        }
    };
    let (_session, native_rate) = start_tap_session(mode, Arc::clone(&ring))?;

    let flags = ListenerFlags::new();
    let _default_listener = if backend_id.is_none() {
        ListenerRegistration::register(
            kAudioObjectSystemObject,
            property_address(
                kAudioHardwarePropertyDefaultOutputDevice,
                kAudioObjectPropertyScopeGlobal,
            ),
            &flags,
        )
    } else {
        None
    };
    let _alive_listener = ListenerRegistration::register(
        resolved.device_id,
        property_address(
            kAudioDevicePropertyDeviceIsAlive,
            kAudioObjectPropertyScopeGlobal,
        ),
        &flags,
    );

    publish_ready(ready, first_ready, resolved.device, output_rate)?;

    let mut emitter = ChunkEmitter::new(native_rate, output_rate);
    let mut scratch = Vec::with_capacity(8192);
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if flags.device_dead.load(Ordering::Acquire) || !device_is_alive(resolved.device_id) {
            return Err(AudioError::retryable_with_code(
                "audio.device_unavailable",
                "Core Audio output device disconnected",
            ));
        }
        if flags.default_changed.load(Ordering::Acquire) {
            return Err(AudioError::retryable_with_code(
                "audio.device_unavailable",
                "Default macOS output device switched",
            ));
        }
        let (dropped, last_write) = drain_ring_wait(&ring, WAKE_INTERVAL, &mut scratch);
        emitter.push_and_publish(
            &scratch,
            last_write.unwrap_or_else(Instant::now),
            dropped,
            tx,
            None,
        );
        if tx.is_closed() {
            return Ok(());
        }
    }
}

fn sync_running_output_listeners(
    listeners: &mut HashMap<AudioObjectID, ListenerRegistration>,
    candidates: &[AudioObjectID],
    flags: &Arc<ListenerFlags>,
) {
    let keep: HashSet<AudioObjectID> = candidates.iter().copied().collect();
    listeners.retain(|obj_id, _| keep.contains(obj_id));
    let running_addr = property_address(
        kAudioProcessPropertyIsRunningOutput,
        kAudioObjectPropertyScopeGlobal,
    );
    for &obj_id in candidates {
        if !listeners.contains_key(&obj_id)
            && let Some(reg) = ListenerRegistration::register(obj_id, running_addr, flags)
        {
            listeners.insert(obj_id, reg);
        }
    }
}

fn run_process_tap(
    target_pid: u32,
    output_rate: u32,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Vec<f32>>,
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    first_ready: &mut bool,
) -> Result<(), AudioError> {
    let target_identity = crate::vrchat_process::identity(target_pid)
        .map_err(|_| AudioError::with_code("audio.vrchat_not_running", "VRChat is not running"))?;

    let ring = Arc::new(PcmRing::new(RING_CAPACITY_SAMPLES));
    let flags = ListenerFlags::new();
    // Register the system-wide process list listener before the initial scan so any
    // process joining or leaving during startup sets `process_list_changed`.
    let process_list_listener = ListenerRegistration::register(
        kAudioObjectSystemObject,
        property_address(
            kAudioHardwarePropertyProcessObjectList,
            kAudioObjectPropertyScopeGlobal,
        ),
        &flags,
    );
    let mut running_listeners: HashMap<AudioObjectID, ListenerRegistration> = HashMap::new();
    let mut process_cache = ProcessMatchCache::new(target_pid);

    let initial_match = process_cache.find_matching_audio_process_objects();
    sync_running_output_listeners(
        &mut running_listeners,
        &initial_match.candidate_objects,
        &flags,
    );
    let mut attached_objects = initial_match.active_objects;
    let mut session_and_rate = if !attached_objects.is_empty() {
        Some(start_tap_session(
            TapMode::ProcessesOnly {
                process_objects: &attached_objects,
            },
            Arc::clone(&ring),
        )?)
    } else {
        None
    };

    publish_ready(
        ready,
        first_ready,
        process_audio_device(target_pid, output_rate),
        output_rate,
    )?;

    let mut emitter = ChunkEmitter::new(
        session_and_rate.as_ref().map(|(_, r)| *r).unwrap_or(48_000),
        output_rate,
    );
    let mut scratch = Vec::with_capacity(8192);
    let mut last_liveness_check = Instant::now();

    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }

        let mut should_refresh_processes = flags.process_list_changed.swap(false, Ordering::AcqRel)
            || flags.process_running_changed.swap(false, Ordering::AcqRel);

        if last_liveness_check.elapsed() >= PROCESS_LIVENESS_INTERVAL {
            last_liveness_check = Instant::now();
            if !crate::vrchat_process::is_alive(target_identity) {
                return Err(AudioError::with_code(
                    "audio.vrchat_not_running",
                    "Target VRChat process exited",
                ));
            }
            if process_list_listener.is_none() {
                should_refresh_processes = true;
            }
        }

        if should_refresh_processes {
            let current = process_cache.find_matching_audio_process_objects();
            sync_running_output_listeners(
                &mut running_listeners,
                &current.candidate_objects,
                &flags,
            );
            if current.active_objects != attached_objects {
                // Stop and destroy the previous TapSession before starting a new one on the
                // same ring so SPSC single-producer safety holds across tap restarts.
                drop(session_and_rate.take());
                attached_objects = current.active_objects;
                if !attached_objects.is_empty() {
                    let (new_session, new_rate) = start_tap_session(
                        TapMode::ProcessesOnly {
                            process_objects: &attached_objects,
                        },
                        Arc::clone(&ring),
                    )?;
                    emitter = ChunkEmitter::new(new_rate, output_rate);
                    session_and_rate = Some((new_session, new_rate));
                }
            }
        }
        if session_and_rate.is_some() {
            let (dropped, last_write) = drain_ring_wait(&ring, WAKE_INTERVAL, &mut scratch);
            emitter.push_and_publish(
                &scratch,
                last_write.unwrap_or_else(Instant::now),
                dropped,
                tx,
                None,
            );
        } else {
            std::thread::sleep(WAKE_INTERVAL);
        }
        if tx.is_closed() {
            return Ok(());
        }
    }
}

fn run(
    target: &CaptureTarget,
    output_rate: u32,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Vec<f32>>,
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    tap: Option<&MicrophoneTap>,
    first_ready: &mut bool,
) -> Result<(), AudioError> {
    if output_rate == 0 || output_rate > 384_000 {
        return Err(AudioError::with_code(
            "audio.unsupported_format",
            "Invalid Core Audio capture sample rate",
        ));
    }
    match target {
        CaptureTarget::Process(pid) => {
            run_process_tap(*pid, output_rate, stop, tx, ready, first_ready)
        }
        CaptureTarget::Device {
            backend_id,
            direction: DeviceDirection::Capture,
        } => run_microphone(
            backend_id.as_deref(),
            output_rate,
            stop,
            tx,
            ready,
            tap,
            first_ready,
        ),
        CaptureTarget::Device {
            backend_id,
            direction: DeviceDirection::Render,
        } => run_output_tap(
            backend_id.as_deref(),
            output_rate,
            stop,
            tx,
            ready,
            first_ready,
        ),
    }
}

pub(crate) fn capture_main(
    target: CaptureTarget,
    output_rate: u32,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<Vec<f32>>,
    ready: std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    microphone_tap: Option<MicrophoneTap>,
) {
    let _lifetime = std::mem::DropGuard::new(microphone_tap.as_ref(), |tap| {
        if let Some(tap) = tap {
            tap.stopped("Core Audio microphone capture stopped");
        }
    });
    let follows_default = matches!(
        &target,
        CaptureTarget::Device {
            backend_id: None,
            ..
        }
    );
    let process_pid = match target {
        CaptureTarget::Process(pid) => Some(pid),
        CaptureTarget::Device { .. } => None,
    };
    let mut first_ready = false;
    let mut backoff = RECOVERY_DELAY;
    let mut explicit_reconnect_started: Option<Instant> = None;

    loop {
        let attempt_started = Instant::now();
        let failure = match run(
            &target,
            output_rate,
            &stop,
            &tx,
            &ready,
            microphone_tap.as_ref(),
            &mut first_ready,
        ) {
            Ok(()) => return,
            Err(failure) => failure,
        };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if attempt_started.elapsed() >= HEALTHY_RESET_AGE {
            backoff = RECOVERY_DELAY;
            explicit_reconnect_started = None;
        }
        let is_transient = failure.is_retryable() || failure.code() == "audio.device_unavailable";
        let delay = if let Some(pid) = process_pid {
            if first_ready && is_transient && crate::vrchat_process::identity(pid).is_ok() {
                let d = backoff;
                backoff = (backoff * 2).min(MAX_RECOVERY_DELAY);
                Some(d)
            } else {
                None
            }
        } else if follows_default && first_ready && is_transient {
            let d = backoff;
            backoff = (backoff * 2).min(MAX_RECOVERY_DELAY);
            Some(d)
        } else if !follows_default && first_ready && is_transient {
            let window_start = *explicit_reconnect_started.get_or_insert_with(Instant::now);
            if window_start.elapsed() < EXPLICIT_RECONNECT_WINDOW {
                Some(EXPLICIT_RETRY_DELAY)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(delay) = delay {
            tracing::debug!(
                code = failure.code(),
                detail = %failure,
                retry_ms = delay.as_millis(),
                "rebuilding Core Audio capture"
            );
            if let Some(tap) = &microphone_tap {
                tap.stopped("Core Audio microphone capture interrupted");
            }
            let retry_at = Instant::now() + delay;
            while Instant::now() < retry_at {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(
                    WAKE_INTERVAL.min(retry_at.saturating_duration_since(Instant::now())),
                );
            }
            continue;
        }

        tracing::error!(code = failure.code(), detail = %failure, "Core Audio capture stopped");
        if let Some(tap) = &microphone_tap {
            tap.failed(&failure.to_string());
        }
        let _ = ready.send(Err(failure));
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmixes_interleaved_and_non_interleaved_float32_and_resamples_chunks() {
        let ring = PcmRing::new(32);
        let mut stereo_interleaved = Vec::new();
        for _ in 0..4 {
            stereo_interleaved.extend_from_slice(&0.25_f32.to_le_bytes());
            stereo_interleaved.extend_from_slice(&0.75_f32.to_le_bytes());
        }
        let interleaved_buf = [AudioBuffer {
            mNumberChannels: 2,
            mDataByteSize: stereo_interleaved.len() as u32,
            mData: stereo_interleaved.as_mut_ptr().cast(),
        }];
        assert!(push_mono_downmix(
            &ring,
            &interleaved_buf,
            PcmSampleFormat::Float32 {
                non_interleaved: false
            },
            2,
        ));
        let mut out = Vec::new();
        ring.drain_into(&mut out);
        assert_eq!(out, vec![0.5; 4]);

        let mut left = Vec::new();
        let mut right = Vec::new();
        for _ in 0..4 {
            left.extend_from_slice(&0.20_f32.to_le_bytes());
            right.extend_from_slice(&0.60_f32.to_le_bytes());
        }
        let non_interleaved_bufs = [
            AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: left.len() as u32,
                mData: left.as_mut_ptr().cast(),
            },
            AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: right.len() as u32,
                mData: right.as_mut_ptr().cast(),
            },
        ];
        assert!(push_mono_downmix(
            &ring,
            &non_interleaved_bufs,
            PcmSampleFormat::Float32 {
                non_interleaved: true
            },
            2,
        ));
        out.clear();
        ring.drain_into(&mut out);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|&sample| (sample - 0.4).abs() < 1e-6));
    }

    #[test]
    fn downmixes_signed_int16_and_signed_int32_formats() {
        let ring = PcmRing::new(32);

        // Interleaved SignedInt16: (16384 + 0) / 2 = 0.25
        let mut i16_bytes = Vec::new();
        for _ in 0..4 {
            i16_bytes.extend_from_slice(&16_384_i16.to_le_bytes());
            i16_bytes.extend_from_slice(&0_i16.to_le_bytes());
        }
        let i16_buf = [AudioBuffer {
            mNumberChannels: 2,
            mDataByteSize: i16_bytes.len() as u32,
            mData: i16_bytes.as_mut_ptr().cast(),
        }];
        assert!(push_mono_downmix(
            &ring,
            &i16_buf,
            PcmSampleFormat::SignedInt16 {
                non_interleaved: false
            },
            2,
        ));
        let mut out = Vec::new();
        ring.drain_into(&mut out);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|&sample| (sample - 0.25).abs() < 1e-6));

        // Non-interleaved SignedInt32: (0.5 + 0.25) / 2 = 0.375
        let mut i32_left = Vec::new();
        let mut i32_right = Vec::new();
        for _ in 0..4 {
            i32_left.extend_from_slice(&(1_073_741_824_i32).to_le_bytes());
            i32_right.extend_from_slice(&(536_870_912_i32).to_le_bytes());
        }
        let i32_bufs = [
            AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: i32_left.len() as u32,
                mData: i32_left.as_mut_ptr().cast(),
            },
            AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: i32_right.len() as u32,
                mData: i32_right.as_mut_ptr().cast(),
            },
        ];
        assert!(push_mono_downmix(
            &ring,
            &i32_bufs,
            PcmSampleFormat::SignedInt32 {
                non_interleaved: true
            },
            2,
        ));
        out.clear();
        ring.drain_into(&mut out);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|&sample| (sample - 0.375).abs() < 1e-6));
    }

    #[test]
    fn ring_overflow_signals_drop_and_preserves_wraparound() {
        let ring = PcmRing::new(3);
        let mut data = Vec::new();
        for value in [0.1_f32, 0.2, 0.3, 0.4] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        let buf = [AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: data.len() as u32,
            mData: data.as_mut_ptr().cast(),
        }];
        assert!(!push_mono_downmix(
            &ring,
            &buf,
            PcmSampleFormat::Float32 {
                non_interleaved: false
            },
            1,
        ));
        let mut out = Vec::new();
        ring.drain_into(&mut out);
        assert_eq!(out, vec![0.1, 0.2, 0.3]);

        // Verify wraparound after drain.
        let mut next = Vec::new();
        for value in [0.8_f32, 0.9] {
            next.extend_from_slice(&value.to_le_bytes());
        }
        let next_buf = [AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: next.len() as u32,
            mData: next.as_mut_ptr().cast(),
        }];
        assert!(push_mono_downmix(
            &ring,
            &next_buf,
            PcmSampleFormat::Float32 {
                non_interleaved: false
            },
            1,
        ));
        out.clear();
        ring.drain_into(&mut out);
        assert_eq!(out, vec![0.8, 0.9]);
    }

    #[test]
    fn spsc_ring_concurrent_stress_zero_contention_drops_and_order_integrity() {
        // Use a small power-of-two ring so the stress test exercises thousands of wraparounds.
        let ring = Arc::new(PcmRing::new(4096));
        let total_batches: usize = 2_000;
        let frames_per_batch: usize = 128;
        let total_samples = total_batches * frames_per_batch;

        let producer_ring = Arc::clone(&ring);
        let producer = std::thread::spawn(move || {
            let mut bytes = vec![0u8; frames_per_batch * 4];
            for batch in 0..total_batches {
                for frame in 0..frames_per_batch {
                    let sample = (batch * frames_per_batch + frame) as f32;
                    let start = frame * 4;
                    bytes[start..start + 4].copy_from_slice(&sample.to_le_bytes());
                }
                let list = AudioBufferList {
                    mNumberBuffers: 1,
                    mBuffers: [AudioBuffer {
                        mNumberChannels: 1,
                        mDataByteSize: bytes.len() as u32,
                        mData: bytes.as_mut_ptr().cast(),
                    }],
                };
                // Pace only if the intentionally tiny ring is near full so we test
                // lock-free concurrency rather than deliberate consumer starvation.
                while producer_ring.free_len() < frames_per_batch {
                    std::thread::yield_now();
                }
                producer_ring.try_push_buffer_list(
                    &list,
                    PcmSampleFormat::Float32 {
                        non_interleaved: false,
                    },
                    1,
                    Instant::now(),
                );
            }
        });

        let mut received = 0usize;
        let mut total_dropped = 0u64;
        let mut scratch = Vec::with_capacity(1024);
        let mut last_seen_write: Option<Instant> = None;

        while received < total_samples {
            let (dropped, last_write) =
                drain_ring_wait(&ring, Duration::from_millis(20), &mut scratch);
            total_dropped += dropped;
            if let Some(ts) = last_write {
                if let Some(prev) = last_seen_write {
                    assert!(ts >= prev, "last_write must be monotonic");
                }
                last_seen_write = Some(ts);
            }
            for &sample in &scratch {
                assert_eq!(
                    sample, received as f32,
                    "sample order corrupted at index {received}"
                );
                received += 1;
            }
        }

        producer.join().expect("producer thread panicked");
        assert_eq!(
            total_dropped, 0,
            "SPSC ring must have zero contention drops"
        );
        assert!(last_seen_write.is_some());
    }

    #[test]
    fn property_listener_sets_process_list_and_running_output_flags() {
        let flags = ListenerFlags::new();
        let flags_ptr = Arc::as_ptr(&flags).cast_mut().cast();
        let addrs = [
            property_address(
                kAudioHardwarePropertyProcessObjectList,
                kAudioObjectPropertyScopeGlobal,
            ),
            property_address(
                kAudioProcessPropertyIsRunningOutput,
                kAudioObjectPropertyScopeGlobal,
            ),
        ];
        let status = unsafe {
            property_listener_proc(
                kAudioObjectSystemObject,
                addrs.len() as u32,
                addrs.as_ptr(),
                flags_ptr,
            )
        };
        assert_eq!(status, 0);
        assert!(flags.process_list_changed.load(Ordering::Acquire));
        assert!(flags.process_running_changed.load(Ordering::Acquire));
    }
}
