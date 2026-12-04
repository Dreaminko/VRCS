use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use super::{ApiResult, AppState, api_error};

pub(super) async fn test_image(State(state): State<Arc<AppState>>) -> ApiResult<Json<Value>> {
    let answer = crate::vision::VisionService::new(state)
        .test_image()
        .await
        .map_err(|detail| {
            let (status, code, message) = match detail.split_once(": ") {
                Some((prefix, rest)) if prefix.starts_with("llm.") => {
                    let status = match prefix {
                        "llm.reasoning_unsupported"
                        | "llm.reasoning_budget_invalid"
                        | "llm.reasoning_capability_unavailable"
                        | "llm.invalid_request"
                        | "llm.model_required" => StatusCode::UNPROCESSABLE_ENTITY,
                        "llm.authentication_failed" => StatusCode::UNAUTHORIZED,
                        "llm.rate_limited" => StatusCode::TOO_MANY_REQUESTS,
                        "llm.timeout" => StatusCode::GATEWAY_TIMEOUT,
                        "llm.provider_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
                        _ => StatusCode::BAD_GATEWAY,
                    };
                    (status, prefix.to_owned(), rest.to_owned())
                }
                _ => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "vision.test_failed".to_owned(),
                    detail,
                ),
            };
            api_error(status, code, message)
        })?;
    Ok(Json(json!({ "answer": answer })))
}
