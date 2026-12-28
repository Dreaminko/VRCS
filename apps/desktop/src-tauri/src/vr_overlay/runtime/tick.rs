use std::time::{Duration, Instant};

use tauri::AppHandle;
#[cfg(linux_vr)]
use tauri::Manager as _;

use super::dashboard::update_dashboard;
use super::headset::update_headset;
use super::probe::{
    ConnectFailureKind, apply_waiting_runtime, classify_connect_error, detach_for_reconnect,
    detach_to_waiting_runtime, evaluate_probe, reconnect_backoff, reset_detached_state,
};
use super::state::WorkerState;
#[cfg(any(windows, linux_vr))]
use super::state::{active_caption_notice, dialogue_retention};
use super::wrist::update_wrist;
#[cfg(any(windows, linux_vr))]
use super::wrist::{refresh_wrist, update_edit_toolbar};
use super::{RECONNECT_INTERVAL, ResourceState, RuntimeState, VrOverlayStatus, unix_timestamp};
#[cfg(any(windows, linux_vr))]
use super::{lock_unpoisoned, resource_error};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::backend::OverlayKind;
use crate::vr_overlay::backend::{Backend, BackendKind};
use crate::vr_overlay::presentation::{HeadsetPresentation, WristPresentation};
use crate::vr_overlay::process::openvr_server_pid;

fn handle_disabled_tick(state: &mut WorkerState, status: &mut VrOverlayStatus) {
    #[cfg(windows)]
    {
        state.ocr.unavailable(false);
        state.reset_ui();
    }
    #[cfg(linux_vr)]
    state.reset_ui();
    #[cfg(any(windows, linux_vr))]
    crate::vr_overlay::surface::release_gpu(&mut state.surfaces.store);
    if let Some(mut backend) = state.conn.backend.take() {
        backend.hide_all();
    }
    state.conn.selected_backend = None;
    state.conn.probe_ready = false;
    state.conn.probe_incompatibility = None;
    state.conn.incompatible_openvr = None;
    state.conn.xr_session_ready = false;
    state.conn.xr_stall_count = 0;
    state.conn.last_connect_error = None;
    state.conn.next_probe = Instant::now();
    state.conn.next_reconnect = Instant::now();
    state.presentation.headset_sample = false;
    state.presentation.wrist_sample = false;
    state.presentation.headset = HeadsetPresentation::default();
    state.presentation.headset.set_player_limit(Some(0));
    state.presentation.wrist = WristPresentation::default();
    state.presentation.wrist.set_player_limit(Some(0));
    state.reset_headset();
    state.reset_dashboard();
    status.state = RuntimeState::Disabled;
    status.backend = None;
    status.runtime_installed = false;
    status.hmd_present = false;
    status.reconnect_attempt = 0;
    status.last_error_detail = None;
    status.headset.state = ResourceState::Disabled;
    status.wrist.state = ResourceState::Disabled;
    status.dashboard.state = ResourceState::Disabled;
    status.dashboard.visible = false;
    status.headset.sample_visible = false;
    status.wrist.sample_visible = false;
    status.wrist.tracked_device_available = false;
    status.wrist.bound_role = None;
}

fn refresh_probe_if_due(state: &mut WorkerState, status: &mut VrOverlayStatus) {
    if state.conn.backend.is_some() {
        status.runtime_installed = true;
        status.hmd_present = true;
    } else if Instant::now() >= state.conn.next_probe {
        let runtime_path = Backend::openvr_runtime_path();
        let snapshot = evaluate_probe(
            state.config.backend.as_str(),
            state
                .conn
                .incompatible_openvr
                .as_ref()
                .map(|(pid, reason)| (*pid, reason.as_str())),
            Backend::openxr_probe,
            Backend::runtime_installed,
            |explicit| openvr_server_pid(runtime_path.as_deref(), explicit),
            |pid| state.conn.session.can_connect(pid),
            Backend::hmd_present,
        );
        state.conn.selected_backend = snapshot.selected_backend;
        status.runtime_installed = snapshot.runtime_installed;
        status.hmd_present = snapshot.hmd_present;
        state.conn.probe_ready = snapshot.ready_to_connect;
        state.conn.probe_incompatibility = snapshot.incompatibility_detail;
        if snapshot.clear_incompatible_openvr {
            state.conn.incompatible_openvr = None;
        }
        state.conn.next_probe = Instant::now() + Duration::from_secs(5);
    }
}

