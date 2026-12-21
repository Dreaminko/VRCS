use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::llm::local_models::{CustomLocalModels, ImportLocalModelInput, UpdateLocalModelInput};
use crate::llm::{LlmClient, LlmRequest};
use crate::providers::{
    CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION,
    managed_llama_profile,
};

use super::{ApiResult, RealtimeContext, api_error};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InspectInput {
    model_path: String,
    #[serde(default)]
    mmproj_path: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct GpuQuery {
    #[serde(default)]
    refresh: bool,
}

pub(super) async fn gpus(
    State(state): State<RealtimeContext>,
    Query(query): Query<GpuQuery>,
) -> Json<crate::gpu::GpuInventory> {
    Json(state.config.gpu_catalog.inventory(query.refresh).await)
}

pub(super) async fn status(State(state): State<RealtimeContext>) -> ApiResult<Json<Value>> {
    Ok(Json(state_value(&state).await?))
}

pub(super) async fn inspect(Json(input): Json<InspectInput>) -> ApiResult<Json<Value>> {
    let model_path = input.model_path.trim().to_owned();
    if model_path.is_empty() {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "local_llama.invalid_path",
            "Model path is required",
        ));
    }
    let mmproj_path = input
        .mmproj_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned);
    let inspected = tokio::task::spawn_blocking(move || {
        CustomLocalModels::inspect(
            Path::new(&model_path),
            mmproj_path.as_deref().map(Path::new),
        )
    })
    .await
    .map_err(|error| internal_error(error.to_string()))?
    .map_err(|detail| {
        api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "local_llama.invalid_gguf",
            detail,
        )
    })?;
    Ok(Json(json!(inspected)))
}

pub(super) async fn import(
    State(state): State<RealtimeContext>,
    Json(input): Json<ImportLocalModelInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require_supported()?;
    let models = Arc::clone(&state.content.local_llama_models);
    let model = tokio::task::spawn_blocking(move || models.import(input))
        .await
        .map_err(|error| internal_error(error.to_string()))?
        .map_err(|detail| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "local_llama.import_failed",
                detail,
            )
        })?;
    let payload = state_value(&state).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "model": model, "state": payload })),
    ))
}

pub(super) async fn update(
    State(state): State<RealtimeContext>,
    AxumPath(id): AxumPath<String>,
    Json(patch): Json<UpdateLocalModelInput>,
) -> ApiResult<Json<Value>> {
    require_supported()?;
    state
        .content
        .local_llama_runtime
        .stop_if_loaded(&id)
        .await
        .map_err(internal_error)?;
    let models = Arc::clone(&state.content.local_llama_models);
    let id_copy = id.clone();
    let model = tokio::task::spawn_blocking(move || models.update(&id_copy, patch))
        .await
        .map_err(|error| internal_error(error.to_string()))?
        .map_err(|detail| {
            let status = if detail.starts_with("Unknown custom local model") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            api_error(status, "local_llama.update_failed", detail)
        })?;
    let payload = state_value(&state).await?;
    Ok(Json(json!({ "model": model, "state": payload })))
}

pub(super) async fn delete(
    State(state): State<RealtimeContext>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Value>> {
    state
        .content
        .local_llama_runtime
        .stop_if_loaded(&id)
        .await
        .map_err(internal_error)?;
    let models = Arc::clone(&state.content.local_llama_models);
    let id_copy = id.clone();
    let deleted = tokio::task::spawn_blocking(move || models.delete(&id_copy))
        .await
        .map_err(|error| internal_error(error.to_string()))?
        .map_err(internal_error)?;
    if !deleted {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "local_llama.not_found",
            "Custom local model not found",
        ));
    }
    let payload = state_value(&state).await?;
    Ok(Json(json!({ "deleted": true, "state": payload })))
}

