use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::automation::{
    AutomationContext, AutomationInput, TriggerType, execute_rule, live_context, undo_last,
    validate_input,
};
use crate::db::db_call;

use super::{ApiResult, CaptureContext, api_domain_error, api_error, map_app_op_error};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ToggleInput {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PausedInput {
    paused: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReorderInput {
    ids: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct RunsQuery {
    #[serde(default = "default_runs_limit")]
    limit: usize,
}

fn default_runs_limit() -> usize {
    20
}

#[derive(Default, Deserialize)]
pub(super) struct TestContextInput {
    pub trigger_type: Option<TriggerType>,
    pub world_name: Option<String>,
    pub previous_world_name: Option<String>,
    pub muted: Option<bool>,
    pub member_count: Option<usize>,
    pub capture_running: Option<bool>,
    pub osc_enabled: Option<bool>,
    pub active_preset_id: Option<String>,
    pub current_hour: Option<u32>,
    /// Optional unsaved draft definition to test before saving.
    pub draft: Option<AutomationInput>,
}

pub(super) async fn list(State(state): State<CaptureContext>) -> ApiResult<Json<Value>> {
    let rules = state
        .content
        .db_read_call(|db| db.list_automations())
        .await
        .map_err(|err| api_domain_error(err, "automation.list_failed"))?;
    let context = live_context(&state, TriggerType::Manual, None);
    let paused = state.integrations.automation.is_paused();
    let undo = state.integrations.automation.undo_info();
    Ok(Json(json!({
        "automations": rules,
        "paused": paused,
        "undo": undo,
        "context": context,
    })))
}

pub(super) async fn create(
    State(state): State<CaptureContext>,
    Json(input): Json<AutomationInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    validate_input(&input)
        .map_err(|err| api_error(StatusCode::UNPROCESSABLE_ENTITY, "automation.invalid", err))?;
    let created = db_call(Arc::clone(&state.content.db), move |db| {
        db.create_automation(input)
    })
    .await
    .map_err(|err| api_domain_error(err, "automation.create_failed"))?;
    Ok((StatusCode::CREATED, Json(json!({ "automation": created }))))
}

pub(super) async fn update(
    State(state): State<CaptureContext>,
    Path(id): Path<String>,
    Json(input): Json<AutomationInput>,
) -> ApiResult<Json<Value>> {
    validate_input(&input)
        .map_err(|err| api_error(StatusCode::UNPROCESSABLE_ENTITY, "automation.invalid", err))?;
    let updated = db_call(Arc::clone(&state.content.db), move |db| {
        db.update_automation(&id, input)
    })
    .await
    .map_err(|err| api_domain_error(err, "automation.update_failed"))?;
    let Some(rule) = updated else {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "automation.not_found",
            "Automation not found",
        ));
    };
    Ok(Json(json!({ "automation": rule })))
}

pub(super) async fn set_enabled(
    State(state): State<CaptureContext>,
    Path(id): Path<String>,
    Json(input): Json<ToggleInput>,
) -> ApiResult<Json<Value>> {
    let changed = db_call(Arc::clone(&state.content.db), move |db| {
        db.set_automation_enabled(&id, input.enabled)
    })
    .await
    .map_err(|err| api_domain_error(err, "automation.update_failed"))?;
    if !changed {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "automation.not_found",
            "Automation not found",
        ));
    }
    Ok(Json(json!({ "ok": true, "enabled": input.enabled })))
}

pub(super) async fn reorder(
    State(state): State<CaptureContext>,
    Json(input): Json<ReorderInput>,
) -> ApiResult<Json<Value>> {
    db_call(Arc::clone(&state.content.db), move |db| {
        db.reorder_automations(&input.ids)
    })
    .await
    .map_err(|err| api_domain_error(err, "automation.reorder_failed"))?;
    Ok(Json(json!({ "ok": true })))
}

