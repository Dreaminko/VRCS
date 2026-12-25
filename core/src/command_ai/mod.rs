//! Natural-language command planner, read-only tool runner, and safe executor for the
//! desktop global search bar.
//!
//! Built on top of [`crate::llm::TextAiService`], [`crate::app_ops`],
//! [`crate::mcp::settings_patch`], and internal [`crate::mcp::tools`] (enforcing feature gates
//! without being gated by external MCP client permissions).
//! Read-only tools execute automatically during planning; UI navigation actions execute
//! immediately on the client; state-mutating actions always require user confirmation with
//! rich previews (settings `dry_run` diffs, Chatbox rendered preview, automation metadata, etc.).

mod prompt;
mod read_tools;
mod validate;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app_ops::capture::{CaptureStartOutcome, start_capture, stop_capture};
use crate::app_ops::conversations::archive_active_conversation;
use crate::chatbox::ChatboxComposeInput;
use crate::language_session::CaptureStartInput;
use crate::llm::structured::extract_json_object;
use crate::llm::{LlmProgress, TextAiError, TextAiRequest, TextAiResolveOptions};
use crate::mcp::settings_patch::{McpToolError, update_settings_with_patch};
use crate::mcp::tools::{
    call_tool_internal, compose_and_preview_chatbox, send_chatbox_with_source,
};
use crate::runtime::{AppState, CaptureContext, ServiceContext};

use self::prompt::{
    ModelStep, ParsedPlan, build_base_input, build_context_catalog, build_instructions,
    extract_partial_reply, format_tool_round_block, parse_model_step,
};
use self::read_tools::{MAX_TOOL_ROUNDS, execute_read_tool, resolve_read_tool};
use self::validate::{enrich_action_preview, verify_references};

const MAX_QUERY_CHARS: usize = 600;
const MAX_PLAN_OUTPUT_TOKENS: u32 = 2048;
const STREAM_PARTIAL_THROTTLE: Duration = Duration::from_millis(45);

