//! Native key acquisition; no key logging, files, or process-memory reads.
use super::KeyScanProgress;
use super::ntfs::{Ntfs, Run};
#[cfg(test)]
use player_audio_scan::scan_candidates;
use player_audio_scan::{PreparedScanner, ScanAbort, ScanBuffer, ScanControl};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MIB: u64 = 1024 * 1024;
const SCAN_CHUNK: u64 = 8 * MIB;
const SCAN_TIMEOUT: Duration = Duration::from_secs(45);

#[cfg(test)]
pub(super) fn scan_bytes(
    data: &[u8],
    packets: &[Vec<u8>],
    stop: &AtomicBool,
) -> Option<Zeroizing<[u8; 32]>> {
    scan_candidates(
        data,
        packets,
        &mut ScanControl {
            stop,
            deadline: Instant::now() + SCAN_TIMEOUT,
            candidates: 0,
        },
    )
    .ok()
    .flatten()
}

enum ScanMessage {
    Chunk {
        bytes: u64,
        candidates: u64,
        key: Option<Zeroizing<[u8; 32]>>,
    },
    Failed(String),
}

#[cfg(test)]
fn scan_pagefile<R: std::io::Read + std::io::Seek + Send>(
    readers: Vec<Ntfs<R>>,
    file_size: u64,
    extents: &[Run],
    packets: &[Vec<u8>],
    stop: &AtomicBool,
    started: Instant,
    report: impl FnMut(KeyScanProgress),
) -> Result<Zeroizing<[u8; 32]>, String> {
    scan_pagefile_until(
        readers,
        file_size,
        extents,
        packets,
        stop,
        started,
        Instant::now() + SCAN_TIMEOUT,
        0,
        report,
    )
}

#[inline]
fn chunk_offset_for_logical_index(
    logical_index: u64,
    total_chunks: u64,
    priority_chunk: u64,
) -> Option<u64> {
    if logical_index >= total_chunks {
        return None;
    }
    let chunk_index = (priority_chunk + logical_index) % total_chunks;
    Some(chunk_index * SCAN_CHUNK)
}

