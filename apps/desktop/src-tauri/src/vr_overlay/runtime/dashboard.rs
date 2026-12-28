use tauri::AppHandle;
#[cfg(any(windows, linux_vr))]
use tauri::{Emitter, Manager as _};

use super::state::WorkerState;
use super::{ResourceState, VrOverlayStatus};
use crate::vr_overlay::backend::Backend;

#[cfg(any(windows, linux_vr))]
use std::sync::Arc;
#[cfg(any(windows, linux_vr))]
use std::time::{Duration, Instant};

#[cfg(any(windows, linux_vr))]
use super::lock_unpoisoned;
#[cfg(any(windows, linux_vr))]
use super::state::DashboardRepeat;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::backend::{BackendKind, OverlayKind};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::control_dispatch::dispatch_control;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::control_protocol::{ControlAction, ControlSource};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::dashboard::{
    DASHBOARD_HEIGHT, DASHBOARD_WIDTH, DashboardAction, DashboardCommand, DashboardPointerEvent,
    DashboardViewModel,
};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::placement::Mode;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::surface::SurfaceHub;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceLayout, SurfaceView};

#[cfg(any(windows, linux_vr))]
pub(super) fn update_dashboard(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    business: bool,
) {
    let Some(view) = state.dashboard.view.as_mut() else {
        status.dashboard.state = ResourceState::Disabled;
        status.dashboard.visible = false;
        return;
    };
    if business {
        let notice = lock_unpoisoned(&state.bridge).player_audio().notice.clone();
        if view.player_audio_notice != notice {
            Arc::make_mut(view).player_audio_notice = notice;
        }
    }
    let view = view.clone();
    // Error backoff is not a user hide and must not reset the Surface recovery budget.
    if backend.dashboard_visible()
        && let Err(error) = state.dashboard.surface.request(app)
    {
        tracing::warn!(%error, "Failed to request VR dashboard surface");
    }
    if state
        .dashboard
        .retry_at
        .is_some_and(|until| Instant::now() < until)
    {
        return;
    }
    state.dashboard.retry_at = None;
    let result = present_dashboard_surface(app, state, backend, view, business);
    match result {
        Ok(ready) => {
            state.dashboard.last_error = None;
            status.dashboard.visible = ready && backend.dashboard_visible();
            status.dashboard.state = if status.dashboard.visible {
                ResourceState::Visible
            } else if ready || !backend.dashboard_visible() {
                ResourceState::ReadyHidden
            } else {
                ResourceState::Creating
            };
            status.dashboard.last_error_code = None;
        }
        Err(error) => handle_dashboard_error(app, state, status, backend, error),
    }
}

#[cfg(any(windows, linux_vr))]
fn present_dashboard_surface(
    app: &AppHandle,
    state: &mut WorkerState,
    backend: &mut Backend,
    view: Arc<DashboardViewModel>,
    business: bool,
) -> Result<bool, String> {
    backend.ensure_dashboard()?;
    // The OpenXR settings quad can open on this tick (menu button or wrist
    // menu); request its surface before the refresh path skips a dormant tab.
    if backend.dashboard_visible() {
        state.dashboard.surface.request(app)?;
    }
    let hub = app.state::<SurfaceHub>();
    // Keep the tab registered, but avoid rendering the dashboard surface while hidden.
    if !backend.dashboard_visible() {
        let _ = backend.poll_dashboard_events()?;
        state.dashboard.state.clear_pointer();
        state.dashboard.pressed_key = None;
        state.dashboard.repeat = None;
        return Ok(false);
    }
    let dark = lock_unpoisoned(&state.bridge).dark();
    let published_business = business && state.dashboard.surface.is_active();
    // Revoke stale input before polling; only the renderer owns recovery decisions.
    if published_business {
        hub.publish(
            app,
            SurfaceId::Dashboard,
            SurfaceView::Dashboard {
                dark,
                dashboard: view.clone(),
                ui: state.dashboard.state.ui.clone(),
            },
            state.dashboard.state.hovered,
            state.dashboard.state.pressed,
        )?;
    }
    let previous_ui = state.dashboard.state.ui.clone();
    let mut layout = hub.layout(SurfaceId::Dashboard);
    let events = backend.poll_dashboard_events()?;
    process_dashboard_pointer_events(app, state, backend, &view, &hub, &mut layout, events);
    process_dashboard_repeat(app, state, backend, &view, &hub, layout);
    let ready = if (business && !published_business) || previous_ui != state.dashboard.state.ui {
        state.dashboard.surface.present(
            app,
            backend,
            OverlayKind::Dashboard,
            SurfaceView::Dashboard {
                dark,
                dashboard: view,
                ui: state.dashboard.state.ui.clone(),
            },
            state.dashboard.state.hovered,
            state.dashboard.state.pressed,
        )?
    } else {
        state.dashboard.surface.refresh(
            app,
            backend,
            OverlayKind::Dashboard,
            Some((
                state.dashboard.state.hovered,
                state.dashboard.state.pressed,
                None,
            )),
        )?
    };
    if !ready {
        backend.show_dashboard_placeholder(None)?;
    }
    Ok(ready)
}

