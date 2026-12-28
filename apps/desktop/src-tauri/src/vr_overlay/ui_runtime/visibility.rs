use std::sync::Arc;
use std::time::Instant;
use vrcs_core::VrOverlayConfig;

use super::UiRuntime;
use super::pointer::InteractionTargets;
use super::state::{UiSnapshot, UiTick};
use crate::vr_overlay::backend::{Backend, OverlayKind, menu_wrist_config};
use crate::vr_overlay::dialogue;
use crate::vr_overlay::layout_edit::{EditDraft, GrabTarget};
use crate::vr_overlay::placement::{Mode, Pose};
use crate::vr_overlay::player_display;
use crate::vr_overlay::pose::{DeviceId, SpaceId};
use crate::vr_overlay::surface::SurfaceStore;
use crate::vr_overlay::surface_protocol::SurfaceView;
use crate::vr_overlay::ui_driver;
use crate::vr_overlay::wrist_menu;

pub(super) struct TickContext {
    pub(super) snapshot: UiSnapshot,
    pub(super) owner_active: bool,
    pub(super) tracking: Option<(Pose, u32, SpaceId)>,
    pub(super) head: Option<Pose>,
    pub(super) dashboard: bool,
    pub(super) edit_active: bool,
    pub(super) edit_draft: Option<EditDraft>,
    pub(super) edit_visible: [bool; 3],
    pub(super) edit_toolbar_pose: Option<Pose>,
    pub(super) edit_grabbing_device: Option<u32>,
    pub(super) edit_grabbing_target: Option<GrabTarget>,
}

pub(super) struct VisibilitySnapshot {
    pub(super) menu_device: Option<DeviceId>,
    pub(super) dialogue_device: Option<DeviceId>,
}