pub(super) async fn delete(
    State(state): State<CaptureContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let deleted = db_call(Arc::clone(&state.content.db), move |db| {
        db.delete_automation(&id)
    })
    .await
    .map_err(|err| api_domain_error(err, "automation.delete_failed"))?;
    if !deleted {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "automation.not_found",
            "Automation not found",
        ));
    }
    Ok(Json(json!({ "ok": true })))
}

pub(super) async fn set_paused(
    State(state): State<CaptureContext>,
    Json(input): Json<PausedInput>,
) -> Json<Value> {
    state.integrations.automation.set_paused(input.paused);
    Json(json!({ "paused": input.paused }))
}

pub(super) async fn run_now(
    State(state): State<CaptureContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let rule = state
        .content
        .db_read_call(move |db| db.get_automation(&id))
        .await
        .map_err(|err| api_domain_error(err, "automation.load_failed"))?
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                "automation.not_found",
                "Automation not found",
            )
        })?;
    let ctx = live_context(&state, TriggerType::Manual, None);
    let (record, _) = execute_rule(&state, &rule, ctx, false, None, 0).await;
    let undo = state.integrations.automation.undo_info();
    Ok(Json(json!({ "run": record, "undo": undo })))
}

pub(super) async fn test_rule(
    State(state): State<CaptureContext>,
    Path(id): Path<String>,
    input: Option<Json<TestContextInput>>,
) -> ApiResult<Json<Value>> {
    let input = input.map(|Json(v)| v).unwrap_or_default();
    let rule = if let Some(draft) = input.draft {
        validate_input(&draft)
            .map_err(|err| api_error(StatusCode::UNPROCESSABLE_ENTITY, "automation.invalid", err))?;
        crate::automation::AutomationRule {
            id,
            name: draft.name,
            icon: draft.icon,
            color: draft.color,
            enabled: draft.enabled,
            sort_order: 0,
            definition: draft.definition,
            created_at: String::new(),
            updated_at: String::new(),
        }
    } else {
        state
            .content
            .db_read_call(move |db| db.get_automation(&id))
            .await
            .map_err(|err| api_domain_error(err, "automation.load_failed"))?
            .ok_or_else(|| {
                api_error(
                    StatusCode::NOT_FOUND,
                    "automation.not_found",
                    "Automation not found",
                )
            })?
    };

    let base = live_context(
        &state,
        input.trigger_type.unwrap_or(rule.definition.trigger.trigger_type),
        input.previous_world_name.clone(),
    );
    let ctx = AutomationContext {
        trigger_type: input
            .trigger_type
            .unwrap_or(rule.definition.trigger.trigger_type),
        world_name: input.world_name.or(base.world_name),
        previous_world_name: input.previous_world_name.or(base.previous_world_name),
        muted: input.muted.or(base.muted),
        member_count: input.member_count.unwrap_or(base.member_count),
        capture_running: input.capture_running.unwrap_or(base.capture_running),
        osc_enabled: input.osc_enabled.unwrap_or(base.osc_enabled),
        active_preset_id: input.active_preset_id.or(base.active_preset_id),
        current_hour: input.current_hour.unwrap_or(base.current_hour),
    };
    let (record, _) = execute_rule(&state, &rule, ctx, true, None, 0).await;
    Ok(Json(json!({ "run": record })))
}

pub(super) async fn undo(State(state): State<CaptureContext>) -> ApiResult<Json<Value>> {
    let undone = undo_last(&state).await.map_err(map_app_op_error)?;
    Ok(Json(json!({
        "undone": undone.is_some(),
        "automation_name": undone,
    })))
}

pub(super) async fn runs(
    State(state): State<CaptureContext>,
    Path(id): Path<String>,
    Query(query): Query<RunsQuery>,
) -> ApiResult<Json<Value>> {
    let limit = query.limit.clamp(1, 50);
    let runs = state
        .content
        .db_read_call(move |db| db.list_automation_runs(&id, limit))
        .await
        .map_err(|err| api_domain_error(err, "automation.runs_failed"))?;
    Ok(Json(json!({ "runs": runs })))
}
