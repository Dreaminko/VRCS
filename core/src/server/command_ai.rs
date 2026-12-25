use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::command_ai::{CommandExecuteRequest, CommandPlanRequest, execute, plan};

use super::{ApiResult, AppState, api_error, map_text_ai_error};

pub(super) async fn plan_command(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CommandPlanRequest>,
) -> ApiResult<Json<Value>> {
    let response = plan(&state, input).await.map_err(map_text_ai_error)?;
    Ok(Json(json!(response)))
}

pub(super) async fn execute_command(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CommandExecuteRequest>,
) -> ApiResult<Json<Value>> {
    let response = execute(&state, input).await.map_err(|err| {
        let status = if err.conflict {
            StatusCode::CONFLICT
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        api_error(status, err.code, err.detail)
    })?;
    Ok(Json(json!(response)))
}
