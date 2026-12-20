//! Mach VM FFI bindings and parallel memory key scanner for macOS.

use std::collections::HashSet;
use std::ffi::{c_int, c_uint};
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use super::super::packet;
use crate::vrchat_process::{self, ProcessIdentity};

type KernReturnT = c_int;
pub(super) type MachPortT = c_uint;
type MachVmAddressT = u64;
type MachVmSizeT = u64;
type NaturalT = c_uint;
type MachMsgTypeNumberT = NaturalT;
type VmProtT = c_int;

const KERN_SUCCESS: KernReturnT = 0;
const VM_PROT_READ: VmProtT = 0x01;
const VM_PROT_WRITE: VmProtT = 0x02;
const VM_REGION_SUBMAP_INFO_V1_COUNT_64: MachMsgTypeNumberT = 17;

#[repr(C, packed(4))]
#[derive(Clone, Copy, Default)]
struct VmRegionSubmapInfo64V1 {
    protection: VmProtT,
    max_protection: VmProtT,
    inheritance: u32,
    offset: u64,
    user_tag: u32,
    pages_resident: u32,
    pages_shared_now_private: u32,
    pages_swapped_out: u32,
    pages_dirtied: u32,
    ref_count: u32,
    shadow_depth: u16,
    external_pager: u8,
    share_mode: u8,
    is_submap: c_int,
    behavior: c_int,
    object_id: u32,
    user_wired_count: u16,
    flags: u16,
    pages_reusable: u32,
}

const _: () = assert!(std::mem::size_of::<VmRegionSubmapInfo64V1>() == 68);

unsafe extern "C" {
    fn mach_task_self() -> MachPortT;
    fn task_for_pid(target_tport: MachPortT, pid: c_int, t: *mut MachPortT) -> KernReturnT;
    fn mach_vm_region_recurse(
        target_task: MachPortT,
        address: *mut MachVmAddressT,
        size: *mut MachVmSizeT,
        nesting_depth: *mut NaturalT,
        info: *mut VmRegionSubmapInfo64V1,
        info_cnt: *mut MachMsgTypeNumberT,
    ) -> KernReturnT;
    fn mach_vm_read_overwrite(
        target_task: MachPortT,
        address: MachVmAddressT,
        size: MachVmSizeT,
        data: MachVmAddressT,
        outsize: *mut MachVmSizeT,
    ) -> KernReturnT;
    fn mach_port_deallocate(task: MachPortT, name: MachPortT) -> KernReturnT;
}

pub(super) struct MachTask(MachPortT);

impl MachTask {
    pub(super) fn for_pid(pid: u32) -> Result<Self, String> {
        let mut task_port: MachPortT = 0;
        let kr = unsafe { task_for_pid(mach_task_self(), pid as c_int, &mut task_port) };
        if kr != KERN_SUCCESS {
            return Err(format!("task_for_pid failed (kern_return={kr})"));
        }
        Ok(Self(task_port))
    }

    pub(super) fn port(&self) -> MachPortT {
        self.0
    }
}

