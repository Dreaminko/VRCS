#[cfg(any(windows, linux_vr))]
use std::time::Instant;

use super::state::WorkerState;
use super::{ResourceState, VrOverlayStatus};
use crate::vr_overlay::backend::Backend;

#[cfg(any(windows, linux_vr))]
use super::state::{DialoguePublishCache, active_caption_notice, dialogue_retention};
#[cfg(any(windows, linux_vr))]
use super::{lock_unpoisoned, wrist_error};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::backend::OverlayKind;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::placement::{Mode, Pose};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::presentation::{
    MessageSide, PresentationContent, PresentationFrame, WristMessage,
};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::surface_protocol::{EditSurfaceOverlay, SurfaceView};
#[cfg(any(windows, linux_vr))]
use vrcs_core::VrOverlayWristConfig;

#[cfg(any(windows, linux_vr))]
pub(super) fn refresh_wrist(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
) {
    render_wrist(state, status, backend, false);
}

#[cfg(any(windows, linux_vr))]
pub(super) fn update_wrist(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
) {
    render_wrist(state, status, backend, true);
}

#[cfg(any(windows, linux_vr))]
pub(super) fn update_edit_toolbar(state: &mut WorkerState, backend: &mut Backend) {
    let (pose, view, dark) = {
        let bridge = lock_unpoisoned(&state.bridge);
        let edit = bridge.layout_edit();
        let view = if edit.toolbar_pose.is_some() {
            if let Some(dv) = state.dashboard.view.as_ref() {
                edit.toolbar_view(&dv.labels)
            } else {
                let labels = crate::vr_overlay::dashboard::DashboardLabels::default();
                edit.toolbar_view(&labels)
            }
        } else {
            None
        };
        (edit.toolbar_pose, view, bridge.dark())
    };
    let origin = backend.ocr_tracking().ok().map(|t| t.2);
    let (Some(pose), Some(toolbar), Some(origin)) = (pose, view, origin) else {
        backend.hide(OverlayKind::EditToolbar);
        state.surfaces.edit_toolbar.stop(
            &mut state.surfaces.store,
            Some(backend),
            OverlayKind::EditToolbar,
        );
        return;
    };
    let result = (|| -> Result<(), String> {
        backend.ensure_edit_toolbar(pose, origin)?;
        let ready = state.surfaces.edit_toolbar.present(
            &mut state.surfaces.store,
            backend,
            OverlayKind::EditToolbar,
            SurfaceView::EditToolbar { dark, toolbar },
            state.surfaces.ui.layout.toolbar_hover,
            state.surfaces.ui.layout.toolbar_pressed,
        )?;
        if ready {
            backend.set_opacity(OverlayKind::EditToolbar, 1.0)?;
            backend.show(OverlayKind::EditToolbar)?;
        } else {
            backend.hide(OverlayKind::EditToolbar);
        }
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!(%error, "VR layout edit toolbar unavailable");
        backend.reset(OverlayKind::EditToolbar);
        state.surfaces.edit_toolbar.reset();
    }
}

#[cfg(any(windows, linux_vr))]
struct WristEditSnapshot {
    edit_active: bool,
    edit_revision: u64,
    edit_visible: bool,
    wrist_cfg: VrOverlayWristConfig,
    edit_overlay: Option<EditSurfaceOverlay>,
}

#[cfg(any(windows, linux_vr))]
struct WristPlacementSnapshot {
    mode: Mode,
    pose: Option<Pose>,
    relative: Option<Pose>,
    follow_view: bool,
    busy: bool,
    error: Option<String>,
    revision: u64,
}

#[cfg(any(windows, linux_vr))]
fn wrist_edit_snapshot(state: &WorkerState) -> WristEditSnapshot {
    let bridge = lock_unpoisoned(&state.bridge);
    let edit = bridge.layout_edit();
    let edit_active = edit.is_active();
    let edit_overlay = if edit_active {
        if let Some(view) = state.dashboard.view.as_ref() {
            edit.surface_overlay(
                crate::vr_overlay::layout_edit::EditTarget::Wrist,
                &view.labels,
            )
        } else {
            let labels = crate::vr_overlay::dashboard::DashboardLabels::default();
            edit.surface_overlay(crate::vr_overlay::layout_edit::EditTarget::Wrist, &labels)
        }
    } else {
        None
    };
    WristEditSnapshot {
        edit_active,
        edit_revision: edit.revision(),
        edit_visible: edit.component_visible(crate::vr_overlay::layout_edit::EditTarget::Wrist),
        wrist_cfg: edit
            .draft
            .as_ref()
            .map(|draft| draft.wrist.clone())
            .unwrap_or_else(|| state.config.wrist.clone()),
        edit_overlay,
    }
}

#[cfg(any(windows, linux_vr))]
fn ensure_wrist_overlay(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    wrist_cfg: &VrOverlayWristConfig,
    placement: &WristPlacementSnapshot,
    business: bool,
    edit_active: bool,
) -> bool {
    let setup = if placement.mode == Mode::World {
        status.wrist.bound_role = None;
        match (placement.pose, state.surfaces.ui.current_origin()) {
            (Some(pose), Some(origin)) => {
                backend.ensure_world_wrist(wrist_cfg, pose, origin, placement.relative)
            }
            _ => {
                backend.hide(OverlayKind::Wrist);
                state.surfaces.dialogue_cache = None;
                state.surfaces.ui.reset_dialogue_visibility();
                status.wrist.state = ResourceState::DeviceUnavailable;
                status.wrist.tracked_device_available = false;
                return false;
            }
        }
    } else if business || edit_active {
        backend.ensure_wrist(wrist_cfg).and_then(|binding| {
            status.wrist.bound_role = binding.role;
            if binding.available {
                Ok(())
            } else {
                Err("Controller tracking unavailable".into())
            }
        })
    } else {
        Ok(())
    };
    if let Err(error) = setup {
        backend.hide(OverlayKind::Wrist);
        state.surfaces.dialogue_cache = None;
        state.surfaces.ui.reset_dialogue_visibility();
        status.wrist.tracked_device_available = false;
        if error == "Controller tracking unavailable" {
            status.wrist.state = ResourceState::DeviceUnavailable;
        } else {
            backend.reset(OverlayKind::Wrist);
            wrist_error(status, "wrist_setup", error);
        }
        return false;
    }
    true
}

#[cfg(any(windows, linux_vr))]
fn wrist_sample_frame() -> PresentationFrame {
    PresentationFrame::wrist(vec![
        WristMessage {
            original: None,
            speaker: None,
            text: "你好，欢迎使用 VRCS。".into(),
            side: MessageSide::Left,
            lines: Vec::new(),
        },
        WristMessage {
            original: None,
            speaker: None,
            text: "Conversation stays on your wrist or in front of you.".into(),
            side: MessageSide::Right,
            lines: Vec::new(),
        },
    ])
}

#[cfg(any(windows, linux_vr))]
#[allow(clippy::too_many_arguments)]
fn build_dialogue_cache(
    state: &WorkerState,
    snap: &WristEditSnapshot,
    placement: &WristPlacementSnapshot,
    wrist_revision: u64,
    controls_version: u64,
    notice: Option<String>,
    notice_error: bool,
    idle_expires_at: Option<Instant>,
    has_frame: bool,
) -> DialoguePublishCache {
    DialoguePublishCache {
        wrist_revision,
        config_revision: state.presentation.config_revision,
        dashboard_revision: state.presentation.dashboard_caption_revision,
        edit_revision: snap.edit_revision,
        edit_active: snap.edit_active,
        controls_version,
        sample: state.presentation.wrist_sample,
        notice,
        notice_error,
        mode: placement.mode,
        follow_view: placement.follow_view,
        busy: placement.busy,
        error: placement.error.clone(),
        idle_expires_at,
        has_frame,
    }
}

#[cfg(any(windows, linux_vr))]
#[allow(clippy::too_many_arguments)]
fn present_wrist_dialogue(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    snap: &WristEditSnapshot,
    placement: &WristPlacementSnapshot,
    retention: crate::vr_overlay::ui_runtime::DialogueRetentionKey,
    now: Instant,
) -> Result<Option<bool>, String> {
    let (notice, notice_error) = active_caption_notice(state, now);
    let wrist_revision = state.presentation.wrist.revision();
    let controls_version = lock_unpoisoned(&state.bridge).ui_version();
    if let Some(has_frame) = state
        .surfaces
        .dialogue_cache
        .as_ref()
        .filter(|cache| {
            cache.wrist_revision == wrist_revision
                && cache.config_revision == state.presentation.config_revision
                && cache.dashboard_revision == state.presentation.dashboard_caption_revision
                && cache.edit_active == snap.edit_active
                && (!snap.edit_active || cache.edit_revision == snap.edit_revision)
                && cache.controls_version == controls_version
                && cache.sample == state.presentation.wrist_sample
                && cache.notice.as_deref() == notice.as_deref()
                && cache.notice_error == notice_error
                && cache.mode == placement.mode
                && cache.follow_view == placement.follow_view
                && cache.busy == placement.busy
                && cache.error.as_deref() == placement.error.as_deref()
                && cache.idle_expires_at.is_none_or(|at| now < at)
                && (!cache.has_frame
                    || (state.surfaces.ui.dialogue.pending == Some(retention)
                        && state.surfaces.ui.dialogue.surface.has_published_key()))
        })
        .map(|cache| cache.has_frame)
    {
        if !has_frame {
            state.surfaces.ui.reset_dialogue_visibility();
            backend.hide(OverlayKind::Wrist);
            status.wrist.state = ResourceState::ReadyHidden;
            status.wrist.last_error_code = None;
            return Ok(None);
        }
        let hover = state.surfaces.ui.dialogue.hover;
        let ready = state.surfaces.ui.dialogue.surface.refresh(
            &mut state.surfaces.store,
            backend,
            OverlayKind::Wrist,
            Some((hover, None, None)),
        )?;
        return Ok(Some(ready));
    }

    let frame = if state.presentation.wrist_sample {
        Some(wrist_sample_frame())
    } else {
        state.presentation.wrist.frame_with_translation_display(
            now,
            &snap.wrist_cfg,
            &state.config.translation_display,
        )
    };
    let frame = frame
        .or_else(|| {
            notice
                .as_ref()
                .map(|_| PresentationFrame::wrist(Vec::new()))
        })
        .or_else(|| snap.edit_active.then(wrist_sample_frame));
    let idle_expires_at = if snap.edit_active || state.presentation.wrist_sample {
        None
    } else {
        state.presentation.wrist.idle_expires_at(&snap.wrist_cfg)
    };
    let Some(frame) = frame else {
        state.surfaces.dialogue_cache = Some(build_dialogue_cache(
            state,
            snap,
            placement,
            wrist_revision,
            controls_version,
            notice,
            notice_error,
            idle_expires_at,
            false,
        ));
        state.surfaces.ui.reset_dialogue_visibility();
        backend.hide(OverlayKind::Wrist);
        status.wrist.state = ResourceState::ReadyHidden;
        status.wrist.last_error_code = None;
        return Ok(None);
    };
    let hover = state.surfaces.ui.dialogue.hover;
    let view =
        build_dialogue_surface_view(state, snap, placement, frame, notice.clone(), notice_error);
    let ready = state.surfaces.ui.dialogue.surface.present(
        &mut state.surfaces.store,
        backend,
        OverlayKind::Wrist,
        view,
        hover,
        None,
    )?;
    state.surfaces.ui.dialogue.pending = Some(retention);
    state.surfaces.dialogue_cache = state
        .surfaces
        .ui
        .dialogue
        .surface
        .has_published_key()
        .then_some(build_dialogue_cache(
            state,
            snap,
            placement,
            wrist_revision,
            controls_version,
            notice,
            notice_error,
            idle_expires_at,
            true,
        ));
    Ok(Some(ready))
}

#[cfg(any(windows, linux_vr))]
fn build_dialogue_surface_view(
    state: &WorkerState,
    snap: &WristEditSnapshot,
    placement: &WristPlacementSnapshot,
    frame: PresentationFrame,
    notice: Option<String>,
    notice_error: bool,
) -> SurfaceView {
    let controls = lock_unpoisoned(&state.bridge).snapshot();
    let messages = match frame.content {
        PresentationContent::Wrist(messages) => messages,
        _ => Vec::new(),
    };
    SurfaceView::Dialogue {
        visibility: state
            .dashboard
            .view
            .as_ref()
            .map(|view| view.caption_visibility.clone())
            .unwrap_or_default(),
        max_visible_players: state
            .dashboard
            .view
            .as_ref()
            .and_then(|view| view.max_visible_players),
        max_entries: snap.wrist_cfg.max_entries.clamp(3, 10) as usize,
        controls,
        messages,
        notice,
        notice_error,
        labels: state
            .dashboard
            .view
            .as_ref()
            .map(|view| view.labels.captions.clone())
            .unwrap_or_default(),
        mode: placement.mode,
        follow_view: placement.follow_view,
        busy: placement.busy,
        error: placement.error.clone(),
        font_size: snap.wrist_cfg.font_size_px,
        opacity: snap.wrist_cfg.background_opacity,
        edit_mode: snap.edit_overlay.clone(),
    }
}

#[cfg(any(windows, linux_vr))]
fn render_wrist(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    business: bool,
) {
    let now = Instant::now();
    let snap = wrist_edit_snapshot(state);
    if snap.edit_active && !snap.edit_visible {
        backend.hide(OverlayKind::Wrist);
        state.surfaces.dialogue_cache = None;
        state.surfaces.ui.reset_dialogue_visibility();
        status.wrist.state = ResourceState::ReadyHidden;
        status.wrist.last_error_code = None;
        return;
    }
    if !snap.edit_active && (!state.config.enabled || !snap.wrist_cfg.enabled) {
        backend.reset(OverlayKind::Wrist);
        state.surfaces.dialogue_cache = None;
        state.surfaces.ui.reset_dialogue_visibility();
        status.wrist.state = ResourceState::Disabled;
        status.wrist.bound_role = None;
        status.wrist.tracked_device_available = false;
        status.wrist.last_error_code = None;
        return;
    }
    let retention = dialogue_retention(state);
    if state
        .surfaces
        .ui
        .dialogue
        .retention
        .is_some_and(|previous| previous.policy != retention.policy)
    {
        state.surfaces.ui.reset_dialogue_visibility();
    }
    let placement = {
        let bridge = lock_unpoisoned(&state.bridge);
        let placement = bridge.placement();
        WristPlacementSnapshot {
            mode: if snap.edit_active {
                Mode::Wrist
            } else {
                placement.display_mode()
            },
            pose: placement.absolute_pose(),
            relative: placement.head_relative_pose(),
            follow_view: placement.follow_view(),
            busy: placement.busy(),
            error: placement.error_cloned(),
            revision: placement.revision(),
        }
    };
    if !ensure_wrist_overlay(
        state,
        status,
        backend,
        &snap.wrist_cfg,
        &placement,
        business,
        snap.edit_active,
    ) {
        return;
    }
    status.wrist.tracked_device_available = true;
    if !state.surfaces.ui.dialogue.available || state.surfaces.ui.dialogue.occluded {
        backend.hide(OverlayKind::Wrist);
        state.surfaces.dialogue_cache = None;
        state.surfaces.ui.reset_dialogue_visibility();
        status.wrist.tracked_device_available = state.surfaces.ui.dialogue.available;
        status.wrist.state = if state.surfaces.ui.dialogue.available {
            ResourceState::ReadyHidden
        } else {
            ResourceState::DeviceUnavailable
        };
        return;
    }
    let target = state.surfaces.ui.dialogue.visible;
    if !business && !snap.edit_active && target && state.surfaces.ui.dialogue.pending.is_none() {
        backend.hide(OverlayKind::Wrist);
        return;
    }
    let result = (|| -> Result<(), String> {
        let ready = if !target {
            state.surfaces.dialogue_cache = None;
            state.surfaces.ui.dialogue.retention == Some(retention)
                && state.surfaces.ui.dialogue.fade.active()
                && state
                    .surfaces
                    .ui
                    .dialogue
                    .surface
                    .hold_for_fade(backend, OverlayKind::Wrist)
        } else if !business && !snap.edit_active {
            let hover = state.surfaces.ui.dialogue.hover;
            state.surfaces.ui.dialogue.surface.refresh(
                &mut state.surfaces.store,
                backend,
                OverlayKind::Wrist,
                Some((hover, None, None)),
            )?
        } else {
            let Some(ready) =
                present_wrist_dialogue(state, status, backend, &snap, &placement, retention, now)?
            else {
                return Ok(());
            };
            ready
        };
        finalize_wrist_visibility(
            state,
            status,
            backend,
            &snap.wrist_cfg,
            snap.edit_active,
            placement.revision,
            retention,
            target,
            ready,
            now,
        )
    })();
    if let Err(error) = result {
        state.surfaces.dialogue_cache = None;
        state.surfaces.ui.reset_dialogue_visibility();
        backend.reset(OverlayKind::Wrist);
        wrist_error(status, "wrist_render", error);
    }
}

#[cfg(any(windows, linux_vr))]
#[allow(clippy::too_many_arguments)]
fn finalize_wrist_visibility(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    wrist_cfg: &VrOverlayWristConfig,
    edit_active: bool,
    revision: u64,
    retention: crate::vr_overlay::ui_runtime::DialogueRetentionKey,
    target: bool,
    ready: bool,
    now: Instant,
) -> Result<(), String> {
    if state
        .surfaces
        .ui
        .dialogue
        .surface
        .current_frame(&state.surfaces.store)
    {
        state.surfaces.ui.dialogue.retention = state.surfaces.ui.dialogue.pending;
    }
    // Ordinary content updates keep their current alpha while the renderer replaces pixels.
    let ready = ready
        && (target && state.surfaces.ui.dialogue.fade.active()
            || state.surfaces.ui.dialogue.retention == Some(retention));
    let fade = state.surfaces.ui.dialogue.fade.advance(target, ready, now);
    state.surfaces.ui.dialogue.active = target || fade.animating;
    state.surfaces.ui.dialogue.revision = ready.then_some(if edit_active { 1 } else { revision });
    if ready && (edit_active || fade.factor > 0.0 || fade.animating) {
        let alpha = if edit_active { 1.0 } else { fade.factor };
        backend.set_opacity(OverlayKind::Wrist, wrist_cfg.opacity * alpha)?;
        backend.show(OverlayKind::Wrist)?;
    } else {
        backend.hide(OverlayKind::Wrist);
    }
    status.wrist.state = if fade.animating {
        ResourceState::Fading
    } else if target && ready {
        ResourceState::Visible
    } else if target {
        ResourceState::Creating
    } else {
        ResourceState::ReadyHidden
    };
    if !target && !fade.animating {
        state.surfaces.ui.dialogue.surface.stop(
            &mut state.surfaces.store,
            Some(backend),
            OverlayKind::Wrist,
        );
    }
    status.wrist.last_error_code = None;
    Ok(())
}

#[cfg(all(not(windows), not(linux_vr)))]
pub(super) fn update_wrist(
    _state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    _backend: &mut Backend,
) {
    status.wrist.state = ResourceState::Disabled;
}
