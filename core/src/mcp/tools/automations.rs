use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::automation::{
    AutomationContext, AutomationInput, AutomationRule, TriggerType, build_automation_catalog,
    execute_rule, live_context, normalize_automation_input,
};
use crate::config::FeatureKey;
use crate::db::db_call;
use crate::runtime::{AppState, CaptureContext};

use super::super::settings_patch::McpToolError;
use super::{PermissionGroup, ToolSpec, empty_schema, parse_args};

pub(super) const SPECS: &[ToolSpec] = &[
    ToolSpec {
        name: "vrcs_get_automation_catalog",
        group: PermissionGroup::Read,
        feature: Some(FeatureKey::Automation),
        description: "Get the complete VRCS Automation authoring schema: triggers, condition fields, operators, action block types, limits, live context, and the user's actual language preset IDs and glossary source IDs. Always call this before generating or editing an automation.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: empty_schema,
    },
    ToolSpec {
        name: "vrcs_list_automations",
        group: PermissionGroup::Read,
        feature: Some(FeatureKey::Automation),
        description: "List all saved VRCS automations along with global pause state, undo availability, and current live automation context.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: empty_schema,
    },
    ToolSpec {
        name: "vrcs_get_automation_runs",
        group: PermissionGroup::Read,
        feature: Some(FeatureKey::Automation),
        description: "Read recent execution logs and block traces for a specific VRCS automation ID.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "minLength": 1 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_test_automation",
        group: PermissionGroup::Read,
        feature: Some(FeatureKey::Automation),
        description: "Dry-run simulate an existing automation (by id) or an unsaved draft automation against custom simulated context fields without mutating runtime state. Returns block-by-block evaluation traces.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "minLength": 1, "description": "Existing automation ID to test (omit if providing `draft`)." },
                    "draft": { "type": "object", "description": "Unsaved AutomationInput object (`name`, `icon`, `color`, `enabled`, `definition`) to validate and dry-run before creating/updating." },
                    "trigger_type": { "type": "string", "enum": ["condition.matched", "vrchat.world_entered", "vrchat.world_left", "vrchat.mute_changed", "manual"] },
                    "all_flows": { "type": "boolean", "description": "Evaluate all flows in the automation regardless of trigger_type (defaults to true when trigger_type is omitted)." },
                    "world_name": { "type": "string" },
                    "previous_world_name": { "type": "string" },
                    "world_region": { "type": "string" },
                    "instance_access": { "type": "string", "enum": ["public", "friends_plus", "friends", "invite_plus", "invite", "group"] },
                    "member_names": { "type": "array", "items": { "type": "string" } },
                    "muted": { "type": "boolean" },
                    "member_count": { "type": "integer", "minimum": 0 },
                    "active_member_count": { "type": "integer", "minimum": 0 },
                    "world_duration_seconds": { "type": "integer", "minimum": 0 },
                    "vrchat_running": { "type": "boolean" },
                    "capture_running": { "type": "boolean" },
                    "osc_enabled": { "type": "boolean" },
                    "unitext_enabled": { "type": "boolean" },
                    "vr_overlay_headset_visible": { "type": "boolean" },
                    "vr_overlay_wrist_visible": { "type": "boolean" },
                    "active_preset_id": { "type": "string" },
                    "language_session_kind": { "type": "string", "enum": ["global", "preset", "override"] },
                    "translation_mode": { "type": "string", "enum": ["automatic", "manual", "disabled"] },
                    "last_detected_language": { "type": "string" },
                    "current_hour": { "type": "integer", "minimum": 0, "maximum": 23 },
                    "day_of_week": { "type": "string", "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_create_automation",
        group: PermissionGroup::AutomationWrite,
        feature: Some(FeatureKey::Automation),
        description: "Create a new VRCS runtime automation rule. Missing flow/block IDs and canvas coordinates are automatically generated and arranged. Call `vrcs_get_automation_catalog` and dry-run with `vrcs_test_automation` first.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: automation_input_schema,
    },
    ToolSpec {
        name: "vrcs_update_automation",
        group: PermissionGroup::AutomationWrite,
        feature: Some(FeatureKey::Automation),
        description: "Replace an existing VRCS automation rule by ID. Missing flow/block IDs and canvas coordinates are automatically filled.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["id", "name", "definition"],
                "properties": {
                    "id": { "type": "string", "minLength": 1 },
                    "name": { "type": "string", "minLength": 1, "maxLength": 80 },
                    "icon": { "type": "string", "enum": ["workflow", "globe", "languages", "mic", "zap", "layers", "bell"], "default": "workflow" },
                    "color": { "type": "string", "enum": ["blue", "teal", "green", "amber", "purple", "rose"], "default": "blue" },
                    "enabled": { "type": "boolean", "default": true },
                    "definition": { "type": "object", "description": "AutomationDefinition with `flows` (recommended) or legacy `trigger` + `blocks`. See `vrcs_get_automation_catalog`." }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_set_automation_enabled",
        group: PermissionGroup::AutomationWrite,
        feature: Some(FeatureKey::Automation),
        description: "Enable or disable an existing VRCS automation rule by ID.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["id", "enabled"],
                "properties": {
                    "id": { "type": "string", "minLength": 1 },
                    "enabled": { "type": "boolean" }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_delete_automation",
        group: PermissionGroup::AutomationWrite,
        feature: Some(FeatureKey::Automation),
        description: "Permanently delete a VRCS automation rule by ID.",
        read_only: false,
        destructive: true,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "minLength": 1 }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_run_automation",
        group: PermissionGroup::RuntimeControl,
        feature: Some(FeatureKey::Automation),
        description: "Immediately execute an existing VRCS automation rule against the current runtime session state (never modifies persisted settings.json).",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "minLength": 1 }
                },
                "additionalProperties": false
            })
        },
    },
];