impl UiRuntime {
    pub(super) fn prepare_tick_context(
        &mut self,
        backend: &mut Backend,
        config: &VrOverlayConfig,
        tick: &UiTick,
    ) -> TickContext {
        if tick.business {
            let bridge = crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge);
            let version = bridge.ui_version();
            if self.snapshot.snapshot_version != Some(version) {
                self.snapshot.snapshot = Arc::new((
                    bridge.snapshot(),
                    bridge.player_display().clone(),
                    bridge.player_display_revision(),
                    bridge.active(),
                ));
                self.snapshot.snapshot_version = Some(version);
            }
        }
        let snapshot = self.snapshot.snapshot.clone();
        let (view, _, _, owner_active) = snapshot.as_ref();
        let owner_active = *owner_active
            && crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge)
                .owns_epoch(view.owner_epoch);
        let tracking = backend.ocr_tracking().ok();
        let origin = tracking.as_ref().map(|t| t.2);
        if backend.tracking_reset()
            || self.pointer.origin.is_some() && origin.is_some() && self.pointer.origin != origin
        {
            self.reset();
        }
        self.pointer.current_origin = origin;
        self.pointer.origin = origin.or(self.pointer.origin);
        let dashboard = backend.system_dashboard_visible();
        let owner_changed = self.apply_context(config, view.owner_epoch, owner_active);
        if !owner_changed && (dashboard || tick.content_owns_input) {
            self.suspend_input();
        }
        let head = tracking.map(|t| t.0);
        let (
            edit_active,
            edit_draft,
            edit_visible,
            edit_toolbar_pose,
            edit_grabbing_device,
            edit_grabbing_target,
        ) = {
            let mut bridge = crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge);
            {
                let placement = bridge.placement_mut();
                if let Some((head, _, _)) = tracking {
                    placement.update_head(head);
                }
                placement.sync_mode(Mode::from_config(&config.wrist.anchor_mode));
                placement.sync_follow_view(config.wrist.follow_view);
                if let Some((head, _, _)) = tracking {
                    placement.initialize_world(dialogue::in_front(head));
                }
            }
            let edit = bridge.layout_edit_mut();
            if edit.is_active() {
                edit.ensure_toolbar_pose(head);
            }
            (
                edit.is_active(),
                edit.draft.clone(),
                edit.visible,
                edit.toolbar_pose,
                edit.grabbing_device(),
                edit.grabbing_target(),
            )
        };
        TickContext {
            snapshot,
            owner_active,
            tracking,
            head,
            dashboard,
            edit_active,
            edit_draft,
            edit_visible,
            edit_toolbar_pose,
            edit_grabbing_device,
            edit_grabbing_target,
        }
    }

    pub(super) fn update_visibility(
        &mut self,
        backend: &Backend,
        config: &VrOverlayConfig,
        ctx: &TickContext,
        players: &player_display::View,
        tick: &UiTick,
        now: Instant,
    ) -> VisibilitySnapshot {
        let active_menu_cfg = ctx
            .edit_draft
            .as_ref()
            .map(|d| &d.wrist_menu)
            .unwrap_or(&config.wrist_menu);
        let active_wrist_cfg = ctx
            .edit_draft
            .as_ref()
            .map(|d| &d.wrist)
            .unwrap_or(&config.wrist);
        let menu_wrist = menu_wrist_config(active_menu_cfg);
        let (menu_device, menu_angle) = backend.wrist_device_and_angle(&menu_wrist, ctx.head);
        let menu_angle = menu_angle.filter(|angle| angle.is_finite());
        if !ctx.edit_active && (menu_angle.is_none() || !config.wrist_menu.enabled) {
            self.menu.ui = Default::default();
            self.menu.fade.reset();
            self.menu.lift = Default::default();
        }
        if !active_menu_cfg
            .items
            .contains(&vrcs_core::WristMenuItemId::Players)
            && self.menu.ui.page != wrist_menu::Page::Home
        {
            self.menu.ui.page = wrist_menu::Page::Home;
        }
        self.menu.ui.clamp(players);
        self.menu.visible = if ctx.edit_active {
            ctx.edit_visible[2] && menu_device.is_some()
        } else {
            config.wrist_menu.enabled
                && self.menu.lift.update(
                    menu_angle,
                    self.menu.pressed.is_some() || self.menu.panel_pressed.is_some(),
                    now,
                )
        };
        let (dialogue_device, dialogue_angle) =
            backend.wrist_device_and_angle(active_wrist_cfg, ctx.head);
        let dialogue_angle = dialogue_angle.filter(|angle| angle.is_finite());
        let bridge = crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge);
        let placement = bridge.placement();
        self.dialogue.available = if ctx.edit_active {
            dialogue_device.is_some()
        } else {
            match placement.display_mode() {
                Mode::World => placement.absolute_pose().is_some() && ctx.tracking.is_some(),
                Mode::Wrist => dialogue_angle.is_some(),
            }
        };
        self.dialogue.occluded = if ctx.edit_active {
            false
        } else {
            placement.display_mode() == Mode::Wrist
                && !tick.dialogue_sample
                && backend.visible(OverlayKind::OcrWrist)
                && backend.ocr_wrist_on_same_hand(&config.wrist)
        };
        if !self.dialogue.available {
            self.dialogue.lift = Default::default();
        }
        let dialogue_lift_visible = ctx.edit_active
            || placement.display_mode() == Mode::World
            || self
                .dialogue
                .lift
                .update(dialogue_angle, self.pointer.router.active(), now);
        self.dialogue.visible = if ctx.edit_active {
            ctx.edit_visible[1] && self.dialogue.available
        } else {
            config.enabled
                && config.wrist.enabled
                && self.dialogue.available
                && !self.dialogue.occluded
                && tick.dialogue_content_active
                && (tick.dialogue_sample || dialogue_lift_visible)
        };
        VisibilitySnapshot {
            menu_device,
            dialogue_device,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn present_menu_surfaces(
        &mut self,
        surfaces: &mut SurfaceStore,
        backend: &mut Backend,
        config: &VrOverlayConfig,
        ctx: &TickContext,
        targets: &mut InteractionTargets,
        hovered: Option<u8>,
        menu_panel_hovered: Option<u8>,
        hold_progress: Option<f32>,
        menu_ui_changed: bool,
        business: bool,
        now: Instant,
    ) {
        let (view, players, _, _) = ctx.snapshot.as_ref();
        let active_menu_cfg = ctx
            .edit_draft
            .as_ref()
            .map(|d| &d.wrist_menu)
            .unwrap_or(&config.wrist_menu);
        let panel_visible =
            !ctx.edit_active && self.menu.visible && self.menu.ui.page != wrist_menu::Page::Home;
        let result = (|| -> Result<(), String> {
            let ready = if self.menu.visible && (business || ctx.edit_active) {
                let mut frame = targets.menu_view.take().expect("menu_view built above");
                if let SurfaceView::Menu {
                    hold_progress: ref mut slot,
                    ..
                } = frame
                {
                    *slot = hold_progress;
                }
                backend.ensure_wrist_menu(active_menu_cfg)?;
                let ready = self.menu.surface.present(
                    surfaces,
                    backend,
                    OverlayKind::WristMenu,
                    frame.clone(),
                    hovered,
                    self.menu.pressed,
                )?;
                self.menu.frame = Some(frame);
                ready
            } else if self.menu.visible {
                self.menu.surface.refresh(
                    surfaces,
                    backend,
                    OverlayKind::WristMenu,
                    Some((hovered, self.menu.pressed, hold_progress)),
                )?
            } else if self.menu.fade.active() {
                self.menu
                    .surface
                    .hold_for_fade(backend, OverlayKind::WristMenu)
            } else {
                false
            };
            let ready =
                ready && (self.menu.fade.active() || self.menu.surface.current_frame(surfaces));
            let panel_ready = if panel_visible
                && (business || menu_ui_changed || self.menu.panel_frame.is_none())
            {
                let frame = if !menu_ui_changed {
                    targets.menu_panel_view.take()
                } else {
                    None
                }
                .unwrap_or_else(|| {
                    ui_driver::build_menu_panel_view(view.dark, players, &self.menu.ui)
                });
                backend.ensure_wrist_menu_panel(active_menu_cfg)?;
                let ready = self.menu.panel_surface.present(
                    surfaces,
                    backend,
                    OverlayKind::WristMenuPanel,
                    frame.clone(),
                    menu_panel_hovered,
                    self.menu.panel_pressed,
                )?;
                self.menu.panel_frame = Some(frame);
                ready
            } else if panel_visible {
                self.menu.panel_surface.refresh(
                    surfaces,
                    backend,
                    OverlayKind::WristMenuPanel,
                    Some((menu_panel_hovered, self.menu.panel_pressed, None)),
                )?
            } else if !self.menu.visible
                && self.menu.fade.active()
                && self.menu.ui.page != wrist_menu::Page::Home
            {
                self.menu
                    .panel_surface
                    .hold_for_fade(backend, OverlayKind::WristMenuPanel)
            } else {
                false
            };
            let panel_ready = panel_ready
                && (self.menu.fade.active() || self.menu.panel_surface.current_frame(surfaces));
            let fade = self.menu.fade.advance(self.menu.visible, ready, now);
            if ready && (ctx.edit_active || fade.factor > 0.0 || fade.animating) {
                let menu_opacity = active_menu_cfg.opacity.clamp(0.1, 1.0);
                backend.set_opacity(
                    OverlayKind::WristMenu,
                    if ctx.edit_active {
                        1.0
                    } else {
                        menu_opacity * fade.factor
                    },
                )?;
                backend.show(OverlayKind::WristMenu)?;
            } else {
                backend.hide(OverlayKind::WristMenu);
            }
            if panel_ready && (fade.factor > 0.0 || fade.animating) {
                backend.set_opacity(OverlayKind::WristMenuPanel, fade.factor)?;
                backend.show(OverlayKind::WristMenuPanel)?;
            } else {
                backend.hide(OverlayKind::WristMenuPanel);
            }
            if !self.menu.visible && !fade.animating {
                self.menu
                    .surface
                    .stop(surfaces, Some(backend), OverlayKind::WristMenu);
            }
            if !panel_visible && (self.menu.visible || !fade.animating) {
                self.menu
                    .panel_surface
                    .stop(surfaces, Some(backend), OverlayKind::WristMenuPanel);
                self.menu.panel_frame = None;
            }
            Ok(())
        })();
        if let Err(error) = result {
            backend.reset(OverlayKind::WristMenu);
            backend.reset(OverlayKind::WristMenuPanel);
            self.menu.fade.reset();
            self.menu.frame = None;
            self.menu.panel_frame = None;
            self.menu.ui = Default::default();
            if self.menu.error.as_ref() != Some(&error) {
                tracing::warn!(%error, "Wrist menu unavailable");
            }
            self.menu.error = Some(error);
        } else {
            self.menu.error = None;
        }
    }
}