#[allow(clippy::too_many_arguments)]
fn scan_pagefile_until<R: std::io::Read + std::io::Seek + Send>(
    readers: Vec<Ntfs<R>>,
    file_size: u64,
    extents: &[Run],
    packets: &[Vec<u8>],
    stop: &AtomicBool,
    started: Instant,
    deadline: Instant,
    priority_offset: u64,
    mut report: impl FnMut(KeyScanProgress),
) -> Result<Zeroizing<[u8; 32]>, String> {
    let scan_started = Instant::now();
    let total_chunks = file_size.div_ceil(SCAN_CHUNK);
    let priority_chunk = if total_chunks > 0 && priority_offset < file_size {
        (priority_offset / SCAN_CHUNK) % total_chunks
    } else {
        0
    };
    let next = AtomicU64::new(0);
    let finished = AtomicBool::new(false);
    let mut progress = KeyScanProgress {
        stage: "scanning",
        scanned_bytes: 0,
        total_bytes: file_size,
        candidates_tested: 0,
        elapsed_ms: started.elapsed().as_millis() as u64,
        scan_elapsed_ms: 0,
        workers: readers.len(),
    };
    report(progress.clone());
    let Some(scanner) = PreparedScanner::new(packets) else {
        return Err(format!(
            "No key authenticated the current session (0 / {} MiB, 0 candidates).",
            file_size / MIB
        ));
    };
    let scanner = &scanner;
    let (tx, rx) = std::sync::mpsc::sync_channel(readers.len().max(1) * 2);
    let mut found = None;
    let mut failure = None;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for mut reader in readers {
            let tx = tx.clone();
            let next = &next;
            let finished = &finished;
            handles.push(scope.spawn(move || {
                let _prio = crate::work_priority::enter_cpu_below_normal_thread();
                let mut output = ScanBuffer::default();
                let mut scratch = ScanBuffer::default();
                let mut control = ScanControl {
                    stop,
                    deadline,
                    candidates: 0,
                };
                let result = (|| {
                    while !finished.load(Ordering::Relaxed) {
                        control.check().map_err(scan_abort)?;
                        let logical_index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(at) = chunk_offset_for_logical_index(
                            logical_index,
                            total_chunks,
                            priority_chunk,
                        ) else {
                            break;
                        };
                        let end = at.saturating_add(SCAN_CHUNK).min(file_size);
                        // Include 40 bytes of overlap (8-byte aligned) to find any
                        // 40-byte object crossing a worker, sector, or extent boundary.
                        let begin = at.saturating_sub(40);
                        if reader.range_is_sparse(extents, begin, end - begin) {
                            if tx
                                .send(ScanMessage::Chunk {
                                    bytes: end - at,
                                    candidates: 0,
                                    key: None,
                                })
                                .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        let bytes = reader.read_runs_into(
                            extents,
                            begin,
                            (end - begin) as usize,
                            output.bytes(),
                            scratch.bytes(),
                        )?;
                        let before = control.candidates;
                        let key = scanner.scan(bytes, &mut control).map_err(scan_abort)?;
                        if key.is_some() {
                            finished.store(true, Ordering::Relaxed);
                        }
                        if tx
                            .send(ScanMessage::Chunk {
                                bytes: end - at,
                                candidates: control.candidates - before,
                                key,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok::<(), String>(())
                })();
                if let Err(error) = result {
                    finished.store(true, Ordering::Relaxed);
                    let _ = tx.send(ScanMessage::Failed(error));
                }
            }));
        }
        drop(tx);
        for message in rx {
            match message {
                ScanMessage::Chunk {
                    bytes,
                    candidates,
                    key,
                } => {
                    progress.scanned_bytes += bytes;
                    progress.candidates_tested += candidates;
                    if found.is_none() {
                        found = key;
                    }
                }
                ScanMessage::Failed(error) => {
                    failure.get_or_insert(error);
                }
            }
            progress.elapsed_ms = started.elapsed().as_millis() as u64;
            progress.scan_elapsed_ms = scan_started.elapsed().as_millis() as u64;
            report(progress.clone());
        }
        for handle in handles {
            if handle.join().is_err() {
                failure.get_or_insert("Pagefile scan worker failed".into());
            }
        }
    });
    // Count secure buffer cleanup and worker joins in the displayed total time.
    progress.elapsed_ms = started.elapsed().as_millis() as u64;
    progress.scan_elapsed_ms = scan_started.elapsed().as_millis() as u64;
    if stop.load(Ordering::Relaxed) {
        return Err("Player audio stopped".into());
    }
    if let Some(key) = found {
        progress.stage = "verified";
        report(progress);
        return Ok(key);
    }
    report(progress.clone());
    Err(format!("{} ({} / {} MiB, {} candidates, {:.1} s total, {:.1} s scanning).",
        failure.unwrap_or_else(|| "No key authenticated the current session. Check the pagefile drive and Windows memory compression; retry after the world has loaded".into()),
        progress.scanned_bytes / MIB, file_size / MIB, progress.candidates_tested,
        progress.elapsed_ms as f64 / 1000.0, progress.scan_elapsed_ms as f64 / 1000.0,
    ))
}

fn scan_abort(error: ScanAbort) -> String {
    match error {
        ScanAbort::Cancelled => "Player audio stopped".into(),
        ScanAbort::Deadline => "Pagefile scan timed out after 45 s".into(),
    }
}

fn strip_prefix_ci<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    (value.len() >= prefix.len()
        && value.is_char_boundary(prefix.len())
        && value[..prefix.len()].eq_ignore_ascii_case(prefix))
    .then(|| &value[prefix.len()..])
}

fn strip_volume_prefix<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let prefix = prefix.trim_end_matches('\\');
    if prefix.is_empty() {
        return None;
    }
    strip_prefix_ci(value, prefix)?.strip_prefix('\\')
}

