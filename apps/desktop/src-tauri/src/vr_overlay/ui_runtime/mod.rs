mod dispatch;
mod pointer;
mod state;
#[cfg(test)]
mod tests;
mod visibility;

use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Emitter};
use vrcs_core::VrOverlayConfig;

use super::backend::{Backend, OverlayKind};
use super::control_protocol::ControlHub;
use super::dialogue;
use super::interaction::Surface;
use super::layout_edit::LayoutEditSession;
use super::ocr_wrist::LaserEvent;
use super::placement::{Mode, Placement, Request};
use super::pose::SpaceId;
use super::surface::SurfaceStore;

pub use state::PlacementRequest;
pub(in crate::vr_overlay) use state::{DialogueRetentionKey, UiTick};
use state::{DialogueState, LayoutEditState, MenuState, PointerState, SnapshotState};

pub fn dispatch_placement(
    app: &AppHandle,
    epoch: u32,
    placement: &Mutex<Placement>,
    request: Request,
) {
    let error = if epoch == 0 {
        Some("Controls are unavailable".into())
    } else {
        app.emit_to(
            "main",
            "vr-overlay-placement-request",
            PlacementRequest {
                owner_epoch: epoch,
                id: request.id,
                mode: request.mode,
                follow_view: request.follow_view,
            },
        )
        .err()
        .map(|e| e.to_string())
    };
    if error.is_some() {
        super::sync::lock_unpoisoned(placement).resolve(request.id, false, error);
    }
}

pub struct UiRuntime {
    pub menu: MenuState,
    pub dialogue: DialogueState,
    pub pointer: PointerState,
    pub layout: LayoutEditState,
    pub snapshot: SnapshotState,
}

impl UiRuntime {
    pub fn new(
        placement: Arc<Mutex<Placement>>,
        layout_edit: Arc<Mutex<LayoutEditSession>>,
    ) -> Self {
        Self {
            menu: MenuState::default(),
            dialogue: DialogueState::default(),
            pointer: PointerState::default(),
            layout: LayoutEditState::new(placement, layout_edit),
            snapshot: SnapshotState::default(),
        }
    }

    pub fn current_origin(&self) -> Option<SpaceId> {
        self.pointer.current_origin
    }

    pub fn finish_surfaces(
        &mut self,
        surfaces: &mut SurfaceStore,
        mut backend: Option<&mut Backend>,
    ) {
        self.menu
            .surface
            .finish_tick(surfaces, backend.as_deref_mut(), OverlayKind::WristMenu);
        self.menu.panel_surface.finish_tick(
            surfaces,
            backend.as_deref_mut(),
            OverlayKind::WristMenuPanel,
        );
        self.dialogue
            .surface
            .finish_tick(surfaces, backend, OverlayKind::Wrist);
    }

    pub fn stop_surfaces(
        &mut self,
        surfaces: &mut SurfaceStore,
        mut backend: Option<&mut Backend>,
    ) {
        self.menu
            .surface
            .stop(surfaces, backend.as_deref_mut(), OverlayKind::WristMenu);
        self.menu.panel_surface.stop(
            surfaces,
            backend.as_deref_mut(),
            OverlayKind::WristMenuPanel,
        );
        self.dialogue
            .surface
            .stop(surfaces, backend, OverlayKind::Wrist);
    }

    pub fn confirm_frames(&mut self, accepted: bool) {
        self.menu.surface.confirm_frame(accepted);
        self.menu.panel_surface.confirm_frame(accepted);
        self.dialogue.surface.confirm_frame(accepted);
    }

    pub fn fast_tick(&self) -> bool {
        self.menu.fade.animating()
            || self.dialogue.fade.animating()
            || self.pointer.router.active()
            || self.pointer.active.is_some()
            || super::sync::lock_unpoisoned(&self.layout.layout_edit).is_active()
    }

    pub fn pointer_fast_tick(&self) -> bool {
        self.pointer.active.is_some()
            || self.pointer.router.active()
            || super::sync::lock_unpoisoned(&self.layout.layout_edit).is_active()
    }

    pub fn reset_dialogue_visibility(&mut self) {
        self.dialogue.fade.reset();
        self.dialogue.active = false;
        self.dialogue.retention = None;
        self.dialogue.pending = None;
        self.dialogue.revision = None;
        self.dialogue.hover = None;
    }

    pub(super) fn dialogue_input_allowed(&self, current: DialogueRetentionKey) -> bool {
        self.dialogue.fade.input_allowed(self.dialogue.visible)
            && self
                .dialogue
                .retention
                .is_some_and(|retained| retained.policy == current.policy)
    }

    pub(super) fn suspend_input(&mut self) {
        self.pointer.router.cancel();
        self.pointer.targets.clear();
        self.pointer.devices.clear();
        self.pointer.active = None;
        self.pointer.last_input = Instant::now();
        self.menu.pressed = None;
        self.menu.panel_pressed = None;
        self.layout.headset_hover = None;
        self.layout.headset_pressed = None;
        self.layout.toolbar_hover = None;
        self.layout.toolbar_pressed = None;
        super::sync::lock_unpoisoned(&self.layout.placement).cancel_drag();
        super::sync::lock_unpoisoned(&self.layout.layout_edit).cancel_grab();
    }