fn connect_backend_if_due(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    openxr: bool,
    #[cfg(windows)] ocr_enabled: bool,
) -> bool {
    if state.conn.backend.is_some() || Instant::now() < state.conn.next_reconnect {
        return true;
    }
    #[cfg(windows)]
    state.ocr.unavailable(ocr_enabled);
    let pid = if openxr {
        None
    } else {
        openvr_server_pid(
            Backend::openvr_runtime_path().as_deref(),
            state.config.backend == "openvr",
        )
    };
    if !openxr
        && (!state.conn.session.can_connect(pid)
            || pid.is_some_and(|pid| {
                state
                    .conn
                    .incompatible_openvr
                    .as_ref()
                    .is_some_and(|(bad_pid, _)| *bad_pid == pid)
            }))
    {
        detach_to_waiting_runtime(
            app,
            state,
            status,
            state.conn.probe_incompatibility.clone(),
            RECONNECT_INTERVAL,
        );
        return false;
    }
    status.state = if status.reconnect_attempt == 0 {
        RuntimeState::Initializing
    } else {
        RuntimeState::Reconnecting
    };
    // Honor the one backend selected above. Re-running `auto` here can
    // choose a different backend than the frame/capability path expects.
    let preference = match state.conn.selected_backend {
        Some(BackendKind::OpenXr) => "openxr",
        Some(BackendKind::OpenVr) => "openvr",
        None => &state.config.backend,
    };
    match Backend::connect(preference) {
        Ok(backend) => {
            if !openxr && let Some(pid) = pid {
                state.conn.session.connected(pid);
            }
            let kind = backend.kind();
            state.conn.selected_backend = Some(kind);
            state.conn.backend = Some(backend);
            state.conn.last_connect_error = None;
            state.conn.probe_incompatibility = None;
            if kind == BackendKind::OpenXr {
                status.runtime_installed = true;
                status.hmd_present = true;
                state.conn.xr_session_ready = false;
                status.state = RuntimeState::Initializing;
            } else {
                state.conn.xr_session_ready = true;
                state.conn.xr_stall_count = 0;
                status.state = RuntimeState::Ready;
                status.last_connected_at = Some(unix_timestamp());
                status.reconnect_attempt = 0;
                status.last_error_detail = None;
            }
            #[cfg(linux_vr)]
            {
                state.last_input_error = None;
            }
            #[cfg(any(windows, linux_vr))]
            state.reset_ui();
            state.reset_headset();
            state.reset_dashboard();
            #[cfg(windows)]
            state.ocr.reset_surfaces();
            true
        }
        Err(error) => {
            handle_connect_error(app, state, status, openxr, pid, error);
            false
        }
    }
}

fn handle_connect_error(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    openxr: bool,
    pid: Option<u32>,
    error: String,
) {
    match classify_connect_error(&error) {
        ConnectFailureKind::MissingRuntime => {
            if state.conn.last_connect_error.as_deref() != Some(&error) {
                tracing::info!(
                    error = %error,
                    "VR runtime unavailable during connect; waiting for VR runtime"
                );
                state.conn.last_connect_error = Some(error);
            }
            state.conn.xr_stall_count = 0;
            detach_to_waiting_runtime(app, state, status, None, RECONNECT_INTERVAL);
        }
        ConnectFailureKind::Incompatible => {
            if state.conn.last_connect_error.as_deref() != Some(&error) {
                tracing::warn!(
                    error = %error,
                    "VR Overlay backend is incompatible with the active runtime"
                );
                state.conn.last_connect_error = Some(error.clone());
            }
            if !openxr && let Some(pid) = pid {
                state.conn.incompatible_openvr = Some((pid, error.clone()));
            }
            state.conn.xr_stall_count = 0;
            state.conn.probe_incompatibility = Some(error.clone());
            detach_to_waiting_runtime(app, state, status, Some(error), RECONNECT_INTERVAL);
        }
        ConnectFailureKind::Transient => {
            status.reconnect_attempt = status.reconnect_attempt.saturating_add(1);
            let delay = reconnect_backoff(status.reconnect_attempt);
            if state.conn.last_connect_error.as_deref() != Some(&error)
                || status.reconnect_attempt <= 3
            {
                tracing::warn!(
                    error = %error,
                    reconnect_attempt = status.reconnect_attempt,
                    retry_in_secs = delay.as_secs(),
                    "VR Overlay connection failed"
                );
                state.conn.last_connect_error = Some(error.clone());
            }
            state.conn.xr_session_ready = false;
            status.last_error_detail = Some(error);
            status.state = RuntimeState::Reconnecting;
            state.conn.next_probe = Instant::now() + Duration::from_secs(5);
            state.conn.next_reconnect = Instant::now() + delay;
        }
    }
}

