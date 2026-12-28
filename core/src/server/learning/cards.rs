use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::anki as anki_service;
use crate::learning::{
    CreateLearningDraftRequest, ExportLearningItemRequest, FillBlankGenerateRequest,
    FillBlankPrepareRequest, generate_draft_for_request,
};

use super::super::{ApiResult, ServiceContext, api_error, api_error_with_params, db_call};
use super::analysis::learning_ai_config;
use super::helpers::{
    learning_db_call, learning_db_error, learning_not_found, learning_service_error,
    learning_validation_error, load_editable_item, validate_id,
};

pub(in crate::server) async fn learning_item_draft(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(request): Json<CreateLearningDraftRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let draft = generate_draft_for_request(&item, &request).map_err(learning_service_error)?;
    let saved = learning_db_call(&state, move |db| db.save_learning_draft(&item, draft))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

pub(in crate::server) async fn learning_item_fill_blank_prepare(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<FillBlankPrepareRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = false;
    request.reasoning_control = None;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let prepared = state
        .content
        .learning_service
        .prepare_fill_blank(&item, &profiles, &request)
        .await
        .map_err(learning_service_error)?;
    Ok(Json(json!(prepared)))
}

pub(in crate::server) async fn learning_item_fill_blank_generate(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<FillBlankGenerateRequest>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;
    let draft = state
        .content
        .learning_service
        .generate_fill_blank(&item, &profiles, &request)
        .await
        .map_err(learning_service_error)?;
    let saved = learning_db_call(&state, move |db| db.save_learning_draft(&item, draft))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

pub(in crate::server) async fn learning_item_export(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let request: ExportLearningItemRequest = if body.is_empty() {
        ExportLearningItemRequest::default()
    } else {
        serde_json::from_slice(&body).map_err(|_| {
            learning_validation_error("Export request body must be a valid JSON object".into())
        })?
    };
    let item = load_editable_item(&state, id).await?;
    if item.draft_stale {
        return Err(api_error(
            StatusCode::CONFLICT,
            "learning.conflict",
            "Working text changed. Regenerate or review and save the card draft before export",
        ));
    }
    if item.anki_note_id.is_some() && !item.anki_sync_pending {
        return Ok(Json(json!(item)));
    }
    let draft = item.draft.as_ref().ok_or_else(|| {
        api_error_with_params(
            StatusCode::CONFLICT,
            "learning.draft_missing",
            json!({ "id": id }),
            "Create and save a learning card draft before export",
        )
    })?;
    let card = draft.card_request_with_labels(request.labels);
    card.validate().map_err(learning_validation_error)?;
    let anki_config = state
        .config
        .config
        .read()
        .expect("config lock")
        .anki
        .clone();
    let anki_error = |error: anki_service::AnkiError| {
        api_error_with_params(
            StatusCode::from_u16(error.status_code).unwrap_or(StatusCode::BAD_GATEWAY),
            format!("anki.{}", error.code),
            error.params,
            error.message,
        )
    };
    // Overwrite the existing Anki note if already exported; create a new one if it was deleted in Anki.
    let mut updated_note_id = None;
    if let Some(note_id) = item.anki_note_id {
        let mut features = state.config.features_tx.subscribe();
        let ruby = Some(Arc::clone(&state.config.ruby_service));
        if anki_service::update_card_with_ruby(
            &state.integrations.http,
            &card,
            &anki_config,
            note_id,
            ruby,
            async move {
                let _ = features
                    .wait_for(|features| !features.anki || !features.learning)
                    .await;
            },
        )
        .await
        .map_err(anki_error)?
        {
            updated_note_id = Some(note_id);
        }
    }
    let note_id = match updated_note_id {
        Some(note_id) => note_id,
        None => {
            let mut features = state.config.features_tx.subscribe();
            let ruby = Some(Arc::clone(&state.config.ruby_service));
            anki_service::create_card_with_ruby(
                &state.integrations.http,
                &card,
                &anki_config,
                ruby,
                async move {
                    let _ = features
                        .wait_for(|features| !features.anki || !features.learning)
                        .await;
                },
            )
            .await
            .map_err(anki_error)?
        }
    };
    let saved = db_call(Arc::clone(&state.content.db), move |db| {
        db.save_learning_export(&item, note_id)
    })
    .await
    .map_err(learning_db_error)?
    .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(saved)))
}

#[cfg(test)]
mod tests {
    use super::super::items::learning_item_create;
    use super::*;