impl Drop for MachTask {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = mach_port_deallocate(mach_task_self(), self.0);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct VmRegion {
    start: u64,
    size: u64,
    external_pager: u8,
}

const SCAN_CHUNK: usize = 4 * 1024 * 1024;
const SCAN_OVERLAP: usize = 40;
const MAX_REGION_SLICE: u64 = 16 * 1024 * 1024;
const SMALL_ANON_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_WORKERS: usize = 8;

pub(super) struct ScanOutcome {
    pub(super) key: Option<Zeroizing<[u8; 32]>>,
    pub(super) scanned: u64,
    pub(super) candidates: u64,
    pub(super) elapsed_ms: u64,
}

#[derive(Clone, Copy)]
struct ScanSlice {
    start: u64,
    end: u64,
}

fn page_size() -> u64 {
    let val = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if val > 0 { val as u64 } else { 16384 }
}

fn enumerate_rw_regions(task: MachPortT) -> Vec<VmRegion> {
    let mut regions = Vec::new();
    let mut address: MachVmAddressT = 0;
    let mut depth: NaturalT = 0;
    loop {
        let mut size: MachVmSizeT = 0;
        let mut info = VmRegionSubmapInfo64V1::default();
        let mut info_cnt = VM_REGION_SUBMAP_INFO_V1_COUNT_64;
        let kr = unsafe {
            mach_vm_region_recurse(
                task,
                &mut address,
                &mut size,
                &mut depth,
                &mut info,
                &mut info_cnt,
            )
        };
        if kr != KERN_SUCCESS {
            break;
        }
        if info.is_submap != 0 {
            depth = depth.saturating_add(1);
            continue;
        }
        if (info.protection & (VM_PROT_READ | VM_PROT_WRITE)) == (VM_PROT_READ | VM_PROT_WRITE)
            && size >= 64 * 1024
            && (info.pages_resident > 0 || info.pages_swapped_out > 0)
        {
            regions.push(VmRegion {
                start: address,
                size,
                external_pager: info.external_pager,
            });
        }
        match address.checked_add(size) {
            Some(next) if next > address => address = next,
            _ => break,
        }
    }
    regions.sort_by_key(|r| {
        let tier = if r.external_pager == 0 && r.size <= SMALL_ANON_LIMIT {
            0u8
        } else {
            1u8
        };
        (tier, r.size)
    });
    regions
}

fn split_slices(regions: &[VmRegion]) -> Vec<ScanSlice> {
    let mut slices = Vec::with_capacity(regions.len());
    for region in regions {
        let end_all = region.start.saturating_add(region.size);
        if region.size <= MAX_REGION_SLICE {
            slices.push(ScanSlice {
                start: region.start,
                end: end_all,
            });
            continue;
        }
        let mut pos = region.start;
        while pos < end_all {
            let slice_start = if pos == region.start {
                pos
            } else {
                pos.saturating_sub(SCAN_OVERLAP as u64).max(region.start)
            };
            let slice_end = pos.saturating_add(MAX_REGION_SLICE).min(end_all);
            slices.push(ScanSlice {
                start: slice_start,
                end: slice_end,
            });
            pos = slice_end;
        }
    }
    slices
}

fn read_vm(task: MachPortT, addr: u64, out: &mut [u8]) -> Option<usize> {
    let mut out_size: MachVmSizeT = 0;
    let kr = unsafe {
        mach_vm_read_overwrite(
            task,
            addr,
            out.len() as MachVmSizeT,
            out.as_mut_ptr() as MachVmAddressT,
            &mut out_size,
        )
    };
    (kr == KERN_SUCCESS && out_size > 0).then_some(out_size as usize)
}

fn scan_abort(abort: player_audio_scan::ScanAbort) -> io::Error {
    match abort {
        player_audio_scan::ScanAbort::Cancelled => {
            io::Error::new(io::ErrorKind::Interrupted, "Player audio stopped")
        }
        player_audio_scan::ScanAbort::Deadline => io::Error::new(
            io::ErrorKind::TimedOut,
            "macOS key scan timed out after 40 s",
        ),
    }
}

fn prepare_scanner(packets: &[Vec<u8>]) -> io::Result<player_audio_scan::PreparedScanner<'_>> {
    if packets.len() < 2
        || packets.iter().any(|p| !packet::encrypted(p))
        || packets
            .iter()
            .map(|p| &p[7..19])
            .collect::<HashSet<_>>()
            .len()
            < 2
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid encrypted packet samples",
        ));
    }
    player_audio_scan::PreparedScanner::new(packets).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid encrypted packet samples",
        )
    })
}

struct SharedScanState<'a, F: FnMut(u64, u64, u64) + Send> {
    task: MachPortT,
    owner: ProcessIdentity,
    scanner: &'a player_audio_scan::PreparedScanner<'a>,
    slices: &'a [ScanSlice],
    total: u64,
    pg: u64,
    stop: &'a AtomicBool,
    deadline: Instant,
    found: AtomicBool,
    next_slice: AtomicUsize,
    scanned_total: AtomicU64,
    candidates_total: AtomicU64,
    key_slot: Mutex<Option<Zeroizing<[u8; 32]>>>,
    error_slot: Mutex<Option<io::Error>>,
    progress_state: Mutex<(&'a mut F, Instant)>,
}

