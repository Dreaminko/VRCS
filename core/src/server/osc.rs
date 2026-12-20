use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use super::{ApiResult, IntegrationState, api_error};

pub(super) async fn test_message(State(state): State<IntegrationState>) -> ApiResult<Json<Value>> {
    state.osc.queue_test().map_err(|code| {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnitextError {
    pub(crate) code: &'static str,
    pub(crate) detail: &'static str,
}

impl UnitextError {
    fn from_code(code: &'static str) -> Self {
        let detail = match code {
            "unitext.disabled" => "UniText prop output is disabled",
            "unitext.not_detected" => "UniText avatar parameters have not been detected yet",
            _ => "UniText command queue is full",
        };
        Self { code, detail }
    }
}

pub(crate) fn clear_unitext(state: &IntegrationState) -> Result<(), UnitextError> {
    state.unitext.clear().map_err(UnitextError::from_code)
}

pub(super) async fn test_unitext(State(state): State<IntegrationState>) -> ApiResult<Json<Value>> {
    state
        .unitext
        .queue_test()
        .map_err(UnitextError::from_code)
        .map_err(map_unitext_http_error)?;
    Ok(Json(json!({ "queued": true })))
}

pub(super) async fn clear_unitext_handler(
    State(state): State<IntegrationState>,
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
