use std::sync::Mutex;

use tauri::{AppHandle, Emitter};

use super::bridge::BridgeCoordinator;
use super::control_protocol::{self, ControlAction, ControlSource};
use super::player_display;
use super::sync::lock_unpoisoned;

pub(super) fn dispatch_control(
    app: &AppHandle,
    bridge: &Mutex<BridgeCoordinator>,
    source: ControlSource,
    action: ControlAction,
) {
    let request = lock_unpoisoned(bridge).begin_control(source, action);
    if let Some(request) = request
        && let Err(error) = app.emit_to("main", control_protocol::REQUEST_EVENT, &request)
    {
        lock_unpoisoned(bridge).finish_control(&request, Some(error.to_string()));
    }
}

pub(super) fn dispatch_player_display(
    app: &AppHandle,
    bridge: &Mutex<BridgeCoordinator>,
    source: ControlSource,
    expected: (u32, u32),
    action: player_display::Action,
) {
    let request = lock_unpoisoned(bridge).begin_player_display(source, expected, action);
    if let Some(request) = request
        && let Err(error) = app.emit_to("main", player_display::REQUEST_EVENT, &request)
    {
        lock_unpoisoned(bridge).finish_player_display(&request, Some(error.to_string()));
    }
}
