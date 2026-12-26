use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use super::unix_runner::{self, HelperChannels, ScanBackend, ScanOutcome};
use super::{Event, capture, procfs, scan};

struct FsUidGuard;
impl Drop for FsUidGuard {
    fn drop(&mut self) {
        unsafe { libc::setfsuid(0) };
    }
}

struct LinuxScanBackend {
    pid: u32,
    starttime: u64,
    expected_uid: u32,
}

impl ScanBackend for LinuxScanBackend {
    fn validate_target(&self) -> Result<(), String> {
        procfs::validate_target(self.pid, self.starttime, self.expected_uid)
            .map_err(|error| error.to_string())
    }

    fn target_is_alive(&self) -> bool {
        !procfs::exited(self.pid, self.starttime)
    }

    fn scan(
        &self,
        packets: &[Vec<u8>],
        stop: &AtomicBool,
        deadline: Instant,
        progress: impl FnMut(u64, u64, u64) + Send,
    ) -> io::Result<ScanOutcome> {
        scan::scan(
            self.pid,
            self.starttime,
            self.expected_uid,
            packets,
            stop,
            deadline,
            progress,
        )
    }
}

const CAP_NET_ADMIN: u32 = 12;
const CAP_NET_RAW: u32 = 13;
const CAP_SYS_PTRACE: u32 = 19;
const INITIAL_CAPS: u32 = (1 << CAP_NET_ADMIN) | (1 << CAP_NET_RAW) | (1 << CAP_SYS_PTRACE);
const RUNTIME_CAPS: u32 = 1 << CAP_SYS_PTRACE;
const LINUX_CAPABILITY_VERSION_3: u32 = 0x2008_0522;
const PR_SET_NO_NEW_PRIVS: libc::c_int = 38;

