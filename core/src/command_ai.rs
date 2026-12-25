//! Natural-language command planner and safe executor for the desktop global search bar.
//!
//! Built on top of [`crate::llm::TextAiService`], [`crate::app_ops`], and
//! [`crate::mcp::settings_patch`] (without being gated by external MCP permissions).
//! Read-only UI navigation actions execute immediately on the client; state-mutating
//! actions require user confirmation (with `dry_run` preview diffs for settings patches).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app_ops::capture::{CaptureStartOutcome, start_capture, stop_capture};
use crate::app_ops::conversations::archive_active_conversation;
use crate::config::{ASR_LANGUAGES, AppConfig, TITLE_OUTPUT_LANGUAGES};
use crate::language_session::CaptureStartInput;
use crate::llm::structured::{extract_json_object, strip_think_tags};
use crate::llm::{TextAiError, TextAiRequest, TextAiResolveOptions};
use crate::mcp::settings_patch::{McpToolError, get_settings_payload, update_settings_with_patch};
use crate::providers;
use crate::runtime::{AppState, CaptureContext, ServiceContext};

const MAX_QUERY_CHARS: usize = 600;
const MAX_PLAN_OUTPUT_TOKENS: u32 = 1024;

const RESOLVE_OPTIONS: TextAiResolveOptions = TextAiResolveOptions {
    not_configured_code: "command_ai.not_configured",
    not_configured_detail: "No Text AI model is configured. Configure a default Text AI model in Settings -> Model Assignments.",
    missing_key_detail: "Configure an API key for the Text AI profile before using Search AI",
};

