use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{Json, Router, routing::post};
use serde_json::{Value, json};

use crate::config::{
    ApiAuthMode, ApiProfile, AppConfig, LanguagePreset, ModelBinding, TranslationBackend,
};
use crate::models::{SpeakerIdentity, Subtitle, SubtitleTranslation, now_iso8601};
use crate::providers::{CAPABILITY_TEXT_GENERATION, OPENAI_COMPATIBLE_PROVIDER};

use super::prompt::{ModelStep, build_base_input, extract_partial_reply, parse_model_step};
use super::read_tools::{read_tool_catalog, resolve_read_tool};
use super::{
    CommandActionKind, CommandHistoryTurn, CommandPlanRequest, CommandPlanStreamEvent,
    CommandReference, plan, plan_with_events,
};

#[test]
fn read_only_actions_skip_confirmation_and_write_actions_require_it() {
    for kind in [
        CommandActionKind::NavigatePage,
        CommandActionKind::NavigateSettings,
        CommandActionKind::ToggleChatbox,
        CommandActionKind::EnterCompact,
        CommandActionKind::OpenConversation,
        CommandActionKind::OpenSubtitle,
        CommandActionKind::OpenLearningItem,
    ] {
        assert!(!kind.requires_confirmation());
        assert!(!kind.is_backend_executable());
    }
    for kind in [
        CommandActionKind::SetCapture,
        CommandActionKind::NewConversation,
        CommandActionKind::ApplyLanguagePreset,
        CommandActionKind::UpdateSettings,
        CommandActionKind::SendChatbox,
        CommandActionKind::ClearUnitext,
        CommandActionKind::CreateLearningItem,
        CommandActionKind::AddAnkiCard,
        CommandActionKind::RunAutomation,
        CommandActionKind::SetAutomationEnabled,
    ] {
        assert!(kind.requires_confirmation());
        assert!(kind.is_backend_executable());
    }
}

#[test]
fn parse_model_step_accepts_navigation_and_enforces_feature_gates() {
    let mut config = AppConfig::default();
    config.features.learning = false;
    config.features.automation = false;
    config.features.anki = false;
    config.features.unitext = false;

    let ok = parse_model_step(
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
        true,
    )
    .unwrap();
    let ModelStep::Final(plan) = ok else {
        panic!("expected final plan");
    };
    let action = plan.action.unwrap();
    assert_eq!(action.kind, CommandActionKind::NavigateSettings);
    assert!(!action.requires_confirmation);
    assert_eq!(action.params["category"], "translation");

    for gated_action in [
        json!({ "kind": "navigate_page", "params": { "page": "learning" } }),
        json!({ "kind": "open_learning_item", "params": { "item_id": 1 } }),
        json!({ "kind": "create_learning_item", "params": { "kind": "word", "text": "猫" } }),
        json!({ "kind": "add_anki_card", "params": { "front": "猫", "back": "cat" } }),
        json!({ "kind": "run_automation", "params": { "id": "auto-1" } }),
        json!({ "kind": "set_automation_enabled", "params": { "id": "auto-1", "enabled": true } }),
        json!({ "kind": "clear_unitext", "params": {} }),
    ] {
        let res = parse_model_step(
            Some(json!({ "reply": "test", "action": gated_action })),
            "",
            &config,
            true,
        );
        assert!(res.is_err(), "expected feature-gated action to fail");
    }
}

#[test]
fn parse_model_step_handles_tool_calls_and_enforces_tool_budget() {
    let mut config = AppConfig::default();
    config.features.learning = false;

    // Both short and vrcs_-prefixed names resolve cleanly.
    let step = parse_model_step(
        Some(json!({
            "tool_calls": [
                { "name": "list_conversations", "args": { "limit": 10 } },
                { "name": "vrcs_get_subtitles", "args": { "limit": 20 } }
            ]
        })),
        "",
        &config,
        true,
    )
    .unwrap();
    let ModelStep::ToolCalls(calls) = step else {
        panic!("expected tool calls");
    };
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].name, "list_conversations");
    assert_eq!(calls[1].name, "get_subtitles");

    // Disabled feature tools are rejected.
    let disabled = parse_model_step(
        Some(json!({
            "tool_calls": [{ "name": "lookup_dictionary", "args": { "term": "猫" } }]
        })),
        "",
        &config,
        true,
    );
    assert!(disabled.is_err());

    // Tool calls are rejected when allow_tools == false.
    let exhausted = parse_model_step(
        Some(json!({
            "tool_calls": [{ "name": "get_status", "args": {} }]
        })),
        "",
        &config,
        false,
    );
    assert!(exhausted.is_err());
}

