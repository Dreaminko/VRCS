use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::llm::structured::{
    ChatTurn, TranscriptOptions, extract_json_object, format_conversation_transcript,
    strip_think_tags,
};
use crate::llm::{TextAiError, TextAiRequest, TextAiResolveOptions};
use crate::runtime::CaptureContext;

use super::catalog::{build_automation_catalog, normalize_automation_input};
use super::engine::live_context;
use super::types::{AutomationInput, TriggerType};

const MAX_HISTORY_MESSAGES: usize = 16;
const MAX_MESSAGE_CHARS: usize = 4000;
const MAX_OUTPUT_TOKENS: u32 = 3072;

const RESOLVE_OPTIONS: TextAiResolveOptions = TextAiResolveOptions {
    not_configured_code: "automation.ai_not_configured",
    not_configured_detail: "No Text AI model is configured. Configure a default Text AI model in Settings -> Model Assignments.",
    missing_key_detail: "Configure an API key for the Text AI profile before using Automation AI chat",
};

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
    let turns: Vec<ChatTurn<'_>> = messages
        .iter()
        .map(|msg| ChatTurn {
            role: msg.role.as_str(),
            content: msg.content.as_str(),
        })
        .collect();
    parts.push(format_conversation_transcript(
        &turns,
        TranscriptOptions {
            max_messages: MAX_HISTORY_MESSAGES,
            max_message_chars: MAX_MESSAGE_CHARS,
            header: Some("Conversation:"),
        },
    ));
    parts.join("\n\n")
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
) -> Result<AutomationAiChatResponse, TextAiError> {
    if !req.messages.iter().any(|m| !m.content.trim().is_empty()) {
        return Err(TextAiError::invalid_input(
            "automation.ai_invalid_input",
            "Message cannot be empty",
        ));
    }

    let config = state.config.config.read().expect("config lock").clone();
    let authorized = state
        .content
        .text_ai
        .resolve_and_authorize(&config, RESOLVE_OPTIONS)
        .await?;

    let ctx = live_context(state, TriggerType::Manual, None);
    let catalog = build_automation_catalog(&config, &ctx);
    let instructions = build_instructions(&catalog, req.locale.as_deref());
    let input = build_conversation_input(&req.messages, req.current_draft.as_ref());

    let response = state
        .content
        .text_ai
        .generate_with_target(
            &authorized,
            TextAiRequest::new(&instructions, &input).with_max_output_tokens(MAX_OUTPUT_TOKENS),
            None,
        )
        .await?;

    let mut parsed = parse_ai_output(&response.text);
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
                if let Ok(repaired_response) = state
                    .content
                    .text_ai
                    .generate_with_target(
                        &authorized,
                        TextAiRequest::new(&instructions, &repair_input)
                            .with_max_output_tokens(MAX_OUTPUT_TOKENS)
                            .without_thinking(),
                        None,
                    )
                    .await
                {
                    let repaired = parse_ai_output(&repaired_response.text);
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
            json!(response.text).to_string()
        }
    } else {
        parsed.reply
    };

    Ok(AutomationAiChatResponse {
        reply,
        summary: parsed.summary,
        draft: validated_draft,
        model: response.model,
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
