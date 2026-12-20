//! macOS network capture client backed by a session-scoped privileged helper
//! launched via osascript (`with administrator privileges`).
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::SharedStatus;
use super::connection::{Connection, Datagram};
use super::helper::{
    Command as HelperCommand, Event, ScanResult, VERSION, read_event, read_event_with_buf,
    write_command,
};
use crate::vrchat_process::{self, ProcessIdentity};

static AUTH_ACTIVE: AtomicBool = AtomicBool::new(false);

fn current_executable() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| fs::canonicalize(exe).ok())
}

pub(crate) fn network_available() -> bool {
    Path::new("/usr/bin/osascript").is_file() && current_executable().is_some()
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn applescript_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn helper_command_script(
    exe: &Path,
    socket: &Path,
    token_file: &Path,
    owner: ProcessIdentity,
    uid: u32,
) -> String {
    let shell_cmd = format!(
        "{} --network-helper --socket {} --pid {} --starttime {} --uid {} --token-file {}",
        shell_quote(&exe.to_string_lossy()),
        shell_quote(&socket.to_string_lossy()),
        owner.pid,
        owner.created,
        uid,
        shell_quote(&token_file.to_string_lossy()),
    );
    format!(
        "do shell script \"{}\" with administrator privileges",
        applescript_escape(&shell_cmd)
    )
}

struct RuntimeDir(PathBuf);

impl RuntimeDir {
    fn create() -> Result<(Self, PathBuf, PathBuf), String> {
        let temp = std::env::temp_dir();
        let base = if temp.as_os_str().len() <= 75 {
            temp
        } else {
            PathBuf::from("/tmp")
        };
        let short_id = uuid::Uuid::new_v4().simple().to_string();
        let dir = base.join(format!("vrcs-{}", &short_id[..8]));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .and_then(|()| fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)))
            .map_err(|error| format!("Cannot create network helper directory: {error}"))?;
        let sock = dir.join("s");
        let token = dir.join("t");
        Ok((Self(dir), sock, token))
    }
}

impl Drop for RuntimeDir {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("s"));
        let _ = fs::remove_file(self.0.join("t"));
        let _ = fs::remove_dir(&self.0);
    }
}

struct HelperChild {
    process: Option<Child>,
    reaper: mpsc::Sender<Child>,
    active: &'static AtomicBool,
}

impl HelperChild {
    fn spawn(command: &mut Command, active: &'static AtomicBool) -> Result<Self, String> {
        let (reaper, receiver) = mpsc::channel::<Child>();
        std::thread::Builder::new()
            .name("vrcs-helper-reaper".into())
            .spawn(move || {
                if let Ok(mut child) = receiver.recv() {
                    let _ = child.wait();
                    active.store(false, Ordering::Release);
                }
            })
            .map_err(|error| {
                active.store(false, Ordering::Release);
                format!("Cannot start the helper reaper: {error}")
            })?;
        let process = match command.spawn() {
            Ok(process) => process,
            Err(error) => {
                active.store(false, Ordering::Release);
                return Err(format!("Cannot start the network helper: {error}"));
            }
        };
        Ok(Self {
            process: Some(process),
            reaper,
            active,
        })
    }

    fn try_wait_failure(&mut self) -> Result<Option<String>, io::Error> {
        let Some(child) = self.process.as_mut() else {
            return Ok(None);
        };
        let Some(status) = child.try_wait()? else {
            return Ok(None);
        };
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        self.process.take();
        self.active.store(false, Ordering::Release);
        let lower = stderr.to_ascii_lowercase();
        let message = if lower.contains("canceled") || stderr.contains("-128") {
            "Network capture authorization was cancelled".into()
        } else {
            let detail: String = stderr
                .lines()
                .rev()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("")
                .chars()
                .take(200)
                .collect();
            match (status.code(), detail.is_empty()) {
                (Some(code), false) => {
                    format!("Network helper exited before startup (code {code}): {detail}")
                }
                (Some(code), true) => format!("Network helper exited before startup (code {code})"),
                (None, false) => format!("Network helper exited before startup: {detail}"),
                (None, true) => "Network helper exited before startup".into(),
            }
        };
        Ok(Some(message))
    }
}

