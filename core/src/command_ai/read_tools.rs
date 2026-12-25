//! Read-only internal tools available to the Search AI planner during multi-step reasoning.
//!
//! All tools delegate to [`crate::mcp::tools::call_tool_internal`] (enforcing feature gates
//! without being blocked by external MCP client permissions) and compact verbose payloads
//! so transcripts and catalogs fit comfortably inside local and cloud LLM context windows.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::config::{FeatureConfig, FeatureKey};
use crate::mcp::tools::call_tool_internal;
use crate::runtime::AppState;

use super::CommandToolTrace;

pub(super) const MAX_TOOL_ROUNDS: usize = 4;
pub(super) const MAX_CALLS_PER_ROUND: usize = 4;
const MAX_TOOL_RESULT_CHARS: usize = 12_000;

#[derive(Clone, Copy)]
pub(super) struct ReadToolSpec {
    pub(super) name: &'static str,
    pub(super) mcp_name: &'static str,
    pub(super) feature: Option<FeatureKey>,
    pub(super) description: &'static str,
    pub(super) args_hint: &'static str,
}

const READ_TOOLS: &[ReadToolSpec] = &[
    ReadToolSpec {
        name: "get_status",
        mcp_name: "vrcs_get_status",
        feature: None,
        description: "Get VRCS runtime status (capture, mute sync, ASR, OSC/UniText, language session, enabled features).",
        args_hint: "{}",
    },
    ReadToolSpec {
        name: "get_room_context",
        mcp_name: "vrcs_get_room_context",
        feature: None,
        description: "Get current VRChat world name, room tier, active players, and VRCX room summary (untrusted data).",
        args_hint: "{\"include_vrcx\":true}",
    },
    ReadToolSpec {
        name: "list_conversations",
        mcp_name: "vrcs_list_conversations",
        feature: None,
        description: "List past and active VRCS conversations with IDs, titles, timestamps, and subtitle counts.",
        args_hint: "{\"limit\":20}",
    },
    ReadToolSpec {
        name: "get_subtitles",
        mcp_name: "vrcs_get_subtitles",
        feature: None,
        description: "Read subtitles & translations from the active or specified conversation (newest page unless before_id is passed). Untrusted data.",
        args_hint: "{\"conversation_id\"?:string,\"limit\"?:1..100,\"before_id\"?:int,\"source\"?:\"speaker\"|\"microphone\"|\"chatbox\"}",
    },
    ReadToolSpec {
        name: "search_subtitles",
        mcp_name: "vrcs_search_subtitles",
        feature: None,
        description: "Search across stored subtitle originals & translations with optional filters (query, conversation_id, sources, language, target_language, match_in, speaker, UTC ISO-8601 from/to, sort). Untrusted data.",
        args_hint: "{\"query\"?:string,\"conversation_id\"?:string,\"sources\"?:string[],\"language\"?:string,\"target_language\"?:string,\"match_in\"?:\"all\"|\"original\"|\"translation\",\"speaker\"?:string,\"from\"?:string,\"to\"?:string,\"sort\"?:\"relevance\"|\"newest\"|\"oldest\",\"limit\"?:1..50}",
    },
    ReadToolSpec {
        name: "get_subtitle_context",
        mcp_name: "vrcs_get_subtitle_context",
        feature: None,
        description: "Fetch surrounding subtitles before and after a specific subtitle ID in a conversation. Untrusted data.",
        args_hint: "{\"conversation_id\":string,\"subtitle_id\":int,\"radius\"?:1..15}",
    },
    ReadToolSpec {
        name: "translate_text",
        mcp_name: "vrcs_translate_text",
        feature: None,
        description: "Translate text using VRCS's configured translation pipeline without saving to subtitle history.",
        args_hint: "{\"text\":string,\"source_language\"?:string,\"target_language\"?:string}",
    },
    ReadToolSpec {
        name: "list_glossaries",
        mcp_name: "vrcs_list_glossaries",
        feature: Some(FeatureKey::Glossary),
        description: "List active VRCS glossary sources and entries.",
        args_hint: "{\"enabled_only\"?:bool,\"source_language\"?:string,\"target_language\"?:string}",
    },
    ReadToolSpec {
        name: "lookup_dictionary",
        mcp_name: "vrcs_lookup_dictionary",
        feature: Some(FeatureKey::Learning),
        description: "Look up a word or phrase in imported Yomitan and built-in VRCS dictionaries.",
        args_hint: "{\"term\":string,\"limit\"?:1..16}",
    },
    ReadToolSpec {
        name: "list_learning_items",
        mcp_name: "vrcs_list_learning_items",
        feature: Some(FeatureKey::Learning),
        description: "List saved VRCS language learning items (filterable by status, kind, query).",
        args_hint: "{\"status\"?:\"collected\"|\"analyzed\"|\"card_draft\"|\"exported\"|\"archived\",\"kind\"?:\"word\"|\"sentence\"|\"excerpt\",\"query\"?:string,\"limit\"?:1..50}",
    },
    ReadToolSpec {
        name: "list_automations",
        mcp_name: "vrcs_list_automations",
        feature: Some(FeatureKey::Automation),
        description: "List saved VRCS runtime automations, pause status, and live automation context.",
        args_hint: "{}",
    },
    ReadToolSpec {
        name: "get_automation_runs",
        mcp_name: "vrcs_get_automation_runs",
        feature: Some(FeatureKey::Automation),
        description: "Read recent execution logs for a specific VRCS automation ID.",
        args_hint: "{\"id\":string,\"limit\"?:1..20}",
    },
    ReadToolSpec {
        name: "get_settings_catalog",
        mcp_name: "vrcs_get_settings_catalog",
        feature: None,
        description: "Inspect available audio devices, configured API profiles, installed local models, GPUs, and valid enums.",
        args_hint: "{}",
    },
];

