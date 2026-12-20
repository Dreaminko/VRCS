//! Core Audio hardware device enumeration, UID resolution, and process object lookup.

use std::collections::BTreeSet;
use std::ptr;

use super::super::{AudioError, CaptureSource};
use super::DeviceDirection;
use super::ffi::*;
use crate::models::AudioDevice;

pub(super) const AGGREGATE_UID_PREFIX: &str = "app.vrcs.tap-aggregate.";
const INPUT_KEY_PREFIX: &str = "coreaudio:input:";
const OUTPUT_KEY_PREFIX: &str = "coreaudio:output:";

#[derive(Clone, Debug)]
pub(super) struct ResolvedDevice {
    pub device_id: AudioObjectID,
    pub uid: String,
    pub device: AudioDevice,
}

pub(super) fn device_key(direction: DeviceDirection, uid: &str) -> String {
    match direction {
        DeviceDirection::Capture => format!("{INPUT_KEY_PREFIX}{uid}"),
        DeviceDirection::Render => format!("{OUTPUT_KEY_PREFIX}{uid}"),
    }
}

pub(super) fn parse_device_key(key: &str) -> Option<(DeviceDirection, &str)> {
    if let Some(uid) = key.strip_prefix(INPUT_KEY_PREFIX)
        && !uid.is_empty()
    {
        return Some((DeviceDirection::Capture, uid));
    }
    if let Some(uid) = key.strip_prefix(OUTPUT_KEY_PREFIX)
        && !uid.is_empty()
    {
        return Some((DeviceDirection::Render, uid));
    }
    None
}

pub(super) fn default_device_id(direction: DeviceDirection) -> Option<AudioObjectID> {
    let selector = match direction {
        DeviceDirection::Capture => kAudioHardwarePropertyDefaultInputDevice,
        DeviceDirection::Render => kAudioHardwarePropertyDefaultOutputDevice,
    };
    let address = property_address(selector, kAudioObjectPropertyScopeGlobal);
    let device_id: AudioObjectID = get_property_value(kAudioObjectSystemObject, &address).ok()?;
    (device_id != kAudioObjectUnknown).then_some(device_id)
}

pub(super) fn device_is_alive(device_id: AudioObjectID) -> bool {
    if device_id == kAudioObjectUnknown {
        return false;
    }
    let address = property_address(
        kAudioDevicePropertyDeviceIsAlive,
        kAudioObjectPropertyScopeGlobal,
    );
    get_property_value::<u32>(device_id, &address).is_ok_and(|alive| alive != 0)
}

pub(super) fn device_uid(device_id: AudioObjectID) -> Result<String, AudioError> {
    let address = property_address(
        kAudioDevicePropertyDeviceUID,
        kAudioObjectPropertyScopeGlobal,
    );
    get_cf_string_property(device_id, &address)
        .map_err(|status| osstatus_err("Failed to query Core Audio device UID", status))
}

fn device_name(device_id: AudioObjectID) -> String {
    let address = property_address(kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal);
    get_cf_string_property(device_id, &address)
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("Audio Device {device_id}"))
}

pub(super) fn device_nominal_sample_rate(device_id: AudioObjectID) -> u32 {
    let address = property_address(
        kAudioDevicePropertyNominalSampleRate,
        kAudioObjectPropertyScopeGlobal,
    );
    get_property_value::<f64>(device_id, &address)
        .ok()
        .filter(|rate| rate.is_finite() && *rate >= 8_000.0)
        .map(|rate| rate.round() as u32)
        .unwrap_or(48_000)
}

