//! Read only lifecycle markers from the current VRChat process's output log.
//! World names are emitted only as the parsed room label; account IDs and the
//! rest of the log contents stay inside this module.
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use vrchat_output_log::{LogEvent, LogLine, recognize};

const READ_CHUNK: u64 = 1024 * 1024;
const MAX_STARTUP_BACKWARD_CHUNKS: usize = 16;
const LINE_LIMIT: usize = 4096;

pub(super) struct WorldWatcher {
    directory: PathBuf,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pid: Option<u32>,
    error: Option<String>,
    started: SystemTime,
    file: Option<File>,
    dir_modified: Option<SystemTime>,
    path: Option<PathBuf>,
    offset: u64,
    search_end: Option<u64>,
    name_search_end: Option<u64>,
    meta_search_end: Option<u64>,
    partial: Vec<u8>,
    ready: bool,
    caught_up: bool,
    identity_stamp: Option<(u64, u64)>,
    world_stamp: Option<(u64, u64)>,
    world_name: Option<String>,
    world_region: Option<String>,
    instance_access: Option<String>,
    application_quit: bool,
    quit_emitted: bool,
}

impl WorldWatcher {
    #[cfg(windows)]
    pub(super) fn for_process(owner: crate::vrchat_process::ProcessIdentity) -> Self {
        let directory = windows_vrchat_log_directory();
        let ticks = owner.created.saturating_sub(116_444_736_000_000_000);
        Self::new(
            directory,
            SystemTime::UNIX_EPOCH + Duration::from_nanos(ticks.saturating_mul(100)),
        )
    }

    #[cfg(target_os = "linux")]
    pub(super) fn for_process(owner: crate::vrchat_process::ProcessIdentity) -> Self {
        let mut watcher = Self::new(PathBuf::new(), linux_process_start(owner.created));
        watcher.pid = Some(owner.pid);
        watcher
    }

    #[cfg(target_os = "macos")]
    pub(super) fn for_process(owner: crate::vrchat_process::ProcessIdentity) -> Self {
        let started = SystemTime::UNIX_EPOCH + Duration::from_micros(owner.created);
        let mut watcher = Self::new(PathBuf::new(), started);
        watcher.pid = Some(owner.pid);
        watcher
    }

    fn new(directory: PathBuf, started: SystemTime) -> Self {
        Self {
            directory,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            pid: None,
            error: None,
            started,
            file: None,
            dir_modified: None,
            path: None,
            offset: 0,
            search_end: None,
            name_search_end: None,
            meta_search_end: None,
            partial: Vec::new(),
            ready: false,
            caught_up: false,
            identity_stamp: None,
            world_stamp: None,
            world_name: None,
            world_region: None,
            instance_access: None,
            application_quit: false,
            quit_emitted: false,
        }
    }

