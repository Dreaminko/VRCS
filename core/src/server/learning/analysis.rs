use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::learning::{
    AnalyzeLearningItemRequest, LearningError, SelectionQueryRequest,
    resolve_ready_learning_translation_target,
};

use super::super::{ApiResult, ServiceContext, api_error};
use super::helpers::{
    learning_db_call, learning_db_error, learning_not_found, learning_service_error,
    learning_validation_error, load_editable_item, validate_id,
};

pub(in crate::server) async fn learning_item_analyze(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<AnalyzeLearningItemRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let analysis = state
        .content
        .learning_service
        .analyze(&item, &profiles, &request)
        .await
        .map_err(learning_service_error)?;
    let saved = learning_db_call(&state, move |db| db.save_learning_analysis(&item, analysis))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct TranslateLearningItemRequest {
    target_language: String,
    #[serde(default)]
    speaking_language: Option<String>,
}

pub(in crate::server) async fn learning_item_translate(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(request): Json<TranslateLearningItemRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let target_language = request.target_language.trim().to_owned();
    if !crate::providers::is_valid_translation_language(&target_language) {
        return Err(learning_validation_error(format!(
            "Invalid translation target language: {target_language}"
        )));
    }
    let item = load_editable_item(&state, id).await?;
    if item.working_text.trim().is_empty() {
        return Err(learning_validation_error(
            "Learning text cannot be empty".into(),
        ));
    }
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    let translated_text = if let Some(target_cfg) = resolve_ready_learning_translation_target(
        &config,
        &target_language,
        state.content.translation_service.has_verified_local_model(),
    )
    .await
    {
        state
            .content
            .translation_service
            .translate_forced(
                &target_cfg,
                &config.translation.prompt,
                &config.asr.api_profiles,
                &item.working_text,
                None,
                &[],
            )
            .await
            .map_err(super::super::translation::translation_error)?
            .text
    } else {
        let (profiles, learning) = learning_ai_config(&state).map_err(|_| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "learning.not_configured",
                "No translation or learning AI service is configured",
            )
        })?;
        let profile_id = learning.profile_id.as_deref().unwrap_or_default();
        state
            .content
            .learning_service
            .translate_text(
                &profiles,
                profile_id,
                &learning.model,
                &item.working_text,
                request.speaking_language.as_deref(),
                &target_language,
            )
            .await
            .map_err(learning_service_error)?
    };
    let saved = learning_db_call(&state, move |db| {
        db.save_learning_translation(&item, translated_text, target_language)
    })
    .await
    .map_err(learning_db_error)?
    .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

pub(in crate::server) async fn selection_query(
    State(state): State<ServiceContext>,
    Json(mut request): Json<SelectionQueryRequest>,
) -> ApiResult<Json<Value>> {
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let response = state
        .content
        .learning_service
        .ask_selection(&profiles, &request)
        .await
        .map_err(learning_service_error)?;
    Ok(Json(json!(response)))
}

const MIN_LEARNING_TIMEOUT_MS: u64 = 90_000;

fn apply_learning_timeout_floor(
    mut profiles: Vec<crate::config::ApiProfile>,
) -> Vec<crate::config::ApiProfile> {
    for profile in &mut profiles {
        profile.timeout_ms = profile.timeout_ms.max(MIN_LEARNING_TIMEOUT_MS);
    }
    profiles
}

pub(super) fn learning_ai_config(
    state: &ServiceContext,
) -> ApiResult<(
    Vec<crate::config::ApiProfile>,
    crate::config::LearningAiConfig,
)> {
    let config = state.config.config.read().expect("config lock");
    let mut learning = config.learning_ai.clone();
    learning.resolve_model_assignment(&config.model_defaults.text);
    if learning.profile_id.as_deref().is_none_or(str::is_empty) || learning.model.trim().is_empty()
    {
        return Err(learning_service_error(LearningError {
            code: "learning.not_configured",
            detail: "Select an AI profile and model in Learning settings".into(),
            retryable: false,
        }));
    }
    Ok((
        apply_learning_timeout_floor(config.asr.api_profiles.clone()),
        learning,
    ))
}

#[cfg(test)]
mod tests {
    use super::super::items::{learning_item_archive, learning_item_create};
    use super::*;