fn relative_pagefile_path(
    raw_path: &str,
    drive: &str,
    dos_device: Option<&str>,
    volume_guid: Option<&str>,
) -> Option<Vec<String>> {
    let stripped = strip_prefix_ci(raw_path, r"\??\")
        .or_else(|| strip_prefix_ci(raw_path, r"\\?\"))
        .unwrap_or(raw_path);
    let rest = strip_volume_prefix(stripped, drive)
        .or_else(|| dos_device.and_then(|dev| strip_volume_prefix(raw_path, dev)))
        .or_else(|| {
            let guid = volume_guid?;
            let bare_guid = strip_prefix_ci(guid, r"\??\")
                .or_else(|| strip_prefix_ci(guid, r"\\?\"))
                .unwrap_or(guid);
            strip_volume_prefix(stripped, bare_guid)
        })?;
    let parts: Vec<String> = rest.split('\\').map(str::to_string).collect();
    if parts.is_empty()
        || parts
            .iter()
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    Some(parts)
}

#[cfg(windows)]
fn active_pagefile_paths() -> Vec<String> {
    use windows::Win32::System::ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, EnumPageFilesW};
    use windows::core::{BOOL, PCWSTR};

    unsafe extern "system" fn collect(
        context: *mut std::ffi::c_void,
        _info: *mut ENUM_PAGE_FILE_INFORMATION,
        filename: PCWSTR,
    ) -> BOOL {
        if !context.is_null()
            && !filename.is_null()
            && let Ok(path) = unsafe { filename.to_string() }
        {
            let paths = unsafe { &mut *context.cast::<Vec<String>>() };
            paths.push(path);
        }
        BOOL(1)
    }

    let mut paths = Vec::new();
    let _ = unsafe { EnumPageFilesW(Some(collect), (&raw mut paths).cast()) };
    paths
}

#[cfg(windows)]
fn drive_dos_device(drive: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
    use windows::core::PCWSTR;

    let wide: Vec<u16> = drive.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 512];
    let len = unsafe { QueryDosDeviceW(PCWSTR(wide.as_ptr()), Some(&mut buf)) } as usize;
    if len == 0 {
        return None;
    }
    let end = buf[..len.min(buf.len())]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(len.min(buf.len()));
    (end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

#[cfg(windows)]
fn drive_volume_guid(drive: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    use windows::core::PCWSTR;

    let root: Vec<u16> = format!("{drive}\\")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut buf = vec![0u16; 128];
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut buf) }.ok()?;
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

#[cfg(windows)]
fn discover_drive_pagefiles(drive: &str) -> Vec<Vec<String>> {
    let dos_device = drive_dos_device(drive);
    let volume_guid = drive_volume_guid(drive);
    let mut matched = Vec::new();
    for raw in active_pagefile_paths() {
        if let Some(parts) =
            relative_pagefile_path(&raw, drive, dos_device.as_deref(), volume_guid.as_deref())
            && !matched.iter().any(|existing: &Vec<String>| {
                existing.len() == parts.len()
                    && existing
                        .iter()
                        .zip(&parts)
                        .all(|(a, b)| a.to_lowercase() == b.to_lowercase())
            })
        {
            matched.push(parts);
        }
    }
    if matched.is_empty() {
        return vec![vec!["pagefile.sys".into()]];
    }
    if matched
        .iter()
        .any(|parts| parts.len() != 1 || !parts[0].eq_ignore_ascii_case("pagefile.sys"))
    {
        tracing::info!(
            drive,
            count = matched.len(),
            "discovered active pagefile path(s) on selected drive"
        );
    }
    matched
}

#[cfg(windows)]
pub(super) fn acquire(
    pid: u32,
    drive: &str,
    packets: &[Vec<u8>],
    stop: &AtomicBool,
    status: &super::SharedStatus,
) -> Result<Zeroizing<[u8; 32]>, String> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };
    let started = Instant::now();
    let bytes = drive.as_bytes();
    if bytes.len() != 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return Err("Invalid pagefile drive".into());
    }
    #[derive(Clone, Copy)]
    enum VolumeOpenMode {
        NoBufferingSequential,
        Sequential,
        Plain,
    }
    let open_with = |mode: VolumeOpenMode| -> Result<std::fs::File, String> {
        let path = format!("\\\\.\\{drive}");
        let mut options = OpenOptions::new();
        options.read(true).share_mode(3);
        match mode {
            // Sector-aligned buffers allow unbuffered reads without polluting OS cache.
            VolumeOpenMode::NoBufferingSequential => {
                options.custom_flags(0x2800_0000);
            }
            VolumeOpenMode::Sequential => {
                options.custom_flags(0x0800_0000);
            }
            VolumeOpenMode::Plain => {}
        }
        options.open(&path).map_err(|e| {
            format!("Cannot open pagefile volume; administrator access is required: {e}")
        })
    };
    let ntfs = [
        VolumeOpenMode::NoBufferingSequential,
        VolumeOpenMode::Sequential,
        VolumeOpenMode::Plain,
    ]
    .into_iter()
    .find_map(|mode| {
        let file = open_with(mode).ok()?;
        Ntfs::new(file).ok().map(|ntfs| (mode, ntfs))
    })
    .ok_or_else(|| {
        open_with(VolumeOpenMode::Plain)
            .and_then(Ntfs::new)
            .err()
            .unwrap_or_else(|| "Cannot open pagefile volume".into())
    })?;
    let open_mode = ntfs.0;
    let mut ntfs = Some(ntfs.1);
    let open = || open_with(open_mode);
    let mut paging = KeyScanProgress {
        stage: "paging",
        scanned_bytes: 0,
        total_bytes: 0,
        candidates_tested: 0,
        elapsed_ms: 0,
        scan_elapsed_ms: 0,
        workers: 0,
    };
    status.lock().expect("player status").key_scan = Some(paging.clone());
    let pager = Pager::new();
    let baseline = pager.modified_pages();
    let deadline = started + SCAN_TIMEOUT;
    let pagefile_paths = discover_drive_pagefiles(drive);
    let mut previous_file_sizes = vec![0u64; pagefile_paths.len()];
    // Try scanning after a single working-set trim first; only perform a second
    // trim + scan if the first pass misses and budget remains.
    for pass in 1..=2 {
        if stop.load(Ordering::Relaxed) {
            return Err("Player audio stopped".into());
        }
        if Instant::now() >= deadline {
            return Err("Pagefile scan timed out after 45 s".into());
        }
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                false,
                pid,
            )
        }
        .map_err(|e| format!("Cannot access the current VRChat working set: {e}"))?;
        let trimmed = unsafe { EmptyWorkingSet(handle) };
        let _ = unsafe { CloseHandle(handle) };
        trimmed.map_err(|e| format!("Cannot trim the current VRChat working set: {e}"))?;
        pager.drain(baseline, stop);
        wait_cancellable(stop, Duration::from_millis(200));
        paging.stage = "paging";
        paging.elapsed_ms = started.elapsed().as_millis() as u64;
        status.lock().expect("player status").key_scan = Some(paging.clone());
        tracing::info!(
            pass,
            elapsed_ms = paging.elapsed_ms,
            "player audio working-set paging completed"
        );
        if stop.load(Ordering::Relaxed) {
            return Err("Player audio stopped".into());
        }
        let mut last_error = None;
        for (index, path) in pagefile_paths.iter().enumerate() {
            // Refresh extents after paging; a system-managed pagefile may grow.
            let mut primary = match ntfs.take() {
                Some(reader) => reader,
                None => Ntfs::new(open()?)?,
            };
            let path_refs: Vec<&str> = path.iter().map(String::as_str).collect();
            let (file_size, extents) = primary.file_extents(&path_refs)?;
            let previous_file_size = previous_file_sizes[index];
            let priority_offset = if pass > 1 && file_size > previous_file_size {
                previous_file_size
            } else {
                0
            };
            previous_file_sizes[index] = file_size;
            let worker_count = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .clamp(1, 8)
                .min(file_size.div_ceil(SCAN_CHUNK) as usize)
                .max(1);
            let mut readers = Vec::with_capacity(worker_count);
            for _ in 1..worker_count {
                readers.push(primary.with_reader(open()?));
            }
            readers.push(primary);
            let mut last_logged = Instant::now() - Duration::from_secs(5);
            let mut last_status = Instant::now() - Duration::from_secs(1);
            match scan_pagefile_until(
                readers,
                file_size,
                &extents,
                packets,
                stop,
                started,
                deadline,
                priority_offset,
                |progress| {
                    if progress.stage == "verified"
                        || last_logged.elapsed() >= Duration::from_secs(1)
                    {
                        tracing::info!(
                            stage = progress.stage,
                            scanned_mib = progress.scanned_bytes / MIB,
                            total_mib = progress.total_bytes / MIB,
                            elapsed_ms = progress.elapsed_ms,
                            scan_elapsed_ms = progress.scan_elapsed_ms,
                            workers = progress.workers,
                            candidates = progress.candidates_tested,
                            "player audio key acquisition progress"
                        );
                        last_logged = Instant::now();
                    }
                    if progress.stage == "verified"
                        || last_status.elapsed() >= Duration::from_millis(100)
                    {
                        status.lock().expect("player status").key_scan = Some(progress);
                        last_status = Instant::now();
                    }
                },
            ) {
                Ok(key) => return Ok(key),
                Err(error) => {
                    if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
                        return Err(error);
                    }
                    last_error = Some(error);
                }
            }
        }
        if pass == 2 {
            return Err(last_error.unwrap_or_else(|| "Pagefile scan failed".into()));
        }
        tracing::info!(
            pass,
            "first-pass pagefile scan missed session key; retrying once"
        );
    }
    unreachable!("key scan loop always returns")
}

