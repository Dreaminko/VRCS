use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::app_ops::chatbox as chatbox_ops;
use crate::chatbox::{ChatboxComposeInput, ChatboxPreferences, preview_chatbox_with_limit};

use super::{ApiResult, AppState, api_error, map_app_op_error};

pub(super) async fn preview(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ChatboxComposeInput>,
) -> ApiResult<Json<Value>> {
    let (send_osc, send_unitext) = chatbox_ops::resolve_outputs(
        state.integrations.osc.is_enabled(),
        state.integrations.unitext.is_enabled(),
        input.output_target,
    );
    let enforce_osc_limit = send_osc || !send_unitext;
    let preview = preview_chatbox_with_limit(&input, enforce_osc_limit)
        .map_err(|error| api_error(StatusCode::UNPROCESSABLE_ENTITY, error.code, error.detail))?;
    Ok(Json(json!(preview)))
}

pub(super) async fn get_preferences(State(state): State<Arc<AppState>>) -> Json<Value> {
    let prefs = state
        .content
        .chatbox_preferences
        .read()
        .expect("chatbox preferences lock")
        .clone();
    Json(json!(prefs))
}

pub(super) async fn update_preferences(
    State(state): State<Arc<AppState>>,
    Json(prefs): Json<ChatboxPreferences>,
) -> ApiResult<Json<Value>> {
    if prefs.target_language.chars().count() > crate::providers::MAX_TRANSLATION_LANGUAGE_LENGTH
        || prefs.target_language.chars().any(char::is_control)
    {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "chatbox.invalid_language",
            "Language code cannot contain control characters or exceed the maximum length",
        ));
    }
    *state
        .content
        .chatbox_preferences
        .write()
        .expect("chatbox preferences lock") = prefs.clone();
    Ok(Json(json!(prefs)))
}

