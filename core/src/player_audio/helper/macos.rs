//! macOS privileged network-capture helper launched on demand via osascript.
//! Uses read-only /dev/bpf* capture and Mach VM key scanning for a single VRChat PID.
use std::collections::{BTreeMap, HashSet};
use std::ffi::{c_char, c_int, c_uint, c_ulong};
use std::fs;
use std::io::{self, Read};
use std::net::{Ipv4Addr, Shutdown};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use super::{
    Command, Event, ScanProgress, ScanResult, VERSION, encode_packet_into, packet, read_command,
    write_event,
};
use crate::vrchat_process::{self, ProcessIdentity};

// -----------------------------------------------------------------------------
// Mach VM bindings
// -----------------------------------------------------------------------------

type KernReturnT = c_int;
type MachPortT = c_uint;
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

struct MachTask(MachPortT);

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

// -----------------------------------------------------------------------------
// BPF bindings
// -----------------------------------------------------------------------------

const BIOCGBLEN: c_ulong = 0x4004_4266;
const BIOCSBLEN: c_ulong = 0xC004_4266;
const BIOCSETF: c_ulong = 0x8010_4267;
const BIOCGDLT: c_ulong = 0x4004_426A;
const BIOCSETIF: c_ulong = 0x8020_426C;
const BIOCIMMEDIATE: c_ulong = 0x8004_4270;
const BIOCSSEESENT: c_ulong = 0x8004_4277;

