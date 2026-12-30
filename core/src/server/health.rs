use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AppState;

pub(super) async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(crate::app_ops::health::health_snapshot(&state).await)
}

#[derive(Deserialize)]
pub(super) struct LogsQuery {
    after_seq: Option<u64>,
    limit: Option<usize>,
}

pub(super) async fn diagnostic_logs(Query(query): Query<LogsQuery>) -> Json<Value> {
    let limit = query.limit.unwrap_or(200);
    let (entries, latest_seq) = crate::recent_logs(query.after_seq, limit);
    Json(json!({
        "entries": entries,
        "latest_seq": latest_seq,
    }))
}
