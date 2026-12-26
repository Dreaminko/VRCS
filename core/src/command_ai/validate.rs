//! Validation, DB verification, and confirmation-preview enrichment for Search AI actions.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::chatbox::{ChatboxOutputTarget, ChatboxOverflowPolicy};
use crate::config::AppConfig;
use crate::learning::{CreateLearningItem, LearningKind};
use crate::mcp::settings_patch::update_settings_with_patch;
use crate::mcp::tools::compose_and_preview_chatbox;
use crate::models::CardRequest;
use crate::runtime::AppState;

use super::{CommandActionKind, CommandReference, PlannedCommandAction};

pub(super) const VALID_PAGES: &[&str] = &["live", "learning", "automation", "settings"];
pub(super) const VALID_SETTINGS_CATEGORIES: &[&str] = &[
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
pub(super) const VALID_API_TABS: &[&str] = &["models", "profiles", "local"];
const MAX_REFERENCES: usize = 6;

pub(super) fn default_action_title(kind: CommandActionKind) -> &'static str {
    match kind {
        CommandActionKind::NavigatePage => "Switch page",
        CommandActionKind::NavigateSettings => "Open settings",
        CommandActionKind::ToggleChatbox => "Toggle Chatbox",
        CommandActionKind::EnterCompact => "Enter compact mode",
        CommandActionKind::OpenConversation => "Open conversation",
        CommandActionKind::OpenSubtitle => "Jump to subtitle",
        CommandActionKind::OpenLearningItem => "Open learning item",
        CommandActionKind::SetCapture => "Update audio capture",
        CommandActionKind::NewConversation => "Start new conversation",
        CommandActionKind::ApplyLanguagePreset => "Apply language preset",
        CommandActionKind::UpdateSettings => "Update settings",
        CommandActionKind::SendChatbox => "Send Chatbox message",
        CommandActionKind::ClearUnitext => "Clear UniText display",
        CommandActionKind::CreateLearningItem => "Save learning item",
        CommandActionKind::AddAnkiCard => "Create Anki card",
        CommandActionKind::RunAutomation => "Run automation",
        CommandActionKind::SetAutomationEnabled => "Toggle automation",
    }
}

