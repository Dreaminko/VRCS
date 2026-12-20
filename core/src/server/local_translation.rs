use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiResult, ServiceContext, api_error};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DownloadInput {
    id: String,
    revision: String,
}

pub(super) async fn status(State(state): State<ServiceContext>) -> ApiResult<Json<Value>> {
    Ok(Json(status_value(&state).await?))
}

pub(super) async fn download(
    State(state): State<ServiceContext>,
    Json(input): Json<DownloadInput>,
) -> ApiResult<Json<Value>> {
    crate::platform_capabilities::require_local_translation().map_err(|code| {
        api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            code,
            "Local PLaMo translation is not implemented for this platform",
        )
    })?;
    require_model(&input.id)?;
    let models = Arc::clone(&state.content.local_translation_models);
    let lifecycle = models.lock_exclusive().await;
    state
        .content
        .plamo_runtime
        .stop()
        .await
        .map_err(storage_error)?;
    let revision = input.revision;
    tokio::task::spawn_blocking(move || models.start_download_locked(&revision, lifecycle))
        .await
        .map_err(|error| storage_error(error.to_string()))?
        .map_err(|detail| {
            api_error(
                StatusCode::CONFLICT,
                "translation.local_download_failed",
                detail,
            )
        })?;
    Ok(Json(status_value(&state).await?))
}

pub(super) async fn cancel(State(state): State<ServiceContext>) -> ApiResult<Json<Value>> {
    state.content.local_translation_models.cancel().await;
    Ok(Json(status_value(&state).await?))
}

pub(super) async fn verify(State(state): State<ServiceContext>) -> ApiResult<Json<Value>> {
    let models = Arc::clone(&state.content.local_translation_models);
    let lifecycle = models.lock_shared().await;
    tokio::task::spawn_blocking(move || models.verify_locked(&lifecycle))
        .await
        .map_err(|error| storage_error(error.to_string()))?
        .map_err(|detail| {
            api_error(
                StatusCode::CONFLICT,
                "translation.local_verify_failed",
                detail,
            )
        })?;
    Ok(Json(status_value(&state).await?))
}

pub(super) async fn unload(State(state): State<ServiceContext>) -> ApiResult<Json<Value>> {
    state
        .content
        .plamo_runtime
        .stop()
        .await
        .map_err(storage_error)?;
    Ok(Json(status_value(&state).await?))
}

pub(super) async fn delete(
    State(state): State<ServiceContext>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_model(&id)?;
    state.content.local_translation_models.cancel().await;
    let models = Arc::clone(&state.content.local_translation_models);
    let lifecycle = models.lock_exclusive().await;
    state
        .content
        .plamo_runtime
        .stop()
        .await
        .map_err(storage_error)?;
    let deleted = tokio::task::spawn_blocking(move || models.delete_locked(&lifecycle))
        .await
        .map_err(|error| storage_error(error.to_string()))?
        .map_err(|detail| {
            api_error(
                StatusCode::CONFLICT,
                "translation.local_delete_failed",
                detail,
            )
        })?;
    Ok(Json(json!({
        "deleted": deleted,
        "local_translation": status_value(&state).await?,
    })))
}

async fn status_value(state: &ServiceContext) -> ApiResult<Value> {
    let models = Arc::clone(&state.content.local_translation_models);
    let model = tokio::task::spawn_blocking(move || models.status())
        .await
        .map_err(|error| storage_error(error.to_string()))?;
    Ok(json!({
        "model": model,
        "runtime": state.content.plamo_runtime.snapshot().await,
        "languages": crate::translation::SUPPORTED_LANGUAGE_CODES.as_slice(),
        "license": {
            "name": "PLaMo Community License",
            "url": "https://plamo.preferredai.jp/info/plamo-community-license-en",
            "attribution": "Built with PLaMo"
        }
    }))
}

fn require_model(id: &str) -> ApiResult<()> {
    if id == crate::translation::MODEL_ID {
        Ok(())
    } else {
        Err(api_error(
            StatusCode::NOT_FOUND,
            "translation.local_model_not_found",
            "Unknown local translation model",
        ))
    }
}

fn storage_error(detail: String) -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "translation.local_storage_failed",
        detail,
    )
}

#[cfg(all(
    test,
    target_arch = "x86_64",
    any(windows, all(target_os = "linux", target_env = "gnu"))
))]
mod tests {
    use serde_json::{Value, json};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn download_initiation_runs_on_small_runtime_without_blocking_health() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.json");
        let handle = crate::start(crate::CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("local-translation-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let client = crate::http_client();
        let base = format!("http://{}", handle.address());

        let conflict = client
            .post(format!("{base}/api/local-translation/download"))
            .bearer_auth("local-translation-test")
            .json(&json!({
                "id": crate::translation::MODEL_ID,
                "revision": "invalid-revision",
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(conflict.status(), reqwest::StatusCode::CONFLICT);
        let conflict_body: Value = conflict.json().await.unwrap();
        assert_eq!(conflict_body["code"], "translation.local_download_failed");

        let (download_response, health_response) = tokio::join!(
            client
                .post(format!("{base}/api/local-translation/download"))
                .bearer_auth("local-translation-test")
                .json(&json!({
                    "id": crate::translation::MODEL_ID,
                    "revision": crate::translation::MODEL_REVISION,
                }))
                .send(),
            client
                .get(format!("{base}/health"))
                .bearer_auth("local-translation-test")
                .send(),
        );
        let download_response = download_response.unwrap();
        assert_eq!(download_response.status(), reqwest::StatusCode::OK);
        let download_body: Value = download_response.json().await.unwrap();
        assert_eq!(download_body["model"]["license_accepted"], true);
        assert_eq!(health_response.unwrap().status(), reqwest::StatusCode::OK);

        let cancel_response = client
            .post(format!("{base}/api/local-translation/cancel"))
            .bearer_auth("local-translation-test")
            .send()
            .await
            .unwrap();
        assert_eq!(cancel_response.status(), reqwest::StatusCode::OK);
        handle.shutdown().await.unwrap();
    }
}