    pub fn poll(&mut self) -> bool {
        self.error = match self.refresh() {
            Ok(()) => None,
            Err(error) => {
                self.ready = false;
                self.file = None;
                self.dir_modified = None;
                Some(format!("Cannot read the current VRChat world log: {error}"))
            }
        };
        self.ready && self.caught_up
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn world_name(&self) -> Option<&str> {
        self.world_name.as_deref()
    }

    pub fn world_region(&self) -> Option<&str> {
        self.world_region.as_deref()
    }

    pub fn instance_access(&self) -> Option<&str> {
        self.instance_access.as_deref()
    }

    pub fn take_application_quit(&mut self) -> bool {
        if self.application_quit && !self.quit_emitted {
            self.quit_emitted = true;
            true
        } else {
            false
        }
    }

    /// Cache identity only while the same process, room and membership remain.
    /// Byte position distinguishes repeated joins with identical timestamp/name.
    pub fn room_token(&self) -> Option<u64> {
        self.stamp_token(self.identity_stamp)
    }

    /// Stable across player join/leave events within the same joined world.
    pub fn world_session_token(&self) -> Option<u64> {
        self.stamp_token(self.world_stamp)
    }

    fn stamp_token(&self, stamp: Option<(u64, u64)>) -> Option<u64> {
        if !self.ready || !self.caught_up {
            return None;
        }
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.path.as_ref()?.hash(&mut hash);
        stamp?.hash(&mut hash);
        Some(hash.finish())
    }

    fn refresh(&mut self) -> std::io::Result<()> {
        let earliest = self
            .started
            .checked_sub(Duration::from_secs(2))
            .unwrap_or(self.started);
        #[cfg(target_os = "linux")]
        if self.path.is_none()
            && let Some(pid) = self.pid
        {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default();
            let env_dir = || {
                let environment = fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
                linux_log_directory(&environment, &home, earliest)
            };
            self.directory = linux_proc_fd_log_directory(pid, earliest)
                .or_else(env_dir)
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "waiting for an output_log in the target Wine/Proton prefix",
                    )
                })?;
        }
        #[cfg(target_os = "macos")]
        if self.path.is_none()
            && let Some(pid) = self.pid
        {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default();
            self.directory = macos_proc_fd_log_directory(pid, earliest)
                .or_else(|| macos_obelisk_log_directory(&home, earliest))
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "waiting for an output_log in the target VRChat prefix",
                    )
                })?;
        }
        let dir_modified = fs::metadata(&self.directory)?.modified().ok();
        let mut path_changed = false;
        if self.file.is_none() || dir_modified.is_none() || dir_modified != self.dir_modified {
            let newest = fs::read_dir(&self.directory)?
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if !name.starts_with("output_log_") || !name.ends_with(".txt") {
                        return None;
                    }
                    let metadata = entry.metadata().ok()?;
                    let created = metadata.created().or_else(|_| metadata.modified()).ok()?;
                    (metadata.is_file() && created >= earliest).then(|| (created, entry.path()))
                })
                .max_by_key(|(created, _)| *created)
                .map(|(_, path)| path);
            let Some(path) = newest else {
                self.file = None;
                self.path = None;
                self.dir_modified = dir_modified;
                self.ready = false;
                self.identity_stamp = None;
                self.world_stamp = None;
                self.world_name = None;
                self.world_region = None;
                self.instance_access = None;
                self.name_search_end = None;
                self.meta_search_end = None;
                self.application_quit = false;
                self.quit_emitted = false;
                return Ok(());
            };
            path_changed = self.path.as_ref() != Some(&path);
            if path_changed || self.file.is_none() {
                let mut options = OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(7);
                }
                self.file = Some(options.open(&path)?);
                self.path = Some(path);
            }
            self.dir_modified = dir_modified;
        }
        let file = self.file.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "VRChat log file missing")
        })?;
        let length = file.metadata()?.len();
        if path_changed || length < self.offset {
            self.identity_stamp = None;
            self.world_stamp = None;
            self.offset = length;
            self.search_end = Some(length);
            self.name_search_end = Some(length);
            self.meta_search_end = Some(length);
            self.partial.clear();
            self.ready = false;
            self.world_name = None;
            self.world_region = None;
            self.instance_access = None;
            self.application_quit = false;
            self.quit_emitted = false;
        }
        if length > self.offset {
            let bytes = read_range(file, self.offset, (length - self.offset).min(READ_CHUNK))?;
            self.offset += bytes.len() as u64;
            self.partial.extend(bytes);
            if let Some(end) = self.partial.iter().rposition(|byte| *byte == b'\n') {
                let base = self.offset - self.partial.len() as u64;
                let scan = scan_chunk(
                    &self.partial[..=end],
                    base,
                    ScanNeed {
                        quit: !self.application_quit,
                        identity: true,
                        world: true,
                        ready: true,
                        name: true,
                        meta: true,
                    },
                );
                if scan.application_quit {
                    self.application_quit = true;
                }
                keep_latest_stamp(&mut self.identity_stamp, scan.identity_stamp);
                keep_latest_stamp(&mut self.world_stamp, scan.world_stamp);
                if let Some(ready) = scan.ready {
                    self.ready = ready;
                    self.search_end = None;
                }
                if let Some(update) = scan.name_update {
                    self.world_name = update.into_name();
                    self.name_search_end = None;
                }
                if let Some(update) = scan.meta_update {
                    apply_meta_update(&mut self.world_region, &mut self.instance_access, update);
                    self.meta_search_end = None;
                }
                self.partial.drain(..=end);
            }
            if self.partial.len() > LINE_LIMIT {
                self.partial.clear();
            }
        }
        for _ in 0..MAX_STARTUP_BACKWARD_CHUNKS {
            if self.search_end.is_none()
                && self.name_search_end.is_none()
                && self.meta_search_end.is_none()
            {
                break;
            }
            let mut reused_chunk: Option<(u64, Vec<u8>)> = None;
            let mut scanned_name_for_end = false;
            let mut scanned_meta_for_end = false;
            if let Some(end) = self.search_end {
                let begin = end.saturating_sub(READ_CHUNK);
                // Overlap covers a marker line split across backwards read blocks.
                let overlap = begin.saturating_sub(LINE_LIMIT as u64);
                let bytes = read_range(file, overlap, end - overlap)?;
                let want_name = self.name_search_end == Some(end);
                let want_meta = self.meta_search_end == Some(end);
                let scan = scan_chunk(
                    &bytes,
                    overlap,
                    ScanNeed {
                        quit: end == length && self.partial.is_empty() && !self.application_quit,
                        identity: true,
                        world: true,
                        ready: true,
                        name: want_name,
                        meta: want_meta,
                    },
                );
                if scan.application_quit {
                    self.application_quit = true;
                }
                keep_latest_stamp(&mut self.identity_stamp, scan.identity_stamp);
                keep_latest_stamp(&mut self.world_stamp, scan.world_stamp);
                if let Some(ready) = scan.ready {
                    self.ready = ready;
                    self.search_end = None;
                } else {
                    self.search_end = (begin > 0).then_some(begin);
                }
                if want_name {
                    scanned_name_for_end = true;
                    if let Some(update) = scan.name_update {
                        self.world_name = update.into_name();
                        self.name_search_end = None;
                    } else {
                        self.name_search_end = (begin > 0).then_some(begin);
                    }
                }
                if want_meta {
                    scanned_meta_for_end = true;
                    if let Some(update) = scan.meta_update {
                        apply_meta_update(
                            &mut self.world_region,
                            &mut self.instance_access,
                            update,
                        );
                        self.meta_search_end = None;
                    } else {
                        self.meta_search_end = (begin > 0).then_some(begin);
                    }
                }
                if end == length && self.partial.is_empty() {
                    if let Some(at) = bytes.iter().rposition(|byte| *byte == b'\n') {
                        if bytes.len() - at <= LINE_LIMIT {
                            self.partial.extend_from_slice(&bytes[at + 1..]);
                        }
                    } else if bytes.len() <= LINE_LIMIT {
                        self.partial.extend_from_slice(&bytes);
                    }
                }
                reused_chunk = Some((end, bytes));
            }
            if !scanned_name_for_end && let Some(end) = self.name_search_end {
                let begin = end.saturating_sub(READ_CHUNK);
                let fetched;
                let bytes = match &reused_chunk {
                    Some((cached_end, bytes)) if *cached_end == end => bytes.as_slice(),
                    _ => {
                        // Overlap covers a name line split across backwards read blocks.
                        let overlap = begin.saturating_sub(LINE_LIMIT as u64);
                        fetched = read_range(file, overlap, end - overlap)?;
                        fetched.as_slice()
                    }
                };
                if let Some(update) = latest_name_update(bytes) {
                    self.world_name = update.into_name();
                    self.name_search_end = None;
                } else {
                    self.name_search_end = (begin > 0).then_some(begin);
                }
            }
            if !scanned_meta_for_end && let Some(end) = self.meta_search_end {
                let begin = end.saturating_sub(READ_CHUNK);
                let fetched;
                let bytes = match &reused_chunk {
                    Some((cached_end, bytes)) if *cached_end == end => bytes.as_slice(),
                    _ => {
                        let overlap = begin.saturating_sub(LINE_LIMIT as u64);
                        fetched = read_range(file, overlap, end - overlap)?;
                        fetched.as_slice()
                    }
                };
                if let Some(update) = latest_meta_update(bytes) {
                    apply_meta_update(&mut self.world_region, &mut self.instance_access, update);
                    self.meta_search_end = None;
                } else {
                    self.meta_search_end = (begin > 0).then_some(begin);
                }
            }
        }
        // Catch up to the log's current end before treating an older marker as ready.
        self.caught_up = self.offset >= length;
        Ok(())
    }
}

