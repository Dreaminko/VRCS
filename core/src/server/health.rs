use axum::Json;
use axum::extract::State;
use serde_json::Value;

use super::HealthContext;

pub(super) async fn health(State(state): State<HealthContext>) -> Json<Value> {
    Json(crate::app_ops::health::health_snapshot(&state).await)
}
