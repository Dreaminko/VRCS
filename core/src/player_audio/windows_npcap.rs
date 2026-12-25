//! Dynamically loaded, strictly read-only Windows Npcap capture backend.
//!
//! Loads `wpcap.dll` at runtime via Win32 `LoadLibraryExW` and
//! `GetProcAddress` (zero static link dependency) only when Enhanced Capture
//! Mode is enabled. Packets are strictly sniffed read-only (`promisc = 0`, no
//! injection, modification, or drop) for Easy Anti-Cheat compatibility.
use std::collections::HashSet;
use std::ffi::{CStr, CString, OsString, c_char, c_int, c_long, c_void};
use std::net::Ipv4Addr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR, SOCKADDR_IN};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::WaitForMultipleObjects;
use windows::core::{PCSTR, PCWSTR};

use super::connection::{Connection, OutboundFallback};
use super::helper::packet;
use super::npcap::{
    bpf_filter, extract_ipv4, is_loopback_adapter, is_supported_dlt, wpcap_candidate_paths,
};

const PCAP_ERRBUF_SIZE: usize = 256;
const PCAP_NETMASK_UNKNOWN: u32 = 0xffff_ffff;
const NPCAP_SNAPLEN: c_int = 65_535;
const NPCAP_READ_TIMEOUT_MS: c_int = 10;
const NPCAP_BUFFER_BYTES: c_int = 8 * 1024 * 1024;

#[repr(C)]
struct PcapT {
    _private: [u8; 0],
}

#[repr(C)]
struct PcapIfT {
    next: *mut PcapIfT,
    name: *mut c_char,
    description: *mut c_char,
    addresses: *mut PcapAddrT,
    flags: u32,
}

#[repr(C)]
struct PcapAddrT {
    next: *mut PcapAddrT,
    addr: *mut SOCKADDR,
    netmask: *mut SOCKADDR,
    broadaddr: *mut SOCKADDR,
    dstaddr: *mut SOCKADDR,
}

#[repr(C)]
struct PcapTimeval {
    tv_sec: c_long,
    tv_usec: c_long,
}

#[repr(C)]
struct PcapPkthdr {
    ts: PcapTimeval,
    caplen: u32,
    len: u32,
}

#[repr(C)]
struct BpfProgram {
    bf_len: u32,
    bf_insns: *mut c_void,
}

type PcapFindalldevsFn = unsafe extern "C" fn(*mut *mut PcapIfT, *mut c_char) -> c_int;
type PcapFreealldevsFn = unsafe extern "C" fn(*mut PcapIfT);
type PcapCreateFn = unsafe extern "C" fn(*const c_char, *mut c_char) -> *mut PcapT;
type PcapSetIntFn = unsafe extern "C" fn(*mut PcapT, c_int) -> c_int;
type PcapActivateFn = unsafe extern "C" fn(*mut PcapT) -> c_int;
type PcapDatalinkFn = unsafe extern "C" fn(*mut PcapT) -> c_int;
type PcapCompileFn =
    unsafe extern "C" fn(*mut PcapT, *mut BpfProgram, *const c_char, c_int, u32) -> c_int;
type PcapSetfilterFn = unsafe extern "C" fn(*mut PcapT, *mut BpfProgram) -> c_int;
type PcapFreecodeFn = unsafe extern "C" fn(*mut BpfProgram);
type PcapSetnonblockFn = unsafe extern "C" fn(*mut PcapT, c_int, *mut c_char) -> c_int;
type PcapNextExFn = unsafe extern "C" fn(*mut PcapT, *mut *mut PcapPkthdr, *mut *const u8) -> c_int;
type PcapCloseFn = unsafe extern "C" fn(*mut PcapT);
type PcapGeterrFn = unsafe extern "C" fn(*mut PcapT) -> *const c_char;
type PcapGeteventFn = unsafe extern "C" fn(*mut PcapT) -> *mut c_void;

