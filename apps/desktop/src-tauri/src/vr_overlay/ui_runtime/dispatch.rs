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
use crate::vr_overlay::ui_driver::{self, LayoutEditEventOutcome, MenuEventOutcome};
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
        let ray_pose = inputs
            .iter()
            .find(|i| i.device.0 == event.device)
            .and_then(|i| backend.pointer_pose(i.pointer))
            .map(|p| p.pose);
        let ctrl_pose = backend
            .controller_pose(DeviceId(event.device))
            .map(|p| p.pose);
        let panel_world = match event.hit.key.surface {
            Surface::Headset => head.and_then(|h| edit.headset_world_pose(h)),
            Surface::Dialogue => wrist_anchor.and_then(|a| edit.wrist_world_pose(a)),
            Surface::Menu => menu_anchor.and_then(|a| edit.wrist_menu_world_pose(a)),
            Surface::EditToolbar => edit.toolbar_pose,
            _ => None,
        };
        if event.kind == Kind::Grab {
            match (event.hit.key.surface, event.hit.region) {
                (Surface::Headset, 1) => self.layout.headset_pressed = Some(1),
                (Surface::Headset, _) => self.layout.headset_pressed = Some(0),
                (Surface::Menu, 60) => self.menu.pressed = Some(60),
                (Surface::Menu, _) => self.menu.pressed = Some(0),
                (Surface::EditToolbar, _) => self.layout.toolbar_pressed = Some(0),
                _ => {}
            }
        }
        match ui_driver::route_layout_edit_event(
            edit,
            event,
            head,
            ctrl_pose,
            ray_pose,
            panel_world,
        ) {
            LayoutEditEventOutcome::Released | LayoutEditEventOutcome::Cancelled => {
                self.menu.pressed = None;
                self.layout.headset_pressed = None;
                self.layout.toolbar_pressed = None;
            }
            LayoutEditEventOutcome::ToolbarPressed(region) => {
                self.layout.toolbar_pressed = Some(region);
            }
            LayoutEditEventOutcome::ToolbarAction(act) => {
                self.layout.toolbar_pressed = None;
                match act {
                    EditToolbarAction::Save => {
                        if let Ok(req) = edit.begin_commit(owner_epoch) {
                            *commit_req = req;
                        }
                    }
                    other => edit.apply_toolbar_action(other),
                }
            }
            LayoutEditEventOutcome::ToolbarReleased => {
                self.layout.toolbar_pressed = None;
            }
            LayoutEditEventOutcome::StartedResize { .. }
            | LayoutEditEventOutcome::StartedMove { .. }
            | LayoutEditEventOutcome::None => {}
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
                    Surface::Menu => {
                        match ui_driver::route_menu_event(event, targets.menu_layout.as_deref()) {
                            MenuEventOutcome::Pressed(region) => self.menu.pressed = Some(region),
                            MenuEventOutcome::LongPress => {
                                save = placement.set_mode(
                                    Mode::World,
                                    ctx.tracking.map(|(head, _, _)| dialogue::in_front(head)),
                                );
                            }
                            MenuEventOutcome::Command(cmd) => {
                                self.menu.pressed = None;
                                action = cmd;
                            }
                            MenuEventOutcome::Cleared => self.menu.pressed = None,
                        }
                    }
                    Surface::MenuPanel => match ui_driver::route_menu_event(
                        event,
                        targets.menu_panel_layout.as_deref(),
                    ) {
                        MenuEventOutcome::Pressed(region) => self.menu.panel_pressed = Some(region),
                        MenuEventOutcome::Command(cmd) => {
                            self.menu.panel_pressed = None;
                            action = cmd;
                        }
                        MenuEventOutcome::LongPress | MenuEventOutcome::Cleared => {
                            self.menu.panel_pressed = None;
                        }
                    },
                    Surface::Dialogue => {
                        let controller = backend
                            .controller_pose(DeviceId(event.device))
                            .map(|pose| pose.pose);
                        let panel_pose = placement
                            .absolute_pose()
                            .or_else(|| backend.wrist_pose(&config.wrist));
                        if let Some(req) = ui_driver::route_dialogue_event(
                            placement, event, controller, panel_pose,
                        ) {
                            save = Some(req);
                        }
                    }
                    Surface::Reader => {
                        laser_events.push(ui_driver::reader_laser_event(
                            event.kind,
                            event.device,
                            event.hit.point,
                        ));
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