pub(super) async fn send(
    State(state): State<Arc<AppState>>,
    Json(input): Json<ChatboxComposeInput>,
) -> ApiResult<Json<Value>> {
    chatbox_ops::send_input(&state, input, "manual")
        .await
        .map(Json)
        .map_err(map_app_op_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_ops::chatbox::conversation_subtitle;
    use crate::chatbox::{ChatboxMessage, ChatboxTranslationOrigin};

    fn message(send_mode: &str) -> ChatboxMessage {
        ChatboxMessage {
            id: 1,
            source: "manual".into(),
            original: "hello".into(),
            translation: Some("こんにちは".into()),
            source_language: Some("en".into()),
            target_language: Some("ja".into()),
            send_mode: send_mode.into(),
            message_format: "original_newline_translation".into(),
            custom_format: None,
            rendered_text: "hello\nこんにちは".into(),
            char_count: 11,
            truncated: false,
            status: "sent".into(),
            error_code: None,
            error_detail: None,
            resent_from_id: None,
            created_at: "2026-08-14T00:00:00Z".into(),
            sent_at: Some("2026-08-14T00:00:00Z".into()),
        }
    }

    #[test]
    fn sent_chatbox_messages_become_conversation_subtitles() {
        let local = ChatboxTranslationOrigin {
            provider: "plamo_local".into(),
            model: Some("plamo-3-translate-0.8b-q4_k_m".into()),
        };
        let bilingual = conversation_subtitle(&message("bilingual"), Some(&local));
        assert_eq!(bilingual.source, "chatbox");
        assert_eq!(bilingual.text, "hello");
        assert_eq!(bilingual.translations[0].text, "こんにちは");
        assert_eq!(bilingual.translations[0].provider, "plamo_local");
        assert_eq!(
            bilingual.translations[0].model.as_deref(),
            Some("plamo-3-translate-0.8b-q4_k_m")
        );

        let translated = conversation_subtitle(&message("translation"), Some(&local));
        assert_eq!(translated.text, "hello");
        assert_eq!(translated.language.as_deref(), Some("en"));
        assert_eq!(translated.translations[0].text, "こんにちは");
        assert_eq!(translated.translations[0].provider, "plamo_local");
        assert_eq!(
            translated.translations[0].model.as_deref(),
            Some("plamo-3-translate-0.8b-q4_k_m")
        );
    }

    #[tokio::test]
    async fn osc_inbound_chatbox_syncs_preferences_translates_sends_typing_and_persists() {
        use axum::{Router, routing::post};
        use std::time::Duration;
        use tokio::net::UdpSocket;

        let router = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                Json(json!({
                    "choices": [{"message": {"content": "こんにちは"}}]
                }))
            }),
        );
        let llm_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let llm_url = format!("http://{}/v1", llm_listener.local_addr().unwrap());
        let llm_server =
            tokio::spawn(async move { axum::serve(llm_listener, router).await.unwrap() });

        let vrchat_rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let vrchat_port = vrchat_rx.local_addr().unwrap().port();
        let free_probe = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let inbound_port = free_probe.local_addr().unwrap().port();
        drop(free_probe);

        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut config = crate::config::AppConfig::default();
        config.storage.database_path = dir.path().join("vrcs.db").to_string_lossy().into_owned();
        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.osc.enabled = true;
        config.osc.port = vrchat_port;
        config.osc.mute_sync_enabled = false;
        config.osc.inbound.enabled = true;
        config.osc.inbound.port = inbound_port;
        config.asr.api_profiles = vec![crate::config::ApiProfile {
            id: "mock-llm".into(),
            name: "Mock LLM".into(),
            provider: crate::providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(llm_url),
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
            ..Default::default()
        }];
        config.translation.microphone_targets[0].use_default_model = false;
        config.translation.microphone_targets[0].profile_id = Some("mock-llm".into());
        config.translation.microphone_targets[0].model = "test-model".into();
        crate::config::save_config(&config_path, &config).unwrap();

        let handle = crate::start(crate::CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("test-token".into()),
            vad_model_path: None,
            asr_model_dir: None,
        })
        .await
        .unwrap();

        let client = reqwest::Client::new();
        let base = format!("http://{}", handle.address());
        client
            .put(format!("{base}/api/chatbox/preferences"))
            .bearer_auth("test-token")
            .json(&json!({
                "follow_translation_settings": false,
                "target_language": "ja",
                "send_mode": "bilingual",
                "output_target": "osc",
                "overflow_policy": "smart_truncate"
            }))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();

        let sender = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let packet = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage {
            addr: "/chatbox/input".into(),
            args: vec![
                rosc::OscType::String("hello".into()),
                rosc::OscType::Bool(true),
            ],
        }))
        .unwrap();
        sender
            .send_to(&packet, ("127.0.0.1", inbound_port))
            .await
            .unwrap();

        let mut saw_typing = false;
        let mut saw_chatbox = None;
        let mut buf = [0u8; 1024];
        for _ in 0..4 {
            let Ok(Ok((len, _))) =
                tokio::time::timeout(Duration::from_secs(3), vrchat_rx.recv_from(&mut buf)).await
            else {
                break;
            };
            let (_, pkt) = rosc::decoder::decode_udp(&buf[..len]).unwrap();
            if let rosc::OscPacket::Message(msg) = pkt {
                if msg.addr == "/chatbox/typing" && msg.args == vec![rosc::OscType::Bool(true)] {
                    saw_typing = true;
                } else if msg.addr == "/chatbox/input"
                    && let Some(rosc::OscType::String(text)) = msg.args.first()
                {
                    saw_chatbox = Some(text.clone());
                    break;
                }
            }
        }
        assert!(
            saw_typing,
            "expected /chatbox/typing true during translation"
        );
        assert_eq!(saw_chatbox.as_deref(), Some("hello\nこんにちは"));

        let health: Value = client
            .get(format!("{base}/health"))
            .bearer_auth("test-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["osc_inbound"]["state"], "listening");
        assert_eq!(health["osc_inbound"]["intercepted_chatbox_messages"], 1);

        handle.shutdown().await.unwrap();
        llm_server.abort();
    }
}
