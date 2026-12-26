//! Shared Unix IPC runner helpers, scan worker lifecycle, and shutdown cleanup.
//! OS-specific privilege setup, argument parsing, and target hooks live in
//! `runner.rs` (Linux) and `macos/runner.rs` (macOS).

use std::io;
use std::iter::Peekable;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use super::wire::{Command, Event, ScanProgress, ScanResult, VERSION, read_command, write_event};

pub(super) struct ScanOutcome {
    pub key: Option<Zeroizing<[u8; 32]>>,
    pub scanned: u64,
    pub candidates: u64,
    pub elapsed_ms: u64,
}

pub(super) trait ScanBackend: Send + Sync + 'static {
    fn validate_target(&self) -> Result<(), String>;
    fn target_is_alive(&self) -> bool;
    fn scan(
        &self,
        packets: &[Vec<u8>],
        stop: &AtomicBool,
        deadline: Instant,
        progress: impl FnMut(u64, u64, u64) + Send,
    ) -> io::Result<ScanOutcome>;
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

pub(super) fn maybe_print_version(args: &mut Peekable<impl Iterator<Item = String>>) -> bool {
    if args.peek().map(String::as_str) == Some("--version") {
        println!(
            "vrcs-network-helper {} (protocol {VERSION})",
            env!("CARGO_PKG_VERSION")
        );
        return true;
    }
    false
}

pub(super) fn disable_core_dumps() -> Result<(), String> {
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
    Ok(())
}

pub(super) struct HelperChannels {
    pub commands: UnixStream,
    pub writer: Arc<Mutex<UnixStream>>,
    pub shutdown: Arc<UnixStream>,
}

impl HelperChannels {
    pub(super) fn from_stream(stream: UnixStream) -> Result<Self, String> {
        stream
            .set_write_timeout(Some(Duration::from_millis(500)))
            .map_err(|error| error.to_string())?;
        let shutdown = Arc::new(stream.try_clone().map_err(|error| error.to_string())?);
        let writer = Arc::new(Mutex::new(
            stream.try_clone().map_err(|error| error.to_string())?,
        ));
        Ok(Self {
            commands: stream,
            writer,
            shutdown,
        })
    }

    pub(super) fn send_hello(
        &self,
        token: String,
        pid: u32,
        starttime: u64,
        monotonic_us: u64,
    ) -> Result<(), String> {
        send(
            &self.writer,
            Event::Hello {
                version: VERSION,
                token,
                pid,
                starttime,
                monotonic_us,
            },
        )
    }
}

pub(super) fn send(writer: &Mutex<UnixStream>, event: Event) -> Result<(), String> {
    writer
        .lock()
        .map_err(|_| "helper writer lock failed".to_string())
        .and_then(|mut writer| write_event(&mut *writer, &event).map_err(|error| error.to_string()))
}

