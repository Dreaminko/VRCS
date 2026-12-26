use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, Sse};
use futures_util::Stream;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::command_ai::{
    CommandExecuteRequest, CommandPlanEventSink, CommandPlanRequest, CommandPlanStreamEvent,
    execute, plan, plan_with_events,
};

use super::sse::{sse_error_event, sse_event, sse_response};
use super::{ApiResult, AppState, api_error, map_text_ai_error};

pub(super) async fn plan_command(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CommandPlanRequest>,
) -> ApiResult<Json<Value>> {
    let response = plan(&state, input).await.map_err(map_text_ai_error)?;
    Ok(Json(json!(response)))
}

pub(super) async fn plan_command_stream(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CommandPlanRequest>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    if input.query.trim().is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "command_ai.empty_query",
            "Command query cannot be empty",
        ));
    }

    let (tx, rx) = mpsc::channel(64);
    let event_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let on_event: CommandPlanEventSink = Arc::new(move |event| {
            let sse = match event {
                CommandPlanStreamEvent::Stage(stage) => {
                    sse_event("stage", &json!({ "stage": stage }))
                }
                CommandPlanStreamEvent::ToolStart { call_id, tool } => sse_event(
                    "tool_start",
                    &json!({
                        "call_id": call_id,
                        "tool": tool,
                    }),
                ),
                CommandPlanStreamEvent::ToolDone { call_id, trace } => sse_event(
                    "tool_done",
                    &json!({
                        "call_id": call_id,
                        "tool": trace.tool,
                        "ok": trace.ok,
                        "count": trace.count,
                    }),
                ),
                CommandPlanStreamEvent::ReplyPartial { reply } => {
                    sse_event("partial", &json!({ "reply": reply }))
                }
            };
            let _ = event_tx.try_send(sse);
        });

        let final_event = match plan_with_events(&state, input, Some(on_event)).await {
            Ok(response) => sse_event("done", &response),
            Err(err) => {
                sse_error_event(err.code, &err.detail, json!({ "retryable": err.retryable }))
            }
        };
        let _ = tx.send(final_event).await;
    });

    Ok(sse_response(rx, handle))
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
