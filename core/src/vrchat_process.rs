//! Read-only discovery of the running VRChat process.
#[cfg(target_os = "linux")]
use crate::player_audio::helper::procfs;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "macos")]
use std::path::Path;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProcessIdentity {
    pub pid: u32,
    pub created: u64,
}

#[cfg(windows)]
pub(crate) fn identity(pid: u32) -> Result<ProcessIdentity, String> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .map_err(|e| e.to_string())?;
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let result =
        unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
    let _ = unsafe { CloseHandle(handle) };
    result.map_err(|e| e.to_string())?;
    if exited.dwLowDateTime != 0 || exited.dwHighDateTime != 0 {
        return Err("VRChat process exited".into());
    }
    Ok(ProcessIdentity {
        pid,
        created: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
    })
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn is_alive(owner: ProcessIdentity) -> bool {
    identity(owner.pid).ok() == Some(owner)
}

#[cfg(windows)]
pub(crate) fn game() -> Result<Option<(ProcessIdentity, PathBuf)>, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };

    unsafe {
        let snapshot =
            CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|e| e.to_string())?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let length = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            if matches_exe_name(&entry.szExeFile[..length], b"VRChat.exe")
                && let Ok(owner) = identity(entry.th32ProcessID)
            {
                found = Some(owner);
                break;
            }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        let Some(owner) = found else { return Ok(None) };
        // A process may exit between the snapshot and opening its image path.
        // Treat that as still waiting, rather than failing the armed capture.
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, owner.pid) else {
            return Ok(None);
        };
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        if result.is_err() && !is_alive(owner) {
            return Ok(None);
        }
        result.map_err(|e| e.to_string())?;
        Ok(Some((
            owner,
            PathBuf::from(String::from_utf16_lossy(&path[..length as usize])),
        )))
    }
}

#[cfg(windows)]
fn matches_exe_name(units: &[u16], expected: &[u8]) -> bool {
    units.len() == expected.len()
        && units
            .iter()
            .zip(expected)
            .all(|(&unit, &byte)| unit <= 0x7f && (unit as u8).eq_ignore_ascii_case(&byte))
}

#[cfg(target_os = "linux")]
pub(crate) fn game() -> Result<Option<(ProcessIdentity, PathBuf)>, String> {
    use std::io::{BufRead, BufReader};
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::{AtomicBool, Ordering};

    static EACCES_LOGGED: AtomicBool = AtomicBool::new(false);

    fn is_wrapper_name(name: &str) -> bool {
        let base = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .trim()
            .to_ascii_lowercase();
        matches!(
            base.as_str(),
            "reaper" | "wineserver" | "srt-bwrap" | "steam-launch-wrapper"
        ) || base.starts_with("pressure-vessel")
            || base.starts_with("steam-launch-wr")
    }

    fn contains_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
    }

    let my_uid = unsafe { libc::geteuid() };
    let mut found = None;
    let entries = fs::read_dir("/proc").map_err(|error| error.to_string())?;
    let mut line = Vec::with_capacity(256);
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == std::process::id()
            || entry
                .metadata()
                .ok()
                .is_none_or(|meta| meta.uid() != my_uid)
        {
            continue;
        }
        let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        if is_wrapper_name(&comm) {
            continue;
        }
        let cmdline = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let argv0 = cmdline.split(|&byte| byte == 0).next().unwrap_or_default();
        if is_wrapper_name(&String::from_utf8_lossy(argv0)) {
            continue;
        }
        if !comm.to_ascii_lowercase().contains("vrchat.exe")
            && !String::from_utf8_lossy(&cmdline)
                .to_ascii_lowercase()
                .contains("vrchat.exe")
        {
            continue;
        }
        let created = match procfs::starttime(pid) {
            Ok(created) => created,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    || error.raw_os_error() == Some(libc::ESRCH) =>
            {
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                if !EACCES_LOGGED.swap(true, Ordering::AcqRel) {
                    tracing::warn!(pid, %error, "Permission denied inspecting candidate VRChat process");
                }
                continue;
            }
            Err(error) => return Err(format!("Cannot read VRChat process: {error}")),
        };
        let owner = ProcessIdentity { pid, created };
        // The EAC launcher also has VRChat in its command line; only the
        // IL2CPP host maps GameAssembly.dll.
        let maps_file = match fs::File::open(format!("/proc/{pid}/maps")) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                if !EACCES_LOGGED.swap(true, Ordering::AcqRel) {
                    tracing::warn!(pid, %error, "Permission denied reading /proc maps for VRChat process");
                }
                continue;
            }
            Err(_) => continue,
        };
        let mut reader = BufReader::new(maps_file);
        let mut mapped_game_assembly = false;
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if contains_ascii_case_insensitive(&line, b"gameassembly.dll") {
                        mapped_game_assembly = true;
                        break;
                    }
                }
            }
        }
        if !mapped_game_assembly {
            continue;
        }
        if found.replace(owner).is_some() {
            return Err("More than one VRChat process is running; close the extra instance".into());
        }
    }
    Ok(found.map(|owner| (owner, executable(owner.pid))))
}