pub(super) fn validate_action_params(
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
        CommandActionKind::OpenConversation => {
            let conversation_id = params
                .get("conversation_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "open_conversation.conversation_id is required".to_owned())?;
            Ok((json!({ "conversation_id": conversation_id }), None))
        }
        CommandActionKind::OpenSubtitle => {
            let conversation_id = params
                .get("conversation_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "open_subtitle.conversation_id is required".to_owned())?;
            let subtitle_id = params
                .get("subtitle_id")
                .and_then(Value::as_i64)
                .filter(|id| *id > 0)
                .ok_or_else(|| "open_subtitle.subtitle_id must be a positive integer".to_owned())?;
            Ok((
                json!({
                    "conversation_id": conversation_id,
                    "subtitle_id": subtitle_id,
                }),
                None,
            ))
        }
        CommandActionKind::OpenLearningItem => {
            if !config.features.learning {
                return Err("Learning feature is disabled in settings".into());
            }
            let item_id = params
                .get("item_id")
                .and_then(Value::as_i64)
                .filter(|id| *id > 0)
                .ok_or_else(|| {
                    "open_learning_item.item_id must be a positive integer".to_owned()
                })?;
            Ok((json!({ "item_id": item_id }), None))
        }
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
            let patch = extract_settings_patch(&params).ok_or_else(|| {
                "update_settings requires `params.patch` to be a non-empty JSON object matching `current_settings` (for example `{\"patch\":{\"translation\":{\"mode\":\"automatic\"}}}`). If no setting needs to change, set `action` to null."
                    .to_owned()
            })?;
            Ok((json!({ "patch": patch }), None))
        }
        CommandActionKind::SendChatbox => {
            let text = params
                .get("text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "send_chatbox.text is required and cannot be empty".to_owned())?;
            if text.chars().count() > 5000 {
                return Err("send_chatbox.text must be at most 5000 characters".into());
            }
            let translate = params
                .get("translate")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let target_language = params
                .get("target_language")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let output_target: ChatboxOutputTarget = match params.get("output_target") {
                None | Some(Value::Null) => ChatboxOutputTarget::Both,
                Some(val) => serde_json::from_value(val.clone()).map_err(|_| {
                    "send_chatbox.output_target must be 'osc', 'unitext', or 'both'".to_owned()
                })?,
            };
            let overflow_policy: Option<ChatboxOverflowPolicy> = match params.get("overflow_policy")
            {
                None | Some(Value::Null) => None,
                Some(val) => Some(serde_json::from_value(val.clone()).map_err(|_| {
                    "send_chatbox.overflow_policy must be 'block', 'smart_truncate', or 'split'"
                        .to_owned()
                })?),
            };
            let mut out = json!({
                "text": text,
                "translate": translate,
                "output_target": output_target,
            });
            if let Some(lang) = target_language {
                out["target_language"] = json!(lang);
            }
            if let Some(policy) = overflow_policy {
                out["overflow_policy"] = json!(policy);
            }
            Ok((out, None))
        }
        CommandActionKind::ClearUnitext => {
            if !config.features.unitext {
                return Err("UniText feature is disabled in settings".into());
            }
            Ok((json!({}), None))
        }
        CommandActionKind::CreateLearningItem => {
            if !config.features.learning {
                return Err("Learning feature is disabled in settings".into());
            }
            let kind_val = params
                .get("kind")
                .cloned()
                .ok_or_else(|| "create_learning_item.kind is required".to_owned())?;
            let kind: LearningKind = serde_json::from_value(kind_val).map_err(|_| {
                "create_learning_item.kind must be 'word', 'sentence', or 'excerpt'".to_owned()
            })?;
            let text = params
                .get("text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "create_learning_item.text is required".to_owned())?
                .to_owned();
            let selected_text = opt_trimmed(&params, "selected_text");
            let working_text = opt_trimmed(&params, "working_text");
            let translation = opt_trimmed(&params, "translation");
            let source_language = opt_trimmed(&params, "source_language");
            let target_language = opt_trimmed(&params, "target_language");
            let subtitle_id = params.get("subtitle_id").and_then(Value::as_i64);
            if subtitle_id.is_some_and(|id| id <= 0) {
                return Err("create_learning_item.subtitle_id must be a positive integer".into());
            }

            let candidate = CreateLearningItem {
                kind,
                source_text: text.clone(),
                working_text: working_text.clone(),
                selected_text: selected_text.clone(),
                source_translation: translation.clone(),
                source_language: source_language.clone(),
                source_translation_language: target_language.clone(),
                source_subtitle_ids: subtitle_id.into_iter().collect(),
                dictionary_entries: Vec::new(),
            };
            candidate.validate()?;

            let mut out = json!({
                "kind": kind,
                "text": text,
            });
            if let Some(v) = &selected_text {
                out["selected_text"] = json!(v);
            }
            if let Some(v) = &working_text {
                out["working_text"] = json!(v);
            }
            if let Some(v) = &translation {
                out["translation"] = json!(v);
            }
            if let Some(v) = &source_language {
                out["source_language"] = json!(v);
            }
            if let Some(v) = &target_language {
                out["target_language"] = json!(v);
            }
            if let Some(v) = subtitle_id {
                out["subtitle_id"] = json!(v);
            }
            let preview = json!({
                "kind": kind,
                "text": selected_text.as_deref().unwrap_or(&text),
                "context": selected_text.as_ref().map(|_| text.as_str()),
                "translation": translation,
                "source_language": source_language,
                "target_language": target_language,
                "subtitle_id": subtitle_id,
            });
            Ok((out, Some(preview)))
        }
        CommandActionKind::AddAnkiCard => {
            if !config.features.anki {
                return Err("Anki integration is disabled in settings".into());
            }
            let front = params
                .get("front")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "add_anki_card.front is required".to_owned())?
                .to_owned();
            let back = params
                .get("back")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "add_anki_card.back is required".to_owned())?
                .to_owned();
            let context = opt_trimmed(&params, "context");
            let reading = opt_trimmed(&params, "reading");
            let dictionary = opt_trimmed(&params, "dictionary");
            let language = opt_trimmed(&params, "language");
            let deck = opt_trimmed(&params, "deck");
            let model = opt_trimmed(&params, "model");

            let card = CardRequest {
                card_type: None,
                term: front.clone(),
                definition: back.clone(),
                context: context.clone().unwrap_or_default(),
                reading: reading.clone(),
                dictionary: dictionary.clone(),
                language: language.clone(),
                labels: None,
                fill_blank: None,
            };
            card.validate()?;

            let mut out = json!({
                "front": front,
                "back": back,
            });
            if let Some(v) = &context {
                out["context"] = json!(v);
            }
            if let Some(v) = &reading {
                out["reading"] = json!(v);
            }
            if let Some(v) = &dictionary {
                out["dictionary"] = json!(v);
            }
            if let Some(v) = &language {
                out["language"] = json!(v);
            }
            if let Some(v) = &deck {
                out["deck"] = json!(v);
            }
            if let Some(v) = &model {
                out["model"] = json!(v);
            }
            let effective_deck = deck
                .as_deref()
                .unwrap_or(config.anki.deck.as_str())
                .to_owned();
            let effective_model = model
                .as_deref()
                .unwrap_or(config.anki.model.as_str())
                .to_owned();
            let preview = json!({
                "front": front,
                "back": back,
                "reading": reading,
                "context": context,
                "deck": effective_deck,
                "model": effective_model,
            });
            Ok((out, Some(preview)))
        }
        CommandActionKind::RunAutomation => {
            if !config.features.automation {
                return Err("Automation feature is disabled in settings".into());
            }
            let id = params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "run_automation.id is required".to_owned())?;
            Ok((json!({ "id": id }), None))
        }
        CommandActionKind::SetAutomationEnabled => {
            if !config.features.automation {
                return Err("Automation feature is disabled in settings".into());
            }
            let id = params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "set_automation_enabled.id is required".to_owned())?;
            let enabled = params
                .get("enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| "set_automation_enabled.enabled must be a boolean".to_owned())?;
            Ok((json!({ "id": id, "enabled": enabled }), None))
        }
    }
}

