use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::automation::ai::{AutomationAiChatRequest, chat as run_ai_chat};
use crate::automation::{
    AutomationContextOverrides, AutomationInput, AutomationRule, TriggerType, dry_run_rule,
    execute_rule, list_automations_snapshot, live_context, undo_last, validate_input,
};
use crate::db::db_call;

use super::{
    ApiResult, CaptureContext, api_domain_error, api_error, map_app_op_error, map_text_ai_error,
};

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

pub(super) async fn list(State(state): State<CaptureContext>) -> ApiResult<Json<Value>> {
    let snapshot = list_automations_snapshot(&state)
        .await
        .map_err(|err| api_domain_error(err, "automation.list_failed"))?;
    Ok(Json(json!(snapshot)))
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
    input: Option<Json<Map<String, Value>>>,
) -> ApiResult<Json<Value>> {
    let mut obj = input.map(|Json(v)| v).unwrap_or_default();
    let draft = match obj.remove("draft") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            serde_json::from_value::<AutomationInput>(value).map_err(|err| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "automation.invalid",
                    err.to_string(),
                )
            })?,
        ),
    };
    let overrides: AutomationContextOverrides = serde_json::from_value(Value::Object(obj))
        .map_err(|err| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "automation.invalid",
                err.to_string(),
            )
        })?;
    let rule = if let Some(draft) = draft {
        validate_input(&draft).map_err(|err| {
            api_error(StatusCode::UNPROCESSABLE_ENTITY, "automation.invalid", err)
        })?;
        AutomationRule::from_draft(id, draft)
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

    let record = dry_run_rule(&state, &rule, overrides).await;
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
    let response = run_ai_chat(&state, input)
        .await
        .map_err(map_text_ai_error)?;
    Ok(Json(json!(response)))
}

#[cfg(test)]
mod tests {
    use reqwest::StatusCode;
    use serde_json::{Value, json};

    async fn start_test_server() -> (tempfile::TempDir, crate::CoreHandle, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let token = "automation-http-test-token".to_owned();
        let handle = crate::start(crate::CoreOptions {
            config_path: dir.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some(token.clone()),
            vad_model_path: Some(dir.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        handle
            .state
            .config
            .config
            .write()
            .expect("config lock")
            .features
            .automation = true;
        let base_url = format!("http://{}", handle.address);
        (dir, handle, base_url, token)
    }

    #[tokio::test]
    async fn http_test_rule_validates_draft_handles_empty_body_and_returns_dry_run_trace() {
        let (_dir, handle, base_url, token) = start_test_server().await;
        let client = reqwest::Client::new();

        // 1. Invalid draft fails validate_input with 422 automation.invalid.
        let invalid_draft = json!({
            "draft": {
                "name": "   ",
                "definition": {
                    "format_version": 1,
                    "trigger": { "type": "manual" },
                    "blocks": []
                }
            }
        });
        let resp = client
            .post(format!("{base_url}/api/automations/draft/test"))
            .bearer_auth(&token)
            .json(&invalid_draft)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["code"], "automation.invalid");

        // 2. Unknown override field is rejected with 422 automation.invalid.
        let resp = client
            .post(format!("{base_url}/api/automations/draft/test"))
            .bearer_auth(&token)
            .json(&json!({ "unknown_override": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["code"], "automation.invalid");

        // 3. Valid draft with context overrides returns dry-run trace.
        let draft = json!({
            "name": "JP World Notify",
            "icon": "languages",
            "color": "blue",
            "enabled": true,
            "definition": {
                "format_version": 1,
                "trigger": { "type": "vrchat.world_entered" },
                "blocks": [],
                "flows": [
                    {
                        "id": "flow_jp",
                        "trigger": {
                            "type": "vrchat.world_entered",
                            "combinator": "all",
                            "conditions": [
                                { "field": "world_region", "operator": "equals", "value": "jp" }
                            ]
                        },
                        "blocks": [
                            { "id": "b1", "type": "notify", "message": "Entered {{world_name}}", "tone": "info" }
                        ],
                        "x": 40.0,
                        "y": 40.0
                    }
                ]
            }
        });
        let resp = client
            .post(format!("{base_url}/api/automations/draft/test"))
            .bearer_auth(&token)
            .json(&json!({
                "draft": draft,
                "trigger_type": "vrchat.world_entered",
                "world_name": "JP Tutorial",
                "world_region": "jp"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let dry: Value = resp.json().await.unwrap();
        assert_eq!(dry["run"]["status"], "succeeded");
        assert_eq!(dry["run"]["dry_run"], true);
        let trace = dry["run"]["trace"].as_array().unwrap();
        assert_eq!(trace.len(), 2);
        assert_eq!(trace[0]["block_id"], "trigger:flow_jp");
        assert_eq!(trace[0]["status"], "matched");
        assert_eq!(trace[1]["block_id"], "b1");
        assert_eq!(trace[1]["status"], "executed");

        // 4. Create saved rule, verify list snapshot shape, and test with empty request body.
        let created_resp = client
            .post(format!("{base_url}/api/automations"))
            .bearer_auth(&token)
            .json(&draft)
            .send()
            .await
            .unwrap();
        assert_eq!(created_resp.status(), StatusCode::CREATED);
        let created: Value = created_resp.json().await.unwrap();
        let rule_id = created["automation"]["id"].as_str().unwrap().to_owned();

        let list_resp = client
            .get(format!("{base_url}/api/automations"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list_body: Value = list_resp.json().await.unwrap();
        assert_eq!(list_body["automations"].as_array().unwrap().len(), 1);
        assert_eq!(list_body["paused"], false);
        assert!(list_body["undo"].is_null());
        assert_eq!(list_body["context"]["trigger_type"], "manual");

        let empty_resp = client
            .post(format!("{base_url}/api/automations/{rule_id}/test"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(empty_resp.status(), StatusCode::OK);
        let empty_dry: Value = empty_resp.json().await.unwrap();
        assert_eq!(empty_dry["run"]["dry_run"], true);
        assert_eq!(empty_dry["run"]["automation_id"], rule_id);

        handle.shutdown().await.unwrap();
    }
}