#[cfg(any(windows, linux_vr))]
fn process_dashboard_pointer_events(
    app: &AppHandle,
    state: &mut WorkerState,
    backend: &mut Backend,
    view: &DashboardViewModel,
    hub: &SurfaceHub,
    layout: &mut Option<Arc<SurfaceLayout>>,
    events: Vec<DashboardPointerEvent>,
) {
    for event in events {
        let (x, y) = match event {
            DashboardPointerEvent::Move { x, y }
            | DashboardPointerEvent::Down { x, y }
            | DashboardPointerEvent::Up { x, y } => (x, y),
            DashboardPointerEvent::Scroll { delta } => {
                if let Err(error) = hub.scroll(app, SurfaceId::Dashboard, delta) {
                    tracing::debug!(%error, "VR dashboard scroll unavailable");
                }
                continue;
            }
            DashboardPointerEvent::Shown | DashboardPointerEvent::Hidden => {
                state.dashboard.state.clear_pointer();
                state.dashboard.pressed_key = None;
                state.dashboard.repeat = None;
                continue;
            }
        };
        let point = [x / DASHBOARD_WIDTH as f32, y / DASHBOARD_HEIGHT as f32];
        let hit = layout.as_ref().and_then(|layout| layout.hit(point));
        state.dashboard.state.hovered = hit;
        match event {
            DashboardPointerEvent::Move { .. } => {
                if layout.is_some()
                    && state
                        .dashboard
                        .repeat
                        .as_ref()
                        .is_some_and(|repeat| hit != Some(repeat.region))
                {
                    state.dashboard.repeat = None;
                }
            }
            DashboardPointerEvent::Down { .. } => {
                state.dashboard.state.pressed = hit;
                state.dashboard.pressed_key = layout.as_ref().map(|layout| layout.key);
                state.dashboard.repeat = if view.player_audio_notice.is_none() {
                    hit.and_then(|id| {
                        layout.as_ref().and_then(|layout| {
                            layout
                                .regions
                                .iter()
                                .find(|region| region.id == id)
                                .and_then(|region| region.dashboard.as_ref())
                                .filter(|command| command.is_repeatable())
                                .map(|command| DashboardRepeat {
                                    region: id,
                                    command: command.clone(),
                                    next_at: Instant::now() + Duration::from_millis(420),
                                    repeated: false,
                                })
                        })
                    })
                } else {
                    None
                };
            }
            DashboardPointerEvent::Scroll { .. }
            | DashboardPointerEvent::Shown
            | DashboardPointerEvent::Hidden => {}
            DashboardPointerEvent::Up { .. } => {
                let pressed = state.dashboard.state.pressed.take();
                let key = state.dashboard.pressed_key.take();
                let repeated = state
                    .dashboard
                    .repeat
                    .take()
                    .is_some_and(|repeat| repeat.repeated);
                let command = (!repeated)
                    .then(|| {
                        layout
                            .as_ref()
                            .filter(|layout| Some(layout.key) == key)
                            .filter(|_| hit.is_some() && hit == pressed)
                            .and_then(|layout| {
                                layout.regions.iter().find(|region| Some(region.id) == hit)
                            })
                            .and_then(|region| region.dashboard.clone())
                    })
                    .flatten();
                if let Some(command) = command {
                    let dismiss = matches!(command, DashboardCommand::Close)
                        && state.dashboard.state.ui.picker.is_none()
                        && state.dashboard.state.ui.display_editor.is_none();
                    if let DashboardCommand::PlayerAudio { request_id, action } = command {
                        crate::vr_overlay::player_audio_runtime::activate(
                            app,
                            &state.bridge,
                            SurfaceId::Dashboard,
                            request_id,
                            action,
                        );
                    } else if view.player_audio_notice.is_none()
                        && let Some(action) = state.dashboard.state.activate(command, view)
                    {
                        dispatch_dashboard_action(app, state, backend, action);
                    }
                    if dismiss {
                        backend.close_dashboard();
                        state.dashboard.state.clear_pointer();
                        state.dashboard.pressed_key = None;
                        state.dashboard.repeat = None;
                    }
                    // Any subsequent input must wait for the newly rendered layout.
                    *layout = None;
                }
            }
        }
    }
}