#[cfg(target_os = "linux")]
fn executable(pid: u32) -> PathBuf {
    fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default()
}

#[cfg(target_os = "linux")]
pub(crate) fn identity(pid: u32) -> Result<ProcessIdentity, String> {
    let created =
        procfs::starttime(pid).map_err(|error| format!("Cannot read VRChat process: {error}"))?;
    Ok(ProcessIdentity { pid, created })
}

#[cfg(target_os = "macos")]
const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;

#[cfg(target_os = "macos")]
#[repr(C)]
struct ProcFileInfo {
    fi_openflags: u32,
    fi_status: u32,
    fi_offset: libc::off_t,
    fi_type: i32,
    fi_guardflags: u32,
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct VnodeFdInfoWithPath {
    pfi: ProcFileInfo,
    pvip: libc::vnode_info_path,
}

#[cfg(target_os = "macos")]
fn c_char_slice_to_string(chars: &[libc::c_char]) -> String {
    let bytes = unsafe { std::slice::from_raw_parts(chars.as_ptr().cast::<u8>(), chars.len()) };
    let len = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..len]).into_owned()
}

#[cfg(target_os = "macos")]
fn proc_bsdinfo(pid: u32) -> Result<libc::proc_bsdinfo, String> {
    let pid_i32 = i32::try_from(pid).map_err(|_| "Invalid process ID".to_string())?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let expected = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let written = unsafe {
        libc::proc_pidinfo(
            pid_i32,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            expected,
        )
    };
    if written <= 0 {
        return Err(format!(
            "Cannot read VRChat process: {}",
            std::io::Error::last_os_error()
        ));
    }
    if written < expected {
        return Err("Cannot read VRChat process: incomplete proc_bsdinfo".into());
    }
    Ok(unsafe { info.assume_init() })
}

#[cfg(target_os = "macos")]
fn proc_resident_bytes(pid: u32) -> u64 {
    let Ok(pid_i32) = i32::try_from(pid) else {
        return 0;
    };
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let expected = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    let written = unsafe {
        libc::proc_pidinfo(
            pid_i32,
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            expected,
        )
    };
    if written < expected {
        return 0;
    }
    unsafe { info.assume_init() }.pti_resident_size
}

#[cfg(target_os = "macos")]
pub(crate) fn identity(pid: u32) -> Result<ProcessIdentity, String> {
    let info = proc_bsdinfo(pid)?;
    let created = info
        .pbi_start_tvsec
        .saturating_mul(1_000_000)
        .saturating_add(info.pbi_start_tvusec);
    Ok(ProcessIdentity { pid, created })
}

#[cfg(target_os = "macos")]
pub(crate) fn uid(pid: u32) -> Result<u32, String> {
    Ok(proc_bsdinfo(pid)?.pbi_uid)
}

#[cfg(target_os = "macos")]
pub(crate) fn parent_pid(pid: u32) -> Option<u32> {
    proc_bsdinfo(pid).ok().map(|info| info.pbi_ppid)
}