#[derive(Debug, Clone)]
pub(crate) enum CommandPlanStreamEvent {
    Stage(&'static str),
    ToolStart {
        call_id: String,
        tool: String,
    },
    ToolDone {
        call_id: String,
        trace: CommandToolTrace,
    },
    ReplyPartial {
        reply: String,
    },
}

pub(crate) type CommandPlanEventSink = Arc<dyn Fn(CommandPlanStreamEvent) + Send + Sync>;

const RESOLVE_OPTIONS: TextAiResolveOptions = TextAiResolveOptions {
    not_configured_code: "command_ai.not_configured",
    not_configured_detail: "No Text AI model is configured. Configure a default Text AI model in Settings -> Model Assignments.",
    missing_key_detail: "Configure an API key for the Text AI profile before using Search AI",
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CommandActionKind {
    // Client-side read-only / UI navigation actions (execute immediately)
    NavigatePage,
    NavigateSettings,
    ToggleChatbox,
    EnterCompact,
    OpenConversation,
    OpenSubtitle,
    OpenLearningItem,
    // Backend state-mutating actions (require confirmation card before execution)
    SetCapture,
    NewConversation,
    ApplyLanguagePreset,
    UpdateSettings,
    SendChatbox,
    ClearUnitext,
    CreateLearningItem,
    AddAnkiCard,
    RunAutomation,
    SetAutomationEnabled,
}

impl CommandActionKind {
    pub(crate) const fn requires_confirmation(self) -> bool {
        match self {
            Self::NavigatePage
            | Self::NavigateSettings
            | Self::ToggleChatbox
            | Self::EnterCompact
            | Self::OpenConversation
            | Self::OpenSubtitle
            | Self::OpenLearningItem => false,
            Self::SetCapture
            | Self::NewConversation
            | Self::ApplyLanguagePreset
            | Self::UpdateSettings
            | Self::SendChatbox
            | Self::ClearUnitext
            | Self::CreateLearningItem
            | Self::AddAnkiCard
            | Self::RunAutomation
            | Self::SetAutomationEnabled => true,
        }
    }

    pub(crate) const fn is_backend_executable(self) -> bool {
        self.requires_confirmation()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandHistoryTurn {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandPlanRequest {
    pub query: String,
    #[serde(default)]
    pub locale: Option<String>,
    #[serde(default)]
    pub current_page: Option<String>,
    #[serde(default)]
    pub selected_conversation_id: Option<String>,
    #[serde(default)]
    pub history: Vec<CommandHistoryTurn>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum CommandReference {
    Conversation {
        conversation_id: String,
        title: String,
    },
    Subtitle {
        conversation_id: String,
        subtitle_id: i64,
        label: String,
    },
    LearningItem {
        item_id: i64,
        label: String,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct CommandToolTrace {
    pub tool: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<CommandReference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_traces: Vec<CommandToolTrace>,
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

pub(crate) async fn plan(
    state: &Arc<AppState>,
    req: CommandPlanRequest,
) -> Result<CommandPlanResponse, TextAiError> {
    plan_with_events(state, req, None).await
}

pub(crate) async fn plan_with_events(
    state: &Arc<AppState>,
    req: CommandPlanRequest,
    on_event: Option<CommandPlanEventSink>,
) -> Result<CommandPlanResponse, TextAiError> {
    let emit = |event: CommandPlanStreamEvent| {
        if let Some(sink) = &on_event {
            sink(event);
        }
    };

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

    let catalog = build_context_catalog(
        state,
        &config,
        req.current_page.as_deref(),
        req.selected_conversation_id.as_deref(),
    );
    let instructions = build_instructions(&catalog, req.locale.as_deref());
    let base_input = build_base_input(&query, &req.history);

    let mut prompt_input = base_input;
    let mut tool_traces: Vec<CommandToolTrace> = Vec::new();
    let mut tool_call_seq: usize = 0;
    let mut final_plan: Option<ParsedPlan> = None;
    let mut final_model = String::new();

    for round in 0..=MAX_TOOL_ROUNDS {
        emit(CommandPlanStreamEvent::Stage("thinking"));
        let allow_tools = round < MAX_TOOL_ROUNDS;
        let step_input = if !allow_tools {
            format!(
                "{prompt_input}\n\nYou have reached the read-tool limit. Return your final JSON answer `{{\"reply\":...,\"action\":...,\"references\":...}}` now."
            )
        } else {
            prompt_input.clone()
        };

        let request = TextAiRequest::new(&instructions, &step_input)
            .with_max_output_tokens(MAX_PLAN_OUTPUT_TOKENS)
            .without_thinking();

        let progress_closure = on_event.as_ref().map(|sink| {
            let sink = Arc::clone(sink);
            let throttle_state = Mutex::new((Option::<Instant>::None, String::new()));
            move |raw: &str| {
                let Some(partial) = extract_partial_reply(raw) else {
                    return;
                };
                let mut guard = throttle_state.lock().expect("stream partial lock");
                if guard.1 == partial {
                    return;
                }
                let now = Instant::now();
                if let Some(last) = guard.0
                    && now.duration_since(last) < STREAM_PARTIAL_THROTTLE
                {
                    return;
                }
                guard.0 = Some(now);
                guard.1 = partial.clone();
                sink(CommandPlanStreamEvent::ReplyPartial { reply: partial });
            }
        });
        let on_progress: Option<&LlmProgress> =
            progress_closure.as_ref().map(|cb| cb as &LlmProgress);

        let outcome = state
            .content
            .text_ai
            .generate_json_with_repair(
                &authorized,
                request,
                "command_ai.invalid_response",
                on_progress,
                |val, raw| parse_model_step(val, raw, &config, allow_tools),
                |previous, err| {
                    format!(
                        "{step_input}\n\nYour previous JSON response was invalid: {err}\n\
                         Previous output:\n{previous}\n\n\
                         Fix it and return ONLY a single valid JSON object."
                    )
                },
            )
            .await?;

        final_model = outcome.model;

        match outcome.value {
            ModelStep::ToolCalls(calls) => {
                let mut round_results = Vec::with_capacity(calls.len());
                for call in calls {
                    tool_call_seq += 1;
                    let call_id = format!("t{tool_call_seq}");
                    emit(CommandPlanStreamEvent::ToolStart {
                        call_id: call_id.clone(),
                        tool: call.name.clone(),
                    });
                    let execution = match resolve_read_tool(&call.name, &config.features) {
                        Ok(spec) => execute_read_tool(state, spec, call.args).await,
                        Err(detail) => read_tools::ReadToolExecution {
                            trace: CommandToolTrace {
                                tool: call.name.clone(),
                                ok: false,
                                count: None,
                            },
                            payload: json!({ "error": { "detail": detail } }),
                        },
                    };
                    emit(CommandPlanStreamEvent::ToolDone {
                        call_id,
                        trace: execution.trace.clone(),
                    });
                    tool_traces.push(execution.trace);
                    round_results.push((call.name, execution.payload));
                }
                let block = format_tool_round_block(&round_results);
                prompt_input.push_str("\n\n");
                prompt_input.push_str(&block);
            }
            ModelStep::Final(parsed) => {
                final_plan = Some(parsed);
                break;
            }
        }
    }

    let mut planned = final_plan.ok_or_else(|| {
        TextAiError::invalid_response(
            "command_ai.invalid_response",
            "Assistant did not produce a final response",
        )
    })?;

    // Validate and enrich actions against live runtime / DB (with one self-repair pass on error).
    if let Some(action) = planned.action.as_mut() {
        emit(CommandPlanStreamEvent::Stage("validating"));
        match enrich_action_preview(state, action).await {
            Ok(true) => {}
            Ok(false) => {
                // Requested change is already in the desired state — no mutation needed.
                planned.action = None;
            }
            Err(validation_err) => {
                let repair_input = format!(
                    "{prompt_input}\n\nYour `{}` action failed validation: {validation_err}\n\
                     Previous action params:\n{}\n\n\
                     Return ONLY a corrected final JSON object `{{\"reply\":...,\"action\":...,\"references\":...}}` (or set `action` to null if unsupported/protected).",
                    serde_json::to_string(&action.kind).unwrap_or_default(),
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
                    && let Ok(ModelStep::Final(mut reparsed)) = parse_model_step(
                        extract_json_object(&resp.text),
                        &resp.text,
                        &config,
                        false,
                    )
                {
                    match reparsed.action.as_mut() {
                        Some(repaired_action) => {
                            match enrich_action_preview(state, repaired_action).await {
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
                        None => {
                            planned = reparsed;
                            repaired_ok = true;
                        }
                    }
                }
                if !repaired_ok {
                    planned.action = None;
                    planned.reply = format!("{} ({validation_err})", planned.reply);
                }
            }
        }
    }

    let references = verify_references(state, planned.references).await;

    Ok(CommandPlanResponse {
        reply: planned.reply,
        model: final_model,
        action: planned.action,
        references,
        tool_traces,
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
        CommandActionKind::SendChatbox => {
            let compose = if let Some(composed_val) = req.params.get("composed") {
                serde_json::from_value::<ChatboxComposeInput>(composed_val.clone()).map_err(
                    |err| {
                        CommandExecuteError::invalid("command_ai.invalid_params", err.to_string())
                    },
                )?
            } else {
                let (compose, _) = compose_and_preview_chatbox(state, req.params)
                    .await
                    .map_err(CommandExecuteError::from_mcp)?;
                compose
            };
            send_chatbox_with_source(state, compose, "search_ai")
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::ClearUnitext => {
            call_tool_internal(state, "vrcs_clear_unitext", json!({}))
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::CreateLearningItem => {
            call_tool_internal(state, "vrcs_create_learning_item", req.params)
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::AddAnkiCard => {
            call_tool_internal(state, "vrcs_add_anki_card", req.params)
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::RunAutomation => {
            call_tool_internal(state, "vrcs_run_automation", req.params)
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::SetAutomationEnabled => {
            call_tool_internal(state, "vrcs_set_automation_enabled", req.params)
                .await
                .map_err(CommandExecuteError::from_mcp)?
        }
        CommandActionKind::NavigatePage
        | CommandActionKind::NavigateSettings
        | CommandActionKind::ToggleChatbox
        | CommandActionKind::EnterCompact
        | CommandActionKind::OpenConversation
        | CommandActionKind::OpenSubtitle
        | CommandActionKind::OpenLearningItem => unreachable!("guarded above"),
    };

    Ok(CommandExecuteResponse {
        ok: true,
        kind: req.kind,
        result,
    })
}