#[cfg(linux_vr)]
fn update_linux_vr_input(app: &AppHandle, state: &mut WorkerState, backend: &mut Backend) {
    if state.ocr_manifest.is_none()
        && let Some(directory) = app
            .path()
            .app_config_dir()
            .ok()
            .map(|path| path.join("steamvr-ocr"))
    {
        match crate::vr_overlay::ocr_input::install_manifest(&directory) {
            Ok(path) => state.ocr_manifest = Some(path),
            Err(error) => {
                tracing::warn!(%error, "VR controller input manifest unavailable")
            }
        }
    }
    if let Some(path) = &state.ocr_manifest {
        match backend.update_ocr_input(path) {
            Ok(()) => state.last_input_error = None,
            Err(error) => {
                if state.last_input_error.as_deref() != Some(&error) {
                    tracing::warn!(%error, "VR controller input unavailable");
                    state.last_input_error = Some(error);
                }
            }
        }
    }
}

#[cfg(any(windows, linux_vr))]
fn sync_layout_edit_state(
    state: &mut WorkerState,
    backend: &mut Backend,
) -> (
    bool,
    Option<crate::vr_overlay::surface_protocol::EditSurfaceOverlay>,
) {
    let head = backend.ocr_tracking().ok().map(|t| t.0);
    let dash_open = backend.system_dashboard_visible();
    let mut edit = lock_unpoisoned(&state.surfaces.layout_edit);
    edit.on_dashboard_visibility(dash_open, head);
    state.dashboard.state.ui.edit_active = edit.is_active();
    state.dashboard.state.ui.edit_waiting_close = matches!(
        edit.phase,
        crate::vr_overlay::layout_edit::EditPhase::WaitingForDashboardClose
    );
    state.dashboard.state.ui.edit_dirty = edit.is_dirty();
    state.dashboard.state.ui.edit_saving = edit.is_saving();
    state.dashboard.state.ui.edit_error = edit.error.clone();
    let active = edit.is_active();
    let overlay = if active {
        if let Some(view) = state.dashboard.view.as_ref() {
            edit.surface_overlay(
                crate::vr_overlay::layout_edit::EditTarget::WristMenu,
                &view.labels,
            )
        } else {
            let labels = crate::vr_overlay::dashboard::DashboardLabels::default();
            edit.surface_overlay(
                crate::vr_overlay::layout_edit::EditTarget::WristMenu,
                &labels,
            )
        }
    } else {
        None
    };
    (active, overlay)
}