#[cfg(windows)]
type Query = unsafe extern "system" fn(u32, *mut std::ffi::c_void, u32, *mut u32) -> i32;
#[cfg(windows)]
type Set = unsafe extern "system" fn(u32, *const std::ffi::c_void, u32) -> i32;

#[cfg(windows)]
struct Pager {
    _library: Option<libloading::Library>,
    query: Option<Query>,
    set: Option<Set>,
}

#[cfg(windows)]
impl Pager {
    fn new() -> Self {
        let system = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "C:\\Windows".into());
        let library = unsafe { libloading::Library::new(system.join("System32/ntdll.dll")) }.ok();
        let query = library
            .as_ref()
            .and_then(|l| unsafe { l.get::<Query>(c"NtQuerySystemInformation") }.ok())
            .map(|s| *s);
        let set = library
            .as_ref()
            .and_then(|l| unsafe { l.get::<Set>(c"NtSetSystemInformation") }.ok())
            .map(|s| *s);
        Self {
            _library: library,
            query,
            set,
        }
    }
    fn modified_pages(&self) -> Option<usize> {
        let query = self.query?;
        let mut counts = [0usize; 22];
        let mut returned = 0;
        let result = unsafe {
            query(
                80,
                counts.as_mut_ptr().cast(),
                std::mem::size_of_val(&counts) as u32,
                &mut returned,
            )
        };
        (result == 0 && returned as usize >= 3 * std::mem::size_of::<usize>()).then_some(counts[2])
    }
    fn drain(&self, baseline: Option<usize>, stop: &AtomicBool) {
        let Some(baseline) = baseline else {
            wait_cancellable(stop, Duration::from_secs(2));
            return;
        };
        let _priv_guard = FlushPrivilegeGuard::enable();
        let started = Instant::now();
        let mut flush_reported = false;
        while started.elapsed() < Duration::from_secs(5) && !stop.load(Ordering::Relaxed) {
            if let Some(set) = self.set {
                let command = 3u32;
                let status = unsafe { set(80, (&command as *const u32).cast(), 4) };
                if status != 0 && !flush_reported {
                    tracing::debug!(
                        ntstatus = status,
                        "modified-page flush unavailable; waiting for Windows writeback"
                    );
                    flush_reported = true;
                }
            }
            // Check relative to the pre-trim baseline instead of waiting for
            // every unrelated application's dirty pages to drain to zero.
            wait_cancellable(stop, Duration::from_millis(50));
            match self.modified_pages() {
                Some(current) if current <= baseline.saturating_add(8192) => break,
                Some(_) => {}
                None => {
                    wait_cancellable(stop, Duration::from_secs(2));
                    break;
                }
            }
        }
    }
}