impl Drop for HelperChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.take() {
            let _ = child.kill();
            let _ = self.reaper.send(child);
        } else {
            self.active.store(false, Ordering::Release);
        }
    }
}

struct StartupReader<'a> {
    stream: &'a mut UnixStream,
    stop: &'a AtomicBool,
    owner: ProcessIdentity,
    deadline: Instant,
}

impl Read for StartupReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.stop.load(Ordering::Relaxed) || !vrchat_process::is_alive(self.owner) {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "Network helper startup cancelled",
                ));
            }
            if Instant::now() >= self.deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Timed out reading the network helper handshake",
                ));
            }
            match Read::read(self.stream, buffer) {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                result => return result,
            }
        }
    }
}

struct Waiter {
    request: u64,
    sender: mpsc::SyncSender<ScanResult>,
}

pub(super) struct PendingScan {
    request: u64,
    receiver: mpsc::Receiver<ScanResult>,
    deadline: Instant,
}

pub(super) struct Network {
    child: HelperChild,
    writer: UnixStream,
    reader: Option<std::thread::JoinHandle<()>>,
    packets: mpsc::Receiver<Datagram>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    waiter: Arc<Mutex<Option<Waiter>>>,
    fatal: Arc<Mutex<Option<String>>>,
    next_request: AtomicU64,
    _runtime: RuntimeDir,
}

fn verify_helper_root_peer(stream: &UnixStream) -> Result<(), String> {
    use std::os::fd::AsRawFd;
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
        return Err("Cannot verify the network helper identity".into());
    }
    if uid != 0 {
        return Err("Refusing a network helper connection that is not running as root".into());
    }
    Ok(())
}

impl Network {
    pub(super) fn open(
        owner: ProcessIdentity,
        status: SharedStatus,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let result = Self::open_inner(owner, status, stop);
        if let Err(ref error) = result {
            tracing::warn!(%error, "macOS network helper startup failed");
        }
        result
    }

    fn open_inner(
        owner: ProcessIdentity,
        status: SharedStatus,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let exe = current_executable()
            .ok_or("Cannot resolve the current VRCS executable path for helper launch")?;
        if !Path::new("/usr/bin/osascript").is_file() {
            return Err("Cannot authorize network capture: /usr/bin/osascript is missing".into());
        }
        let wait_deadline = Instant::now() + Duration::from_millis(500);
        while AUTH_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            if stop.load(Ordering::Relaxed) {
                return Err("Player audio stopped".into());
            }
            if Instant::now() >= wait_deadline {
                return Err("A network capture authorization prompt is already pending".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        let (runtime, socket_path, token_path) = match RuntimeDir::create() {
            Ok(tuple) => tuple,
            Err(error) => {
                AUTH_ACTIVE.store(false, Ordering::Release);
                return Err(error);
            }
        };
        let listener = match UnixListener::bind(&socket_path).and_then(|listener| {
            fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600))?;
            listener.set_nonblocking(true)?;
            Ok(listener)
        }) {
            Ok(listener) => listener,
            Err(error) => {
                AUTH_ACTIVE.store(false, Ordering::Release);
                return Err(format!("Cannot create network helper socket: {error}"));
            }
        };
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        if let Err(error) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&token_path)
            .and_then(|mut file| file.write_all(token.as_bytes()))
        {
            AUTH_ACTIVE.store(false, Ordering::Release);
            return Err(format!("Cannot write helper authorization token: {error}"));
        }