fn apply_meta_update(
    world_region: &mut Option<String>,
    instance_access: &mut Option<String>,
    update: InstanceMetaUpdate,
) {
    match update {
        InstanceMetaUpdate::Meta { region, access } => {
            *world_region = region;
            *instance_access = access;
        }
        InstanceMetaUpdate::Clear => {
            *world_region = None;
            *instance_access = None;
        }
    }
}

#[cfg(windows)]
fn windows_vrchat_log_directory() -> PathBuf {
    known_local_app_data_low()
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join("AppData").join("LocalLow"))
        })
        .unwrap_or_default()
        .join("VRChat")
        .join("VRChat")
}

#[cfg(windows)]
fn known_local_app_data_low() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::core::{GUID, HRESULT, PWSTR};

    const FOLDERID_LOCAL_APP_DATA_LOW: GUID =
        GUID::from_u128(0xa520a1a4_1780_4ff6_bd18_167343c5af16);
    type FnGetKnownFolderPath =
        unsafe extern "system" fn(*const GUID, u32, HANDLE, *mut PWSTR) -> HRESULT;

    let system = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let library = unsafe { libloading::Library::new(system.join("System32/shell32.dll")) }.ok()?;
    let func: libloading::Symbol<'_, FnGetKnownFolderPath> =
        unsafe { library.get(c"SHGetKnownFolderPath") }.ok()?;
    let mut raw_path = PWSTR::null();
    let hr = unsafe {
        func(
            &FOLDERID_LOCAL_APP_DATA_LOW,
            0,
            HANDLE::default(),
            &mut raw_path,
        )
    };
    if hr.is_err() || raw_path.is_null() {
        if !raw_path.is_null() {
            unsafe { CoTaskMemFree(Some(raw_path.as_ptr().cast())) };
        }
        return None;
    }
    let slice = unsafe { raw_path.as_wide() };
    let path = PathBuf::from(OsString::from_wide(slice));
    unsafe { CoTaskMemFree(Some(raw_path.as_ptr().cast())) };
    Some(path)
}

#[cfg(target_os = "linux")]
fn linux_proc_fd_log_directory(pid: u32, earliest: SystemTime) -> Option<PathBuf> {
    let entries = fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let target = fs::read_link(entry.path()).ok()?;
            let name = target.file_name()?.to_str()?;
            if !name.starts_with("output_log_") || !name.ends_with(".txt") {
                return None;
            }
            let metadata = fs::metadata(&target).ok()?;
            if !metadata.is_file() {
                return None;
            }
            let created = metadata.created().or_else(|_| metadata.modified()).ok()?;
            (created >= earliest).then(|| Some((created, target.parent()?.to_path_buf())))?
        })
        .max_by_key(|(created, _)| *created)
        .map(|(_, directory)| directory)
}

#[cfg(target_os = "linux")]
fn parse_vdf_library_paths(contents: &str) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for line in contents.lines() {
        let mut tokens = Vec::new();
        let mut rest = line.trim();
        while let Some(start) = rest.find('"') {
            rest = &rest[start + 1..];
            let Some(end) = rest.find('"') else {
                break;
            };
            tokens.push(&rest[..end]);
            rest = &rest[end + 1..];
        }
        if tokens.len() >= 2 && tokens[0].eq_ignore_ascii_case("path") && !tokens[1].is_empty() {
            let path = tokens[1].replace("\\\\", "\\");
            libraries.push(PathBuf::from(path));
        }
    }
    libraries
}

