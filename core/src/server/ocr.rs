use std::sync::Arc;

use super::{ApiResult, AppState, api_error};
use axum::{Json, extract::State, http::StatusCode};
use serde_json::Value;
pub(super) async fn runtime_status(
    State(state): State<Arc<AppState>>,
) -> Json<crate::ocr::OcrExecutionStatus> {
    Json(state.config.local_ocr.execution_status())
}

pub(super) async fn model_status(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<crate::ocr::ModelStatus>> {
    state
        .config
        .local_ocr
        .model_status()
        .await
        .map(Json)
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "ocr.model_status_failed",
                error,
            )
        })
}

fn ocr_model_error(code: &'static str, error: String) -> (StatusCode, Json<Value>) {
    let status = if error.contains("being downloaded or verified") {
        StatusCode::CONFLICT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    api_error(status, code, error)
}

pub(super) async fn model_download(
    State(state): State<Arc<AppState>>,
) -> ApiResult<(StatusCode, Json<crate::ocr::ModelStatus>)> {
    state
        .config
        .local_ocr
        .download_models()
        .map(|status| (StatusCode::ACCEPTED, Json(status)))
        .map_err(|error| ocr_model_error("ocr.model_download_failed", error))
}

pub(super) async fn model_delete(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<crate::ocr::ModelStatus>> {
    state
        .config
        .local_ocr
        .delete_models()
        .await
        .map(Json)
        .map_err(|error| ocr_model_error("ocr.model_delete_failed", error))
}