#[cfg(any(windows, linux_vr))]
fn tick_ui_and_ocr(
    app: &AppHandle,
    state: &mut WorkerState,
    backend: &mut Backend,
    business: bool,
    edit_active: bool,
    modal: bool,
    menu_edit_overlay: Option<crate::vr_overlay::surface_protocol::EditSurfaceOverlay>,
) {
    #[cfg(windows)]
    {
        if let Err(error) = state.ocr.prepare_input(backend) {
            state.reset_ui();
            if state.ocr.status.last_error.as_ref() != Some(&error) {
                tracing::warn!(%error, "VR controller input unavailable");
            }
            state.ocr.status.last_error = Some(error);
        }
        let tick = crate::vr_overlay::ui_runtime::UiTick {
            reader_revision: state.ocr.input_revision(),
            content_owns_input: !edit_active && (state.ocr.owns_input() || modal),
            business,
            dialogue_sample: state.presentation.wrist_sample,
            dialogue_content_active: state.presentation.wrist_sample
                || state.presentation.wrist.has_candidates()
                    && !state
                        .presentation
                        .wrist
                        .idle_expired(Instant::now(), &state.config.wrist)
                || active_caption_notice(state, Instant::now()).0.is_some(),
            dialogue_retention: dialogue_retention(state),
            menu_edit_overlay,
        };
        let (events, focused) = state.surfaces.ui.tick_with_cadence(
            &mut state.surfaces.store,
            app,
            backend,
            &state.config,
            &state.controls,
            tick,
        );
        if edit_active {
            let ocr_active = state.ocr.owns_input()
                || state.ocr.vision.visible()
                || state.ocr.needs_fast_tick()
                || [
                    OverlayKind::OcrWrist,
                    OverlayKind::OcrProgress,
                    OverlayKind::OcrFrame,
                ]
                .into_iter()
                .any(|kind| backend.visible(kind))
                || backend.any_ocr_result_visible();
            if ocr_active {
                state.ocr.clear();
                backend.hide_ocr();
            }
        } else {
            state.ocr.pointer_input(events, focused || modal);
            if business {
                state.presentation.player_progress = lock_unpoisoned(&state.controls)
                    .player_audio()
                    .progress
                    .clone();
            }
            let dark = lock_unpoisoned(&state.controls).dark();
            state.ocr.tick_with_cadence(
                &mut state.surfaces.store,
                backend,
                &state.ocr_config,
                &state.config.wrist,
                state.presentation.player_progress.as_ref(),
                dark,
                business,
            );
        }
    }
    #[cfg(linux_vr)]
    {
        let tick = crate::vr_overlay::ui_runtime::UiTick {
            reader_revision: 0,
            content_owns_input: !edit_active && modal,
            business,
            dialogue_sample: state.presentation.wrist_sample,
            dialogue_content_active: state.presentation.wrist_sample
                || state.presentation.wrist.has_candidates()
                    && !state
                        .presentation
                        .wrist
                        .idle_expired(Instant::now(), &state.config.wrist)
                || active_caption_notice(state, Instant::now()).0.is_some(),
            dialogue_retention: dialogue_retention(state),
            menu_edit_overlay,
        };
        let _ = state.surfaces.ui.tick_with_cadence(
            &mut state.surfaces.store,
            app,
            backend,
            &state.config,
            &state.controls,
            tick,
        );
    }
}

#[cfg(any(windows, linux_vr))]
fn refresh_headset_surface(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
) {
    match state
        .surfaces
        .headset
        .refresh(
            &mut state.surfaces.store,
            backend,
            OverlayKind::Headset,
            None,
        )
        .and_then(|visible| {
            if visible {
                backend.show(OverlayKind::Headset)?;
            }
            Ok(visible)
        }) {
        Err(error) => {
            backend.reset(OverlayKind::Headset);
            state.reset_headset();
            resource_error(
                &mut status.headset,
                "headset_render",
                error,
                &mut status.last_error_detail,
            );
        }
        Ok(true) => {
            if status.headset.state != ResourceState::Fading {
                status.headset.state = ResourceState::Visible;
            }
            status.headset.last_error_code = None;
        }
        Ok(false)
            if matches!(
                status.headset.state,
                ResourceState::Visible | ResourceState::Fading
            ) =>
        {
            status.headset.state = ResourceState::Creating;
        }
        _ => {}
    }
}