const VALID_PAGES: &[&str] = &["live", "learning", "automation", "settings"];
const VALID_SETTINGS_CATEGORIES: &[&str] = &[
    "system",
    "recognition",
    "translation",
    "glossary",
    "api",
    "audio",
    "learning",
    "connections",
    "about",
    "ocr",
    "vision",
    "vr_overlay",
    "debug",
];
const VALID_API_TABS: &[&str] = &["models", "profiles", "local"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CommandActionKind {
    // Client-side read-only / UI navigation actions (execute immediately)
    NavigatePage,
    NavigateSettings,
    ToggleChatbox,
    EnterCompact,
    // Backend state-mutating actions (require confirmation card before execution)
    SetCapture,
    NewConversation,
    ApplyLanguagePreset,
    UpdateSettings,
}

impl CommandActionKind {
    pub(crate) const fn requires_confirmation(self) -> bool {
        match self {
            Self::NavigatePage
            | Self::NavigateSettings
            | Self::ToggleChatbox
            | Self::EnterCompact => false,
            Self::SetCapture
            | Self::NewConversation
            | Self::ApplyLanguagePreset
            | Self::UpdateSettings => true,
        }
    }

    pub(crate) const fn is_backend_executable(self) -> bool {
        self.requires_confirmation()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandPlanRequest {
    pub query: String,
    #[serde(default)]
    pub locale: Option<String>,
    #[serde(default)]
    pub current_page: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PlannedCommandAction {
    pub kind: CommandActionKind,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub requires_confirmation: bool,
    pub params: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CommandPlanResponse {
    pub reply: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<PlannedCommandAction>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandExecuteRequest {
    pub kind: CommandActionKind,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CommandExecuteResponse {
    pub ok: bool,
    pub kind: CommandActionKind,
    pub result: Value,
}

#[derive(Debug, Clone)]
pub(crate) struct CommandExecuteError {
    pub code: String,
    pub detail: String,
    pub conflict: bool,
}

impl CommandExecuteError {
    fn invalid(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
            conflict: false,
        }
    }

    fn from_mcp(err: McpToolError) -> Self {
        let conflict = err.code.contains("conflict") || err.code.contains("revision");
        Self {
            code: err.code,
            detail: err.detail,
            conflict,
        }
    }
}

#[derive(Debug)]
struct ParsedPlan {
    reply: String,
    action: Option<PlannedCommandAction>,
}

fn build_context_catalog(
    state: &Arc<AppState>,
    config: &AppConfig,
    current_page: Option<&str>,
) -> Value {
    let settings_json = get_settings_payload(state, None)
        .ok()
        .and_then(|payload| payload.get("settings").cloned())
        .unwrap_or_else(|| json!({}));
    let capture_running = state
        .capture
        .capture_requested
        .load(std::sync::atomic::Ordering::Relaxed);
    let presets: Vec<Value> = config
        .language_presets
        .iter()
        .map(|preset| {
            json!({
                "id": preset.id,
                "name": preset.name,
                "speaker_languages": preset.speaker_recognition_languages,
                "microphone_languages": preset.microphone_recognition_languages,
                "translation_mode": preset.translation_mode,
            })
        })
        .collect();
    json!({
        "runtime": {
            "current_page": current_page.unwrap_or("live"),
            "capture_running": capture_running,
            "features": config.features,
        },
        "ui_targets": {
            "pages": VALID_PAGES,
            "settings_categories": VALID_SETTINGS_CATEGORIES,
            "api_tabs": VALID_API_TABS,
        },
        "language_presets": presets,
        "enums": {
            "asr_languages": ASR_LANGUAGES,
            "translation_modes": ["disabled", "manual", "automatic"],
            "translation_languages": providers::LLM_TRANSLATION_LANGUAGES,
            "title_output_languages": TITLE_OUTPUT_LANGUAGES,
            "osc_translation_strategies": ["preferred_only", "round_robin", "all_languages"],
            "osc_overflow_policies": ["smart_truncate", "split"],
            "chatbox_formats": [
                "original_newline_translation",
                "translation_newline_original",
                "slash_separated",
                "custom"
            ],
            "vr_overlay_backends": ["auto", "openvr", "openxr"],
            "vr_overlay_translation_displays": ["preferred_only", "all_languages"],
        },
        "current_settings": settings_json,
    })
}

fn build_instructions(catalog: &Value, locale: Option<&str>) -> String {
    let locale_hint = locale
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("same language as the user");
    let catalog_json = serde_json::to_string(catalog).unwrap_or_else(|_| "{}".into());
    format!(
        "You are the built-in VRCS in-app command assistant inside the global search bar.\n\
         Translate the user's natural-language instruction into ONE valid in-app action from the catalog below, or explain concisely if no action applies.\n\
         - Reply in locale `{locale_hint}` (match the user's language).\n\
         - Write `reply` and `summary` in natural user-facing language; NEVER expose raw internal JSON field names (like `speaker_targets` or `microphone_targets`).\n\
         - For actions that require confirmation (`set_capture`, `new_conversation`, `apply_language_preset`, `update_settings`), phrase `reply` as a proposal (e.g. 'Will set...' / '将把…设置为…'), NEVER past tense ('已为您设置…'), because it has not been applied yet.\n\
         - Respond with ONLY a single valid JSON object (no markdown fences, no extra prose):\n\
           {{\"reply\":\"short helpful message\",\"action\":<action object or null>}}\n\
         - Action object shape when non-null:\n\
           {{\"kind\":\"<kind>\",\"title\":\"short imperative title\",\"summary\":null,\"params\":{{...}}}}\n\
         - Supported action kinds & exact `params` schemas:\n\
           1. `navigate_page`: {{\"page\":\"live\"|\"learning\"|\"automation\"|\"settings\"}} (respect enabled `runtime.features`)\n\
           2. `navigate_settings`: {{\"category\":\"<settings_categories>\",\"api_tab\":\"models\"|\"profiles\"|\"local\" (only when category==\"api\"),\"highlight_text\":\"optional short label\"}}\n\
           3. `toggle_chatbox`: {{}} (open/close the VRChat Chatbox panel)\n\
           4. `enter_compact`: {{}} (switch desktop window to compact floating mode)\n\
           5. `set_capture`: {{\"action\":\"start\"|\"stop\"}} (start or stop standard audio transcription capture)\n\
           6. `new_conversation`: {{}} (archive current conversation and start a new one)\n\
           7. `apply_language_preset`: {{\"preset_id\":\"<exact id from language_presets>\"}} (only pick an id that exists in `language_presets`)\n\
           8. `update_settings`: {{\"patch\":<RFC 7396 JSON Merge Patch matching `current_settings` structure>}}\n\
              - Include ONLY fields that need to change in `patch` (e.g. if the user asks to change only speaker/incoming translation target, only modify `translation.speaker_targets` and leave `microphone_targets` untouched; when updating an element of an array like `speaker_targets`, preserve all existing properties of that element).\n\
              - NEVER modify protected fields: `schema_version`, `mcp`, `features.mcp`, `external_api`, `features.external_api`, `server`, `storage.database_path`, `storage.model_directory`, `asr.api_profiles`, or `audio.output.player_audio.(enabled|opus_library_path|pagefile_drive)`.\n\
              - If the user asks to view/open a setting page rather than change a value, use `navigate_settings` instead of `update_settings`.\n\
         - Set `action` to `null` if the request is unsupported, ambiguous, asks to touch protected fields, or is only a question.\n\n\
         VRCS Context & Settings Catalog:\n{catalog_json}"
    )
}

fn parse_and_validate_plan(
    val: Option<Value>,
    raw: &str,
    config: &AppConfig,
) -> Result<ParsedPlan, String> {
    let Some(obj) = val else {
        let fallback = strip_think_tags(raw).trim().to_owned();
        if fallback.is_empty() {
            return Err("Model returned an empty response instead of a JSON object".into());
        }
        return Err("Response must be a valid JSON object with `reply` and `action` fields".into());
    };

    let reply = obj
        .get("reply")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_default();

    let Some(action_val) = obj.get("action").filter(|v| !v.is_null()) else {
        return Ok(ParsedPlan {
            reply: if reply.is_empty() {
                "No matching action found.".into()
            } else {
                reply
            },
            action: None,
        });
    };

    let action_obj = action_val
        .as_object()
        .ok_or_else(|| "`action` must be a JSON object or null".to_owned())?;
    let kind_val = action_obj
        .get("kind")
        .cloned()
        .ok_or_else(|| "`action.kind` is required".to_owned())?;
    let kind: CommandActionKind = serde_json::from_value(kind_val)
        .map_err(|_| "Unsupported `action.kind` value".to_owned())?;
    let title = action_obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| default_action_title(kind).to_owned());
    let summary = action_obj
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let raw_params = action_obj
        .get("params")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let (params, preview) = validate_action_params(kind, raw_params, config)?;

    Ok(ParsedPlan {
        reply: if reply.is_empty() {
            title.clone()
        } else {
            reply
        },
        action: Some(PlannedCommandAction {
            kind,
            title,
            summary,
            requires_confirmation: kind.requires_confirmation(),
            params,
            preview,
        }),
    })
}

fn default_action_title(kind: CommandActionKind) -> &'static str {
    match kind {
        CommandActionKind::NavigatePage => "Switch page",
        CommandActionKind::NavigateSettings => "Open settings",
        CommandActionKind::ToggleChatbox => "Toggle Chatbox",
        CommandActionKind::EnterCompact => "Enter compact mode",
        CommandActionKind::SetCapture => "Update audio capture",
        CommandActionKind::NewConversation => "Start new conversation",
        CommandActionKind::ApplyLanguagePreset => "Apply language preset",
        CommandActionKind::UpdateSettings => "Update settings",
    }
}

fn validate_action_params(
    kind: CommandActionKind,
    params: Value,
    config: &AppConfig,
) -> Result<(Value, Option<Value>), String> {
    match kind {
        CommandActionKind::NavigatePage => {
            let page = params
                .get("page")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if !VALID_PAGES.contains(&page) {
                return Err(format!(
                    "Invalid navigate_page.page '{page}'; expected one of: {}",
                    VALID_PAGES.join(", ")
                ));
            }
            if page == "learning" && !config.features.learning {
                return Err("Learning feature is disabled in settings".into());
            }
            if page == "automation" && !config.features.automation {
                return Err("Automation feature is disabled in settings".into());
            }
            Ok((json!({ "page": page }), None))
        }
        CommandActionKind::NavigateSettings => {
            let category = params
                .get("category")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if !VALID_SETTINGS_CATEGORIES.contains(&category) {
                return Err(format!(
                    "Invalid navigate_settings.category '{category}'; expected one of: {}",
                    VALID_SETTINGS_CATEGORIES.join(", ")
                ));
            }
            match category {
                "learning" if !config.features.learning => {
                    return Err("Learning feature is disabled in settings".into());
                }
                "ocr" if !config.features.ocr => {
                    return Err("OCR feature is disabled in settings".into());
                }
                "vision" if !config.features.visual_question_answering => {
                    return Err("Vision feature is disabled in settings".into());
                }
                "vr_overlay" if !config.features.vr_overlay => {
                    return Err("VR overlay feature is disabled in settings".into());
                }
                "glossary" if !config.features.glossary => {
                    return Err("Glossary feature is disabled in settings".into());
                }
                _ => {}
            }
            let api_tab = params
                .get("api_tab")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(tab) = api_tab {
                if category != "api" {
                    return Err("`api_tab` is only valid when `category` is 'api'".into());
                }
                if !VALID_API_TABS.contains(&tab) {
                    return Err(format!(
                        "Invalid api_tab '{tab}'; expected one of: {}",
                        VALID_API_TABS.join(", ")
                    ));
                }
            }
            let highlight_text = params
                .get("highlight_text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(120).collect::<String>());

            let mut out = json!({ "category": category });
            if let Some(tab) = api_tab {
                out["api_tab"] = json!(tab);
            }
            if let Some(hl) = highlight_text {
                out["highlight_text"] = json!(hl);
            }
            Ok((out, None))
        }
        CommandActionKind::ToggleChatbox
        | CommandActionKind::EnterCompact
        | CommandActionKind::NewConversation => Ok((json!({}), None)),
        CommandActionKind::SetCapture => {
            let action = params
                .get("action")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if action != "start" && action != "stop" {
                return Err("set_capture.action must be 'start' or 'stop'".into());
            }
            Ok((json!({ "action": action }), None))
        }
        CommandActionKind::ApplyLanguagePreset => {
            let preset_id = params
                .get("preset_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "apply_language_preset.preset_id is required".to_owned())?;
            let preset = config
                .language_presets
                .iter()
                .find(|p| p.id == preset_id)
                .ok_or_else(|| {
                    format!("Language preset '{preset_id}' does not exist in `language_presets`")
                })?;
            Ok((
                json!({ "preset_id": preset.id }),
                Some(json!({
                    "preset_id": preset.id,
                    "preset_name": preset.name,
                })),
            ))
        }
        CommandActionKind::UpdateSettings => {
            let patch = params
                .get("patch")
                .filter(|v| v.as_object().is_some_and(|map| !map.is_empty()))
                .cloned()
                .ok_or_else(|| {
                    "update_settings.patch must be a non-empty JSON object".to_owned()
                })?;
            Ok((json!({ "patch": patch }), None))
        }
    }
}

async fn attach_settings_dry_run_preview(
    state: &Arc<AppState>,
    action: &mut PlannedCommandAction,
) -> Result<bool, String> {
    let patch = action
        .params
        .get("patch")
        .cloned()
        .ok_or_else(|| "update_settings.patch is missing".to_owned())?;
    let dry_run = update_settings_with_patch(state, patch, None, true)
        .await
        .map_err(|err| format!("{}: {}", err.code, err.detail))?;
    let change_count = dry_run
        .get("change_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if change_count == 0 {
        return Ok(false);
    }
    if let Some(revision) = dry_run.get("revision").and_then(Value::as_str) {
        action.params["expected_revision"] = json!(revision);
    }
    action.preview = Some(json!({
        "change_count": change_count,
        "changes": dry_run.get("changes").cloned().unwrap_or_else(|| json!([])),
    }));
    Ok(true)
}

pub(crate) async fn plan(
    state: &Arc<AppState>,
    req: CommandPlanRequest,
) -> Result<CommandPlanResponse, TextAiError> {
    let query: String = req.query.trim().chars().take(MAX_QUERY_CHARS).collect();
    if query.is_empty() {
        return Err(TextAiError::invalid_input(
            "command_ai.empty_query",
            "Command query cannot be empty",
        ));
    }

    let config = state.config.config.read().expect("config lock").clone();
    let authorized = state
        .content
        .text_ai
        .resolve_and_authorize(&config, RESOLVE_OPTIONS)
        .await?;

    let catalog = build_context_catalog(state, &config, req.current_page.as_deref());
    let instructions = build_instructions(&catalog, req.locale.as_deref());
    let input = format!("User command: {query}");

    let request = TextAiRequest::new(&instructions, &input)
        .with_max_output_tokens(MAX_PLAN_OUTPUT_TOKENS)
        .without_thinking();

    let outcome = state
        .content
        .text_ai
        .generate_json_with_repair(
            &authorized,
            request,
            "command_ai.invalid_response",
            None,
            |val, raw| parse_and_validate_plan(val, raw, &config),
            |previous, err| {
                format!(
                    "{input}\n\nYour previous JSON response was invalid: {err}\n\
                     Previous output:\n{previous}\n\n\
                     Fix it and return ONLY a valid JSON object `{{\"reply\":...,\"action\":...}}`."
                )
            },
        )
        .await?;

    let mut planned = outcome.value;
    let model = outcome.model;

    // For settings mutations, validate via dry_run and attach diff preview + revision token.
    if let Some(action) = planned.action.as_mut()
        && action.kind == CommandActionKind::UpdateSettings
    {
        match attach_settings_dry_run_preview(state, action).await {
            Ok(true) => {}
            Ok(false) => {
                // Already at the requested value — no mutation needed.
                planned.action = None;
            }
            Err(dry_run_err) => {
                // One async self-repair pass with the concrete settings validation error.
                let repair_input = format!(
                    "{input}\n\nYour `update_settings` patch failed settings validation: {dry_run_err}\n\
                     Previous patch:\n{}\n\n\
                     Return ONLY a corrected JSON object `{{\"reply\":...,\"action\":...}}` (or set `action` to null if the field is protected/unsupported).",
                    serde_json::to_string(&action.params).unwrap_or_default()
                );
                let repaired_res = state
                    .content
                    .text_ai
                    .generate_with_target(
                        &authorized,
                        TextAiRequest::new(&instructions, &repair_input)
                            .with_max_output_tokens(MAX_PLAN_OUTPUT_TOKENS)
                            .without_thinking(),
                        None,
                    )
                    .await;
                let mut repaired_ok = false;
                if let Ok(resp) = repaired_res
                    && let Ok(mut reparsed) = parse_and_validate_plan(
                        extract_json_object(&resp.text),
                        &resp.text,
                        &config,
                    )
                {
                    match reparsed.action.as_mut() {
                        Some(repaired_action)
                            if repaired_action.kind == CommandActionKind::UpdateSettings =>
                        {
                            match attach_settings_dry_run_preview(state, repaired_action).await {
                                Ok(true) => {
                                    planned = reparsed;
                                    repaired_ok = true;
                                }
                                Ok(false) => {
                                    reparsed.action = None;
                                    planned = reparsed;
                                    repaired_ok = true;
                                }
                                Err(_) => {}
                            }
                        }
                        _ => {
                            planned = reparsed;
                            repaired_ok = true;
                        }
                    }
                }
                if !repaired_ok {
                    planned.action = None;
                    planned.reply = format!("{} ({dry_run_err})", planned.reply);
                }
            }
        }
    }

    Ok(CommandPlanResponse {
        reply: planned.reply,
        model,
        action: planned.action,
    })
}

pub(crate) async fn execute(
    state: &Arc<AppState>,
    req: CommandExecuteRequest,
) -> Result<CommandExecuteResponse, CommandExecuteError> {
    if !req.kind.is_backend_executable() {
        return Err(CommandExecuteError::invalid(
            "command_ai.client_only_action",
            "This UI navigation action is executed directly on the client",
        ));
    }

    let result = match req.kind {
        CommandActionKind::SetCapture => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                action: String,
            }
            let input: Args = serde_json::from_value(req.params).map_err(|err| {
                CommandExecuteError::invalid("command_ai.invalid_params", err.to_string())
            })?;
            let cap_ctx = CaptureContext::from_app(state);
            match input.action.as_str() {
                "start" => {
                    let CaptureStartOutcome {
                        device,
                        microphone_device,
                    } = start_capture(&cap_ctx, CaptureStartInput::default())
                        .await
                        .map_err(|err| CommandExecuteError::invalid(err.code, err.detail))?;
                    json!({
                        "running": true,
                        "device": device,
                        "microphone_device": microphone_device,
                    })
                }
                "stop" => {
                    stop_capture(&cap_ctx).await;
                    json!({ "running": false })
                }
                _ => {
                    return Err(CommandExecuteError::invalid(
                        "command_ai.invalid_params",
                        "action must be 'start' or 'stop'",
                    ));
                }
            }
        }
        CommandActionKind::NewConversation => {
            let svc_ctx = ServiceContext::from_app(state);
            let catalog = archive_active_conversation(svc_ctx).await.map_err(|err| {
                CommandExecuteError::invalid("conversations.create_failed", err.to_string())
            })?;
            json!({
                "active_id": catalog.conversations.iter().find(|c| c.active).map(|c| c.id.as_str()),
                "count": catalog.conversations.len(),
            })
        }
        CommandActionKind::ApplyLanguagePreset => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                preset_id: String,
            }
            let input: Args = serde_json::from_value(req.params).map_err(|err| {
                CommandExecuteError::invalid("command_ai.invalid_params", err.to_string())
            })?;
            let preset = {
                let cfg = state.config.config.read().expect("config lock");
                cfg.language_presets
                    .iter()
                    .find(|p| p.id == input.preset_id)
                    .cloned()
                    .ok_or_else(|| {
                        CommandExecuteError::invalid(
                            "command_ai.preset_not_found",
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
            let applied = update_settings_with_patch(state, patch, None, false)
                .await
                .map_err(CommandExecuteError::from_mcp)?;
            json!({
                "applied_preset_id": preset.id,
                "applied_preset_name": preset.name,
                "revision": applied["revision"],
            })
        }
        CommandActionKind::UpdateSettings => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                patch: Value,
                #[serde(default)]
                expected_revision: Option<String>,
            }
            let input: Args = serde_json::from_value(req.params).map_err(|err| {
                CommandExecuteError::invalid("command_ai.invalid_params", err.to_string())
            })?;
            update_settings_with_patch(state, input.patch, input.expected_revision, false)
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::NavigatePage
        | CommandActionKind::NavigateSettings
        | CommandActionKind::ToggleChatbox
        | CommandActionKind::EnterCompact => unreachable!("guarded above"),
    };

    Ok(CommandExecuteResponse {
        ok: true,
        kind: req.kind,
        result,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LanguagePreset;

    #[test]
    fn read_only_actions_skip_confirmation_and_write_actions_require_it() {
        for kind in [
            CommandActionKind::NavigatePage,
            CommandActionKind::NavigateSettings,
            CommandActionKind::ToggleChatbox,
            CommandActionKind::EnterCompact,
        ] {
            assert!(!kind.requires_confirmation());
            assert!(!kind.is_backend_executable());
        }
        for kind in [
            CommandActionKind::SetCapture,
            CommandActionKind::NewConversation,
            CommandActionKind::ApplyLanguagePreset,
            CommandActionKind::UpdateSettings,
        ] {
            assert!(kind.requires_confirmation());
            assert!(kind.is_backend_executable());
        }
    }

    #[test]
    fn parse_and_validate_plan_accepts_navigation_and_enforces_feature_gates() {
        let mut config = AppConfig::default();
        config.features.learning = false;

        let ok = parse_and_validate_plan(
            Some(json!({
                "reply": "已打开翻译设置",
                "action": {
                    "kind": "navigate_settings",
                    "title": "打开翻译设置",
                    "params": { "category": "translation" }
                }
            })),
            "",
            &config,
        )
        .unwrap();
        let action = ok.action.unwrap();
        assert_eq!(action.kind, CommandActionKind::NavigateSettings);
        assert!(!action.requires_confirmation);
        assert_eq!(action.params["category"], "translation");

        let gated = parse_and_validate_plan(
            Some(json!({
                "reply": "打开学习页面",
                "action": {
                    "kind": "navigate_page",
                    "title": "打开学习页面",
                    "params": { "page": "learning" }
                }
            })),
            "",
            &config,
        );
        assert!(gated.is_err());
    }

    #[test]
    fn parse_and_validate_plan_enriches_language_preset_preview() {
        let mut config = AppConfig::default();
        config.language_presets.push(LanguagePreset {
            id: "jp-room".into(),
            name: "日语房间".into(),
            speaker_recognition_languages: vec!["ja".into()],
            microphone_recognition_languages: vec!["zh".into()],
            translation_mode: "automatic".into(),
            speaker_targets: config.translation.speaker_targets.clone(),
            microphone_targets: config.translation.microphone_targets.clone(),
            osc_translation_strategy: "preferred_only".into(),
        });

        let parsed = parse_and_validate_plan(
            Some(json!({
                "reply": "准备切换到日语房间预设",
                "action": {
                    "kind": "apply_language_preset",
                    "title": "应用日语房间预设",
                    "params": { "preset_id": "jp-room" }
                }
            })),
            "",
            &config,
        )
        .unwrap();
        let action = parsed.action.unwrap();
        assert!(action.requires_confirmation);
        assert_eq!(action.preview.unwrap()["preset_name"], "日语房间");

        let unknown = parse_and_validate_plan(
            Some(json!({
                "reply": "切换",
                "action": {
                    "kind": "apply_language_preset",
                    "title": "应用",
                    "params": { "preset_id": "does-not-exist" }
                }
            })),
            "",
            &config,
        );
        assert!(unknown.is_err());
    }
}
