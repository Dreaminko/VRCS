use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_ops::chatbox::send_input as send_chatbox_input;
use crate::app_ops::osc::clear_unitext;
use crate::app_ops::translation::translate_chatbox_text;
use crate::chatbox::{
    ChatboxComposeInput, ChatboxMessageFormat, ChatboxOutputTarget, ChatboxOverflowPolicy,
    ChatboxPreview, ChatboxSendMode, ChatboxTranslationOrigin, preview_chatbox_with_limit,
};
use crate::config::FeatureKey;
use crate::runtime::{AppState, IntegrationState, OutputContext, ServiceContext};

use super::super::settings_patch::McpToolError;
use super::{PermissionGroup, ToolSpec, empty_schema, parse_args};

pub(super) const SPECS: &[ToolSpec] = &[
    ToolSpec {
        name: "vrcs_preview_chatbox",
        group: PermissionGroup::ChatboxSend,
        feature: None,
        description: "Preview formatted VRChat Chatbox/UniText output and character limit checks without sending.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: chatbox_schema,
    },
    ToolSpec {
        name: "vrcs_send_chatbox",
        group: PermissionGroup::ChatboxSend,
        feature: None,
        description: "Send a message to VRChat OSC Chatbox and/or UniText, respecting length limits and mute sync gates.",
        read_only: false,
        destructive: false,
        open_world: true,
        schema: chatbox_schema,
    },
    ToolSpec {
        name: "vrcs_clear_unitext",
        group: PermissionGroup::ChatboxSend,
        feature: Some(FeatureKey::Unitext),
        description: "Clear the UniText prop display in VRChat.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: empty_schema,
    },
];

fn chatbox_schema() -> Value {
    json!({
        "type": "object",
        "required": ["text"],
        "properties": {
            "text": { "type": "string", "minLength": 1, "maxLength": 5000 },
            "translate": { "type": "boolean", "default": false },
            "target_language": { "type": "string" },
            "output_target": { "type": "string", "enum": ["osc", "unitext", "both"], "default": "both" },
            "overflow_policy": { "type": "string", "enum": ["block", "smart_truncate", "split"], "default": "split" }
        },
        "additionalProperties": false
    })
}

pub(super) fn handles(name: &str) -> bool {
    SPECS.iter().any(|spec| spec.name == name)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatboxToolArgs {
    text: String,
    #[serde(default)]
    translate: bool,
    target_language: Option<String>,
    #[serde(default)]
    output_target: ChatboxOutputTarget,
    overflow_policy: Option<ChatboxOverflowPolicy>,
}

pub(crate) async fn compose_and_preview_chatbox(
    state: &Arc<AppState>,
    args: Value,
) -> Result<(ChatboxComposeInput, ChatboxPreview), McpToolError> {
    let input: ChatboxToolArgs = parse_args(args)?;
    let compose = build_chatbox_compose(
        state,
        &input.text,
        input.translate,
        input.target_language.as_deref(),
        input.output_target,
        input.overflow_policy,
    )
    .await?;
    let send_osc = state.integrations.osc.is_enabled()
        && !matches!(input.output_target, ChatboxOutputTarget::Unitext);
    let send_unitext = state.integrations.unitext.is_enabled()
        && !matches!(input.output_target, ChatboxOutputTarget::Osc);
    let enforce_limit = send_osc || !send_unitext;
    let preview = preview_chatbox_with_limit(&compose, enforce_limit)
        .map_err(|e| McpToolError::new(e.code, e.detail))?;
    Ok((compose, preview))
}

pub(crate) async fn send_chatbox_with_source(
    state: &Arc<AppState>,
    compose: ChatboxComposeInput,
    source: &str,
) -> Result<Value, McpToolError> {
    let out_ctx = OutputContext {
        content: Arc::clone(&state.content),
        integrations: Arc::clone(&state.integrations),
    };
    send_chatbox_input(&out_ctx, compose, source)
        .await
        .map_err(McpToolError::from_op)
}

pub(super) async fn call(
    state: &Arc<AppState>,
    name: &str,
    args: Value,
) -> Result<Value, McpToolError> {
    match name {
        "vrcs_preview_chatbox" => {
            let (_, preview) = compose_and_preview_chatbox(state, args).await?;
            Ok(json!(preview))
        }
        "vrcs_send_chatbox" => {
            let (compose, _) = compose_and_preview_chatbox(state, args).await?;
            send_chatbox_with_source(state, compose, "mcp").await
        }
        "vrcs_clear_unitext" => {
            let int_state = IntegrationState(Arc::clone(&state.integrations));
            clear_unitext(&int_state)
                .map_err(|error| McpToolError::new(error.code, error.detail))?;
            Ok(json!({ "cleared": true }))
        }
        _ => Err(McpToolError::new(
            "mcp.tool_not_found",
            format!("Unknown tool: {name}"),
        )),
    }
}

async fn build_chatbox_compose(
    state: &Arc<AppState>,
    raw_text: &str,
    translate: bool,
    target_language: Option<&str>,
    output_target: ChatboxOutputTarget,
    overflow_policy: Option<ChatboxOverflowPolicy>,
) -> Result<ChatboxComposeInput, McpToolError> {
    let text = crate::chatbox::compact_text(raw_text);
    if text.is_empty() {
        return Err(McpToolError::new(
            "chatbox.empty",
            "Chatbox text cannot be empty",
        ));
    }
    let osc_cfg = {
        let cfg = state.config.config.read().expect("config lock");
        cfg.osc.clone()
    };
    let mut translation = None;
    let mut translation_origin = None;
    let mut source_language = None;
    let mut resolved_target = target_language.map(str::to_owned);
    let send_mode = if translate {
        let svc_ctx = ServiceContext::from_app(state);
        let res = translate_chatbox_text(&svc_ctx, &text, None, target_language)
            .await
            .map_err(|error| McpToolError::new(error.code, error.detail))?;
        translation = Some(res.text);
        translation_origin = Some(ChatboxTranslationOrigin {
            provider: res.provider,
            model: res.model,
        });
        source_language = res.source_language;
        resolved_target = Some(res.target_language);
        if osc_cfg.preserve_original_text {
            ChatboxSendMode::Bilingual
        } else {
            ChatboxSendMode::Translation
        }
    } else {
        ChatboxSendMode::Original
    };

    Ok(ChatboxComposeInput {
        original: text,
        translation,
        translation_origin,
        source_language,
        target_language: resolved_target,
        send_mode,
        output_target,
        message_format: osc_cfg.message_format,
        custom_format: (osc_cfg.message_format == ChatboxMessageFormat::Custom)
            .then_some(osc_cfg.custom_format)
            .flatten(),
        overflow_policy: overflow_policy.unwrap_or(osc_cfg.overflow_policy),
    })
}