pub(super) fn tick(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    available: bool,
    business: bool,
) {
    if state
        .conn
        .backend
        .as_mut()
        .is_some_and(Backend::quit_requested)
    {
        tracing::info!("VR runtime requested quit; detaching backend and keeping VRCS running");
        state.conn.session.quit();
        state.conn.last_connect_error = None;
        state.conn.xr_stall_count = 0;
        detach_to_waiting_runtime(app, state, status, None, RECONNECT_INTERVAL);
        return;
    }

    if !available {
        handle_disabled_tick(state, status);
        return;
    }
    refresh_probe_if_due(state, status);
    let openxr = state.conn.backend.as_ref().map_or(
        state.conn.selected_backend == Some(BackendKind::OpenXr),
        |backend| backend.kind() == BackendKind::OpenXr,
    );
    status.headset.sample_visible = state.presentation.headset_sample;
    status.wrist.sample_visible = state.presentation.wrist_sample;

    if !cfg!(any(windows, linux_vr)) {
        status.state = RuntimeState::Unsupported;
        return;
    }
    let any_enabled =
        state.config.enabled && (state.config.headset.enabled || state.config.wrist.enabled);
    #[cfg(windows)]
    let ocr_enabled = state.ocr_config.enabled;
    #[cfg(not(windows))]
    let ocr_enabled = false;
    #[cfg(windows)]
    let vision_enabled = state.ocr.vision.enabled();
    #[cfg(not(windows))]
    let vision_enabled = false;
    let waiting_runtime = state.conn.backend.is_none()
        && (!state.conn.probe_ready || !status.runtime_installed || !status.hmd_present);
    if waiting_runtime {
        state.conn.xr_stall_count = 0;
        reset_detached_state(app, state);
        apply_waiting_runtime(state, status, state.conn.probe_incompatibility.clone());
        return;
    }

    if !connect_backend_if_due(
        app,
        state,
        status,
        openxr,
        #[cfg(windows)]
        ocr_enabled,
    ) {
        return;
    }

    let Some(mut backend) = state.conn.backend.take() else {
        #[cfg(windows)]
        state.ocr.unavailable(ocr_enabled);
        #[cfg(linux_vr)]
        state.reset_ui();
        return;
    };
    #[cfg(any(windows, linux_vr))]
    backend.clear_tick_cache();
    let openxr = backend.kind() == BackendKind::OpenXr;
    if !openxr || state.conn.xr_session_ready {
        status.state = RuntimeState::Ready;
        status.last_error_detail = None;
    }
    #[cfg(linux_vr)]
    if !openxr {
        update_linux_vr_input(app, state, &mut backend);
    }
    #[cfg(any(windows, linux_vr))]
    {
        let modal = state.surfaces.player_audio.tick(
            &mut state.surfaces.store,
            app,
            &mut backend,
            &state.controls,
            business,
        );
        let (edit_active, menu_edit_overlay) = sync_layout_edit_state(state, &mut backend);
        tick_ui_and_ocr(
            app,
            state,
            &mut backend,
            business,
            edit_active,
            modal,
            menu_edit_overlay,
        );
    }
    #[cfg(any(windows, linux_vr))]
    let edit_active = lock_unpoisoned(&state.surfaces.layout_edit).is_active();
    #[cfg(not(any(windows, linux_vr)))]
    let edit_active = false;
    if business || edit_active {
        update_headset(state, status, &mut backend);
        update_wrist(state, status, &mut backend);
    } else {
        #[cfg(any(windows, linux_vr))]
        {
            refresh_headset_surface(state, status, &mut backend);
            refresh_wrist(state, status, &mut backend);
        }
    }
    #[cfg(any(windows, linux_vr))]
    update_edit_toolbar(state, &mut backend);
    update_dashboard(app, state, status, &mut backend, business);
    let headset_failed =
        state.config.headset.enabled && status.headset.state == ResourceState::Error;
    let wrist_failed = state.config.wrist.enabled && status.wrist.state == ResourceState::Error;
    if any_enabled
        && !ocr_enabled
        && !vision_enabled
        && (headset_failed || !state.config.headset.enabled)
        && (wrist_failed || !state.config.wrist.enabled)
    {
        let error = status
            .last_error_detail
            .clone()
            .unwrap_or_else(|| "all enabled overlay resources failed".into());
        tracing::warn!(
            error = %error,
            headset_failed,
            wrist_failed,
            "VR Overlay resources failed; reconnecting"
        );
        state.conn.backend = Some(backend);
        detach_for_reconnect(app, state, status, error, true);
    } else {
        state.conn.backend = Some(backend);
    }
}
