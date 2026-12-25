mod automations;
mod chatbox;
mod conversations;
mod learning;
mod runtime;
mod settings;
mod status;

use std::sync::{Arc, LazyLock};

use serde_json::{Value, json};

use crate::config::{AppConfig, FeatureConfig, FeatureKey, McpPermissionsConfig};
use crate::runtime::AppState;

use super::settings_patch::McpToolError;

pub(crate) use automations::{automation_catalog_payload, list_automations_payload};
pub(crate) use chatbox::{compose_and_preview_chatbox, send_chatbox_with_source};
pub(crate) use status::room_context_payload;

#[derive(Clone, Copy)]
pub(super) struct ToolSpec {
    pub(super) name: &'static str,
    pub(super) group: PermissionGroup,
    pub(super) feature: Option<FeatureKey>,
    pub(super) description: &'static str,
    pub(super) read_only: bool,
    pub(super) destructive: bool,
    pub(super) open_world: bool,
    pub(super) schema: fn() -> Value,
}

#[derive(Clone, Copy)]
pub(super) enum PermissionGroup {
    Read,
    LearningWrite,
    AutomationWrite,
    ChatboxSend,
    RuntimeControl,
    SettingsDryRunOrWrite,
}

impl PermissionGroup {
    fn allowed(self, p: &McpPermissionsConfig) -> bool {
        match self {
            Self::Read => p.allow_read,
            Self::LearningWrite => p.allow_learning_write,
            Self::AutomationWrite => p.allow_automation_write,
            Self::ChatboxSend => p.allow_chatbox_send,
            Self::RuntimeControl => p.allow_runtime_control,
            Self::SettingsDryRunOrWrite => p.allow_read || p.allow_settings_write,
        }
    }
}

static ALL_TOOL_SPECS: LazyLock<Vec<ToolSpec>> = LazyLock::new(|| {
    let mut specs = Vec::with_capacity(32);
    specs.extend_from_slice(status::SPECS);
    specs.extend_from_slice(settings::SPECS);
    specs.extend_from_slice(conversations::SPECS);
    specs.extend_from_slice(learning::SPECS);
    specs.extend_from_slice(automations::SPECS);
    specs.extend_from_slice(chatbox::SPECS);
    specs.extend_from_slice(runtime::SPECS);
    specs
});

fn tool_specs() -> &'static [ToolSpec] {
    &ALL_TOOL_SPECS
}

pub(super) fn empty_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}

pub(super) fn parse_args<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, McpToolError> {
    serde_json::from_value(args)
        .map_err(|error| McpToolError::new("mcp.invalid_arguments", error.to_string()))
}

fn is_spec_enabled(
    spec: &ToolSpec,
    perms: &McpPermissionsConfig,
    features: &FeatureConfig,
) -> bool {
    spec.group.allowed(perms) && spec.feature.is_none_or(|feature| feature.enabled(features))
}

pub(crate) fn active_tool_count(config: &AppConfig) -> usize {
    tool_specs()
        .iter()
        .filter(|spec| is_spec_enabled(spec, &config.mcp.permissions, &config.features))
        .count()
}

pub(crate) fn list_tools(config: &AppConfig) -> Vec<Value> {
    tool_specs()
        .iter()
        .filter(|spec| is_spec_enabled(spec, &config.mcp.permissions, &config.features))
        .map(|spec| {
            json!({
                "name": spec.name,
                "description": spec.description,
                "inputSchema": (spec.schema)(),
                "annotations": {
                    "readOnlyHint": spec.read_only,
                    "destructiveHint": spec.destructive,
                    "openWorldHint": spec.open_world,
                }
            })
        })
        .collect()
}

pub(crate) async fn call_tool(
    state: &Arc<AppState>,
    name: &str,
    args: Value,
) -> Result<Value, McpToolError> {
    let args = if args.is_null() { json!({}) } else { args };
    let spec = tool_specs()
        .iter()
        .find(|spec| spec.name == name)
        .ok_or_else(|| McpToolError::new("mcp.tool_not_found", format!("Unknown tool: {name}")))?;

    {
        let config = state.config.config.read().expect("config lock");
        if let Some(feature) = spec.feature
            && !feature.enabled(&config.features)
        {
            return Err(McpToolError::new(
                "feature.disabled",
                format!(
                    "Feature '{}' is disabled in system settings",
                    feature.name()
                ),
            ));
        }
        if !spec.group.allowed(&config.mcp.permissions) {
            return Err(McpToolError::new(
                "mcp.permission_denied",
                format!("MCP permission for tool '{name}' is disabled in settings"),
            ));
        }
        if name == "vrcs_update_settings" {
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if dry_run && !config.mcp.permissions.allow_read {
                return Err(McpToolError::new(
                    "mcp.permission_denied",
                    "MCP allow_read permission is disabled",
                ));
            }
            if !dry_run && !config.mcp.permissions.allow_settings_write {
                return Err(McpToolError::new(
                    "mcp.permission_denied",
                    "MCP allow_settings_write permission is disabled",
                ));
            }
        }
    }

    dispatch_tool(state, name, args).await
}

/// Internal in-app tool dispatcher (e.g. for Search AI) that enforces feature gates and
/// argument validation while bypassing external MCP client permission switches.
pub(crate) async fn call_tool_internal(
    state: &Arc<AppState>,
    name: &str,
    args: Value,
) -> Result<Value, McpToolError> {
    let args = if args.is_null() { json!({}) } else { args };
    let spec = tool_specs()
        .iter()
        .find(|spec| spec.name == name)
        .ok_or_else(|| McpToolError::new("mcp.tool_not_found", format!("Unknown tool: {name}")))?;

    {
        let config = state.config.config.read().expect("config lock");
        if let Some(feature) = spec.feature
            && !feature.enabled(&config.features)
        {
            return Err(McpToolError::new(
                "feature.disabled",
                format!(
                    "Feature '{}' is disabled in system settings",
                    feature.name()
                ),
            ));
        }
    }

    dispatch_tool(state, name, args).await
}

async fn dispatch_tool(
    state: &Arc<AppState>,
    name: &str,
    args: Value,
) -> Result<Value, McpToolError> {
    if status::handles(name) {
        status::call(state, name, args).await
    } else if settings::handles(name) {
        settings::call(state, name, args).await
    } else if conversations::handles(name) {
        conversations::call(state, name, args).await
    } else if learning::handles(name) {
        learning::call(state, name, args).await
    } else if automations::handles(name) {
        automations::call(state, name, args).await
    } else if chatbox::handles(name) {
        chatbox::call(state, name, args).await
    } else if runtime::handles(name) {
        runtime::call(state, name, args).await
    } else {
        Err(McpToolError::new(
            "mcp.tool_not_found",
            format!("Unknown tool: {name}"),
        ))
    }
}