const DLT_NULL: c_uint = 0;
const DLT_EN10MB: c_uint = 1;
const DLT_RAW: c_uint = 12;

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
struct BpfInsn {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

const _: () = assert!(std::mem::size_of::<BpfInsn>() == 8);

#[repr(C)]
struct BpfProgram {
    bf_len: c_uint,
    bf_insns: *const BpfInsn,
}

const _: () = assert!(std::mem::size_of::<BpfProgram>() == 16);

const fn bpf_insn(code: u16, jt: u8, jf: u8, k: u32) -> BpfInsn {
    BpfInsn { code, jt, jf, k }
}

/// 12-instruction IPv4 + UDP + unfragmented + `PHOTON_PORT` check starting at `ip_off`.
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
        bpf_insn(BPF_JMP | BPF_JSET | BPF_K, 5 + end_to_reject, 0, 0x3fff), // reject fragments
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

fn bpf_filter_for_dlt(dlt: c_uint) -> Option<Vec<BpfInsn>> {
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

#[repr(C)]
struct IfReq {
    ifr_name: [c_char; 16],
    ifr_ifru: [u8; 16],
}

const _: () = assert!(std::mem::size_of::<IfReq>() == 32);

#[repr(C)]
struct BpfHdr {
    tv_sec: i32,
    tv_usec: i32,
    bh_caplen: u32,
    bh_datalen: u32,
    bh_hdrlen: u16,
}

struct BpfHandle {
    fd: c_int,
    buf: Vec<u8>,
    dlt: c_uint,
}

impl Drop for BpfHandle {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

impl BpfHandle {
    fn open(iface: &str) -> io::Result<Self> {
        let mut fd: c_int = -1;
        let mut last_err = io::Error::new(io::ErrorKind::NotFound, "no available /dev/bpf*");
        for i in 0..256 {
            let path = format!("/dev/bpf{i}\0");
            let opened =
                unsafe { libc::open(path.as_ptr().cast(), libc::O_RDONLY | libc::O_NONBLOCK) };
            if opened >= 0 {
                fd = opened;
                break;
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EBUSY) => continue,
                Some(libc::ENOENT) => {
                    last_err = err;
                    break;
                }
                _ => return Err(err),
            }
        }
        if fd < 0 {
            return Err(last_err);
        }
        let mut handle = Self {
            fd,
            buf: Vec::new(),
            dlt: 0,
        };
        let mut req_len: c_uint = 262_144;
        if unsafe { libc::ioctl(fd, BIOCSBLEN, &mut req_len) } < 0 {
            req_len = 0;
            if unsafe { libc::ioctl(fd, BIOCGBLEN, &mut req_len) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let mut ifreq = IfReq {
            ifr_name: [0; 16],
            ifr_ifru: [0; 16],
        };
        let bytes = iface.as_bytes();
        if bytes.is_empty() || bytes.len() >= ifreq.ifr_name.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid interface name",
            ));
        }
        for (dst, &src) in ifreq.ifr_name.iter_mut().zip(bytes.iter()) {
            *dst = src as c_char;
        }
        if unsafe { libc::ioctl(fd, BIOCSETIF, &ifreq) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let immediate: c_uint = 1;
        if unsafe { libc::ioctl(fd, BIOCIMMEDIATE, &immediate) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let see_sent: c_uint = 1;
        if unsafe { libc::ioctl(fd, BIOCSSEESENT, &see_sent) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut dlt: c_uint = 0;
        if unsafe { libc::ioctl(fd, BIOCGDLT, &mut dlt) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Self::install_filter_with(dlt, |program| {
            if unsafe { libc::ioctl(fd, BIOCSETF, program) } < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })?;
        handle.buf.resize(req_len as usize, 0);
        handle.dlt = dlt;
        Ok(handle)
    }

    fn install_filter_with<F>(dlt: c_uint, mut set_filter: F) -> io::Result<()>
    where
        F: FnMut(&BpfProgram) -> io::Result<()>,
    {
        let filter = bpf_filter_for_dlt(dlt).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!("unsupported BPF data link type {dlt}"),
            )
        })?;
        let program = BpfProgram {
            bf_len: filter.len() as c_uint,
            bf_insns: filter.as_ptr(),
        };
        set_filter(&program)
    }
}

struct ActiveScan {
    request: u64,
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl ActiveScan {
    fn cancel(&self, request: u64) {
        if self.request == request {
            self.stop.store(true, Ordering::Relaxed);
        }
    }
}

pub(crate) fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let mut args = args.into_iter().peekable();
    if args.peek().map(String::as_str) == Some("--version") {
        println!(
            "vrcs-network-helper {} (protocol {VERSION})",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let zero_core = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &zero_core) } != 0 {
        return Err(format!(
            "cannot clear core limit: {}",
            io::Error::last_os_error()
        ));
    }
    if unsafe { libc::geteuid() } != 0 {
        return Err("must run with administrator privileges".into());
    }

    let mut socket = None;
    let mut pid = None;
    let mut starttime = None;
    let mut expected_uid = None;
    let mut token_file = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => socket = Some(PathBuf::from(args.next().ok_or("missing --socket")?)),
            "--pid" => {
                pid = Some(
                    args.next()
                        .ok_or("missing --pid")?
                        .parse::<u32>()
                        .map_err(|_| "invalid --pid".to_string())?,
                );
            }
            "--starttime" => {
                starttime = Some(
                    args.next()
                        .ok_or("missing --starttime")?
                        .parse::<u64>()
                        .map_err(|_| "invalid --starttime".to_string())?,
                );
            }
            "--uid" => {
                expected_uid = Some(
                    args.next()
                        .ok_or("missing --uid")?
                        .parse::<u32>()
                        .map_err(|_| "invalid --uid".to_string())?,
                );
            }
            "--token-file" => {
                token_file = Some(PathBuf::from(args.next().ok_or("missing --token-file")?));
            }
            _ => return Err("unknown argument".into()),
        }
    }
    let socket = socket.ok_or("missing --socket")?;
    let pid = pid
        .filter(|pid| *pid > 0 && *pid <= i32::MAX as u32)
        .ok_or("invalid --pid")?;
    let starttime = starttime.ok_or("missing --starttime")?;
    let expected_uid = expected_uid
        .filter(|uid| *uid != 0)
        .ok_or("invalid --uid")?;
    let token_file = token_file.ok_or("missing --token-file")?;
    let owner = ProcessIdentity {
        pid,
        created: starttime,
    };

    verify_private_parent(&socket, expected_uid)?;
    let token = read_and_remove_token(&token_file, expected_uid)?;

    let stream =
        UnixStream::connect(&socket).map_err(|error| format!("cannot connect to VRCS: {error}"))?;
    verify_peer_uid(&stream, expected_uid)?;
    stream
        .set_write_timeout(Some(Duration::from_millis(500)))
        .map_err(|error| error.to_string())?;
    let shutdown = Arc::new(stream.try_clone().map_err(|error| error.to_string())?);
    let writer = Arc::new(Mutex::new(
        stream.try_clone().map_err(|error| error.to_string())?,
    ));

