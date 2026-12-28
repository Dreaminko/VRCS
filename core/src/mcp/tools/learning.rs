use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::anki as anki_service;
use crate::config::FeatureKey;
use crate::db::db_call;
use crate::learning::{CreateLearningItem, LearningKind, LearningStatus};
use crate::models::CardRequest;
use crate::runtime::AppState;

use super::super::settings_patch::McpToolError;
use super::{PermissionGroup, ToolSpec, parse_args};

pub(super) const SPECS: &[ToolSpec] = &[
    ToolSpec {
        name: "vrcs_lookup_dictionary",
        group: PermissionGroup::Read,
        feature: Some(FeatureKey::Learning),
        description: "Look up a word or phrase in imported Yomitan and built-in VRCS dictionaries.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["term"],
                "properties": {
                    "term": { "type": "string", "minLength": 1, "maxLength": 120 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 32, "default": 10 }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_list_learning_items",
        group: PermissionGroup::Read,
        feature: Some(FeatureKey::Learning),
        description: "List saved VRCS language learning items.",
        read_only: true,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["collected", "analyzed", "card_draft", "exported", "archived"] },
                    "kind": { "type": "string", "enum": ["word", "sentence", "excerpt"] },
                    "query": { "type": "string", "maxLength": 200 },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 50 }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_create_learning_item",
        group: PermissionGroup::LearningWrite,
        feature: Some(FeatureKey::Learning),
        description: "Create a VRCS language learning item, optionally linked to source subtitle IDs.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["kind", "text"],
                "properties": {
                    "kind": { "type": "string", "enum": ["word", "sentence", "excerpt"] },
                    "text": { "type": "string", "minLength": 1, "maxLength": 20000 },
                    "selected_text": { "type": "string", "maxLength": 2000 },
                    "working_text": { "type": "string", "maxLength": 20000 },
                    "translation": { "type": "string", "maxLength": 20000 },
                    "source_language": { "type": "string", "maxLength": 35 },
                    "target_language": { "type": "string", "maxLength": 35 },
                    "subtitle_id": { "type": "integer", "minimum": 1 }
                },
                "additionalProperties": false
            })
        },
    },
    ToolSpec {
        name: "vrcs_add_anki_card",
        group: PermissionGroup::LearningWrite,
        feature: Some(FeatureKey::Anki),
        description: "Create an Anki flashcard via AnkiConnect using configured or specified deck/model.",
        read_only: false,
        destructive: false,
        open_world: false,
        schema: || {
            json!({
                "type": "object",
                "required": ["front", "back"],
                "properties": {
                    "front": { "type": "string", "minLength": 1, "maxLength": 5000 },
                    "back": { "type": "string", "minLength": 1, "maxLength": 20000 },
                    "context": { "type": "string", "maxLength": 20000 },
                    "reading": { "type": "string", "maxLength": 500 },
                    "dictionary": { "type": "string", "maxLength": 500 },
                    "language": { "type": "string", "maxLength": 35 },
                    "deck": { "type": "string", "maxLength": 200 },
                    "model": { "type": "string", "maxLength": 200 }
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
        "vrcs_lookup_dictionary" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                term: String,
                limit: Option<u32>,
            }
            let input: Args = parse_args(args)?;
            let term = input.term.trim().to_owned();
            let len = term.chars().count();
            if len == 0 || len > 120 {
                return Err(McpToolError::new(
                    "dictionary.invalid_query",
                    "term must contain 1 to 120 characters",
                ));
            }
            let limit = input.limit.unwrap_or(10).clamp(1, 32);
            let entries = state
                .content
                .db_read_call(move |db| db.lookup(&term, limit))
                .await
                .map_err(|error| {
                    McpToolError::new("dictionary.lookup_failed", error.to_string())
                })?;
            Ok(json!({ "entries": entries }))
        }
        "vrcs_list_learning_items" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                status: Option<LearningStatus>,
                kind: Option<LearningKind>,
                query: Option<String>,
                limit: Option<u32>,
            }
            let input: Args = parse_args(args)?;
            let limit = input.limit.unwrap_or(50).clamp(1, 100);
            let query = input
                .query
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let items = state
                .content
                .db_read_call(move |db| {
                    db.learning_items_filtered(
                        limit,
                        None,
                        input.status,
                        input.kind,
                        query.as_deref(),
                    )
                })
                .await
                .map_err(|error| McpToolError::new("mcp.db_error", error.to_string()))?;
            Ok(json!({ "items": items }))
        }
        "vrcs_create_learning_item" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                kind: LearningKind,
                text: String,
                selected_text: Option<String>,
                working_text: Option<String>,
                translation: Option<String>,
                source_language: Option<String>,
                target_language: Option<String>,
                subtitle_id: Option<i64>,
            }
            let input: Args = parse_args(args)?;
            let create = CreateLearningItem {
                kind: input.kind,
                source_text: input.text,
                working_text: input.working_text,
                selected_text: input.selected_text,
                source_translation: input.translation,
                source_language: input.source_language,
                source_translation_language: input.target_language,
                source_subtitle_ids: input.subtitle_id.into_iter().collect(),
                dictionary_entries: Vec::new(),
            };
            create
                .validate()
                .map_err(|detail| McpToolError::new("learning.invalid_item", detail))?;
            let db = Arc::clone(&state.content.db);
            let item = db_call(db, move |db| db.create_learning_item(create))
                .await
                .map_err(|error| McpToolError::new("mcp.db_error", error.to_string()))?;
            Ok(json!(item))
        }
        "vrcs_add_anki_card" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Args {
                front: String,
                back: String,
                context: Option<String>,
                reading: Option<String>,
                dictionary: Option<String>,
                language: Option<String>,
                deck: Option<String>,
                model: Option<String>,
            }
            let input: Args = parse_args(args)?;
            let card = CardRequest {
                card_type: None,
                term: input.front,
                definition: input.back,
                context: input.context.unwrap_or_default(),
                reading: input.reading,
                dictionary: input.dictionary,
                language: input.language,
                labels: None,
                fill_blank: None,
            };
            card.validate()
                .map_err(|detail| McpToolError::new("anki.card_invalid", detail))?;
            let mut anki_cfg = state
                .config
                .config
                .read()
                .expect("config lock")
                .anki
                .clone();
            if let Some(deck) = input.deck.filter(|s| !s.trim().is_empty()) {
                anki_cfg.deck = deck;
            }
            if let Some(model) = input.model.filter(|s| !s.trim().is_empty()) {
                anki_cfg.model = model;
            }
            let mut features = state.config.features_tx.subscribe();
            let ruby = Some(Arc::clone(&state.config.ruby_service));
            let note_id = anki_service::create_card_with_ruby(
                &state.integrations.http,
                &card,
                &anki_cfg,
                ruby,
                async move {
                    let _ = features.wait_for(|f| !f.anki).await;
                },
            )
            .await
            .map_err(|e| McpToolError::new(format!("anki.{}", e.code), e.message))?;
            Ok(json!({ "note_id": note_id }))
        }
        _ => Err(McpToolError::new(
            "mcp.tool_not_found",
            format!("Unknown tool: {name}"),
        )),
    }
}