pub(super) fn spawn_capture_thread<F>(
    thread_name: Option<&str>,
    capture_stop: &Arc<AtomicBool>,
    writer: &Arc<Mutex<UnixStream>>,
    shutdown: &Arc<UnixStream>,
    run_capture: F,
) -> Result<std::thread::JoinHandle<()>, String>
where
    F: FnOnce(&Arc<AtomicBool>, &Arc<Mutex<UnixStream>>) -> Result<(), String> + Send + 'static,
{
    let packet_stop = Arc::clone(capture_stop);
    let packet_writer = Arc::clone(writer);
    let packet_shutdown = Arc::clone(shutdown);
    let mut builder = std::thread::Builder::new();
    if let Some(name) = thread_name {
        builder = builder.name(name.into());
    }
    builder
        .spawn(move || {
            let result = run_capture(&packet_stop, &packet_writer);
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

fn spawn_scan_thread<B: ScanBackend>(
    request: u64,
    packets: Vec<Vec<u8>>,
    backend: Arc<B>,
    writer: &Arc<Mutex<UnixStream>>,
    shutdown: &Arc<UnixStream>,
    capture_stop: &Arc<AtomicBool>,
) -> ActiveScan {
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_writer = Arc::clone(writer);
    let thread_shutdown = Arc::clone(shutdown);
    let session_stop = Arc::clone(capture_stop);
    let thread = std::thread::spawn(move || {
        let started = Instant::now();
        let outcome = backend.scan(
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
            Ok(outcome) => Event::ScanResult(ScanResult {
                request,
                key: outcome.key,
                scanned: outcome.scanned,
                candidates: outcome.candidates,
                elapsed_ms: outcome.elapsed_ms,
                error: None,
            }),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::TimedOut
                ) =>
            {
                Event::ScanResult(ScanResult {
                    request,
                    key: None,
                    scanned: 0,
                    candidates: 0,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    error: Some(error.to_string()),
                })
            }
            Err(error) => {
                session_stop.store(true, Ordering::Relaxed);
                if backend.target_is_alive() {
                    let _ = send(
                        &thread_writer,
                        Event::Status {
                            fatal: true,
                            detail: error.to_string(),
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

pub(super) fn run_command_loop<B: ScanBackend>(
    mut commands: UnixStream,
    writer: &Arc<Mutex<UnixStream>>,
    shutdown: &Arc<UnixStream>,
    capture_stop: &Arc<AtomicBool>,
    backend: Arc<B>,
) -> Result<(), String> {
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
                // Revalidate the full target constraints at each scan startup.
                if let Err(detail) = backend.validate_target() {
                    if !backend.target_is_alive() {
                        break Ok(());
                    }
                    let _ = send(
                        writer,
                        Event::Status {
                            fatal: true,
                            detail: detail.clone(),
                        },
                    );
                    break Err(detail);
                }
                active = Some(spawn_scan_thread(
                    request,
                    packets,
                    Arc::clone(&backend),
                    writer,
                    shutdown,
                    capture_stop,
                ));
            }
        }
    };
    // Wake IPC writers first; do not wait for a thread inside a kernel memory read.
    capture_stop.store(true, Ordering::Relaxed);
    if let Some(scan) = active {
        scan.stop.store(true, Ordering::Relaxed);
    }
    let _ = shutdown.shutdown(Shutdown::Both);
    result
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::super::wire::{read_event, write_command};
    use super::*;

    struct BlockingScanBackend {
        started: Mutex<Option<mpsc::Sender<()>>>,
        observed_stop: Arc<AtomicBool>,
        alive: bool,
    }

    impl ScanBackend for BlockingScanBackend {
        fn validate_target(&self) -> Result<(), String> {
            Ok(())
        }

        fn target_is_alive(&self) -> bool {
            self.alive
        }

        fn scan(
            &self,
            _packets: &[Vec<u8>],
            stop: &AtomicBool,
            _deadline: Instant,
            _progress: impl FnMut(u64, u64, u64) + Send,
        ) -> io::Result<ScanOutcome> {
            if let Some(tx) = self.started.lock().unwrap().take() {
                let _ = tx.send(());
            }
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.observed_stop.store(true, Ordering::Relaxed);
            Err(io::Error::new(io::ErrorKind::Interrupted, "scan cancelled"))
        }
    }

    struct FailingScanBackend {
        alive: bool,
    }

    impl ScanBackend for FailingScanBackend {
        fn validate_target(&self) -> Result<(), String> {
            Ok(())
        }

        fn target_is_alive(&self) -> bool {
            self.alive
        }

        fn scan(
            &self,
            _packets: &[Vec<u8>],
            _stop: &AtomicBool,
            _deadline: Instant,
            _progress: impl FnMut(u64, u64, u64) + Send,
        ) -> io::Result<ScanOutcome> {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "ptrace denied",
            ))
        }
    }

    #[test]
    fn cancellation_only_stops_the_matching_request() {
        let scan = ActiveScan {
            request: 7,
            stop: Arc::new(AtomicBool::new(false)),
            thread: std::thread::spawn(|| {}),
        };
        scan.cancel(8);
        assert!(!scan.stop.load(Ordering::Relaxed));
        scan.cancel(7);
        assert!(scan.stop.load(Ordering::Relaxed));
    }

    #[test]
    fn concurrent_scan_is_rejected_while_active_scan_runs() {
        let (helper_stream, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let channels = HelperChannels::from_stream(helper_stream).unwrap();
        let capture_stop = Arc::new(AtomicBool::new(false));
        let (started_tx, started_rx) = mpsc::channel();
        let observed_stop = Arc::new(AtomicBool::new(false));
        let backend = Arc::new(BlockingScanBackend {
            started: Mutex::new(Some(started_tx)),
            observed_stop: Arc::clone(&observed_stop),
            alive: true,
        });

        let loop_stop = Arc::clone(&capture_stop);
        let loop_thread = std::thread::spawn(move || {
            run_command_loop(
                channels.commands,
                &channels.writer,
                &channels.shutdown,
                &loop_stop,
                backend,
            )
        });

        write_command(
            &mut peer,
            &Command::Scan {
                request: 1,
                packets: vec![],
            },
        )
        .unwrap();
        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("first scan should start");

        write_command(
            &mut peer,
            &Command::Scan {
                request: 2,
                packets: vec![],
            },
        )
        .unwrap();

        let event = read_event(&mut peer).unwrap().expect("expected event");
        assert_eq!(
            event,
            Event::ScanResult(ScanResult {
                request: 2,
                key: None,
                scanned: 0,
                candidates: 0,
                elapsed_ms: 0,
                error: Some("a key scan is already running".into()),
            })
        );

        write_command(&mut peer, &Command::Cancel { request: 1 }).unwrap();
        let cancelled = read_event(&mut peer)
            .unwrap()
            .expect("expected cancel result");
        match cancelled {
            Event::ScanResult(result) => {
                assert_eq!(result.request, 1);
                assert!(result.key.is_none());
                assert_eq!(result.error.as_deref(), Some("scan cancelled"));
            }
            other => panic!("expected ScanResult, got {other:?}"),
        }

        write_command(&mut peer, &Command::Shutdown).unwrap();
        assert_eq!(loop_thread.join().unwrap(), Ok(()));
        assert!(capture_stop.load(Ordering::Relaxed));
        assert!(observed_stop.load(Ordering::Relaxed));
    }

    #[test]
    fn shutdown_command_sets_capture_stop_and_stops_active_scan() {
        let (helper_stream, mut peer) = UnixStream::pair().unwrap();
        let channels = HelperChannels::from_stream(helper_stream).unwrap();
        let capture_stop = Arc::new(AtomicBool::new(false));
        let (started_tx, started_rx) = mpsc::channel();
        let observed_stop = Arc::new(AtomicBool::new(false));
        let backend = Arc::new(BlockingScanBackend {
            started: Mutex::new(Some(started_tx)),
            observed_stop: Arc::clone(&observed_stop),
            alive: true,
        });

        let loop_stop = Arc::clone(&capture_stop);
        let loop_thread = std::thread::spawn(move || {
            run_command_loop(
                channels.commands,
                &channels.writer,
                &channels.shutdown,
                &loop_stop,
                backend,
            )
        });

        write_command(
            &mut peer,
            &Command::Scan {
                request: 10,
                packets: vec![],
            },
        )
        .unwrap();
        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("scan should start");

        write_command(&mut peer, &Command::Shutdown).unwrap();
        assert_eq!(loop_thread.join().unwrap(), Ok(()));
        assert!(capture_stop.load(Ordering::Relaxed));

        let deadline = Instant::now() + Duration::from_secs(2);
        while !observed_stop.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(observed_stop.load(Ordering::Relaxed));
    }

    #[test]
    fn fatal_scan_error_reports_status_only_when_target_is_alive() {
        for alive in [true, false] {
            let (helper_stream, mut peer) = UnixStream::pair().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let channels = HelperChannels::from_stream(helper_stream).unwrap();
            let capture_stop = Arc::new(AtomicBool::new(false));
            let backend = Arc::new(FailingScanBackend { alive });

            let loop_stop = Arc::clone(&capture_stop);
            let loop_thread = std::thread::spawn(move || {
                run_command_loop(
                    channels.commands,
                    &channels.writer,
                    &channels.shutdown,
                    &loop_stop,
                    backend,
                )
            });

            write_command(
                &mut peer,
                &Command::Scan {
                    request: 3,
                    packets: vec![],
                },
            )
            .unwrap();

            let event = read_event(&mut peer).unwrap();
            if alive {
                assert_eq!(
                    event,
                    Some(Event::Status {
                        fatal: true,
                        detail: "ptrace denied".into(),
                    })
                );
            } else {
                assert_eq!(event, None);
            }

            assert_eq!(loop_thread.join().unwrap(), Ok(()));
            assert!(capture_stop.load(Ordering::Relaxed));
        }
    }
}
