use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::{ApiProfile, AppConfig, ReasoningSetting};
use crate::credentials;
use crate::llm::{LlmClient, LlmRequest};
use crate::providers::{CAPABILITY_TEXT_GENERATION, find_profile, resolve_profile_capability};
use crate::runtime::CaptureContext;

use super::catalog::{build_automation_catalog, normalize_automation_input};
use super::engine::live_context;
use super::types::{AutomationInput, TriggerType};

const MAX_HISTORY_MESSAGES: usize = 16;
const MAX_MESSAGE_CHARS: usize = 4000;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AutomationAiChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AutomationAiChatRequest {
    pub messages: Vec<AutomationAiChatMessage>,
    #[serde(default)]
    pub current_draft: Option<Value>,
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AutomationAiChatResponse {
    pub reply: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<AutomationInput>,
    pub model: String,
}

#[derive(Debug)]
pub(crate) struct AutomationAiError {
    pub code: &'static str,
    pub detail: String,
    pub not_configured: bool,
}

impl AutomationAiError {
    fn not_configured(detail: impl Into<String>) -> Self {
        Self {
            code: "automation.ai_not_configured",
            detail: detail.into(),
            not_configured: true,
        }
    }

    fn failed(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            not_configured: false,
        }
    }
}

struct ResolvedTextAi {
    profile: ApiProfile,
    model: String,
    thinking_enabled: bool,
    reasoning_control: Option<ReasoningSetting>,
}

fn try_resolve_binding(
    config: &AppConfig,
    profile_id: Option<&str>,
    model: &str,
    thinking_enabled: bool,
    reasoning_control: Option<ReasoningSetting>,
) -> Option<ResolvedTextAi> {
    let model = model.trim();
    if model.is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
        return None;
    }
    let profile = profile_id
        .and_then(|id| find_profile(&config.asr.api_profiles, id))
        .filter(|profile| {
            resolve_profile_capability(profile.as_ref(), CAPABILITY_TEXT_GENERATION).is_ok()
        })?;
    Some(ResolvedTextAi {
        profile: profile.into_owned(),
        model: model.to_owned(),
        thinking_enabled,
        reasoning_control,
    })
}

fn resolve_text_ai(config: &AppConfig) -> Option<ResolvedTextAi> {
    let mut effective = config.clone();
    effective.resolve_model_assignments();

    try_resolve_binding(
        &effective,
        effective.model_defaults.text.profile_id.as_deref(),
        &effective.model_defaults.text.model,
        false,
        None,
    )
    .or_else(|| {
        try_resolve_binding(
            &effective,
            effective.learning_ai.profile_id.as_deref(),
            &effective.learning_ai.model,
            effective.learning_ai.thinking_enabled,
            effective.learning_ai.reasoning_control.clone(),
        )
    })
    .or_else(|| {
        try_resolve_binding(
            &effective,
            effective.conversation_titles.profile_id.as_deref(),
            &effective.conversation_titles.model,
            false,
            None,
        )
    })
    .or_else(|| {
        try_resolve_binding(
            &effective,
            effective.model_defaults.translation.profile_id.as_deref(),
            &effective.model_defaults.translation.model,
            false,
            None,
        )
    })
}

async fn read_profile_api_key(profile: &ApiProfile) -> Result<String, AutomationAiError> {
    if !profile.requires_api_key() {
        return Ok(String::new());
    }
    credentials::read_credential_for_use_async(&profile.id, &profile.provider)
        .await
        .map_err(|err| AutomationAiError::failed("profile.credential_failed", err.to_string()))?
        .ok_or_else(|| {
            AutomationAiError::not_configured(
                "Configure an API key for the Text AI profile before using Automation AI chat",
            )
        })
}

fn build_instructions(catalog: &Value, locale: Option<&str>) -> String {
    let locale_hint = locale
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("same language as the user");
    let catalog_json = serde_json::to_string(catalog).unwrap_or_else(|_| "{}".into());
    format!(
        "You are the built-in VRCS Automation authoring assistant.\n\
         Help the user create, refine, debug, or optimize VRCS runtime automations.\n\
         - Reply in locale `{locale_hint}` (match the user's language).\n\
         - Automations only affect the runtime session layer and never mutate persisted settings.json.\n\
         - Use ONLY valid triggers, condition_fields, operators, block_types, icons, colors, and actual `user_resources.language_presets` / `user_resources.glossary_sources` IDs from the catalog below.\n\
         - Prefer `definition.flows` (array of independent trigger flows) when an automation handles multiple triggers or separate scenarios (e.g. world_entered + world_left).\n\
         - When modifying an existing `current_draft`, preserve the user's unrelated flows/settings unless asked to replace them.\n\
         - Respond with ONLY a single valid JSON object (no markdown fences, no extra prose outside JSON):\n\
           {{\"reply\":\"concise explanation or clarifying question\",\"summary\":\"optional short 1-line change summary or null\",\"draft\":<complete AutomationInput object or null>}}\n\
         - Set `draft` to null ONLY if the user is just asking a question or you must clarify an ambiguity before generating.\n\n\
         Automation Authoring Catalog:\n{catalog_json}"
    )
}

