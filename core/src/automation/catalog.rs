use serde_json::{Value, json};

use crate::config::{AppConfig, GlossarySource};

use super::types::{
    AUTOMATION_FORMAT_VERSION, AutomationContext, AutomationInput, MAX_BLOCKS, MAX_COOLDOWN_MS,
    MAX_FLOWS, MAX_NESTING_DEPTH, MAX_REGEX_LEN, MAX_WAIT_SECONDS, validate_input,
};

pub(crate) fn build_automation_catalog(config: &AppConfig, context: &AutomationContext) -> Value {
    let presets: Vec<Value> = config
        .language_presets
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "translation_mode": p.translation_mode,
                "speaker_targets": p.speaker_targets,
                "microphone_targets": p.microphone_targets,
            })
        })
        .collect();
    let glossaries: Vec<Value> = config
        .glossary
        .sources
        .iter()
        .map(|s| match s {
            GlossarySource::Local { id, name, enabled } => json!({
                "id": id,
                "kind": "local",
                "name": name,
                "enabled": enabled,
            }),
            GlossarySource::Subscription {
                id,
                url,
                display_name,
                enabled,
            } => json!({
                "id": id,
                "kind": "subscription",
                "name": display_name.as_deref().unwrap_or(url.as_str()),
                "enabled": enabled,
            }),
        })
        .collect();

    json!({
        "format_version": AUTOMATION_FORMAT_VERSION,
        "runtime_scope_note": "Automations only mutate the runtime session layer and never overwrite persisted settings.json.",
        "limits": {
            "max_name_chars": 80,
            "max_flows": MAX_FLOWS,
            "max_blocks": MAX_BLOCKS,
            "max_nesting_depth": MAX_NESTING_DEPTH,
            "max_regex_len": MAX_REGEX_LEN,
            "max_cooldown_ms": MAX_COOLDOWN_MS,
            "max_wait_seconds": MAX_WAIT_SECONDS,
        },
        "icons": ["workflow", "globe", "languages", "mic", "zap", "layers", "bell"],
        "colors": ["blue", "teal", "green", "amber", "purple", "rose"],
        "triggers": [
            {
                "type": "condition.matched",
                "description": "Edge-triggered (false -> true) whenever the flow's trigger.conditions transition to matched."
            },
            {
                "type": "vrchat.world_entered",
                "description": "Fires when VRChat enters a world (optional trigger.conditions act as an inline guard)."
            },
            {
                "type": "vrchat.world_left",
                "description": "Fires when VRChat leaves a world."
            },
            {
                "type": "vrchat.mute_changed",
                "description": "Fires when VRChat mute sync state changes."
            },
            {
                "type": "manual",
                "description": "Runs only when triggered manually."
            }
        ],
        "combinators": ["all", "any"],
        "condition_fields": [
            { "field": "world_name", "kind": "text", "operators": ["contains", "not_contains", "contains_any", "not_contains_any", "equals", "not_equals", "starts_with", "ends_with", "matches_regex", "is_empty", "is_not_empty"] },
            { "field": "previous_world_name", "kind": "text", "operators": ["contains", "not_contains", "contains_any", "not_contains_any", "equals", "not_equals", "starts_with", "ends_with", "matches_regex", "is_empty", "is_not_empty"] },
            { "field": "world_region", "kind": "enum", "values": ["us", "use", "eu", "jp"], "operators": ["equals", "not_equals", "in_list", "not_in_list", "is_empty", "is_not_empty"] },
            { "field": "instance_access", "kind": "enum", "values": ["public", "friends_plus", "friends", "invite_plus", "invite", "group"], "operators": ["equals", "not_equals", "in_list", "not_in_list", "is_empty", "is_not_empty"] },
            { "field": "member_names", "kind": "list", "operators": ["contains", "not_contains", "contains_any", "not_contains_any", "is_empty", "is_not_empty"] },
            { "field": "member_count", "kind": "number", "min": 0, "max": 200, "operators": ["equals", "not_equals", "gt", "gte", "lt", "lte", "between"] },
            { "field": "active_member_count", "kind": "number", "min": 0, "max": 200, "operators": ["equals", "not_equals", "gt", "gte", "lt", "lte", "between"] },
            { "field": "world_duration_seconds", "kind": "number", "min": 0, "max": 86400, "operators": ["equals", "not_equals", "gt", "gte", "lt", "lte", "between"] },
            { "field": "muted", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "vrchat_running", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "capture_running", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "osc_enabled", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "unitext_enabled", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "vr_overlay_headset_visible", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "vr_overlay_wrist_visible", "kind": "bool", "operators": ["is_true", "is_false"] },
            { "field": "active_preset_id", "kind": "preset_id", "operators": ["equals", "not_equals", "in_list", "not_in_list", "is_empty", "is_not_empty"] },
            { "field": "language_session_kind", "kind": "enum", "values": ["global", "preset", "override"], "operators": ["equals", "not_equals", "in_list", "not_in_list"] },
            { "field": "translation_mode", "kind": "enum", "values": ["automatic", "manual", "disabled"], "operators": ["equals", "not_equals", "in_list", "not_in_list"] },
            { "field": "last_detected_language", "kind": "language_code", "operators": ["equals", "not_equals", "in_list", "not_in_list", "is_empty", "is_not_empty"] },
            { "field": "current_hour", "kind": "number", "min": 0, "max": 23, "notes": "`between` accepts `[start, end]` and supports overnight wrap such as `[22, 6]`.", "operators": ["equals", "not_equals", "gt", "gte", "lt", "lte", "between"] },
            { "field": "day_of_week", "kind": "enum", "values": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"], "operators": ["equals", "not_equals", "in_list", "not_in_list"] }
        ],
        "block_types": [
            { "type": "if_else", "fields": { "combinator": "all|any", "conditions": "Condition[]", "then_blocks": "Block[]", "else_blocks": "Block[]" } },
            { "type": "wait", "fields": { "seconds": "number (0..60)" } },
            { "type": "stop", "fields": { "stop_matching": "boolean (optional)" } },
            { "type": "apply_language_preset", "fields": { "preset_id": "string (from user_resources.language_presets)" } },
            { "type": "set_language_override", "fields": { "speaker_recognition_languages": "string[]|null", "microphone_recognition_languages": "string[]|null", "translation_mode": "automatic|manual|disabled|null", "speaker_target_language": "string|null", "microphone_target_language": "string|null", "osc_translation_strategy": "preferred_only|all_languages|round_robin|null" } },
            { "type": "reset_language_global", "fields": {} },
            { "type": "set_glossary_source_enabled", "fields": { "source_id": "string (from user_resources.glossary_sources)", "enabled": "boolean" } },
            { "type": "set_osc_enabled", "fields": { "enabled": "boolean" } },
            { "type": "send_chatbox", "fields": { "text": "string (max 280 chars; supports {{world_name}}, {{member_count}}, {{time}})" } },
            { "type": "send_osc_parameter", "fields": { "parameter": "string (starts with /avatar/parameters/)", "value_type": "bool|int|float", "value": "string" } },
            { "type": "set_unitext", "fields": { "action": "enable|disable|clear" } },
            { "type": "set_vr_overlay_visible", "fields": { "target": "headset|wrist|both", "visible": "boolean" } },
            { "type": "set_capture_running", "fields": { "running": "boolean" } },
            { "type": "create_conversation", "fields": { "title_template": "string (supports {{world_name}}, {{time}})" } },
            { "type": "notify", "fields": { "title": "string (optional, max 120 chars; used for system notifications; supports {{world_name}}, {{time}})", "message": "string (max 280 chars; supports {{world_name}}, {{member_count}}, {{time}})", "tone": "info|success|warning", "channel": "in_app|system|both (defaults to in_app)" } }
        ],
        "definition_options": {
            "notify_on_success": "boolean (optional; when true, pops up a system-level notification whenever this automation runs successfully)"
        },
        "user_resources": {
            "language_presets": presets,
            "glossary_sources": glossaries,
        },
        "live_context": context,
        "example_input": {
            "name": "JP World Auto Switch",
            "icon": "languages",
            "color": "blue",
            "enabled": true,
            "definition": {
                "format_version": 1,
                "flows": [
                    {
                        "trigger": {
                            "type": "vrchat.world_entered",
                            "cooldown_ms": 1500,
                            "combinator": "any",
                            "conditions": [
                                { "field": "world_region", "operator": "equals", "value": "jp" },
                                { "field": "world_name", "operator": "contains_any", "value": ["JP", "Japan", "雑談"] }
                            ]
                        },
                        "blocks": [
                            { "type": "set_language_override", "translation_mode": "automatic", "speaker_target_language": "zh-CN", "microphone_target_language": "ja" },
                            { "type": "notify", "title": "JP Session", "message": "Switched to JP session in {{world_name}}", "tone": "info", "channel": "both" }
                        ]
                    },
                    {
                        "trigger": { "type": "vrchat.world_left", "cooldown_ms": 1000 },
                        "blocks": [{ "type": "reset_language_global" }]
                    }
                ]
            }
        }
    })
}

