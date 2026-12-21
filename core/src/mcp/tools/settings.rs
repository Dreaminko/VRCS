use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::runtime::AppState;

use super::super::settings_patch::{
    McpToolError, get_settings_catalog_payload, get_settings_payload, update_settings_with_patch,
};
use super::{PermissionGroup, ToolSpec, empty_schema, parse_args};

pub(super) const SPECS: &[ToolSpec] = &[
    ToolSpec {
        name: "vrcs_get_settings",
        group: PermissionGroup::Read,
        feature: None,
        description: "Read sanitized VRCS configuration and optimistic concurrency revision token.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "sections": { "type": "array", "items": { "type": "string" } }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_get_settings_catalog",
        group: PermissionGroup::Read,
        feature: None,
        description: "List available audio devices, configured API profile summaries, installed local models, GPUs, language presets, and valid setting enums.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: empty_schema,
    },
    ToolSpec {
        name: "vrcs_update_settings",
        group: PermissionGroup::SettingsDryRunOrWrite,
        feature: None,
        description: "Preview (dry_run=true) or apply (dry_run=false) an RFC 7396 JSON Merge Patch to VRCS settings. Protected network, credential, storage path, and privileged capture fields are rejected.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["patch"],
                "properties": {
                    "patch": { "type": "object" },
                    "expected_revision": { "type": "string" },
                    "dry_run": { "type": "boolean", "default": false }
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
        "vrcs_get_settings" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                sections: Option<Vec<String>>,
            }
            let input: Args = parse_args(args)?;
            get_settings_payload(state, input.sections.as_deref())
        }
        "vrcs_get_settings_catalog" => get_settings_catalog_payload(state).await,
        "vrcs_update_settings" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                patch: Value,
                expected_revision: Option<String>,
                #[serde(default)]
                dry_run: bool,
            }
            let input: Args = parse_args(args)?;
            update_settings_with_patch(state, input.patch, input.expected_revision, input.dry_run)
                .await
        }
        _ => Err(McpToolError::new(
            "mcp.tool_not_found",
            format!("Unknown tool: {name}"),
        )),
    }
}
