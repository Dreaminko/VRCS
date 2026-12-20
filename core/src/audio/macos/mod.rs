//! Native macOS audio capture through Core Audio (passive AUHAL + macOS 14.2+ Process Taps).

mod capture;
mod devices;
mod ffi;

pub(crate) use capture::capture_main;
pub(crate) use devices::list_devices;
pub(crate) use devices::source_matches_key;

use super::{AudioError, CaptureSource};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum DeviceDirection {
    Render,
    Capture,
}

#[derive(Clone, Debug)]
pub(crate) enum CaptureTarget {
    Process(u32),
    Device {
        backend_id: Option<String>,
        direction: DeviceDirection,
    },
}

pub(crate) fn resolve_device_id(_id: i64, _source: CaptureSource) -> Result<String, AudioError> {
    Err(AudioError::with_code(
        crate::platform_capabilities::DEVICE_KEY_UNSUPPORTED,
        "macOS audio devices require a Core Audio device key; select the device again",
    ))
}

pub(crate) fn find_process_id(name: &str) -> Result<Option<u32>, AudioError> {
    if name.eq_ignore_ascii_case("VRChat.exe") || name.eq_ignore_ascii_case("VRChat") {
        return crate::vrchat_process::game()
            .map(|found| found.map(|(owner, _)| owner.pid))
            .map_err(|detail| AudioError::with_code("audio.unavailable", detail));
    }

    let target = name.to_ascii_lowercase();
    let self_pid = std::process::id();
    let pids = crate::vrchat_process::list_same_uid_pids()
        .map_err(|detail| AudioError::with_code("audio.unavailable", detail))?;

    for pid in pids {
        if pid == self_pid {
            continue;
        }
        if let Some(proc_name) = crate::vrchat_process::process_name(pid)
            && proc_name.trim().eq_ignore_ascii_case(&target)
        {
            return Ok(Some(pid));
        }
        let exe = crate::vrchat_process::executable_path(pid);
        if let Some(base) = exe.file_name().and_then(|s| s.to_str())
            && base.eq_ignore_ascii_case(&target)
        {
            return Ok(Some(pid));
        }
        if let Some(args) = crate::vrchat_process::process_args(pid)
            && let Some(argv0) = args.first()
        {
            let base = argv0.rsplit(['/', '\\']).next().unwrap_or(argv0);
            if base.eq_ignore_ascii_case(&target) {
                return Ok(Some(pid));
            }
        }
    }
    Ok(None)
}
