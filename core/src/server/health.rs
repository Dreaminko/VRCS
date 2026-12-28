use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde_json::Value;

use super::AppState;

pub(super) async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(crate::app_ops::health::health_snapshot(&state).await)
}