fn direction_channels(device_id: AudioObjectID, direction: DeviceDirection) -> u32 {
    let scope = match direction {
        DeviceDirection::Capture => kAudioObjectPropertyScopeInput,
        DeviceDirection::Render => kAudioObjectPropertyScopeOutput,
    };
    let address = property_address(kAudioDevicePropertyStreamConfiguration, scope);
    let mut size = 0u32;
    let status =
        unsafe { AudioObjectGetPropertyDataSize(device_id, &address, 0, ptr::null(), &mut size) };
    if status != 0 || size < std::mem::size_of::<u32>() as u32 {
        return 0;
    }
    let words = (size as usize).div_ceil(std::mem::size_of::<u64>());
    let mut storage = vec![0u64; words.max(2)];
    let status = unsafe {
        AudioObjectGetPropertyData(
            device_id,
            &address,
            0,
            ptr::null(),
            &mut size,
            storage.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return 0;
    }
    let list = unsafe { &*(storage.as_ptr() as *const AudioBufferList) };
    let buffer_count = list.mNumberBuffers as usize;
    let max_fit = (size as usize).saturating_sub(std::mem::offset_of!(AudioBufferList, mBuffers))
        / std::mem::size_of::<AudioBuffer>();
    let safe_count = buffer_count.min(max_fit);
    let buffers = unsafe { std::slice::from_raw_parts(list.mBuffers.as_ptr(), safe_count) };
    buffers.iter().map(|buf| buf.mNumberChannels).sum()
}

fn inspect_device_direction(
    device_id: AudioObjectID,
    direction: DeviceDirection,
    default_id: Option<AudioObjectID>,
) -> Option<ResolvedDevice> {
    if !device_is_alive(device_id) {
        return None;
    }
    let uid = device_uid(device_id).ok()?;
    if uid.is_empty() || uid.starts_with(AGGREGATE_UID_PREFIX) {
        return None;
    }
    let channels = direction_channels(device_id, direction);
    if channels == 0 {
        return None;
    }
    let key = device_key(direction, &uid);
    let sample_rate = device_nominal_sample_rate(device_id);
    let is_loopback = direction == DeviceDirection::Render;
    let device = AudioDevice {
        id: crate::audio::device_id(&key),
        device_key: Some(key),
        name: device_name(device_id),
        is_default: default_id == Some(device_id),
        is_loopback,
        sample_rate,
        channels,
    };
    Some(ResolvedDevice {
        device_id,
        uid,
        device,
    })
}

pub(crate) fn list_devices() -> Result<Vec<AudioDevice>, AudioError> {
    let address = property_address(
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
    );
    let device_ids: Vec<AudioObjectID> = get_property_vec(kAudioObjectSystemObject, &address)
        .map_err(|status| osstatus_err("Failed to enumerate Core Audio devices", status))?;
    let default_input = default_device_id(DeviceDirection::Capture);
    let default_output = default_device_id(DeviceDirection::Render);

    let mut devices = Vec::with_capacity(device_ids.len());
    for id in device_ids {
        if let Some(input) = inspect_device_direction(id, DeviceDirection::Capture, default_input) {
            devices.push(input.device);
        }
        if let Some(output) = inspect_device_direction(id, DeviceDirection::Render, default_output)
        {
            devices.push(output.device);
        }
    }

    devices.sort_by(|left, right| {
        left.is_loopback
            .cmp(&right.is_loopback)
            .then_with(|| right.is_default.cmp(&left.is_default))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.device_key.cmp(&right.device_key))
    });
    Ok(devices)
}

pub(super) fn resolve_device(
    backend_id: Option<&str>,
    direction: DeviceDirection,
) -> Result<ResolvedDevice, AudioError> {
    let default_id = default_device_id(direction);
    if let Some(key) = backend_id {
        let Some((key_direction, _)) = parse_device_key(key) else {
            return Err(AudioError::with_code(
                crate::platform_capabilities::DEVICE_KEY_UNSUPPORTED,
                "Selected audio device key is not a macOS Core Audio identity; select it again",
            ));
        };
        if key_direction != direction {
            return Err(AudioError::with_code(
                crate::platform_capabilities::DEVICE_KEY_UNSUPPORTED,
                "Selected audio device key does not match the capture direction; select it again",
            ));
        }
        let address = property_address(
            kAudioHardwarePropertyDevices,
            kAudioObjectPropertyScopeGlobal,
        );
        let device_ids: Vec<AudioObjectID> =
            get_property_vec(kAudioObjectSystemObject, &address)
                .map_err(|status| osstatus_err("Failed to enumerate Core Audio devices", status))?;
        for id in device_ids {
            if let Some(resolved) = inspect_device_direction(id, direction, default_id)
                && resolved.device.device_key.as_deref() == Some(key)
            {
                return Ok(resolved);
            }
        }
        return Err(AudioError::with_code(
            "audio.device_unavailable",
            "The selected Core Audio device is no longer available",
        ));
    }

    let Some(default_id) = default_id else {
        return Err(AudioError::retryable_with_code(
            "audio.device_unavailable",
            "No default Core Audio device is currently available",
        ));
    };
    inspect_device_direction(default_id, direction, Some(default_id)).ok_or_else(|| {
        AudioError::retryable_with_code(
            "audio.device_unavailable",
            "The default Core Audio device is currently unavailable",
        )
    })
}

