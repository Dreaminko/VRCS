#[cfg(any(windows, linux_vr))]
use std::time::Instant;

use tauri::AppHandle;

use super::state::WorkerState;
use super::{ResourceState, VrOverlayStatus, resource_error};
use crate::vr_overlay::backend::{Backend, OverlayKind};

#[cfg(any(windows, linux_vr))]
use super::lock_unpoisoned;
#[cfg(any(windows, linux_vr))]
use super::state::{HeadsetPublishCache, active_caption_notice};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::placement::Pose;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::presentation::{PresentationContent, PresentationFrame};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::surface_protocol::{EditSurfaceOverlay, SurfaceView};
#[cfg(any(windows, linux_vr))]
use vrcs_core::VrOverlayHeadsetConfig;

#[cfg(any(windows, linux_vr))]
struct HeadsetEditSnapshot {
    edit_active: bool,
    edit_revision: u64,
    edit_visible: bool,
    headset_cfg: VrOverlayHeadsetConfig,
    world_override: Option<Pose>,
    edit_overlay: Option<EditSurfaceOverlay>,
}

#[cfg(any(windows, linux_vr))]
fn headset_edit_snapshot(state: &WorkerState) -> HeadsetEditSnapshot {
    let bridge = lock_unpoisoned(&state.bridge);
    let edit = bridge.layout_edit();
    let edit_active = edit.is_active();
    let edit_overlay = if edit_active {
        if let Some(view) = state.dashboard.view.as_ref() {
            edit.surface_overlay(
                crate::vr_overlay::layout_edit::EditTarget::Headset,
                &view.labels,
            )
        } else {
            let labels = crate::vr_overlay::dashboard::DashboardLabels::default();
            edit.surface_overlay(crate::vr_overlay::layout_edit::EditTarget::Headset, &labels)
        }
    } else {
        None
    };
    HeadsetEditSnapshot {
        edit_active,
        edit_revision: edit.revision(),
        edit_visible: edit.component_visible(crate::vr_overlay::layout_edit::EditTarget::Headset),
        headset_cfg: edit
            .draft
            .as_ref()
            .map(|draft| draft.headset.clone())
            .unwrap_or_else(|| state.config.headset.clone()),
        world_override: edit.headset_world_override,
        edit_overlay,
    }
}

#[cfg(any(windows, linux_vr))]
fn apply_headset_opacity_and_show(
    state: &mut WorkerState,
    backend: &mut Backend,
    base_opacity: f32,
    full_opacity: bool,
    frame_opacity: f32,
    visible: bool,
) -> Result<(), String> {
    let shown = backend
        .set_opacity(
            OverlayKind::Headset,
            base_opacity * if full_opacity { 1.0 } else { frame_opacity },
        )
        .and_then(|()| {
            if visible {
                backend.show(OverlayKind::Headset)
            } else {
                backend.hide(OverlayKind::Headset);
                Ok(())
            }
        });
    if shown.is_err() {
        state.reset_headset();
    }
    shown
}