fn automation_input_schema() -> Value {
    json!({
        "type": "object",
        "required": ["name", "definition"],
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 80 },
            "icon": { "type": "string", "enum": ["workflow", "globe", "languages", "mic", "zap", "layers", "bell"], "default": "workflow" },
            "color": { "type": "string", "enum": ["blue", "teal", "green", "amber", "purple", "rose"], "default": "blue" },
            "enabled": { "type": "boolean", "default": true },
            "definition": {
                "type": "object",
                "description": "AutomationDefinition containing `flows` (array of independent trigger flows) or legacy `trigger` + `blocks`. Missing flow/block IDs and coordinates are auto-generated. Call `vrcs_get_automation_catalog` for the exact block and condition schemas."
            }
        },
        "additionalProperties": false
    })
}

pub(super) fn handles(name: &str) -> bool {
    SPECS.iter().any(|spec| spec.name == name)
}

pub(crate) async fn list_automations_payload(state: &Arc<AppState>) -> Result<Value, McpToolError> {
    let cap_ctx = CaptureContext::from_app(state);
    let rules = state
        .content
        .db_read_call(|db| db.list_automations())
        .await
        .map_err(|error| McpToolError::new("automation.list_failed", error.to_string()))?;
    let context = live_context(&cap_ctx, TriggerType::Manual, None);
    let paused = state.integrations.automation.is_paused();
    let undo = state.integrations.automation.undo_info();
    Ok(json!({
        "automations": rules,
        "paused": paused,
        "undo": undo,
        "context": context,
    }))
}

pub(crate) fn automation_catalog_payload(state: &Arc<AppState>) -> Value {
    let cap_ctx = CaptureContext::from_app(state);
    let context = live_context(&cap_ctx, TriggerType::Manual, None);
    let cfg = state.config.config.read().expect("config lock").clone();
    build_automation_catalog(&cfg, &context)
}