    validate_target(owner, expected_uid)?;
    let mut task_port: MachPortT = 0;
    let kr = unsafe { task_for_pid(mach_task_self(), pid as c_int, &mut task_port) };
    if kr != KERN_SUCCESS {
        let detail = format!("task_for_pid failed (kern_return={kr})");
        let _ = send(
            &writer,
            Event::Status {
                fatal: true,
                detail: detail.clone(),
            },
        );
        return Err(detail);
    }
    let task = Arc::new(MachTask(task_port));

    send(
        &writer,
        Event::Hello {
            version: VERSION,
            token,
            pid,
            starttime,
            monotonic_us: monotonic_us(),
        },
    )?;

    let capture_stop = Arc::new(AtomicBool::new(false));
    let packet_stop = Arc::clone(&capture_stop);
    let packet_writer = Arc::clone(&writer);
    let packet_shutdown = Arc::clone(&shutdown);
    let _packet_thread = std::thread::Builder::new()
        .name("vrcs-macos-bpf".into())
        .spawn(move || {
            let result = capture_loop(owner, &packet_stop, &packet_writer);
            packet_stop.store(true, Ordering::Relaxed);
            if let Err(detail) = result {
                let _ = send(
                    &packet_writer,
                    Event::Status {
                        fatal: true,
                        detail,
                    },
                );
            }
            let _ = packet_shutdown.shutdown(Shutdown::Both);
        })
        .map_err(|error| error.to_string())?;

    let mut commands = stream;
    let mut active: Option<ActiveScan> = None;
    let result = loop {
        let command = match read_command(&mut commands) {
            Ok(Some(command)) => command,
            Ok(None) => break Ok(()),
            Err(error) => {
                let detail = format!("helper command channel failed: {error}");
                let _ = send(
                    &writer,
                    Event::Status {
                        fatal: true,
                        detail: detail.clone(),
                    },
                );
                break Err(detail);
            }
        };
        if capture_stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        match command {
            Command::Shutdown => break Ok(()),
            Command::Cancel { request } => {
                if let Some(scan) = &active {
                    scan.cancel(request);
                }
            }
            Command::Scan { request, packets } => {
                if active
                    .as_ref()
                    .is_some_and(|scan| !scan.thread.is_finished())
                {
                    if let Err(error) = send(
                        &writer,
                        Event::ScanResult(ScanResult {
                            request,
                            key: None,
                            scanned: 0,
                            candidates: 0,
                            elapsed_ms: 0,
                            error: Some("a key scan is already running".into()),
                        }),
                    ) {
                        break Err(error);
                    }
                    continue;
                }
                if let Err(error) = validate_target(owner, expected_uid) {
                    if !vrchat_process::is_alive(owner) {
                        break Ok(());
                    }
                    let _ = send(
                        &writer,
                        Event::Status {
                            fatal: true,
                            detail: error.clone(),
                        },
                    );
                    break Err(error);
                }
                let stop = Arc::new(AtomicBool::new(false));
                let thread_stop = Arc::clone(&stop);
                let thread_writer = Arc::clone(&writer);
                let thread_shutdown = Arc::clone(&shutdown);
                let session_stop = Arc::clone(&capture_stop);
                let scan_task = Arc::clone(&task);
                let thread = std::thread::spawn(move || {
                    let started = Instant::now();
                    let outcome = scan_memory(
                        scan_task.0,
                        owner,
                        &packets,
                        &thread_stop,
                        started + Duration::from_secs(40),
                        |scanned, total, candidates| {
                            if send(
                                &thread_writer,
                                Event::ScanProgress(ScanProgress {
                                    request,
                                    scanned,
                                    total,
                                    candidates,
                                    elapsed_ms: started.elapsed().as_millis() as u64,
                                }),
                            )
                            .is_err()
                            {
                                thread_stop.store(true, Ordering::Relaxed);
                            }
                        },
                    );
                    let event = match outcome {
                        Ok(res) => Event::ScanResult(ScanResult {
                            request,
                            key: res.key,
                            scanned: res.scanned,
                            candidates: res.candidates,
                            elapsed_ms: res.elapsed_ms,
                            error: None,
                        }),
                        Err(err)
                            if matches!(
                                err.kind(),
                                io::ErrorKind::Interrupted | io::ErrorKind::TimedOut
                            ) =>
                        {
                            Event::ScanResult(ScanResult {
                                request,
                                key: None,
                                scanned: 0,
                                candidates: 0,
                                elapsed_ms: started.elapsed().as_millis() as u64,
                                error: Some(err.to_string()),
                            })
                        }
                        Err(err) => {
                            session_stop.store(true, Ordering::Relaxed);
                            if vrchat_process::is_alive(owner) {
                                let _ = send(
                                    &thread_writer,
                                    Event::Status {
                                        fatal: true,
                                        detail: err.to_string(),
                                    },
                                );
                            }
                            let _ = thread_shutdown.shutdown(Shutdown::Both);
                            return;
                        }
                    };
                    if send(&thread_writer, event).is_err() {
                        session_stop.store(true, Ordering::Relaxed);
                        let _ = thread_shutdown.shutdown(Shutdown::Both);
                    }
                });
                active = Some(ActiveScan {
                    request,
                    stop,
                    thread,
                });
            }
        }
    };

