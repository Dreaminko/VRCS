use std::time::Duration;
use tauri::{AppHandle, Emitter};
use vrcs_core::VrOverlayConfig;

use super::pointer::InteractionTargets;
use super::visibility::{TickContext, VisibilitySnapshot};
use super::{UiRuntime, dispatch_placement};
use crate::vr_overlay::backend::Backend;
use crate::vr_overlay::control_protocol::ControlSource;
use crate::vr_overlay::dialogue;
use crate::vr_overlay::interaction::{Event, Kind, Surface};
use crate::vr_overlay::layout_edit::{
    EDIT_TOOLBAR_COMMIT_EVENT, EditTarget, EditToolbarAction, GrabTarget, LayoutEditSession,
};
use crate::vr_overlay::ocr_wrist::LaserEvent;
use crate::vr_overlay::placement::{Mode, Pose};
use crate::vr_overlay::player_display;
use crate::vr_overlay::pose::{DeviceId, PointerInput};
use crate::vr_overlay::surface_protocol::SurfaceId;
use crate::vr_overlay::wrist_menu;

impl UiRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dispatch_layout_edit_events(
        &mut self,
        app: &AppHandle,
        backend: &Backend,
        ctx: &TickContext,
        vis: &VisibilitySnapshot,
        inputs: &[PointerInput],
        events: Vec<Event>,
        elapsed: Duration,
    ) {
        let menu_anchor = vis
            .menu_device
            .and_then(|d| backend.controller_pose(d).map(|p| p.pose));
        let wrist_anchor = vis
            .dialogue_device
            .and_then(|d| backend.controller_pose(d).map(|p| p.pose));
        let mut commit_req = None;
        {
            let bridge_lock = self.layout.bridge.clone();
            let mut bridge = crate::vr_overlay::sync::lock_unpoisoned(&bridge_lock);
            let owner_epoch = bridge.active_owner_epoch();
            let edit = bridge.layout_edit_mut();
            if let Some(grab_dev) = ctx.edit_grabbing_device {
                if let Some(ctrl) = backend.controller_pose(DeviceId(grab_dev)) {
                    let input = inputs.iter().find(|i| i.device.0 == grab_dev);
                    let ray = input
                        .and_then(|i| backend.pointer_pose(i.pointer))
                        .filter(|p| p.space == ctrl.space)
                        .map(|p| p.pose);
                    let scroll = input.map_or(0.0, |i| i.scroll_y);
                    let anchor = match ctx.edit_grabbing_target {
                        Some(GrabTarget::Component(EditTarget::Wrist)) => wrist_anchor,
                        Some(GrabTarget::Component(EditTarget::WristMenu)) => menu_anchor,
                        _ => None,
                    };
                    edit.update_drag(
                        grab_dev,
                        ctrl.pose,
                        ray,
                        ctx.head,
                        anchor,
                        scroll,
                        elapsed.as_secs_f32(),
                    );
                } else {
                    edit.cancel_grab();
                }
            }
            for event in events {
                self.handle_layout_edit_event(
                    edit,
                    backend,
                    inputs,
                    ctx.head,
                    menu_anchor,
                    wrist_anchor,
                    owner_epoch,
                    event,
                    &mut commit_req,
                );
            }
        }
        if let Some(req) = commit_req {
            let req_epoch = req.owner_epoch;
            let req_id = req.id;
            if let Err(error) = app.emit_to("main", EDIT_TOOLBAR_COMMIT_EVENT, req) {
                crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge).resolve_layout_edit(
                    req_epoch,
                    req_id,
                    Some(error.to_string()),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_layout_edit_event(
        &mut self,
        edit: &mut LayoutEditSession,
        backend: &Backend,
        inputs: &[PointerInput],
        head: Option<Pose>,
        menu_anchor: Option<Pose>,
        wrist_anchor: Option<Pose>,
        owner_epoch: u32,
        event: Event,
        commit_req: &mut Option<crate::vr_overlay::layout_edit::EditCommitRequest>,
    ) {
        let ray_pose = |device: u32| -> Option<Pose> {
            inputs
                .iter()
                .find(|i| i.device.0 == device)
                .and_then(|i| backend.pointer_pose(i.pointer))
                .map(|p| p.pose)
        };
        let ctrl_pose = |device: u32| -> Option<Pose> {
            backend.controller_pose(DeviceId(device)).map(|p| p.pose)
        };
        match event.kind {
            Kind::Grab => match (event.hit.key.surface, event.hit.region) {
                (Surface::Headset, 1) => {
                    self.layout.headset_pressed = Some(1);
                    if let (Some(ray), Some(panel)) = (
                        ray_pose(event.device),
                        head.and_then(|h| edit.headset_world_pose(h)),
                    ) {
                        edit.begin_resize(EditTarget::Headset, event.device, ray, panel);
                    }
                }
                (Surface::Headset, _) => {
                    self.layout.headset_pressed = Some(0);
                    if let (Some(ctrl), Some(panel)) = (
                        ctrl_pose(event.device),
                        head.and_then(|h| edit.headset_world_pose(h)),
                    ) {
                        edit.begin_move(
                            GrabTarget::Component(EditTarget::Headset),
                            event.device,
                            ctrl,
                            panel,
                        );
                    }
                }
                (Surface::Dialogue, 1) => {
                    if let (Some(ray), Some(panel)) = (
                        ray_pose(event.device),
                        wrist_anchor.and_then(|a| edit.wrist_world_pose(a)),
                    ) {
                        edit.begin_resize(EditTarget::Wrist, event.device, ray, panel);
                    }
                }
                (Surface::Dialogue, _) => {
                    if let (Some(ctrl), Some(panel)) = (
                        ctrl_pose(event.device),
                        wrist_anchor.and_then(|a| edit.wrist_world_pose(a)),
                    ) {
                        edit.begin_move(
                            GrabTarget::Component(EditTarget::Wrist),
                            event.device,
                            ctrl,
                            panel,
                        );
                    }
                }
                (Surface::Menu, 60) => {
                    self.menu.pressed = Some(60);
                    if let (Some(ray), Some(panel)) = (
                        ray_pose(event.device),
                        menu_anchor.and_then(|a| edit.wrist_menu_world_pose(a)),
                    ) {
                        edit.begin_resize(EditTarget::WristMenu, event.device, ray, panel);
                    }
                }
                (Surface::Menu, _) => {
                    self.menu.pressed = Some(0);
                    if let (Some(ctrl), Some(panel)) = (
                        ctrl_pose(event.device),
                        menu_anchor.and_then(|a| edit.wrist_menu_world_pose(a)),
                    ) {
                        edit.begin_move(
                            GrabTarget::Component(EditTarget::WristMenu),
                            event.device,
                            ctrl,
                            panel,
                        );
                    }
                }
                (Surface::EditToolbar, _) => {
                    self.layout.toolbar_pressed = Some(0);
                    if let (Some(ctrl), Some(panel)) = (ctrl_pose(event.device), edit.toolbar_pose)
                    {
                        edit.begin_move(GrabTarget::Toolbar, event.device, ctrl, panel);
                    }
                }
                _ => {}
            },
            Kind::Release => {
                self.menu.pressed = None;
                self.layout.headset_pressed = None;
                self.layout.toolbar_pressed = None;
                edit.end_grab(event.device, head);
            }
            Kind::Cancel => {
                self.menu.pressed = None;
                self.layout.headset_pressed = None;
                self.layout.toolbar_pressed = None;
                if edit.grabbing_device() == Some(event.device) {
                    edit.cancel_grab();
                }
            }
            Kind::Down if event.hit.key.surface == Surface::EditToolbar => {
                self.layout.toolbar_pressed = Some(event.hit.region);
            }
            Kind::Up if event.hit.key.surface == Surface::EditToolbar => {
                self.layout.toolbar_pressed = None;
                let act = match event.hit.region {
                    1 => Some(EditToolbarAction::ToggleAutoLevel),
                    2 => Some(EditToolbarAction::ToggleFaceHead),
                    3 => Some(EditToolbarAction::ToggleVisible(EditTarget::Headset)),
                    4 => Some(EditToolbarAction::ToggleVisible(EditTarget::Wrist)),
                    5 => Some(EditToolbarAction::ToggleVisible(EditTarget::WristMenu)),
                    6 => Some(EditToolbarAction::ResetSelected),
                    7 => Some(EditToolbarAction::ResetAll),
                    8 => Some(EditToolbarAction::Cancel),
                    9 => Some(EditToolbarAction::Save),
                    _ => None,
                };
                match act {
                    Some(EditToolbarAction::Save) => {
                        if let Ok(req) = edit.begin_commit(owner_epoch) {
                            *commit_req = req;
                        }
                    }
                    Some(other) => edit.apply_toolbar_action(other),
                    None => {}
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn dispatch_normal_events(
        &mut self,
        app: &AppHandle,
        backend: &Backend,
        config: &VrOverlayConfig,
        ctx: &TickContext,
        targets: &InteractionTargets,
        inputs: &[PointerInput],
        events: Vec<Event>,
        elapsed: Duration,
        laser_events: &mut Vec<LaserEvent>,
    ) -> Option<wrist_menu::Command> {
        let mut save = None;
        let save_epoch;
        let mut action = None;
        {
            let mut bridge = crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge);
            save_epoch = bridge.active_owner_epoch();
            let placement = bridge.placement_mut();
            if let Some(device) = placement.dragging() {
                if let Some(controller) = backend.controller_pose(DeviceId(device)) {
                    let input = inputs.iter().find(|i| i.device.0 == device);
                    let ray = input
                        .and_then(|i| backend.pointer_pose(i.pointer))
                        .filter(|p| p.space == controller.space)
                        .map(|p| p.pose);
                    let scroll = input.map_or(0.0, |i| i.scroll_y);
                    placement.drag(device, controller.pose, ray, scroll, elapsed.as_secs_f32());
                } else {
                    placement.cancel_drag();
                }
            }
            for event in events {
                match event.hit.key.surface {
                    Surface::Menu => match event.kind {
                        Kind::Down => self.menu.pressed = Some(event.hit.region),
                        Kind::LongPress => {
                            save = placement.set_mode(
                                Mode::World,
                                ctx.tracking.map(|(head, _, _)| dialogue::in_front(head)),
                            );
                        }
                        Kind::Up => {
                            self.menu.pressed = None;
                            action = targets.menu_layout.as_ref().and_then(|layout| {
                                layout.menu_action(event.hit.region, event.hit.point)
                            });
                        }
                        _ => self.menu.pressed = None,
                    },
                    Surface::MenuPanel => match event.kind {
                        Kind::Down => self.menu.panel_pressed = Some(event.hit.region),
                        Kind::Up => {
                            self.menu.panel_pressed = None;
                            action = targets.menu_panel_layout.as_ref().and_then(|layout| {
                                layout.menu_action(event.hit.region, event.hit.point)
                            });
                        }
                        _ => self.menu.panel_pressed = None,
                    },
                    Surface::Dialogue => match event.kind {
                        Kind::Grab if !placement.busy() => {
                            if let (Some(controller), Some(panel)) = (
                                backend
                                    .controller_pose(DeviceId(event.device))
                                    .map(|pose| pose.pose),
                                placement
                                    .absolute_pose()
                                    .or_else(|| backend.wrist_pose(&config.wrist)),
                            ) {
                                placement.grab(event.device, controller, panel);
                            }
                        }
                        Kind::Release => save = placement.release(event.device),
                        Kind::Cancel => placement.cancel_drag(),
                        Kind::Up if !placement.busy() => match event.hit.region {
                            1 => save = placement.set_mode(Mode::Wrist, None),
                            2 => {
                                let pose = placement
                                    .absolute_pose()
                                    .or_else(|| backend.wrist_pose(&config.wrist));
                                save = placement.set_mode(Mode::World, pose);
                            }
                            3 => {
                                let enabled = !placement.follow_view();
                                save = placement.set_follow_view(enabled);
                            }
                            _ => {}
                        },
                        _ => {}
                    },
                    Surface::Reader => {
                        let point = event
                            .hit
                            .point
                            .map(|v| v * SurfaceId::Reader.size().0 as f32);
                        laser_events.push(match event.kind {
                            Kind::Down => LaserEvent::Down {
                                device: event.device,
                                point,
                            },
                            Kind::Up => LaserEvent::Up {
                                device: event.device,
                                point,
                            },
                            Kind::Grab => LaserEvent::Grab {
                                device: event.device,
                            },
                            Kind::Release => LaserEvent::Release {
                                device: event.device,
                            },
                            Kind::Cancel => LaserEvent::Cancel {
                                device: event.device,
                            },
                            _ => LaserEvent::Leave,
                        });
                    }
                    Surface::Headset | Surface::EditToolbar => {}
                }
            }
        }
        if let Some(request) = save {
            dispatch_placement(app, save_epoch, &self.layout.bridge, request);
        }
        action
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_menu_action(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        config: &VrOverlayConfig,
        ctx: &TickContext,
        owner_epoch: u32,
        players_revision: u32,
        players: &player_display::View,
        action: Option<wrist_menu::Command>,
    ) -> bool {
        let Some(action) = action else {
            return false;
        };
        match action {
            wrist_menu::Command::Control(action) => {
                crate::vr_overlay::control_dispatch::dispatch_control(
                    app,
                    &self.layout.bridge,
                    ControlSource::WristMenu,
                    action,
                );
                false
            }
            wrist_menu::Command::Display(action) => {
                crate::vr_overlay::control_dispatch::dispatch_player_display(
                    app,
                    &self.layout.bridge,
                    ControlSource::WristMenu,
                    (owner_epoch, players_revision),
                    action,
                );
                false
            }
            wrist_menu::Command::Dashboard => {
                if let Err(error) = backend.toggle_dashboard() {
                    tracing::debug!(%error, "VR settings toggle unavailable");
                }
                false
            }
            wrist_menu::Command::LayoutEdit => {
                self.menu.ui.page = wrist_menu::Page::Home;
                crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge)
                    .layout_edit_mut()
                    .enter(config, ctx.dashboard, ctx.head);
                true
            }
            wrist_menu::Command::EditResize => false,
            navigation => self.menu.ui.apply(&navigation, players),
        }
    }
}
