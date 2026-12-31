use axum::{
    Json, Router,
    body::Bytes,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::{Value, json};

use crate::{CoreOptions, config, providers};

#[test]
fn speech_diagnostics_prefer_an_explicit_service_then_the_active_backend() {
    let profile = config::ApiProfile {
        provider: providers::ALIBABA_PROVIDER.into(),
        enabled_capabilities: vec![providers::CAPABILITY_SPEECH_TO_TEXT.into()],
        ..Default::default()
    };
    let resolve = |requested, backend| {
        super::target::test_service(
            &profile,
            providers::CAPABILITY_SPEECH_TO_TEXT,
            requested,
            backend,
        )
    };
    let live = providers::SERVICE_QWEN_LIVE_TRANSLATE;
    let asr = providers::SERVICE_QWEN_REALTIME;
    assert_eq!(resolve(None, live).unwrap().id, live);
    assert_eq!(resolve(Some(asr), live).unwrap().id, asr);
    assert_eq!(
        resolve(None, providers::SERVICE_GROQ_TRANSCRIPTION)
            .unwrap()
            .id,
        asr
    );
    assert!(resolve(Some(providers::SERVICE_GROQ_TRANSCRIPTION), live).is_err());
}

#[test]
fn service_only_diagnostics_cannot_claim_to_have_tested_a_model() {
    let config = config::AppConfig::default();
    let service = &providers::definition(providers::DEEPL_PROVIDER)
        .unwrap()
        .services[0];
    let resolve = |model| {
        super::TestTarget::resolve(
            &config,
            "fixture",
            service,
            providers::CAPABILITY_TEXT_TRANSLATION,
            model,
        )
    };
    assert_eq!(resolve(None).unwrap(), super::TestTarget::ServiceOnly);
    assert_eq!(
        resolve(Some("custom")).unwrap_err().0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn diagnostics_send_only_the_requested_or_assigned_model() {
    // The catalog omits a valid custom deployment and recommends a working decoy.
    // A typo must reach the failing endpoint even when the decoy would succeed.
    let (sent, mut received) = tokio::sync::mpsc::unbounded_channel();
    let audio = sent.clone();
    let upstream = Router::new()
        .route(
            "/v1/models",
            get(|| async { Json(json!({"data": [{"id": "decoy"}]})) }),
        )
        .route(
            "/v1/audio/transcriptions",
            post(move |body: Bytes| {
                let audio = audio.clone();
                async move {
                    let form = String::from_utf8_lossy(&body);
                    let (_, value) = form.split_once("name=\"model\"\r\n\r\n").unwrap();
                    let model = value.lines().next().unwrap();
                    audio.send((model.to_owned(), false)).unwrap();
                    if model == "typo" {
                        return StatusCode::NOT_FOUND.into_response();
                    }
                    Json(json!({"text": "OK"})).into_response()
                }
            }),
        )
        .route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let sent = sent.clone();
                async move {
                    let model = body["model"].as_str().unwrap();
                    let stream = body["stream"].as_bool().unwrap_or(false);
                    sent.send((model.to_owned(), stream)).unwrap();
                    if model == "typo" {
                        return (StatusCode::NOT_FOUND, Json(json!({"error": {"message": "Model not found"}}))).into_response();
                    }
                    if stream {
                        return (
                            [("content-type", "text/event-stream")],
                            "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
                        ).into_response();
                    }
                    Json(json!({"choices":[{"message":{"content":"OK"},"finish_reason":"stop"}]})).into_response()
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    config.asr.api_profiles = vec![config::ApiProfile {
        id: "fixture".into(),
        name: "Diagnostic fixture".into(),
        provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
        auth_mode: config::ApiAuthMode::None,
        is_local: true,
        base_url: Some(format!("http://{upstream_address}/v1")),
        enabled_capabilities: vec![
            providers::CAPABILITY_SPEECH_TO_TEXT.into(),
            providers::CAPABILITY_TEXT_TRANSLATION.into(),
            providers::CAPABILITY_TEXT_GENERATION.into(),
            providers::CAPABILITY_IMAGE_UNDERSTANDING.into(),
        ],
        ..Default::default()
    }];
    let mut limited = config.asr.api_profiles[0].clone();
    limited.id = "limited".into();
    limited.name = "Translation only".into();
    limited.enabled_capabilities = vec![providers::CAPABILITY_TEXT_TRANSLATION.into()];
    config.asr.api_profiles.push(limited);
    config
        .asr
        .service_settings
        .get_mut(providers::SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION)
        .unwrap()
        .model = "custom-asr".into();
    config.model_defaults.translation.profile_id = Some("fixture".into());
    config.model_defaults.translation.model = "typo".into();
    config::save_config(&path, &config).unwrap();
    let handle = crate::start(CoreOptions {
        config_path: path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("diagnostic-fixture".into()),
        vad_model_path: Some(directory.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    let client = crate::http_client_builder().no_proxy().build().unwrap();
    let url = format!(
        "http://{}/api/profile/fixture/test?capability=",
        handle.address()
    );
    let probe = |query: &str| {
        client
            .post(format!("{url}{query}"))
            .bearer_auth("diagnostic-fixture")
    };

    for (query, expected, source, ok, streaming) in [
        ("text_translation", "typo", "configured", false, false),
        (
            "text_translation&model=custom%2Fdeployment",
            "custom/deployment",
            "requested",
            true,
            false,
        ),
        (
            "text_generation&model=typo",
            "typo",
            "requested",
            false,
            false,
        ),
        (
            "text_generation&model=custom",
            "custom",
            "requested",
            true,
            true,
        ),
        (
            "image_understanding&model=typo",
            "typo",
            "requested",
            false,
            false,
        ),
        ("text_generation", "decoy", "automatic", true, true),
        (
            "speech_to_text&model=typo",
            "typo",
            "requested",
            false,
            false,
        ),
        (
            "speech_to_text&service_id=openai_compatible_transcription&model=alternate",
            "alternate",
            "requested",
            true,
            false,
        ),
        ("speech_to_text", "custom-asr", "configured", true, false),
    ] {
        let response = probe(query).send().await.unwrap();
        let status = response.status();
        let result: Value = response.json().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{query}: {result}");
        let mut requests = Vec::new();
        while let Ok(request) = received.try_recv() {
            requests.push(request);
        }
        assert!(!requests.is_empty(), "{query}: {result}");
        assert!(
            requests.iter().all(|(name, _)| name == expected),
            "{query}: {requests:?}"
        );
        assert_eq!(
            requests.iter().any(|(_, stream)| *stream),
            streaming,
            "{query}: {result}"
        );
        assert_eq!(result["ok"], ok, "{query}: {result}");
        assert_eq!(result["tested_model"], expected, "{query}: {result}");
        assert_eq!(result["model_source"], source);
    }
    let blank = probe("text_generation&model=%20").send().await.unwrap();
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let disabled = client
        .post(format!(
            "http://{}/api/profile/limited/test?capability=text_generation&service_id=custom_openai_chat_completions",
            handle.address()
        ))
        .bearer_auth("diagnostic-fixture")
        .send().await.unwrap();
    assert_eq!(disabled.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(received.try_recv().is_err());
    assert_eq!(std::fs::read(path).unwrap(), before);
    handle.shutdown().await.unwrap();
    task.abort();
}

#[tokio::test]
async fn ollama_diagnostics_support_asr_only_llm_only_and_shared_profiles_with_root_url() {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use serde_json::{Value, json};
    use tokio::sync::mpsc::unbounded_channel;

    use crate::{CoreOptions, config, providers};

    let (sent, mut received) = unbounded_channel::<(&'static str, String)>();
    let sent_asr = sent.clone();
    let upstream = Router::new()
        .route(
            "/v1/models",
            get(|| async {
                Json(json!({
                    "data": [
                        {"id": "qwen3-asr:0.6b"},
                        {"id": "qwen3:8b"}
                    ]
                }))
            }),
        )
        .route(
            "/v1/audio/transcriptions",
            post(move |body: axum::body::Bytes| {
                let sent_asr = sent_asr.clone();
                async move {
                    let body = String::from_utf8_lossy(&body);
                    let model = body
                        .split("name=\"model\"\r\n\r\n")
                        .nth(1)
                        .and_then(|rest| rest.split("\r\n").next())
                        .unwrap_or_default()
                        .to_owned();
                    sent_asr.send(("asr", model.clone())).unwrap();
                    if model == "missing-asr" {
                        return (
                            StatusCode::NOT_FOUND,
                            Json(json!({"error": {"message": "Model not found"}})),
                        )
                            .into_response();
                    }
                    Json(json!({"text": ""})).into_response()
                }
            }),
        )
        .route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let sent = sent.clone();
                async move {
                    let model = body["model"].as_str().unwrap().to_owned();
                    let stream = body["stream"].as_bool().unwrap_or(false);
                    sent.send((if stream { "chat_stream" } else { "chat" }, model))
                        .unwrap();
                    if stream {
                        return (
                            [("content-type", "text/event-stream")],
                            "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
                        )
                            .into_response();
                    }
                    Json(json!({"choices":[{"message":{"content":"OK"},"finish_reason":"stop"}]}))
                        .into_response()
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut config = config::AppConfig::default();
    let root_url = format!("http://{upstream_address}");
    config.asr.api_profiles = vec![
        config::ApiProfile {
            id: "ollama-asr".into(),
            name: "Ollama ASR".into(),
            provider: providers::OLLAMA_PROVIDER.into(),
            auth_mode: config::ApiAuthMode::None,
            is_local: true,
            base_url: Some(root_url.clone()),
            enabled_capabilities: vec![providers::CAPABILITY_SPEECH_TO_TEXT.into()],
            ..Default::default()
        },
        config::ApiProfile {
            id: "ollama-llm".into(),
            name: "Ollama LLM".into(),
            provider: providers::OLLAMA_PROVIDER.into(),
            auth_mode: config::ApiAuthMode::None,
            is_local: true,
            base_url: Some(root_url.clone()),
            thinking_mode: Some("disabled".into()),
            enabled_capabilities: vec![
                providers::CAPABILITY_TEXT_GENERATION.into(),
                providers::CAPABILITY_TEXT_TRANSLATION.into(),
            ],
            ..Default::default()
        },
        config::ApiProfile {
            id: "ollama-shared".into(),
            name: "Ollama Shared".into(),
            provider: providers::OLLAMA_PROVIDER.into(),
            auth_mode: config::ApiAuthMode::None,
            is_local: true,
            base_url: Some(root_url),
            enabled_capabilities: vec![
                providers::CAPABILITY_SPEECH_TO_TEXT.into(),
                providers::CAPABILITY_TEXT_GENERATION.into(),
                providers::CAPABILITY_TEXT_TRANSLATION.into(),
            ],
            ..Default::default()
        },
    ];
    config
        .asr
        .service_settings
        .get_mut(providers::SERVICE_OLLAMA_TRANSCRIPTION)
        .unwrap()
        .model = "qwen3-asr:0.6b".into();
    config::save_config(&path, &config).unwrap();

    let handle = crate::start(CoreOptions {
        config_path: path.clone(),
        host: Some("127.0.0.1".into()),
        port: Some(0),
        session_token: Some("ollama-diag".into()),
        vad_model_path: Some(directory.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();
    let client = crate::http_client_builder().no_proxy().build().unwrap();

    // ASR-only profile can list Ollama models for ollama_transcription and pass ASR diagnostic.
    let models_resp = client
        .get(format!(
            "http://{}/api/profile/ollama-asr/services/ollama_transcription/models",
            handle.address()
        ))
        .bearer_auth("ollama-diag")
        .send()
        .await
        .unwrap();
    assert_eq!(models_resp.status(), StatusCode::OK);
    let models_json: Value = models_resp.json().await.unwrap();
    assert_eq!(models_json["models"], json!(["qwen3-asr:0.6b", "qwen3:8b"]));

    let asr_resp = client
        .post(format!(
            "http://{}/api/profile/ollama-asr/test?capability=speech_to_text",
            handle.address()
        ))
        .bearer_auth("ollama-diag")
        .send()
        .await
        .unwrap();
    assert_eq!(asr_resp.status(), StatusCode::OK);
    let asr_json: Value = asr_resp.json().await.unwrap();
    assert_eq!(asr_json["ok"], true);
    assert_eq!(asr_json["tested_model"], "qwen3-asr:0.6b");
    assert_eq!(
        received.try_recv().unwrap(),
        ("asr", "qwen3-asr:0.6b".into())
    );

    // LLM-only profile auto-selects qwen3:8b (skipping qwen3-asr:0.6b) and rejects speech_to_text.
    let llm_resp = client
        .post(format!(
            "http://{}/api/profile/ollama-llm/test?capability=text_generation",
            handle.address()
        ))
        .bearer_auth("ollama-diag")
        .send()
        .await
        .unwrap();
    assert_eq!(llm_resp.status(), StatusCode::OK);
    let llm_json: Value = llm_resp.json().await.unwrap();
    assert_eq!(llm_json["ok"], true);
    assert_eq!(llm_json["tested_model"], "qwen3:8b");
    while received.try_recv().is_ok() {}

    let rejected_asr = client
        .post(format!(
            "http://{}/api/profile/ollama-llm/test?capability=speech_to_text",
            handle.address()
        ))
        .bearer_auth("ollama-diag")
        .send()
        .await
        .unwrap();
    assert_eq!(rejected_asr.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Shared profile passes both speech_to_text (with requested model override) and text_generation.
    let shared_asr = client
        .post(format!(
            "http://{}/api/profile/ollama-shared/test?capability=speech_to_text&model=whisper:latest",
            handle.address()
        ))
        .bearer_auth("ollama-diag")
        .send()
        .await
        .unwrap();
    assert_eq!(shared_asr.status(), StatusCode::OK);
    let shared_asr_json: Value = shared_asr.json().await.unwrap();
    assert_eq!(shared_asr_json["ok"], true);
    assert_eq!(shared_asr_json["tested_model"], "whisper:latest");

    let shared_llm = client
        .post(format!(
            "http://{}/api/profile/ollama-shared/test?capability=text_generation",
            handle.address()
        ))
        .bearer_auth("ollama-diag")
        .send()
        .await
        .unwrap();
    assert_eq!(shared_llm.status(), StatusCode::OK);
    let shared_llm_json: Value = shared_llm.json().await.unwrap();
    assert_eq!(shared_llm_json["ok"], true);
    assert_eq!(shared_llm_json["tested_model"], "qwen3:8b");

    handle.shutdown().await.unwrap();
    task.abort();
}
