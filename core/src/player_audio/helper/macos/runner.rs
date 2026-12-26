//! CLI parsing, privilege validation, and command loop for the macOS network helper.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use super::super::Event;
use super::super::unix_runner::{self, HelperChannels, ScanBackend, ScanOutcome};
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

struct MacosScanBackend {
    owner: ProcessIdentity,
    expected_uid: u32,
    task: Arc<MachTask>,
}

impl ScanBackend for MacosScanBackend {
    fn validate_target(&self) -> Result<(), String> {
        validate_target(self.owner, self.expected_uid)
    }

    fn target_is_alive(&self) -> bool {
        vrchat_process::is_alive(self.owner)
    }

    fn scan(
        &self,
        packets: &[Vec<u8>],
        stop: &AtomicBool,
        deadline: Instant,
        progress: impl FnMut(u64, u64, u64) + Send,
    ) -> io::Result<ScanOutcome> {
        scan_memory(
            self.task.port(),
            self.owner,
            packets,
            stop,
            deadline,
            progress,
        )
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

pub(crate) fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let mut args = args.into_iter().peekable();
    if unix_runner::maybe_print_version(&mut args) {
        return Ok(());
    }
    unix_runner::disable_core_dumps()?;
    if unsafe { libc::geteuid() } != 0 {
        return Err("must run with administrator privileges".into());
    }

    let parsed = parse_args(args)?;
    verify_private_parent(&parsed.socket, parsed.expected_uid)?;
    let token = read_and_remove_token(&parsed.token_file, parsed.expected_uid)?;

    let stream = UnixStream::connect(&parsed.socket)
        .map_err(|error| format!("cannot connect to VRCS: {error}"))?;
    verify_peer_uid(&stream, parsed.expected_uid)?;
    let channels = HelperChannels::from_stream(stream)?;

    validate_target(parsed.owner, parsed.expected_uid)?;
    let task = match MachTask::for_pid(parsed.owner.pid) {
        Ok(task) => Arc::new(task),
        Err(detail) => {
            let _ = unix_runner::send(
                &channels.writer,
                Event::Status {
                    fatal: true,
                    detail: detail.clone(),
                },
            );
            return Err(detail);
        }
    };

    channels.send_hello(
        token,
        parsed.owner.pid,
        parsed.owner.created,
        monotonic_us(),
    )?;

    let capture_stop = Arc::new(AtomicBool::new(false));
    let owner = parsed.owner;
    let _packet_thread = unix_runner::spawn_capture_thread(
        Some("vrcs-macos-bpf"),
        &capture_stop,
        &channels.writer,
        &channels.shutdown,
        move |stop, writer| capture_loop(owner, stop, writer),
    )?;
    unix_runner::run_command_loop(
        channels.commands,
        &channels.writer,
        &channels.shutdown,
        &capture_stop,
        Arc::new(MacosScanBackend {
            owner: parsed.owner,
            expected_uid: parsed.expected_uid,
            task,
        }),
    )
}