    capture_stop.store(true, Ordering::Relaxed);
    if let Some(scan) = active {
        scan.stop.store(true, Ordering::Relaxed);
    }
    let _ = shutdown.shutdown(Shutdown::Both);
    result
}

// -----------------------------------------------------------------------------
// Security & identity helpers
// -----------------------------------------------------------------------------

fn verify_private_parent(socket: &Path, expected_uid: u32) -> Result<(), String> {
    let parent = socket.parent().ok_or("invalid socket path")?;
    let meta = fs::symlink_metadata(parent).map_err(|_| "cannot inspect socket directory")?;
    if !meta.file_type().is_dir() || meta.uid() != expected_uid || meta.mode() & 0o077 != 0 {
        return Err("socket directory is not private to the caller".into());
    }
    Ok(())
}

fn read_and_remove_token(path: &Path, expected_uid: u32) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "cannot inspect authorization token")?;
    if !meta.file_type().is_file() || meta.uid() != expected_uid || meta.mode() & 0o077 != 0 {
        let _ = fs::remove_file(path);
        return Err("authorization token file is not private to the caller".into());
    }
    let mut token = String::new();
    let read_res = fs::File::open(path).and_then(|file| file.take(257).read_to_string(&mut token));
    let _ = fs::remove_file(path);
    read_res.map_err(|error| format!("cannot read authorization token: {error}"))?;
    let token = token.trim().to_string();
    if token.is_empty() || token.len() > 128 {
        return Err("invalid authorization token".into());
    }
    Ok(token)
}

fn verify_peer_uid(stream: &UnixStream, expected_uid: u32) -> Result<(), String> {
    use std::os::fd::AsRawFd;
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
        return Err("cannot verify the VRCS peer".into());
    }
    if uid != expected_uid {
        return Err("VRCS peer uid does not match caller".into());
    }
    Ok(())
}

fn validate_target(owner: ProcessIdentity, expected_uid: u32) -> Result<(), String> {
    if vrchat_process::identity(owner.pid)? != owner {
        return Err("VRChat process restarted".into());
    }
    if vrchat_process::uid(owner.pid)? != expected_uid {
        return Err("VRChat process does not belong to the caller".into());
    }
    Ok(())
}

fn monotonic_us() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    (ts.tv_sec as u64)
        .saturating_mul(1_000_000)
        .saturating_add(ts.tv_nsec as u64 / 1000)
}

fn send(writer: &Mutex<UnixStream>, event: Event) -> Result<(), String> {
    writer
        .lock()
        .map_err(|_| "helper writer lock failed".to_string())
        .and_then(|mut writer| write_event(&mut *writer, &event).map_err(|e| e.to_string()))
}

// -----------------------------------------------------------------------------
// BPF multi-interface capture & PID socket attribution
// -----------------------------------------------------------------------------

