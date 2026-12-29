use std::time::Duration;

use axum::Json;
use axum::http::{StatusCode, header};
use axum::routing::post;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::net::UdpSocket;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::config::{ApiAuthMode, ApiProfile, AppConfig, LanguagePreset};
use crate::models::{Subtitle, now_iso8601};

use super::security::COMPANION_HEADER;

async fn start_test_core(mut config: AppConfig) -> (tempfile::TempDir, crate::CoreHandle) {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.json");
    config.storage.database_path = dir.path().join("vrcs.db").to_string_lossy().into_owned();
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    let core_probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let core_port = core_probe.local_addr().unwrap().port();
    drop(core_probe);
    config.server.port = core_port;
    if config.lan_display.port == 0 {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        config.lan_display.port = probe.local_addr().unwrap().port();
    }
    crate::config::save_config(&config_path, &config).unwrap();

    let handle = crate::start(crate::CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(core_port),
        session_token: Some("core-test-token".into()),
        vad_model_path: Some(dir.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    (dir, handle)
}

fn no_proxy_client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn extract_set_cookie(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn blocks_dns_rebinding_csrf_and_enforces_pin_rate_limit_and_reset() {
    let mut config = AppConfig::default();
    config.lan_display.enabled = true;
    config.lan_display.host = "127.0.0.1".into();
    config.lan_display.port = 0;
    let (_dir, handle) = start_test_core(config).await;
    let client = no_proxy_client();

    let status: Value = client
        .get(format!(
            "http://{}/api/lan-display/status",
            handle.address()
        ))
        .bearer_auth("core-test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["state"], "running");
    let display_addr = status["address"].as_str().unwrap().to_owned();
    let pin = status["access_pin"].as_str().unwrap().to_owned();
    let qr_token = status["qr_token"].as_str().unwrap().to_owned();
    let base = format!("http://{display_addr}");

    // 1. DNS rebinding Host header is rejected
    let rebind = client
        .get(format!("{base}/api/v1/auth/status"))
        .header(header::HOST, "evil.example.com:8770")
        .send()
        .await
        .unwrap();
    assert_eq!(rebind.status(), StatusCode::FORBIDDEN);

    // 2. Missing Origin or missing X-VRCS-Companion on POST is rejected
    let missing_csrf = client
        .post(format!("{base}/api/v1/session"))
        .header(header::ORIGIN, &base)
        .json(&json!({ "pin": pin }))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);

    let bad_origin = client
        .post(format!("{base}/api/v1/session"))
        .header(header::ORIGIN, "http://evil.example.com")
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "pin": pin }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

    // 3. Unauthenticated bootstrap is rejected
    let unauth = client
        .get(format!("{base}/api/v1/bootstrap"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 4. QR token exchange succeeds and returns HttpOnly SameSite=Strict cookie
    let qr_login = client
        .post(format!("{base}/api/v1/session"))
        .header(header::ORIGIN, &base)
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "key": qr_token }))
        .send()
        .await
        .unwrap();
    assert_eq!(qr_login.status(), StatusCode::OK);
    let cookie = extract_set_cookie(&qr_login);

    let boot = client
        .get(format!("{base}/api/v1/bootstrap"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(boot.status(), StatusCode::OK);

    // 5. Connect WebSocket, then reset access code on Core and verify WS receives auth_revoked & closes
    let mut ws_req = format!("ws://{display_addr}/api/v1/ws")
        .into_client_request()
        .unwrap();
    ws_req
        .headers_mut()
        .insert(header::ORIGIN, base.parse().unwrap());
    ws_req
        .headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(ws_req).await.unwrap();
    let first: Value =
        serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(first["type"], "connected");

    let rotated: Value = client
        .post(format!(
            "http://{}/api/lan-display/reset-auth",
            handle.address()
        ))
        .bearer_auth("core-test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_ne!(rotated["access_pin"].as_str(), Some(pin.as_str()));

    let revoked_frame: Value = serde_json::from_str(
        tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .to_text()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(revoked_frame["type"], "auth_revoked");

    // Old cookie is no longer valid
    let stale_boot = client
        .get(format!("{base}/api/v1/bootstrap"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(stale_boot.status(), StatusCode::UNAUTHORIZED);

    // 6. Rate limiting after 5 wrong PIN attempts
    for _ in 0..5 {
        let wrong = client
            .post(format!("{base}/api/v1/session"))
            .header(header::ORIGIN, &base)
            .header(COMPANION_HEADER, "1")
            .json(&json!({ "pin": "999999" }))
            .send()
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }
    let throttled = client
        .post(format!("{base}/api/v1/session"))
        .header(header::ORIGIN, &base)
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "pin": rotated["access_pin"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn unauthenticated_mode_allows_reading_but_blocks_all_write_controls() {
    let mut config = AppConfig::default();
    config.lan_display.enabled = true;
    config.lan_display.host = "127.0.0.1".into();
    config.lan_display.port = 0;
    config.lan_display.require_auth = false;
    config.lan_display.permissions.allow_chatbox_send = true;
    config.lan_display.permissions.allow_translation_control = true;
    let (_dir, handle) = start_test_core(config).await;
    let client = no_proxy_client();

    let status: Value = client
        .get(format!(
            "http://{}/api/lan-display/status",
            handle.address()
        ))
        .bearer_auth("core-test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let display_addr = status["address"].as_str().unwrap();
    let base = format!("http://{display_addr}");

    let boot: Value = client
        .get(format!("{base}/api/v1/bootstrap"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        boot["host_config"]["effective_permissions"]["allow_chatbox_send"],
        false
    );
    assert_eq!(
        boot["host_config"]["effective_permissions"]["allow_translation_control"],
        false
    );

    let chat_attempt = client
        .post(format!("{base}/api/v1/chatbox/send"))
        .header(header::ORIGIN, &base)
        .header(COMPANION_HEADER, "1")
        .json(&json!({
            "original": "hello",
            "send_mode": "original",
            "output_target": "osc"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(chat_attempt.status(), StatusCode::FORBIDDEN);

    let settings_attempt = client
        .patch(format!("{base}/api/v1/translation-settings"))
        .header(header::ORIGIN, &base)
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "translation_mode": "manual" }))
        .send()
        .await
        .unwrap();
    assert_eq!(settings_attempt.status(), StatusCode::FORBIDDEN);

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn streams_filtered_subtitles_sends_osc_chatbox_and_updates_translation_settings() {
    let llm_router = axum::Router::new().route(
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
        tokio::spawn(async move { axum::serve(llm_listener, llm_router).await.unwrap() });

    let vrchat_rx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let vrchat_port = vrchat_rx.local_addr().unwrap().port();

    let mut config = AppConfig::default();
    config.lan_display.enabled = true;
    config.lan_display.host = "127.0.0.1".into();
    config.lan_display.port = 0;
    config.lan_display.include_microphone = false; // Filter out microphone from display stream!
    config.osc.enabled = true;
    config.osc.port = vrchat_port;
    config.osc.mute_sync_enabled = false;
    config.asr.api_profiles = vec![ApiProfile {
        id: "mock-llm".into(),
        name: "Mock LLM".into(),
        provider: crate::providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(llm_url),
        auth_mode: ApiAuthMode::None,
        is_local: true,
        enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
        ..Default::default()
    }];
    config.model_defaults.translation.profile_id = Some("mock-llm".into());
    config.model_defaults.translation.model = "test-model".into();
    config.translation.mode = "automatic".into();
    config.resolve_model_assignments();
    config.language_presets.push(LanguagePreset {
        id: "00000000-0000-4000-8000-000000000001".into(),
        name: "JP Bar".into(),
        speaker_recognition_languages: vec!["ja".into()],
        microphone_recognition_languages: vec!["zh".into()],
        translation_mode: "automatic".into(),
        speaker_targets: config.translation.speaker_targets.clone(),
        microphone_targets: {
            let mut targets = config.translation.microphone_targets.clone();
            targets[0].target_language = "ja".into();
            targets
        },
        osc_translation_strategy: "preferred_only".into(),
    });

    let (_dir, handle) = start_test_core(config).await;
    let client = no_proxy_client();
    let status: Value = client
        .get(format!(
            "http://{}/api/lan-display/status",
            handle.address()
        ))
        .bearer_auth("core-test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let display_addr = status["address"].as_str().unwrap().to_owned();
    let pin = status["access_pin"].as_str().unwrap().to_owned();
    let base = format!("http://{display_addr}");

    let login = client
        .post(format!("{base}/api/v1/session"))
        .header(header::ORIGIN, &base)
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "pin": pin }))
        .send()
        .await
        .unwrap();
    let cookie = extract_set_cookie(&login);

    // Connect WebSocket
    let mut ws_req = format!("ws://{display_addr}/api/v1/ws")
        .into_client_request()
        .unwrap();
    ws_req
        .headers_mut()
        .insert(header::ORIGIN, base.parse().unwrap());
    ws_req
        .headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(ws_req).await.unwrap();
    let _connected = socket.next().await.unwrap().unwrap();

    // Microphone partial should be filtered out, speaker partial should arrive
    handle.state.content.subtitle_output.asr_partial(
        "u-mic",
        "microphone",
        "secret mic",
        Some("en"),
    );
    handle.state.content.subtitle_output.asr_partial(
        "u-spk",
        "speaker",
        "public speaker",
        Some("en"),
    );
    let frame: Value = serde_json::from_str(
        tokio::time::timeout(Duration::from_secs(2), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .to_text()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(frame["type"], "partial");
    assert_eq!(frame["utterance_id"], "u-spk");

    // Switch language session to preset from mobile
    let session_resp = client
        .post(format!("{base}/api/v1/language-session"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "mode": "preset", "preset_id": "00000000-0000-4000-8000-000000000001" }))
        .send()
        .await
        .unwrap();
    let session_status = session_resp.status();
    let session_body = session_resp.text().await.unwrap();
    assert_eq!(session_status, StatusCode::OK, "body: {session_body}");
    let session_res: Value = serde_json::from_str(&session_body).unwrap();
    assert_eq!(
        session_res["translation_state"]["language_session"]["preset_id"],
        "00000000-0000-4000-8000-000000000001"
    );

    // Auto-translate and send OSC Chatbox from mobile
    let chat_sent: Value = client
        .post(format!("{base}/api/v1/chatbox/send"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .json(&json!({
            "original": "hello",
            "send_mode": "bilingual",
            "output_target": "osc",
            "auto_translate": true
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(chat_sent["source"], "lan_display");
    assert_eq!(chat_sent["rendered_text"], "hello\nこんにちは");

    let mut saw_typing = false;
    let mut saw_chatbox = None;
    let mut buf = [0u8; 1024];
    for _ in 0..4 {
        let Ok(Ok((len, _))) =
            tokio::time::timeout(Duration::from_secs(2), vrchat_rx.recv_from(&mut buf)).await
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
    assert!(saw_typing);
    assert_eq!(saw_chatbox.as_deref(), Some("hello\nこんにちは"));

    // Patch persisted translation settings from mobile and save a new preset
    let patch_res: Value = client
        .patch(format!("{base}/api/v1/translation-settings"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .json(&json!({
            "translation_mode": "manual",
            "save_as_preset_name": "Mobile Saved"
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(patch_res["translation_state"]["translation_mode"], "manual");
    assert_eq!(
        patch_res["translation_state"]["language_presets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Manual on-demand translation of an active-conversation subtitle succeeds,
    // while filtered-out microphone subtitles are blocked
    let (spk_id, mic_id) = crate::db::db_call(handle.state.content.db.clone(), |db| {
        let spk = db.add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "good evening".into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        })?;
        let mic = db.add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "private mic".into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        })?;
        Ok((spk.id.unwrap(), mic.id.unwrap()))
    })
    .await
    .unwrap();

    let spk_trans: Value = client
        .post(format!("{base}/api/v1/subtitles/{spk_id}/translate"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(spk_trans["translations"][0]["text"], "こんにちは");

    let mic_trans = client
        .post(format!("{base}/api/v1/subtitles/{mic_id}/translate"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .send()
        .await
        .unwrap();
    assert_eq!(mic_trans.status(), StatusCode::FORBIDDEN);

    // Verify preset-shadowing fix: when a preset (JP Bar: mic -> ja) is active and the user
    // patches global targets back to "en" (same as old global), the active language session
    // resets to Global so effective microphone_targets immediately reflects "en".
    client
        .post(format!("{base}/api/v1/language-session"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .json(&json!({ "mode": "preset", "preset_id": "00000000-0000-4000-8000-000000000001" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let reset_patch: Value = client
        .patch(format!("{base}/api/v1/translation-settings"))
        .header(header::ORIGIN, &base)
        .header(header::COOKIE, &cookie)
        .header(COMPANION_HEADER, "1")
        .json(&json!({
            "microphone_targets": [{
                "target_language": "en",
                "use_default_model": true,
                "backend": "api",
                "profile_id": null,
                "model": "",
                "thinking_enabled": false
            }]
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        reset_patch["translation_state"]["language_session"]["kind"],
        "global"
    );
    assert_eq!(
        reset_patch["translation_state"]["microphone_targets"][0]["target_language"],
        "en"
    );

    // Verify subtitle history pagination (`GET /api/v1/subtitles?before_id=...&limit=10`)
    crate::db::db_call(handle.state.content.db.clone(), |db| {
        for i in 0..14 {
            db.add_subtitle(&Subtitle {
                id: None,
                conversation_id: None,
                text: format!("paged-msg-{i}"),
                speaker: None,
                language: Some("en".into()),
                started_at: None,
                ended_at: None,
                source: "speaker".into(),
                created_at: now_iso8601(),
                translations: Vec::new(),
            })?;
        }
        Ok(())
    })
    .await
    .unwrap();

    let page1: Value = client
        .get(format!("{base}/api/v1/subtitles?limit=10"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let page1_items = page1["subtitles"].as_array().unwrap();
    assert_eq!(page1_items.len(), 10);
    assert_eq!(page1["has_more"], true);
    let cursor_id = page1["next_before_id"].as_i64().unwrap();

    let page2: Value = client
        .get(format!(
            "{base}/api/v1/subtitles?before_id={cursor_id}&limit=10"
        ))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let page2_items = page2["subtitles"].as_array().unwrap();
    assert!(!page2_items.is_empty());
    assert!(page2_items.last().unwrap()["id"].as_i64().unwrap() < cursor_id);

    handle.shutdown().await.unwrap();
    llm_server.abort();
}