#[cfg(target_os = "linux")]
fn linux_log_directory(
    environment: &[u8],
    home: &std::path::Path,
    earliest: SystemTime,
) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    let variable = |name: &[u8]| {
        environment
            .split(|byte| *byte == 0)
            .find_map(|value| value.strip_prefix(name))
            .map(|value| PathBuf::from(std::ffi::OsStr::from_bytes(value)))
            .filter(|path| path.is_absolute())
    };
    let flatpak_id = environment
        .split(|byte| *byte == 0)
        .find_map(|value| value.strip_prefix(b"FLATPAK_ID="))
        .and_then(|value| std::str::from_utf8(value).ok())
        .filter(|id| !id.is_empty() && !id.contains('/') && !id.contains(".."));
    let mut prefixes = Vec::new();
    let push_unique = |prefixes: &mut Vec<PathBuf>, candidate: PathBuf| {
        if !prefixes.contains(&candidate) {
            prefixes.push(candidate);
        }
    };
    let push_prefix = |prefixes: &mut Vec<PathBuf>, prefix: PathBuf| {
        if let (Some(app_id), Ok(relative)) = (flatpak_id, prefix.strip_prefix(home)) {
            push_unique(prefixes, home.join(".var/app").join(app_id).join(relative));
        }
        push_unique(prefixes, prefix);
    };
    if let Some(prefix) = variable(b"WINEPREFIX=") {
        push_prefix(&mut prefixes, prefix);
    }
    if let Some(prefix) = variable(b"STEAM_COMPAT_DATA_PATH=").map(|path| path.join("pfx")) {
        push_prefix(&mut prefixes, prefix);
    }
    if let Some(prefix) = variable(b"STEAM_COMPAT_INSTALL_PATH=")
        .and_then(|path| Some(path.parent()?.parent()?.join("compatdata/438100/pfx")))
    {
        push_prefix(&mut prefixes, prefix);
    }
    // Only fall back to default Steam/Snap/Flatpak/libraryfolders.vdf prefixes
    // when no explicit prefix env var targeted this VRChat process.
    if prefixes.is_empty() {
        let steam_roots = [
            home.join(".steam/steam"),
            home.join(".local/share/Steam"),
            home.join("snap/steam/common/.local/share/Steam"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        ];
        for root in &steam_roots {
            push_unique(&mut prefixes, root.join("steamapps/compatdata/438100/pfx"));
            for vdf_rel in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
                if let Ok(contents) = fs::read_to_string(root.join(vdf_rel)) {
                    for lib in parse_vdf_library_paths(&contents) {
                        push_unique(&mut prefixes, lib.join("steamapps/compatdata/438100/pfx"));
                    }
                }
            }
        }
    }
    prefixes
        .iter()
        .flat_map(|prefix| {
            fs::read_dir(prefix.join("drive_c/users"))
                .into_iter()
                .flatten()
        })
        .filter_map(Result::ok)
        .filter_map(|user| {
            let directory = user.path().join("AppData/LocalLow/VRChat/VRChat");
            let latest = fs::read_dir(&directory)
                .ok()?
                .filter_map(Result::ok)
                .filter(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("output_log_") && name.ends_with(".txt")
                })
                .filter_map(|entry| entry.metadata().ok())
                .filter(|metadata| metadata.is_file())
                .filter_map(|metadata| metadata.created().or_else(|_| metadata.modified()).ok())
                .filter(|created| *created >= earliest)
                .max()?;
            Some((latest, directory))
        })
        .max_by_key(|(latest, _)| *latest)
        .map(|(_, directory)| directory)
}

#[cfg(target_os = "linux")]
fn linux_process_start(created: u64) -> SystemTime {
    let seconds = fs::read_to_string("/proc/stat").ok().and_then(|stat| {
        stat.lines()
            .find_map(|line| line.strip_prefix("btime "))
            .and_then(|value| value.trim().parse::<u64>().ok())
    });
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let hz = u64::try_from(hz).unwrap_or(100).max(1);
    seconds
        .map(|seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds + created / hz))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(target_os = "macos")]
fn latest_vrchat_log_timestamp(
    directory: &std::path::Path,
    earliest: SystemTime,
) -> Option<SystemTime> {
    fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("output_log_") && name.ends_with(".txt")
        })
        .filter_map(|entry| entry.metadata().ok())
        .filter(|metadata| metadata.is_file())
        .filter_map(|metadata| metadata.created().or_else(|_| metadata.modified()).ok())
        .filter(|created| *created >= earliest)
        .max()
}

#[cfg(target_os = "macos")]
fn macos_proc_fd_log_directory(pid: u32, earliest: SystemTime) -> Option<PathBuf> {
    crate::vrchat_process::open_vnode_paths(pid)
        .into_iter()
        .filter_map(|target| {
            let name = target.file_name()?.to_str()?;
            if !name.starts_with("output_log_") || !name.ends_with(".txt") {
                return None;
            }
            let metadata = fs::metadata(&target).ok()?;
            if !metadata.is_file() {
                return None;
            }
            let created = metadata.created().or_else(|_| metadata.modified()).ok()?;
            (created >= earliest).then(|| Some((created, target.parent()?.to_path_buf())))?
        })
        .max_by_key(|(created, _)| *created)
        .map(|(_, directory)| directory)
}

#[cfg(target_os = "macos")]
fn push_unique_path(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.contains(&candidate) {
        paths.push(candidate);
    }
}

#[cfg(target_os = "macos")]
fn collect_wine_prefix_users(paths: &mut Vec<PathBuf>, prefix_root: &std::path::Path) {
    if let Ok(users) = fs::read_dir(prefix_root.join("drive_c/users")) {
        for user in users.flatten() {
            push_unique_path(paths, user.path().join("AppData/LocalLow/VRChat/VRChat"));
        }
    }
}

#[cfg(target_os = "macos")]
fn scan_obelisk_root(paths: &mut Vec<PathBuf>, root: &std::path::Path) {
    if let Ok(prefixes) = fs::read_dir(root.join("Prefixes")) {
        for prefix in prefixes.flatten() {
            collect_wine_prefix_users(paths, &prefix.path().join("prefix"));
            collect_wine_prefix_users(paths, &prefix.path());
        }
    }
}

#[cfg(target_os = "macos")]
fn macos_obelisk_log_directory(home: &std::path::Path, earliest: SystemTime) -> Option<PathBuf> {
    let app_support = home.join("Library/Application Support");
    let mut candidate_dirs = Vec::new();

    scan_obelisk_root(
        &mut candidate_dirs,
        &app_support.join("com.zagrios.obelisk"),
    );
    if let Ok(entries) = fs::read_dir(&app_support) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains("obelisk") {
                scan_obelisk_root(&mut candidate_dirs, &entry.path());
            }
        }
    }
    push_unique_path(&mut candidate_dirs, app_support.join("VRChat/VRChat"));

    if let Ok(bottles) = fs::read_dir(app_support.join("CrossOver/Bottles")) {
        for bottle in bottles.flatten() {
            collect_wine_prefix_users(&mut candidate_dirs, &bottle.path());
        }
    }
    if let Ok(bottles) =
        fs::read_dir(home.join("Library/Containers/com.isaacmarovitz.Whisky/Bottles"))
    {
        for bottle in bottles.flatten() {
            collect_wine_prefix_users(&mut candidate_dirs, &bottle.path());
        }
    }

    candidate_dirs
        .into_iter()
        .filter_map(|directory| {
            latest_vrchat_log_timestamp(&directory, earliest).map(|latest| (latest, directory))
        })
        .max_by_key(|(latest, _)| *latest)
        .map(|(_, directory)| directory)
}

