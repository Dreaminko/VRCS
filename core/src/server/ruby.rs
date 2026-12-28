use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::JaRubyScript;
use crate::ruby::{JA_SUDACHI_ASSET_ID, RubyAnnotation, RubyAssetStatus};

use super::{ApiResult, AppState, api_error, api_error_with_params};

const MAX_BATCH_ITEMS: usize = 64;
const MAX_ITEM_CHARS: usize = 4_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RubyAnnotateItem {
    pub text: String,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub language_hint: Option<String>,
    #[serde(default)]
    pub script_override: Option<JaRubyScript>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RubyAnnotateRequest {
    pub items: Vec<RubyAnnotateItem>,
    #[serde(default)]
    pub ignore_enabled_gate: bool,
}

#[derive(Debug, Serialize)]
pub(super) struct RubyAnnotateResponse {
    pub revision: u64,
    pub dictionary_ready: bool,
    pub results: Vec<RubyAnnotation>,
}

#[derive(Debug, Serialize)]
pub(super) struct RubyAssetsListResponse {
    pub assets: Vec<RubyAssetStatus>,
}

fn ensure_asset_id(id: &str) -> ApiResult<()> {
    if id == JA_SUDACHI_ASSET_ID {
        Ok(())
    } else {
        Err(api_error_with_params(
            StatusCode::NOT_FOUND,
            "ruby.asset_not_found",
            json!({ "id": id }),
            format!("Unsupported Ruby dictionary asset: {id}"),
        ))
    }
}

fn ruby_asset_error(code: &'static str, error: String) -> (StatusCode, Json<Value>) {
    let status =
        if error.contains("being downloaded or verified") || error.contains("currently in use") {
            StatusCode::CONFLICT
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
    api_error(status, code, error)
}

pub(super) async fn annotate(
    State(state): State<Arc<AppState>>,
    Json(request): Json<RubyAnnotateRequest>,
) -> ApiResult<Json<RubyAnnotateResponse>> {
    if request.items.len() > MAX_BATCH_ITEMS {
        return Err(api_error_with_params(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ruby.batch_too_large",
            json!({ "max_items": MAX_BATCH_ITEMS }),
            format!("Ruby annotation batch cannot exceed {MAX_BATCH_ITEMS} items"),
        ));
    }
    for item in &request.items {
        if item.text.chars().count() > MAX_ITEM_CHARS {
            return Err(api_error_with_params(
                StatusCode::UNPROCESSABLE_ENTITY,
                "ruby.item_too_long",
                json!({ "max_chars": MAX_ITEM_CHARS }),
                format!("Ruby annotation item cannot exceed {MAX_ITEM_CHARS} characters"),
            ));
        }
    }

    let svc = &state.config.ruby_service;
    let mut results = Vec::with_capacity(request.items.len());
    for item in &request.items {
        results.push(
            svc.annotate_item(
                &item.text,
                item.language.as_deref(),
                item.language_hint.as_deref(),
                item.script_override,
                request.ignore_enabled_gate,
            )
            .await,
        );
    }

    Ok(Json(RubyAnnotateResponse {
        revision: svc.revision(),
        dictionary_ready: svc.is_dictionary_ready(),
        results,
    }))
}

pub(super) async fn assets_list(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<RubyAssetsListResponse>> {
    let status = state
        .config
        .ruby_service
        .asset_status()
        .await
        .map_err(|error| ruby_asset_error("ruby.asset_status_failed", error))?;
    Ok(Json(RubyAssetsListResponse {
        assets: vec![status],
    }))
}

pub(super) async fn asset_download(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<RubyAssetStatus>)> {
    ensure_asset_id(&id)?;
    state
        .config
        .ruby_service
        .start_asset_download()
        .map(|status| (StatusCode::ACCEPTED, Json(status)))
        .map_err(|error| ruby_asset_error("ruby.asset_download_failed", error))
}

pub(super) async fn asset_cancel(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<RubyAssetStatus>> {
    ensure_asset_id(&id)?;
    let status = state.config.ruby_service.cancel_download().await;
    Ok(Json(status))
}

pub(super) async fn asset_delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<RubyAssetStatus>> {
    ensure_asset_id(&id)?;
    state
        .config
        .ruby_service
        .delete_asset()
        .await
        .map(Json)
        .map_err(|error| ruby_asset_error("ruby.asset_delete_failed", error))
}