#[cfg(target_os = "macos")]
pub(crate) fn process_name(pid: u32) -> Option<String> {
    let info = proc_bsdinfo(pid).ok()?;
    let name = c_char_slice_to_string(&info.pbi_name);
    if !name.is_empty() {
        return Some(name);
    }
    let comm = c_char_slice_to_string(&info.pbi_comm);
    (!comm.is_empty()).then_some(comm)
}

#[cfg(target_os = "macos")]
pub(crate) fn executable_path(pid: u32) -> PathBuf {
    let Ok(pid_i32) = i32::try_from(pid) else {
        return PathBuf::new();
    };
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len =
        unsafe { libc::proc_pidpath(pid_i32, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    if len <= 0 {
        return PathBuf::new();
    }
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..len as usize]))
}

#[cfg(target_os = "macos")]
pub(crate) fn list_same_uid_pids() -> Result<Vec<u32>, String> {
    let initial_bytes = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if initial_bytes <= 0 {
        return Err(format!(
            "Cannot enumerate macOS processes: {}",
            std::io::Error::last_os_error()
        ));
    }
    let count = (initial_bytes as usize / std::mem::size_of::<libc::pid_t>()).saturating_add(128);
    let mut pids = vec![0 as libc::pid_t; count];
    let actual_bytes = unsafe {
        libc::proc_listallpids(
            pids.as_mut_ptr().cast(),
            (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int,
        )
    };
    if actual_bytes <= 0 {
        return Err(format!(
            "Cannot enumerate macOS processes: {}",
            std::io::Error::last_os_error()
        ));
    }
    let actual_count = (actual_bytes as usize / std::mem::size_of::<libc::pid_t>()).min(pids.len());
    let my_uid = unsafe { libc::geteuid() };
    let mut result = Vec::with_capacity(actual_count);
    for &pid in &pids[..actual_count] {
        if pid <= 0 {
            continue;
        }
        let pid_u32 = pid as u32;
        if let Ok(info) = proc_bsdinfo(pid_u32)
            && info.pbi_uid == my_uid
        {
            result.push(pid_u32);
        }
    }
    Ok(result)
}

#[cfg(target_os = "macos")]
fn parse_kern_procargs2(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() < std::mem::size_of::<i32>() {
        return None;
    }
    let argc = i32::from_ne_bytes(bytes[..4].try_into().ok()?);
    if argc <= 0 {
        return Some(Vec::new());
    }
    let mut cursor = 4usize;
    let exec_end = bytes[cursor..].iter().position(|&byte| byte == 0)?;
    cursor += exec_end + 1;
    while cursor < bytes.len() && bytes[cursor] == 0 {
        cursor += 1;
    }
    let mut args = Vec::with_capacity((argc as usize).min(64));
    for _ in 0..argc {
        if cursor >= bytes.len() {
            break;
        }
        let end = bytes[cursor..]
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(bytes.len() - cursor);
        args.push(String::from_utf8_lossy(&bytes[cursor..cursor + end]).into_owned());
        cursor += end + 1;
    }
    Some(args)
}

#[cfg(target_os = "macos")]
pub(crate) fn process_args(pid: u32) -> Option<Vec<String>> {
    let pid_i32 = i32::try_from(pid).ok()?;
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid_i32];
    let mut size: libc::size_t = 0;
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } != 0
        || size == 0
    {
        return None;
    }
    let mut buffer = vec![0u8; size];
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    buffer.truncate(size);
    parse_kern_procargs2(&buffer)
}

#[cfg(target_os = "macos")]
pub(crate) fn open_vnode_paths(pid: u32) -> Vec<PathBuf> {
    let Ok(pid_i32) = i32::try_from(pid) else {
        return Vec::new();
    };
    let required =
        unsafe { libc::proc_pidinfo(pid_i32, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if required <= 0 {
        return Vec::new();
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
            (fds.len() * fd_size) as libc::c_int,
        )
    };
    if written <= 0 {
        return Vec::new();
    }
    let actual = (written as usize / fd_size).min(fds.len());
    let expected = std::mem::size_of::<VnodeFdInfoWithPath>() as libc::c_int;
    let mut paths = Vec::new();
    for fd in &fds[..actual] {
        if fd.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut info = std::mem::MaybeUninit::<VnodeFdInfoWithPath>::zeroed();
        let len = unsafe {
            libc::proc_pidfdinfo(
                pid_i32,
                fd.proc_fd,
                PROC_PIDFDVNODEPATHINFO,
                info.as_mut_ptr().cast(),
                expected,
            )
        };
        if len < expected {
            continue;
        }
        let info = unsafe { info.assume_init() };
        let raw_path = unsafe {
            std::slice::from_raw_parts(
                info.pvip.vip_path.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&info.pvip.vip_path),
            )
        };
        let nul = raw_path
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(raw_path.len());
        if nul == 0 {
            continue;
        }
        use std::os::unix::ffi::OsStrExt;
        paths.push(PathBuf::from(std::ffi::OsStr::from_bytes(&raw_path[..nul])));
    }
    paths
}