pub(super) fn translate_pid_to_process_object(pid: u32) -> Option<AudioObjectID> {
    let pid_i32 = i32::try_from(pid).ok()?;
    let address = property_address(
        kAudioHardwarePropertyTranslatePIDToProcessObject,
        kAudioObjectPropertyScopeGlobal,
    );
    let mut obj_id: AudioObjectID = kAudioObjectUnknown;
    let mut size = std::mem::size_of::<AudioObjectID>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject,
            &address,
            std::mem::size_of::<i32>() as u32,
            (&pid_i32 as *const i32).cast(),
            &mut size,
            (&mut obj_id as *mut AudioObjectID).cast(),
        )
    };
    if status == 0 && obj_id != kAudioObjectUnknown {
        Some(obj_id)
    } else {
        None
    }
}

fn ancestor_pids(pid: u32, max_hops: usize) -> Vec<u32> {
    let mut chain = Vec::with_capacity(max_hops + 1);
    let mut current = pid;
    for _ in 0..=max_hops {
        chain.push(current);
        if current <= 1 {
            break;
        }
        let Some(parent) = crate::vrchat_process::parent_pid(current) else {
            break;
        };
        if parent == current || chain.contains(&parent) {
            break;
        }
        current = parent;
    }
    chain
}

fn is_wine_or_obelisk_audio_host(pid: u32) -> bool {
    let exe = crate::vrchat_process::executable_path(pid)
        .to_string_lossy()
        .to_ascii_lowercase();
    let name = crate::vrchat_process::process_name(pid)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let args = crate::vrchat_process::process_args(pid).unwrap_or_default();
    let is_emulated_token = |text: &str| {
        text.contains("vrchat")
            || text.contains("fexdarwin")
            || text.contains("wine")
            || text.contains("voile")
    };
    is_emulated_token(&exe)
        || is_emulated_token(&name)
        || args
            .iter()
            .any(|arg| is_emulated_token(&arg.to_ascii_lowercase()))
}

/// Find Core Audio process objects belonging to VRChat or its Wine/fexdarwin/Obelisk tree.
pub(super) fn find_matching_audio_process_objects(target_pid: u32) -> Vec<AudioObjectID> {
    let self_pid = std::process::id();
    let address = property_address(
        kAudioHardwarePropertyProcessObjectList,
        kAudioObjectPropertyScopeGlobal,
    );
    let Ok(process_objects) = get_property_vec::<AudioObjectID>(kAudioObjectSystemObject, &address)
    else {
        return Vec::new();
    };

    let target_ancestors = ancestor_pids(target_pid, 4);
    let mut matched = BTreeSet::new();
    let pid_addr = property_address(kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal);
    let running_out_addr = property_address(
        kAudioProcessPropertyIsRunningOutput,
        kAudioObjectPropertyScopeGlobal,
    );

    for obj_id in process_objects {
        let Ok(candidate_pid_raw) = get_property_value::<i32>(obj_id, &pid_addr) else {
            continue;
        };
        let Ok(candidate_pid) = u32::try_from(candidate_pid_raw) else {
            continue;
        };
        if candidate_pid == 0 || candidate_pid == self_pid {
            continue;
        }
        let candidate_ancestors = ancestor_pids(candidate_pid, 8);
        let is_target_or_descendant = candidate_ancestors.contains(&target_pid);
        let shares_launch_subtree = !is_target_or_descendant
            && candidate_ancestors.iter().take(5).any(|&anc| {
                anc > 1
                    && target_ancestors.contains(&anc)
                    && is_wine_or_obelisk_audio_host(candidate_pid)
            });

        if is_target_or_descendant || shares_launch_subtree {
            let running_out = get_property_value::<u32>(obj_id, &running_out_addr).unwrap_or(1);
            if running_out != 0 || candidate_pid == target_pid {
                matched.insert(obj_id);
            }
        }
    }

    if let Some(direct) = translate_pid_to_process_object(target_pid) {
        matched.insert(direct);
    }
    matched.into_iter().collect()
}

pub(crate) fn source_matches_key(key: &str, source: CaptureSource) -> bool {
    matches!(
        (parse_device_key(key), source),
        (
            Some((DeviceDirection::Capture, _)),
            CaptureSource::Microphone
        ) | (Some((DeviceDirection::Render, _)), CaptureSource::Speaker)
    )
}
