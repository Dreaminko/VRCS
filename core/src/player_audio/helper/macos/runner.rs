//! CLI parsing, privilege validation, and command loop for the macOS network helper.

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::{Command, Event, ScanProgress, ScanResult, VERSION, read_command, write_event};
use super::auth::{
    monotonic_us, read_and_remove_token, validate_target, verify_peer_uid, verify_private_parent,
};
use super::capture::capture_loop;
use super::scan::{MachTask, scan_memory};
use crate::vrchat_process::{self, ProcessIdentity};

struct HelperArgs {
    socket: PathBuf,
    owner: ProcessIdentity,
    expected_uid: u32,
    token_file: PathBuf,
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

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<HelperArgs, String> {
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
    Ok(HelperArgs {
        socket,
        owner: ProcessIdentity {
            pid,
            created: starttime,
        },
        expected_uid,
        token_file,
    })
}

fn spawn_capture_thread(
    owner: ProcessIdentity,
    capture_stop: &Arc<AtomicBool>,
    writer: &Arc<Mutex<UnixStream>>,
    shutdown: &Arc<UnixStream>,
) -> Result<std::thread::JoinHandle<()>, String> {
    let packet_stop = Arc::clone(capture_stop);
    let packet_writer = Arc::clone(writer);
    let packet_shutdown = Arc::clone(shutdown);
    std::thread::Builder::new()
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
        .map_err(|error| error.to_string())
}

fn spawn_scan_thread(
    request: u64,
    packets: Vec<Vec<u8>>,
    owner: ProcessIdentity,
    task: &Arc<MachTask>,
    writer: &Arc<Mutex<UnixStream>>,
    shutdown: &Arc<UnixStream>,
    capture_stop: &Arc<AtomicBool>,
) -> ActiveScan {
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_writer = Arc::clone(writer);
    let thread_shutdown = Arc::clone(shutdown);
    let session_stop = Arc::clone(capture_stop);
    let scan_task = Arc::clone(task);
    let thread = std::thread::spawn(move || {
        let started = Instant::now();
        let outcome = scan_memory(
            scan_task.port(),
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
    ActiveScan {
        request,
        stop,
        thread,
    }
}

fn command_loop(
    mut commands: UnixStream,
    owner: ProcessIdentity,
    expected_uid: u32,
    task: &Arc<MachTask>,
    writer: &Arc<Mutex<UnixStream>>,
    shutdown: &Arc<UnixStream>,
    capture_stop: &Arc<AtomicBool>,
) -> (Result<(), String>, Option<ActiveScan>) {
    let mut active: Option<ActiveScan> = None;
    let result = loop {
        let command = match read_command(&mut commands) {
            Ok(Some(command)) => command,
            Ok(None) => break Ok(()),
            Err(error) => {
                let detail = format!("helper command channel failed: {error}");
                let _ = send(
                    writer,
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
                        writer,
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
                        writer,
                        Event::Status {
                            fatal: true,
                            detail: error.clone(),
                        },
                    );
                    break Err(error);
                }
                active = Some(spawn_scan_thread(
                    request,
                    packets,
                    owner,
                    task,
                    writer,
                    shutdown,
                    capture_stop,
                ));
            }
        }
    };
    (result, active)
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

    let parsed = parse_args(args)?;
    verify_private_parent(&parsed.socket, parsed.expected_uid)?;
    let token = read_and_remove_token(&parsed.token_file, parsed.expected_uid)?;

    let stream = UnixStream::connect(&parsed.socket)
        .map_err(|error| format!("cannot connect to VRCS: {error}"))?;
    verify_peer_uid(&stream, parsed.expected_uid)?;
    stream
        .set_write_timeout(Some(Duration::from_millis(500)))
        .map_err(|error| error.to_string())?;
    let shutdown = Arc::new(stream.try_clone().map_err(|error| error.to_string())?);
    let writer = Arc::new(Mutex::new(
        stream.try_clone().map_err(|error| error.to_string())?,
    ));

    validate_target(parsed.owner, parsed.expected_uid)?;
    let task = match MachTask::for_pid(parsed.owner.pid) {
        Ok(task) => Arc::new(task),
        Err(detail) => {
            let _ = send(
                &writer,
                Event::Status {
                    fatal: true,
                    detail: detail.clone(),
                },
            );
            return Err(detail);
        }
    };

    send(
        &writer,
        Event::Hello {
            version: VERSION,
            token,
            pid: parsed.owner.pid,
            starttime: parsed.owner.created,
            monotonic_us: monotonic_us(),
        },
    )?;

    let capture_stop = Arc::new(AtomicBool::new(false));
    let _packet_thread = spawn_capture_thread(parsed.owner, &capture_stop, &writer, &shutdown)?;
    let (result, active) = command_loop(
        stream,
        parsed.owner,
        parsed.expected_uid,
        &task,
        &writer,
        &shutdown,
        &capture_stop,
    );

    capture_stop.store(true, Ordering::Relaxed);
    if let Some(scan) = active {
        scan.stop.store(true, Ordering::Relaxed);
    }
    let _ = shutdown.shutdown(Shutdown::Both);
    result
}

fn send(writer: &Mutex<UnixStream>, event: Event) -> Result<(), String> {
    writer
        .lock()
        .map_err(|_| "helper writer lock failed".to_string())
        .and_then(|mut writer| write_event(&mut *writer, &event).map_err(|e| e.to_string()))
}