#[cfg(any(windows, linux_vr))]
fn present_headset_surface(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
    snap: &HeadsetEditSnapshot,
    question_draft: Option<(String, String)>,
) -> Result<Option<(bool, f32)>, String> {
    let now = Instant::now();
    let active_draft = (!snap.edit_active).then_some(question_draft).flatten();
    let (notice, notice_error) = if active_draft.is_some() {
        (None, false)
    } else {
        active_caption_notice(state, now)
    };
    let dark = lock_unpoisoned(&state.bridge).dark();
    let headset_revision = state.presentation.headset.revision();
    if let Some(frame_opacity) = state
        .surfaces
        .headset_cache
        .as_ref()
        .filter(|cache| {
            cache.headset_revision == headset_revision
                && cache.config_revision == state.presentation.config_revision
                && cache.dashboard_revision == state.presentation.dashboard_caption_revision
                && cache.edit_active == snap.edit_active
                && (!snap.edit_active || cache.edit_revision == snap.edit_revision)
                && cache.sample == state.presentation.headset_sample
                && cache.dark == dark
                && cache.draft == active_draft
                && cache.notice.as_deref() == notice.as_deref()
                && cache.notice_error == notice_error
                && cache.next_change.is_none_or(|at| now < at)
                && (cache.frame_opacity.is_none() || state.surfaces.headset.has_published_key())
        })
        .map(|cache| cache.frame_opacity)
    {
        let Some(frame_opacity) = frame_opacity else {
            backend.hide(OverlayKind::Headset);
            status.headset.state = ResourceState::ReadyHidden;
            status.headset.last_error_code = None;
            return Ok(None);
        };
        let feedback = snap.edit_active.then_some((
            state.surfaces.ui.layout.headset_hover,
            state.surfaces.ui.layout.headset_pressed,
            None,
        ));
        let visible =
            state
                .surfaces
                .headset
                .refresh(app, backend, OverlayKind::Headset, feedback)?;
        apply_headset_opacity_and_show(
            state,
            backend,
            snap.headset_cfg.opacity,
            snap.edit_active || notice.is_some(),
            frame_opacity,
            visible,
        )?;
        return Ok(Some((visible, frame_opacity)));
    }

    let Some((view, frame_opacity, next_change)) = build_headset_view(
        state,
        snap,
        now,
        dark,
        active_draft.as_ref(),
        &notice,
        notice_error,
    )?
    else {
        let next_change = if snap.edit_active || state.presentation.headset_sample {
            None
        } else {
            state
                .presentation
                .headset
                .next_change(now, &snap.headset_cfg)
        };
        state.surfaces.headset_cache = Some(HeadsetPublishCache {
            headset_revision,
            config_revision: state.presentation.config_revision,
            dashboard_revision: state.presentation.dashboard_caption_revision,
            edit_revision: snap.edit_revision,
            edit_active: snap.edit_active,
            sample: state.presentation.headset_sample,
            dark,
            draft: None,
            notice,
            notice_error,
            frame_opacity: None,
            next_change,
        });
        backend.hide(OverlayKind::Headset);
        status.headset.state = ResourceState::ReadyHidden;
        status.headset.last_error_code = None;
        return Ok(None);
    };

    let visible = state.surfaces.headset.present(
        app,
        backend,
        OverlayKind::Headset,
        view,
        state.surfaces.ui.layout.headset_hover,
        state.surfaces.ui.layout.headset_pressed,
    )?;
    apply_headset_opacity_and_show(
        state,
        backend,
        snap.headset_cfg.opacity,
        snap.edit_active || notice.is_some(),
        frame_opacity,
        visible,
    )?;
    state.surfaces.headset_cache =
        state
            .surfaces
            .headset
            .has_published_key()
            .then_some(HeadsetPublishCache {
                headset_revision,
                config_revision: state.presentation.config_revision,
                dashboard_revision: state.presentation.dashboard_caption_revision,
                edit_revision: snap.edit_revision,
                edit_active: snap.edit_active,
                sample: state.presentation.headset_sample,
                dark,
                draft: active_draft,
                notice,
                notice_error,
                frame_opacity: Some(frame_opacity),
                next_change,
            });
    Ok(Some((visible, frame_opacity)))
}

#[cfg(any(windows, linux_vr))]
fn build_headset_view(
    state: &WorkerState,
    snap: &HeadsetEditSnapshot,
    now: Instant,
    dark: bool,
    active_draft: Option<&(String, String)>,
    notice: &Option<String>,
    notice_error: bool,
) -> Result<Option<(SurfaceView, f32, Option<Instant>)>, String> {
    #[cfg(windows)]
    let vision_view = active_draft.map(|(text, placeholder)| SurfaceView::VisionDraft {
        dark,
        text: text.clone(),
        placeholder: placeholder.clone(),
        font_size: snap.headset_cfg.font_size_px,
        opacity: snap.headset_cfg.background_opacity,
    });
    #[cfg(not(windows))]
    let vision_view: Option<SurfaceView> = {
        let _ = active_draft;
        None
    };

    if let Some(view) = vision_view {
        return Ok(Some((view, 1.0_f32, None)));
    }
    let frame = if state.presentation.headset_sample {
        Some(PresentationFrame::headset(
            "VRCS Headset Overlay Sample / 视野字幕预览",
            1.0,
        ))
    } else {
        state.presentation.headset.frame_with_translation_display(
            now,
            &snap.headset_cfg,
            &state.config.translation_display,
        )
    };
    let frame = frame
        .or_else(|| {
            notice.as_ref().map(|_| PresentationFrame {
                content: PresentationContent::Headset(Vec::new()),
                opacity: 1.0,
            })
        })
        .or_else(|| {
            snap.edit_active.then(|| {
                PresentationFrame::headset("VRCS Headset Overlay Sample / 视野字幕预览", 1.0)
            })
        });
    let next_change = if snap.edit_active || state.presentation.headset_sample {
        None
    } else {
        state
            .presentation
            .headset
            .next_change(now, &snap.headset_cfg)
    };
    let Some(frame) = frame else {
        return Ok(None);
    };
    let PresentationContent::Headset(messages) = frame.content else {
        return Err("Invalid headset content".into());
    };
    let view = SurfaceView::Headset {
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
        dark,
        messages,
        notice: notice.clone(),
        notice_error,
        labels: state
            .dashboard
            .view
            .as_ref()
            .map(|view| view.labels.captions.clone())
            .unwrap_or_default(),
        lines_per_language: snap.headset_cfg.lines_per_language,
        font_size: snap.headset_cfg.font_size_px,
        opacity: snap.headset_cfg.background_opacity,
        edit_mode: snap.edit_overlay.clone(),
    };
    Ok(Some((view, frame.opacity, next_change)))
}

