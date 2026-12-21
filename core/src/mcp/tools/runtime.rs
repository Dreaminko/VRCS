use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_ops::capture::{CaptureStartOutcome, start_capture, stop_capture};
use crate::app_ops::conversations::archive_active_conversation;
use crate::language_session::CaptureStartInput;
use crate::runtime::{AppState, CaptureContext, ServiceContext};

use super::super::settings_patch::{McpToolError, update_settings_with_patch};
use super::{PermissionGroup, ToolSpec, empty_schema, parse_args};

pub(super) const SPECS: &[ToolSpec] = &[
    ToolSpec {
        name: "vrcs_set_capture",
        group: PermissionGroup::RuntimeControl,
        feature: None,
        description: "Start or stop standard audio transcription capture (never starts privileged network capture).",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["start", "stop"] }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_new_conversation",
        group: PermissionGroup::RuntimeControl,
        feature: None,
        description: "Archive the current conversation and start a new active conversation.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: empty_schema,
    },
    ToolSpec {
        name: "vrcs_list_language_presets",
        group: PermissionGroup::RuntimeControl,
        feature: None,
        description: "List saved VRCS language presets.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: empty_schema,
    },
    ToolSpec {
        name: "vrcs_apply_language_preset",
        group: PermissionGroup::RuntimeControl,
        feature: None,
        description: "Apply a saved VRCS language preset to the global recognition and translation settings.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["preset_id"],
                "properties": {
                    "preset_id": { "type": "string", "minLength": 1 }
                },
                "additionalProperties": false
            })
        },
    },
];

pub(super) fn handles(name: &str) -> bool {
    SPECS.iter().any(|spec| spec.name == name)
}

pub(super) async fn call(
    state: &Arc<AppState>,
    name: &str,
    args: Value,
) -> Result<Value, McpToolError> {
    match name {
        "vrcs_set_capture" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                action: String,
            }
            let input: Args = parse_args(args)?;
            let cap_ctx = CaptureContext::from_app(state);
            match input.action.as_str() {
                "start" => {
                    let CaptureStartOutcome {
                        device,
                        microphone_device,
                    } = start_capture(&cap_ctx, CaptureStartInput::default())
                        .await
                        .map_err(|error| McpToolError::new(error.code, error.detail))?;
                    Ok(json!({
                        "running": true,
                        "device": device,
                        "microphone_device": microphone_device,
                    }))
                }
                "stop" => {
                    stop_capture(&cap_ctx).await;
                    Ok(json!({ "running": false }))
                }
                _ => Err(McpToolError::new(
                    "mcp.invalid_arguments",
                    "action must be 'start' or 'stop'",
                )),
            }
        }
        "vrcs_new_conversation" => {
            let svc_ctx = ServiceContext::from_app(state);
            let catalog = archive_active_conversation(svc_ctx)
                .await
                .map_err(|error| {
                    McpToolError::new("conversations.create_failed", error.to_string())
                })?;
            Ok(json!({
                "active_id": catalog.conversations.iter().find(|c| c.active).map(|c| c.id.as_str()),
                "count": catalog.conversations.len(),
            }))
        }
        "vrcs_list_language_presets" => {
            let presets = state
                .config
                .config
                .read()
                .expect("config lock")
                .language_presets
                .clone();
            Ok(json!({ "presets": presets }))
        }
        "vrcs_apply_language_preset" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                preset_id: String,
            }
            let input: Args = parse_args(args)?;
            let preset = {
                let cfg = state.config.config.read().expect("config lock");
                cfg.language_presets
                    .iter()
                    .find(|p| p.id == input.preset_id)
                    .cloned()
                    .ok_or_else(|| {
                        McpToolError::new(
                            "mcp.preset_not_found",
                            format!("Language preset '{}' was not found", input.preset_id),
                        )
                    })?
            };
            let patch = json!({
                "asr": {
                    "speaker_languages": preset.speaker_recognition_languages,
                    "microphone_languages": preset.microphone_recognition_languages,
                },
                "translation": {
                    "mode": preset.translation_mode,
                    "speaker_targets": preset.speaker_targets,
                    "microphone_targets": preset.microphone_targets,
                },
                "osc": {
                    "translation_strategy": preset.osc_translation_strategy,
                }
            });
            let result = update_settings_with_patch(state, patch, None, false).await?;
            Ok(json!({
                "applied_preset_id": preset.id,
                "applied_preset_name": preset.name,
                "revision": result["revision"],
            }))
        }
        _ => Err(McpToolError::new(
            "mcp.tool_not_found",
            format!("Unknown tool: {name}"),
        )),
    }
}
