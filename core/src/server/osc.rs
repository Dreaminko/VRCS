use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::app_ops::osc::{UnitextError, clear_unitext};

use super::{ApiResult, AppState, api_error};

pub(super) async fn test_message(State(state): State<Arc<AppState>>) -> ApiResult<Json<Value>> {
    state.integrations.osc.queue_test().map_err(|code| {
        let (status, detail) = match code {
            "osc.disabled" => (StatusCode::CONFLICT, "OSC chatbox output is disabled"),
            "osc.blocked_vrchat_muted" => (
                StatusCode::CONFLICT,
                "OSC chatbox output is blocked because VRChat is muted",
            ),
            "osc.blocked_mute_unknown" => (
                StatusCode::CONFLICT,
                "OSC chatbox output is blocked until the VRChat mute state is known",
            ),
            _ => (StatusCode::SERVICE_UNAVAILABLE, "OSC chatbox queue is full"),
        };
        api_error(status, code, detail)
    })?;
    Ok(Json(json!({ "queued": true })))
}

pub(super) async fn test_unitext(State(state): State<Arc<AppState>>) -> ApiResult<Json<Value>> {
    state
        .integrations
        .unitext
        .queue_test()
        .map_err(UnitextError::from_code)
        .map_err(map_unitext_http_error)?;
    Ok(Json(json!({ "queued": true })))
}

pub(super) async fn clear_unitext_handler(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Value>> {
    clear_unitext(&state).map_err(map_unitext_http_error)?;
    Ok(Json(json!({ "cleared": true })))
}

fn map_unitext_http_error(error: UnitextError) -> (StatusCode, Json<Value>) {
    let status = match error.code {
        "unitext.disabled" | "unitext.not_detected" => StatusCode::CONFLICT,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    };
    api_error(status, error.code, error.detail)
}