pub(super) fn parse_references(raw: Option<&Value>, config: &AppConfig) -> Vec<CommandReference> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        if out.len() >= MAX_REFERENCES {
            break;
        }
        let Some(kind) = item.get("kind").and_then(Value::as_str) else {
            continue;
        };
        match kind {
            "conversation" => {
                let Some(cid) = item
                    .get("conversation_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                if !seen.insert(format!("conv:{cid}")) {
                    continue;
                }
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(cid)
                    .chars()
                    .take(80)
                    .collect();
                out.push(CommandReference::Conversation {
                    conversation_id: cid.to_owned(),
                    title,
                });
            }
            "subtitle" => {
                let Some(cid) = item
                    .get("conversation_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let Some(sid) = item
                    .get("subtitle_id")
                    .and_then(Value::as_i64)
                    .filter(|id| *id > 0)
                else {
                    continue;
                };
                if !seen.insert(format!("sub:{cid}:{sid}")) {
                    continue;
                }
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Subtitle")
                    .chars()
                    .take(100)
                    .collect();
                out.push(CommandReference::Subtitle {
                    conversation_id: cid.to_owned(),
                    subtitle_id: sid,
                    label,
                });
            }
            "learning_item" if config.features.learning => {
                let Some(item_id) = item
                    .get("item_id")
                    .and_then(Value::as_i64)
                    .filter(|id| *id > 0)
                else {
                    continue;
                };
                if !seen.insert(format!("learn:{item_id}")) {
                    continue;
                }
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Learning item")
                    .chars()
                    .take(80)
                    .collect();
                out.push(CommandReference::LearningItem { item_id, label });
            }
            _ => {}
        }
    }
    out
}

/// Validates and enriches an action against live app state / SQLite, attaching confirmation previews.
/// Returns `Ok(true)` if the action is ready, `Ok(false)` if it is a no-op (should be dropped),
/// or `Err(reason)` if validation failed (allowing a self-repair pass).
pub(super) async fn enrich_action_preview(
    state: &Arc<AppState>,
    action: &mut PlannedCommandAction,
) -> Result<bool, String> {
    match action.kind {
        CommandActionKind::UpdateSettings => attach_settings_dry_run_preview(state, action).await,
        CommandActionKind::SendChatbox => attach_chatbox_preview(state, action).await,
        CommandActionKind::RunAutomation => attach_run_automation_preview(state, action).await,
        CommandActionKind::SetAutomationEnabled => {
            attach_toggle_automation_preview(state, action).await
        }
        CommandActionKind::OpenConversation => verify_open_conversation(state, action).await,
        CommandActionKind::OpenSubtitle => verify_open_subtitle(state, action).await,
        CommandActionKind::OpenLearningItem => verify_open_learning_item(state, action).await,
        _ => Ok(true),
    }
}

