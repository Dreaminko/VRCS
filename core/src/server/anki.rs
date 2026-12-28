use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::anki as anki_service;
use crate::models::CardRequest;

use super::{ApiResult, AppState, api_error, api_error_with_params};

pub(super) async fn anki_status(State(state): State<Arc<AppState>>) -> Json<Value> {
    let config = state
        .config
        .config
        .read()
        .expect("config lock")
        .anki
        .clone();
    Json(anki_service::status(&state.integrations.http, &config).await)
}

pub(crate) async fn anki_add_card(
    State(state): State<Arc<AppState>>,
    Json(card): Json<CardRequest>,
) -> ApiResult<Json<Value>> {
    card.validate()
        .map_err(|error| api_error(StatusCode::UNPROCESSABLE_ENTITY, "anki.card_invalid", error))?;
    let config = state
        .config
        .config
        .read()
        .expect("config lock")
        .anki
        .clone();
    let mut features = state.config.features_tx.subscribe();
    let ruby = Some(std::sync::Arc::clone(&state.config.ruby_service));
    let note_id = anki_service::create_card_with_ruby(
        &state.integrations.http,
        &card,
        &config,
        ruby,
        async move {
            let _ = features.wait_for(|features| !features.anki).await;
        },
    )
    .await
    .map_err(|e| {
        api_error_with_params(
            StatusCode::from_u16(e.status_code).unwrap_or(StatusCode::BAD_GATEWAY),
            format!("anki.{}", e.code),
            e.params,
            e.message,
        )
    })?;
    Ok(Json(json!({ "note_id": note_id })))
}
