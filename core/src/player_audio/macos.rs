//! macOS network capture backend backed by a session-scoped privileged helper
//! launched via osascript (`with administrator privileges`).
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::helper::{Command as HelperCommand, Event, ScanResult, write_command};
use super::unix_network::{AuthGuard, HelperChild, ReaderTermination, UnixBackend};
use crate::platform_capabilities::current_executable;
use crate::vrchat_process::{self, ProcessIdentity};

pub(super) struct MacosBackend;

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

pub(super) struct RuntimeDir(PathBuf);

impl RuntimeDir {
    fn create() -> Result<(Self, PathBuf), String> {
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
        Ok((Self(dir), sock))
    }

    fn token_path(&self) -> PathBuf {
        self.0.join("t")
    }
}

impl Drop for RuntimeDir {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("s"));
        let _ = fs::remove_file(self.0.join("t"));
        let _ = fs::remove_dir(&self.0);
    }
}

impl UnixBackend for MacosBackend {
    type Prepared = PathBuf;
    type Runtime = RuntimeDir;

    const READER_THREAD_NAME: &'static str = "vrcs-macos-network";
    const VERSION_MISMATCH_ERROR: &'static str =
        "The network helper protocol does not match this VRCS build";

    fn prepare() -> Result<Self::Prepared, String> {
        let exe = current_executable()
            .ok_or("Cannot resolve the current VRCS executable path for helper launch")?;
        if !Path::new("/usr/bin/osascript").is_file() {
            return Err("Cannot authorize network capture: /usr/bin/osascript is missing".into());
        }
        Ok(exe)
    }

    fn on_open_error(error: &str) {
        tracing::warn!(%error, "macOS network helper startup failed");
    }

    fn create_runtime() -> Result<(Self::Runtime, PathBuf), String> {
        RuntimeDir::create()
    }

    fn configure_socket(socket_path: &Path) -> std::io::Result<()> {
        fs::set_permissions(socket_path, fs::Permissions::from_mode(0o600))
    }

    fn spawn_helper(
        exe: &Self::Prepared,
        runtime: &Self::Runtime,
        socket_path: &Path,
        owner: ProcessIdentity,
        token: &str,
        auth: AuthGuard,
    ) -> Result<HelperChild, String> {
        let token_path = runtime.token_path();
        if let Err(error) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&token_path)
            .and_then(|mut file| file.write_all(token.as_bytes()))
        {
            return Err(format!("Cannot write helper authorization token: {error}"));
        }

        let uid = unsafe { libc::geteuid() };
        let script = helper_command_script(exe, socket_path, &token_path, owner, uid);
        let mut command = Command::new("/usr/bin/osascript");
        command
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = HelperChild::spawn_with_guard(&mut command, auth)?;
        if let Some(mut stdin) = child.process().stdin.take() {
            let _ = stdin.write_all(script.as_bytes());
        }
        Ok(child)
    }

    fn owner_exited(owner: ProcessIdentity) -> bool {
        !vrchat_process::is_alive(owner)
    }

    fn check_child_exit(child: &mut HelperChild) -> Result<Option<String>, std::io::Error> {
        Ok(child
            .try_wait_and_clear()?
            .map(|(status, stderr)| format_exit_failure(status.code(), &stderr)))
    }

    fn verify_peer(stream: &UnixStream) -> Result<(), String> {
        verify_helper_root_peer(stream)
    }

    fn configure_accepted_stream(stream: &UnixStream) -> Result<(), String> {
        // macOS/BSD inherits O_NONBLOCK from a non-blocking UnixListener onto accepted streams.
        stream
            .set_nonblocking(false)
            .map_err(|error| error.to_string())
    }

    fn unexpected_hello_event(event: Option<Event>) -> String {
        match event {
            Some(Event::Status { detail, .. }) => detail,
            _ => "The network helper did not identify itself".into(),
        }
    }

    fn log_scan_result(result: &ScanResult) {
        tracing::debug!(
            request = result.request,
            scanned = result.scanned,
            candidates = result.candidates,
            elapsed_ms = result.elapsed_ms,
            matched = result.key.is_some(),
            "macOS network helper key scan completed"
        );
    }

    fn format_reader_termination(reason: ReaderTermination<'_>) -> String {
        match reason {
            ReaderTermination::FatalStatus(detail) => {
                tracing::warn!(%detail, "macOS network helper fatal status");
                detail.to_string()
            }
            ReaderTermination::UnexpectedHello => {
                tracing::warn!("macOS network helper sent unexpected Hello event");
                "The network helper connection closed".into()
            }
            ReaderTermination::StreamError(error) => {
                tracing::warn!(%error, "macOS network helper stream error");
                format!("The network helper connection failed: {error}")
            }
            ReaderTermination::Closed => {
                tracing::warn!("macOS network helper connection closed unexpectedly");
                "The network helper connection closed".into()
            }
        }
    }

    fn shutdown_helper(writer: &mut UnixStream, _child: &mut HelperChild) {
        if let Ok(mut cloned) = writer.try_clone() {
            let _ = write_command(&mut cloned, &HelperCommand::Shutdown);
        }
        let _ = writer.shutdown(Shutdown::Both);
    }

    #[cfg(test)]
    fn test_runtime(path: PathBuf) -> Self::Runtime {
        RuntimeDir(path)
    }
}

fn format_exit_failure(code: Option<i32>, stderr: &str) -> String {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("canceled") || stderr.contains("-128") {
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
        match (code, detail.is_empty()) {
            (Some(code), false) => {
                format!("Network helper exited before startup (code {code}): {detail}")
            }
            (Some(code), true) => format!("Network helper exited before startup (code {code})"),
            (None, false) => format!("Network helper exited before startup: {detail}"),
            (None, true) => "Network helper exited before startup".into(),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn runtime_dir_socket_binds_within_sun_len() {
        let (_runtime, sock) = RuntimeDir::create().unwrap();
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