fn read_range(file: &mut File, offset: u64, length: u64) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut bytes)?;
    Ok(bytes)
}

enum NameUpdate {
    Name(String),
    Clear,
}

impl NameUpdate {
    fn into_name(self) -> Option<String> {
        match self {
            Self::Name(name) => Some(name),
            Self::Clear => None,
        }
    }
}

enum InstanceMetaUpdate {
    Meta {
        region: Option<String>,
        access: Option<String>,
    },
    Clear,
}

fn parse_instance_meta(line: &LogLine<'_>, event: Option<&LogEvent>) -> Option<InstanceMetaUpdate> {
    if matches!(event, Some(LogEvent::InstanceLeft)) {
        return Some(InstanceMetaUpdate::Clear);
    }
    if line.tag != Some("Behaviour") {
        return None;
    }
    let rest = line.message.strip_prefix("Joining wrld_")?;
    let token = rest.split_whitespace().next()?;
    let (_, descriptor) = token.split_once(':')?;
    let mut region: Option<String> = None;
    let mut access = "public";
    let mut is_private = false;
    let mut can_request_invite = false;
    for part in descriptor.split('~').skip(1) {
        if let Some(raw_region) = part
            .strip_prefix("region(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let clean: String = raw_region
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(16)
                .collect::<String>()
                .to_ascii_lowercase();
            if !clean.is_empty() {
                region = Some(clean);
            }
        } else if part.starts_with("hidden(") {
            access = "friends_plus";
        } else if part.starts_with("friends(") {
            access = "friends";
        } else if part.starts_with("private(") {
            is_private = true;
        } else if part == "canRequestInvite" {
            can_request_invite = true;
        } else if part.starts_with("group(") {
            access = "group";
        }
    }
    if is_private {
        access = if can_request_invite {
            "invite_plus"
        } else {
            "invite"
        };
    }
    Some(InstanceMetaUpdate::Meta {
        region,
        access: Some(access.to_owned()),
    })
}

fn parse_line(line: &[u8]) -> Option<LogLine<'_>> {
    if line.len() > LINE_LIMIT {
        return None;
    }
    LogLine::parse(std::str::from_utf8(line).ok()?)
}

#[derive(Clone, Copy)]
struct ScanNeed {
    quit: bool,
    identity: bool,
    world: bool,
    ready: bool,
    name: bool,
    meta: bool,
}

struct ScanResult {
    application_quit: bool,
    identity_stamp: Option<(u64, u64)>,
    world_stamp: Option<(u64, u64)>,
    ready: Option<bool>,
    name_update: Option<NameUpdate>,
    meta_update: Option<InstanceMetaUpdate>,
}

fn line_stamp(offset: u64, line: &[u8]) -> (u64, u64) {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    line.hash(&mut hash);
    (offset, hash.finish())
}

fn scan_chunk(bytes: &[u8], base: u64, mut need: ScanNeed) -> ScanResult {
    let mut result = ScanResult {
        application_quit: false,
        identity_stamp: None,
        world_stamp: None,
        ready: None,
        name_update: None,
        meta_update: None,
    };
    let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        return result;
    };
    let mut offset = end as u64 + base;
    for line in bytes[..end].rsplit(|byte| *byte == b'\n') {
        offset -= line.len() as u64;
        if let Some(parsed) = parse_line(line) {
            let world_loaded = is_world_loaded_line(&parsed);
            if world_loaded {
                if need.ready {
                    result.ready = Some(true);
                    need.ready = false;
                }
                if need.identity {
                    result.identity_stamp = Some(line_stamp(offset, line));
                    need.identity = false;
                }
                if need.world {
                    result.world_stamp = Some(line_stamp(offset, line));
                    need.world = false;
                }
            } else if (need.quit
                || need.identity
                || need.world
                || need.ready
                || need.name
                || need.meta)
                && let Some(event) = recognize(&parsed)
            {
                if need.quit && matches!(event, LogEvent::ApplicationQuit) {
                    result.application_quit = true;
                    need.quit = false;
                }
                if is_instance_transition(&event) {
                    if need.ready {
                        result.ready = Some(false);
                        need.ready = false;
                    }
                    if need.identity {
                        result.identity_stamp = Some(line_stamp(offset, line));
                        need.identity = false;
                    }
                    if need.world {
                        result.world_stamp = Some(line_stamp(offset, line));
                        need.world = false;
                    }
                } else if need.identity
                    && matches!(
                        event,
                        LogEvent::PlayerJoined { .. } | LogEvent::PlayerLeft { .. }
                    )
                {
                    result.identity_stamp = Some(line_stamp(offset, line));
                    need.identity = false;
                }
                if need.meta
                    && let Some(update) = parse_instance_meta(&parsed, Some(&event))
                {
                    result.meta_update = Some(update);
                    need.meta = false;
                }
                if need.name
                    && let Some(update) = name_update(event)
                {
                    result.name_update = Some(update);
                    need.name = false;
                }
            } else if need.meta
                && let Some(update) = parse_instance_meta(&parsed, None)
            {
                result.meta_update = Some(update);
                need.meta = false;
            }
            if !need.quit
                && !need.identity
                && !need.world
                && !need.ready
                && !need.name
                && !need.meta
            {
                break;
            }
        }
        offset = offset.saturating_sub(1);
    }
    result
}