/// Verifies references against SQLite and drops any hallucinated or stale IDs.
pub(super) async fn verify_references(
    state: &Arc<AppState>,
    refs: Vec<CommandReference>,
) -> Vec<CommandReference> {
    if refs.is_empty() {
        return refs;
    }
    let catalog = state
        .content
        .db_read_call(|db| db.conversation_catalog())
        .await
        .ok();
    let mut verified = Vec::with_capacity(refs.len());
    for item in refs {
        match item {
            CommandReference::Conversation {
                conversation_id,
                title,
            } => {
                if let Some(cat) = &catalog
                    && let Some(found) = cat.conversations.iter().find(|c| c.id == conversation_id)
                {
                    let resolved_title = found
                        .custom_title
                        .as_deref()
                        .or(found.summary_title.as_deref())
                        .or(found.automatic_title.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or(title);
                    verified.push(CommandReference::Conversation {
                        conversation_id,
                        title: resolved_title,
                    });
                }
            }
            CommandReference::Subtitle {
                conversation_id,
                subtitle_id,
                label,
            } => {
                let cid = conversation_id.clone();
                let exists = state
                    .content
                    .db_read_call(move |db| db.conversation_subtitle_context(&cid, subtitle_id, 1))
                    .await
                    .ok()
                    .flatten()
                    .is_some();
                if exists {
                    verified.push(CommandReference::Subtitle {
                        conversation_id,
                        subtitle_id,
                        label,
                    });
                }
            }
            CommandReference::LearningItem { item_id, label } => {
                let exists = state
                    .content
                    .db_read_call(move |db| db.learning_item(item_id))
                    .await
                    .ok()
                    .flatten()
                    .is_some();
                if exists {
                    verified.push(CommandReference::LearningItem { item_id, label });
                }
            }
        }
    }
    verified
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

async fn attach_chatbox_preview(
    state: &Arc<AppState>,
    action: &mut PlannedCommandAction,
) -> Result<bool, String> {
    let (compose, preview) = compose_and_preview_chatbox(state, action.params.clone())
        .await
        .map_err(|err| format!("{}: {}", err.code, err.detail))?;
    if !preview.sendable {
        return Err(format!(
            "Chatbox message exceeds the character limit ({}/{}) under the current overflow policy",
            preview.char_count,
            preview.limit.unwrap_or(crate::chatbox::CHATBOX_LIMIT)
        ));
    }
    action.preview = Some(json!({
        "rendered_text": preview.text,
        "original": compose.original,
        "translation": compose.translation,
        "target_language": compose.target_language,
        "output_target": compose.output_target,
        "char_count": preview.char_count,
        "limit": preview.limit,
        "over_limit": preview.over_limit,
        "truncated": preview.truncated,
        "chunk_count": preview.chunks.len(),
    }));
    // Cache the exact composed payload so confirming sends the exact previewed text/translation.
    if let Ok(composed_val) = serde_json::to_value(&compose) {
        action.params["composed"] = composed_val;
    }
    Ok(true)
}

async fn attach_run_automation_preview(
    state: &Arc<AppState>,
    action: &mut PlannedCommandAction,
) -> Result<bool, String> {
    let id = action
        .params
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "run_automation.id is missing".to_owned())?
        .to_owned();
    let lookup_id = id.clone();
    let rule = state
        .content
        .db_read_call(move |db| db.get_automation(&lookup_id))
        .await
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Automation '{id}' was not found"))?;
    action.preview = Some(json!({
        "id": rule.id,
        "name": rule.name,
        "icon": rule.icon,
        "color": rule.color,
        "enabled": rule.enabled,
    }));
    Ok(true)
}

async fn attach_toggle_automation_preview(
    state: &Arc<AppState>,
    action: &mut PlannedCommandAction,
) -> Result<bool, String> {
    let id = action
        .params
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "set_automation_enabled.id is missing".to_owned())?
        .to_owned();
    let target_enabled = action
        .params
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "set_automation_enabled.enabled is missing".to_owned())?;
    let lookup_id = id.clone();
    let rule = state
        .content
        .db_read_call(move |db| db.get_automation(&lookup_id))
        .await
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Automation '{id}' was not found"))?;
    if rule.enabled == target_enabled {
        return Ok(false);
    }
    action.preview = Some(json!({
        "id": rule.id,
        "name": rule.name,
        "current_enabled": rule.enabled,
        "enabled": target_enabled,
    }));
    Ok(true)
}