fn build_conversation_input(
    messages: &[AutomationAiChatMessage],
    current_draft: Option<&Value>,
) -> String {
    let mut parts = Vec::new();
    if let Some(draft) = current_draft {
        let draft_json = serde_json::to_string_pretty(draft).unwrap_or_else(|_| "{}".into());
        parts.push(format!("Current editor automation draft:\n{draft_json}"));
    }
    let start = messages.len().saturating_sub(MAX_HISTORY_MESSAGES);
    let mut transcript = String::from("Conversation:\n");
    for msg in &messages[start..] {
        let role = if msg.role.eq_ignore_ascii_case("assistant") {
            "Assistant"
        } else {
            "User"
        };
        let content: String = msg.content.trim().chars().take(MAX_MESSAGE_CHARS).collect();
        if content.is_empty() {
            continue;
        }
        transcript.push_str(role);
        transcript.push_str(": ");
        transcript.push_str(&content);
        transcript.push('\n');
    }
    parts.push(transcript);
    parts.join("\n\n")
}

fn strip_think_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "<think>".len()..];
        if let Some(end) = after.find("</think>") {
            rest = &after[end + "</think>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn extract_json_object(raw: &str) -> Option<Value> {
    let cleaned = strip_think_tags(raw);
    let trimmed = cleaned.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed)
        && val.is_object()
    {
        return Some(val);
    }
    // Strip markdown ```json ... ``` fences if present.
    if let Some(fence_start) = trimmed.find("```") {
        let after_fence = &trimmed[fence_start + 3..];
        let after_lang = after_fence
            .find('\n')
            .map(|idx| &after_fence[idx + 1..])
            .unwrap_or(after_fence);
        if let Some(fence_end) = after_lang.rfind("```")
            && let Ok(val) = serde_json::from_str::<Value>(after_lang[..fence_end].trim())
            && val.is_object()
        {
            return Some(val);
        }
    }
    // Fallback: slice from first `{` to last `}`.
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end > start
        && let Ok(val) = serde_json::from_str::<Value>(&trimmed[start..=end])
        && val.is_object()
    {
        return Some(val);
    }
    None
}

struct ParsedAiOutput {
    reply: String,
    summary: Option<String>,
    draft_raw: Option<Value>,
}

fn parse_ai_output(raw: &str) -> ParsedAiOutput {
    let Some(obj) = extract_json_object(raw) else {
        let fallback = strip_think_tags(raw).trim().to_owned();
        return ParsedAiOutput {
            reply: fallback,
            summary: None,
            draft_raw: None,
        };
    };
    let reply = obj
        .get("reply")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_default();
    let summary = obj
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let draft_raw = obj
        .get("draft")
        .filter(|v| v.is_object())
        .cloned()
        // If the LLM returned an AutomationInput directly at top-level, accept it gracefully.
        .or_else(|| {
            if obj.get("definition").is_some_and(Value::is_object) && obj.get("name").is_some() {
                Some(obj.clone())
            } else {
                None
            }
        });
    ParsedAiOutput {
        reply,
        summary,
        draft_raw,
    }
}