    pub(super) fn apply_context(
        &mut self,
        config: &VrOverlayConfig,
        owner_epoch: u32,
        owner_active: bool,
    ) -> bool {
        let changes = self
            .snapshot
            .context
            .diff(config, owner_epoch, owner_active);
        if !changes.owner && !changes.menu && !changes.dialogue {
            return false;
        }
        if changes.owner {
            self.suspend_input();
            self.snapshot.generation += 1;
        }
        if changes.menu {
            let _ = self.pointer.router.cancel_surface(Surface::Menu);
            let _ = self.pointer.router.cancel_surface(Surface::MenuPanel);
            self.menu.pressed = None;
            self.menu.panel_pressed = None;
            self.menu.panel_frame = None;
            self.menu.fade.reset();
            self.menu.lift = Default::default();
            self.menu.ui = Default::default();
            self.menu.generation += 1;
        }
        if changes.dialogue {
            let _ = self.pointer.router.cancel_surface(Surface::Dialogue);
            self.reset_dialogue_visibility();
            self.dialogue.lift = Default::default();
            super::sync::lock_unpoisoned(&self.layout.placement).cancel();
            self.dialogue.generation += 1;
        }
        self.snapshot
            .context
            .update(config, owner_epoch, owner_active);
        changes.owner
    }

    pub fn reset(&mut self) {
        self.pointer.router.cancel();
        self.pointer.targets.clear();
        self.pointer.devices.clear();
        self.pointer.active = None;
        self.pointer.cursor_error = None;
        self.pointer.last_input = Instant::now();
        self.snapshot.generation += 1;
        self.menu.generation += 1;
        self.dialogue.generation += 1;
        self.pointer.origin = None;
        self.pointer.current_origin = None;
        self.snapshot.snapshot_version = None;
        self.layout.headset_hover = None;
        self.layout.headset_pressed = None;
        self.layout.toolbar_hover = None;
        self.layout.toolbar_pressed = None;
        self.menu.frame = None;
        self.menu.panel_frame = None;
        self.menu.ui = Default::default();
        self.menu.surface.reset();
        self.menu.panel_surface.reset();
        self.dialogue.surface.reset();
        self.menu.visible = false;
        self.dialogue.visible = false;
        self.dialogue.revision = None;
        self.dialogue.hover = None;
        self.menu.lift = Default::default();
        self.dialogue.lift = Default::default();
        self.menu.fade.reset();
        self.reset_dialogue_visibility();
        self.menu.pressed = None;
        self.menu.panel_pressed = None;
        super::sync::lock_unpoisoned(&self.layout.placement).reset_tracking();
    }

    pub fn place(
        &mut self,
        app: &AppHandle,
        backend: &Backend,
        controls: &Mutex<ControlHub>,
        mode: Mode,
    ) {
        let epoch = {
            let hub = super::sync::lock_unpoisoned(controls);
            if hub.active() {
                hub.snapshot().owner_epoch
            } else {
                0
            }
        };
        if epoch == 0 {
            return;
        }
        let mut p = super::sync::lock_unpoisoned(&self.layout.placement);
        let pose = if mode == Mode::World {
            match backend.ocr_tracking() {
                Ok((head, _, _)) => {
                    p.update_head(head);
                    Some(dialogue::in_front(head))
                }
                Err(error) => {
                    p.error = Some(error);
                    return;
                }
            }
        } else {
            None
        };
        if let Some(request) = p.set_mode(mode, pose) {
            drop(p);
            dispatch_placement(app, epoch, &self.layout.placement, request);
        }
    }

    pub fn tick_with_cadence(
        &mut self,
        surfaces: &mut SurfaceStore,
        app: &AppHandle,
        backend: &mut Backend,
        config: &VrOverlayConfig,
        controls: &Mutex<ControlHub>,
        tick: UiTick,
    ) -> (Vec<LaserEvent>, bool) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.pointer.last_input);
        let frame = self.prepare_tick_context(backend, config, controls, &tick);
        let (view, players, players_revision, _) = frame.snapshot.as_ref();
        let vis = self.update_visibility(backend, config, &frame, players, &tick, now);
        let mut targets =
            self.collect_interaction_targets(surfaces, backend, config, &frame, &vis, &tick);
        let routed = self.route_pointer_and_scroll(surfaces, backend, &frame, &targets, elapsed);
        let mut events = routed.laser_events;
        let action = if frame.edit_active {
            self.dispatch_layout_edit_events(
                app,
                backend,
                &frame,
                &vis,
                &routed.inputs,
                routed.events,
                elapsed,
            );
            None
        } else {
            self.dispatch_normal_events(
                app,
                backend,
                config,
                &frame,
                &targets,
                &routed.inputs,
                routed.events,
                elapsed,
                &mut events,
            )
        };
        let menu_ui_changed = self.apply_menu_action(
            app,
            backend,
            config,
            controls,
            &frame,
            view.owner_epoch,
            *players_revision,
            players,
            action,
        );
        self.present_menu_surfaces(
            surfaces,
            backend,
            config,
            &frame,
            &mut targets,
            routed.hovered,
            routed.menu_panel_hovered,
            routed.hold_progress,
            menu_ui_changed,
            tick.business,
            now,
        );
        (events, routed.ui_focus)
    }
}
