mod module_boundaries;

use super::*;

#[tokio::test]
async fn vrchat_chatbox_only_startup_does_not_prepare_audio_models() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.player_audio.enabled = true;
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config.vrchat_chatbox.enabled = true;
    config::save_config(&config_path, &config).unwrap();
    let prepared = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = Arc::clone(&prepared);
    let handle = start_inner_with_vad_preparation(
        CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: None,
            vad_model_path: None,
            asr_model_dir: None,
        },
        false,
        move |_, _| async move {
            observed.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        },
    )
    .await
    .unwrap();
    let loaded = prepared.load(std::sync::atomic::Ordering::SeqCst);
    handle.shutdown().await.unwrap();
    assert!(!loaded, "Text-only startup must not prepare VAD");
}

#[tokio::test]
async fn server_segmented_startup_skips_local_vad_preparation() {
    for backend in [
        crate::providers::SERVICE_FUN_ASR_REALTIME,
        crate::providers::SERVICE_QWEN_LIVE_TRANSLATE,
    ] {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.json");
        let mut config = config::AppConfig::default();
        config.asr.backend = backend.into();
        config::save_config(&config_path, &config).unwrap();
        let prepared = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observed = Arc::clone(&prepared);
        let handle = start_inner_with_vad_preparation(
            CoreOptions {
                config_path,
                host: Some("127.0.0.1".into()),
                port: Some(0),
                session_token: None,
                vad_model_path: None,
                asr_model_dir: None,
            },
            false,
            move |_, _| async move {
                observed.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            },
        )
        .await
        .unwrap();
        let loaded = prepared.load(std::sync::atomic::Ordering::SeqCst);
        handle.shutdown().await.unwrap();
        assert!(
            !loaded,
            "Server-segmented backend {backend} startup must not prepare local VAD"
        );
    }
}

