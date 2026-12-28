use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::{GlossaryEntry, GlossarySource, is_safe_glossary_id};
use crate::glossary::GlossaryRefreshError;

use super::{ApiResult, AppState, api_error};

pub(super) async fn statuses(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!(state.content.glossary.statuses()))
}

pub(super) async fn refresh(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    state
        .content
        .glossary
        .refresh(&id)
        .await
        .map_err(refresh_error)?;
    Ok(Json(json!(state.content.glossary.statuses())))
}

pub(super) async fn get_entries(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let inspection = state.content.glossary.inspect_source(&id).ok_or_else(|| {
        api_error(
            StatusCode::NOT_FOUND,
            "glossary.not_found",
            "Glossary source was not found",
        )
    })?;
    Ok(Json(json!({
        "entries": inspection.entries,
        "omitted": inspection.omitted,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PutEntriesRequest {
    entries: Vec<GlossaryEntry>,
}

pub(super) async fn put_entries(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<PutEntriesRequest>,
) -> ApiResult<Json<Value>> {
    let trimmed_id = id.trim();
    if !is_safe_glossary_id(trimmed_id) {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "glossary.invalid_id",
            "Glossary id is invalid",
        ));
    }
    let is_subscription = {
        let config = state.config.config.read().expect("config lock");
        config.glossary.sources.iter().any(|source| {
            matches!(source, GlossarySource::Subscription { id: sid, .. } if sid.trim() == trimmed_id)
        })
    };
    if is_subscription {
        return Err(api_error(
            StatusCode::CONFLICT,
            "glossary.read_only_source",
            "Remote glossary subscriptions cannot be edited locally",
        ));
    }
    state
        .content
        .glossary
        .save_local_entries_async(trimmed_id, payload.entries)
        .await
        .map_err(|detail| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "glossary.invalid_entries",
                detail,
            )
        })?;
    Ok(Json(json!(state.content.glossary.statuses())))
}

fn refresh_error(error: GlossaryRefreshError) -> (StatusCode, Json<Value>) {
    let status = match error.code {
        "glossary_subscription.not_found" => StatusCode::NOT_FOUND,
        "glossary_subscription.disabled" => StatusCode::CONFLICT,
        "glossary_subscription.invalid_url"
        | "glossary_subscription.invalid_redirect"
        | "glossary_subscription.invalid_json"
        | "glossary_subscription.unsupported_version"
        | "glossary_subscription.too_large"
        | "glossary_subscription.too_many_entries"
        | "glossary_subscription.invalid_entry"
        | "glossary_subscription.duplicate_entry" => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::BAD_GATEWAY,
    };
    api_error(status, error.code, error.detail)
}