#[repr(C)]
struct CapHeader {
    version: u32,
    pid: libc::c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CapData {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

fn apply_capabilities(mask: u32) -> Result<(), String> {
    let mut header = CapHeader {
        version: LINUX_CAPABILITY_VERSION_3,
        pid: 0,
    };
    let mut data = [CapData::default(); 2];
    if unsafe { libc::syscall(libc::SYS_capget, &mut header, data.as_mut_ptr()) } != 0 {
        return Err(format!("capget failed: {}", io::Error::last_os_error()));
    }
    let allowed = data[0].permitted & mask;
    data[0] = CapData {
        effective: allowed,
        permitted: allowed,
        inheritable: 0,
    };
    data[1] = CapData::default();
    if unsafe { libc::syscall(libc::SYS_capset, &mut header, data.as_ptr()) } != 0 {
        return Err(format!("capset failed: {}", io::Error::last_os_error()));
    }
    Ok(())
}

fn drop_to_user_with_caps(uid: u32, gid: u32, caps_mask: u32) -> Result<(), String> {
    if unsafe { libc::prctl(libc::PR_SET_KEEPCAPS, 1, 0, 0, 0) } != 0 {
        return Err(format!(
            "cannot retain helper capabilities across UID drop: {}",
            io::Error::last_os_error()
        ));
    }
    if unsafe { libc::setgroups(0, std::ptr::null()) } != 0 {
        return Err(format!(
            "cannot clear helper supplementary groups: {}",
            io::Error::last_os_error()
        ));
    }
    if unsafe { libc::setresgid(gid, gid, gid) } != 0 {
        return Err(format!(
            "cannot drop helper GID: {}",
            io::Error::last_os_error()
        ));
    }
    if unsafe { libc::setresuid(uid, uid, uid) } != 0 {
        return Err(format!(
            "cannot drop helper UID: {}",
            io::Error::last_os_error()
        ));
    }
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err(format!(
            "cannot disable helper core dumps after UID drop: {}",
            io::Error::last_os_error()
        ));
    }
    apply_capabilities(caps_mask)?;
    if unsafe { libc::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(format!(
            "cannot enable PR_SET_NO_NEW_PRIVS: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

pub(crate) fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let mut args = args.into_iter().peekable();
    if unix_runner::maybe_print_version(&mut args) {
        return Ok(());
    }
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err(format!(
            "cannot disable helper core dumps: {}",
            io::Error::last_os_error()
        ));
    }
    unix_runner::disable_core_dumps()?;
    if unsafe { libc::geteuid() } != 0 {
        return Err("must run as root through pkexec".into());
    }
    let expected_uid = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|uid| *uid != 0)
        .ok_or("missing or invalid PKEXEC_UID")?;
    let parent = unsafe { libc::getppid() };
    if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) } != 0 {
        return Err(format!(
            "cannot bind helper to parent lifetime: {}",
            io::Error::last_os_error()
        ));
    }
    if parent == 1 || unsafe { libc::getppid() } != parent {
        return Err("VRCS exited before helper startup".into());
    }
    let mut socket = None;
    let mut pid = None;
    let mut starttime = None;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--socket" => socket = Some(PathBuf::from(args.next().ok_or("missing socket")?)),
            "--pid" => {
                pid = Some(
                    args.next()
                        .ok_or("missing pid")?
                        .parse::<u32>()
                        .map_err(|_| "invalid pid".to_string())?,
                );
            }
            "--starttime" => {
                starttime = Some(
                    args.next()
                        .ok_or("missing starttime")?
                        .parse::<u64>()
                        .map_err(|_| "invalid starttime".to_string())?,
                );
            }
            _ => return Err("unknown argument".into()),
        }
    }
    let socket = socket.ok_or("missing --socket")?;
    let pid = pid
        .filter(|pid| *pid > 0 && *pid <= i32::MAX as u32)
        .ok_or("invalid --pid")?;
    let starttime = starttime.ok_or("missing --starttime")?;
    procfs::parent_is_private(&socket, Some(expected_uid))?;

    let mut token = String::new();
    io::stdin()
        .take(257)
        .read_to_string(&mut token)
        .map_err(|error| format!("cannot read authorization token: {error}"))?;
    if token.len() > 256 {
        return Err("invalid authorization token".into());
    }
    let token = token.trim().to_string();
    if token.is_empty() || token.len() > 128 {
        return Err("invalid authorization token".into());
    }
    let stream = {
        let _fsuid = FsUidGuard;
        unsafe { libc::setfsuid(expected_uid) };
        UnixStream::connect(&socket).map_err(|error| format!("cannot connect to VRCS: {error}"))?
    };
    let expected_gid = verify_peer(&stream, expected_uid)?;
    drop_to_user_with_caps(expected_uid, expected_gid, INITIAL_CAPS)?;
    // setresuid() clears the parent-death signal on Linux; restore it immediately.
    if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) } != 0 {
        return Err(format!(
            "cannot bind helper to parent lifetime after UID drop: {}",
            io::Error::last_os_error()
        ));
    }
    if unsafe { libc::getppid() } != parent {
        return Err("VRCS exited before helper startup".into());
    }
    let channels = HelperChannels::from_stream(stream)?;
    channels.send_hello(token, pid, starttime, procfs::monotonic_us())?;
    let capture = procfs::validate_target(pid, starttime, expected_uid)
        .map_err(|error| error.to_string())
        .and_then(|()| capture::Capture::open(pid, starttime));
    let capture = match capture {
        Ok(capture) => {
            // Socket is open and filter-locked; permanently drop CAP_NET_RAW and CAP_NET_ADMIN.
            apply_capabilities(RUNTIME_CAPS)?;
            capture
        }
        Err(_) if procfs::exited(pid, starttime) => return Ok(()),
        Err(error) => {
            let _ = apply_capabilities(RUNTIME_CAPS);
            let _ = unix_runner::send(
                &channels.writer,
                Event::Status {
                    fatal: true,
                    detail: error.clone(),
                },
            );
            return Err(error);
        }
    };
    let capture_stop = capture.stop_flag();
    let _packet_thread = unix_runner::spawn_capture_thread(
        None,
        &capture_stop,
        &channels.writer,
        &channels.shutdown,
        move |_stop, writer| capture.run(writer),
    )?;
    unix_runner::run_command_loop(
        channels.commands,
        &channels.writer,
        &channels.shutdown,
        &capture_stop,
        Arc::new(LinuxScanBackend {
            pid,
            starttime,
            expected_uid,
        }),
    )
}

fn verify_peer(stream: &UnixStream, expected_uid: u32) -> Result<u32, String> {
    let (_, uid, gid) =
        procfs::peer_credentials(stream).map_err(|_| "cannot verify the VRCS peer")?;
    if uid != expected_uid {
        return Err("VRCS peer uid does not match pkexec caller".into());
    }
    Ok(gid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_peer_requires_matching_caller_uid() {
        let (a, _b) = UnixStream::pair().unwrap();
        let current_uid = unsafe { libc::getuid() };
        let current_gid = unsafe { libc::getgid() };
        assert_eq!(verify_peer(&a, current_uid).unwrap(), current_gid);
        assert_eq!(
            verify_peer(&a, current_uid.wrapping_add(1)).unwrap_err(),
            "VRCS peer uid does not match pkexec caller"
        );
    }
}