#[cfg(target_os = "macos")]
fn is_excluded_wrapper(token: &str) -> bool {
    let base = token
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(token)
        .trim()
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "obelisk"
            | "obelisk fx"
            | "wineserver"
            | "reaper"
            | "steam"
            | "steam.exe"
            | "start.exe"
            | "launch.exe"
            | "eac_launcher"
            | "start_protected_game"
            | "start_protected_game.exe"
            | "unitycrashhandler"
            | "unitycrashhandler64.exe"
            | "crashhandler"
    ) || base.contains("easyanticheat")
        || base.starts_with("start_protected_game")
        || base.starts_with("unitycrashhandler")
}

#[cfg(target_os = "macos")]
fn is_vrchat_candidate(name: &str, exe: &Path, args: &[String]) -> bool {
    if is_excluded_wrapper(name) {
        return false;
    }
    let exe_str = exe.to_string_lossy();
    if is_excluded_wrapper(&exe_str) {
        return false;
    }
    if let Some(argv0) = args.first()
        && is_excluded_wrapper(argv0)
    {
        return false;
    }
    if args.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower.contains("start_protected_game")
            || lower.contains("easyanticheat")
            || lower.contains("unitycrashhandler")
            || lower.ends_with("\\launch.exe")
            || lower.ends_with("/launch.exe")
    }) {
        return false;
    }
    name.to_ascii_lowercase().contains("vrchat.exe")
        || exe_str.to_ascii_lowercase().contains("vrchat.exe")
        || args
            .iter()
            .any(|arg| arg.to_ascii_lowercase().contains("vrchat.exe"))
}

#[cfg(target_os = "macos")]
fn is_fexdarwin_process(name: &str, exe: &Path) -> bool {
    let matches_base = |s: &str| {
        s.rsplit(['/', '\\'])
            .next()
            .unwrap_or(s)
            .to_ascii_lowercase()
            .starts_with("fexdarwin")
    };
    matches_base(name) || matches_base(&exe.to_string_lossy())
}

#[cfg(target_os = "macos")]
fn vrchat_file_marker(paths: &[PathBuf]) -> Option<String> {
    let mut game_assembly = None;
    for path in paths {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        if lower.contains("output_log_") && lower.ends_with(".txt") {
            return Some(lower);
        }
        if game_assembly.is_none() && lower.contains("gameassembly.dll") {
            game_assembly = Some(lower);
        }
    }
    game_assembly
}

#[cfg(target_os = "macos")]
fn select_best_fexdarwin(
    entries: Vec<(ProcessIdentity, PathBuf, String, u64)>,
) -> Vec<(ProcessIdentity, PathBuf)> {
    let mut by_marker: std::collections::BTreeMap<String, (ProcessIdentity, PathBuf, u64)> =
        std::collections::BTreeMap::new();
    for (owner, exe, marker, rss) in entries {
        match by_marker.get(&marker) {
            Some((_, _, best_rss)) if *best_rss >= rss => {}
            _ => {
                by_marker.insert(marker, (owner, exe, rss));
            }
        }
    }
    by_marker
        .into_values()
        .map(|(owner, exe, _)| (owner, exe))
        .collect()
}