fn short_id(prefix: &str) -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &raw[..10])
}

fn normalize_blocks(blocks: &mut [Value]) {
    for block in blocks {
        let Some(obj) = block.as_object_mut() else {
            continue;
        };
        let needs_id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_none_or(str::is_empty);
        if needs_id {
            obj.insert("id".into(), Value::String(short_id("blk")));
        }
        if let Some(then_blocks) = obj.get_mut("then_blocks").and_then(Value::as_array_mut) {
            normalize_blocks(then_blocks);
        }
        if let Some(else_blocks) = obj.get_mut("else_blocks").and_then(Value::as_array_mut) {
            normalize_blocks(else_blocks);
        }
    }
}

fn default_trigger_value() -> Value {
    json!({
        "type": "condition.matched",
        "cooldown_ms": 1500,
        "stop_propagation_on_match": false,
        "combinator": "all",
        "conditions": []
    })
}

pub(crate) fn normalize_automation_input(mut raw: Value) -> Result<AutomationInput, String> {
    if let Some(def) = raw.get_mut("definition").and_then(Value::as_object_mut) {
        if !def.contains_key("format_version") {
            def.insert("format_version".into(), json!(AUTOMATION_FORMAT_VERSION));
        }
        if let Some(flows) = def.get_mut("flows").and_then(Value::as_array_mut) {
            let all_origin = flows.iter().all(|flow| {
                let x = flow.get("x").and_then(Value::as_f64).unwrap_or(0.0);
                let y = flow.get("y").and_then(Value::as_f64).unwrap_or(0.0);
                x == 0.0 && y == 0.0
            });
            for (idx, flow) in flows.iter_mut().enumerate() {
                let Some(fobj) = flow.as_object_mut() else {
                    continue;
                };
                let needs_id = fobj
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .is_none_or(str::is_empty);
                if needs_id {
                    fobj.insert("id".into(), Value::String(short_id("flow")));
                }
                if all_origin {
                    let col = (idx % 3) as f64;
                    let row = (idx / 3) as f64;
                    fobj.insert("x".into(), json!(40.0 + col * 468.0));
                    fobj.insert("y".into(), json!(40.0 + row * 320.0));
                }
                if let Some(blocks) = fobj.get_mut("blocks").and_then(Value::as_array_mut) {
                    normalize_blocks(blocks);
                }
            }
            let first_trigger = flows
                .first()
                .and_then(|f| f.get("trigger"))
                .cloned()
                .unwrap_or_else(default_trigger_value);
            let first_blocks = flows
                .first()
                .and_then(|f| f.get("blocks"))
                .cloned()
                .unwrap_or_else(|| json!([]));
            if !def.contains_key("trigger") {
                def.insert("trigger".into(), first_trigger);
            }
            if !def.contains_key("blocks") {
                def.insert("blocks".into(), first_blocks);
            }
        } else if let Some(blocks) = def.get_mut("blocks").and_then(Value::as_array_mut) {
            normalize_blocks(blocks);
        }
    }

    let input: AutomationInput = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    validate_input(&input)?;
    Ok(input)
}