fn is_world_loaded_line(line: &LogLine<'_>) -> bool {
    (line.tag.is_none() && line.message.starts_with("Memory Usage: after world loaded"))
        || (line.tag == Some("Behaviour") && line.message.starts_with("Finished entering world"))
}

fn is_instance_transition(event: &LogEvent) -> bool {
    matches!(
        event,
        LogEvent::InstanceEntering { .. }
            | LogEvent::InstanceJoining { .. }
            | LogEvent::InstanceLeft
    )
}

fn name_update(event: LogEvent) -> Option<NameUpdate> {
    match event {
        LogEvent::InstanceEntering { world_name, .. } => Some(if world_name.trim().is_empty() {
            NameUpdate::Clear
        } else {
            NameUpdate::Name(world_name)
        }),
        LogEvent::InstanceLeft => Some(NameUpdate::Clear),
        _ => None,
    }
}

fn latest_name_update(bytes: &[u8]) -> Option<NameUpdate> {
    // An unfinished line is retained for the next poll, not interpreted early.
    let end = bytes.iter().rposition(|byte| *byte == b'\n')?;
    bytes[..end].rsplit(|byte| *byte == b'\n').find_map(|line| {
        parse_line(line)
            .and_then(|parsed| recognize(&parsed))
            .and_then(name_update)
    })
}

fn latest_meta_update(bytes: &[u8]) -> Option<InstanceMetaUpdate> {
    let end = bytes.iter().rposition(|byte| *byte == b'\n')?;
    bytes[..end].rsplit(|byte| *byte == b'\n').find_map(|line| {
        let parsed = parse_line(line)?;
        let event = recognize(&parsed);
        parse_instance_meta(&parsed, event.as_ref())
    })
}

