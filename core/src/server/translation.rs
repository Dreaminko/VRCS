use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::conversation_catalog::{publish_conversation_delta, publish_latest_catalog};
use crate::models::SubtitleTranslation;
use crate::subtitle_output::TranslationFailure;
use crate::translation::TranslationError;
use crate::{
    config::{TranslationBackend, TranslationPromptConfig, validate_translation_prompt},
    translation::TranslationPromptBuilder,
};

use super::{ApiResult, ServiceContext, api_error, api_error_with_params, db_call};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewInput {
    text: String,
    #[serde(default)]
    source_language: Option<String>,
    #[serde(default)]
    target_language: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PromptPreviewInput {
    prompt: TranslationPromptConfig,
    #[serde(default)]
    source_language: Option<String>,
    #[serde(default)]
    target_language: Option<String>,
    #[serde(default)]
    backend: TranslationBackend,
}

pub(super) async fn prompt_preview(
    State(state): State<ServiceContext>,
    Json(input): Json<PromptPreviewInput>,
) -> ApiResult<Json<Value>> {
    validate_translation_prompt(&input.prompt).map_err(|detail| {
        api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "translation.prompt_invalid",
            detail,
        )
    })?;
    let (vrchat_context, include_vrcx) = {
        let config = state.config.config.read().expect("config lock");
        (
            config.vrchat_context.clone(),
            config.features.vrcx && config.vrcx.enabled && config.vrcx.include_in_llm_context,
        )
    };
    let room_snapshot = state.content.room_context.snapshot();
    let vrcx = state.integrations.vrcx.clone();
    let prompt_config = input.prompt.clone();
    let (context, room_context) = state
        .content
        .db_read_call(move |db| {
            Ok(crate::translation::context::load_translation_context(
                db,
                &prompt_config,
                None,
                &vrcx,
                include_vrcx,
                &vrchat_context,
                &room_snapshot,
                None,
            ))
        })
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "translation.context_load_failed",
                error.to_string(),
            )
        })?;
    let target = input.target_language.as_deref().unwrap_or("zh-Hans");
    let prompt = input.prompt;
    if input.backend == TranslationBackend::PlamoLocal {
        let glossary = state
            .content
            .glossary
            .rules_for_translation(input.source_language.as_deref(), target);
        let preview = crate::translation::build_plamo_prompt_with_room_context(
            "",
            input.source_language.as_deref(),
            target,
            &context,
            &glossary,
            room_context.as_ref(),
        )
        .map_err(translation_error)?;
        return Ok(Json(json!({
            "format": "pfml3",
            "instructions": preview,
            "prompt": preview,
            "context_message_count": context.len(),
            "context_char_count": context.iter().map(|entry| entry.text.chars().count()).sum::<usize>(),
        })));
    }
    let glossary = state
        .content
        .glossary
        .llm_snapshot_for(input.source_language.as_deref(), target);
    let builder =
        TranslationPromptBuilder::new(&prompt).with_formatted_glossary(glossary.formatted());
    let builder = match room_context.as_ref() {
        Some(room) => builder.with_room_context(room),
        None => builder,
    };
    let preview = builder.build(input.source_language.as_deref(), target, &context, "");
    Ok(Json(json!({
        "format": "api",
        "instructions": preview.instructions,
        "prompt": preview.instructions,
        "context_message_count": preview.context_message_count,
        "context_char_count": preview.context_char_count,
    })))
}

fn append_vrcx_context(
    state: &ServiceContext,
    context: &mut Vec<crate::translation::TranslationContextEntry>,
) {
    let enabled = {
        let config = state.config.config.read().expect("config lock");
        config.features.vrcx && config.vrcx.enabled && config.vrcx.include_in_llm_context
    };
    if enabled && let Some(entry) = state.integrations.vrcx.translation_context_entry() {
        context.push(entry);
    }
}

