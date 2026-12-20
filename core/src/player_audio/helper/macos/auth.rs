//! Security, peer identity, token validation, and monotonic clock helpers for macOS.

use std::fs;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::vrchat_process::{self, ProcessIdentity};

pub(super) fn verify_private_parent(socket: &Path, expected_uid: u32) -> Result<(), String> {
    let parent = socket.parent().ok_or("invalid socket path")?;
    let meta = fs::symlink_metadata(parent).map_err(|_| "cannot inspect socket directory")?;
    if !meta.file_type().is_dir() || meta.uid() != expected_uid || meta.mode() & 0o077 != 0 {
        return Err("socket directory is not private to the caller".into());
    }
    Ok(())
}

pub(super) fn read_and_remove_token(path: &Path, expected_uid: u32) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "cannot inspect authorization token")?;
    if !meta.file_type().is_file() || meta.uid() != expected_uid || meta.mode() & 0o077 != 0 {
        let _ = fs::remove_file(path);
        return Err("authorization token file is not private to the caller".into());
    }
    let mut token = String::new();
    let read_res = fs::File::open(path).and_then(|file| file.take(257).read_to_string(&mut token));
    let _ = fs::remove_file(path);
    read_res.map_err(|error| format!("cannot read authorization token: {error}"))?;
    let token = token.trim().to_string();
    if token.is_empty() || token.len() > 128 {
        return Err("invalid authorization token".into());
    }
    Ok(token)
}

pub(super) fn verify_peer_uid(stream: &UnixStream, expected_uid: u32) -> Result<(), String> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
        return Err("cannot verify the VRCS peer".into());
    }
    if uid != expected_uid {
        return Err("VRCS peer uid does not match caller".into());
    }
    Ok(())
}

pub(super) fn validate_target(owner: ProcessIdentity, expected_uid: u32) -> Result<(), String> {
    if vrchat_process::identity(owner.pid)? != owner {
        return Err("VRChat process restarted".into());
    }
    if vrchat_process::uid(owner.pid)? != expected_uid {
        return Err("VRChat process does not belong to the caller".into());
    }
    Ok(())
}

pub(super) fn monotonic_us() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    (ts.tv_sec as u64)
        .saturating_mul(1_000_000)
        .saturating_add(ts.tv_nsec as u64 / 1000)
}