#[cfg(any(windows, linux_vr))]
fn process_dashboard_repeat(
    app: &AppHandle,
    state: &mut WorkerState,
    backend: &mut Backend,
    view: &DashboardViewModel,
    hub: &SurfaceHub,
    layout: Option<Arc<SurfaceLayout>>,
) {
    let Some(mut repeat) = state.dashboard.repeat.take() else {
        return;
    };
    let keep = if view.player_audio_notice.is_some() {
        false
    } else {
        match layout.or_else(|| hub.layout(SurfaceId::Dashboard)) {
            None => true,
            Some(current_layout) => {
                if state.dashboard.state.hovered != Some(repeat.region) {
                    false
                } else if Instant::now() >= repeat.next_at {
                    let matches_region = current_layout.regions.iter().any(|region| {
                        region.id == repeat.region
                            && region.dashboard.as_ref() == Some(&repeat.command)
                    });
                    if matches_region {
                        if let Some(action) = state
                            .dashboard
                            .state
                            .activate_repeat(repeat.command.clone(), view)
                        {
                            dispatch_dashboard_action(app, state, backend, action);
                            repeat.repeated = true;
                            repeat.next_at = Instant::now() + Duration::from_millis(110);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    true
                }
            }
        }
    };
    if keep {
        state.dashboard.repeat = Some(repeat);
    }
}

#[cfg(any(windows, linux_vr))]
fn handle_dashboard_error(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    error: String,
) {
    // Release the captured texture while keeping the registered dashboard tab.
    backend.reset(OverlayKind::Dashboard);
    state.reset_dashboard();
    if cfg!(linux_vr) && backend.kind() == BackendKind::OpenVr && !backend.dashboard_visible() {
        if state.dashboard.last_error.as_deref() != Some(&error) {
            tracing::warn!(%error, "VR dashboard overlay unavailable; keeping overlays active");
        }
        state.dashboard.last_error = Some(error);
        state.dashboard.retry_at = Some(Instant::now() + Duration::from_secs(10));
        status.dashboard.visible = false;
        status.dashboard.state = ResourceState::DeviceUnavailable;
        status.dashboard.last_error_code = None;
        return;
    }
    if let Err(placeholder_error) = backend.show_dashboard_placeholder(Some(&error)) {
        tracing::warn!(%placeholder_error, "VR dashboard error display failed");
    }
    // `reset_dashboard` cleared the renderer request flag. Keep the
    // OpenXR modal alive so its error placeholder is not hidden by
    // the same tick's `finish_tick`.
    if backend.dashboard_visible()
        && let Err(request_error) = state.dashboard.surface.request(app)
    {
        tracing::warn!(
            error = %request_error,
            "Failed to request VR dashboard surface"
        );
    }
    state.dashboard.retry_at = Some(Instant::now() + Duration::from_secs(1));
    status.dashboard.visible = false;
    status.dashboard.state = ResourceState::Error;
    status.dashboard.last_error_code = Some("dashboard_surface".into());
    if state.dashboard.last_error.as_deref() != Some(&error)
        && status.last_error_detail.as_deref() != Some(&error)
    {
        tracing::warn!(%error, "VR dashboard surface unavailable");
    }
    state.dashboard.last_error = Some(error.clone());
    status.last_error_detail = Some(error);
}

#[cfg(any(windows, linux_vr))]
fn dispatch_dashboard_action(
    app: &AppHandle,
    state: &mut WorkerState,
    backend: &mut Backend,
    action: DashboardAction,
) {
    match action {
        DashboardAction::EnterLayoutEdit => {
            let head = backend.ocr_tracking().ok().map(|t| t.0);
            {
                let mut bridge = lock_unpoisoned(&state.bridge);
                bridge.layout_edit_mut().enter(
                    &state.config,
                    backend.system_dashboard_visible(),
                    head,
                );
            }
            backend.close_dashboard();
            {
                let mut bridge = lock_unpoisoned(&state.bridge);
                bridge
                    .layout_edit_mut()
                    .on_dashboard_visibility(backend.system_dashboard_visible(), head);
            }
            state.dashboard.state.ui.display_editor = None;
            state.dashboard.state.ui.picker = None;
            return;
        }
        DashboardAction::CommitLayoutEdit => {
            let req = lock_unpoisoned(&state.bridge).begin_layout_edit_commit();
            match req {
                Ok(Some(payload)) => {
                    let owner_epoch = payload.owner_epoch;
                    let req_id = payload.id;
                    if let Err(error) = app.emit_to(
                        "main",
                        crate::vr_overlay::layout_edit::EDIT_TOOLBAR_COMMIT_EVENT,
                        payload,
                    ) {
                        lock_unpoisoned(&state.bridge).resolve_layout_edit(
                            owner_epoch,
                            req_id,
                            Some(error.to_string()),
                        );
                    }
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "Layout edit commit unavailable"),
            }
            return;
        }
        DashboardAction::CancelLayoutEdit => {
            lock_unpoisoned(&state.bridge).layout_edit_mut().cancel();
            return;
        }
        DashboardAction::ResetLayoutEdit => {
            lock_unpoisoned(&state.bridge).layout_edit_mut().reset_all();
            return;
        }
        DashboardAction::RecenterDialogue | DashboardAction::AttachDialogue => {
            let mode = if action == DashboardAction::RecenterDialogue {
                Mode::World
            } else {
                Mode::Wrist
            };
            state.surfaces.ui.place(app, backend, mode);
            return;
        }
        _ => {}
    }
    let control = {
        let bridge = lock_unpoisoned(&state.bridge);
        let view = bridge.snapshot();
        match &action {
            DashboardAction::ToggleWrist => {
                Some(ControlAction::SetWristEnabled(!view.items[0].requested))
            }
            DashboardAction::ToggleHeadset => {
                Some(ControlAction::SetHeadsetEnabled(!view.items[1].requested))
            }
            DashboardAction::ToggleOsc => {
                Some(ControlAction::SetOscEnabled(!view.items[2].requested))
            }
            DashboardAction::ToggleCapture => {
                Some(ControlAction::SetCaptureRunning(!view.items[3].requested))
            }
            DashboardAction::ToggleNetworkCapture => Some(ControlAction::SetNetworkCaptureRunning(
                !view.items[5].requested,
            )),
            _ => None,
        }
    };
    if let Some(control) = control {
        dispatch_control(app, &state.bridge, ControlSource::Dashboard, control);
    } else if let Err(error) = app.emit_to("main", "vr-dashboard-action", action) {
        tracing::warn!(%error, "SteamVR dashboard action emit failed");
    }
}

#[cfg(all(not(windows), not(linux_vr)))]
pub(super) fn update_dashboard(
    _app: &AppHandle,
    _state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    _backend: &mut Backend,
    _business: bool,
) {
    status.dashboard.state = ResourceState::Disabled;
    status.dashboard.visible = false;
}