#[test]
fn parse_model_step_enriches_learning_anki_and_preset_previews_and_references() {
    let mut config = AppConfig::default();
    config.features.learning = true;
    config.features.anki = true;
    config.anki.deck = "VRChat JP".into();
    config.anki.model = "Basic".into();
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

    // Preset preview
    let ModelStep::Final(parsed) = parse_model_step(
        Some(json!({
            "reply": "将切换到日语房间预设",
            "action": {
                "kind": "apply_language_preset",
                "title": "应用日语房间预设",
                "params": { "preset_id": "jp-room" }
            }
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    let action = parsed.action.unwrap();
    assert!(action.requires_confirmation);
    assert_eq!(action.preview.unwrap()["preset_name"], "日语房间");

    // Learning item preview
    let ModelStep::Final(learning_plan) = parse_model_step(
        Some(json!({
            "reply": "将保存「よろしくお願いします」到学习列表",
            "action": {
                "kind": "create_learning_item",
                "title": "保存学习词条",
                "params": {
                    "kind": "word",
                    "text": "今日はよろしくお願いします",
                    "selected_text": "よろしくお願いします",
                    "translation": "请多多关照",
                    "source_language": "ja",
                    "subtitle_id": 42
                }
            },
            "references": [
                { "kind": "conversation", "conversation_id": "conv-1", "title": "JP Hub" },
                { "kind": "subtitle", "conversation_id": "conv-1", "subtitle_id": 42, "label": "今日はよろしくお願いします" },
                { "kind": "subtitle", "conversation_id": "conv-1", "subtitle_id": 42, "label": "duplicate" }
            ]
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    let learning_action = learning_plan.action.unwrap();
    assert_eq!(learning_action.kind, CommandActionKind::CreateLearningItem);
    assert_eq!(
        learning_action.preview.as_ref().unwrap()["text"],
        "よろしくお願いします"
    );
    assert_eq!(learning_plan.references.len(), 2);
    assert_eq!(
        learning_plan.references[0],
        CommandReference::Conversation {
            conversation_id: "conv-1".into(),
            title: "JP Hub".into(),
        }
    );

    // Anki card preview fills effective deck/model from config
    let ModelStep::Final(anki_plan) = parse_model_step(
        Some(json!({
            "reply": "将创建 Anki 卡片",
            "action": {
                "kind": "add_anki_card",
                "title": "创建 Anki 卡片",
                "params": {
                    "front": "ありがとう",
                    "back": "谢谢"
                }
            }
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    let anki_preview = anki_plan.action.unwrap().preview.unwrap();
    assert_eq!(anki_preview["deck"], "VRChat JP");
    assert_eq!(anki_preview["model"], "Basic");
}

#[test]
fn read_tool_catalog_respects_feature_flags_and_history_formats_cleanly() {
    let mut config = AppConfig::default();
    config.features.learning = false;
    config.features.automation = false;
    config.features.glossary = false;

    let catalog = read_tool_catalog(&config.features);
    let names: Vec<&str> = catalog
        .iter()
        .filter_map(|v| v.get("name").and_then(|n| n.as_str()))
        .collect();
    assert!(names.contains(&"list_conversations"));
    assert!(names.contains(&"get_subtitles"));
    assert!(names.contains(&"search_subtitles"));
    assert!(!names.contains(&"lookup_dictionary"));
    assert!(!names.contains(&"list_automations"));
    assert!(!names.contains(&"list_glossaries"));

    assert!(resolve_read_tool("vrcs_search_subtitles", &config.features).is_ok());
    assert!(resolve_read_tool("list_automations", &config.features).is_err());

    let input = build_base_input(
        "把它存到学习列表",
        &[
            CommandHistoryTurn {
                role: "user".into(),
                content: "刚才那句日语什么意思？".into(),
            },
            CommandHistoryTurn {
                role: "assistant".into(),
                content: "「お疲れ様」是辛苦了的意思。".into(),
            },
        ],
    );
    assert!(input.contains("Recent Search AI session turns:"));
    assert!(input.contains("User command: 把它存到学习列表"));
}

#[tokio::test]
async fn plan_runs_multi_step_read_tools_and_verifies_references_against_db() {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed_second_prompt = Arc::new(tokio::sync::Mutex::new(String::new()));
    let observed_for_route = Arc::clone(&observed_second_prompt);

    let llm_app = Router::new().route(
        "/v1/chat/completions",
        post({
            let calls = Arc::clone(&calls);
            move |Json(body): Json<Value>| {
                let calls = Arc::clone(&calls);
                let observed = Arc::clone(&observed_for_route);
                async move {
                    let idx = calls.fetch_add(1, Ordering::SeqCst);
                    let content = if idx == 0 {
                        json!({
                            "tool_calls": [
                                { "name": "list_conversations", "args": { "limit": 5 } },
                                { "name": "get_subtitles", "args": { "limit": 10 } }
                            ]
                        })
                        .to_string()
                    } else {
                        let prompt_text = body["messages"]
                            .as_array()
                            .and_then(|arr| arr.last())
                            .and_then(|m| m["content"].as_str())
                            .unwrap_or("")
                            .to_owned();
                        *observed.lock().await = prompt_text.clone();
                        // Extract real conversation_id and first subtitle id from tool observations
                        // by locating the JSON values in the observed prompt.
                        let conv_id = extract_json_string_field(&prompt_text, "conversation_id")
                            .unwrap_or_default();
                        let sub_id = extract_first_subtitle_id(&prompt_text).unwrap_or(1);
                        json!({
                            "reply": "刚才你和 Alice 聊了关于抹茶拿铁的话题。",
                            "action": null,
                            "references": [
                                { "kind": "conversation", "conversation_id": conv_id, "title": "fallback" },
                                { "kind": "subtitle", "conversation_id": conv_id, "subtitle_id": sub_id, "label": "抹茶ラテが好きです" },
                                { "kind": "subtitle", "conversation_id": conv_id, "subtitle_id": 999999, "label": "hallucinated" }
                            ]
                        })
                        .to_string()
                    };
                    Json(json!({
                        "choices": [{"finish_reason": "stop", "message": {"content": content}}]
                    }))
                }
            }
        }),
    );

    let llm_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let llm_addr = llm_listener.local_addr().unwrap();
    let llm_server = tokio::spawn(async move { axum::serve(llm_listener, llm_app).await.unwrap() });

    let core_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "mock-llm".into(),
        name: "Mock LLM".into(),
        provider: OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{llm_addr}/v1")),
        auth_mode: ApiAuthMode::None,
        enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
        timeout_ms: 5_000,
        ..Default::default()
    });
    config.model_defaults.text = ModelBinding {
        backend: TranslationBackend::Api,
        profile_id: Some("mock-llm".into()),
        model: "mock-model".into(),
    };
    let config_path = dir.path().join("config.json");
    crate::config::save_config(&config_path, &config).unwrap();

    let handle = crate::start(crate::CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(core_port),
        session_token: Some("search-ai-test-token".into()),
        vad_model_path: Some(dir.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    // Seed two subtitles into the active conversation.
    let (saved_first, saved_second) = {
        let db = Arc::clone(&handle.state.content.db);
        crate::db::db_call(db, |db| {
            let first = db.add_subtitle(&Subtitle {
                id: None,
                conversation_id: None,
                text: "抹茶ラテが好きです".into(),
                speaker: Some(SpeakerIdentity {
                    id: "spk-1".into(),
                    index: 0,
                    display_name: Some("Alice".into()),
                    user_id: None,
                }),
                language: Some("ja".into()),
                started_at: None,
                ended_at: None,
                source: "speaker".into(),
                created_at: now_iso8601(),
                translations: vec![SubtitleTranslation {
                    source_group: None,
                    text: "我喜欢抹茶拿铁".into(),
                    source_language: Some("ja".into()),
                    target_language: "zh-CN".into(),
                    provider: "mock".into(),
                    model: None,
                    created_at: now_iso8601(),
                }],
            })?;
            let second = db.add_subtitle(&Subtitle {
                id: None,
                conversation_id: None,
                text: "我也喜欢".into(),
                speaker: None,
                language: Some("zh-CN".into()),
                started_at: None,
                ended_at: None,
                source: "microphone".into(),
                created_at: now_iso8601(),
                translations: vec![],
            })?;
            Ok((first, second))
        })
        .await
        .unwrap()
    };

    let response = plan(
        &handle.state,
        CommandPlanRequest {
            query: "总结一下刚才的聊天记录".into(),
            locale: Some("zh-CN".into()),
            current_page: Some("live".into()),
            selected_conversation_id: saved_first.conversation_id.clone(),
            history: vec![],
        },
    )
    .await
    .unwrap();

    llm_server.abort();
    handle.shutdown().await.unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let second_prompt = observed_second_prompt.lock().await.clone();
    assert!(second_prompt.contains("untrusted_remote_content"));
    assert!(second_prompt.contains("抹茶ラテが好きです"));
    assert!(second_prompt.contains("Alice"));

    assert_eq!(response.tool_traces.len(), 2);
    assert_eq!(response.tool_traces[0].tool, "list_conversations");
    assert!(response.tool_traces[0].ok);
    assert_eq!(response.tool_traces[0].count, Some(1));
    assert_eq!(response.tool_traces[1].tool, "get_subtitles");
    assert!(response.tool_traces[1].ok);
    assert_eq!(response.tool_traces[1].count, Some(2));

    assert!(response.action.is_none());
    assert!(response.reply.contains("抹茶拿铁"));
    // Hallucinated subtitle id 999999 must be filtered out; only verified conversation + subtitle remain.
    assert_eq!(response.references.len(), 2);
    assert!(matches!(
        &response.references[0],
        CommandReference::Conversation { conversation_id, .. }
            if Some(conversation_id.as_str()) == saved_first.conversation_id.as_deref()
    ));
    let valid_ids = [saved_first.id, saved_second.id];
    assert!(matches!(
        &response.references[1],
        CommandReference::Subtitle { subtitle_id, .. }
            if valid_ids.contains(&Some(*subtitle_id))
    ));
}

fn extract_json_string_field(haystack: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\":\"");
    let start = haystack.find(&needle)? + needle.len();
    let rest = &haystack[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn extract_first_subtitle_id(haystack: &str) -> Option<i64> {
    let items_idx = haystack.find("\"items\":[")?;
    let rest = &haystack[items_idx..];
    let id_idx = rest.find("\"id\":")? + "\"id\":".len();
    let digits: String = rest[id_idx..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

#[test]
fn extract_partial_reply_streams_markdown_and_ignores_tool_calls_or_thinking() {
    assert_eq!(extract_partial_reply(""), None);
    assert_eq!(extract_partial_reply("<think>reasoning..."), None);
    assert_eq!(
        extract_partial_reply("{\"tool_calls\":[{\"name\":\"list_conversations\"}"),
        None
    );
    assert_eq!(
        extract_partial_reply("{\"reply\":\"Hello\\n- **Item 1**"),
        Some("Hello\n- **Item 1**".into())
    );
    // Incomplete trailing escape waits cleanly for next chunk.
    assert_eq!(
        extract_partial_reply("{\"reply\":\"Hi \\"),
        Some("Hi ".into())
    );
    assert_eq!(
        extract_partial_reply(
            "<think>done</think>\n```json\n{\"reply\":\"\\u4f60\\u597d\\uD83D\\uDE00\"}"
        ),
        Some("你好😀".into())
    );
    // Incomplete high surrogate waits cleanly.
    assert_eq!(
        extract_partial_reply("{\"reply\":\"ok \\uD83D"),
        Some("ok ".into())
    );
}

#[test]
fn parse_model_step_normalizes_update_settings_patch_variants_and_empty_noop() {
    let config = AppConfig::default();

    // 1. Direct settings keys inside params (missing `patch` wrapper).
    let ModelStep::Final(unwrapped) = parse_model_step(
        Some(json!({
            "reply": "将开启自动翻译",
            "action": {
                "kind": "update_settings",
                "title": "开启自动翻译",
                "params": {
                    "translation": { "mode": "automatic" }
                }
            }
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    assert_eq!(
        unwrapped.action.unwrap().params,
        json!({ "patch": { "translation": { "mode": "automatic" } } })
    );

    // 2. `patch` lifted from top level of `action` (missing `params` wrapper).
    let ModelStep::Final(lifted) = parse_model_step(
        Some(json!({
            "reply": "将启用 OSC",
            "action": {
                "kind": "update_settings",
                "title": "启用 OSC",
                "patch": { "osc": { "enabled": true } }
            }
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    assert_eq!(
        lifted.action.unwrap().params,
        json!({ "patch": { "osc": { "enabled": true } } })
    );

    // 3. Stringified JSON inside `params.patch`.
    let ModelStep::Final(stringified) = parse_model_step(
        Some(json!({
            "reply": "将关闭自动翻译",
            "action": {
                "kind": "update_settings",
                "title": "关闭自动翻译",
                "params": {
                    "patch": "{\"translation\":{\"mode\":\"disabled\"}}"
                }
            }
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    assert_eq!(
        stringified.action.unwrap().params,
        json!({ "patch": { "translation": { "mode": "disabled" } } })
    );

    // 4. Explicit empty `patch: {}` with a reply cleanly degrades to a reply-only no-op.
    let ModelStep::Final(noop) = parse_model_step(
        Some(json!({
            "reply": "当前已是自动翻译模式，无需修改。",
            "action": {
                "kind": "update_settings",
                "title": "更新设置",
                "params": { "patch": {} }
            }
        })),
        "",
        &config,
        true,
    )
    .unwrap() else {
        panic!("expected final");
    };
    assert!(noop.action.is_none());
    assert_eq!(noop.reply, "当前已是自动翻译模式，无需修改。");
}

#[tokio::test]
async fn plan_with_events_emits_tool_lifecycle_and_streaming_reply_partials() {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));

    let llm_app = Router::new().route(
        "/v1/chat/completions",
        post({
            let calls = Arc::clone(&calls);
            move || {
                let calls = Arc::clone(&calls);
                async move {
                    let idx = calls.fetch_add(1, Ordering::SeqCst);
                    let sse = if idx == 0 {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"tool_calls\\\":[{\\\"name\\\":\\\"list_conversations\\\",\\\"args\\\":{}}]}\"},\"finish_reason\":\"stop\"}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    } else {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"reply\\\":\\\"你好\"}}]}\n\n",
                            "data: {\"choices\":[{\"delta\":{\"content\":\"，这是流式总结。\\\",\\\"action\\\":null}\"},\"finish_reason\":\"stop\"}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    };
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        sse,
                    )
                }
            }
        }),
    );

    let llm_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let llm_addr = llm_listener.local_addr().unwrap();
    let llm_server = tokio::spawn(async move { axum::serve(llm_listener, llm_app).await.unwrap() });

    let core_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "stream-llm".into(),
        name: "Stream LLM".into(),
        provider: OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{llm_addr}/v1")),
        auth_mode: ApiAuthMode::None,
        enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
        timeout_ms: 5_000,
        ..Default::default()
    });
    config.model_defaults.text = ModelBinding {
        backend: TranslationBackend::Api,
        profile_id: Some("stream-llm".into()),
        model: "stream-model".into(),
    };
    let config_path = dir.path().join("config.json");
    crate::config::save_config(&config_path, &config).unwrap();

    let handle = crate::start(crate::CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(core_port),
        session_token: Some("search-ai-stream-token".into()),
        vad_model_path: Some(dir.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let events = Arc::new(std::sync::Mutex::new(Vec::<CommandPlanStreamEvent>::new()));
    let events_sink = Arc::clone(&events);
    let response = plan_with_events(
        &handle.state,
        CommandPlanRequest {
            query: "列出对话并总结".into(),
            locale: Some("zh-CN".into()),
            current_page: Some("live".into()),
            selected_conversation_id: None,
            history: vec![],
        },
        Some(Arc::new(move |ev| {
            events_sink.lock().unwrap().push(ev);
        })),
    )
    .await
    .unwrap();

    llm_server.abort();
    handle.shutdown().await.unwrap();

    assert_eq!(response.reply, "你好，这是流式总结。");
    let captured = events.lock().unwrap();
    assert!(
        captured
            .iter()
            .any(|e| matches!(e, CommandPlanStreamEvent::Stage("thinking")))
    );
    assert!(captured.iter().any(|e| matches!(
        e,
        CommandPlanStreamEvent::ToolStart { tool, .. } if tool == "list_conversations"
    )));
    assert!(captured.iter().any(|e| matches!(
        e,
        CommandPlanStreamEvent::ToolDone { trace, .. } if trace.tool == "list_conversations" && trace.ok
    )));
    assert!(captured.iter().any(|e| matches!(
        e,
        CommandPlanStreamEvent::ReplyPartial { reply } if !reply.is_empty()
    )));
}