pub(super) fn update_headset(
    app: &AppHandle,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    backend: &mut Backend,
) {
    #[cfg(all(not(windows), not(linux_vr)))]
    let _ = app;
    #[cfg(windows)]
    let question_draft = state
        .ocr
        .vision
        .draft()
        .map(|text| (text, state.ocr.vision.listening_label().to_owned()));
    #[cfg(not(windows))]
    let question_draft: Option<(String, String)> = None;
    #[cfg(any(windows, linux_vr))]
    let snap = headset_edit_snapshot(state);
    #[cfg(any(windows, linux_vr))]
    let (edit_active, edit_visible, headset_cfg) =
        (snap.edit_active, snap.edit_visible, &snap.headset_cfg);
    #[cfg(not(any(windows, linux_vr)))]
    let (edit_active, edit_visible, headset_cfg) = (false, true, &state.config.headset);

    // A held visual question temporarily owns the subtitle surface, without
    // changing subtitle history or requiring the subtitle display to be enabled.
    if edit_active && !edit_visible {
        backend.hide(OverlayKind::Headset);
        #[cfg(any(windows, linux_vr))]
        {
            state.surfaces.headset_cache = None;
        }
        status.headset.state = ResourceState::ReadyHidden;
        status.headset.last_error_code = None;
        return;
    }
    if !edit_active && question_draft.is_none() && (!state.config.enabled || !headset_cfg.enabled) {
        backend.reset(OverlayKind::Headset);
        state.reset_headset();
        status.headset.state = ResourceState::Disabled;
        status.headset.last_error_code = None;
        return;
    }
    status.headset.state = ResourceState::Creating;
    #[cfg(any(windows, linux_vr))]
    let absolute_override = if snap.edit_active {
        snap.world_override
            .and_then(|pose| backend.ocr_tracking().ok().map(|t| (pose, t.2)))
    } else {
        None
    };
    #[cfg(not(any(windows, linux_vr)))]
    let absolute_override = None;
    if let Err(error) = backend.ensure_headset(headset_cfg, absolute_override) {
        backend.reset(OverlayKind::Headset);
        state.reset_headset();
        resource_error(
            &mut status.headset,
            "headset_setup",
            error,
            &mut status.last_error_detail,
        );
        return;
    }

    #[cfg(any(windows, linux_vr))]
    let presented = present_headset_surface(app, state, status, backend, &snap, question_draft);
    #[cfg(all(not(windows), not(linux_vr)))]
    let presented: Result<Option<(bool, f32)>, String> =
        Err("VR Overlay is only supported on Windows".into());
    match presented {
        Ok(None) => {}
        Ok(Some((visible, frame_opacity))) => {
            status.headset.state = if !visible {
                ResourceState::Creating
            } else if frame_opacity < 1.0 {
                ResourceState::Fading
            } else {
                ResourceState::Visible
            };
            status.headset.last_error_code = None;
        }
        Err(error) => {
            backend.reset(OverlayKind::Headset);
            #[cfg(any(windows, linux_vr))]
            {
                state.surfaces.headset_cache = None;
            }
            resource_error(
                &mut status.headset,
                "headset_render",
                error,
                &mut status.last_error_detail,
            );
        }
    }
}