        let uid = unsafe { libc::geteuid() };
        let script = helper_command_script(&exe, &socket_path, &token_path, owner, uid);
        let mut command = Command::new("/usr/bin/osascript");
        command
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = HelperChild::spawn(&mut command, &AUTH_ACTIVE)?;
        if let Some(mut stdin) = child
            .process
            .as_mut()
            .and_then(|process| process.stdin.take())
        {
            let _ = stdin.write_all(script.as_bytes());
        }

        let deadline = Instant::now() + Duration::from_secs(120);
        let stream = loop {
            if stop.load(Ordering::Relaxed) {
                return Err("Player audio stopped".into());
            }
            if !vrchat_process::is_alive(owner) {
                return Err("VRChat exited before network helper startup".into());
            }
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if let Some(detail) = child
                        .try_wait_failure()
                        .map_err(|wait_err| wait_err.to_string())?
                    {
                        return Err(detail);
                    }
                    if Instant::now() >= deadline {
                        return Err("Timed out waiting for network capture authorization".into());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(format!("Cannot accept the network helper: {error}")),
            }
        };
        if stop.load(Ordering::Relaxed) {
            return Err("Player audio stopped".into());
        }
        drop(listener);
        verify_helper_root_peer(&stream)?;
        // macOS/BSD inherits O_NONBLOCK from a non-blocking UnixListener onto accepted streams.
        stream
            .set_nonblocking(false)
            .map_err(|error| error.to_string())?;
        stream
            .set_read_timeout(Some(Duration::from_millis(100)))
            .map_err(|error| error.to_string())?;
        let mut hello = stream;
        let hello_event = read_event(&mut StartupReader {
            stream: &mut hello,
            stop,
            owner,
            deadline: Instant::now() + Duration::from_secs(5),
        })
        .map_err(|error| error.to_string())?;
        let (version, received, pid, starttime, monotonic_us) = match hello_event {
            Some(Event::Hello {
                version,
                token,
                pid,
                starttime,
                monotonic_us,
            }) => (version, token, pid, starttime, monotonic_us),
            Some(Event::Status { detail, .. }) => return Err(detail),
            _ => return Err("The network helper did not identify itself".into()),
        };
        if version != VERSION {
            return Err("The network helper protocol does not match this VRCS build".into());
        }
        if received != token || pid != owner.pid || starttime != owner.created {
            return Err("The network helper session does not match this VRChat process".into());
        }
        hello
            .set_read_timeout(None)
            .map_err(|error| error.to_string())?;
        hello
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|error| error.to_string())?;
        let writer = hello.try_clone().map_err(|error| error.to_string())?;
        let mut reader_stream = io::BufReader::with_capacity(64 * 1024, hello);
        let (packet_tx, packets) = mpsc::sync_channel(8192);
        let wake = Arc::new((Mutex::new(false), Condvar::new()));
        let waiter = Arc::new(Mutex::new(None::<Waiter>));
        let fatal = Arc::new(Mutex::new(None::<String>));
        let thread_wake = Arc::clone(&wake);
        let thread_waiter = Arc::clone(&waiter);
        let thread_fatal = Arc::clone(&fatal);
        let thread_status = Arc::clone(&status);
        let anchor = Instant::now();
        let reader = std::thread::Builder::new()
            .name("vrcs-macos-network".into())
            .spawn(move || {
                let notify = || {
                    let (lock, cvar) = &*thread_wake;
                    let mut pending = lock.lock().expect("network wake");
                    if !*pending {
                        *pending = true;
                        cvar.notify_one();
                    }
                };
                let mut read_buf = zeroize::Zeroizing::new(Vec::with_capacity(2048));
                loop {
                    match read_event_with_buf(&mut reader_stream, &mut read_buf) {
                        Ok(Some(Event::Packet(packet))) => {
                            let at = anchor
                                + Duration::from_micros(
                                    packet.monotonic_us.saturating_sub(monotonic_us),
                                );
                            let datagram = Datagram {
                                connection: Connection {
                                    local: std::net::SocketAddrV4::new(
                                        packet.local_ip.into(),
                                        packet.local_port,
                                    ),
                                    remote: std::net::SocketAddrV4::new(
                                        packet.remote_ip.into(),
                                        packet.remote_port,
                                    ),
                                    challenge: packet.challenge,
                                },
                                incoming: packet.incoming,
                                payload: packet.payload,
                                at,
                            };
                            if packet_tx.try_send(datagram).is_err() {
                                continue;
                            }
                            notify();
                        }
                        Ok(Some(Event::ScanProgress(progress))) => {
                            let mut state = thread_status.lock().expect("player status");
                            state.key_scan = Some(super::KeyScanProgress {
                                stage: "scanning",
                                scanned_bytes: progress.scanned,
                                total_bytes: progress.total,
                                candidates_tested: progress.candidates,
                                elapsed_ms: progress.elapsed_ms,
                                scan_elapsed_ms: progress.elapsed_ms,
                                workers: 1,
                            });
                            notify();
                        }
                        Ok(Some(Event::ScanResult(result))) => {
                            tracing::debug!(
                                request = result.request,
                                scanned = result.scanned,
                                candidates = result.candidates,
                                elapsed_ms = result.elapsed_ms,
                                matched = result.key.is_some(),
                                "macOS network helper key scan completed"
                            );
                            let mut pending = thread_waiter.lock().expect("scan waiter");
                            if pending
                                .as_ref()
                                .is_some_and(|wait| wait.request == result.request)
                                && let Some(wait) = pending.take()
                            {
                                let _ = wait.sender.try_send(result);
                            }
                            notify();
                        }
                        Ok(Some(Event::Status { fatal, detail })) => {
                            if fatal {
                                tracing::warn!(%detail, "macOS network helper fatal status");
                                *thread_fatal.lock().expect("helper fatal") = Some(detail);
                                thread_waiter.lock().expect("scan waiter").take();
                                notify();
                                return;
                            }
                            thread_status.lock().expect("player status").detail = Some(detail);
                        }
                        Ok(Some(Event::Hello { .. })) => {
                            tracing::warn!("macOS network helper sent unexpected Hello event");
                            *thread_fatal.lock().expect("helper fatal") =
                                Some("The network helper connection closed".into());
                            thread_waiter.lock().expect("scan waiter").take();
                            notify();
                            return;
                        }
                        Err(error) => {
                            tracing::warn!(%error, "macOS network helper stream error");
                            *thread_fatal.lock().expect("helper fatal") =
                                Some(format!("The network helper connection failed: {error}"));
                            thread_waiter.lock().expect("scan waiter").take();
                            notify();
                            return;
                        }
                        Ok(None) => {
                            tracing::warn!("macOS network helper connection closed unexpectedly");
                            *thread_fatal.lock().expect("helper fatal") =
                                Some("The network helper connection closed".into());
                            thread_waiter.lock().expect("scan waiter").take();
                            notify();
                            return;
                        }
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            child,
            writer,
            reader: Some(reader),
            packets,
            wake,
            waiter,
            fatal,
            next_request: AtomicU64::new(1),
            _runtime: runtime,
        })
    }

    pub(super) fn refresh(&mut self) -> Result<(), String> {
        if let Some(detail) = self.fatal.lock().expect("helper fatal").as_ref() {
            return Err(detail.clone());
        }
        if let Some(detail) = self
            .child
            .try_wait_failure()
            .map_err(|error| error.to_string())?
        {
            return Err(detail);
        }
        Ok(())
    }

    pub(super) fn wait(&mut self, timeout: Duration) {
        if timeout.is_zero() {
            return;
        }
        let (lock, cvar) = &*self.wake;
        let mut pending = lock.lock().expect("network wake");
        if !*pending {
            let (guard, _) = cvar.wait_timeout(pending, timeout).expect("network wake");
            pending = guard;
        }
        *pending = false;
    }

    pub(super) fn receive(
        &self,
        mut callback: impl FnMut(Connection, bool, &[u8], Instant),
    ) -> Result<(), String> {
        *self.wake.0.lock().expect("network wake") = false;
        if let Some(detail) = self.fatal.lock().expect("helper fatal").take() {
            return Err(detail);
        }
        loop {
            match self.packets.try_recv() {
                Ok(packet) => callback(
                    packet.connection,
                    packet.incoming,
                    &packet.payload,
                    packet.at,
                ),
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("The network helper connection closed".into());
                }
            }
        }
    }

    pub(super) fn start_key_scan(&self, packets: &[Vec<u8>]) -> Result<PendingScan, String> {
        let mut writer = self.writer.try_clone().map_err(|error| error.to_string())?;
        let request = self.next_request.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::sync_channel(1);
        {
            let mut pending = self.waiter.lock().expect("scan waiter");
            if pending.is_some() {
                return Err("A network key scan is already running".into());
            }
            *pending = Some(Waiter { request, sender });
        }
        if let Err(error) = write_command(
            &mut writer,
            &HelperCommand::Scan {
                request,
                packets: packets.to_vec(),
            },
        ) {
            self.waiter.lock().expect("scan waiter").take();
            return Err(format!("Cannot request a network key scan: {error}"));
        }
        Ok(PendingScan {
            request,
            receiver,
            deadline: Instant::now() + Duration::from_secs(45),
        })
    }

    pub(super) fn poll_key_scan(
        &self,
        scan: &PendingScan,
    ) -> Option<Result<zeroize::Zeroizing<[u8; 32]>, String>> {
        if let Some(detail) = self.fatal.lock().expect("helper fatal").as_ref() {
            self.waiter.lock().expect("scan waiter").take();
            return Some(Err(detail.clone()));
        }
        match scan.receiver.try_recv() {
            Ok(result) => Some(result.key.ok_or_else(|| {
                result
                    .error
                    .unwrap_or_else(|| "No key authenticated the current session".into())
            })),
            Err(mpsc::TryRecvError::Empty) => {
                if Instant::now() >= scan.deadline {
                    self.cancel(scan.request);
                    Some(Err("Timed out waiting for the network key scan".into()))
                } else {
                    None
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.waiter.lock().expect("scan waiter").take();
                Some(Err(self
                    .fatal
                    .lock()
                    .expect("helper fatal")
                    .clone()
                    .unwrap_or_else(|| {
                        "The network helper stopped during key acquisition".into()
                    })))
            }
        }
    }

    pub(super) fn cancel_key_scan(&self, scan: PendingScan) {
        self.cancel(scan.request);
    }

    fn cancel(&self, request: u64) {
        self.waiter.lock().expect("scan waiter").take();
        if let Ok(mut writer) = self.writer.try_clone() {
            let _ = write_command(&mut writer, &HelperCommand::Cancel { request });
        }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        if let Ok(mut writer) = self.writer.try_clone() {
            let _ = write_command(&mut writer, &HelperCommand::Shutdown);
        }
        let _ = self.writer.shutdown(Shutdown::Both);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_dir_socket_binds_within_sun_len() {
        let (_runtime, sock, _token) = RuntimeDir::create().unwrap();
        let listener = UnixListener::bind(&sock).unwrap();
        drop(listener);
    }

    #[test]
    fn escapes_paths_for_osascript_shell_command() {
        let script = helper_command_script(
            Path::new("/Applications/VRCS \"Test\"'s.app/Contents/MacOS/VRCS"),
            Path::new("/tmp/dir/network.sock"),
            Path::new("/tmp/dir/token"),
            ProcessIdentity {
                pid: 42,
                created: 99,
            },
            501,
        );
        assert!(script.starts_with("do shell script \""));
        assert!(script.ends_with("\" with administrator privileges"));
        assert!(script.contains("--network-helper"));
        assert!(script.contains("\\\"Test\\\""));
        assert!(script.contains("'\\\\''"));
    }
}
