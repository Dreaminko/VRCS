//! Core Audio hardware device enumeration, UID resolution, and process object lookup.

use std::collections::{BTreeSet, HashMap, HashSet};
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

fn ancestor_pids_with<F>(pid: u32, max_hops: usize, mut parent_pid: F) -> Vec<u32>
where
    F: FnMut(u32) -> Option<u32>,
{
    let mut chain = Vec::with_capacity(max_hops + 1);
    let mut current = pid;
    for _ in 0..=max_hops {
        chain.push(current);
        if current <= 1 {
            break;
        }
        let Some(parent) = parent_pid(current) else {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct MatchingAudioProcesses {
    /// All process objects matching `target_pid` or its Wine/fexdarwin/Obelisk launch subtree,
    /// regardless of current running-output state. Used to register
    /// `kAudioProcessPropertyIsRunningOutput` listeners.
    pub candidate_objects: Vec<AudioObjectID>,
    /// Matching process objects that are currently outputting audio (or are the target PID itself)
    /// and should be included in the active process tap.
    pub active_objects: Vec<AudioObjectID>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PidClassification {
    is_target_or_descendant: bool,
    shares_launch_subtree: bool,
}

impl PidClassification {
    fn matches(self) -> bool {
        self.is_target_or_descendant || self.shares_launch_subtree
    }
}

pub(super) trait ProcessInspector {
    fn created_timestamp(&self, pid: u32) -> Option<u64>;
    fn parent_pid(&self, pid: u32) -> Option<u32>;
    fn is_wine_or_obelisk_audio_host(&self, pid: u32) -> bool;
}

struct OsProcessInspector;

impl ProcessInspector for OsProcessInspector {
    fn created_timestamp(&self, pid: u32) -> Option<u64> {
        crate::vrchat_process::identity(pid)
            .ok()
            .map(|id| id.created)
    }

    fn parent_pid(&self, pid: u32) -> Option<u32> {
        crate::vrchat_process::parent_pid(pid)
    }

    fn is_wine_or_obelisk_audio_host(&self, pid: u32) -> bool {
        is_wine_or_obelisk_audio_host(pid)
    }
}

/// Per-session PID classification cache keyed by `(pid, created_timestamp)`.
///
/// Caches ancestor-tree matching and Wine/Obelisk host classification so that
/// `proc_pidinfo`, `proc_pidpath`, and `sysctl` `KERN_PROCARGS2` execute at most
/// once per unique process instance, and evicts entries for PIDs that leave
/// `kAudioHardwarePropertyProcessObjectList`.
pub(super) struct ProcessMatchCache {
    target_pid: u32,
    target_ancestors: Vec<u32>,
    entries: HashMap<(u32, u64), PidClassification>,
}

impl ProcessMatchCache {
    pub(super) fn new(target_pid: u32) -> Self {
        Self::with_inspector(target_pid, &OsProcessInspector)
    }

    fn with_inspector(target_pid: u32, inspector: &impl ProcessInspector) -> Self {
        let target_ancestors = ancestor_pids_with(target_pid, 4, |pid| inspector.parent_pid(pid));
        Self {
            target_pid,
            target_ancestors,
            entries: HashMap::new(),
        }
    }

    fn classify_pid(
        &mut self,
        candidate_pid: u32,
        created: u64,
        inspector: &impl ProcessInspector,
    ) -> PidClassification {
        let key = (candidate_pid, created);
        if let Some(&cached) = self.entries.get(&key) {
            return cached;
        }
        let classification = if candidate_pid == self.target_pid {
            PidClassification {
                is_target_or_descendant: true,
                shares_launch_subtree: false,
            }
        } else {
            let candidate_ancestors =
                ancestor_pids_with(candidate_pid, 8, |pid| inspector.parent_pid(pid));
            let is_target_or_descendant = candidate_ancestors.contains(&self.target_pid);
            let shares_ancestor = !is_target_or_descendant
                && candidate_ancestors
                    .iter()
                    .take(5)
                    .any(|&anc| anc > 1 && self.target_ancestors.contains(&anc));
            let shares_launch_subtree =
                shares_ancestor && inspector.is_wine_or_obelisk_audio_host(candidate_pid);
            PidClassification {
                is_target_or_descendant,
                shares_launch_subtree,
            }
        };
        self.entries.insert(key, classification);
        classification
    }

    fn evaluate_candidates<F>(
        &mut self,
        candidates: &[(AudioObjectID, u32)],
        self_pid: u32,
        direct_target_obj: Option<AudioObjectID>,
        inspector: &impl ProcessInspector,
        mut is_running_output: F,
    ) -> MatchingAudioProcesses
    where
        F: FnMut(AudioObjectID) -> bool,
    {
        let mut candidate_objects = BTreeSet::new();
        let mut active_objects = BTreeSet::new();
        let mut seen_keys = HashSet::with_capacity(candidates.len());

        for &(obj_id, candidate_pid) in candidates {
            if candidate_pid == 0 || candidate_pid == self_pid {
                continue;
            }
            let Some(created) = inspector.created_timestamp(candidate_pid) else {
                continue;
            };
            seen_keys.insert((candidate_pid, created));
            let classification = self.classify_pid(candidate_pid, created, inspector);
            if classification.matches() {
                candidate_objects.insert(obj_id);
                if candidate_pid == self.target_pid || is_running_output(obj_id) {
                    active_objects.insert(obj_id);
                }
            }
        }

        // Evict entries for PIDs that disappeared from kAudioHardwarePropertyProcessObjectList
        // or were reused with a new creation timestamp.
        self.entries.retain(|key, _| seen_keys.contains(key));

        if let Some(direct) = direct_target_obj {
            candidate_objects.insert(direct);
            active_objects.insert(direct);
        }

        MatchingAudioProcesses {
            candidate_objects: candidate_objects.into_iter().collect(),
            active_objects: active_objects.into_iter().collect(),
        }
    }

    /// Find Core Audio process objects belonging to VRChat or its Wine/fexdarwin/Obelisk tree.
    pub(super) fn find_matching_audio_process_objects(&mut self) -> MatchingAudioProcesses {
        let self_pid = std::process::id();
        let address = property_address(
            kAudioHardwarePropertyProcessObjectList,
            kAudioObjectPropertyScopeGlobal,
        );
        let Ok(process_objects) =
            get_property_vec::<AudioObjectID>(kAudioObjectSystemObject, &address)
        else {
            return MatchingAudioProcesses::default();
        };

        let pid_addr = property_address(kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal);
        let running_out_addr = property_address(
            kAudioProcessPropertyIsRunningOutput,
            kAudioObjectPropertyScopeGlobal,
        );

        let mut candidates = Vec::with_capacity(process_objects.len());
        for obj_id in process_objects {
            let Ok(candidate_pid_raw) = get_property_value::<i32>(obj_id, &pid_addr) else {
                continue;
            };
            let Ok(candidate_pid) = u32::try_from(candidate_pid_raw) else {
                continue;
            };
            candidates.push((obj_id, candidate_pid));
        }

        let direct = translate_pid_to_process_object(self.target_pid);
        self.evaluate_candidates(&candidates, self_pid, direct, &OsProcessInspector, |obj| {
            get_property_value::<u32>(obj, &running_out_addr).unwrap_or(1) != 0
        })
    }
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct MockProcess {
        created: u64,
        parent: Option<u32>,
        is_wine_host: bool,
    }

    struct MockInspector {
        processes: RefCell<HashMap<u32, MockProcess>>,
        parent_queries: RefCell<HashMap<u32, usize>>,
        host_queries: RefCell<HashMap<u32, usize>>,
    }

    impl MockInspector {
        fn new() -> Self {
            Self {
                processes: RefCell::new(HashMap::new()),
                parent_queries: RefCell::new(HashMap::new()),
                host_queries: RefCell::new(HashMap::new()),
            }
        }

        fn insert(&self, pid: u32, created: u64, parent: Option<u32>, is_wine_host: bool) {
            self.processes.borrow_mut().insert(
                pid,
                MockProcess {
                    created,
                    parent,
                    is_wine_host,
                },
            );
        }

        fn parent_query_count(&self, pid: u32) -> usize {
            *self.parent_queries.borrow().get(&pid).unwrap_or(&0)
        }

        fn host_query_count(&self, pid: u32) -> usize {
            *self.host_queries.borrow().get(&pid).unwrap_or(&0)
        }
    }

    impl ProcessInspector for MockInspector {
        fn created_timestamp(&self, pid: u32) -> Option<u64> {
            self.processes.borrow().get(&pid).map(|p| p.created)
        }

        fn parent_pid(&self, pid: u32) -> Option<u32> {
            *self.parent_queries.borrow_mut().entry(pid).or_insert(0) += 1;
            self.processes.borrow().get(&pid).and_then(|p| p.parent)
        }

        fn is_wine_or_obelisk_audio_host(&self, pid: u32) -> bool {
            *self.host_queries.borrow_mut().entry(pid).or_insert(0) += 1;
            self.processes
                .borrow()
                .get(&pid)
                .is_some_and(|p| p.is_wine_host)
        }
    }

    #[test]
    fn pid_cache_avoids_repeated_ancestor_walks_and_host_queries() {
        let inspector = MockInspector::new();
        // Launcher (10) -> Wine root (20) -> VRChat target (100)
        //                                 -> Wine audio host (200)
        // Unrelated app (300) under PID 1
        inspector.insert(10, 1000, Some(1), false);
        inspector.insert(20, 1001, Some(10), false);
        inspector.insert(100, 1002, Some(20), true);
        inspector.insert(200, 1003, Some(20), true);
        inspector.insert(300, 1004, Some(1), false);

        let mut cache = ProcessMatchCache::with_inspector(100, &inspector);
        let candidates = [(1001, 200), (1002, 300)];

        let first = cache.evaluate_candidates(&candidates, 999, None, &inspector, |_| true);
        assert_eq!(first.candidate_objects, vec![1001]);
        assert_eq!(first.active_objects, vec![1001]);
        assert_eq!(inspector.parent_query_count(200), 1);
        assert_eq!(inspector.host_query_count(200), 1);
        assert_eq!(inspector.parent_query_count(300), 1);
        assert_eq!(inspector.host_query_count(300), 0);

        // Re-evaluating the same process list must hit the cache with zero extra walks or host queries.
        let second = cache.evaluate_candidates(&candidates, 999, None, &inspector, |_| true);
        assert_eq!(second, first);
        assert_eq!(inspector.parent_query_count(200), 1);
        assert_eq!(inspector.host_query_count(200), 1);
        assert_eq!(inspector.parent_query_count(300), 1);
        assert_eq!(inspector.host_query_count(300), 0);
    }

    #[test]
    fn pid_cache_invalidates_on_created_timestamp_change_and_evicts_departed_pids() {
        let inspector = MockInspector::new();
        inspector.insert(20, 1000, Some(1), false);
        inspector.insert(100, 1001, Some(20), true);
        inspector.insert(200, 1002, Some(20), true);
        inspector.insert(300, 1003, Some(1), false);

        let mut cache = ProcessMatchCache::with_inspector(100, &inspector);
        let first =
            cache.evaluate_candidates(&[(1001, 200), (1002, 300)], 999, None, &inspector, |_| true);
        assert_eq!(first.active_objects, vec![1001]);
        assert_eq!(cache.entries.len(), 2);

        // PID 300 disappears -> must be evicted.
        let second = cache.evaluate_candidates(&[(1001, 200)], 999, None, &inspector, |_| true);
        assert_eq!(second.active_objects, vec![1001]);
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.entries.contains_key(&(200, 1002)));

        // PID 200 is reused by a different, non-Wine process with a new creation timestamp.
        inspector.insert(200, 9999, Some(20), false);
        let third = cache.evaluate_candidates(&[(1001, 200)], 999, None, &inspector, |_| true);
        assert!(third.candidate_objects.is_empty());
        assert!(third.active_objects.is_empty());
        assert_eq!(inspector.host_query_count(200), 2);
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.entries.contains_key(&(200, 9999)));
        assert!(!cache.entries.contains_key(&(200, 1002)));
    }

    #[test]
    fn wine_host_check_runs_at_most_once_per_candidate_with_multiple_shared_ancestors() {
        let inspector = MockInspector::new();
        // Both target (100) and candidate (200) share 3 ancestors: 30 -> 20 -> 10.
        inspector.insert(10, 100, Some(1), false);
        inspector.insert(20, 101, Some(10), false);
        inspector.insert(30, 102, Some(20), false);
        inspector.insert(100, 103, Some(30), true);
        inspector.insert(200, 104, Some(30), false);

        let mut cache = ProcessMatchCache::with_inspector(100, &inspector);
        let result = cache.evaluate_candidates(&[(1001, 200)], 999, None, &inspector, |_| true);
        assert!(result.candidate_objects.is_empty());
        assert_eq!(
            inspector.host_query_count(200),
            1,
            "is_wine_or_obelisk_audio_host must be evaluated at most once per candidate PID"
        );
    }

    #[test]
    fn candidate_objects_include_silent_matching_processes_for_running_output_listeners() {
        let inspector = MockInspector::new();
        inspector.insert(20, 1000, Some(1), false);
        inspector.insert(100, 1001, Some(20), true);
        inspector.insert(200, 1002, Some(20), true);

        let mut cache = ProcessMatchCache::with_inspector(100, &inspector);
        // Wine audio host (obj 1001) exists but is not currently outputting audio.
        let silent = cache.evaluate_candidates(&[(1001, 200)], 999, None, &inspector, |_| false);
        assert_eq!(silent.candidate_objects, vec![1001]);
        assert!(silent.active_objects.is_empty());

        // When it starts outputting audio, active_objects includes it without re-walking ancestors.
        let running = cache.evaluate_candidates(&[(1001, 200)], 999, None, &inspector, |_| true);
        assert_eq!(running.candidate_objects, vec![1001]);
        assert_eq!(running.active_objects, vec![1001]);
        assert_eq!(inspector.parent_query_count(200), 1);
        assert_eq!(inspector.host_query_count(200), 1);
    }
}