#[cfg(windows)]
struct FlushPrivilegeGuard {
    token: windows::Win32::Foundation::HANDLE,
    luid: windows::Win32::Foundation::LUID,
    enabled: bool,
}

#[cfg(windows)]
impl FlushPrivilegeGuard {
    fn enable() -> Option<Self> {
        use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, GetLastError, HANDLE, LUID};
        use windows::Win32::Security::{
            AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
            SE_PRIVILEGE_ENABLED, SE_PROF_SINGLE_PROCESS_NAME, TOKEN_ADJUST_PRIVILEGES,
            TOKEN_PRIVILEGES, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token = HANDLE::default();
        if let Err(error) = unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
        } {
            tracing::debug!(%error, "unable to open process token for modified-page flush");
            return None;
        }
        let mut luid = LUID::default();
        if let Err(error) =
            unsafe { LookupPrivilegeValueW(None, SE_PROF_SINGLE_PROCESS_NAME, &mut luid) }
        {
            tracing::debug!(%error, "unable to look up SeProfileSingleProcessPrivilege");
            unsafe {
                let _ = CloseHandle(token);
            }
            return None;
        }
        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let adjust_ok = unsafe { AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None) };
        let last_err = unsafe { GetLastError() };
        if adjust_ok.is_err() || last_err != ERROR_SUCCESS {
            tracing::debug!(
                ?adjust_ok,
                ?last_err,
                "SeProfileSingleProcessPrivilege not assigned; modified-page flush stays best-effort"
            );
            unsafe {
                let _ = CloseHandle(token);
            }
            return None;
        }
        Some(Self {
            token,
            luid,
            enabled: true,
        })
    }
}

