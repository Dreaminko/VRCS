use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::error::AppError;
use crate::learning::{LearningError, LearningItem, LearningStatus};

use super::super::{ApiResult, ServiceContext, api_error, api_error_with_params, db_call};

async fn learning_db_call_on<T, F>(
    state: &ServiceContext,
    db: Arc<std::sync::Mutex<crate::db::Database>>,
    operation: F,
) -> crate::error::AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::db::Database) -> crate::error::AppResult<T> + Send + 'static,
{
    let features = state.config.features_tx.subscribe();
    db_call(db, move |db| {
        if !features.borrow().learning {
            return Err(AppError::Conflict("Learning is disabled".into()));
        }
        operation(db)
    })
    .await
}

pub(super) async fn learning_db_call<T, F>(
    state: &ServiceContext,
    operation: F,
) -> crate::error::AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::db::Database) -> crate::error::AppResult<T> + Send + 'static,
{
    learning_db_call_on(state, Arc::clone(&state.content.db), operation).await
}

pub(super) async fn learning_db_read_call<T, F>(
    state: &ServiceContext,
    operation: F,
) -> crate::error::AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::db::Database) -> crate::error::AppResult<T> + Send + 'static,
{
    learning_db_call_on(state, state.content.next_read_db(), operation).await
}

pub(super) async fn load_item(state: &ServiceContext, id: i64) -> ApiResult<LearningItem> {
    learning_db_read_call(state, move |db| db.learning_item(id))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))
}

pub(super) async fn load_editable_item(state: &ServiceContext, id: i64) -> ApiResult<LearningItem> {
    let item = load_item(state, id).await?;
    if item.status == LearningStatus::Archived {
        return Err(api_error_with_params(
            StatusCode::CONFLICT,
            "learning.archived",
            json!({ "id": id }),
            "Restore the archived learning item before modifying it",
        ));
    }
    Ok(item)
}

pub(super) fn validate_id(id: i64) -> ApiResult<()> {
    if id <= 0 {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "learning.invalid_id",
            "Learning item ID must be positive",
        ));
    }
    Ok(())
}

pub(super) fn learning_not_found(id: i64) -> (StatusCode, Json<Value>) {
    api_error_with_params(
        StatusCode::NOT_FOUND,
        "learning.not_found",
        json!({ "id": id }),
        "Learning item does not exist",
    )
}

pub(super) fn learning_validation_error(detail: String) -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::UNPROCESSABLE_ENTITY,
        "learning.invalid_request",
        detail,
    )
}

pub(super) fn learning_db_error(error: AppError) -> (StatusCode, Json<Value>) {
    match error {
        AppError::Validation(detail) => learning_validation_error(detail),
        AppError::Conflict(detail) => api_error(StatusCode::CONFLICT, "learning.conflict", detail),
        other => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "learning.storage_failed",
            other.to_string(),
        ),
    }
}

pub(super) fn learning_service_error(error: LearningError) -> (StatusCode, Json<Value>) {
    let status = match error.code {
        "learning.invalid_request"
        | "llm.reasoning_unsupported"
        | "llm.reasoning_budget_invalid"
        | "llm.reasoning_capability_unavailable"
        | "learning.not_configured"
        | "learning.unsupported_provider"
        | "learning.credential_missing"
        | "learning.credential_failed"
        | "learning.invalid_configuration"
        | "learning.draft_invalid"
        | "learning.draft_unavailable" => StatusCode::UNPROCESSABLE_ENTITY,
        "learning.authentication_failed" => StatusCode::UNAUTHORIZED,
        "learning.rate_limited" => StatusCode::TOO_MANY_REQUESTS,
        "learning.timeout" => StatusCode::GATEWAY_TIMEOUT,
        "learning.provider_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
        "learning.invalid_response" => StatusCode::BAD_GATEWAY,
        _ => StatusCode::BAD_GATEWAY,
    };
    api_error_with_params(
        status,
        error.code,
        json!({ "retryable": error.retryable }),
        error.detail,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn feature_switches_recheck_learning_before_queued_database_work() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("queue-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        let db = state.content.db.clone();
        let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            let _lock = db.lock().unwrap();
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        locked_rx.await.unwrap();
        let (queued_tx, queued_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            queued_tx.send(()).unwrap();
            learning_db_call(&state, |_| {
                panic!("Disabled learning work must not reach the database")
            })
            .await
        });
        queued_rx.await.unwrap();
        handle
            .state
            .config
            .features_tx
            .send_modify(|features| features.learning = false);
        release_tx.send(()).unwrap();
        assert!(matches!(
            task.await.unwrap(),
            Err::<(), _>(AppError::Conflict(_))
        ));
        blocker.await.unwrap();
        handle.shutdown().await.unwrap();
    }
}