fn keep_latest_stamp(current: &mut Option<(u64, u64)>, next: Option<(u64, u64)>) {
    if next.is_some_and(|next| current.is_none_or(|current| next.0 > current.0)) {
        *current = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn last_marker(bytes: &[u8]) -> Option<bool> {
        scan_chunk(
            bytes,
            0,
            ScanNeed {
                quit: false,
                identity: false,
                world: false,
                ready: true,
                name: false,
                meta: false,
            },
        )
        .ready
    }

    fn identity_marker(bytes: &[u8], base: u64, include_membership: bool) -> Option<(u64, u64)> {
        let scan = scan_chunk(
            bytes,
            base,
            ScanNeed {
                quit: false,
                identity: include_membership,
                world: !include_membership,
                ready: false,
                name: false,
                meta: false,
            },
        );
        if include_membership {
            scan.identity_stamp
        } else {
            scan.world_stamp
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn waits_for_the_target_prefix_log_instead_of_using_another_prefix() {
        let home = tempfile::tempdir().unwrap();
        let unrelated = home.path().join(".local/share/Steam/steamapps/compatdata/438100/pfx/drive_c/users/steamuser/AppData/LocalLow/VRChat/VRChat");
        fs::create_dir_all(&unrelated).unwrap();
        fs::write(
            unrelated.join("output_log_other.txt"),
            line("Memory Usage: after world loaded"),
        )
        .unwrap();
        let prefix = home.path().join("custom-wine-prefix");
        let environment = format!("WINEPREFIX={}\0", prefix.display());
        assert!(
            linux_log_directory(environment.as_bytes(), home.path(), SystemTime::UNIX_EPOCH)
                .is_none()
        );
        let directory = prefix.join("drive_c/users/player/AppData/LocalLow/VRChat/VRChat");
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("output_log_current.txt"),
            line("Memory Usage: after world loaded"),
        )
        .unwrap();
        let discovered =
            linux_log_directory(environment.as_bytes(), home.path(), SystemTime::UNIX_EPOCH)
                .unwrap();
        assert_eq!(discovered, directory);
        assert!(WorldWatcher::new(discovered, SystemTime::UNIX_EPOCH).poll());
    }
    fn line(message: &str) -> String {
        format!("2026.10.25 03:00:00 Debug      -  {message}\n")
    }
    #[test]
    fn room_identity_cache_requires_unchanged_membership_even_after_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output_log_current.txt");
        fs::write(&path, line("Memory Usage: after world loaded [test]")).unwrap();
        let mut watcher = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        assert!(watcher.poll());
        let initial = watcher.room_token().unwrap();
        let mut log = OpenOptions::new().append(true).open(&path).unwrap();
        log.write_all(line("Unrelated log message").as_bytes())
            .unwrap();
        assert!(watcher.poll());
        assert_eq!(watcher.room_token(), Some(initial));
        log.write_all(line("[Behaviour] OnPlayerJoined Example (usr_test)").as_bytes())
            .unwrap();
        assert!(watcher.poll());
        let joined = watcher.room_token().unwrap();
        assert_ne!(joined, initial);
        let mut restarted = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        assert!(restarted.poll());
        assert_eq!(restarted.room_token(), Some(joined));
        log.write_all(line("[Behaviour] OnPlayerLeft Example (usr_test)").as_bytes())
            .unwrap();
        log.write_all(line("[Behaviour] OnPlayerJoined Example (usr_test)").as_bytes())
            .unwrap();
        assert!(restarted.poll());
        assert_ne!(restarted.room_token(), Some(joined));
        log.write_all(line("[Behaviour] OnLeftRoom").as_bytes())
            .unwrap();
        assert!(!restarted.poll());
        assert!(restarted.room_token().is_none());
    }

    #[test]
    fn world_session_token_ignores_player_membership_and_rotates_on_rejoin() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output_log_current.txt");
        fs::write(
            &path,
            format!(
                "{}{}",
                line("[Behaviour] Entering Room: Lobby"),
                line("[Behaviour] Finished entering world."),
            ),
        )
        .unwrap();
        let mut watcher = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        assert!(watcher.poll());
        let initial_world = watcher.world_session_token().unwrap();
        let initial_room = watcher.room_token().unwrap();
        let mut log = OpenOptions::new().append(true).open(&path).unwrap();
        log.write_all(line("[Behaviour] OnPlayerJoined Example (usr_test)").as_bytes())
            .unwrap();
        log.write_all(line("[Behaviour] OnPlayerLeft Example (usr_test)").as_bytes())
            .unwrap();
        assert!(watcher.poll());
        assert_eq!(watcher.world_session_token(), Some(initial_world));
        assert_ne!(watcher.room_token(), Some(initial_room));
        log.write_all(line("[Behaviour] OnLeftRoom").as_bytes())
            .unwrap();
        assert!(!watcher.poll());
        assert!(watcher.world_session_token().is_none());
        log.write_all(
            format!(
                "{}{}",
                line("[Behaviour] Entering Room: Lobby"),
                line("[Behaviour] Finished entering world."),
            )
            .as_bytes(),
        )
        .unwrap();
        assert!(watcher.poll());
        assert_ne!(watcher.world_session_token(), Some(initial_world));
    }

    #[test]
    fn follows_loading_late_start_split_lines_log_rotation_and_previous_process_exclusion() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output_log_current.txt");
        fs::write(&path, line("[Behaviour] Entering Room: test")).unwrap();
        let mut watcher = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        assert!(!watcher.poll());
        assert_eq!(watcher.world_name(), Some("test"));
        let ready = line("Memory Usage: after world loaded [test]");
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&ready.as_bytes()[..35]).unwrap();
        assert!(!watcher.poll());
        file.write_all(&ready.as_bytes()[35..]).unwrap();
        assert!(watcher.poll());
        assert_eq!(watcher.world_name(), Some("test"));
        // Starting long after entering a room still works, without reading the
        // entire log in one poll or a five-minute freshness cutoff.
        file.write_all(&vec![
            b'\n';
            MAX_STARTUP_BACKWARD_CHUNKS * READ_CHUNK as usize
                + LINE_LIMIT
                + 100
        ])
        .unwrap();
        let mut late = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        assert!(!late.poll());
        assert!(late.poll());
        assert_eq!(late.world_name(), Some("test"));
        file.write_all(line("[Behaviour] OnLeftRoom").as_bytes())
            .unwrap();
        assert!(!late.poll());
        assert_eq!(late.world_name(), None);
        assert!(
            !WorldWatcher::new(
                directory.path().into(),
                SystemTime::now() + Duration::from_secs(5)
            )
            .poll()
        );
        drop(file);
        fs::write(&path, line("[Behaviour] Finished entering world")).unwrap();
        assert!(late.poll());
        assert_eq!(late.world_name(), None);
        std::thread::sleep(Duration::from_millis(10));
        let next = directory.path().join("output_log_next.txt");
        fs::write(&next, line("[Behaviour] Entering Room: next")).unwrap();
        assert!(!late.poll());
        assert_eq!(late.world_name(), Some("next"));
        OpenOptions::new()
            .append(true)
            .open(next)
            .unwrap()
            .write_all(line("Memory Usage: after world loaded [next]").as_bytes())
            .unwrap();
        assert!(late.poll());
        assert_eq!(late.world_name(), Some("next"));
    }

    #[test]
    fn keeps_entering_room_name_across_join_and_ready_and_clears_on_leave() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output_log_current.txt");
        fs::write(
            &path,
            format!(
                "{}{}{}{}",
                line("[Behaviour] Entering Room: Static\u{2024}"),
                line("[Behaviour] Joining wrld_test:1234~region(eu)"),
                line("[Behaviour] Joining or Creating Room: Static\u{2024}"),
                line("[Behaviour] Finished entering world."),
            ),
        )
        .unwrap();
        let mut watcher = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        assert!(watcher.poll());
        assert_eq!(watcher.world_name(), Some("Static\u{2024}"));
        assert_eq!(watcher.world_region(), Some("eu"));
        assert_eq!(watcher.instance_access(), Some("public"));
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(
            line("[Behaviour] Joining wrld_test:5678~hidden(usr_abc)~region(jp)").as_bytes(),
        )
        .unwrap();
        assert!(!watcher.poll());
        assert_eq!(watcher.world_name(), Some("Static\u{2024}"));
        assert_eq!(watcher.world_region(), Some("jp"));
        assert_eq!(watcher.instance_access(), Some("friends_plus"));
        file.write_all(line("[Behaviour] Finished entering world.").as_bytes())
            .unwrap();
        assert!(watcher.poll());
        assert_eq!(watcher.world_name(), Some("Static\u{2024}"));
        file.write_all(line("[Behaviour] OnLeftRoom").as_bytes())
            .unwrap();
        assert!(!watcher.poll());
        assert_eq!(watcher.world_name(), None);
        assert_eq!(watcher.world_region(), None);
        assert_eq!(watcher.instance_access(), None);
        file.write_all(
            line("[Behaviour] Entering Room: Apt\u{2024} 404\u{FF3B}CN\u{2044}test\u{FF3D} - cafe")
                .as_bytes(),
        )
        .unwrap();
        assert!(!watcher.poll());
        assert_eq!(
            watcher.world_name(),
            Some("Apt\u{2024} 404\u{FF3B}CN\u{2044}test\u{FF3D} - cafe")
        );
    }

    #[test]
    fn ignores_player_names_stack_traces_and_unfinished_markers() {
        assert_eq!(
            last_marker(line("[Behaviour] OnPlayerJoined Finished entering world").as_bytes()),
            None
        );
        assert_eq!(last_marker(b" at OnLeftRoom()\n"), None);
        assert_eq!(
            last_marker(
                line("Memory Usage: after world loaded")
                    .trim_end()
                    .as_bytes()
            ),
            None
        );
        assert_eq!(
            last_marker(
                format!(
                    "{}{}",
                    line("Memory Usage: after world loaded"),
                    line("[Behaviour] Joining wrld_test")
                )
                .as_bytes()
            ),
            Some(false)
        );
        assert!(matches!(
            latest_name_update(line("[Behaviour] Entering Room: ").as_bytes()),
            Some(NameUpdate::Clear)
        ));
        for non_marker in [
            "[Behaviour] Joining friend: Example",
            "[Behaviour] Joining or Creating Room: Lobby",
            "[Behaviour] OnPlayerLeftRoom",
            "[Behaviour] OnPlayerJoined: Example",
        ] {
            let bytes = line(non_marker);
            assert_eq!(last_marker(bytes.as_bytes()), None, "{non_marker}");
            assert_eq!(
                identity_marker(bytes.as_bytes(), 0, true),
                None,
                "{non_marker}"
            );
        }
        assert_eq!(
            last_marker(b"2026.13.40 25:61:61 Debug      -  [Behaviour] OnLeftRoom\n"),
            None
        );
    }

    #[test]
    fn tracks_one_shot_application_quit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output_log_current.txt");
        fs::write(&path, line("Unrelated startup line")).unwrap();
        let mut watcher = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        let _ = watcher.poll();
        assert!(!watcher.take_application_quit());

        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(line("VRCApplication: OnApplicationQuit at 12.5").as_bytes())
            .unwrap();
        let _ = watcher.poll();
        assert!(watcher.take_application_quit());
        assert!(!watcher.take_application_quit());

        file.write_all(line("VRCApplication: HandleApplicationQuit at 13.0").as_bytes())
            .unwrap();
        let _ = watcher.poll();
        assert!(!watcher.take_application_quit());

        let large_path = directory.path().join("output_log_large.txt");
        std::thread::sleep(Duration::from_millis(10));
        let mut large = File::create(&large_path).unwrap();
        large
            .write_all(&vec![b'\n'; (READ_CHUNK as usize) + 1024])
            .unwrap();
        large
            .write_all(line("VRCApplication: OnApplicationQuit at 99.0").as_bytes())
            .unwrap();
        let mut late = WorldWatcher::new(directory.path().into(), SystemTime::UNIX_EPOCH);
        let _ = late.poll();
        assert!(late.take_application_quit());
        assert!(!late.take_application_quit());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn resolves_flatpak_steam_compat_data_log_directory() {
        let home = tempfile::tempdir().unwrap();
        let compat = home
            .path()
            .join(".local/share/Steam/steamapps/compatdata/438100");
        let translated = home
            .path()
            .join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/compatdata/438100/pfx/drive_c/users/steamuser/AppData/LocalLow/VRChat/VRChat");
        fs::create_dir_all(&translated).unwrap();
        fs::write(translated.join("output_log_2026-01-01.txt"), "ok\n").unwrap();
        let env = format!(
            "FLATPAK_ID=com.valvesoftware.Steam\0STEAM_COMPAT_DATA_PATH={}\0",
            compat.display()
        );
        let found = linux_log_directory(env.as_bytes(), home.path(), SystemTime::UNIX_EPOCH);
        assert_eq!(found, Some(translated));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn resolves_libraryfolders_vdf_and_multiple_env_prefixes() {
        let home = tempfile::tempdir().unwrap();
        let steam = home.path().join(".local/share/Steam/steamapps");
        fs::create_dir_all(&steam).unwrap();
        let ext_lib = home.path().join("external_steam");
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            ext_lib.display()
        );
        fs::write(steam.join("libraryfolders.vdf"), vdf).unwrap();
        let logs = ext_lib
            .join("steamapps/compatdata/438100/pfx/drive_c/users/steamuser/AppData/LocalLow/VRChat/VRChat");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("output_log_2026-01-02.txt"), "ok\n").unwrap();
        assert_eq!(
            linux_log_directory(b"", home.path(), SystemTime::UNIX_EPOCH),
            Some(logs)
        );

        let compat = home.path().join("compat-prefix");
        let compat_logs = compat.join("pfx/drive_c/users/steamuser/AppData/LocalLow/VRChat/VRChat");
        fs::create_dir_all(&compat_logs).unwrap();
        fs::write(compat_logs.join("output_log_2026-01-03.txt"), "ok\n").unwrap();
        let env = format!(
            "WINEPREFIX={}\0STEAM_COMPAT_DATA_PATH={}\0",
            home.path().join("missing/pfx").display(),
            compat.display()
        );
        assert_eq!(
            linux_log_directory(env.as_bytes(), home.path(), SystemTime::UNIX_EPOCH),
            Some(compat_logs)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_obelisk_log_directory_finds_prefix_logs_and_ignores_stale_ones() {
        let home = tempfile::tempdir().unwrap();
        let active_dir = home.path().join(
            "Library/Application Support/com.zagrios.obelisk/Prefixes/steam-438100-windows-linux/prefix/drive_c/users/crossover/AppData/LocalLow/VRChat/VRChat",
        );
        fs::create_dir_all(&active_dir).unwrap();
        fs::write(
            active_dir.join("output_log_2026-12-18_11-05-25.txt"),
            line("Memory Usage: after world loaded"),
        )
        .unwrap();

        let future_earliest = SystemTime::now() + Duration::from_secs(60);
        assert!(macos_obelisk_log_directory(home.path(), future_earliest).is_none());

        let found = macos_obelisk_log_directory(home.path(), SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(found, active_dir);
        assert!(WorldWatcher::new(found, SystemTime::UNIX_EPOCH).poll());
    }
}