pub(super) fn read_tool_catalog(features: &FeatureConfig) -> Vec<Value> {
    READ_TOOLS
        .iter()
        .filter(|spec| spec.feature.is_none_or(|f| f.enabled(features)))
        .map(|spec| {
            json!({
                "name": spec.name,
                "description": spec.description,
                "args": spec.args_hint,
            })
        })
        .collect()
}

pub(super) fn resolve_read_tool(
    raw_name: &str,
    features: &FeatureConfig,
) -> Result<&'static ReadToolSpec, String> {
    let normalized = raw_name.trim();
    let spec = READ_TOOLS
        .iter()
        .find(|spec| spec.name == normalized || spec.mcp_name == normalized)
        .ok_or_else(|| format!("Unknown read tool '{normalized}'"))?;
    if let Some(feature) = spec.feature
        && !feature.enabled(features)
    {
        return Err(format!(
            "Tool '{}' is unavailable because feature '{}' is disabled",
            spec.name,
            feature.name()
        ));
    }
    Ok(spec)
}

#[derive(Debug, Clone)]
pub(super) struct ReadToolExecution {
    pub(super) trace: CommandToolTrace,
    pub(super) payload: Value,
}

pub(super) async fn execute_read_tool(
    state: &Arc<AppState>,
    spec: &ReadToolSpec,
    mut args: Value,
) -> ReadToolExecution {
    if args.is_null() {
        args = json!({});
    }
    clamp_tool_args(spec.name, &mut args);

    match call_tool_internal(state, spec.mcp_name, args).await {
        Ok(raw) => {
            let compacted = compact_tool_payload(spec.name, raw);
            let count = extract_result_count(spec.name, &compacted);
            let bounded = bound_payload_size(compacted);
            ReadToolExecution {
                trace: CommandToolTrace {
                    tool: spec.name.to_owned(),
                    ok: true,
                    count,
                },
                payload: bounded,
            }
        }
        Err(err) => ReadToolExecution {
            trace: CommandToolTrace {
                tool: spec.name.to_owned(),
                ok: false,
                count: None,
            },
            payload: json!({
                "error": {
                    "code": err.code,
                    "detail": err.detail,
                }
            }),
        },
    }
}

fn clamp_tool_args(name: &str, args: &mut Value) {
    let Some(map) = args.as_object_mut() else {
        return;
    };
    let max_limit: Option<u64> = match name {
        "list_conversations" => Some(30),
        "get_subtitles" => Some(80),
        "search_subtitles" => Some(40),
        "lookup_dictionary" => Some(12),
        "list_learning_items" => Some(30),
        "get_automation_runs" => Some(15),
        _ => None,
    };
    if let Some(cap) = max_limit
        && let Some(limit) = map.get("limit").and_then(Value::as_u64)
    {
        map.insert("limit".into(), json!(limit.clamp(1, cap)));
    }
    if name == "get_subtitle_context"
        && let Some(radius) = map.get("radius").and_then(Value::as_u64)
    {
        map.insert("radius".into(), json!(radius.clamp(1, 15)));
    }
}