async fn verify_open_conversation(
    state: &Arc<AppState>,
    action: &PlannedCommandAction,
) -> Result<bool, String> {
    let cid = action
        .params
        .get("conversation_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "open_conversation.conversation_id is missing".to_owned())?;
    let catalog = state
        .content
        .db_read_call(|db| db.conversation_catalog())
        .await
        .map_err(|err| err.to_string())?;
    if catalog.conversations.iter().any(|c| c.id == cid) {
        Ok(true)
    } else {
        Err(format!("Conversation '{cid}' was not found"))
    }
}

async fn verify_open_subtitle(
    state: &Arc<AppState>,
    action: &PlannedCommandAction,
) -> Result<bool, String> {
    let cid = action
        .params
        .get("conversation_id")
        .and_then(Value::as_str)
        .ok_or_else(|| "open_subtitle.conversation_id is missing".to_owned())?
        .to_owned();
    let sid = action
        .params
        .get("subtitle_id")
        .and_then(Value::as_i64)
        .ok_or_else(|| "open_subtitle.subtitle_id is missing".to_owned())?;
    let cid_lookup = cid.clone();
    let exists = state
        .content
        .db_read_call(move |db| db.conversation_subtitle_context(&cid_lookup, sid, 1))
        .await
        .map_err(|err| err.to_string())?
        .is_some();
    if exists {
        Ok(true)
    } else {
        Err(format!(
            "Subtitle {sid} in conversation '{cid}' was not found"
        ))
    }
}

async fn verify_open_learning_item(
    state: &Arc<AppState>,
    action: &PlannedCommandAction,
) -> Result<bool, String> {
    let item_id = action
        .params
        .get("item_id")
        .and_then(Value::as_i64)
        .ok_or_else(|| "open_learning_item.item_id is missing".to_owned())?;
    let exists = state
        .content
        .db_read_call(move |db| db.learning_item(item_id))
        .await
        .map_err(|err| err.to_string())?
        .is_some();
    if exists {
        Ok(true)
    } else {
        Err(format!("Learning item {item_id} was not found"))
    }
}

fn extract_settings_patch(params: &Value) -> Option<Value> {
    let parse_obj = |val: &Value| -> Option<Value> {
        if val.as_object().is_some_and(|map| !map.is_empty()) {
            return Some(val.clone());
        }
        if let Some(raw_str) = val.as_str()
            && let Ok(parsed) = serde_json::from_str::<Value>(raw_str)
            && parsed.as_object().is_some_and(|map| !map.is_empty())
        {
            return Some(parsed);
        }
        None
    };

    // 1. Canonical `params.patch` (or stringified JSON in `params.patch`).
    if let Some(patch_val) = params.get("patch") {
        return parse_obj(patch_val);
    }
    // 2. Common LLM alias wrappers (`settings`, `changes`, `updates`).
    for alias in ["settings", "changes", "updates"] {
        if let Some(candidate) = params.get(alias).and_then(parse_obj) {
            return Some(candidate);
        }
    }
    // 3. Unwrapped settings object placed directly inside `params` (e.g. `{"translation":{"mode":"automatic"}}`).
    if let Some(map) = params.as_object() {
        let mut unwrapped = serde_json::Map::new();
        for (key, value) in map {
            if matches!(key.as_str(), "expected_revision" | "dry_run") {
                continue;
            }
            unwrapped.insert(key.clone(), value.clone());
        }
        if !unwrapped.is_empty() {
            return Some(Value::Object(unwrapped));
        }
    }
    None
}

fn opt_trimmed(params: &Value, key: &str) -> Option<String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