fn active_ipv4_interfaces() -> BTreeMap<String, HashSet<Ipv4Addr>> {
    let mut map: BTreeMap<String, HashSet<Ipv4Addr>> = BTreeMap::new();
    let required = (libc::IFF_UP | libc::IFF_RUNNING) as c_uint;
    let loopback = libc::IFF_LOOPBACK as c_uint;
    unsafe {
        let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut addrs) != 0 {
            return map;
        }
        let mut cur = addrs;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_name.is_null()
                && !ifa.ifa_addr.is_null()
                && (ifa.ifa_flags & required) == required
                && (ifa.ifa_flags & loopback) == 0
                && (*ifa.ifa_addr).sa_family as c_int == libc::AF_INET
            {
                let name = std::ffi::CStr::from_ptr(ifa.ifa_name)
                    .to_string_lossy()
                    .into_owned();
                let sin = &*(ifa.ifa_addr.cast::<libc::sockaddr_in>());
                let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                map.entry(name).or_default().insert(ip);
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(addrs);
    }
    map
}

const PROC_PIDFDSOCKETINFO: c_int = 3;
const PROX_FDTYPE_SOCKET: u32 = 2;
const SOCKINFO_IN: c_int = 1;
const SOCKET_FDINFO_SIZE: usize = 792;
const OFF_SOI_PROTOCOL: usize = 180;
const OFF_SOI_FAMILY: usize = 184;
const OFF_SOI_KIND: usize = 256;
const OFF_IN_LPORT: usize = 268;