    #[tokio::test]
    async fn learning_item_draft_and_export_handlers_manage_card_lifecycle() {
        let anki_app = axum::Router::new().route(
            "/",
            axum::routing::post(|Json(body): Json<Value>| async move {
                let result = match body["action"].as_str().unwrap_or_default() {
                    "version" => json!(6),
                    "multi" => json!([["VRCS"], ["Basic"]]),
                    "modelFieldNames" => json!(["Front", "Back"]),
                    "canAddNotes" => json!([true]),
                    "addNote" => json!(123456),
                    "notesInfo" => json!([{
                        "noteId": 123456,
                        "modelName": "Basic",
                        "fields": { "Front": {}, "Back": {} }
                    }]),
                    "updateNoteFields" => json!(null),
                    other => panic!("Unexpected AnkiConnect action: {other}"),
                };
                Json(json!({ "result": result, "error": null }))
            }),
        );
        let anki_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let anki_port = anki_listener.local_addr().unwrap().port();
        let anki_server =
            tokio::spawn(async move { axum::serve(anki_listener, anki_app).await.unwrap() });

        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("cards-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.anki.enabled = true;
            config.anki.port = anki_port;
            config.anki.deck = "VRCS".into();
            config.anki.model = "Basic".into();
            config.anki.front_field = "Front".into();
            config.anki.back_field = "Back".into();
        }

        let (_, Json(created)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({
                    "kind": "sentence",
                    "source_text": "猫が魚を食べる",
                    "source_translation": "The cat eats fish",
                    "source_language": "ja",
                    "source_translation_language": "en"
                }))
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        let item_id = created["id"].as_i64().unwrap();

        // Exporting before creating a draft returns 409 learning.draft_missing.
        let missing_draft = learning_item_export(State(state.clone()), Path(item_id), Bytes::new())
            .await
            .unwrap_err();
        assert_eq!(missing_draft.0, StatusCode::CONFLICT);
        assert_eq!(missing_draft.1["code"], "learning.draft_missing");

        // Invalid JSON body on export returns 422 learning.invalid_request.
        let invalid_json = learning_item_export(
            State(state.clone()),
            Path(item_id),
            Bytes::from_static(b"{not-json"),
        )
        .await
        .unwrap_err();
        assert_eq!(invalid_json.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(invalid_json.1["code"], "learning.invalid_request");

        // Create a draft for the item.
        let draft_req: CreateLearningDraftRequest =
            serde_json::from_value(json!({ "card_type": "sentence" })).unwrap();
        let Json(with_draft) =
            learning_item_draft(State(state.clone()), Path(item_id), Json(draft_req))
                .await
                .unwrap();
        assert_eq!(with_draft["draft"]["card_type"], "sentence");
        assert_eq!(with_draft["draft"]["term"], "猫が魚を食べる");

        // Export creates a new Anki note and persists anki_note_id.
        let Json(exported) =
            learning_item_export(State(state.clone()), Path(item_id), Bytes::new())
                .await
                .unwrap();
        assert_eq!(exported["anki_note_id"], 123456);
        assert_eq!(exported["anki_sync_pending"], false);

        // Re-exporting when not pending is idempotent and returns immediately.
        let Json(idempotent) = learning_item_export(State(state), Path(item_id), Bytes::new())
            .await
            .unwrap();
        assert_eq!(idempotent["anki_note_id"], 123456);

        anki_server.abort();
        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn learning_item_fill_blank_prepare_and_generate_handlers_work_end_to_end() {
        let llm_app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(|Json(body): Json<Value>| async move {
                let prompt = body["messages"][0]["content"].as_str().unwrap_or_default();
                let content = if prompt.contains("learning_tokens") {
                    json!({
                        "native_sentence": "The cat eats fish",
                        "learning_tokens": [
                            { "text": "猫が", "selectable": true, "is_content": true, "g": [1] },
                            { "text": "魚を", "selectable": true, "is_content": true, "g": [2] },
                            { "text": "食べる", "selectable": true, "is_content": true, "g": [3] }
                        ],
                        "native_tokens": [
                            { "text": "The cat", "selectable": true, "is_content": true, "g": [1] },
                            { "text": "eats", "selectable": true, "is_content": true, "g": [3] },
                            { "text": "fish", "selectable": true, "is_content": true, "g": [2] }
                        ]
                    })
                    .to_string()
                } else {
                    json!({
                        "native_sentence": "The cat eats fish",
                        "resolved_blanks": ["食べる"],
                        "distractor_sets": [["飲む"], ["走る"], ["寝る"]],
                        "vocabulary_breakdown": [
                            { "text": "食べる", "reading": "たべる", "meaning": "to eat" }
                        ],
                        "grammar_notes": []
                    })
                    .to_string()
                };
                Json(json!({
                    "choices": [{
                        "finish_reason": "stop",
                        "message": { "content": content }
                    }]
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, llm_app).await.unwrap() });

        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("fill-blank-test".into()),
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

        let (_, Json(created)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({
                    "kind": "sentence",
                    "source_text": "猫が魚を食べる",
                    "source_translation": "The cat eats fish",
                    "source_language": "ja",
                    "source_translation_language": "en"
                }))
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        let item_id = created["id"].as_i64().unwrap();

        let prepare_req: FillBlankPrepareRequest = serde_json::from_value(json!({
            "explanation_language": "en"
        }))
        .unwrap();
        let Json(prepared) = learning_item_fill_blank_prepare(
            State(state.clone()),
            Path(item_id),
            Json(prepare_req),
        )
        .await
        .unwrap();
        assert_eq!(prepared["native_sentence"], "The cat eats fish");
        assert!(!prepared["learning_tokens"].as_array().unwrap().is_empty());

        let generate_req: FillBlankGenerateRequest = serde_json::from_value(json!({
            "explanation_language": "en",
            "level": "intermediate",
            "blanks": [{ "start": 4, "end": 7, "text": "食べる" }],
            "choice_count": 4
        }))
        .unwrap();
        let Json(generated) =
            learning_item_fill_blank_generate(State(state), Path(item_id), Json(generate_req))
                .await
                .unwrap();
        assert_eq!(generated["draft"]["card_type"], "fill_blank");
        assert_eq!(
            generated["draft"]["fill_blank"]["choices"]
                .as_array()
                .unwrap()
                .len(),
            4
        );

        provider.abort();
        handle.shutdown().await.unwrap();
    }
}
