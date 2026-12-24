//! Shared Unix socket IPC client for the privileged network capture helper.
//! OS-specific launch, runtime directory, peer check, and shutdown hooks live
//! in `linux.rs` and `macos.rs`.
use std::io::{self, Read};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::SharedStatus;
use super::connection::{Connection, Datagram};
use super::helper::{
    Command as HelperCommand, Event, ScanResult, VERSION, read_event, read_event_with_buf,
    write_command,
};
use crate::vrchat_process::ProcessIdentity;

#[cfg(target_os = "linux")]
type PlatformBackend = super::linux::LinuxBackend;
#[cfg(target_os = "macos")]
type PlatformBackend = super::macos::MacosBackend;

static AUTH_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(super) struct AuthGuard(&'static AtomicBool);

impl AuthGuard {
    fn acquire(stop: &AtomicBool) -> Result<Self, String> {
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
        Ok(Self(&AUTH_ACTIVE))
    }

    fn into_flag(self) -> &'static AtomicBool {
        let flag = self.0;
        std::mem::forget(self);
        flag
    }
}

impl Drop for AuthGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(super) enum ReaderTermination<'a> {
    FatalStatus(&'a str),
    UnexpectedHello,
    StreamError(#[cfg_attr(target_os = "linux", expect(dead_code))] &'a io::Error),
    Closed,
}

pub(super) trait UnixBackend {
    type Prepared;
    type Runtime;

    const READER_THREAD_NAME: &'static str;
    const VERSION_MISMATCH_ERROR: &'static str;

    fn prepare() -> Result<Self::Prepared, String>;

    fn on_open_error(_error: &str) {}

    fn create_runtime() -> Result<(Self::Runtime, PathBuf), String>;

    fn configure_socket(_socket_path: &Path) -> io::Result<()> {
        Ok(())
    }

    fn spawn_helper(
        prepared: &Self::Prepared,
        runtime: &Self::Runtime,
        socket_path: &Path,
        owner: ProcessIdentity,
        token: &str,
        auth: AuthGuard,
    ) -> Result<HelperChild, String>;

    fn owner_exited(owner: ProcessIdentity) -> bool;

    fn check_child_exit(child: &mut HelperChild) -> Result<Option<String>, io::Error>;

    fn verify_peer(stream: &UnixStream) -> Result<(), String>;

    fn configure_accepted_stream(_stream: &UnixStream) -> Result<(), String> {
        Ok(())
    }

    fn unexpected_hello_event(event: Option<Event>) -> String;

    fn log_scan_result(result: &ScanResult);

    fn format_reader_termination(reason: ReaderTermination<'_>) -> String;

    fn shutdown_helper(writer: &mut UnixStream, child: &mut HelperChild);

    #[cfg(test)]
    fn test_runtime(path: PathBuf) -> Self::Runtime;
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
    _runtime: <PlatformBackend as UnixBackend>::Runtime,
}

/// Establish the reaper before spawning the privileged launcher, so every later
/// error path can hand off the child without depending on another thread being
/// available.
pub(super) struct HelperChild {
    process: Option<Child>,
    reaper: mpsc::Sender<Child>,
    active: Option<&'static AtomicBool>,
}

impl HelperChild {
    #[cfg(test)]
    fn spawn(command: &mut Command) -> Result<Self, String> {
        Self::spawn_with_flag(command, None)
    }

    pub(super) fn spawn_with_guard(command: &mut Command, auth: AuthGuard) -> Result<Self, String> {
        let active = auth.into_flag();
        Self::spawn_with_flag(command, Some(active))
    }

    fn spawn_with_flag(
        command: &mut Command,
        active: Option<&'static AtomicBool>,
    ) -> Result<Self, String> {
        let (reaper, receiver) = mpsc::channel::<Child>();
        std::thread::Builder::new()
            .name("vrcs-helper-reaper".into())
            .spawn(move || {
                if let Ok(mut child) = receiver.recv() {
                    let _ = child.wait();
                    if let Some(flag) = active {
                        flag.store(false, Ordering::Release);
                    }
                }
            })
            .map_err(|error| {
                if let Some(flag) = active {
                    flag.store(false, Ordering::Release);
                }
                format!("Cannot start the helper reaper: {error}")
            })?;
        let process = match command.spawn() {
            Ok(process) => process,
            Err(error) => {
                if let Some(flag) = active {
                    flag.store(false, Ordering::Release);
                }
                return Err(format!("Cannot start the network helper: {error}"));
            }
        };
        Ok(Self {
            process: Some(process),
            reaper,
            active,
        })
    }

    pub(super) fn process(&mut self) -> &mut Child {
        self.process.as_mut().expect("helper child")
    }

    pub(super) fn try_wait_and_clear(&mut self) -> io::Result<Option<(ExitStatus, String)>> {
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
        if let Some(flag) = self.active.take() {
            flag.store(false, Ordering::Release);
        }
        Ok(Some((status, stderr)))
    }

    #[cfg(target_os = "linux")]
    pub(super) fn try_wait_exited(&mut self) -> bool {
        let Some(child) = self.process.as_mut() else {
            return true;
        };
        matches!(child.try_wait(), Ok(Some(_)))
    }
}

impl Drop for HelperChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.take() {
            // The launcher may still be waiting for authorization. Once
            // privileged, the helper instead exits on IPC shutdown; kill may
            // return EPERM.
            let _ = child.kill();
            let _ = self.reaper.send(child);
        } else if let Some(flag) = self.active.take() {
            flag.store(false, Ordering::Release);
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
            if self.stop.load(Ordering::Relaxed) || PlatformBackend::owner_exited(self.owner) {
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

impl Network {
    pub(super) fn open(
        owner: ProcessIdentity,
        status: SharedStatus,
        stop: &AtomicBool,
        _enhanced_capture_mode: bool,
    ) -> Result<Self, String> {
        let result = Self::open_inner(owner, status, stop);
        if let Err(ref error) = result {
            PlatformBackend::on_open_error(error);
        }
        result
    }

    pub(super) fn sync_inbound_challenges(
        &mut self,
        _challenges: &[[u8; 4]],
        _last_inbound_decrypted: Option<Instant>,
    ) {
    }

    fn open_inner(
        owner: ProcessIdentity,
        status: SharedStatus,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let prepared = PlatformBackend::prepare()?;
        let auth = AuthGuard::acquire(stop)?;
        let (runtime, socket_path) = PlatformBackend::create_runtime()?;
        let listener = UnixListener::bind(&socket_path)
            .and_then(|listener| {
                PlatformBackend::configure_socket(&socket_path)?;
                listener.set_nonblocking(true)?;
                Ok(listener)
            })
            .map_err(|error| format!("Cannot create network helper socket: {error}"))?;
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut child =
            PlatformBackend::spawn_helper(&prepared, &runtime, &socket_path, owner, &token, auth)?;
        let deadline = Instant::now() + Duration::from_secs(120);
        let stream = loop {
            if stop.load(Ordering::Relaxed) {
                return Err("Player audio stopped".into());
            }
            if PlatformBackend::owner_exited(owner) {
                return Err("VRChat exited before network helper startup".into());
            }
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if let Some(detail) = PlatformBackend::check_child_exit(&mut child)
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
        PlatformBackend::verify_peer(&stream)?;
        PlatformBackend::configure_accepted_stream(&stream)?;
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
            other => return Err(PlatformBackend::unexpected_hello_event(other)),
        };
        if version != VERSION {
            return Err(PlatformBackend::VERSION_MISMATCH_ERROR.into());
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
            .name(PlatformBackend::READER_THREAD_NAME.into())
            .spawn(move || {
                let notify = || {
                    let (lock, cvar) = &*thread_wake;
                    let mut pending = lock.lock().expect("network wake");
                    if !*pending {
                        *pending = true;
                        cvar.notify_one();
                    }
                };
                let terminate = |reason: ReaderTermination<'_>| {
                    let message = PlatformBackend::format_reader_termination(reason);
                    *thread_fatal.lock().expect("helper fatal") = Some(message);
                    thread_waiter.lock().expect("scan waiter").take();
                    notify();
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
                                // A full queue is a slow consumer, not a reason to
                                // accept packets later at the wrong timeline position.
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
                            PlatformBackend::log_scan_result(&result);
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
                                terminate(ReaderTermination::FatalStatus(&detail));
                                return;
                            }
                            thread_status.lock().expect("player status").detail = Some(detail);
                        }
                        Ok(Some(Event::Hello { .. })) => {
                            terminate(ReaderTermination::UnexpectedHello);
                            return;
                        }
                        Err(error) => {
                            terminate(ReaderTermination::StreamError(&error));
                            return;
                        }
                        Ok(None) => {
                            terminate(ReaderTermination::Closed);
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
        if let Some(detail) =
            PlatformBackend::check_child_exit(&mut self.child).map_err(|error| error.to_string())?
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
        PlatformBackend::shutdown_helper(&mut self.writer, &mut self.child);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn abandoning_helper_startup_kills_and_reaps_the_child() {
        let mut child = HelperChild::spawn(Command::new("/usr/bin/sleep").arg("30")).unwrap();
        let pid = child.process().id();
        let status = PathBuf::from(format!("/proc/{pid}/stat"));
        assert!(status.exists());
        drop(child);
        let deadline = Instant::now() + Duration::from_secs(2);
        while status.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !status.exists(),
            "helper must be killed and reaped on startup failure"
        );
    }

    #[test]
    fn key_acquisition_ends_when_helper_fails_with_a_request_pending() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = directory.path().join("network");
        std::fs::create_dir(&runtime).unwrap();
        let (writer, _peer) = UnixStream::pair().unwrap();
        let (_packets, packets) = mpsc::sync_channel(1);
        let network = Network {
            child: HelperChild::spawn(&mut Command::new("/usr/bin/true")).unwrap(),
            writer,
            reader: None,
            packets,
            wake: Arc::new((Mutex::new(false), Condvar::new())),
            waiter: Arc::new(Mutex::new(None)),
            fatal: Arc::new(Mutex::new(Some("fixture helper disconnected".into()))),
            next_request: AtomicU64::new(1),
            _runtime: PlatformBackend::test_runtime(runtime),
        };
        let pending = network.start_key_scan(&[]).unwrap();
        let result = network.poll_key_scan(&pending);
        assert_eq!(result.unwrap().unwrap_err(), "fixture helper disconnected");
    }
}