pub(super) async fn load(
    State(state): State<RealtimeContext>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Value>> {
    require_supported()?;
    state
        .content
        .local_llama_runtime
        .load(&id)
        .await
        .map_err(|error| api_error(StatusCode::SERVICE_UNAVAILABLE, error.code, error.detail))?;
    Ok(Json(state_value(&state).await?))
}

pub(super) async fn unload(State(state): State<RealtimeContext>) -> ApiResult<Json<Value>> {
    state
        .content
        .local_llama_runtime
        .stop()
        .await
        .map_err(internal_error)?;
    Ok(Json(state_value(&state).await?))
}

pub(super) async fn test_model(
    State(state): State<RealtimeContext>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Value>> {
    require_supported()?;
    let record = state.content.local_llama_models.get(&id).ok_or_else(|| {
        api_error(
            StatusCode::NOT_FOUND,
            "local_llama.not_found",
            "Custom local model not found",
        )
    })?;
    let protocol = record.resolved_translation_protocol();
    let has_generation = record
        .capabilities
        .iter()
        .any(|c| c == CAPABILITY_TEXT_GENERATION);
    let has_translation = record
        .capabilities
        .iter()
        .any(|c| c == CAPABILITY_TEXT_TRANSLATION);
    let has_image = record
        .capabilities
        .iter()
        .any(|c| c == CAPABILITY_IMAGE_UNDERSTANDING);

    let profile = managed_llama_profile();
    let started = Instant::now();
    let output = if protocol.is_dedicated() || (!has_generation && has_translation) {
        let mut target = crate::config::TranslationTargetConfig::new("ja");
        target.profile_id = Some(crate::providers::MANAGED_LLAMA_PROFILE_ID.into());
        target.model = id.clone();
        state
            .content
            .translation_service
            .translate(
                &target,
                &crate::config::TranslationPromptConfig::default(),
                &[],
                "Hello, world.",
                Some("en"),
                &[],
            )
            .await
            .map(|result| result.text)
            .map_err(|error| api_error(StatusCode::SERVICE_UNAVAILABLE, error.code, error.detail))?
    } else {
        let client = LlmClient::with_local_llama(
            state.integrations.http.clone(),
            Arc::clone(&state.content.local_llama_runtime),
        );
        if !has_generation && has_image {
            client
                .generate_with_image(
                    &profile,
                    "",
                    LlmRequest {
                        model: &id,
                        instructions: "Reply briefly.",
                        input: "Describe the color of this image.",
                        max_output_tokens: Some(256),
                        thinking_enabled: false,
                        reasoning_control: None,
                    },
                    &crate::vision::test_png(),
                )
                .await
        } else {
            client
                .generate(
                    &profile,
                    "",
                    LlmRequest {
                        model: &id,
                        instructions: "Reply with OK only.",
                        input: "Connection test",
                        max_output_tokens: Some(256),
                        thinking_enabled: false,
                        reasoning_control: None,
                    },
                    None,
                )
                .await
        }
        .map_err(|error| api_error(StatusCode::SERVICE_UNAVAILABLE, error.code, error.detail))?
    };

    let snapshot = state.content.local_llama_runtime.snapshot().await;
    Ok(Json(json!({
        "ok": true,
        "latency_ms": started.elapsed().as_millis() as u64,
        "output_preview": output.trim().chars().take(120).collect::<String>(),
        "device": snapshot.device,
        "device_name": snapshot.device_name,
        "fallback": snapshot.fallback,
    })))
}

async fn state_value(state: &RealtimeContext) -> ApiResult<Value> {
    let models_store = Arc::clone(&state.content.local_llama_models);
    let models = tokio::task::spawn_blocking(move || models_store.list())
        .await
        .map_err(|error| internal_error(error.to_string()))?;
    let runtime = state.content.local_llama_runtime.snapshot().await;
    let installation = state
        .capture
        .model_manager
        .qwen_runtime_installation(&state.capture.qwen_runtime);
    Ok(json!({
        "runtime": {
            "status": runtime.status,
            "active_model_id": runtime.active_model_id,
            "device": runtime.device,
            "device_name": runtime.device_name,
            "fallback": runtime.fallback,
            "runtime_available": runtime.runtime_available,
            "gpu_devices": runtime.gpu_devices,
            "error": runtime.error,
            "installation": installation,
        },
        "models": models,
    }))
}

fn require_supported() -> ApiResult<()> {
    if crate::platform_capabilities::managed_inference_supported() {
        Ok(())
    } else {
        Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            crate::platform_capabilities::LOCAL_LLAMA_UNAVAILABLE,
            "Local llama.cpp inference is not supported on this platform",
        ))
    }
}

fn internal_error(detail: String) -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "local_llama.internal_error",
        detail,
    )
}
