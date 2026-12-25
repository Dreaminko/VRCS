use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::automation::ai::{AutomationAiChatRequest, chat as run_ai_chat};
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
    pub world_region: Option<String>,
    pub instance_access: Option<String>,
    pub member_names: Option<Vec<String>>,
    pub muted: Option<bool>,
    pub member_count: Option<usize>,
    pub active_member_count: Option<usize>,
    pub world_duration_seconds: Option<u64>,
    pub vrchat_running: Option<bool>,
    pub capture_running: Option<bool>,
    pub osc_enabled: Option<bool>,
    pub unitext_enabled: Option<bool>,
    pub vr_overlay_headset_visible: Option<bool>,
    pub vr_overlay_wrist_visible: Option<bool>,
    pub active_preset_id: Option<String>,
    pub language_session_kind: Option<String>,
    pub translation_mode: Option<String>,
    pub last_detected_language: Option<String>,
    pub current_hour: Option<u32>,
    pub day_of_week: Option<String>,
    pub all_flows: Option<bool>,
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
    let (record, _) = execute_rule(&state, &rule, ctx, false, false, None, 0).await;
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

    let match_all_flows = input.all_flows.unwrap_or(input.trigger_type.is_none());
    let base = live_context(
        &state,
        input
            .trigger_type
            .unwrap_or_else(|| rule.definition.primary_trigger_type()),
        input.previous_world_name.clone(),
    );
    let ctx = AutomationContext {
        trigger_type: input
            .trigger_type
            .unwrap_or_else(|| rule.definition.primary_trigger_type()),
        world_name: input.world_name.or(base.world_name),
        previous_world_name: input.previous_world_name.or(base.previous_world_name),
        world_region: input.world_region.or(base.world_region),
        instance_access: input.instance_access.or(base.instance_access),
        member_names: input.member_names.unwrap_or(base.member_names),
        muted: input.muted.or(base.muted),
        member_count: input.member_count.unwrap_or(base.member_count),
        active_member_count: input
            .active_member_count
            .unwrap_or(base.active_member_count),
        world_duration_seconds: input
            .world_duration_seconds
            .unwrap_or(base.world_duration_seconds),
        vrchat_running: input.vrchat_running.unwrap_or(base.vrchat_running),
        capture_running: input.capture_running.unwrap_or(base.capture_running),
        osc_enabled: input.osc_enabled.unwrap_or(base.osc_enabled),
        unitext_enabled: input.unitext_enabled.unwrap_or(base.unitext_enabled),
        vr_overlay_headset_visible: input
            .vr_overlay_headset_visible
            .unwrap_or(base.vr_overlay_headset_visible),
        vr_overlay_wrist_visible: input
            .vr_overlay_wrist_visible
            .unwrap_or(base.vr_overlay_wrist_visible),
        active_preset_id: input.active_preset_id.or(base.active_preset_id),
        language_session_kind: input
            .language_session_kind
            .unwrap_or(base.language_session_kind),
        translation_mode: input.translation_mode.unwrap_or(base.translation_mode),
        last_detected_language: input
            .last_detected_language
            .or(base.last_detected_language),
        current_hour: input.current_hour.unwrap_or(base.current_hour),
        day_of_week: input.day_of_week.unwrap_or(base.day_of_week),
    };
    let (record, _) = execute_rule(&state, &rule, ctx, true, match_all_flows, None, 0).await;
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

pub(super) async fn ai_chat(
    State(state): State<CaptureContext>,
    Json(input): Json<AutomationAiChatRequest>,
) -> ApiResult<Json<Value>> {
    let response = run_ai_chat(&state, input).await.map_err(|err| {
        let status = if err.not_configured {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::BAD_GATEWAY
        };
        api_error(status, err.code, err.detail)
    })?;
    Ok(Json(json!(response)))
}