fn scan_worker<F: FnMut(u64, u64, u64) + Send>(shared: &SharedScanState<'_, F>) {
    let mut buffer = player_audio_scan::ScanBuffer::default();
    buffer.bytes().resize(SCAN_CHUNK + SCAN_OVERLAP, 0);
    let buf = buffer.bytes();
    let mut worker_control = player_audio_scan::ScanControl {
        stop: shared.stop,
        deadline: shared.deadline,
        candidates: 0,
    };
    let mut reported_candidates = 0u64;
    let mut last_alive = Instant::now();

    while !shared.found.load(Ordering::Acquire) {
        let Some(slice) = shared
            .slices
            .get(shared.next_slice.fetch_add(1, Ordering::Relaxed))
        else {
            break;
        };
        let mut addr = slice.start;
        let mut carry = 0usize;
        while addr < slice.end && !shared.found.load(Ordering::Acquire) {
            if let Err(abort) = worker_control.check() {
                record_error(&shared.error_slot, scan_abort(abort));
                return;
            }
            if last_alive.elapsed() >= Duration::from_millis(250) {
                if !vrchat_process::is_alive(shared.owner) {
                    record_error(
                        &shared.error_slot,
                        io::Error::new(
                            io::ErrorKind::NotFound,
                            "VRChat exited during key acquisition",
                        ),
                    );
                    return;
                }
                last_alive = Instant::now();
            }
            let want = (slice.end - addr).min(SCAN_CHUNK as u64) as usize;
            let Some(read) = read_vm(shared.task, addr, &mut buf[carry..carry + want]) else {
                carry = 0;
                addr = addr.saturating_add(shared.pg.min(slice.end - addr));
                continue;
            };
            let valid = carry + read;
            let result = shared.scanner.scan(&buf[..valid], &mut worker_control);
            let delta = worker_control.candidates - reported_candidates;
            reported_candidates = worker_control.candidates;
            if delta > 0 {
                shared.candidates_total.fetch_add(delta, Ordering::Relaxed);
            }
            let scanned = shared
                .scanned_total
                .fetch_add(read as u64, Ordering::Relaxed)
                + read as u64;
            match result {
                Ok(Some(key)) => {
                    if !shared.found.swap(true, Ordering::AcqRel) {
                        *shared.key_slot.lock().unwrap() = Some(key);
                    }
                    return;
                }
                Ok(None) => {}
                Err(abort) => {
                    record_error(&shared.error_slot, scan_abort(abort));
                    return;
                }
            }
            if let Ok(mut guard) = shared.progress_state.try_lock()
                && guard.1.elapsed() >= Duration::from_millis(250)
            {
                guard.1 = Instant::now();
                let cands = shared.candidates_total.load(Ordering::Relaxed);
                (guard.0)(scanned, shared.total, cands);
            }
            carry = valid.min(SCAN_OVERLAP);
            buf.copy_within(valid - carry..valid, 0);
            addr = addr.saturating_add(read as u64);
        }
    }
}

pub(super) fn scan_memory(
    task: MachPortT,
    owner: ProcessIdentity,
    packets: &[Vec<u8>],
    stop: &AtomicBool,
    deadline: Instant,
    mut progress: impl FnMut(u64, u64, u64) + Send,
) -> io::Result<ScanOutcome> {
    let control = player_audio_scan::ScanControl {
        stop,
        deadline,
        candidates: 0,
    };
    control.check().map_err(scan_abort)?;
    let scanner = prepare_scanner(packets)?;
    let regions = enumerate_rw_regions(task);
    let total: u64 = regions.iter().map(|r| r.size).sum();
    let slices = split_slices(&regions);
    let started = Instant::now();
    if slices.is_empty() {
        progress(0, 0, 0);
        return Ok(ScanOutcome {
            key: None,
            scanned: 0,
            candidates: 0,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }

    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, MAX_WORKERS)
        .min(slices.len());
    let shared = SharedScanState {
        task,
        owner,
        scanner: &scanner,
        slices: &slices,
        total,
        pg: page_size(),
        stop,
        deadline,
        found: AtomicBool::new(false),
        next_slice: AtomicUsize::new(0),
        scanned_total: AtomicU64::new(0),
        candidates_total: AtomicU64::new(0),
        key_slot: Mutex::new(None),
        error_slot: Mutex::new(None),
        progress_state: Mutex::new((&mut progress, started)),
    };

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| scan_worker(&shared));
        }
    });

    let scanned = shared.scanned_total.load(Ordering::Relaxed);
    let candidates = shared.candidates_total.load(Ordering::Relaxed);
    if let Some(key) = shared.key_slot.into_inner().unwrap() {
        progress(scanned, total, candidates);
        return Ok(ScanOutcome {
            key: Some(key),
            scanned,
            candidates,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }
    if let Some(err) = shared.error_slot.into_inner().unwrap() {
        return Err(err);
    }
    progress(scanned, total, candidates);
    Ok(ScanOutcome {
        key: None,
        scanned,
        candidates,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn record_error(slot: &Mutex<Option<io::Error>>, error: io::Error) {
    let mut guard = slot.lock().unwrap();
    if guard.is_none() {
        *guard = Some(error);
    }
}