#[cfg(windows)]
impl Drop for FlushPrivilegeGuard {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Security::{
            AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, TOKEN_PRIVILEGES,
            TOKEN_PRIVILEGES_ATTRIBUTES,
        };
        unsafe {
            if self.enabled {
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES {
                        Luid: self.luid,
                        Attributes: TOKEN_PRIVILEGES_ATTRIBUTES(0),
                    }],
                };
                let _ = AdjustTokenPrivileges(self.token, false, Some(&tp), 0, None, None);
            }
            let _ = CloseHandle(self.token);
        }
    }
}

#[cfg(windows)]
fn wait_cancellable(stop: &AtomicBool, duration: Duration) {
    let end = Instant::now() + duration;
    while !stop.load(Ordering::Relaxed) {
        let remaining = end.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::Arc;

    #[test]
    #[ignore = "8.3 GiB synthetic volume benchmark; no real pagefile or secrets"]
    fn benchmark_parallel_pagefile_8455_mib() {
        use std::io::{Read, Seek, SeekFrom};
        struct RepeatedVolume {
            data: Arc<[u8]>,
            at: u64,
            length: u64,
            last: [u8; 40],
        }
        impl Read for RepeatedVolume {
            fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
                let count = output
                    .len()
                    .min(self.length.saturating_sub(self.at) as usize);
                let mut copied = 0;
                while copied < count {
                    let offset = (self.at as usize + copied) % self.data.len();
                    let take = (count - copied).min(self.data.len() - offset);
                    output[copied..copied + take]
                        .copy_from_slice(&self.data[offset..offset + take]);
                    copied += take;
                }
                let last_start = self.length - 40;
                let begin = self.at.max(last_start);
                let end = self.at + count as u64;
                if begin < end {
                    output[(begin - self.at) as usize..count].copy_from_slice(
                        &self.last[(begin - last_start) as usize..(end - last_start) as usize],
                    );
                }
                self.at = end;
                Ok(count)
            }
        }
        impl Seek for RepeatedVolume {
            fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
                match position {
                    SeekFrom::Start(at) => {
                        self.at = at;
                        Ok(at)
                    }
                    _ => Err(std::io::ErrorKind::InvalidInput.into()),
                }
            }
        }
        let mut data = vec![0; 64 * MIB as usize];
        for (index, object) in data.as_chunks_mut::<512>().0.iter_mut().enumerate() {
            object[..8].copy_from_slice(&32u64.to_le_bytes());
            if index % 128 == 0 {
                for (i, byte) in object[8..40].iter_mut().enumerate() {
                    *byte = (i as u8).wrapping_add(index as u8);
                }
            } else {
                object[8..40].fill(9);
            }
        }
        let data: Arc<[u8]> = data.into();
        let key = std::array::from_fn(|i| (i as u8).wrapping_mul(7));
        let mut last = [0; 40];
        last[..8].copy_from_slice(&32u64.to_le_bytes());
        last[8..].copy_from_slice(&key);
        let packets = vec![
            super::super::crypto::seal(&key, 1, &[99; 512]),
            super::super::crypto::seal(&key, 2, &[99; 512]),
        ];
        let length = 8455 * MIB;
        let workers = std::env::var("VRCS_TEST_SCAN_WORKERS")
            .ok()
            .map(|value| value.parse::<usize>().expect("scan worker count"))
            .unwrap_or(8);
        assert!((1..=8).contains(&workers));
        let readers = (0..workers)
            .map(|_| {
                Ntfs::scan_fixture(RepeatedVolume {
                    data: Arc::clone(&data),
                    at: 0,
                    length,
                    last,
                })
            })
            .collect();
        let extents = [Run {
            vcn: 0,
            lcn: Some(0),
            count: length / 512,
        }];
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        let mut progress = None;
        let found = scan_pagefile(readers, length, &extents, &packets, &stop, started, |p| {
            progress = Some(p)
        })
        .unwrap();
        assert_eq!(*found, key);
        let progress = progress.unwrap();
        assert_eq!(progress.scanned_bytes, length);
        println!(
            "Synthetic volume: {} MiB, {} workers, {:.3}s including reads/copies and cleanup, {} candidate authentications; excludes physical I/O and paging",
            length / MIB,
            progress.workers,
            started.elapsed().as_secs_f64(),
            progress.candidates_tested
        );
    }

    #[test]
    fn parallel_scan_finds_keys_crossing_worker_and_fragment_boundaries() {
        let key = std::array::from_fn(|i| i as u8 + 1);
        let packets = vec![
            super::super::crypto::seal(&key, 1, b"first payload"),
            super::super::crypto::seal(&key, 2, b"second payload"),
        ];
        let length = 2 * SCAN_CHUNK + 512;
        let mut disk = vec![0; length as usize + 4096];
        let mut object = 32u64.to_le_bytes().to_vec();
        object.extend(key);
        let split = SCAN_CHUNK as usize;
        disk[split - 20..split].copy_from_slice(&object[..20]);
        disk[split + 4096..split + 4096 + 20].copy_from_slice(&object[20..]);
        let disk: Arc<[u8]> = disk.into();
        let readers = || {
            (0..4)
                .map(|_| Ntfs::scan_fixture(Cursor::new(Arc::clone(&disk))))
                .collect()
        };
        let extents = [
            Run {
                vcn: 0,
                lcn: Some(0),
                count: SCAN_CHUNK / 512,
            },
            Run {
                vcn: SCAN_CHUNK / 512,
                lcn: Some(SCAN_CHUNK / 512 + 8),
                count: SCAN_CHUNK / 512 + 1,
            },
        ];
        let stop = AtomicBool::new(false);
        let mut last = None;
        let found = scan_pagefile(
            readers(),
            length,
            &extents,
            &packets,
            &stop,
            Instant::now() - Duration::from_millis(750),
            |p| last = Some(p),
        )
        .unwrap();
        assert_eq!(*found, key);
        let last = last.unwrap();
        assert_eq!(last.stage, "verified");
        assert_eq!(last.workers, 4);
        assert!(last.elapsed_ms >= 750 && last.scanned_bytes <= length);
        let mut corrupt = packets;
        corrupt[1][5] ^= 1;
        let error = scan_pagefile(
            readers(),
            length,
            &extents,
            &corrupt,
            &stop,
            Instant::now(),
            |p| assert!(p.scanned_bytes <= length),
        )
        .err()
        .unwrap();
        assert!(error.contains("No key authenticated"));
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            scan_pagefile(
                readers(),
                length,
                &extents,
                &corrupt,
                &stop,
                Instant::now(),
                |_| {}
            )
            .err()
            .unwrap(),
            "Player audio stopped"
        );
    }

    #[test]
    fn only_returns_keys_matching_multiple_current_packets_and_honors_cancel() {
        let key = std::array::from_fn(|i| i as u8 + 1);
        let packets = vec![
            super::super::crypto::seal(&key, 1, b"first payload"),
            super::super::crypto::seal(&key, 2, b"second payload"),
        ];
        let mut bytes = vec![99; 101];
        bytes.extend([32, 0, 0, 0, 0, 0, 0, 0]);
        bytes.extend(key);
        let stop = AtomicBool::new(false);
        assert_eq!(scan_bytes(&bytes, &packets, &stop).as_deref(), Some(&key));
        assert!(scan_bytes(&bytes[..bytes.len() - 1], &packets, &stop).is_none());
        stop.store(true, Ordering::Relaxed);
        assert!(scan_bytes(&bytes, &packets, &stop).is_none());
    }

    #[test]
    fn priority_chunk_mapping_visits_newly_grown_extents_first_without_gaps() {
        let total_chunks = 5u64;
        let priority_chunk = 3u64;
        let offsets: Vec<u64> = (0..total_chunks)
            .filter_map(|i| chunk_offset_for_logical_index(i, total_chunks, priority_chunk))
            .collect();
        assert_eq!(
            offsets,
            vec![
                3 * SCAN_CHUNK,
                4 * SCAN_CHUNK,
                0,
                SCAN_CHUNK,
                2 * SCAN_CHUNK
            ]
        );
        assert!(
            chunk_offset_for_logical_index(total_chunks, total_chunks, priority_chunk).is_none()
        );
    }

    #[test]
    fn resolves_relative_pagefile_paths_for_drive_device_and_volume_guid() {
        let dev = Some(r"\Device\HarddiskVolume3");
        let guid = Some(r"\\?\Volume{11111111-2222-3333-4444-555555555555}\");
        assert_eq!(
            relative_pagefile_path(r"\??\C:\pagefile.sys", "C:", dev, guid),
            Some(vec!["pagefile.sys".into()])
        );
        assert_eq!(
            relative_pagefile_path(r"\??\c:\Pagefile\Sub\pagefile.sys", "C:", dev, guid),
            Some(vec!["Pagefile".into(), "Sub".into(), "pagefile.sys".into()])
        );
        assert_eq!(
            relative_pagefile_path(
                r"\Device\HarddiskVolume3\分页文件\pagefile.sys",
                "C:",
                dev,
                guid
            ),
            Some(vec!["分页文件".into(), "pagefile.sys".into()])
        );
        assert_eq!(
            relative_pagefile_path(
                r"\??\Volume{11111111-2222-3333-4444-555555555555}\Swap\pagefile.sys",
                "C:",
                dev,
                guid
            ),
            Some(vec!["Swap".into(), "pagefile.sys".into()])
        );
        assert_eq!(
            relative_pagefile_path(r"\Device\HarddiskVolume30\pagefile.sys", "C:", dev, guid),
            None
        );
        assert_eq!(
            relative_pagefile_path(r"\??\D:\Pagefile\pagefile.sys", "C:", dev, guid),
            None
        );
        assert_eq!(
            relative_pagefile_path(r"\??\C:\..\pagefile.sys", "C:", dev, guid),
            None
        );
    }
}