    #[tokio::test]
    async fn model_assignment_learning_endpoints_use_core_binding_before_validation() {
        let (requests, mut received) = tokio::sync::mpsc::unbounded_channel();
        let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(move |Json(body): Json<Value>| {
            let requests = requests.clone();
            async move {
                requests.send(body).unwrap();
                Json(json!({"choices":[{"finish_reason":"stop", "message":{"content":"{\"summary\":\"Analysis\",\"confidence\":\"high\"}"}}]}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("model-assignment-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "core".into(),
                name: "Core".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            });
            config.model_defaults.text = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("core".into()),
                model: "core-model".into(),
            };
            config.resolve_model_assignments();
        }
        let (_, Json(item)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({"kind":"sentence", "source_text":"I eat"})).unwrap(),
            ),
        )
        .await
        .unwrap();
        let analysis: AnalyzeLearningItemRequest = serde_json::from_value(json!({
            "task_type":"sentence_analysis", "profile_id":"invalid!", "model":"", "thinking_enabled":true,
            "reasoning_control":{"type":"budget_tokens", "value":0}, "explanation_language":"en", "level":"intermediate"
        })).unwrap();
        let _ = learning_item_analyze(
            State(state.clone()),
            Path(item["id"].as_i64().unwrap()),
            Json(analysis),
        )
        .await
        .unwrap();
        let selection: SelectionQueryRequest = serde_json::from_value(json!({
            "selected_text":"eat", "source_text":"I eat", "question":"Explain", "explanation_language":"en", "level":"intermediate"
        })).unwrap();
        let _ = selection_query(State(state.clone()), Json(selection.clone()))
            .await
            .unwrap();
        for _ in 0..2 {
            assert_eq!(received.try_recv().unwrap()["model"], "core-model");
        }
        state
            .config
            .config
            .write()
            .unwrap()
            .model_defaults
            .text
            .profile_id = None;
        let error = selection_query(State(state), Json(selection))
            .await
            .unwrap_err();
        assert_eq!(error.1["code"], "learning.not_configured");
        provider.abort();
        handle.shutdown().await.unwrap();
    }

    #[test]
    fn learning_timeout_floor_raises_short_profile_timeouts_only() {
        let adjusted = apply_learning_timeout_floor(vec![
            crate::config::ApiProfile {
                id: "default-short".into(),
                timeout_ms: 8_000,
                ..Default::default()
            },
            crate::config::ApiProfile {
                id: "custom-long".into(),
                timeout_ms: 120_000,
                ..Default::default()
            },
        ]);
        assert_eq!(adjusted[0].timeout_ms, MIN_LEARNING_TIMEOUT_MS);
        assert_eq!(adjusted[1].timeout_ms, 120_000);
    }

    #[tokio::test]
    async fn learning_item_translate_prefers_translation_profile_and_falls_back_to_learning_ai() {
        let (requests, mut received) = tokio::sync::mpsc::unbounded_channel();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(move |Json(body): Json<Value>| {
                let requests = requests.clone();
                async move {
                    let model = body["model"].as_str().unwrap_or_default().to_owned();
                    requests.send(model.clone()).unwrap();
                    Json(json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": { "content": format!("translated-via-{model}") }
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("learning-translate-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "tx-profile".into(),
                name: "Translator".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
                ..Default::default()
            });
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "ai-profile".into(),
                name: "Learning AI".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            });
            config.model_defaults.translation = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("tx-profile".into()),
                model: "tx-model".into(),
            };
            config.model_defaults.text = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("ai-profile".into()),
                model: "ai-model".into(),
            };
            config.resolve_model_assignments();
        }
        let (_, Json(item)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({
                    "kind": "sentence",
                    "source_text": "こんにちは",
                    "working_text": "こんばんは",
                    "source_translation": "Hello",
                    "source_language": "ja",
                    "source_translation_language": "en"
                }))
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        let item_id = item["id"].as_i64().unwrap();

        // 1. Prefers configured translation profile.
        let Json(translated) = learning_item_translate(
            State(state.clone()),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "zh-Hans".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(received.try_recv().unwrap(), "tx-model");
        assert_eq!(translated["source_translation"], "translated-via-tx-model");
        assert_eq!(translated["source_translation_language"], "zh-Hans");

        // 2. Falls back to learning AI when no translation profile is configured.
        {
            let mut config = state.config.config.write().unwrap();
            config.model_defaults.translation.profile_id = None;
            config.model_defaults.translation.model.clear();
            config.translation.model_selection.profile_id = None;
            config.translation.model_selection.model.clear();
            let translation = &mut config.translation;
            for target in translation
                .speaker_targets
                .iter_mut()
                .chain(&mut translation.microphone_targets)
            {
                target.profile_id = None;
                target.model.clear();
            }
        }
        let Json(fallback) = learning_item_translate(
            State(state.clone()),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "en".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(received.try_recv().unwrap(), "ai-model");
        assert_eq!(fallback["source_translation"], "translated-via-ai-model");
        assert_eq!(fallback["source_translation_language"], "en");

        // 3. Returns error when neither translation nor learning AI is configured.
        {
            let mut config = state.config.config.write().unwrap();
            config.model_defaults.text.profile_id = None;
            config.model_defaults.text.model.clear();
            config.learning_ai.profile_id = None;
            config.learning_ai.model.clear();
        }
        let err = learning_item_translate(
            State(state.clone()),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "en".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.1["code"], "learning.not_configured");

        // 4. Rejects archived items.
        let _ = learning_item_archive(State(state.clone()), Path(item_id))
            .await
            .unwrap();
        let archived_err = learning_item_translate(
            State(state),
            Path(item_id),
            Json(TranslateLearningItemRequest {
                target_language: "en".into(),
                speaking_language: Some("ja".into()),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(archived_err.1["code"], "learning.archived");

        provider.abort();
        handle.shutdown().await.unwrap();
    }
}