struct NpcapApi {
    module: HMODULE,
    pcap_findalldevs: PcapFindalldevsFn,
    pcap_freealldevs: PcapFreealldevsFn,
    pcap_create: PcapCreateFn,
    pcap_set_snaplen: PcapSetIntFn,
    pcap_set_promisc: PcapSetIntFn,
    pcap_set_timeout: PcapSetIntFn,
    pcap_set_immediate_mode: Option<PcapSetIntFn>,
    pcap_set_buffer_size: PcapSetIntFn,
    pcap_activate: PcapActivateFn,
    pcap_datalink: PcapDatalinkFn,
    pcap_compile: PcapCompileFn,
    pcap_setfilter: PcapSetfilterFn,
    pcap_freecode: PcapFreecodeFn,
    pcap_setnonblock: PcapSetnonblockFn,
    pcap_next_ex: PcapNextExFn,
    pcap_close: PcapCloseFn,
    pcap_geterr: PcapGeterrFn,
    pcap_getevent: Option<PcapGeteventFn>,
}

impl Drop for NpcapApi {
    fn drop(&mut self) {
        if !self.module.is_invalid() {
            unsafe {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

unsafe fn load_symbol<T: Copy>(module: HMODULE, name: &'static CStr) -> Option<T> {
    let proc = unsafe { GetProcAddress(module, PCSTR(name.as_ptr().cast::<u8>())) }?;
    Some(unsafe { std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, T>(&proc) })
}

fn to_wide_null(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn windows_system32_dir() -> Result<PathBuf, String> {
    const MAX_SYSTEM_DIR_LEN: usize = 32_768;
    let mut buf = vec![0u16; 260];
    for _ in 0..2 {
        let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
        if len == 0 || len > MAX_SYSTEM_DIR_LEN {
            return Err("Windows System32 directory is unavailable".into());
        }
        if len < buf.len() {
            let path = PathBuf::from(OsString::from_wide(&buf[..len]));
            if !path.is_absolute() {
                return Err("Windows System32 directory path is not absolute".into());
            }
            return Ok(path);
        }
        // Buffer was too small; `len` includes the terminating NUL.
        buf.resize(len, 0);
    }
    Err("Windows System32 directory is unavailable".into())
}

fn load_wpcap_module() -> Result<HMODULE, String> {
    let system32_dir = windows_system32_dir()?;
    let candidates = wpcap_candidate_paths(&system32_dir);
    let mut last_error = None;
    for candidate in candidates {
        let wide = to_wide_null(&candidate);
        let flags = if candidate.parent() == Some(system32_dir.as_path()) {
            LOAD_LIBRARY_SEARCH_SYSTEM32
        } else {
            // Include the DLL's own directory so Npcap's sibling `Packet.dll`
            // resolves even when WinPcap API-compatible mode is disabled.
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
        };
        let loaded = unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, flags) };
        match loaded {
            Ok(module) if !module.is_invalid() => return Ok(module),
            Ok(_) => last_error = Some("wpcap.dll returned an invalid module handle".into()),
            Err(error) => last_error = Some(error.to_string()),
        }
    }
    Err(format!(
        "Npcap (wpcap.dll) is not installed or could not be loaded ({})",
        last_error.unwrap_or_else(|| "not found".into())
    ))
}

impl NpcapApi {
    fn load() -> Result<Self, String> {
        let module = load_wpcap_module()?;
        let result = unsafe {
            Ok::<Self, String>(Self {
                module,
                pcap_findalldevs: load_symbol(module, c"pcap_findalldevs")
                    .ok_or_else(|| "wpcap.dll missing pcap_findalldevs".to_string())?,
                pcap_freealldevs: load_symbol(module, c"pcap_freealldevs")
                    .ok_or_else(|| "wpcap.dll missing pcap_freealldevs".to_string())?,
                pcap_create: load_symbol(module, c"pcap_create")
                    .ok_or_else(|| "wpcap.dll missing pcap_create".to_string())?,
                pcap_set_snaplen: load_symbol(module, c"pcap_set_snaplen")
                    .ok_or_else(|| "wpcap.dll missing pcap_set_snaplen".to_string())?,
                pcap_set_promisc: load_symbol(module, c"pcap_set_promisc")
                    .ok_or_else(|| "wpcap.dll missing pcap_set_promisc".to_string())?,
                pcap_set_timeout: load_symbol(module, c"pcap_set_timeout")
                    .ok_or_else(|| "wpcap.dll missing pcap_set_timeout".to_string())?,
                pcap_set_immediate_mode: load_symbol(module, c"pcap_set_immediate_mode"),
                pcap_set_buffer_size: load_symbol(module, c"pcap_set_buffer_size")
                    .ok_or_else(|| "wpcap.dll missing pcap_set_buffer_size".to_string())?,
                pcap_activate: load_symbol(module, c"pcap_activate")
                    .ok_or_else(|| "wpcap.dll missing pcap_activate".to_string())?,
                pcap_datalink: load_symbol(module, c"pcap_datalink")
                    .ok_or_else(|| "wpcap.dll missing pcap_datalink".to_string())?,
                pcap_compile: load_symbol(module, c"pcap_compile")
                    .ok_or_else(|| "wpcap.dll missing pcap_compile".to_string())?,
                pcap_setfilter: load_symbol(module, c"pcap_setfilter")
                    .ok_or_else(|| "wpcap.dll missing pcap_setfilter".to_string())?,
                pcap_freecode: load_symbol(module, c"pcap_freecode")
                    .ok_or_else(|| "wpcap.dll missing pcap_freecode".to_string())?,
                pcap_setnonblock: load_symbol(module, c"pcap_setnonblock")
                    .ok_or_else(|| "wpcap.dll missing pcap_setnonblock".to_string())?,
                pcap_next_ex: load_symbol(module, c"pcap_next_ex")
                    .ok_or_else(|| "wpcap.dll missing pcap_next_ex".to_string())?,
                pcap_close: load_symbol(module, c"pcap_close")
                    .ok_or_else(|| "wpcap.dll missing pcap_close".to_string())?,
                pcap_geterr: load_symbol(module, c"pcap_geterr")
                    .ok_or_else(|| "wpcap.dll missing pcap_geterr".to_string())?,
                pcap_getevent: load_symbol(module, c"pcap_getevent"),
            })
        };
        if result.is_err() {
            unsafe {
                let _ = FreeLibrary(module);
            }
        }
        result
    }

    unsafe fn last_error(&self, handle: *mut PcapT) -> String {
        let ptr = unsafe { (self.pcap_geterr)(handle) };
        if ptr.is_null() {
            return "unknown Npcap error".into();
        }
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

struct AllDevsGuard<'a> {
    api: &'a NpcapApi,
    devs: *mut PcapIfT,
}

impl Drop for AllDevsGuard<'_> {
    fn drop(&mut self) {
        if !self.devs.is_null() {
            unsafe { (self.api.pcap_freealldevs)(self.devs) };
        }
    }
}

struct NpcapAdapter {
    handle: *mut PcapT,
    dlt: i32,
    is_loopback: bool,
    event: Option<HANDLE>,
}

pub(super) struct NpcapCapture {
    // Declared before `api` and also explicitly closed in `Drop` so every
    // `pcap_close` completes before `FreeLibrary`.
    adapters: Vec<NpcapAdapter>,
    api: NpcapApi,
}

fn cstr_from_errbuf(errbuf: &[c_char]) -> String {
    let bytes: Vec<u8> = errbuf
        .iter()
        .take_while(|&&ch| ch != 0)
        .map(|&ch| ch as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

unsafe fn adapter_has_usable_ipv4(dev: &PcapIfT) -> bool {
    let mut addr = dev.addresses;
    while !addr.is_null() {
        let sockaddr = unsafe { (*addr).addr };
        if !sockaddr.is_null() && unsafe { (*sockaddr).sa_family } == AF_INET {
            let sin = unsafe { std::ptr::read_unaligned(sockaddr.cast::<SOCKADDR_IN>()) };
            let ip = Ipv4Addr::from(unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes());
            if !ip.is_unspecified() {
                return true;
            }
        }
        addr = unsafe { (*addr).next };
    }
    false
}

impl NpcapCapture {
    pub(super) fn open() -> Result<Self, String> {
        let api = NpcapApi::load()?;
        let mut all_devs: *mut PcapIfT = std::ptr::null_mut();
        let mut errbuf = [0 as c_char; PCAP_ERRBUF_SIZE];
        let rc = unsafe { (api.pcap_findalldevs)(&mut all_devs, errbuf.as_mut_ptr()) };
        if rc != 0 {
            return Err(format!(
                "Npcap adapter enumeration failed: {}",
                cstr_from_errbuf(&errbuf)
            ));
        }
        let guard = AllDevsGuard {
            api: &api,
            devs: all_devs,
        };

        let mut adapters = Vec::new();
        let mut seen_names = HashSet::new();
        let mut current = all_devs;
        while !current.is_null() {
            let dev = unsafe { &*current };
            current = dev.next;
            if dev.name.is_null() {
                continue;
            }
            let name = unsafe { CStr::from_ptr(dev.name) }
                .to_string_lossy()
                .into_owned();
            if !seen_names.insert(name.clone()) {
                continue;
            }
            let is_loopback = is_loopback_adapter(dev.flags, &name);
            if !is_loopback && !unsafe { adapter_has_usable_ipv4(dev) } {
                continue;
            }
            if let Some(adapter) = open_adapter(&api, &name, is_loopback) {
                adapters.push(adapter);
            }
        }
        drop(guard);

        if adapters.is_empty() {
            return Err(
                "No usable Npcap IPv4 or loopback adapters could be opened (check Npcap service and privileges)".into(),
            );
        }

        let has_loopback = adapters.iter().any(|adapter| adapter.is_loopback);
        tracing::info!(
            adapters = adapters.len(),
            has_loopback,
            "Enhanced capture mode: opened Npcap read-only capture backend"
        );
        Ok(Self { adapters, api })
    }

    pub(super) fn wait(&mut self, timeout: Duration) {
        if timeout.is_zero() {
            return;
        }
        let mut handles = [HANDLE::default(); 64];
        let mut count = 0usize;
        for adapter in &self.adapters {
            if let Some(handle) = adapter.event
                && count < handles.len()
            {
                handles[count] = handle;
                count += 1;
            }
        }
        if count > 0 {
            let timeout_ms = timeout.as_millis().clamp(1, u32::MAX as u128 - 1) as u32;
            unsafe {
                let _ = WaitForMultipleObjects(&handles[..count], false, timeout_ms);
            }
        } else {
            std::thread::sleep(timeout.min(Duration::from_millis(2)));
        }
    }

    pub(super) fn receive(
        &mut self,
        ports: &HashSet<u16>,
        fallback: &mut OutboundFallback,
        reassembler: &mut packet::Ipv4Reassembler,
        callback: &mut impl FnMut(Connection, bool, &[u8], Instant),
    ) -> Result<(), String> {
        let mut now = Instant::now();
        for adapter in &mut self.adapters {
            let mut matched = 0usize;
            for raw in 0..2048 {
                let mut header: *mut PcapPkthdr = std::ptr::null_mut();
                let mut data: *const u8 = std::ptr::null();
                let rc = unsafe { (self.api.pcap_next_ex)(adapter.handle, &mut header, &mut data) };
                match rc {
                    1 => {
                        if header.is_null() || data.is_null() {
                            continue;
                        }
                        if raw & 63 == 63 {
                            now = Instant::now();
                        }
                        let caplen = unsafe { (*header).caplen } as usize;
                        if caplen == 0 {
                            continue;
                        }
                        let frame = unsafe { std::slice::from_raw_parts(data, caplen) };
                        let Some(ipv4) = extract_ipv4(adapter.dlt, frame) else {
                            continue;
                        };
                        if ipv4.len() < 20 || ipv4[9] != 17 {
                            continue;
                        }
                        if let Some((connection, incoming, is_fallback, payload)) =
                            super::windows::datagram_reassembled(
                                ipv4,
                                ports,
                                fallback,
                                reassembler,
                                now,
                            )
                        {
                            if !incoming && !is_fallback {
                                fallback.record_direct_outbound(now);
                            }
                            callback(connection, incoming, payload, now);
                            matched += 1;
                            if matched >= 64 {
                                break;
                            }
                        }
                    }
                    0 => break,
                    _ => {
                        let detail = unsafe { self.api.last_error(adapter.handle) };
                        tracing::debug!(%detail, rc, "Npcap adapter read returned non-packet status");
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

fn open_adapter(api: &NpcapApi, name: &str, is_loopback: bool) -> Option<NpcapAdapter> {
    let Ok(name_cstr) = CString::new(name) else {
        return None;
    };
    let mut errbuf = [0 as c_char; PCAP_ERRBUF_SIZE];
    let handle = unsafe { (api.pcap_create)(name_cstr.as_ptr(), errbuf.as_mut_ptr()) };
    if handle.is_null() {
        tracing::debug!(
            adapter = name,
            error = %cstr_from_errbuf(&errbuf),
            "Npcap pcap_create failed"
        );
        return None;
    }

    unsafe {
        let _ = (api.pcap_set_snaplen)(handle, NPCAP_SNAPLEN);
        // Strictly read-only, non-promiscuous capture.
        let _ = (api.pcap_set_promisc)(handle, 0);
        let _ = (api.pcap_set_timeout)(handle, NPCAP_READ_TIMEOUT_MS);
        if let Some(set_immediate) = api.pcap_set_immediate_mode {
            let _ = set_immediate(handle, 1);
        }
        let _ = (api.pcap_set_buffer_size)(handle, NPCAP_BUFFER_BYTES);

        let activate = (api.pcap_activate)(handle);
        if activate < 0 {
            let detail = api.last_error(handle);
            tracing::debug!(adapter = name, activate, %detail, "Npcap pcap_activate failed");
            (api.pcap_close)(handle);
            return None;
        }

        let dlt = (api.pcap_datalink)(handle);
        if !is_supported_dlt(dlt) {
            tracing::debug!(adapter = name, dlt, "Skipping unsupported Npcap datalink");
            (api.pcap_close)(handle);
            return None;
        }

        let filter = bpf_filter(is_loopback);
        let mut program = BpfProgram {
            bf_len: 0,
            bf_insns: std::ptr::null_mut(),
        };
        if (api.pcap_compile)(
            handle,
            &mut program,
            filter.as_ptr(),
            1,
            PCAP_NETMASK_UNKNOWN,
        ) == 0
        {
            if (api.pcap_setfilter)(handle, &mut program) != 0 {
                let detail = api.last_error(handle);
                tracing::debug!(adapter = name, %detail, "Npcap pcap_setfilter failed; using Rust filtering");
            }
            (api.pcap_freecode)(&mut program);
        } else {
            let detail = api.last_error(handle);
            tracing::debug!(adapter = name, %detail, "Npcap pcap_compile failed; using Rust filtering");
        }

        if (api.pcap_setnonblock)(handle, 1, errbuf.as_mut_ptr()) != 0 {
            tracing::debug!(
                adapter = name,
                error = %cstr_from_errbuf(&errbuf),
                "Npcap pcap_setnonblock failed"
            );
            (api.pcap_close)(handle);
            return None;
        }

        let event = api
            .pcap_getevent
            .map(|get_event| HANDLE(get_event(handle)))
            .filter(|handle| !handle.is_invalid());

        Some(NpcapAdapter {
            handle,
            dlt,
            is_loopback,
            event,
        })
    }
}

impl Drop for NpcapCapture {
    fn drop(&mut self) {
        for adapter in self.adapters.drain(..) {
            unsafe {
                (self.api.pcap_close)(adapter.handle);
            }
        }
    }
}