pub(crate) async fn chat(
    state: &CaptureContext,
    req: AutomationAiChatRequest,
) -> Result<AutomationAiChatResponse, AutomationAiError> {
    if !req
        .messages
        .iter()
        .any(|m| !m.content.trim().is_empty())
    {
        return Err(AutomationAiError::failed(
            "automation.ai_invalid_input",
            "Message cannot be empty",
        ));
    }

    let config = state.config.config.read().expect("config lock").clone();
    let target = resolve_text_ai(&config).ok_or_else(|| {
        AutomationAiError::not_configured(
            "No Text AI model is configured. Configure a default Text AI model in Settings -> Model Assignments.",
        )
    })?;
    let api_key = read_profile_api_key(&target.profile).await?;
    let ctx = live_context(state, TriggerType::Manual, None);
    let catalog = build_automation_catalog(&config, &ctx);
    let instructions = build_instructions(&catalog, req.locale.as_deref());
    let input = build_conversation_input(&req.messages, req.current_draft.as_ref());

    let client = LlmClient::with_local_llama(
        crate::http_client().clone(),
        Arc::clone(&state.content.local_llama_runtime),
    );

    let raw_output = client
        .generate(
            &target.profile,
            &api_key,
            LlmRequest {
                model: &target.model,
                instructions: &instructions,
                input: &input,
                max_output_tokens: Some(3072),
                thinking_enabled: target.thinking_enabled,
                reasoning_control: target.reasoning_control.clone(),
            },
            None,
        )
        .await
        .map_err(|err| AutomationAiError::failed(err.code, err.detail))?;

    let mut parsed = parse_ai_output(&raw_output);
    let mut validated_draft: Option<AutomationInput> = None;

    if let Some(draft_val) = parsed.draft_raw.take() {
        match normalize_automation_input(draft_val.clone()) {
            Ok(valid) => validated_draft = Some(valid),
            Err(validation_err) => {
                // Single automatic self-repair pass so minor schema slips get fixed transparently.
                let repair_input = format!(
                    "{input}\n\nYour previous JSON draft failed validation with error: {validation_err}\n\
                     Previous draft:\n{}\n\nFix the draft and return the valid JSON object `{{\"reply\":...,\"summary\":...,\"draft\":...}}`.",
                    serde_json::to_string(&draft_val).unwrap_or_default()
                );
                if let Ok(repaired_raw) = client
                    .generate(
                        &target.profile,
                        &api_key,
                        LlmRequest {
                            model: &target.model,
                            instructions: &instructions,
                            input: &repair_input,
                            max_output_tokens: Some(3072),
                            thinking_enabled: false,
                            reasoning_control: None,
                        },
                        None,
                    )
                    .await
                {
                    let repaired = parse_ai_output(&repaired_raw);
                    if !repaired.reply.is_empty() {
                        parsed.reply = repaired.reply;
                    }
                    if repaired.summary.is_some() {
                        parsed.summary = repaired.summary;
                    }
                    if let Some(repaired_draft) = repaired.draft_raw
                        && let Ok(valid) = normalize_automation_input(repaired_draft)
                    {
                        validated_draft = Some(valid);
                    }
                }
                if validated_draft.is_none() {
                    let note = format!("\n\n({validation_err})");
                    parsed.reply.push_str(&note);
                }
            }
        }
    }

    let reply = if parsed.reply.is_empty() {
        if let Some(summary) = &parsed.summary {
            summary.clone()
        } else if validated_draft.is_some() {
            "OK".into()
        } else {
            json!(raw_output).to_string()
        }
    } else {
        parsed.reply
    };

    Ok(AutomationAiChatResponse {
        reply,
        summary: parsed.summary,
        draft: validated_draft,
        model: target.model,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_fenced_and_think_wrapped_json_and_normalizes_draft() {
        let raw = "<think>planning flows</think>\n```json\n{\n  \"reply\": \"已生成规则\",\n  \"summary\": \"进入日本世界自动切换语言\",\n  \"draft\": {\n    \"name\": \"日本世界切换\",\n    \"definition\": {\n      \"flows\": [\n        {\n          \"trigger\": {\n            \"type\": \"vrchat.world_entered\",\n            \"conditions\": [{ \"field\": \"world_region\", \"operator\": \"equals\", \"value\": \"jp\" }]\n          },\n          \"blocks\": [{ \"type\": \"notify\", \"message\": \"JP\", \"tone\": \"info\" }]\n        }\n      ]\n    }\n  }\n}\n```";
        let parsed = parse_ai_output(raw);
        assert_eq!(parsed.reply, "已生成规则");
        assert_eq!(parsed.summary.as_deref(), Some("进入日本世界自动切换语言"));
        let normalized = normalize_automation_input(parsed.draft_raw.unwrap()).unwrap();
        assert_eq!(normalized.name, "日本世界切换");
        let flows = normalized.definition.flows.as_ref().unwrap();
        assert_eq!(flows.len(), 1);
        assert!(!flows[0].id.is_empty());
        assert!(!flows[0].blocks[0].id().is_empty());
    }

    #[test]
    fn plain_text_response_falls_back_gracefully() {
        let parsed = parse_ai_output("请告诉我你想在什么世界触发这条自动化？");
        assert_eq!(parsed.reply, "请告诉我你想在什么世界触发这条自动化？");
        assert!(parsed.draft_raw.is_none());
    }
}