#[cfg(target_os = "macos")]
pub(crate) fn game() -> Result<Option<(ProcessIdentity, PathBuf)>, String> {
    let self_pid = std::process::id();
    let mut candidates = Vec::new();
    let mut fex_candidates = Vec::new();
    for pid in list_same_uid_pids()? {
        if pid == self_pid {
            continue;
        }
        let Ok(owner) = identity(pid) else {
            continue;
        };
        let name = process_name(pid).unwrap_or_default();
        let exe = executable_path(pid);
        let args = process_args(pid).unwrap_or_default();
        if is_vrchat_candidate(&name, &exe, &args) {
            candidates.push((owner, exe));
        } else if is_fexdarwin_process(&name, &exe)
            && let Some(marker) = vrchat_file_marker(&open_vnode_paths(pid))
        {
            fex_candidates.push((owner, exe, marker, proc_resident_bytes(pid)));
        }
    }
    candidates.extend(select_best_fexdarwin(fex_candidates));
    if candidates.is_empty() {
        return Ok(None);
    }
    if candidates.len() > 1 {
        let opened_vrchat: Vec<_> = candidates
            .iter()
            .filter(|(owner, _)| {
                open_vnode_paths(owner.pid).into_iter().any(|path| {
                    let lower = path.to_string_lossy().to_ascii_lowercase();
                    lower.contains("gameassembly.dll")
                        || lower.contains("vrchat_data")
                        || (lower.contains("output_log_") && lower.ends_with(".txt"))
                })
            })
            .cloned()
            .collect();
        if !opened_vrchat.is_empty() {
            candidates = opened_vrchat;
        }
    }
    if candidates.len() > 1 {
        return Err("More than one VRChat process is running; close the extra instance".into());
    }
    Ok(candidates.into_iter().next())
}

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;

    #[test]
    fn parses_kern_procargs2_layout_and_recognizes_obelisk_vrchat_candidates() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&3_i32.to_ne_bytes());
        raw.extend_from_slice(b"/Applications/Obelisk.app/Contents/MacOS/fexdarwin\0\0\0");
        raw.extend_from_slice(b"fexdarwin\0");
        raw.extend_from_slice(b"/path/to/wine64-preloader\0");
        raw.extend_from_slice(
            b"C:\\Program Files (x86)\\Steam\\steamapps\\common\\VRChat\\VRChat.exe\0",
        );

        let args = parse_kern_procargs2(&raw).unwrap();
        assert_eq!(args.len(), 3);
        assert!(is_vrchat_candidate(
            "fexdarwin",
            Path::new("/Applications/Obelisk.app/Contents/MacOS/fexdarwin"),
            &args
        ));
        assert!(!is_vrchat_candidate(
            "wineserver",
            Path::new("/usr/local/bin/wineserver"),
            &[String::from("VRChat.exe")]
        ));
        assert!(!is_vrchat_candidate(
            "fexdarwin",
            Path::new("/Applications/Obelisk.app/Contents/MacOS/fexdarwin"),
            &[
                String::from("fexdarwin"),
                String::from("C:\\Program Files (x86)\\VRChat\\start_protected_game.exe"),
                String::from("VRChat.exe"),
            ]
        ));
    }

    #[test]
    fn selects_highest_rss_fexdarwin_per_vrchat_marker() {
        let wineserver = ProcessIdentity {
            pid: 100,
            created: 1,
        };
        let game = ProcessIdentity {
            pid: 200,
            created: 2,
        };
        let exe = PathBuf::from("/Voile/linux/engine/fexdarwin-run");
        let selected = select_best_fexdarwin(vec![
            (wineserver, exe.clone(), "output_log_1.txt".into(), 20_000),
            (game, exe, "output_log_1.txt".into(), 800_000),
        ]);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].0, game);
    }

    #[test]
    fn reads_current_process_identity_and_open_vnode_paths() {
        let pid = std::process::id();
        let owner = identity(pid).unwrap();
        assert!(is_alive(owner));
        let temp = tempfile::NamedTempFile::new().unwrap();
        let canonical = temp.path().canonicalize().unwrap();
        let opened = open_vnode_paths(pid);
        assert!(
            opened
                .iter()
                .any(|path| path.canonicalize().ok().as_ref() == Some(&canonical)),
            "expected open tempfile {} in {:?}",
            canonical.display(),
            opened
        );
    }
}