pub(crate) async fn translate_chatbox_text(
    state: &ServiceContext,
    text: &str,
    source_language: Option<&str>,
    target_language: Option<&str>,
) -> Result<crate::translation::TranslationResult, TranslationError> {
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    let prompt_config = config.translation.prompt.clone();
    let vrchat_context = config.vrchat_context.clone();
    let include_vrcx =
        config.features.vrcx && config.vrcx.enabled && config.vrcx.include_in_llm_context;
    let room_snapshot = state.content.room_context.snapshot();
    let vrcx = state.integrations.vrcx.clone();
    let (context, room_context) = state
        .content
        .db_read_call(move |db| {
            Ok(crate::translation::context::load_translation_context(
                db,
                &prompt_config,
                None,
                &vrcx,
                include_vrcx,
                &vrchat_context,
                &room_snapshot,
                None,
            ))
        })
        .await
        .map_err(|error| TranslationError {
            code: "translation.context_load_failed",
            detail: error.to_string(),
            retryable: false,
            retry_after: None,
        })?;
    let mut target = config
        .translation
        .microphone_targets
        .first()
        .cloned()
        .ok_or_else(|| TranslationError {
            code: "translation.not_configured",
            detail: "No microphone translation target is configured".into(),
            retryable: false,
            retry_after: None,
        })?;
    if let Some(language) = target_language {
        target.target_language = language.to_owned();
    }
    state
        .content
        .translation_service
        .translate_with_room_context(
            &target,
            &config.translation.prompt,
            &config.asr.api_profiles,
            text,
            source_language,
            &context,
            room_context.as_ref(),
        )
        .await
}

pub(super) async fn translation_preview(
    State(state): State<ServiceContext>,
    Json(input): Json<PreviewInput>,
) -> ApiResult<Json<Value>> {
    let result = translate_chatbox_text(
        &state,
        &input.text,
        input.source_language.as_deref(),
        input.target_language.as_deref(),
    )
    .await
    .map_err(|error| {
        if error.code == "translation.context_load_failed" {
            api_error(StatusCode::INTERNAL_SERVER_ERROR, error.code, error.detail)
        } else {
            translation_error(error)
        }
    })?;
    Ok(Json(json!(result.into_record())))
}