fn normalize_automation_input_value(raw: Value) -> Result<AutomationInput, McpToolError> {
    normalize_automation_input(raw).map_err(|err| McpToolError::new("automation.invalid", err))
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TestArgs {
    id: Option<String>,
    draft: Option<Value>,
    trigger_type: Option<TriggerType>,
    all_flows: Option<bool>,
    world_name: Option<String>,
    previous_world_name: Option<String>,
    world_region: Option<String>,
    instance_access: Option<String>,
    member_names: Option<Vec<String>>,
    muted: Option<bool>,
    member_count: Option<usize>,
    active_member_count: Option<usize>,
    world_duration_seconds: Option<u64>,
    vrchat_running: Option<bool>,
    capture_running: Option<bool>,
    osc_enabled: Option<bool>,
    unitext_enabled: Option<bool>,
    vr_overlay_headset_visible: Option<bool>,
    vr_overlay_wrist_visible: Option<bool>,
    active_preset_id: Option<String>,
    language_session_kind: Option<String>,
    translation_mode: Option<String>,
    last_detected_language: Option<String>,
    current_hour: Option<u32>,
    day_of_week: Option<String>,
}

pub(super) async fn call(
    state: &Arc<AppState>,
    name: &str,
    args: Value,
) -> Result<Value, McpToolError> {
    match name {
        "vrcs_get_automation_catalog" => Ok(automation_catalog_payload(state)),
        "vrcs_list_automations" => list_automations_payload(state).await,
        "vrcs_get_automation_runs" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
                limit: Option<usize>,
            }
            let input: Args = parse_args(args)?;
            let id = input.id.trim().to_owned();
            if id.is_empty() {
                return Err(McpToolError::new(
                    "mcp.invalid_arguments",
                    "id cannot be empty",
                ));
            }
            let limit = input.limit.unwrap_or(20).clamp(1, 50);
            let runs = state
                .content
                .db_read_call(move |db| db.list_automation_runs(&id, limit))
                .await
                .map_err(|error| McpToolError::new("automation.runs_failed", error.to_string()))?;
            Ok(json!({ "runs": runs }))
        }
        "vrcs_test_automation" => {
            let input: TestArgs = parse_args(args)?;
            let cap_ctx = CaptureContext::from_app(state);
            let rule = if let Some(draft_val) = input.draft {
                let draft = normalize_automation_input_value(draft_val)?;
                AutomationRule {
                    id: input.id.unwrap_or_else(|| "draft".into()),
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
                let id = input
                    .id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        McpToolError::new(
                            "mcp.invalid_arguments",
                            "Provide either `id` or `draft` to test an automation",
                        )
                    })?
                    .to_owned();
                state
                    .content
                    .db_read_call(move |db| db.get_automation(&id))
                    .await
                    .map_err(|error| {
                        McpToolError::new("automation.load_failed", error.to_string())
                    })?
                    .ok_or_else(|| {
                        McpToolError::new("automation.not_found", "Automation not found")
                    })?
            };

            let match_all_flows = input.all_flows.unwrap_or(input.trigger_type.is_none());
            let effective_trigger = input
                .trigger_type
                .unwrap_or_else(|| rule.definition.primary_trigger_type());
            let base = live_context(
                &cap_ctx,
                effective_trigger,
                input.previous_world_name.clone(),
            );
            let ctx = AutomationContext {
                trigger_type: effective_trigger,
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
            let (record, _) =
                execute_rule(&cap_ctx, &rule, ctx, true, match_all_flows, None, 0).await;
            Ok(json!({ "run": record }))
        }
        "vrcs_create_automation" => {
            let input = normalize_automation_input_value(args)?;
            let created = db_call(Arc::clone(&state.content.db), move |db| {
                db.create_automation(input)
            })
            .await
            .map_err(|error| McpToolError::new("automation.create_failed", error.to_string()))?;
            Ok(json!({ "automation": created }))
        }
        "vrcs_update_automation" => {
            let mut obj: Map<String, Value> = parse_args(args)?;
            let id = obj
                .remove("id")
                .and_then(|v| v.as_str().map(str::trim).map(str::to_owned))
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    McpToolError::new(
                        "mcp.invalid_arguments",
                        "id is required and cannot be empty",
                    )
                })?;
            let input = normalize_automation_input_value(Value::Object(obj))?;
            let updated = db_call(Arc::clone(&state.content.db), move |db| {
                db.update_automation(&id, input)
            })
            .await
            .map_err(|error| McpToolError::new("automation.update_failed", error.to_string()))?
            .ok_or_else(|| McpToolError::new("automation.not_found", "Automation not found"))?;
            Ok(json!({ "automation": updated }))
        }
        "vrcs_set_automation_enabled" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
                enabled: bool,
            }
            let input: Args = parse_args(args)?;
            let id = input.id.trim().to_owned();
            if id.is_empty() {
                return Err(McpToolError::new(
                    "mcp.invalid_arguments",
                    "id cannot be empty",
                ));
            }
            let enabled = input.enabled;
            let changed = db_call(Arc::clone(&state.content.db), move |db| {
                db.set_automation_enabled(&id, enabled)
            })
            .await
            .map_err(|error| McpToolError::new("automation.update_failed", error.to_string()))?;
            if !changed {
                return Err(McpToolError::new(
                    "automation.not_found",
                    "Automation not found",
                ));
            }
            Ok(json!({ "ok": true, "enabled": enabled }))
        }
        "vrcs_delete_automation" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
            }
            let input: Args = parse_args(args)?;
            let id = input.id.trim().to_owned();
            if id.is_empty() {
                return Err(McpToolError::new(
                    "mcp.invalid_arguments",
                    "id cannot be empty",
                ));
            }
            let deleted = db_call(Arc::clone(&state.content.db), move |db| {
                db.delete_automation(&id)
            })
            .await
            .map_err(|error| McpToolError::new("automation.delete_failed", error.to_string()))?;
            if !deleted {
                return Err(McpToolError::new(
                    "automation.not_found",
                    "Automation not found",
                ));
            }
            Ok(json!({ "ok": true }))
        }
        "vrcs_run_automation" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                id: String,
            }
            let input: Args = parse_args(args)?;
            let id = input.id.trim().to_owned();
            if id.is_empty() {
                return Err(McpToolError::new(
                    "mcp.invalid_arguments",
                    "id cannot be empty",
                ));
            }
            let rule = state
                .content
                .db_read_call(move |db| db.get_automation(&id))
                .await
                .map_err(|error| McpToolError::new("automation.load_failed", error.to_string()))?
                .ok_or_else(|| McpToolError::new("automation.not_found", "Automation not found"))?;
            let cap_ctx = CaptureContext::from_app(state);
            let ctx = live_context(&cap_ctx, TriggerType::Manual, None);
            let (record, _) = execute_rule(&cap_ctx, &rule, ctx, false, false, None, 0).await;
            let undo = state.integrations.automation.undo_info();
            Ok(json!({ "run": record, "undo": undo }))
        }
        _ => Err(McpToolError::new(
            "mcp.tool_not_found",
            format!("Unknown tool: {name}"),
        )),
    }
}
