//! Linux network capture backend through a session-scoped pkexec helper. Core
//! never receives raw packet sockets, game memory, or unauthenticated key
//! candidates.
use std::fs;
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use super::helper::{Command as HelperCommand, Event, ScanResult, procfs, write_command};
use super::unix_network::{AuthGuard, HelperChild, ReaderTermination, UnixBackend};
use crate::platform_capabilities::{clean_helper_command, helper_path, probe_helper};
use crate::vrchat_process::ProcessIdentity;

pub(super) struct LinuxBackend;

pub(super) struct RuntimeDir(PathBuf);

impl Drop for RuntimeDir {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("network.sock"));
        let _ = fs::remove_dir(&self.0);
    }
}

impl UnixBackend for LinuxBackend {
    type Prepared = PathBuf;
    type Runtime = RuntimeDir;

    const READER_THREAD_NAME: &'static str = "vrcs-linux-network";
    const VERSION_MISMATCH_ERROR: &'static str =
        "The installed network helper is incompatible with this VRCS build";

    fn prepare() -> Result<Self::Prepared, String> {
        let helper = helper_path().ok_or(
            "Linux network capture requires a root-installed VRCS system package (/usr/bin/vrcs-desktop) with /usr/bin/pkexec",
        )?;
        probe_helper(&helper)?;
        if !Path::new("/usr/bin/pkexec").is_file() {
            return Err(
                "Cannot authorize network capture: /usr/bin/pkexec is not installed".into(),
            );
        }
        Ok(helper)
    }

    fn create_runtime() -> Result<(Self::Runtime, PathBuf), String> {
        runtime_path()
    }

    fn spawn_helper(
        helper: &Self::Prepared,
        _runtime: &Self::Runtime,
        socket_path: &Path,
        owner: ProcessIdentity,
        token: &str,
        auth: AuthGuard,
    ) -> Result<HelperChild, String> {
        let mut command = clean_helper_command("/usr/bin/pkexec");
        command
            .arg("--disable-internal-agent")
            .arg(helper)
            .arg("--network-helper")
            .arg("--socket")
            .arg(socket_path)
            .arg("--pid")
            .arg(owner.pid.to_string())
            .arg("--starttime")
            .arg(owner.created.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // Pipe helper stderr into tracing so diagnostics never corrupt a TUI screen.
            .stderr(Stdio::piped());
        let mut child = HelperChild::spawn_with_guard(&mut command, auth)?;
        if let Some(stderr) = child.process().stderr.take() {
            let _ = std::thread::Builder::new()
                .name("vrcs-linux-helper-stderr".into())
                .spawn(move || {
                    use std::io::{BufRead, BufReader};
                    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                        if !line.trim().is_empty() {
                            tracing::warn!(target: "vrcs_core::player_audio::helper", "{line}");
                        }
                    }
                });
        }
        if let Some(mut stdin) = child.process().stdin.take()
            && let Err(error) = stdin.write_all(token.as_bytes())
        {
            if error.kind() == std::io::ErrorKind::BrokenPipe
                && let Some((state, _)) = child
                    .try_wait_and_clear()
                    .map_err(|wait_err| wait_err.to_string())?
            {
                return Err(helper_failure(state.code()));
            }
            return Err(format!("Cannot authorize the network helper: {error}"));
        }
        Ok(child)
    }

    fn owner_exited(owner: ProcessIdentity) -> bool {
        procfs::exited(owner.pid, owner.created)
    }

    fn check_child_exit(child: &mut HelperChild) -> Result<Option<String>, std::io::Error> {
        Ok(child
            .try_wait_and_clear()?
            .map(|(status, _)| helper_failure(status.code())))
    }

    fn verify_peer(stream: &UnixStream) -> Result<(), String> {
        verify_helper_peer(stream)
    }

    fn unexpected_hello_event(_event: Option<Event>) -> String {
        "The network helper did not identify itself".into()
    }

    fn log_scan_result(result: &ScanResult) {
        tracing::debug!(
            request = result.request,
            scanned = result.scanned,
            candidates = result.candidates,
            elapsed_ms = result.elapsed_ms,
            matched = result.key.is_some(),
            "Linux network helper key scan completed"
        );
    }

    fn format_reader_termination(reason: ReaderTermination<'_>) -> String {
        match reason {
            ReaderTermination::FatalStatus(detail) => detail.to_string(),
            ReaderTermination::UnexpectedHello
            | ReaderTermination::StreamError(_)
            | ReaderTermination::Closed => "The network helper connection closed".into(),
        }
    }

    fn shutdown_helper(writer: &mut UnixStream, child: &mut HelperChild) {
        // Send Shutdown reliably within a short timeout so the helper can zeroize
        // key material before HelperChild::drop kills any remaining process.
        let _ = writer.set_write_timeout(Some(Duration::from_millis(100)));
        let _ = write_command(writer, &HelperCommand::Shutdown);
        let _ = writer.shutdown(std::net::Shutdown::Both);
        for _ in 0..5 {
            if child.try_wait_exited() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(test)]
    fn test_runtime(path: PathBuf) -> Self::Runtime {
        RuntimeDir(path)
    }
}

fn runtime_path() -> Result<(RuntimeDir, PathBuf), String> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::geteuid() })));
    if !base.is_dir() {
        return Err("No private runtime directory is available for network capture".into());
    }
    let directory = base.join(format!("vrcs-network-{}", uuid::Uuid::new_v4().simple()));
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder
        .create(&directory)
        .map_err(|error| format!("Cannot create network runtime directory: {error}"))?;
    let socket = directory.join("network.sock");
    Ok((RuntimeDir(directory), socket))
}

fn verify_helper_peer(stream: &UnixStream) -> Result<(), String> {
    let Ok((_, uid, _)) = procfs::peer_credentials(stream) else {
        return Err("The network helper credentials could not be verified".into());
    };
    if uid != 0 {
        return Err("The network helper did not run with root privileges".into());
    }
    Ok(())
}

fn helper_failure(code: Option<i32>) -> String {
    match code {
        Some(126) => "Network capture authorization was cancelled".into(),
        Some(127) => {
            "Network capture authorization failed; check polkit and the graphical authentication agent".into()
        }
        Some(code) => format!("The network helper exited ({code})"),
        None => "The network helper exited".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::helper::VERSION;

    #[test]
    fn parses_helper_version_for_matching_and_mismatched_protocols() {
        assert_eq!(
            crate::platform_capabilities::parse_helper_version(&format!(
                "vrcs-network-helper 0.1.0 (protocol {VERSION})\n"
            )),
            Ok(())
        );
        assert!(
            crate::platform_capabilities::parse_helper_version(
                "vrcs-network-helper 0.1.0 (protocol 9999)\n"
            )
            .is_err()
        );
    }
}
