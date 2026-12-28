use std::time::{Duration, Instant};

use tauri::AppHandle;

#[cfg(any(windows, linux_vr))]
use super::lock_unpoisoned;
use super::state::WorkerState;
use super::{
    MAX_RECONNECT_INTERVAL, RECONNECT_INTERVAL, ResourceState, RuntimeState, VrOverlayStatus,
};
use crate::vr_overlay::backend::{BackendKind, OpenXrProbe};

pub(super) fn reconnect_backoff(attempt: u32) -> Duration {
    let shift = attempt.saturating_sub(1).min(4);
    let secs = RECONNECT_INTERVAL.as_secs().saturating_mul(1_u64 << shift);
    Duration::from_secs(secs).min(MAX_RECONNECT_INTERVAL)
}

pub(super) fn is_openxr_incompatibility(detail: &str) -> bool {
    matches!(
        detail,
        "vr.openxr_backend_unavailable"
            | "vr.openxr_overlay_unsupported"
            | "vr.openxr_vulkan_unavailable"
            | "vr.runtime_arch_unverified"
    )
}

pub(super) fn is_openxr_session_end(error: &str) -> bool {
    matches!(error, "vr.openxr_session_ended" | "vr.openxr_instance_lost")
        || error.contains("ERROR_SESSION_LOST")
        || error.contains("ERROR_INSTANCE_LOST")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConnectFailureKind {
    MissingRuntime,
    Incompatible,
    Transient,
}

pub(super) fn classify_connect_error(error: &str) -> ConnectFailureKind {
    if is_openxr_incompatibility(error)
        || error.contains("Init_InvalidApplicationType")
        || error.starts_with("Unsupported VR Overlay backend:")
    {
        ConnectFailureKind::Incompatible
    } else if matches!(
        error,
        "vr.openxr_headset_unavailable" | "vr.openxr_loader_unavailable"
    ) || error.starts_with("OpenXR runtime unavailable")
        || error.contains("Init_NoServerForBackgroundApp")
        || error.contains("Init_HmdNotFound")
        || error.contains("Init_PathRegistryNotFound")
        || error.contains("Init_InstallationNotFound")
    {
        ConnectFailureKind::MissingRuntime
    } else {
        ConnectFailureKind::Transient
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProbeSnapshot {
    pub(super) selected_backend: Option<BackendKind>,
    pub(super) runtime_installed: bool,
    pub(super) hmd_present: bool,
    pub(super) openvr_pid: Option<u32>,
    pub(super) ready_to_connect: bool,
    pub(super) incompatibility_detail: Option<String>,
    pub(super) clear_incompatible_openvr: bool,
}

pub(super) fn evaluate_probe(
    requested_backend: &str,
    incompatible_openvr: Option<(u32, &str)>,
    openxr: impl FnOnce() -> OpenXrProbe,
    openvr_installed: impl FnOnce() -> bool,
    openvr_server_pid: impl FnOnce(bool) -> Option<u32>,
    openvr_can_connect: impl FnOnce(Option<u32>) -> bool,
    openvr_hmd_present: impl FnOnce() -> bool,
) -> ProbeSnapshot {
    match requested_backend {
        "openxr" => {
            let xr = openxr();
            let ready = xr.runtime_installed && xr.hmd_present;
            let incompatibility_detail = (!ready)
                .then(|| xr.detail.filter(|detail| is_openxr_incompatibility(detail)))
                .flatten();
            ProbeSnapshot {
                selected_backend: Some(BackendKind::OpenXr),
                runtime_installed: xr.runtime_installed,
                hmd_present: xr.hmd_present,
                openvr_pid: None,
                ready_to_connect: ready,
                incompatibility_detail,
                clear_incompatible_openvr: true,
            }
        }
        "openvr" => {
            let installed = openvr_installed();
            if !installed {
                return ProbeSnapshot {
                    selected_backend: Some(BackendKind::OpenVr),
                    runtime_installed: false,
                    hmd_present: false,
                    openvr_pid: None,
                    ready_to_connect: false,
                    incompatibility_detail: None,
                    clear_incompatible_openvr: true,
                };
            }
            let pid = openvr_server_pid(true);
            if let Some((bad_pid, reason)) = incompatible_openvr
                && pid == Some(bad_pid)
            {
                return ProbeSnapshot {
                    selected_backend: Some(BackendKind::OpenVr),
                    runtime_installed: true,
                    hmd_present: false,
                    openvr_pid: pid,
                    ready_to_connect: false,
                    incompatibility_detail: Some(reason.to_owned()),
                    clear_incompatible_openvr: false,
                };
            }
            let server_ready = openvr_can_connect(pid);
            let hmd = server_ready && openvr_hmd_present();
            ProbeSnapshot {
                selected_backend: Some(BackendKind::OpenVr),
                runtime_installed: true,
                hmd_present: hmd,
                openvr_pid: pid,
                ready_to_connect: server_ready && hmd,
                incompatibility_detail: None,
                clear_incompatible_openvr: true,
            }
        }
        "auto" => {
            let xr = openxr();
            if xr.runtime_installed && xr.hmd_present {
                return ProbeSnapshot {
                    selected_backend: Some(BackendKind::OpenXr),
                    runtime_installed: true,
                    hmd_present: true,
                    openvr_pid: None,
                    ready_to_connect: true,
                    incompatibility_detail: None,
                    clear_incompatible_openvr: true,
                };
            }
            let ovr_installed = openvr_installed();
            if ovr_installed {
                let pid = openvr_server_pid(false);
                if let Some((bad_pid, reason)) = incompatible_openvr
                    && pid == Some(bad_pid)
                {
                    return ProbeSnapshot {
                        selected_backend: Some(BackendKind::OpenVr),
                        runtime_installed: true,
                        hmd_present: false,
                        openvr_pid: pid,
                        ready_to_connect: false,
                        incompatibility_detail: Some(reason.to_owned()),
                        clear_incompatible_openvr: false,
                    };
                }
                let server_ready = openvr_can_connect(pid);
                let ovr_hmd = server_ready && openvr_hmd_present();
                if server_ready && ovr_hmd {
                    return ProbeSnapshot {
                        selected_backend: Some(BackendKind::OpenVr),
                        runtime_installed: true,
                        hmd_present: true,
                        openvr_pid: pid,
                        ready_to_connect: true,
                        incompatibility_detail: None,
                        clear_incompatible_openvr: true,
                    };
                }
            }
            ProbeSnapshot {
                selected_backend: Some(if xr.runtime_installed {
                    BackendKind::OpenXr
                } else {
                    BackendKind::OpenVr
                }),
                runtime_installed: xr.runtime_installed || ovr_installed,
                hmd_present: false,
                openvr_pid: None,
                ready_to_connect: false,
                incompatibility_detail: None,
                clear_incompatible_openvr: true,
            }
        }
        other => ProbeSnapshot {
            selected_backend: None,
            runtime_installed: false,
            hmd_present: false,
            openvr_pid: None,
            ready_to_connect: false,
            incompatibility_detail: Some(format!("Unsupported VR Overlay backend: {other}")),
            clear_incompatible_openvr: true,
        },
    }
}

pub(super) fn reset_detached_state(app: &AppHandle, state: &mut WorkerState) {
    #[cfg(any(windows, linux_vr))]
    lock_unpoisoned(&state.bridge)
        .layout_edit_mut()
        .cancel_grab();
    #[cfg(any(windows, linux_vr))]
    crate::vr_overlay::surface::release_gpu(app);
    #[cfg(not(any(windows, linux_vr)))]
    let _ = app;
    if let Some(mut backend) = state.conn.backend.take() {
        backend.hide_all();
        if state.config.backend == "auto" {
            state.conn.selected_backend = None;
        }
    }
    #[cfg(windows)]
    {
        state.ocr.unavailable(state.ocr_config.enabled);
        state.reset_ui();
    }
    #[cfg(linux_vr)]
    {
        state.reset_ui();
        state.last_input_error = None;
    }
    state.reset_headset();
    state.reset_dashboard();
    state.conn.probe_ready = false;
    state.conn.xr_session_ready = false;
}

pub(super) fn apply_waiting_runtime(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    detail: Option<String>,
) {
    status.state = RuntimeState::WaitingRuntime;
    status.backend = None;
    status.reconnect_attempt = 0;
    status.last_error_detail = detail;
    status.headset.state = if state.config.enabled && state.config.headset.enabled {
        ResourceState::ReadyHidden
    } else {
        ResourceState::Disabled
    };
    status.headset.last_error_code = None;
    status.wrist.state = if state.config.enabled && state.config.wrist.enabled {
        ResourceState::DeviceUnavailable
    } else {
        ResourceState::Disabled
    };
    status.wrist.last_error_code = None;
    status.wrist.tracked_device_available = false;
    status.wrist.bound_role = None;
    status.dashboard.state = ResourceState::DeviceUnavailable;
    status.dashboard.visible = false;
    status.dashboard.last_error_code = None;
}

pub(super) fn detach_to_waiting_runtime(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    detail: Option<String>,
    retry_delay: Duration,
) {
    reset_detached_state(app, state);
    status.hmd_present = false;
    apply_waiting_runtime(state, status, detail);
    let now = Instant::now();
    state.conn.next_probe = now + RECONNECT_INTERVAL;
    state.conn.next_reconnect = now + retry_delay;
}

pub(super) fn detach_for_reconnect(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    error: String,
    immediate_probe: bool,
) {
    reset_detached_state(app, state);
    status.state = RuntimeState::Reconnecting;
    status.backend = None;
    status.reconnect_attempt = status.reconnect_attempt.saturating_add(1);
    status.last_error_detail = Some(error);
    let now = Instant::now();
    state.conn.next_reconnect = now + reconnect_backoff(status.reconnect_attempt);
    state.conn.next_probe = if immediate_probe {
        now
    } else {
        now + RECONNECT_INTERVAL
    };
}

pub(super) fn recover_from_panic(state: &mut WorkerState, status: &mut VrOverlayStatus) {
    tracing::error!("VR Overlay worker panicked; reconnecting");
    #[cfg(windows)]
    {
        state.ocr.clear();
        state.reset_ui();
    }
    #[cfg(linux_vr)]
    state.reset_ui();
    #[cfg(any(windows, linux_vr))]
    lock_unpoisoned(&state.bridge)
        .layout_edit_mut()
        .cancel_grab();
    state.conn.backend = None;
    if state.config.backend == "auto" {
        state.conn.selected_backend = None;
    }
    state.reset_headset();
    state.reset_dashboard();
    state.conn.probe_ready = false;
    state.conn.xr_session_ready = false;
    state.conn.next_probe = Instant::now();
    status.state = RuntimeState::Reconnecting;
    status.backend = None;
    status.reconnect_attempt = status.reconnect_attempt.saturating_add(1);
    state.conn.next_reconnect = Instant::now() + reconnect_backoff(status.reconnect_attempt);
    status.last_error_detail = Some("VR Overlay worker panicked".into());
}