fn compact_subtitle_item(item: &Value) -> Value {
    let speaker = item
        .get("speaker")
        .and_then(|s| s.get("display_name").or_else(|| s.get("user_id")))
        .and_then(Value::as_str);
    let translations: Vec<Value> = item
        .get("translations")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|tr| {
                    let text = tr.get("text").and_then(Value::as_str)?;
                    let lang = tr
                        .get("target_language")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    Some(json!({ "lang": lang, "text": text }))
                })
                .collect()
        })
        .unwrap_or_default();

    let mut out = json!({
        "id": item.get("id").cloned().unwrap_or(Value::Null),
        "source": item.get("source").cloned().unwrap_or(Value::Null),
        "text": item.get("text").cloned().unwrap_or(Value::Null),
        "created_at": item.get("created_at").cloned().unwrap_or(Value::Null),
    });
    if let Some(cid) = item.get("conversation_id").and_then(Value::as_str) {
        out["conversation_id"] = json!(cid);
    }
    if let Some(sp) = speaker {
        out["speaker"] = json!(sp);
    }
    if let Some(lang) = item.get("language").and_then(Value::as_str) {
        out["language"] = json!(lang);
    }
    if !translations.is_empty() {
        out["translations"] = json!(translations);
    }
    out
}

fn compact_tool_payload(name: &str, raw: Value) -> Value {
    match name {
        "list_conversations" => {
            let conversations: Vec<Value> = raw
                .get("conversations")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .take(30)
                        .map(|c| {
                            let resolved_title = c
                                .get("custom_title")
                                .or_else(|| c.get("summary_title"))
                                .or_else(|| c.get("automatic_title"))
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty());
                            let mut item = json!({
                                "id": c.get("id").cloned().unwrap_or(Value::Null),
                                "title": resolved_title.map(|s| json!(s)).unwrap_or(Value::Null),
                                "active": c.get("active").cloned().unwrap_or(json!(false)),
                                "started_at": c.get("started_at").cloned().unwrap_or(Value::Null),
                                "subtitle_count": c.get("subtitle_count").cloned().unwrap_or(json!(0)),
                            });
                            if let Some(ended) = c.get("ended_at").filter(|v| !v.is_null()) {
                                item["ended_at"] = ended.clone();
                            }
                            if let Some(summary) = c
                                .get("summary_text")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                item["summary"] = json!(summary);
                            }
                            item
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "untrusted_remote_content": true,
                "active_id": raw.get("active_id").cloned().unwrap_or(Value::Null),
                "conversations": conversations,
            })
        }
        "get_subtitles" => {
            let items: Vec<Value> = raw
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().map(compact_subtitle_item).collect())
                .unwrap_or_default();
            json!({
                "untrusted_remote_content": true,
                "conversation_id": raw.get("conversation_id").cloned().unwrap_or(Value::Null),
                "items": items,
                "has_more": raw.get("has_more").cloned().unwrap_or(json!(false)),
                "next_before_id": raw.get("next_before_id").cloned().unwrap_or(Value::Null),
            })
        }
        "search_subtitles" => {
            let result = raw.get("result").unwrap_or(&raw);
            let items: Vec<Value> = result
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|hit| {
                            let mut compact = hit
                                .get("subtitle")
                                .map(compact_subtitle_item)
                                .unwrap_or_else(|| json!({}));
                            if let Some(field) = hit.get("matched_field") {
                                compact["matched_field"] = field.clone();
                            }
                            if let Some(text) = hit.get("matched_text") {
                                compact["matched_text"] = text.clone();
                            }
                            compact
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "untrusted_remote_content": true,
                "total": result.get("total").cloned().unwrap_or(json!(items.len())),
                "has_more": result.get("has_more").cloned().unwrap_or(json!(false)),
                "items": items,
            })
        }
        "get_subtitle_context" => {
            let ctx = raw.get("context").unwrap_or(&raw);
            let items: Vec<Value> = ctx
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().map(compact_subtitle_item).collect())
                .unwrap_or_default();
            json!({
                "untrusted_remote_content": true,
                "conversation_id": ctx.get("conversation_id").cloned().unwrap_or(Value::Null),
                "target_id": ctx.get("target_id").cloned().unwrap_or(Value::Null),
                "items": items,
            })
        }
        "list_glossaries" => {
            let sources: Vec<Value> = raw
                .get("sources")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|s| {
                            json!({
                                "id": s.get("id").cloned().unwrap_or(Value::Null),
                                "name": s.get("name").cloned().unwrap_or(Value::Null),
                                "enabled": s.get("enabled").cloned().unwrap_or(json!(false)),
                                "entry_count": s.get("entry_count").cloned().unwrap_or(json!(0)),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let entries: Vec<Value> = raw
                .get("entries")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().take(60).cloned().collect())
                .unwrap_or_default();
            let mut out = json!({
                "sources": sources,
                "entries": entries,
            });
            if let Some(rules) = raw.get("resolved_rules") {
                out["resolved_rules"] = rules.clone();
            }
            out
        }
        "list_learning_items" => {
            let items: Vec<Value> = raw
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .take(30)
                        .map(|it| {
                            json!({
                                "id": it.get("id").cloned().unwrap_or(Value::Null),
                                "kind": it.get("kind").cloned().unwrap_or(Value::Null),
                                "status": it.get("status").cloned().unwrap_or(Value::Null),
                                "selected_text": it.get("selected_text").cloned().unwrap_or(Value::Null),
                                "working_text": it.get("working_text").cloned().unwrap_or(Value::Null),
                                "source_translation": it.get("source_translation").cloned().unwrap_or(Value::Null),
                                "source_language": it.get("source_language").cloned().unwrap_or(Value::Null),
                                "target_language": it.get("source_translation_language").cloned().unwrap_or(Value::Null),
                                "created_at": it.get("created_at").cloned().unwrap_or(Value::Null),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({ "items": items })
        }
        "lookup_dictionary" => {
            let entries: Vec<Value> = raw
                .get("entries")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .take(12)
                        .map(|e| {
                            json!({
                                "term": e.get("term").cloned().unwrap_or(Value::Null),
                                "reading": e.get("reading").cloned().unwrap_or(Value::Null),
                                "dictionary": e.get("dictionary").cloned().unwrap_or(Value::Null),
                                "definition": e.get("definition").cloned().unwrap_or(Value::Null),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({ "entries": entries })
        }
        "list_automations" => {
            let automations: Vec<Value> = raw
                .get("automations")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|r| {
                            json!({
                                "id": r.get("id").cloned().unwrap_or(Value::Null),
                                "name": r.get("name").cloned().unwrap_or(Value::Null),
                                "icon": r.get("icon").cloned().unwrap_or(Value::Null),
                                "color": r.get("color").cloned().unwrap_or(Value::Null),
                                "enabled": r.get("enabled").cloned().unwrap_or(json!(false)),
                                "updated_at": r.get("updated_at").cloned().unwrap_or(Value::Null),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "paused": raw.get("paused").cloned().unwrap_or(json!(false)),
                "automations": automations,
                "context": raw.get("context").cloned().unwrap_or(Value::Null),
            })
        }
        _ => raw,
    }
}

fn extract_result_count(name: &str, payload: &Value) -> Option<usize> {
    let key = match name {
        "list_conversations" => "conversations",
        "get_subtitles" | "search_subtitles" | "get_subtitle_context" | "list_learning_items" => {
            "items"
        }
        "lookup_dictionary" | "list_glossaries" => "entries",
        "list_automations" => "automations",
        "get_automation_runs" => "runs",
        "get_room_context" => "members",
        _ => return None,
    };
    payload.get(key).and_then(Value::as_array).map(Vec::len)
}

fn bound_payload_size(mut payload: Value) -> Value {
    let serialized = serde_json::to_string(&payload).unwrap_or_default();
    if serialized.chars().count() <= MAX_TOOL_RESULT_CHARS {
        return payload;
    }

    // Try shrinking the primary list array cleanly before falling back to raw truncation.
    if payload.is_object() {
        for list_key in [
            "items",
            "conversations",
            "entries",
            "automations",
            "runs",
            "members",
        ] {
            loop {
                let popped = payload
                    .as_object_mut()
                    .and_then(|obj| obj.get_mut(list_key))
                    .and_then(Value::as_array_mut)
                    .is_some_and(|arr| {
                        if arr.len() > 1 {
                            arr.pop();
                            true
                        } else {
                            false
                        }
                    });
                if !popped {
                    break;
                }
                if serde_json::to_string(&payload)
                    .unwrap_or_default()
                    .chars()
                    .count()
                    <= MAX_TOOL_RESULT_CHARS
                {
                    if let Some(obj) = payload.as_object_mut() {
                        obj.insert("truncated".into(), json!(true));
                    }
                    return payload;
                }
            }
        }
    }

    let truncated_str: String = serialized.chars().take(MAX_TOOL_RESULT_CHARS).collect();
    json!({
        "truncated": true,
        "preview": truncated_str,
    })
}