pub(super) async fn subtitle_translate(
    State(state): State<ServiceContext>,
    Path(subtitle_id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let subtitle = state
        .content
        .db_read_call(move |db| db.subtitle(subtitle_id))
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "translation.subtitle_load_failed",
                error.to_string(),
            )
        })?
        .ok_or_else(|| {
            api_error_with_params(
                StatusCode::NOT_FOUND,
                "translation.subtitle_not_found",
                json!({ "subtitle_id": subtitle_id }),
                "Subtitle not found",
            )
        })?;
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    if config.translation.mode == "disabled" {
        return Err(api_error(
            StatusCode::CONFLICT,
            "translation.disabled",
            "Translation is disabled",
        ));
    }
    let message_id = format!("translation-{}", uuid::Uuid::new_v4());
    let source = subtitle.source.clone();
    let prompt_config = config.translation.prompt.clone();
    let mut context = state
        .content
        .db_read_call(move |db| db.recent_translation_context(&prompt_config, Some(subtitle_id)))
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "translation.context_load_failed",
                error.to_string(),
            )
        })?;
    append_vrcx_context(&state, &mut context);
    let targets = if matches!(subtitle.source.as_str(), "microphone" | "chatbox") {
        &config.translation.microphone_targets
    } else {
        &config.translation.speaker_targets
    };
    if targets.is_empty() {
        return Err(api_error(
            StatusCode::CONFLICT,
            "translation.not_configured",
            "No translation target is configured",
        ));
    }
    for (index, target) in targets.iter().enumerate() {
        state
            .content
            .subtitle_output
            .translation_started_with_message(
                subtitle_id,
                &target.target_language,
                index == 0,
                &message_id,
                &source,
            );
    }
    let state_ref = &state;
    let prompt = &config.translation.prompt;
    let api_profiles = &config.asr.api_profiles;
    let subtitle_text = subtitle.text.as_str();
    let subtitle_language = subtitle.language.as_deref();
    let context_slice = context.as_slice();
    let results = futures_util::future::join_all(targets.iter().map(|target| async move {
        state_ref
            .content
            .translation_service
            .translate(
                target,
                prompt,
                api_profiles,
                subtitle_text,
                subtitle_language,
                context_slice,
            )
            .await
    }))
    .await;
    let mut completed: Vec<SubtitleTranslation> = Vec::with_capacity(targets.len());
    let mut last_error = None;
    for ((index, target), result) in targets.iter().enumerate().zip(results) {
        let preferred = index == 0;
        match result {
            Ok(result) => completed.push(result.into_record()),
            Err(error) => {
                state
                    .content
                    .subtitle_output
                    .translation_failed_with_message(TranslationFailure {
                        subtitle_id,
                        code: error.code.into(),
                        detail: error.detail.clone(),
                        target_language: &target.target_language,
                        preferred,
                        message_id: &message_id,
                        source: &source,
                    });
                last_error = Some(error);
            }
        }
    }
    if completed.is_empty() {
        return Err(translation_error(last_error.unwrap_or_else(|| {
            TranslationError {
                code: "translation.not_configured",
                detail: "No translation target is configured".into(),
                retryable: false,
                retry_after: None,
            }
        })));
    }
    let mut records: Vec<SubtitleTranslation> = Vec::with_capacity(completed.len());
    for record in completed {
        if let Some(existing) = records
            .iter_mut()
            .find(|item| item.target_language == record.target_language)
        {
            *existing = record;
        } else {
            records.push(record);
        }
    }
    let saved = records.clone();
    let conversation_catalog = state.content.conversation_catalog_tx.clone();
    if let Err(error) = db_call(Arc::clone(&state.content.db), move |db| {
        if db.replace_translations(subtitle_id, &saved)? {
            if db.take_history_trimmed() {
                publish_latest_catalog(db, &conversation_catalog);
            } else if let Ok(Some(conversation_id)) = db.subtitle_conversation_id(subtitle_id) {
                publish_conversation_delta(db, &conversation_catalog, &conversation_id);
            } else {
                publish_latest_catalog(db, &conversation_catalog);
            }
        }
        Ok(())
    })
    .await
    {
        for (index, record) in records.iter().enumerate() {
            state
                .content
                .subtitle_output
                .translation_failed_with_message(TranslationFailure {
                    subtitle_id,
                    code: "translation.storage_failed".into(),
                    detail: error.to_string(),
                    target_language: &record.target_language,
                    preferred: index == 0,
                    message_id: &message_id,
                    source: &source,
                });
        }
        return Err(api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "translation.storage_failed",
            error.to_string(),
        ));
    }
    state
        .content
        .subtitle_output
        .translations_replaced_with_message(subtitle_id, records.clone(), &message_id, &source);
    Ok(Json(json!({ "translations": records })))
}

fn translation_error(error: TranslationError) -> (StatusCode, Json<Value>) {
    let status = match error.code {
        "translation.invalid_text"
        | "llm.reasoning_unsupported"
        | "llm.reasoning_budget_invalid"
        | "llm.reasoning_capability_unavailable"
        | "translation.invalid_target_language"
        | "translation.unsupported_provider"
        | "translation.unsupported_markup" => StatusCode::UNPROCESSABLE_ENTITY,
        "translation.not_configured"
        | "translation.credential_missing"
        | "translation.disabled"
        | "translation.local_model_missing" => StatusCode::CONFLICT,
        "translation.authentication_failed"
        | "translation.credential_failed"
        | "llm.authentication_failed" => StatusCode::UNAUTHORIZED,
        "translation.rate_limited"
        | "translation.quota_exceeded"
        | "translation.local_queue_full"
        | "llm.rate_limited" => StatusCode::TOO_MANY_REQUESTS,
        "translation.local_runtime_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
        "translation.timeout" | "llm.timeout" => StatusCode::GATEWAY_TIMEOUT,
        _ => StatusCode::BAD_GATEWAY,
    };
    api_error(status, error.code, error.detail)
}