#[tokio::test]
async fn vrchat_quit_event_archives_non_empty_active_conversation() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config::save_config(&config_path, &config).unwrap();

    let handle = start_inner_with_vad_preparation(
        CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: None,
            vad_model_path: None,
            asr_model_dir: None,
        },
        false,
        |_, _| async { Ok(()) },
    )
    .await
    .unwrap();

    {
        let db = handle.state.content.db.lock().unwrap();
        db.add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Hello before quitting VRChat".into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "mic".into(),
            created_at: models::now_iso8601(),
            translations: Vec::new(),
        })
        .unwrap();
    }

    let mut catalog_rx = handle.state.content.conversation_catalog_tx.subscribe();
    handle
        .state
        .capture
        .vrchat_log
        .publish_snapshot_for_test(vrchat_log::Snapshot {
            quit_seq: 1,
            ..vrchat_log::Snapshot::default()
        });

    let archived = match tokio::time::timeout(std::time::Duration::from_secs(5), catalog_rx.recv())
        .await
        .expect("archive catalog update")
        .unwrap()
        .event
    {
        conversation_catalog::CatalogBroadcastEvent::Snapshot(catalog) => catalog,
        other => panic!("expected full catalog snapshot after archive, got {other:?}"),
    };
    assert_eq!(archived.conversations.len(), 2);
    assert!(archived.conversations.iter().any(|c| c.ended_at.is_some()));
    assert!(
        archived
            .conversations
            .iter()
            .any(|c| c.active && c.subtitle_count == 0)
    );

    // A second quit when the active conversation is empty leaves the catalog unchanged.
    handle
        .state
        .capture
        .vrchat_log
        .publish_snapshot_for_test(vrchat_log::Snapshot {
            quit_seq: 2,
            ..vrchat_log::Snapshot::default()
        });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let unchanged = handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .conversation_catalog()
        .unwrap();
    assert_eq!(unchanged.conversations.len(), 2);

    handle.shutdown().await.unwrap();
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires VRChat to be closed; starts the native waiting-game network worker"]
async fn vrchat_chatbox_text_only_http_lifecycle_and_settings_rollback() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.player_audio.enabled = true;
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config.audio.output.player_audio.opus_library_path = directory
        .path()
        .join("missing-opus.dll")
        .to_string_lossy()
        .into_owned();
    config.asr.backend = config::QWEN_MANAGED_BACKEND.into();
    config.asr.managed_qwen.package_id.clear();
    config.vrchat_chatbox.enabled = true;
    config::save_config(&config_path, &config).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: config_path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("chatbox-lifecycle".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: Some(directory.path().join("missing-asr-models")),
    })
    .await
    .unwrap();
    let client = crate::http_client_builder().no_proxy().build().unwrap();
    let base = format!("http://{}", handle.address());
    let request = |method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .bearer_auth("chatbox-lifecycle")
    };
    let response = request(reqwest::Method::POST, "/api/capture/start")
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{body}");
    assert_eq!(body["running"], true);
    assert_eq!(
        request(reqwest::Method::POST, "/api/capture/start")
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::CONFLICT,
    );
    let mut health = serde_json::Value::Null;
    for _ in 0..40 {
        health = request(reqwest::Method::GET, "/health")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if health["vrchat_chatbox"]["phase"] == "waiting_game" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(
        health["vrchat_chatbox"]["phase"], "waiting_game",
        "{health}"
    );
    assert_eq!(health["capture_running"], true);
    assert_eq!(health["capture_requested"], true);
    assert_eq!(health["asr_status"], "not_loaded");
    assert!(health["audio_device"].is_null() && health["microphone_device"].is_null());

    let response = request(reqwest::Method::GET, "/api/settings")
        .send()
        .await
        .unwrap();
    let revision = response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let settings: serde_json::Value = response.json().await.unwrap();
    assert_eq!(settings["schema_version"], crate::config::SCHEMA_VERSION);
    assert_eq!(settings["vrchat_chatbox"]["enabled"], true);

    // The runtime failure happens after the text subscription was detached and persisted.
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut invalid = settings.clone();
    invalid["vrchat_chatbox"]["enabled"] = false.into();
    invalid["external_api"]["enabled"] = true.into();
    invalid["external_api"]["require_token"] = false.into();
    invalid["external_api"]["port"] = occupied.local_addr().unwrap().port().into();
    let response = request(reqwest::Method::PUT, "/api/settings")
        .header("x-vrcs-config-revision", &revision)
        .json(&invalid)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "settings.external_api_reload_failed");
    let restored: serde_json::Value = request(reqwest::Method::GET, "/api/settings")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(restored, settings);
    assert!(
        config::load_config(&config_path)
            .unwrap()
            .vrchat_chatbox
            .enabled
    );
    for _ in 0..40 {
        health = request(reqwest::Method::GET, "/health")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if health["vrchat_chatbox"]["phase"] == "waiting_game" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(
        health["vrchat_chatbox"]["phase"], "waiting_game",
        "{health}"
    );
    assert_eq!(health["capture_requested"], true);
    assert_eq!(health["capture_running"], true);

    let mut disabled = settings;
    disabled["vrchat_chatbox"]["enabled"] = false.into();
    let response = request(reqwest::Method::PUT, "/api/settings")
        .header("x-vrcs-config-revision", &revision)
        .json(&disabled)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{body}");
    let health: serde_json::Value = request(reqwest::Method::GET, "/health")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["capture_running"], false);
    assert_eq!(health["capture_requested"], false);
    assert!(health["vrchat_chatbox"].is_null());
    let response = request(reqwest::Method::POST, "/api/capture/start")
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "capture.no_audio_sources");

    let response = request(reqwest::Method::GET, "/api/settings")
        .send()
        .await
        .unwrap();
    let revision = response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut enabled: serde_json::Value = response.json().await.unwrap();
    enabled["vrchat_chatbox"]["enabled"] = true.into();
    assert_eq!(
        request(reqwest::Method::PUT, "/api/settings")
            .header("x-vrcs-config-revision", revision)
            .json(&enabled)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );
    let health: serde_json::Value = request(reqwest::Method::GET, "/health")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["capture_running"], false);
    assert_eq!(health["capture_requested"], false);
    assert!(
        config::load_config(&config_path)
            .unwrap()
            .vrchat_chatbox
            .enabled
    );
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn public_model_catalog_does_not_prove_completion_authentication() {
    use axum::{
        Json, Router,
        routing::{get, post},
    };
    let upstream = Router::new()
        .route(
            "/v1/models",
            get(|| async { Json(serde_json::json!({"data": [{"id": "fixture"}]})) }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async {
                (
                    axum::http::StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({"error": {"message": "Invalid key"}})),
                )
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let upstream_task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.asr.api_profiles = vec![config::ApiProfile {
        id: "public-catalog".into(),
        name: "Public catalog fixture".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        auth_mode: config::ApiAuthMode::None,
        is_local: true,
        base_url: Some(format!("http://{upstream_address}/v1")),
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
        ..config::ApiProfile::default()
    }];
    config::save_config(&config_path, &config).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("diagnostic-fixture".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let response = crate::http_client_builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!(
            "http://{}/api/profile/public-catalog/test?capability=text_generation&model=fixture",
            handle.address()
        ))
        .bearer_auth("diagnostic-fixture")
        .send()
        .await
        .unwrap();
    let status = response.status();
    let value: serde_json::Value = response.json().await.unwrap();
    handle.shutdown().await.unwrap();
    upstream_task.abort();
    assert_eq!(status, reqwest::StatusCode::OK, "{value}");
    assert_eq!(value["ok"], false);
    let checks = value["checks"].as_array().unwrap();
    let check = |name| checks.iter().find(|check| check["name"] == name).unwrap();
    assert_eq!(check("models")["status"], "passed");
    assert_eq!(check("authentication")["status"], "failed");
    assert_eq!(check("authentication")["code"], "llm.authentication_failed");
    assert_eq!(check("completion")["status"], "failed");
    assert_eq!(check("streaming")["status"], "skipped");
}

#[tokio::test]
async fn feature_switches_project_runtime_and_block_business_routes() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut config = config::AppConfig::default();
    config.osc.enabled = true;
    config.vr_overlay.enabled = true;
    config.ocr.enabled = true;
    config.ocr.desktop_enabled = true;
    config.external_api.port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    config.external_api.enabled = true;
    config.external_api.require_token = false;
    let mut value = serde_json::to_value(&config).unwrap();
    for flag in value["features"].as_object_mut().unwrap().values_mut() {
        *flag = serde_json::json!(false);
    }
    config = serde_json::from_value(value).unwrap();
    config::save_config(&config_path, &config).unwrap();
    let handle = start(CoreOptions {
        config_path: config_path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("feature-test".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let updates = handle.subscribe_effective_config();
    assert!(!updates.borrow().vr_overlay().enabled);
    assert!(!updates.borrow().ocr().enabled);
    assert!(!updates.borrow().ocr().desktop_enabled);
    assert!(handle.external_api_address().is_none());
    let client = crate::http_client();
    let base = format!("http://{}", handle.address());
    for (method, path, feature) in [
        ("GET", "/api/dictionary?text=test", "learning"),
        ("GET", "/api/learning/items", "learning"),
        ("POST", "/api/learning/selection-query", "learning"),
        ("GET", "/api/anki/status", "anki"),
        ("POST", "/api/learning/items/1/export", "learning"),
        ("POST", "/api/vrcx/test", "vrcx"),
        ("POST", "/api/glossaries/test/refresh", "glossary"),
        ("POST", "/api/ocr/models/download", "ocr"),
    ] {
        let response = client
            .request(method.parse().unwrap(), format!("{base}{path}"))
            .bearer_auth("feature-test")
            .json(&serde_json::json!({}))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(status, reqwest::StatusCode::CONFLICT, "{path}: {body}");
        assert_eq!(body["code"], "feature.disabled", "{path}");
        assert_eq!(body["params"]["feature"], feature, "{path}");
    }
    for path in [
        "/api/settings",
        "/api/subtitles",
        "/api/storage/stats",
        "/health",
    ] {
        assert_eq!(
            client
                .get(format!("{base}{path}"))
                .bearer_auth("feature-test")
                .send()
                .await
                .unwrap()
                .status(),
            reqwest::StatusCode::OK,
            "{path}"
        );
    }
    let saved: config::AppConfig = client
        .get(format!("{base}/api/settings"))
        .bearer_auth("feature-test")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(saved.osc.enabled);
    assert!(saved.ocr.desktop_enabled);
    assert!(saved.vr_overlay.enabled);
    let mut saved = saved;
    saved.features = FeatureConfig::default();
    saved.external_api.enabled = false;
    for (vr_available, ocr_available, vr_enabled, desktop_enabled) in [
        (true, true, true, true),
        (false, true, false, true),
        (true, false, false, false),
        (true, true, true, true),
    ] {
        saved.features.vr_overlay = vr_available;
        saved.features.ocr = ocr_available;
        let response = client
            .put(format!("{base}/api/settings"))
            .bearer_auth("feature-test")
            .json(&saved)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(status, reqwest::StatusCode::OK, "{body}");
        saved = serde_json::from_value(body).unwrap();
        assert_eq!(updates.borrow().vr_overlay().enabled, vr_available);
        assert_eq!(updates.borrow().ocr().enabled, vr_enabled);
        assert_eq!(updates.borrow().ocr().desktop_enabled, desktop_enabled);
        assert!(saved.ocr.enabled && saved.ocr.desktop_enabled && saved.vr_overlay.enabled);
    }
    assert_eq!(
        client
            .get(format!("{base}/api/dictionary?q=test"))
            .bearer_auth("feature-test")
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );
    saved.external_api.enabled = true;
    for available in [true, false, true] {
        saved.features.external_api = available;
        let response = client
            .put(format!("{base}/api/settings"))
            .bearer_auth("feature-test")
            .json(&saved)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(status, reqwest::StatusCode::OK, "{body}");
        saved = serde_json::from_value(body).unwrap();
        assert!(saved.external_api.enabled);
        assert_eq!(handle.external_api_address().is_some(), available);
    }
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn local_recognition_sources_can_be_saved_without_an_api_profile() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: config_path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base = format!("http://{}", handle.address());
    for backend in [crate::config::QWEN_MANAGED_BACKEND] {
        let response = client
            .get(format!("{base}/api/settings"))
            .bearer_auth("test-token")
            .send()
            .await
            .unwrap();
        let revision = response.headers()["x-vrcs-config-revision"]
            .to_str()
            .unwrap()
            .to_owned();
        let mut settings: serde_json::Value = response.json().await.unwrap();
        settings["asr"]["backend"] = serde_json::json!(backend);
        settings["asr"]["active_profile_id"] = serde_json::Value::Null;
        let response = client
            .put(format!("{base}/api/settings"))
            .bearer_auth("test-token")
            .header("x-vrcs-config-revision", revision)
            .json(&settings)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let saved: serde_json::Value = response.json().await.unwrap();
        assert_eq!(status, reqwest::StatusCode::OK, "{saved}");
        assert_eq!(saved["asr"]["backend"], backend);
        assert!(saved["asr"]["active_profile_id"].is_null());
    }
    let mut unsupported: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config_path).unwrap()).unwrap();
    unsupported["asr"]["backend"] = serde_json::json!("local_whisper");
    let response = client
        .get(format!("{base}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    let revision = response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        client
            .put(format!("{base}/api/settings"))
            .bearer_auth("test-token")
            .header("x-vrcs-config-revision", revision)
            .json(&unsupported)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::UNPROCESSABLE_ENTITY
    );
    for path in [
        "/api/asr/capabilities",
        "/api/asr/models",
        "/api/asr/profiles",
    ] {
        assert_eq!(
            client
                .get(format!("{base}{path}"))
                .bearer_auth("test-token")
                .send()
                .await
                .unwrap()
                .status(),
            reqwest::StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        client
            .post(format!("{base}/api/capture/start"))
            .bearer_auth("test-token")
            .send()
            .await
            .unwrap()
            .status(),
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            reqwest::StatusCode::CONFLICT
        } else {
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        }
    );
    let health: serde_json::Value = client
        .get(format!("{base}/health"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["asr_status"], "not_loaded");
    handle.shutdown().await.unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(config_path).unwrap()).unwrap();
    assert_eq!(saved["asr"]["backend"], crate::config::QWEN_MANAGED_BACKEND);
}

#[tokio::test]
async fn audio_settings_can_repair_stale_routes_one_at_a_time() {
    for output_first in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.json");
        let mut config = config::AppConfig::default();
        config.audio.output.device_id = Some(-1);
        config.audio.microphone.mode = "device".into();
        config.audio.microphone.device_id = Some(-2);
        config::save_config(&config_path, &config).unwrap();
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let handle = start(CoreOptions {
            config_path: config_path.clone(),
            host: Some("127.0.0.1".into()),
            port: Some(port),
            session_token: Some("audio-selection-test".into()),
            vad_model_path: Some(directory.path().join("missing-silero.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let client = crate::http_client();
        let url = format!("http://{}/api/settings", handle.address());
        let response = client
            .get(&url)
            .bearer_auth("audio-selection-test")
            .send()
            .await
            .unwrap();
        let mut revision = response.headers()["X-VRCS-Config-Revision"]
            .to_str()
            .unwrap()
            .to_owned();
        let mut settings: serde_json::Value = response.json().await.unwrap();

        for output in [output_first, !output_first] {
            if output {
                settings["audio"]["output"]["device_id"] = serde_json::Value::Null;
                if !cfg!(any(windows, target_os = "linux", target_os = "macos")) {
                    settings["audio"]["output"]["mode"] = serde_json::json!("disabled");
                }
            } else {
                settings["audio"]["microphone"]["mode"] = serde_json::json!(if cfg!(any(
                    windows,
                    target_os = "linux",
                    target_os = "macos"
                )) {
                    "default"
                } else {
                    "disabled"
                });
                settings["audio"]["microphone"]["device_id"] = serde_json::Value::Null;
            }
            let response = client
                .put(&url)
                .bearer_auth("audio-selection-test")
                .header("X-VRCS-Config-Revision", &revision)
                .json(&settings)
                .send()
                .await
                .unwrap();
            let status = response.status();
            let next_revision = response.headers().get("X-VRCS-Config-Revision").cloned();
            let saved: serde_json::Value = response.json().await.unwrap();
            assert!(
                status.is_success(),
                "repair output={output}: {status}: {saved}"
            );
            assert_eq!(saved["audio"], settings["audio"]);
            let persisted: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&config_path).unwrap()).unwrap();
            assert_eq!(persisted["audio"], settings["audio"]);
            revision = next_revision.unwrap().to_str().unwrap().to_owned();
            settings = saved;
        }
        handle.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn embedded_core_starts_and_stops() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    assert!(handle.address().port() > 0);
    assert!(handle.external_api_address().is_none());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn vr_overlay_watch_starts_with_current_config_and_updates_after_commit() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("vr-overlay-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let mut updates = handle.subscribe_effective_config();
    assert_eq!(
        (
            updates.borrow().vr_overlay().clone(),
            updates.borrow().ocr().clone(),
        ),
        (
            VrOverlayConfig::default(),
            VrOcrConfig {
                wrist: Some(VrOcrWristConfig::default()),
                ..Default::default()
            }
        )
    );

    let client = crate::http_client();
    let settings_url = format!("http://{}/api/settings", handle.address());
    let mut settings: serde_json::Value = client
        .get(&settings_url)
        .bearer_auth("vr-overlay-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    settings["vr_overlay"]["wrist"]["max_entries"] = serde_json::json!(2);
    let rejected = client
        .put(&settings_url)
        .bearer_auth("vr-overlay-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), updates.changed())
            .await
            .is_err()
    );

    settings["vr_overlay"]["enabled"] = serde_json::json!(true);
    settings["vr_overlay"]["headset"]["show_translation_partials"] = serde_json::json!(true);
    settings["vr_overlay"]["wrist"]["max_entries"] = serde_json::json!(5);
    let response = client
        .put(&settings_url)
        .bearer_auth("vr-overlay-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body = response.text().await.unwrap();
    assert!(status.is_success(), "{status}: {body}");

    tokio::time::timeout(std::time::Duration::from_secs(1), updates.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(updates.borrow().vr_overlay().enabled);
    assert!(
        updates
            .borrow()
            .vr_overlay()
            .headset
            .show_translation_partials
    );
    settings["ocr"]["desktop_enabled"] = serde_json::json!(true);
    let response = client
        .put(&settings_url)
        .bearer_auth("vr-overlay-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    tokio::time::timeout(std::time::Duration::from_secs(1), updates.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(updates.borrow().ocr().desktop_enabled);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn storage_stats_quota_update_and_history_clear_are_available_over_http() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("storage-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let mut settings: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("storage-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    settings["storage"]["subtitle_history_max_bytes"] = serde_json::json!(128_u64 * 1024 * 1024);
    let saved = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("storage-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    let saved_status = saved.status();
    let saved_body = saved.text().await.unwrap();
    assert!(saved_status.is_success(), "{saved_status}: {saved_body}");

    let stats: serde_json::Value = client
        .get(format!("{base_url}/api/storage/stats"))
        .bearer_auth("storage-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stats["max_bytes"], serde_json::json!(128_u64 * 1024 * 1024));
    assert!(stats["used_bytes"].as_u64().unwrap() > 0);

    handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .add_subtitle(&crate::models::Subtitle {
            speaker: None,
            id: None,
            conversation_id: None,
            text: "temporary history".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: crate::models::now_iso8601(),
            translations: Vec::new(),
        })
        .unwrap();
    let cleared = client
        .delete(format!("{base_url}/api/subtitles"))
        .bearer_auth("storage-token")
        .send()
        .await
        .unwrap();
    assert!(cleared.status().is_success());
    assert!(
        handle
            .state
            .content
            .db
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap()
            .is_empty()
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn storage_stats_http_reuses_cache_across_read_pool_and_invalidates_on_writes() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("storage-cache-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());

    handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .reset_dbstat_scan_count();

    // Poll GET /api/storage/stats 8 times (2 full cycles of the 4-connection read pool).
    let mut first_used = None;
    for _ in 0..8 {
        let stats: serde_json::Value = client
            .get(format!("{base_url}/api/storage/stats"))
            .bearer_auth("storage-cache-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let used = stats["used_bytes"].as_u64().unwrap();
        if let Some(expected) = first_used {
            assert_eq!(used, expected);
        } else {
            first_used = Some(used);
        }
    }
    assert_eq!(
        handle.state.content.db.lock().unwrap().dbstat_scan_count(),
        1,
        "repeated GET /api/storage/stats across read pool should execute dbstat only once"
    );

    // Adding subtitles invalidates the shared cache; next poll recomputes once.
    {
        let db = handle.state.content.db.lock().unwrap();
        for index in 0..6 {
            db.add_subtitle(&crate::models::Subtitle {
                speaker: None,
                id: None,
                conversation_id: None,
                text: format!("cached stats line {index} {}", "x".repeat(4_000)),
                language: Some("en".into()),
                started_at: None,
                ended_at: None,
                source: "speaker".into(),
                created_at: crate::models::now_iso8601(),
                translations: Vec::new(),
            })
            .unwrap();
        }
    }
    let after_write: serde_json::Value = client
        .get(format!("{base_url}/api/storage/stats"))
        .bearer_auth("storage-cache-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(after_write["used_bytes"].as_u64().unwrap() > first_used.unwrap());
    assert_eq!(
        handle.state.content.db.lock().unwrap().dbstat_scan_count(),
        2
    );

    // Updating quota propagates max_bytes to every read-only pool connection.
    let mut settings: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("storage-cache-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let updated_quota = 64_u64 * 1024 * 1024;
    settings["storage"]["subtitle_history_max_bytes"] = serde_json::json!(updated_quota);
    let saved = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("storage-cache-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert!(saved.status().is_success());
    let scans_after_quota = handle.state.content.db.lock().unwrap().dbstat_scan_count();
    for _ in 0..4 {
        let stats: serde_json::Value = client
            .get(format!("{base_url}/api/storage/stats"))
            .bearer_auth("storage-cache-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(stats["max_bytes"], serde_json::json!(updated_quota));
    }
    assert_eq!(
        handle.state.content.db.lock().unwrap().dbstat_scan_count(),
        scans_after_quota + 1
    );

    // Clearing subtitle history updates stats and caches the post-clear count.
    let cleared: serde_json::Value = client
        .delete(format!("{base_url}/api/subtitles"))
        .bearer_auth("storage-cache-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let scans_after_clear = handle.state.content.db.lock().unwrap().dbstat_scan_count();
    for _ in 0..4 {
        let stats: serde_json::Value = client
            .get(format!("{base_url}/api/storage/stats"))
            .bearer_auth("storage-cache-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(stats["used_bytes"], cleared["used_bytes"]);
    }
    assert_eq!(
        handle.state.content.db.lock().unwrap().dbstat_scan_count(),
        scans_after_clear
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn model_download_source_preference_is_loaded_persisted_and_applied_only_after_commit() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.storage.model_download_source = config::ModelDownloadSource::Official;
    config::save_config(&config_path, &config).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: config_path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("download-source-test".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base = format!("http://{}", handle.address());
    let official = "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/928ab958557df9aa2ef1c93e0e83c7ad0933fae2/Qwen3-ASR-0.6B-Q8_0.gguf";
    let mirror = "https://modelscope.cn/api/v1/models/ggml-org/Qwen3-ASR-0.6B-GGUF/repo?Revision=86222636b790fae434fb24c03c46fc817dfb27b2&FilePath=Qwen3-ASR-0.6B-Q8_0.gguf";
    assert_eq!(
        handle.model_manager.download_sources.urls(official).await,
        vec![official]
    );

    let response = client
        .get(format!("{base}/api/settings"))
        .bearer_auth("download-source-test")
        .send()
        .await
        .unwrap();
    let revision = response.headers()["x-vrcs-config-revision"].clone();
    let mut settings: serde_json::Value = response.json().await.unwrap();
    assert_eq!(settings["storage"]["model_download_source"], "official");
    settings["storage"]["model_download_source"] = "mirror".into();
    let response = client
        .put(format!("{base}/api/settings"))
        .bearer_auth("download-source-test")
        .header("x-vrcs-config-revision", revision)
        .json(&settings)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let revision = response.headers().get("x-vrcs-config-revision").cloned();
    let mut settings: serde_json::Value = response.json().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{settings}");
    let revision = revision.unwrap();
    assert_eq!(settings["storage"]["model_download_source"], "mirror");
    assert_eq!(
        handle.model_manager.download_sources.urls(official).await,
        vec![mirror, official]
    );
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config_path).unwrap()).unwrap();
    assert_eq!(saved["storage"]["model_download_source"], "mirror");

    // Block the atomic replacement to verify a failed save keeps the live preference.
    let saved_path = directory.path().join("saved.json");
    std::fs::rename(&config_path, &saved_path).unwrap();
    std::fs::create_dir(&config_path).unwrap();
    settings["storage"]["model_download_source"] = "official".into();
    let response = client
        .put(format!("{base}/api/settings"))
        .bearer_auth("download-source-test")
        .header("x-vrcs-config-revision", revision)
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    let error: serde_json::Value = response.json().await.unwrap();
    assert_eq!(error["code"], "settings.invalid");
    assert_eq!(
        handle.model_manager.download_sources.urls(official).await,
        vec![mirror, official]
    );
    std::fs::remove_dir(&config_path).unwrap();
    std::fs::rename(&saved_path, &config_path).unwrap();
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn conversation_http_catalog_and_pagination_are_stable() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("conversation-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    {
        let database = handle.state.content.db.lock().unwrap();
        for (text, created_at) in [
            ("before", "2026-01-01T00:00:00.000000Z"),
            ("middle", "2026-01-01T01:30:00.000000Z"),
            ("latest", "2026-01-01T03:00:00.000000Z"),
        ] {
            database
                .add_subtitle(&crate::models::Subtitle {
                    speaker: None,
                    id: None,
                    conversation_id: None,
                    text: text.into(),
                    language: Some("en".into()),
                    started_at: None,
                    ended_at: None,
                    source: "speaker".into(),
                    created_at: created_at.into(),
                    translations: Vec::new(),
                })
                .unwrap();
        }
    }

    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let catalog: serde_json::Value = client
        .get(format!("{base_url}/api/conversations"))
        .bearer_auth("conversation-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(catalog.get("legacy_imported").is_none());
    assert_eq!(catalog["conversations"].as_array().unwrap().len(), 1);
    let active = &catalog["conversations"][0];
    assert_eq!(active["subtitle_count"], 3);
    assert_eq!(active["automatic_title"], "before");
    let conversation_id = active["id"].as_str().unwrap();

    let page: serde_json::Value = client
        .get(format!(
            "{base_url}/api/conversations/{conversation_id}/subtitles?limit=2"
        ))
        .bearer_auth("conversation-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert_eq!(page["items"][0]["text"], "latest");
    assert_eq!(page["items"][1]["text"], "middle");
    assert_eq!(page["items"][0]["conversation_id"], conversation_id);
    assert_eq!(page["has_more"], true);
    let before_id = page["next_before_id"].as_i64().unwrap();

    let older_page: serde_json::Value = client
        .get(format!(
            "{base_url}/api/conversations/{conversation_id}/subtitles?limit=2&before_id={before_id}"
        ))
        .bearer_auth("conversation-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(older_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(older_page["items"][0]["text"], "before");
    assert_eq!(older_page["has_more"], false);
    assert!(older_page["next_before_id"].is_null());

    let patched: serde_json::Value = client
        .patch(format!("{base_url}/api/conversations/{conversation_id}"))
        .bearer_auth("conversation-token")
        .json(&serde_json::json!({
            "custom_title": "Renamed",
            "icon": "music"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let active = &patched["conversations"][0];
    assert_eq!(active["custom_title"], "Renamed");
    assert_eq!(active["icon"], "music");

    let patched_without_icon: serde_json::Value = client
        .patch(format!("{base_url}/api/conversations/{conversation_id}"))
        .bearer_auth("conversation-token")
        .json(&serde_json::json!({ "custom_title": "Renamed again" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let active = &patched_without_icon["conversations"][0];
    assert_eq!(active["custom_title"], "Renamed again");
    assert_eq!(active["icon"], "music");

    let cleared_icon: serde_json::Value = client
        .patch(format!("{base_url}/api/conversations/{conversation_id}"))
        .bearer_auth("conversation-token")
        .json(&serde_json::json!({ "icon": null }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let active = &cleared_icon["conversations"][0];
    assert_eq!(active["custom_title"], "Renamed again");
    assert!(active["icon"].is_null());

    let exported: serde_json::Value = client
        .get(format!(
            "{base_url}/api/conversations/{conversation_id}/export"
        ))
        .bearer_auth("conversation-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(exported["conversation"]["id"], conversation_id);
    assert_eq!(exported["conversation"]["custom_title"], "Renamed again");
    assert_eq!(
        exported["subtitles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["text"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["before", "middle", "latest"]
    );

    let missing_export = client
        .get(format!("{base_url}/api/conversations/missing-id/export"))
        .bearer_auth("conversation-token")
        .send()
        .await
        .unwrap();
    assert_eq!(missing_export.status(), reqwest::StatusCode::NOT_FOUND);

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn external_api_uses_a_separate_listener_and_route_surface() {
    let directory = tempfile::tempdir().unwrap();
    let config_path: PathBuf = directory.path().join("config.json");
    let external_port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut config = config::AppConfig::default();
    config.external_api.enabled = true;
    config.external_api.port = external_port;
    config::save_config(&config_path, &config).unwrap();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("internal-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let external = handle.external_api_address().unwrap();
    assert_ne!(external, handle.address());

    let client = crate::http_client();
    let health: serde_json::Value = client
        .get(format!("http://{external}/v1/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["api_version"], "1.0");
    assert_eq!(
        client
            .get(format!("http://{external}/api/settings"))
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::NOT_FOUND
    );
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn external_api_settings_reload_without_restarting_core() {
    let directory = tempfile::tempdir().unwrap();
    let core_port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let first_external_port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let second_external_port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(core_port),
        session_token: Some("internal-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let mut settings: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("internal-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    settings["external_api"]["enabled"] = serde_json::json!(true);
    settings["external_api"]["port"] = serde_json::json!(first_external_port);
    let response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("internal-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    settings = response.json().await.unwrap();
    assert_eq!(
        client
            .get(format!("http://127.0.0.1:{first_external_port}/v1/health"))
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );

    settings["external_api"]["port"] = serde_json::json!(second_external_port);
    let response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("internal-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    settings = response.json().await.unwrap();
    assert_eq!(
        client
            .get(format!("http://127.0.0.1:{second_external_port}/v1/health"))
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );

    settings["external_api"]["port"] = serde_json::json!(occupied_port);
    let response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("internal-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::CONFLICT);
    assert_eq!(
        client
            .get(format!("http://127.0.0.1:{second_external_port}/v1/health"))
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );

    settings["external_api"]["port"] = serde_json::json!(second_external_port);
    settings["external_api"]["enabled"] = serde_json::json!(false);
    let response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("internal-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    let status: serde_json::Value = client
        .get(format!("{base_url}/api/external-api/status"))
        .bearer_auth("internal-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["state"], "disabled");

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn external_api_startup_failure_does_not_stop_the_core() {
    let directory = tempfile::tempdir().unwrap();
    let config_path: PathBuf = directory.path().join("config.json");
    let occupied = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut config = config::AppConfig::default();
    config.external_api.enabled = true;
    config.external_api.port = occupied.local_addr().unwrap().port();
    config::save_config(&config_path, &config).unwrap();

    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("internal-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    assert!(handle.external_api_address().is_none());
    let status: serde_json::Value = crate::http_client()
        .get(format!(
            "http://{}/api/external-api/status",
            handle.address()
        ))
        .bearer_auth("internal-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["state"], "failed");
    assert!(
        status["error"]
            .as_str()
            .unwrap()
            .contains("Failed to listen for External API")
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn chatbox_send_is_stored_and_broadcast_as_conversation_message() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let udp = tokio::net::UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let mut settings: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    settings["osc"]["enabled"] = serde_json::json!(true);
    settings["osc"]["mute_sync_enabled"] = serde_json::json!(true);
    settings["osc"]["port"] = serde_json::json!(udp.local_addr().unwrap().port());
    let updated = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .json(&settings)
        .send()
        .await
        .unwrap();
    let updated_status = updated.status();
    let updated_body = updated.text().await.unwrap();
    assert_eq!(
        updated_status,
        reqwest::StatusCode::OK,
        "settings update failed: {updated_body}"
    );
    handle.state.integrations.osc.update_mute_status(Some(true));

    let mut subtitles = handle.state.content.subtitle_output.subscribe();
    let target_language = "sl-Latn-SI-rozaj-biske-1994";
    let sent = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&serde_json::json!({
            "original": "hello",
            "translation": "Živjo",
            "source_language": "en",
            "target_language": target_language,
            "send_mode": "bilingual",
            "message_format": "original_newline_translation",
            "custom_format": null,
            "overflow_policy": "smart_truncate"
        }))
        .send()
        .await
        .unwrap();
    let sent_status = sent.status();
    let sent_body = sent.text().await.unwrap();
    assert_eq!(
        sent_status,
        reqwest::StatusCode::OK,
        "Chatbox send failed: {sent_body}"
    );

    let mut buffer = [0u8; 1024];
    let length = tokio::time::timeout(std::time::Duration::from_secs(2), udp.recv(&mut buffer))
        .await
        .unwrap()
        .unwrap();
    let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
    let rosc::OscPacket::Message(message) = packet else {
        panic!("expected a chatbox OSC message");
    };
    assert_eq!(message.addr, "/chatbox/input");
    assert_eq!(
        message.args[0],
        rosc::OscType::String("hello\nŽivjo".into())
    );

    let streamed = match tokio::time::timeout(std::time::Duration::from_secs(1), subtitles.recv())
        .await
        .unwrap()
        .unwrap()
        .as_ref()
    {
        crate::subtitle_output::SubtitleLifecycleEvent::Final { subtitle, .. } => subtitle.clone(),
        other => panic!("expected Final lifecycle event, got {other:?}"),
    };
    assert_eq!(streamed.source, "chatbox");
    assert_eq!(streamed.text, "hello");
    assert_eq!(streamed.translations[0].text, "Živjo");

    let history: serde_json::Value = client
        .get(format!("{base_url}/api/subtitles?limit=10"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(history[0]["source"], "chatbox");
    assert_eq!(history[0]["translations"][0]["text"], "Živjo");
    assert_eq!(
        history[0]["translations"][0]["target_language"],
        target_language
    );
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn chatbox_send_supports_unitext_only_and_dual_output() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let osc_udp = tokio::net::UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let unitext_udp = tokio::net::UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();

    let payload = |text: &str| {
        serde_json::json!({
            "original": text,
            "translation": null,
            "source_language": null,
            "target_language": null,
            "send_mode": "original",
            "message_format": "original_newline_translation",
            "custom_format": null,
            "overflow_policy": "smart_truncate"
        })
    };

    // 1. Both disabled -> 409 chatbox.output_disabled
    let disabled_res = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&payload("hello"))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled_res.status(), reqwest::StatusCode::CONFLICT);
    let disabled_body: serde_json::Value = disabled_res.json().await.unwrap();
    assert_eq!(disabled_body["code"], "chatbox.output_disabled");

    // 2. UniText-only with auto (undetected) -> 409 unitext.not_detected
    let mut settings: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    settings["unitext"]["enabled"] = serde_json::json!(true);
    settings["unitext"]["tier"] = serde_json::json!("auto");
    settings["unitext"]["interval_ms"] = serde_json::json!(80);
    settings["unitext"]["port"] = serde_json::json!(unitext_udp.local_addr().unwrap().port());
    client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .json(&settings)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let not_detected_res = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&payload("hello"))
        .send()
        .await
        .unwrap();
    assert_eq!(not_detected_res.status(), reqwest::StatusCode::CONFLICT);
    let not_detected_body: serde_json::Value = not_detected_res.json().await.unwrap();
    assert_eq!(not_detected_body["code"], "unitext.not_detected");

    // 3. UniText-only with manual tier -> >144 chars preview & send succeed
    settings["unitext"]["tier"] = serde_json::json!("standard");
    client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .json(&settings)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let long_text = "x".repeat(180);
    let preview: serde_json::Value = client
        .post(format!("{base_url}/api/chatbox/preview"))
        .bearer_auth("test-token")
        .json(&payload(&long_text))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(preview["limit"].is_null());
    assert_eq!(preview["sendable"], true);
    assert_eq!(preview["char_count"], 180);

    let sent_unitext = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&payload(&long_text))
        .send()
        .await
        .unwrap();
    assert_eq!(sent_unitext.status(), reqwest::StatusCode::OK);
    let mut buf = [0u8; 2048];
    let len = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        unitext_udp.recv(&mut buf),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(len > 0);

    // 4. Both OSC and UniText enabled -> both receive packets concurrently
    settings["osc"]["enabled"] = serde_json::json!(true);
    settings["osc"]["mute_sync_enabled"] = serde_json::json!(false);
    settings["osc"]["port"] = serde_json::json!(osc_udp.local_addr().unwrap().port());
    client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .json(&settings)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let dual_res = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&payload("dual output"))
        .send()
        .await
        .unwrap();
    assert_eq!(dual_res.status(), reqwest::StatusCode::OK);

    let osc_len = tokio::time::timeout(std::time::Duration::from_secs(2), osc_udp.recv(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let (_, packet) = rosc::decoder::decode_udp(&buf[..osc_len]).unwrap();
    let rosc::OscPacket::Message(message) = packet else {
        panic!("expected a chatbox OSC message");
    };
    assert_eq!(message.addr, "/chatbox/input");
    assert_eq!(message.args[0], rosc::OscType::String("dual output".into()));

    let unitext_len = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        unitext_udp.recv(&mut buf),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(unitext_len > 0);

    // 5. Explicit output_target routes only to the chosen destination
    let mut unitext_only_payload = payload(&long_text);
    unitext_only_payload["output_target"] = serde_json::json!("unitext");
    let targeted_unitext = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&unitext_only_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(targeted_unitext.status(), reqwest::StatusCode::OK);
    let targeted_unitext_len = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        unitext_udp.recv(&mut buf),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(targeted_unitext_len > 0);
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(200),
            osc_udp.recv(&mut buf)
        )
        .await
        .is_err(),
        "output_target=unitext must not send to OSC"
    );

    let mut osc_only_payload = payload("osc target only");
    osc_only_payload["output_target"] = serde_json::json!("osc");
    let targeted_osc = client
        .post(format!("{base_url}/api/chatbox/messages"))
        .bearer_auth("test-token")
        .json(&osc_only_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(targeted_osc.status(), reqwest::StatusCode::OK);
    let targeted_osc_len =
        tokio::time::timeout(std::time::Duration::from_secs(2), osc_udp.recv(&mut buf))
            .await
            .unwrap()
            .unwrap();
    let (_, osc_packet) = rosc::decoder::decode_udp(&buf[..targeted_osc_len]).unwrap();
    let rosc::OscPacket::Message(osc_message) = osc_packet else {
        panic!("expected a chatbox OSC message");
    };
    assert_eq!(osc_message.addr, "/chatbox/input");
    assert_eq!(
        osc_message.args[0],
        rosc::OscType::String("osc target only".into())
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn microphone_test_requires_a_selected_input_and_stop_is_idempotent() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let rejected = client
        .post(format!("{base_url}/api/audio/microphone-test/start"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(
        rejected.status(),
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            reqwest::StatusCode::UNPROCESSABLE_ENTITY
        } else {
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        }
    );
    let body: serde_json::Value = rejected.json().await.unwrap();
    assert_eq!(
        body["code"],
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            "audio.microphone_test_disabled"
        } else {
            "platform.audio_unavailable"
        }
    );

    let stopped = client
        .post(format!("{base_url}/api/audio/microphone-test/stop"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(stopped.status(), reqwest::StatusCode::OK);
    let health: serde_json::Value = client
        .get(format!("{base_url}/health"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["microphone_test_running"], false);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn deferred_vad_does_not_block_core_startup() {
    let directory = tempfile::tempdir().unwrap();
    let expected_model_path = directory.path().join("models").join("silero_vad.onnx");
    let (preparation_started_tx, preparation_started_rx) = tokio::sync::oneshot::channel();
    let (mut preparation_complete_tx, preparation_complete_rx) = tokio::sync::oneshot::channel();

    // Hold model preparation open so startup cannot pass by finishing a real download.
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let handle = start_inner_with_vad_preparation(
            CoreOptions {
                config_path: directory.path().join("config.json"),
                host: Some("127.0.0.1".into()),
                port: Some(0),
                session_token: Some("test-token".into()),
                vad_model_path: None,
                asr_model_dir: None,
            },
            true,
            move |path, _| async move {
                assert_eq!(path, expected_model_path);
                preparation_started_tx.send(()).unwrap();
                preparation_complete_rx
                    .await
                    .map_err(|_| "Model preparation cancelled".to_string())
            },
        )
        .await
        .unwrap();

        preparation_started_rx.await.unwrap();
        assert!(!preparation_complete_tx.is_closed());
        assert!(
            !handle.vad_prepare_task.as_ref().unwrap().is_finished(),
            "model preparation must still be pending after startup"
        );
        assert_eq!(handle.vad_backend(), "energy");
        let response = crate::http_client()
            .get(format!("http://{}/health", handle.address()))
            .bearer_auth("test-token")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);

        handle.shutdown().await.unwrap();
        preparation_complete_tx.closed().await;
    })
    .await
    .expect("Core startup and shutdown must not wait for unfinished VAD preparation");
}

#[tokio::test]
async fn settings_update_switches_the_live_model_directory() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let token = handle.session_token().to_owned();
    let old_root = handle.model_manager.model_dir();
    assert_eq!(
        handle.state.content.local_translation_models.root(),
        old_root
    );
    assert_eq!(
        handle.state.config.local_ocr.model_dir(),
        crate::ocr::model_directory(&old_root)
    );
    let old_model_path = old_root.join("ggml-old.bin");
    std::fs::write(&old_model_path, b"legacy").unwrap();
    let old_ocr_model_path = handle.state.config.local_ocr.model_dir().join("det.onnx");
    std::fs::create_dir_all(old_ocr_model_path.parent().unwrap()).unwrap();
    std::fs::write(&old_ocr_model_path, b"ocr").unwrap();
    let client = crate::http_client();
    let settings_url = format!("http://{}/api/settings", handle.address());
    let mut settings: serde_json::Value = client
        .get(&settings_url)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    settings["storage"]["model_directory"] = serde_json::json!("custom/models");

    let response = client
        .put(settings_url)
        .bearer_auth(&token)
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let new_root = directory.path().join("custom").join("models");
    assert_eq!(handle.model_manager.model_dir(), new_root);
    assert_eq!(
        handle.state.content.local_translation_models.root(),
        new_root
    );
    assert_eq!(
        handle.state.config.local_ocr.model_dir(),
        crate::ocr::model_directory(&new_root)
    );
    assert!(new_root.is_dir());
    assert_eq!(std::fs::read(&old_model_path).unwrap(), b"legacy");
    assert_eq!(
        std::fs::read(crate::ocr::model_directory(&new_root).join("det.onnx")).unwrap(),
        b"ocr"
    );
    assert!(!old_ocr_model_path.exists());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn startup_moves_legacy_ocr_models_into_shared_storage() {
    let directory = tempfile::tempdir().unwrap();
    let legacy_directory = directory
        .path()
        .join("models")
        .join("ocr")
        .join("ppocrv6-small");
    std::fs::create_dir_all(&legacy_directory).unwrap();
    let legacy_model = legacy_directory.join("det.onnx");
    std::fs::write(&legacy_model, b"legacy-ocr").unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    assert_eq!(
        handle.state.config.local_ocr.model_dir(),
        crate::ocr::model_directory(&handle.model_manager.model_dir())
    );
    assert_eq!(
        std::fs::read(
            crate::ocr::model_directory(&handle.model_manager.model_dir()).join("det.onnx")
        )
        .unwrap(),
        b"legacy-ocr"
    );
    assert!(!legacy_model.exists());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn deleting_selected_qwen_package_clears_selection() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let response = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    let revision = response.headers()["X-VRCS-Config-Revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut settings: serde_json::Value = response.json().await.unwrap();
    settings["asr"]["backend"] = serde_json::json!(crate::config::QWEN_MANAGED_BACKEND);
    let response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .header("X-VRCS-Config-Revision", revision)
        .json(&settings)
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let package = settings["asr"]["managed_qwen"]["package_id"]
        .as_str()
        .unwrap();
    handle
        .state
        .capture
        .capture_requested
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let response = client
        .delete(format!("{base_url}/api/asr/local-models/qwen/{package}"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let saved: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved["asr"]["managed_qwen"]["package_id"], "");
    assert!(
        !handle
            .state
            .capture
            .capture_requested
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    assert_eq!(
        client
            .put(format!("{base_url}/api/settings"))
            .bearer_auth("test-token")
            .json(&saved)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );
    let mut saved = saved;
    saved["asr"]["managed_qwen"]["package_id"] = serde_json::json!(package);
    assert_eq!(
        client
            .put(format!("{base_url}/api/settings"))
            .bearer_auth("test-token")
            .json(&saved)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::OK
    );
    let response = client
        .delete(format!("{base_url}/api/asr/local-models/qwen/{package}"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let saved: serde_json::Value = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved["asr"]["backend"], crate::config::QWEN_MANAGED_BACKEND);
    assert_eq!(saved["asr"]["managed_qwen"]["package_id"], "");
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn websocket_accepts_query_token_without_authorization_header() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let response = crate::http_client()
        .get(format!("http://{}/ws?token=test-token", handle.address()))
        .header(reqwest::header::CONNECTION, "Upgrade")
        .header(reqwest::header::UPGRADE, "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), reqwest::StatusCode::SWITCHING_PROTOCOLS);
    drop(response);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn websocket_query_token_does_not_weaken_rest_authentication() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let health = client
        .get(format!("{base_url}/health"))
        .send()
        .await
        .unwrap();
    let websocket = client
        .get(format!("{base_url}/ws?token=wrong-token"))
        .header(reqwest::header::CONNECTION, "Upgrade")
        .header(reqwest::header::UPGRADE, "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .send()
        .await
        .unwrap();

    assert_eq!(health.status(), reqwest::StatusCode::UNAUTHORIZED);
    assert_eq!(websocket.status(), reqwest::StatusCode::UNAUTHORIZED);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn websocket_rejects_untrusted_browser_origin() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let response = crate::http_client()
        .get(format!("http://{}/ws?token=test-token", handle.address()))
        .header(reqwest::header::ORIGIN, "https://example.com")
        .header(reqwest::header::CONNECTION, "Upgrade")
        .header(reqwest::header::UPGRADE, "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn dictionary_import_accepts_bodies_larger_than_axum_default() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let token = handle.session_token().to_owned();
    let response = crate::http_client()
        .post(format!(
            "http://{}/api/dictionaries/import",
            handle.address()
        ))
        .bearer_auth(token)
        .body(vec![0; 3 * 1024 * 1024])
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn loopback_without_supplied_token_is_still_authenticated() {
    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let url = format!("http://{}/health", handle.address());
    let unauthorized = client.get(&url).send().await.unwrap();
    let authorized = client
        .get(url)
        .bearer_auth(handle.session_token())
        .send()
        .await
        .unwrap();

    assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
    assert_eq!(authorized.status(), reqwest::StatusCode::OK);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_closes_an_active_websocket() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let directory = tempfile::tempdir().unwrap();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let mut stream = tokio::net::TcpStream::connect(handle.address())
        .await
        .unwrap();
    let request = format!(
        "GET /ws?token=test-token HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        handle.address()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = [0u8; 512];
    let read = stream.read(&mut response).await.unwrap();
    assert!(String::from_utf8_lossy(&response[..read]).contains("101 Switching Protocols"));

    tokio::time::timeout(std::time::Duration::from_secs(2), handle.shutdown())
        .await
        .expect("shutdown timed out")
        .unwrap();
}

#[tokio::test]
async fn startup_rejects_invalid_persisted_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = crate::config::AppConfig::default();
    config.storage.subtitle_history_max_bytes = 0;
    std::fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();

    let error = start(CoreOptions {
        config_path,
        host: None,
        port: Some(0),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .err()
    .expect("invalid config must fail");

    assert!(error.contains("subtitle_history_max_bytes"));
}

#[tokio::test]
async fn non_loopback_binding_requires_session_token() {
    let directory = tempfile::tempdir().unwrap();
    let error = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("0.0.0.0".into()),
        port: Some(0),
        session_token: None,
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .err()
    .expect("unauthenticated external binding must fail");

    assert!(error.contains("VRCS_SESSION_TOKEN"));
}

#[tokio::test]
async fn concurrent_api_profile_creates_do_not_lose_updates() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let url = format!("http://{}/api/profile", handle.address());
    let mut requests = tokio::task::JoinSet::new();
    for index in 0..16 {
        let client = client.clone();
        let url = url.clone();
        requests.spawn(async move {
            let response = client
                .post(url)
                .bearer_auth("test-token")
                .json(&serde_json::json!({
                    "name": format!("DeepL {index}"),
                    "provider": "deepl",
                    "enabled_capabilities": ["text_translation"]
                }))
                .send()
                .await
                .unwrap();
            let status = response.status();
            let body = response.text().await.unwrap();
            (status, body)
        });
    }
    while let Some(result) = requests.join_next().await {
        let (status, body) = result.unwrap();
        assert_eq!(status, reqwest::StatusCode::OK, "{body}");
    }

    let profiles: serde_json::Value = client
        .get(url)
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = profiles["profiles"].as_array().unwrap();
    let user_count = items
        .iter()
        .filter(|item| item["managed"] != serde_json::json!(true))
        .count();
    assert_eq!(user_count, 16);
    assert!(items.iter().any(|item| {
        item["id"] == crate::providers::MANAGED_INDEX_TRANSLATE_PROFILE_ID
            && item["managed"] == serde_json::json!(true)
    }));
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn api_profile_diagnostic_disconnect_stops_the_upstream_request() {
    let (started, mut completion_started) = tokio::sync::mpsc::unbounded_channel();
    let (dropped, mut completion_dropped) = tokio::sync::mpsc::unbounded_channel();
    struct NotifyDrop(tokio::sync::mpsc::UnboundedSender<()>);
    impl Drop for NotifyDrop {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let upstream = axum::Router::new()
        .route(
            "/v1/models",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({ "data": [{ "id": "chat-test" }] }))
            }),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(move || {
                let started = started.clone();
                let guard = NotifyDrop(dropped.clone());
                async move {
                    let body = futures_util::stream::once(async move {
                        let _guard = guard;
                        let _ = started.send(());
                        std::future::pending::<Result<String, std::io::Error>>().await
                    });
                    axum::body::Body::from_stream(body)
                }
            }),
        );
    let worker = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config.asr.api_profiles.push(config::ApiProfile {
        id: "cancel-test".into(),
        name: "Cancel test".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{upstream_address}/v1")),
        auth_mode: config::ApiAuthMode::None,
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
        timeout_ms: 30_000,
        ..Default::default()
    });
    config::save_config(&config_path, &config).unwrap();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let url = format!(
        "http://{}/api/profile/cancel-test/test?capability=text_generation&model=chat-test",
        handle.address()
    );
    let request = tokio::spawn(async move {
        crate::http_client_builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(url)
            .bearer_auth("test-token")
            .send()
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), completion_started.recv())
        .await
        .expect("The diagnostic must reach the upstream completion")
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    let stopped =
        tokio::time::timeout(std::time::Duration::from_secs(2), completion_dropped.recv()).await;
    handle.shutdown().await.unwrap();
    worker.abort();
    assert_eq!(
        stopped.expect("Disconnect must cancel the upstream body"),
        Some(())
    );
}

#[tokio::test]
async fn api_profile_model_catalogs_only_contact_the_service_when_needed() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let requests = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&requests);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = listener.local_addr().unwrap();
    let router = axum::Router::new().route(
        "/v1/models",
        axum::routing::get(move || {
            let requests = Arc::clone(&observed);
            async move {
                requests.fetch_add(1, Ordering::SeqCst);
                axum::Json(serde_json::json!({ "data": [{ "id": "test-model" }] }))
            }
        }),
    );
    let worker = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.asr.api_profiles.push(config::ApiProfile {
        id: "cached-models".into(),
        name: "Cached models".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{upstream}/v1")),
        auth_mode: config::ApiAuthMode::None,
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
        ..Default::default()
    });
    config.asr.api_profiles.push(config::ApiProfile {
        id: "static-models".into(),
        name: "Static models".into(),
        provider: providers::GROQ_PROVIDER.into(),
        enabled_capabilities: vec![providers::CAPABILITY_SPEECH_TO_TEXT.into()],
        ..Default::default()
    });
    config::save_config(&config_path, &config).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    for (query, expected) in [
        ("?cached_only=true", 0),
        ("", 1),
        ("", 1),
        ("?refresh=true", 2),
    ] {
        let response = client
            .get(format!(
                "http://{}/api/profile/cached-models/models{query}",
                handle.address()
            ))
            .bearer_auth("test-token")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let catalog: serde_json::Value = response.json().await.unwrap();
        assert_eq!(requests.load(Ordering::SeqCst), expected);
        assert_eq!(
            catalog["models"].as_array().unwrap().len(),
            usize::from(expected > 0)
        );
        assert_eq!(catalog["updated_at"].is_null(), expected == 0);
    }
    let response = client
        .get(format!(
            "http://{}/api/profile/static-models/services/{}/models",
            handle.address(),
            providers::SERVICE_GROQ_TRANSCRIPTION
        ))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let catalog: serde_json::Value = response.json().await.unwrap();
    assert!(!catalog["models"].as_array().unwrap().is_empty());
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    handle.shutdown().await.unwrap();
    worker.abort();
}

#[cfg(windows)]
#[tokio::test]
async fn api_profile_update_rolls_back_credentials_when_config_cannot_be_saved() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let profile_id = uuid::Uuid::new_v4().to_string();
    let provider = providers::OPENAI_COMPATIBLE_PROVIDER;
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    struct CredentialCleanup(String);
    impl Drop for CredentialCleanup {
        fn drop(&mut self) {
            let _ = credentials::delete_credential(&self.0, providers::OPENAI_COMPATIBLE_PROVIDER);
        }
    }
    let _cleanup = CredentialCleanup(profile_id.clone());
    let mut config = config::AppConfig::default();
    config.asr.api_profiles.push(config::ApiProfile {
        id: profile_id.clone(),
        name: "Before".into(),
        provider: provider.into(),
        base_url: Some("https://before.example/v1".into()),
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_TRANSLATION.into()],
        ..Default::default()
    });
    config::save_config(&config_path, &config).unwrap();
    credentials::write_credential(&profile_id, provider, "initial-test-key").unwrap();
    let handle = start(CoreOptions {
        config_path: config_path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let url = format!("http://{}/api/profile/{profile_id}", handle.address());
    let update = |body: serde_json::Value| client.put(&url).bearer_auth("test-token").json(&body);
    let rejected = update(serde_json::json!({ "base_url": "https://other.example/v1" }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), reqwest::StatusCode::CONFLICT);
    let saved = update(serde_json::json!({ "name": "Saved", "api_key": "saved-test-key" }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        saved.status(),
        reqwest::StatusCode::OK,
        "{}",
        saved.text().await.unwrap()
    );

    let backup_path = directory.path().join("before-failure.json");
    std::fs::rename(&config_path, &backup_path).unwrap();
    std::fs::create_dir(&config_path).unwrap();
    let failed = update(serde_json::json!({ "name": "Failed", "api_key": "failed-test-key" }))
        .send()
        .await
        .unwrap();
    std::fs::remove_dir(&config_path).unwrap();
    std::fs::rename(&backup_path, &config_path).unwrap();
    let stored_key = credentials::read_stored_credential(&profile_id, provider).unwrap();
    let profiles: serde_json::Value = client
        .get(format!("http://{}/api/profile", handle.address()))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    handle.shutdown().await.unwrap();
    assert!(!failed.status().is_success());
    assert_eq!(stored_key.as_deref(), Some("saved-test-key"));
    assert_eq!(profiles["profiles"][0]["name"], "Saved");
    let persisted = std::fs::read_to_string(config_path).unwrap();
    assert!(!persisted.contains("test-key"));
    assert!(persisted.contains("Saved"));
}

#[tokio::test]
async fn stale_settings_cannot_restore_a_deleted_api_profile() {
    let directory = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path: directory.path().join("config.json"),
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("test-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let preflight = client
        .request(reqwest::Method::OPTIONS, format!("{base_url}/api/settings"))
        .header("Origin", "http://tauri.localhost")
        .header("Access-Control-Request-Method", "PUT")
        .header(
            "Access-Control-Request-Headers",
            "content-type,x-vrcs-config-revision",
        )
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), reqwest::StatusCode::OK);
    assert!(
        preflight
            .headers()
            .get("access-control-allow-headers")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("x-vrcs-config-revision")
    );

    let initial_response = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .header("Origin", "http://tauri.localhost")
        .send()
        .await
        .unwrap();
    assert!(
        initial_response
            .headers()
            .get("access-control-expose-headers")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("x-vrcs-config-revision")
    );
    let initial_revision = initial_response
        .headers()
        .get("x-vrcs-config-revision")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let initial_settings: serde_json::Value = initial_response.json().await.unwrap();
    let response = client
        .post(format!("{base_url}/api/profile"))
        .bearer_auth("test-token")
        .json(&serde_json::json!({
            "name": "Temporary Alibaba",
            "provider": "alibaba_cloud",
            "enabled_capabilities": ["speech_to_text"],
            "region": "china_beijing",
            "workspace_id": "test-workspace"
        }))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body = response.text().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{body}");
    let created: serde_json::Value = serde_json::from_str(&body).unwrap();
    let profile_id = created["id"].as_str().unwrap();
    let rejected = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .header("x-vrcs-config-revision", initial_revision)
        .json(&initial_settings)
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), reqwest::StatusCode::CONFLICT);
    let rejected_body: serde_json::Value = rejected.json().await.unwrap();
    assert_eq!(rejected_body["code"], "settings.stale");

    let settings_response = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    let profile_revision = settings_response
        .headers()
        .get("x-vrcs-config-revision")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let mut stale_settings: serde_json::Value = settings_response.json().await.unwrap();
    stale_settings["asr"]["backend"] = serde_json::json!("qwen_realtime");
    stale_settings["asr"]["active_profile_id"] = serde_json::json!(profile_id);
    stale_settings = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .header("x-vrcs-config-revision", profile_revision)
        .json(&stale_settings)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(stale_settings["asr"]["backend"], "qwen_realtime");
    assert_eq!(
        stale_settings["asr"]["active_profile_id"],
        serde_json::json!(profile_id)
    );

    let persisted_before_preview = std::fs::read(directory.path().join("config.json")).unwrap();
    for (method, input) in [
        (
            reqwest::Method::PUT,
            serde_json::json!({
                "enabled_capabilities": ["text_generation"],
                "api_key": "preview-must-not-save-this-key"
            }),
        ),
        (reqwest::Method::DELETE, serde_json::Value::Null),
    ] {
        let preview = client
            .request(
                method,
                format!("{base_url}/api/profile/{profile_id}?dry_run=true"),
            )
            .bearer_auth("test-token")
            .json(&input)
            .send()
            .await
            .unwrap();
        assert_eq!(preview.status(), reqwest::StatusCode::OK);
        let body: serde_json::Value = preview.json().await.unwrap();
        assert_eq!(body["side_effects"][0]["kind"], "transcription");
        assert_eq!(
            std::fs::read(directory.path().join("config.json")).unwrap(),
            persisted_before_preview
        );
        let listed: serde_json::Value = client
            .get(format!("{base_url}/api/profile"))
            .bearer_auth("test-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(listed["profiles"][0]["active"], true);
        assert_eq!(
            listed["profiles"][0]["credential"]["stored_configured"],
            false
        );
    }

    let deleted = client
        .delete(format!("{base_url}/api/profile/{profile_id}"))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), reqwest::StatusCode::OK);

    stale_settings["osc"]["port"] = serde_json::json!(9001);
    // A queued edit rebased after a 409 can have a fresh revision but still
    // refer to the deleted profile. Reject the entire edit, including OSC.
    let read = || {
        client
            .get(format!("{base_url}/api/settings"))
            .bearer_auth("test-token")
    };
    let latest = read().send().await.unwrap();
    let revision = latest.headers()["x-vrcs-config-revision"].clone();
    let original: serde_json::Value = latest.json().await.unwrap();
    let persisted = std::fs::read(directory.path().join("config.json")).unwrap();
    for (body, code) in [
        (
            stale_settings.clone(),
            "settings.recognition_profile_unavailable",
        ),
        (
            {
                let mut body = original.clone();
                body["model_defaults"]["translation"] = serde_json::json!({
                    "backend": "api", "profile_id": profile_id, "model": "test-model"
                });
                body
            },
            "settings.translation_profile_unavailable",
        ),
    ] {
        let rejected = client
            .put(format!("{base_url}/api/settings"))
            .bearer_auth("test-token")
            .header("x-vrcs-config-revision", revision.clone())
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(rejected.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            rejected.json::<serde_json::Value>().await.unwrap()["code"],
            code
        );
        let after = read().send().await.unwrap();
        assert_eq!(after.headers()["x-vrcs-config-revision"], revision);
        assert_eq!(after.json::<serde_json::Value>().await.unwrap(), original);
        assert_eq!(
            std::fs::read(directory.path().join("config.json")).unwrap(),
            persisted
        );
    }

    // Legacy clients without a revision still keep the protected selection.
    let saved: serde_json::Value = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("test-token")
        .json(&stale_settings)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(saved["asr"]["api_profiles"].as_array().unwrap().is_empty());
    assert_eq!(saved["asr"]["backend"], crate::config::QWEN_MANAGED_BACKEND);
    assert!(saved["asr"]["active_profile_id"].is_null());
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn websocket_sends_initial_snapshot_targeted_deltas_and_resync_when_lagged() {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("delta-token".into()),
        vad_model_path: Some(directory.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    // Seed one historical conversation and one active conversation.
    let (historical_id, active_id) = {
        let mut db = handle.state.content.db.lock().unwrap();
        db.add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Historical subtitle".into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "microphone".into(),
            created_at: models::now_iso8601(),
            translations: Vec::new(),
        })
        .unwrap();
        let catalog = db.create_conversation().unwrap();
        let hist = catalog
            .conversations
            .iter()
            .find(|c| !c.active)
            .unwrap()
            .id
            .clone();
        let act = catalog
            .conversations
            .iter()
            .find(|c| c.active)
            .unwrap()
            .id
            .clone();
        (hist, act)
    };

    let ws_url = format!("ws://{}/ws?token=delta-token", handle.address());
    let (mut socket, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();

    async fn next_json(
        socket: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    ) -> serde_json::Value {
        loop {
            let msg = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
                .await
                .expect("ws frame timeout")
                .expect("ws stream open")
                .expect("ws message ok");
            if let WsMessage::Text(text) = msg {
                return serde_json::from_str(text.as_str()).unwrap();
            }
        }
    }

    // 1. Initial connect delivers connected + full conversation_catalog snapshot.
    assert_eq!(next_json(&mut socket).await["type"], "connected");
    let initial = next_json(&mut socket).await;
    assert_eq!(initial["type"], "conversation_catalog");
    assert_eq!(
        initial["catalog"]["conversations"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // 2. PATCH /api/conversations/:id returns full HTTP catalog and broadcasts conversation_updated delta.
    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let patched: serde_json::Value = client
        .patch(format!("{base_url}/api/conversations/{active_id}"))
        .bearer_auth("delta-token")
        .json(&serde_json::json!({ "custom_title": "Renamed Active" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(patched["conversations"].as_array().unwrap().len(), 2);

    let updated = next_json(&mut socket).await;
    assert_eq!(updated["type"], "conversation_updated");
    assert_eq!(updated["conversation"]["id"], active_id);
    assert_eq!(updated["conversation"]["custom_title"], "Renamed Active");

    // 3. DELETE /api/conversations/:id (non-active) returns full HTTP catalog and broadcasts conversation_deleted delta.
    let deleted_resp: serde_json::Value = client
        .delete(format!("{base_url}/api/conversations/{historical_id}"))
        .bearer_auth("delta-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(deleted_resp["conversations"].as_array().unwrap().len(), 1);

    let deleted = next_json(&mut socket).await;
    assert_eq!(deleted["type"], "conversation_deleted");
    assert_eq!(deleted["id"], historical_id);

    // 4. Lagging the broadcast channel (capacity 50) triggers resync_required.
    let active_row = handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .conversation_by_id(&active_id)
        .unwrap()
        .unwrap();
    for _ in 0..80 {
        conversation_catalog::publish_conversation_updated(
            &handle.state.content.conversation_catalog_tx,
            &active_row,
        );
    }
    let mut saw_resync = false;
    for _ in 0..100 {
        let frame = next_json(&mut socket).await;
        if frame["type"] == "resync_required" {
            saw_resync = true;
            break;
        }
    }
    assert!(
        saw_resync,
        "lagged WebSocket client must receive resync_required"
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn get_settings_and_mcp_snapshot_do_not_wait_on_config_control_and_hide_uncommitted_candidates()
 {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("snapshot-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let client = crate::http_client_builder().build().unwrap();
    let base_url = format!("http://{}", handle.address());
    let initial_response = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("snapshot-token")
        .send()
        .await
        .unwrap();
    assert_eq!(initial_response.status(), reqwest::StatusCode::OK);
    let initial_revision = initial_response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let initial_body: serde_json::Value = initial_response.json().await.unwrap();
    let original_player_id = initial_body["vrchat_player_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Hold config_control to simulate an active mutation (e.g. SettingsChangePlan::apply or Qwen delete)
    // and publish an uncommitted candidate into state.config.config (simulating change_plan.rs:L202).
    let control_guard = handle.state.config.config_control.lock().await;
    {
        let mut config = handle.state.config.config.write().unwrap();
        config.vrchat_player_id = "usr_uncommitted_candidate".into();
    }

    // GET /api/settings must return promptly without waiting for config_control,
    // and must serve the last committed snapshot rather than the uncommitted candidate.
    let concurrent_response = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        client
            .get(format!("{base_url}/api/settings"))
            .bearer_auth("snapshot-token")
            .send(),
    )
    .await
    .expect("GET /api/settings must not block while config_control is held")
    .unwrap();
    assert_eq!(concurrent_response.status(), reqwest::StatusCode::OK);
    let concurrent_revision = concurrent_response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let concurrent_body: serde_json::Value = concurrent_response.json().await.unwrap();
    assert_eq!(concurrent_revision, initial_revision);
    assert_eq!(concurrent_body["vrchat_player_id"], original_player_id);

    // MCP get_settings_payload must read from the exact same committed snapshot.
    let mcp_payload =
        crate::mcp::get_settings_payload(&handle.state, None).expect("MCP settings payload");
    assert_eq!(mcp_payload["revision"], initial_revision);
    assert_eq!(
        mcp_payload["settings"]["vrchat_player_id"],
        original_player_id
    );

    // Simulate rollback restoring state.config.config and releasing config_control.
    {
        let mut config = handle.state.config.config.write().unwrap();
        config.vrchat_player_id = original_player_id.clone();
    }
    drop(control_guard);

    // Revision bump via publish_committed must atomically advance the committed snapshot.
    let current = handle.state.config.config.read().unwrap().clone();
    let bumped = handle.state.config.publish_committed(current);
    let expected_bumped_token = format!("{}:{bumped}", handle.state.config.config_epoch);
    let after_bump = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("snapshot-token")
        .send()
        .await
        .unwrap();
    assert_eq!(
        after_bump.headers()["x-vrcs-config-revision"]
            .to_str()
            .unwrap(),
        expected_bumped_token
    );
    let mcp_after_bump = crate::mcp::get_settings_payload(&handle.state, None)
        .expect("MCP settings payload after bump");
    assert_eq!(mcp_after_bump["revision"], expected_bumped_token);

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn get_settings_never_observes_rolled_back_candidate_during_settings_change_plan_apply() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("rollback-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let initial_response = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("rollback-token")
        .send()
        .await
        .unwrap();
    let initial_revision = initial_response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let initial_settings: serde_json::Value = initial_response.json().await.unwrap();

    // Occupy a local TCP port so external_api.apply fails after state.config.config is tentatively updated.
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();

    let stop_reader = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader_stop = std::sync::Arc::clone(&stop_reader);
    let reader_client = client.clone();
    let reader_url = format!("{base_url}/api/settings");
    let reader_state = std::sync::Arc::clone(&handle.state);
    let expected_revision = initial_revision.clone();

    let reader_task = tokio::spawn(async move {
        let mut reads = 0usize;
        while !reader_stop.load(std::sync::atomic::Ordering::Relaxed) {
            let response = reader_client
                .get(&reader_url)
                .bearer_auth("rollback-token")
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), reqwest::StatusCode::OK);
            let rev = response.headers()["x-vrcs-config-revision"]
                .to_str()
                .unwrap()
                .to_owned();
            let body: serde_json::Value = response.json().await.unwrap();
            assert_eq!(rev, expected_revision);
            assert_ne!(body["vrchat_player_id"], "usr_rolled_back_candidate");
            assert_eq!(body["external_api"]["enabled"], false);

            let mcp_payload = crate::mcp::get_settings_payload(&reader_state, None).unwrap();
            assert_eq!(mcp_payload["revision"], expected_revision);
            assert_ne!(
                mcp_payload["settings"]["vrchat_player_id"],
                "usr_rolled_back_candidate"
            );
            reads += 1;
            tokio::task::yield_now().await;
        }
        reads
    });

    for _ in 0..3 {
        let mut failing_candidate = initial_settings.clone();
        failing_candidate["vrchat_player_id"] = serde_json::json!("usr_rolled_back_candidate");
        failing_candidate["features"]["external_api"] = serde_json::json!(true);
        failing_candidate["external_api"]["enabled"] = serde_json::json!(true);
        failing_candidate["external_api"]["host"] = serde_json::json!("127.0.0.1");
        failing_candidate["external_api"]["port"] = serde_json::json!(occupied_port);
        let response = client
            .put(format!("{base_url}/api/settings"))
            .bearer_auth("rollback-token")
            .header("x-vrcs-config-revision", &initial_revision)
            .json(&failing_candidate)
            .send()
            .await
            .unwrap();
        assert!(
            !response.status().is_success(),
            "expected occupied port to trigger SettingsChangePlan::apply rollback"
        );
    }

    stop_reader.store(true, std::sync::atomic::Ordering::Relaxed);
    let read_count = reader_task.await.unwrap();
    assert!(read_count > 0);
    drop(occupied);

    // A valid update using initial_revision still succeeds, and a stale edit using initial_revision returns 409 settings.stale.
    let mut committed_candidate = initial_settings.clone();
    committed_candidate["vrchat_player_id"] = serde_json::json!("usr_committed_after_rollback");
    let ok_response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("rollback-token")
        .header("x-vrcs-config-revision", &initial_revision)
        .json(&committed_candidate)
        .send()
        .await
        .unwrap();
    assert_eq!(ok_response.status(), reqwest::StatusCode::OK);
    let new_revision = ok_response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_ne!(new_revision, initial_revision);

    let stale_response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("rollback-token")
        .header("x-vrcs-config-revision", &initial_revision)
        .json(&committed_candidate)
        .send()
        .await
        .unwrap();
    assert_eq!(stale_response.status(), reqwest::StatusCode::CONFLICT);
    let stale_body: serde_json::Value = stale_response.json().await.unwrap();
    assert_eq!(stale_body["code"], "settings.stale");

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn failed_settings_change_plan_apply_leaves_committed_watch_and_slices_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("rollback-watch-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let committed_rx = handle.state.config.subscribe_committed();
    let features_rx = handle.subscribe_features();
    let effective_rx = handle.subscribe_effective_config();
    let vr_overlay_override_rx = handle.subscribe_vr_overlay_override();

    let initial_revision = handle.state.config.committed_revision();
    let initial_snapshot = handle.state.config.committed_snapshot();
    let initial_features = features_rx.borrow().clone();
    let initial_vision = effective_rx.borrow().vision().clone();
    let initial_vr_overlay = (
        effective_rx.borrow().vr_overlay().clone(),
        effective_rx.borrow().ocr().clone(),
    );
    let initial_overlay_override = *vr_overlay_override_rx.borrow();

    let client = crate::http_client();
    let base_url = format!("http://{}", handle.address());
    let initial_response = client
        .get(format!("{base_url}/api/settings"))
        .bearer_auth("rollback-watch-token")
        .send()
        .await
        .unwrap();
    let initial_revision_header = initial_response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut failing_candidate: serde_json::Value = initial_response.json().await.unwrap();

    // Occupy a local TCP port so external_api.apply fails after staging in-memory config.
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();

    failing_candidate["features"]["external_api"] = serde_json::json!(true);
    failing_candidate["features"]["vr_overlay"] = serde_json::json!(!initial_features.vr_overlay);
    failing_candidate["features"]["visual_question_answering"] =
        serde_json::json!(!initial_features.visual_question_answering);
    failing_candidate["vision"]["enabled"] = serde_json::json!(!initial_vision.enabled);
    failing_candidate["vr_overlay"]["enabled"] = serde_json::json!(!initial_vr_overlay.0.enabled);
    failing_candidate["external_api"]["enabled"] = serde_json::json!(true);
    failing_candidate["external_api"]["host"] = serde_json::json!("127.0.0.1");
    failing_candidate["external_api"]["port"] = serde_json::json!(occupied_port);

    let response = client
        .put(format!("{base_url}/api/settings"))
        .bearer_auth("rollback-watch-token")
        .header("x-vrcs-config-revision", &initial_revision_header)
        .json(&failing_candidate)
        .send()
        .await
        .unwrap();
    assert!(
        !response.status().is_success(),
        "expected occupied port to trigger SettingsChangePlan::apply rollback"
    );

    assert_eq!(handle.state.config.committed_revision(), initial_revision);
    let after_snapshot = handle.state.config.committed_snapshot();
    assert_eq!(after_snapshot.revision, initial_revision);
    assert_eq!(after_snapshot.config, initial_snapshot.config);
    assert!(!committed_rx.has_changed().unwrap());
    assert!(!features_rx.has_changed().unwrap());
    assert!(!effective_rx.has_changed().unwrap());
    assert!(!vr_overlay_override_rx.has_changed().unwrap());
    assert_eq!(*features_rx.borrow(), initial_features);
    assert_eq!(*effective_rx.borrow().vision(), initial_vision);
    assert_eq!(
        (
            effective_rx.borrow().vr_overlay().clone(),
            effective_rx.borrow().ocr().clone(),
        ),
        initial_vr_overlay
    );
    assert_eq!(*vr_overlay_override_rx.borrow(), initial_overlay_override);

    drop(occupied);
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn vrcx_test_connection_does_not_block_get_or_put_settings() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message as WsMessage;

    static VRCX_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    struct VrcxTokenEnvGuard {
        previous: Option<std::ffi::OsString>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }
    impl VrcxTokenEnvGuard {
        fn set(value: &str) -> Self {
            let lock = VRCX_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let previous = std::env::var_os("VRCS_VRCX_INTEGRATION_TOKEN");
            // SAFETY: serialized by VRCX_ENV_LOCK in test process.
            unsafe { std::env::set_var("VRCS_VRCX_INTEGRATION_TOKEN", value) };
            Self {
                previous,
                _lock: lock,
            }
        }
    }
    impl Drop for VrcxTokenEnvGuard {
        fn drop(&mut self) {
            match &self.previous {
                Some(prev) => unsafe { std::env::set_var("VRCS_VRCX_INTEGRATION_TOKEN", prev) },
                None => unsafe { std::env::remove_var("VRCS_VRCX_INTEGRATION_TOKEN") },
            }
        }
    }

    let _token_guard = VrcxTokenEnvGuard::set("test-vrcx-token");

    // Start a local mock VRCX-0 WebSocket server that holds the connection open until released.
    let vrcx_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vrcx_port = vrcx_listener.local_addr().unwrap().port();
    let (connected_tx, connected_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    let mock_vrcx_server = tokio::spawn(async move {
        let (stream, _) = vrcx_listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let _ = connected_tx.send(());
        let _ = release_rx.await;
        ws.send(WsMessage::Text(
            serde_json::json!({
                "type": "hello",
                "protocol": 1,
                "scopes": ["room"],
                "appVersion": "1.0.0-test",
                "heartbeatSec": 20
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
        // Wait for the client's resync request before sending the room snapshot.
        let _ = ws.next().await;
        ws.send(WsMessage::Text(
            serde_json::json!({
                "type": "room.snapshot",
                "room": null
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
    });

    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut initial_config = config::AppConfig::default();
    initial_config.server.port = port;
    initial_config.features.vrcx = true;
    initial_config.vrcx.enabled = false;
    initial_config.vrcx.port = vrcx_port;
    config::save_config(&config_path, &initial_config).unwrap();

    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("vrcx-concurrency-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let client = crate::http_client_builder().build().unwrap();
    let base_url = format!("http://{}", handle.address());

    // Start a slow POST /api/vrcx/test probe.
    let probe_client = client.clone();
    let probe_url = format!("{base_url}/api/vrcx/test");
    let probe_task = tokio::spawn(async move {
        probe_client
            .post(probe_url)
            .bearer_auth("vrcx-concurrency-token")
            .send()
            .await
            .unwrap()
    });

    // Wait until the probe is actively awaiting the slow VRCX-0 WebSocket server.
    tokio::time::timeout(std::time::Duration::from_secs(5), connected_rx)
        .await
        .expect("VRCX probe should connect to mock server")
        .unwrap();

    // While POST /api/vrcx/test is in flight, GET /api/settings must complete immediately.
    let get_response = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        client
            .get(format!("{base_url}/api/settings"))
            .bearer_auth("vrcx-concurrency-token")
            .send(),
    )
    .await
    .expect("GET /api/settings must not block on in-flight POST /api/vrcx/test")
    .unwrap();
    assert_eq!(get_response.status(), reqwest::StatusCode::OK);
    let revision = get_response.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut settings: serde_json::Value = get_response.json().await.unwrap();

    // While POST /api/vrcx/test is still in flight, PUT /api/settings must also complete immediately.
    // This fails with a timeout if config_control.lock().await is restored in vrcx::test_connection.
    settings["vrchat_player_id"] = serde_json::json!("usr_updated_during_vrcx_test");
    let put_response = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        client
            .put(format!("{base_url}/api/settings"))
            .bearer_auth("vrcx-concurrency-token")
            .header("x-vrcs-config-revision", &revision)
            .json(&settings)
            .send(),
    )
    .await
    .expect("PUT /api/settings must not block on in-flight POST /api/vrcx/test")
    .unwrap();
    assert_eq!(put_response.status(), reqwest::StatusCode::OK);
    assert!(
        !probe_task.is_finished(),
        "POST /api/vrcx/test must still be in flight after GET/PUT /api/settings complete"
    );

    // Release the mock VRCX server and confirm POST /api/vrcx/test finishes cleanly.
    let _ = release_tx.send(());
    let probe_response = tokio::time::timeout(std::time::Duration::from_secs(5), probe_task)
        .await
        .expect("POST /api/vrcx/test should finish after mock server responds")
        .unwrap();
    assert_eq!(probe_response.status(), reqwest::StatusCode::OK);
    let probe_body: serde_json::Value = probe_response.json().await.unwrap();
    assert_eq!(probe_body["state"], "connected");

    mock_vrcx_server.await.unwrap();
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn benchmark_get_settings_latency_under_config_control_contention() {
    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start(CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(port),
        session_token: Some("bench-token".into()),
        vad_model_path: Some(directory.path().join("missing-silero.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let client = crate::http_client();
    let settings_url = format!("http://{}/api/settings", handle.address());
    let hold_duration = std::time::Duration::from_millis(200);
    let iterations = 3u32;

    // Warm up HTTP connection pool.
    let warmup = client
        .get(&settings_url)
        .bearer_auth("bench-token")
        .send()
        .await
        .unwrap();
    assert_eq!(warmup.status(), reqwest::StatusCode::OK);

    // Measure "before" baseline: waiting on config_control before reading settings while a mutation holds the lock.
    let mut before_total = std::time::Duration::ZERO;
    for _ in 0..iterations {
        let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
        let config_state = std::sync::Arc::clone(&handle.state.config);
        let holder = tokio::spawn(async move {
            let _guard = config_state.config_control.lock().await;
            let _ = locked_tx.send(());
            tokio::time::sleep(hold_duration).await;
        });
        locked_rx.await.unwrap();

        let started = std::time::Instant::now();
        let _serialized_read = handle.state.config.config_control.lock().await;
        let _snapshot = handle.state.config.committed_snapshot();
        before_total += started.elapsed();
        drop(_serialized_read);
        holder.await.unwrap();
    }

    // Measure "after": actual GET /api/settings HTTP requests while config_control is held for the same duration.
    let mut after_total = std::time::Duration::ZERO;
    for _ in 0..iterations {
        let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
        let config_state = std::sync::Arc::clone(&handle.state.config);
        let holder = tokio::spawn(async move {
            let _guard = config_state.config_control.lock().await;
            let _ = locked_tx.send(());
            tokio::time::sleep(hold_duration).await;
        });
        locked_rx.await.unwrap();

        let started = std::time::Instant::now();
        let response = client
            .get(&settings_url)
            .bearer_auth("bench-token")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        let _body: serde_json::Value = response.json().await.unwrap();
        after_total += started.elapsed();
        holder.await.unwrap();
    }

    let before_avg_ms = before_total.as_secs_f64() * 1000.0 / f64::from(iterations);
    let after_avg_ms = after_total.as_secs_f64() * 1000.0 / f64::from(iterations);
    let speedup = before_avg_ms / after_avg_ms.max(0.001);
    eprintln!(
        "GET /api/settings under 200ms config_control hold: before={before_avg_ms:.2}ms, after={after_avg_ms:.2}ms, speedup={speedup:.1}x"
    );

    assert!(
        before_avg_ms >= 180.0,
        "baseline should reflect config_control wait: {before_avg_ms:.2}ms"
    );
    assert!(
        after_avg_ms < 100.0 && after_avg_ms * 4.0 < before_avg_ms,
        "decoupled GET /api/settings should be much faster than serialized baseline: before={before_avg_ms:.2}ms, after={after_avg_ms:.2}ms"
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn subtitle_translate_runs_targets_concurrently_and_preserves_order() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    let barrier = Arc::new(tokio::sync::Barrier::new(3));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let max_in_flight = Arc::new(AtomicUsize::new(0));
    let barrier_handler = Arc::clone(&barrier);
    let in_flight_handler = Arc::clone(&in_flight);
    let max_in_flight_handler = Arc::clone(&max_in_flight);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let upstream = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            let barrier = Arc::clone(&barrier_handler);
            let in_flight = Arc::clone(&in_flight_handler);
            let max_in_flight = Arc::clone(&max_in_flight_handler);
            async move {
                let model = body["model"].as_str().unwrap_or_default().to_owned();
                let active = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                max_in_flight.fetch_max(active, Ordering::SeqCst);
                tokio::time::timeout(Duration::from_secs(2), barrier.wait())
                    .await
                    .expect("all three translation targets must execute concurrently");
                let delay_ms = match model.as_str() {
                    "target-ja" => 180,
                    "target-ko" => 60,
                    _ => 120,
                };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
                axum::Json(serde_json::json!({
                    "choices": [{ "message": { "content": format!("translated-{model}") } }]
                }))
            }
        }),
    );
    let worker = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });

    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config.translation.mode = "manual".into();
    config.asr.api_profiles.push(config::ApiProfile {
        id: "mock-translate".into(),
        name: "Mock translate".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{upstream_address}/v1")),
        auth_mode: config::ApiAuthMode::None,
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_TRANSLATION.into()],
        timeout_ms: 5_000,
        ..Default::default()
    });
    config.translation.speaker_targets = ["ja", "ko", "fr"]
        .into_iter()
        .map(|lang| config::TranslationTargetConfig {
            target_language: lang.into(),
            use_default_model: false,
            backend: config::TranslationBackend::Api,
            profile_id: Some("mock-translate".into()),
            model: format!("target-{lang}"),
            model_by_profile: Default::default(),
            thinking_enabled: false,
            reasoning_control: None,
        })
        .collect();
    config.translation.microphone_targets = vec![config::TranslationTargetConfig {
        target_language: "en".into(),
        use_default_model: false,
        backend: config::TranslationBackend::Api,
        profile_id: Some("mock-translate".into()),
        model: "target-en".into(),
        model_by_profile: Default::default(),
        thinking_enabled: false,
        reasoning_control: None,
    }];
    config::save_config(&config_path, &config).unwrap();

    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start_inner_with_vad_preparation(
        CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(port),
            session_token: Some("test-token".into()),
            vad_model_path: None,
            asr_model_dir: None,
        },
        false,
        |_, _| async { Ok(()) },
    )
    .await
    .unwrap();

    let subtitle_id = {
        let db = handle.state.content.db.lock().unwrap();
        db.add_subtitle(&Subtitle {
            id: None,
            conversation_id: None,
            text: "Hello world".into(),
            speaker: None,
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: models::now_iso8601(),
            translations: Vec::new(),
        })
        .unwrap()
        .id
        .unwrap()
    };

    let response = crate::http_client_builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!(
            "http://{}/api/subtitles/{subtitle_id}/translation",
            handle.address()
        ))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let body: serde_json::Value = response.json().await.unwrap();
    let translations = body["translations"].as_array().unwrap();
    assert_eq!(translations.len(), 3);
    assert_eq!(translations[0]["target_language"], "ja");
    assert_eq!(translations[0]["text"], "translated-target-ja");
    assert_eq!(translations[1]["target_language"], "ko");
    assert_eq!(translations[1]["text"], "translated-target-ko");
    assert_eq!(translations[2]["target_language"], "fr");
    assert_eq!(translations[2]["text"], "translated-target-fr");
    // All three requests synchronize on the 3-party barrier above and reach
    // max_in_flight == 3, which deterministically proves concurrent execution
    // without relying on wall-clock timing that can flake under CI load.
    assert_eq!(max_in_flight.load(Ordering::SeqCst), 3);

    let persisted = handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .subtitle(subtitle_id)
        .unwrap()
        .unwrap();
    assert_eq!(persisted.translations.len(), 3);
    assert_eq!(persisted.translations[0].target_language, "ja");
    assert_eq!(persisted.translations[1].target_language, "ko");
    assert_eq!(persisted.translations[2].target_language, "fr");

    handle.shutdown().await.unwrap();
    worker.abort();
}

#[tokio::test]
async fn subtitle_translate_handles_partial_failure_duplicates_and_all_failure() {
    use std::time::Duration;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let upstream = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(|axum::Json(body): axum::Json<serde_json::Value>| async move {
            let model = body["model"].as_str().unwrap_or_default().to_owned();
            match model.as_str() {
                "dup-first-slow" => {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(serde_json::json!({
                            "choices": [{ "message": { "content": "first-slow-winner-should-lose" } }]
                        })),
                    )
                }
                "dup-second-fast" => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    (
                        axum::http::StatusCode::OK,
                        axum::Json(serde_json::json!({
                            "choices": [{ "message": { "content": "second-fast-winner" } }]
                        })),
                    )
                }
                "ok-ko" => (
                    axum::http::StatusCode::OK,
                    axum::Json(serde_json::json!({
                        "choices": [{ "message": { "content": "ko-translation" } }]
                    })),
                ),
                "fail-auth-slow" => {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    (
                        axum::http::StatusCode::UNAUTHORIZED,
                        axum::Json(serde_json::json!({
                            "error": { "message": "first auth error" }
                        })),
                    )
                }
                "fail-rate-limit-fast" => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    (
                        axum::http::StatusCode::TOO_MANY_REQUESTS,
                        axum::Json(serde_json::json!({
                            "error": { "message": "last rate limit error" }
                        })),
                    )
                }
                other => (
                    axum::http::StatusCode::BAD_GATEWAY,
                    axum::Json(serde_json::json!({
                        "error": { "message": format!("unexpected model {other}") }
                    })),
                ),
            }
        }),
    );
    let worker = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });

    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config.translation.mode = "manual".into();
    config.asr.api_profiles.push(config::ApiProfile {
        id: "mock-translate".into(),
        name: "Mock translate".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{upstream_address}/v1")),
        auth_mode: config::ApiAuthMode::None,
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_TRANSLATION.into()],
        timeout_ms: 5_000,
        ..Default::default()
    });
    let make_target = |lang: &str, model: &str| config::TranslationTargetConfig {
        target_language: lang.into(),
        use_default_model: false,
        backend: config::TranslationBackend::Api,
        profile_id: Some("mock-translate".into()),
        model: model.into(),
        model_by_profile: Default::default(),
        thinking_enabled: false,
        reasoning_control: None,
    };
    // Start with valid unique targets on disk, then inject duplicate target_language in memory
    // to exercise subtitle_translate's last-wins deduplication under concurrent execution.
    config.translation.speaker_targets = vec![
        make_target("ja", "dup-first-slow"),
        make_target("fr", "fail-auth-slow"),
        make_target("ko", "ok-ko"),
    ];
    // All-target failure where the first target fails after the last target.
    config.translation.microphone_targets = vec![
        make_target("ja", "fail-auth-slow"),
        make_target("ko", "fail-rate-limit-fast"),
    ];
    config::save_config(&config_path, &config).unwrap();

    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start_inner_with_vad_preparation(
        CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(port),
            session_token: Some("test-token".into()),
            vad_model_path: None,
            asr_model_dir: None,
        },
        false,
        |_, _| async { Ok(()) },
    )
    .await
    .unwrap();

    {
        let mut runtime_config = handle.state.config.config.write().unwrap();
        runtime_config.translation.speaker_targets = vec![
            make_target("ja", "dup-first-slow"),
            make_target("fr", "fail-auth-slow"),
            make_target("ja", "dup-second-fast"),
            make_target("ko", "ok-ko"),
        ];
    }

    let (speaker_subtitle_id, mic_subtitle_id) = {
        let db = handle.state.content.db.lock().unwrap();
        let speaker_id = db
            .add_subtitle(&Subtitle {
                id: None,
                conversation_id: None,
                text: "Speaker line".into(),
                speaker: None,
                language: Some("en".into()),
                started_at: None,
                ended_at: None,
                source: "speaker".into(),
                created_at: models::now_iso8601(),
                translations: Vec::new(),
            })
            .unwrap()
            .id
            .unwrap();
        let mic_id = db
            .add_subtitle(&Subtitle {
                id: None,
                conversation_id: None,
                text: "Microphone line".into(),
                speaker: None,
                language: Some("en".into()),
                started_at: None,
                ended_at: None,
                source: "microphone".into(),
                created_at: models::now_iso8601(),
                translations: Vec::new(),
            })
            .unwrap()
            .id
            .unwrap();
        (speaker_id, mic_id)
    };

    let client = crate::http_client_builder().no_proxy().build().unwrap();

    // 1. Partial failure saves successful targets and duplicate target_language keeps the last target.
    let partial_resp = client
        .post(format!(
            "http://{}/api/subtitles/{speaker_subtitle_id}/translation",
            handle.address()
        ))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(partial_resp.status(), reqwest::StatusCode::OK);
    let partial_body: serde_json::Value = partial_resp.json().await.unwrap();
    let translations = partial_body["translations"].as_array().unwrap();
    assert_eq!(translations.len(), 2);
    assert_eq!(translations[0]["target_language"], "ja");
    assert_eq!(translations[0]["text"], "second-fast-winner");
    assert_eq!(translations[1]["target_language"], "ko");
    assert_eq!(translations[1]["text"], "ko-translation");

    let persisted = handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .subtitle(speaker_subtitle_id)
        .unwrap()
        .unwrap();
    assert_eq!(persisted.translations.len(), 2);
    assert_eq!(persisted.translations[0].target_language, "ja");
    assert_eq!(persisted.translations[0].text, "second-fast-winner");
    assert_eq!(persisted.translations[1].target_language, "ko");
    assert_eq!(persisted.translations[1].text, "ko-translation");

    // 2. All-target failure returns the last target error in configuration order.
    let failed_resp = client
        .post(format!(
            "http://{}/api/subtitles/{mic_subtitle_id}/translation",
            handle.address()
        ))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(failed_resp.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);
    let failed_body: serde_json::Value = failed_resp.json().await.unwrap();
    assert_eq!(failed_body["code"], "llm.rate_limited");

    handle.shutdown().await.unwrap();
    worker.abort();
}

#[tokio::test]
async fn subtitle_translate_resets_session_override_and_skips_same_language_short_circuit() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let upstream_calls = Arc::new(AtomicUsize::new(0));
    let calls_handler = Arc::clone(&upstream_calls);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let upstream = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            let calls = Arc::clone(&calls_handler);
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let user_text = body["messages"][1]["content"].as_str().unwrap_or_default();
                assert!(
                    user_text.contains("Source language: auto"),
                    "manual retranslate must use auto source detection, got: {user_text}"
                );
                axum::Json(serde_json::json!({
                    "choices": [{ "message": { "content": "forced-new-lang-translation" } }]
                }))
            }
        }),
    );
    let worker = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });

    let directory = tempfile::tempdir().unwrap();
    let config_path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.audio.output.mode = "disabled".into();
    config.audio.microphone.mode = "disabled".into();
    config.translation.mode = "manual".into();
    config.asr.api_profiles.push(config::ApiProfile {
        id: "mock-translate".into(),
        name: "Mock translate".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some(format!("http://{upstream_address}/v1")),
        auth_mode: config::ApiAuthMode::None,
        enabled_capabilities: vec![providers::CAPABILITY_TEXT_TRANSLATION.into()],
        timeout_ms: 5_000,
        ..Default::default()
    });
    let make_target = |lang: &str| config::TranslationTargetConfig {
        target_language: lang.into(),
        use_default_model: false,
        backend: config::TranslationBackend::Api,
        profile_id: Some("mock-translate".into()),
        model: "retranslate-model".into(),
        model_by_profile: Default::default(),
        thinking_enabled: false,
        reasoning_control: None,
    };
    config.translation.speaker_targets = vec![make_target("ja")];
    config.translation.microphone_targets = vec![make_target("en")];
    config::save_config(&config_path, &config).unwrap();

    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = start_inner_with_vad_preparation(
        CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(port),
            session_token: Some("test-token".into()),
            vad_model_path: None,
            asr_model_dir: None,
        },
        false,
        |_, _| async { Ok(()) },
    )
    .await
    .unwrap();

    // Freeze an Override language session pointing to "ja" and store a speaker subtitle
    // with an initial "ja" translation and a misdetected language tag matching the new target "zh-Hans".
    {
        let mut override_translation = config.translation.clone();
        override_translation.speaker_targets = vec![make_target("ja")];
        *handle.state.config.language_session.write().unwrap() =
            language_session::ActiveLanguageSession::Override {
                snapshot: language_session::LanguageRuntimeConfig {
                    speaker_recognition_languages: Vec::new(),
                    microphone_recognition_languages: Vec::new(),
                    translation: override_translation,
                    osc_translation_strategy: "preferred_only".into(),
                },
            };
    }
    let subtitle_id = {
        let db = handle.state.content.db.lock().unwrap();
        let saved = db
            .add_subtitle(&Subtitle {
                id: None,
                conversation_id: None,
                text: "Hello world".into(),
                speaker: None,
                language: Some("zh-Hans".into()),
                started_at: None,
                ended_at: None,
                source: "speaker".into(),
                created_at: models::now_iso8601(),
                translations: Vec::new(),
            })
            .unwrap();
        let id = saved.id.unwrap();
        db.save_translation(
            id,
            &models::SubtitleTranslation {
                text: "old-ja-translation".into(),
                source_language: Some("en".into()),
                target_language: "ja".into(),
                provider: "openai_compatible".into(),
                model: Some("retranslate-model".into()),
                created_at: models::now_iso8601(),
                source_group: None,
            },
        )
        .unwrap();
        id
    };

    // Update global speaker_targets to "zh-Hans" via PUT /api/settings.
    let client = crate::http_client_builder().no_proxy().build().unwrap();
    let get_resp = client
        .get(format!("http://{}/api/settings", handle.address()))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    let revision = get_resp.headers()["x-vrcs-config-revision"]
        .to_str()
        .unwrap()
        .to_owned();
    let current_settings: serde_json::Value = get_resp.json().await.unwrap();
    let mut updated = current_settings.clone();
    updated["translation"]["speaker_targets"] = serde_json::json!([make_target("zh-Hans")]);
    let put_resp = client
        .put(format!("http://{}/api/settings", handle.address()))
        .bearer_auth("test-token")
        .header("x-vrcs-config-revision", &revision)
        .json(&updated)
        .send()
        .await
        .unwrap();
    let put_status = put_resp.status();
    let put_body = put_resp.text().await.unwrap();
    assert_eq!(
        put_status,
        reqwest::StatusCode::OK,
        "PUT /api/settings failed: {put_body}"
    );
    assert_eq!(
        *handle.state.config.language_session.read().unwrap(),
        language_session::ActiveLanguageSession::Global
    );

    // Retranslate: must invoke upstream (no same-language short-circuit) and replace old "ja" translation.
    let resp = client
        .post(format!(
            "http://{}/api/subtitles/{subtitle_id}/translation",
            handle.address()
        ))
        .bearer_auth("test-token")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    assert_eq!(upstream_calls.load(Ordering::SeqCst), 1);
    let body: serde_json::Value = resp.json().await.unwrap();
    let translations = body["translations"].as_array().unwrap();
    assert_eq!(translations.len(), 1);
    assert_eq!(translations[0]["target_language"], "zh-Hans");
    assert_eq!(translations[0]["text"], "forced-new-lang-translation");

    let persisted = handle
        .state
        .content
        .db
        .lock()
        .unwrap()
        .subtitle(subtitle_id)
        .unwrap()
        .unwrap();
    assert_eq!(persisted.translations.len(), 1);
    assert_eq!(persisted.translations[0].target_language, "zh-Hans");
    assert_eq!(
        persisted.translations[0].text,
        "forced-new-lang-translation"
    );

    handle.shutdown().await.unwrap();
    worker.abort();
}

#[test]
fn tls_crypto_provider_is_cached_and_installed_idempotently() {
    let first = tls_crypto_provider();
    let second = tls_crypto_provider();
    assert!(Arc::ptr_eq(&first, &second));

    ensure_tls_crypto_provider();
    ensure_tls_crypto_provider();
    assert!(rustls::crypto::CryptoProvider::get_default().is_some());
}