fn read_i32_ne(bytes: &[u8], offset: usize) -> i32 {
    i32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn owned_udp_ports(pid: u32) -> HashSet<u16> {
    let mut ports = HashSet::new();
    let Ok(pid_i32) = i32::try_from(pid) else {
        return ports;
    };
    let required =
        unsafe { libc::proc_pidinfo(pid_i32, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if required <= 0 {
        return ports;
    }
    let fd_size = std::mem::size_of::<libc::proc_fdinfo>();
    let count = (required as usize / fd_size).saturating_add(32);
    let mut fds = vec![
        libc::proc_fdinfo {
            proc_fd: 0,
            proc_fdtype: 0,
        };
        count
    ];
    let written = unsafe {
        libc::proc_pidinfo(
            pid_i32,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            (fds.len() * fd_size) as c_int,
        )
    };
    if written <= 0 {
        return ports;
    }
    let actual = (written as usize / fd_size).min(fds.len());
    let mut info = [0u8; SOCKET_FDINFO_SIZE];
    for fd in &fds[..actual] {
        if fd.proc_fdtype != PROX_FDTYPE_SOCKET {
            continue;
        }
        let len = unsafe {
            libc::proc_pidfdinfo(
                pid_i32,
                fd.proc_fd,
                PROC_PIDFDSOCKETINFO,
                info.as_mut_ptr().cast(),
                SOCKET_FDINFO_SIZE as c_int,
            )
        };
        if len < SOCKET_FDINFO_SIZE as c_int {
            continue;
        }
        if read_i32_ne(&info, OFF_SOI_PROTOCOL) != libc::IPPROTO_UDP
            || read_i32_ne(&info, OFF_SOI_FAMILY) != libc::AF_INET
            || read_i32_ne(&info, OFF_SOI_KIND) != SOCKINFO_IN
        {
            continue;
        }
        let raw_port = read_i32_ne(&info, OFF_IN_LPORT) as u32;
        let port = u16::from_be((raw_port & 0xffff) as u16);
        if port != 0 {
            ports.insert(port);
        }
    }
    ports
}

struct PortCache {
    pid: u32,
    ports: HashSet<u16>,
    refreshed: Instant,
}

impl PortCache {
    fn new(pid: u32) -> Self {
        Self {
            pid,
            ports: owned_udp_ports(pid),
            refreshed: Instant::now(),
        }
    }

    fn owns(&mut self, local_port: u16) -> bool {
        if self.refreshed.elapsed() >= Duration::from_millis(500) {
            self.ports = owned_udp_ports(self.pid);
            self.refreshed = Instant::now();
        }
        if self.ports.contains(&local_port) {
            return true;
        }
        if self.refreshed.elapsed() >= Duration::from_millis(100) {
            self.ports = owned_udp_ports(self.pid);
            self.refreshed = Instant::now();
            return self.ports.contains(&local_port);
        }
        false
    }
}

fn strip_link_header(dlt: c_uint, frame: &[u8]) -> Option<&[u8]> {
    match dlt {
        DLT_NULL => {
            if frame.len() < 4 {
                return None;
            }
            let af = u32::from_ne_bytes(frame[..4].try_into().ok()?);
            (af == libc::AF_INET as u32).then_some(&frame[4..])
        }
        DLT_EN10MB => {
            if frame.len() < 14 {
                return None;
            }
            let mut ethertype = u16::from_be_bytes([frame[12], frame[13]]);
            let mut off = 14usize;
            while ethertype == 0x8100 || ethertype == 0x88A8 {
                if frame.len() < off + 4 {
                    return None;
                }
                ethertype = u16::from_be_bytes([frame[off + 2], frame[off + 3]]);
                off += 4;
            }
            (ethertype == 0x0800).then_some(&frame[off..])
        }
        DLT_RAW => Some(frame),
        _ => None,
    }
}

fn capture_loop(
    owner: ProcessIdentity,
    stop: &AtomicBool,
    writer: &Mutex<UnixStream>,
) -> Result<(), String> {
    let mut handles: BTreeMap<String, BpfHandle> = BTreeMap::new();
    let mut iface_checked = Instant::now() - Duration::from_secs(5);
    let mut alive_checked = Instant::now();
    let mut ports = PortCache::new(owner.pid);
    let mut out_batch = Vec::with_capacity(16 * 1024);

    while !stop.load(Ordering::Relaxed) {
        if iface_checked.elapsed() >= Duration::from_secs(2) {
            let current = active_ipv4_interfaces();
            handles.retain(|name, _| current.contains_key(name));
            let mut last_open_error = None;
            for name in current.keys() {
                if !handles.contains_key(name) {
                    match BpfHandle::open(name) {
                        Ok(handle) => {
                            handles.insert(name.clone(), handle);
                        }
                        Err(err) => last_open_error = Some(err),
                    }
                }
            }
            if handles.is_empty()
                && let Some(err) = last_open_error
            {
                return Err(format!("Cannot open macOS BPF capture: {err}"));
            }
            iface_checked = Instant::now();
        }
        if alive_checked.elapsed() >= Duration::from_secs(1) {
            if !vrchat_process::is_alive(owner) {
                return Ok(());
            }
            alive_checked = Instant::now();
        }
        if handles.is_empty() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let mut pollfds: Vec<libc::pollfd> = handles
            .values()
            .map(|h| libc::pollfd {
                fd: h.fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        let ready = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 200) };
        if ready < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("macOS BPF poll failed: {err}"));
        }
        if ready == 0 {
            continue;
        }
        let mut failed_ifaces = Vec::new();
        for (pfd, (name, handle)) in pollfds.iter().zip(handles.iter_mut()) {
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                failed_ifaces.push(name.clone());
                continue;
            }
            if pfd.revents & libc::POLLIN == 0 {
                continue;
            }
            let n =
                unsafe { libc::read(handle.fd, handle.buf.as_mut_ptr().cast(), handle.buf.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                if matches!(err.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                    continue;
                }
                failed_ifaces.push(name.clone());
                continue;
            }
            let total = n as usize;
            let mut offset = 0usize;
            while offset + std::mem::size_of::<BpfHdr>() <= total {
                let hdr = unsafe {
                    std::ptr::read_unaligned(handle.buf.as_ptr().add(offset).cast::<BpfHdr>())
                };
                let hdr_len = hdr.bh_hdrlen as usize;
                let cap_len = hdr.bh_caplen as usize;
                if hdr_len == 0 || offset + hdr_len + cap_len > total {
                    break;
                }
                let frame = &handle.buf[offset + hdr_len..offset + hdr_len + cap_len];
                if let Some(ip_bytes) = strip_link_header(handle.dlt, frame)
                    && let Some(dgram) = packet::ipv4_udp(ip_bytes)
                    && packet::encrypted(dgram.payload)
                {
                    let (local, remote, incoming) = if dgram.source.port() == packet::PHOTON_PORT {
                        (dgram.destination, dgram.source, true)
                    } else if dgram.destination.port() == packet::PHOTON_PORT {
                        (dgram.source, dgram.destination, false)
                    } else {
                        let step = (hdr_len + cap_len + 3) & !3;
                        if step == 0 {
                            break;
                        }
                        offset += step;
                        continue;
                    };
                    if ports.owns(local.port()) {
                        encode_packet_into(
                            &mut out_batch,
                            monotonic_us(),
                            incoming,
                            local.ip().octets(),
                            local.port(),
                            remote.ip().octets(),
                            remote.port(),
                            dgram.payload[3..7].try_into().unwrap(),
                            dgram.payload,
                        )
                        .map_err(|error| format!("Packet encode failed: {error}"))?;
                        if out_batch.len() >= 16 * 1024
                            && flush_batch(writer, &mut out_batch).is_err()
                        {
                            return Err("Packet event channel closed".into());
                        }
                    }
                }
                let step = (hdr_len + cap_len + 3) & !3;
                if step == 0 {
                    break;
                }
                offset += step;
            }
        }
        for name in failed_ifaces {
            handles.remove(&name);
        }
        if !out_batch.is_empty() && flush_batch(writer, &mut out_batch).is_err() {
            return Err("Packet event channel closed".into());
        }
    }
    Ok(())
}

fn flush_batch(writer: &Mutex<UnixStream>, batch: &mut Vec<u8>) -> io::Result<()> {
    use std::io::Write;
    let mut guard = writer.lock().unwrap();
    guard.write_all(batch)?;
    guard.flush()?;
    batch.clear();
    Ok(())
}

// -----------------------------------------------------------------------------
// Mach VM parallel key scanner
// -----------------------------------------------------------------------------

struct ScanOutcome {
    key: Option<Zeroizing<[u8; 32]>>,
    scanned: u64,
    candidates: u64,
    elapsed_ms: u64,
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

fn scan_memory(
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
    let Some(scanner) = player_audio_scan::PreparedScanner::new(packets) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid encrypted packet samples",
        ));
    };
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

    let pg = page_size();
    let scanner = &scanner;
    let found = AtomicBool::new(false);
    let next_slice = AtomicUsize::new(0);
    let scanned_total = AtomicU64::new(0);
    let candidates_total = AtomicU64::new(0);
    let key_slot: Mutex<Option<Zeroizing<[u8; 32]>>> = Mutex::new(None);
    let error_slot: Mutex<Option<io::Error>> = Mutex::new(None);
    let progress_state = Mutex::new((&mut progress, started));
    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, MAX_WORKERS)
        .min(slices.len());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut buffer = player_audio_scan::ScanBuffer::default();
                buffer.bytes().resize(SCAN_CHUNK + SCAN_OVERLAP, 0);
                let buf = buffer.bytes();
                let mut worker_control = player_audio_scan::ScanControl {
                    stop,
                    deadline,
                    candidates: 0,
                };
                let mut reported_candidates = 0u64;
                let mut last_alive = Instant::now();

                while !found.load(Ordering::Acquire) {
                    let Some(slice) = slices.get(next_slice.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    let mut addr = slice.start;
                    let mut carry = 0usize;
                    while addr < slice.end && !found.load(Ordering::Acquire) {
                        if let Err(abort) = worker_control.check() {
                            record_error(&error_slot, scan_abort(abort));
                            return;
                        }
                        if last_alive.elapsed() >= Duration::from_millis(250) {
                            if !vrchat_process::is_alive(owner) {
                                record_error(
                                    &error_slot,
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
                        let Some(read) = read_vm(task, addr, &mut buf[carry..carry + want]) else {
                            carry = 0;
                            addr = addr.saturating_add(pg.min(slice.end - addr));
                            continue;
                        };
                        let valid = carry + read;
                        let result = scanner.scan(&buf[..valid], &mut worker_control);
                        let delta = worker_control.candidates - reported_candidates;
                        reported_candidates = worker_control.candidates;
                        if delta > 0 {
                            candidates_total.fetch_add(delta, Ordering::Relaxed);
                        }
                        let scanned =
                            scanned_total.fetch_add(read as u64, Ordering::Relaxed) + read as u64;
                        match result {
                            Ok(Some(key)) => {
                                if !found.swap(true, Ordering::AcqRel) {
                                    *key_slot.lock().unwrap() = Some(key);
                                }
                                return;
                            }
                            Ok(None) => {}
                            Err(abort) => {
                                record_error(&error_slot, scan_abort(abort));
                                return;
                            }
                        }
                        if let Ok(mut guard) = progress_state.try_lock()
                            && guard.1.elapsed() >= Duration::from_millis(250)
                        {
                            guard.1 = Instant::now();
                            let cands = candidates_total.load(Ordering::Relaxed);
                            (guard.0)(scanned, total, cands);
                        }
                        carry = valid.min(SCAN_OVERLAP);
                        buf.copy_within(valid - carry..valid, 0);
                        addr = addr.saturating_add(read as u64);
                    }
                }
            });
        }
    });

    let scanned = scanned_total.load(Ordering::Relaxed);
    let candidates = candidates_total.load(Ordering::Relaxed);
    if let Some(key) = key_slot.into_inner().unwrap() {
        progress(scanned, total, candidates);
        return Ok(ScanOutcome {
            key: Some(key),
            scanned,
            candidates,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }
    if let Some(err) = error_slot.into_inner().unwrap() {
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

#[cfg(test)]
mod tests {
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

    fn eval_bpf(insns: &[BpfInsn], frame: &[u8]) -> u32 {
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

    fn ipv4_udp_packet(ihl: usize, src_port: u16, dst_port: u16) -> Vec<u8> {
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

    fn wrap_eth(ethertype: u16, payload: &[u8]) -> Vec<u8> {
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

    fn wrap_null(af: u32, payload: &[u8]) -> Vec<u8> {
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

        // Non-zero fragment offset must be rejected.
        let mut frag_off = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        frag_off[6] = 0x00;
        frag_off[7] = 0x01;
        assert_eq!(eval_bpf(insns, &wrap(&frag_off)), 0);

        // More-Fragments (MF, 0x2000) at offset 0 must be rejected.
        let mut frag_mf = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        frag_mf[6] = 0x20;
        frag_mf[7] = 0x00;
        assert_eq!(eval_bpf(insns, &wrap(&frag_mf)), 0);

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

    #[test]
    fn bpf_handle_installs_filter_for_supported_dlts_and_rejects_unsupported() {
        let photon = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        let unrelated = ipv4_udp_packet(5, 443, 53000);

        for (dlt, accepted, rejected) in [
            (
                DLT_EN10MB,
                wrap_eth(0x0800, &photon),
                wrap_eth(0x0800, &unrelated),
            ),
            (
                DLT_NULL,
                wrap_null(libc::AF_INET as u32, &photon),
                wrap_null(libc::AF_INET as u32, &unrelated),
            ),
            (DLT_RAW, photon.clone(), unrelated.clone()),
        ] {
            let mut installed = false;
            BpfHandle::install_filter_with(dlt, |program| {
                installed = true;
                assert!(program.bf_len > 0);
                assert!(!program.bf_insns.is_null());
                let slice = unsafe {
                    std::slice::from_raw_parts(program.bf_insns, program.bf_len as usize)
                };
                assert_ne!(eval_bpf(slice, &accepted), 0);
                assert_eq!(eval_bpf(slice, &rejected), 0);
                Ok(())
            })
            .expect("supported DLT should install BPF filter");
            assert!(installed, "BIOCSETF callback must run for DLT {dlt}");
        }

        // Unsupported DLT must return Unsupported and never invoke BIOCSETF.
        let mut called = false;
        let err = BpfHandle::install_filter_with(999, |_| {
            called = true;
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert!(!called);

        // BIOCSETF ioctl failure must propagate as an error.
        let ioctl_err = BpfHandle::install_filter_with(DLT_EN10MB, |_| {
            Err(io::Error::from_raw_os_error(libc::EINVAL))
        })
        .unwrap_err();
        assert_eq!(ioctl_err.raw_os_error(), Some(libc::EINVAL));
    }

    #[test]
    fn strips_null_ethernet_and_vlan_link_headers() {
        let mut null_frame = (libc::AF_INET as u32).to_ne_bytes().to_vec();
        null_frame.extend_from_slice(&[0x45, 0x00]);
        assert_eq!(
            strip_link_header(DLT_NULL, &null_frame),
            Some(&[0x45, 0x00][..])
        );

        let mut vlan = vec![0u8; 18];
        vlan[12..14].copy_from_slice(&0x8100u16.to_be_bytes());
        vlan[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
        vlan.extend_from_slice(&[0x45, 0x01]);
        assert_eq!(
            strip_link_header(DLT_EN10MB, &vlan),
            Some(&[0x45, 0x01][..])
        );

        assert_eq!(
            strip_link_header(DLT_RAW, &[0x45, 0x02]),
            Some(&[0x45, 0x02][..])
        );
    }
}
