use std::convert::Infallible;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::Stream;
use serde_json::json;
use tokio::sync::mpsc;

use crate::learning::{
    AnalysisStreamEvent, AnalyzeLearningItemRequest, LearningError, SelectionQueryRequest,
};

use super::super::{ApiResult, ServiceContext};
use super::analysis::learning_ai_config;
use super::helpers::{
    learning_db_call, learning_validation_error, load_editable_item, validate_id,
};

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct SseTaskStream {
    rx: mpsc::Receiver<Result<Event, Infallible>>,
    _task: AbortOnDrop,
}

impl Stream for SseTaskStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

fn sse_event(name: &str, value: &impl serde::Serialize) -> Result<Event, Infallible> {
    let data = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned());
    Ok(Event::default().event(name).data(data))
}

fn sse_learning_error(error: &LearningError) -> Result<Event, Infallible> {
    sse_event(
        "error",
        &json!({
            "code": error.code,
            "message": error.detail,
            "params": { "retryable": error.retryable },
        }),
    )
}

fn sse_response(
    rx: mpsc::Receiver<Result<Event, Infallible>>,
    handle: tokio::task::JoinHandle<()>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(SseTaskStream {
        rx,
        _task: AbortOnDrop(handle),
    })
    .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

pub(in crate::server) async fn learning_item_analysis_stream(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(mut request): Json<AnalyzeLearningItemRequest>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    validate_id(id)?;
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;
    let item = load_editable_item(&state, id).await?;

    let (tx, rx) = mpsc::channel(32);
    let task_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let on_event: Arc<dyn Fn(AnalysisStreamEvent) + Send + Sync> = Arc::new(move |event| {
            let sse = match event {
                AnalysisStreamEvent::Stage(stage) => sse_event("stage", &json!({ "stage": stage })),
                AnalysisStreamEvent::Partial(partial) => sse_event("partial", &partial),
            };
            let _ = task_tx.try_send(sse);
        });
        let result = state
            .content
            .learning_service
            .analyze_streaming(&item, &profiles, &request, Some(on_event))
            .await;
        let final_event = match result {
            Ok(analysis) => {
                match learning_db_call(&state, move |db| db.save_learning_analysis(&item, analysis))
                    .await
                {
                    Ok(Some(saved)) => sse_event("done", &saved),
                    Ok(None) => sse_event(
                        "error",
                        &json!({
                            "code": "learning.not_found",
                            "message": "Learning item does not exist",
                            "params": { "id": id },
                        }),
                    ),
                    Err(error) => sse_event(
                        "error",
                        &json!({
                            "code": "learning.storage_failed",
                            "message": error.to_string(),
                            "params": { "retryable": false },
                        }),
                    ),
                }
            }
            Err(error) => sse_learning_error(&error),
        };
        let _ = tx.send(final_event).await;
    });

    Ok(sse_response(rx, handle))
}

pub(in crate::server) async fn selection_query_stream(
    State(state): State<ServiceContext>,
    Json(mut request): Json<SelectionQueryRequest>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let (profiles, learning) = learning_ai_config(&state)?;
    request.profile_id = learning.profile_id.unwrap_or_default();
    request.model = learning.model;
    request.thinking_enabled = learning.thinking_enabled;
    request.reasoning_control = learning.reasoning_control;
    request.validate().map_err(learning_validation_error)?;

    let (tx, rx) = mpsc::channel(64);
    let delta_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let sent = Arc::new(Mutex::new(String::new()));
        let sent_ref = sent.clone();
        let on_progress = move |text: &str| {
            let mut prev = sent_ref.lock().expect("selection delta lock");
            let delta = text.strip_prefix(prev.as_str()).unwrap_or(text);
            if delta.is_empty() {
                return;
            }
            let payload = sse_event("delta", &json!({ "text": delta }));
            if delta_tx.try_send(payload).is_ok() {
                *prev = text.to_owned();
            }
        };
        let final_event = match state
            .content
            .learning_service
            .ask_selection_streaming(&profiles, &request, Some(&on_progress))
            .await
        {
            Ok(response) => sse_event("done", &response),
            Err(error) => sse_learning_error(&error),
        };
        let _ = tx.send(final_event).await;
    });

    Ok(sse_response(rx, handle))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::super::items::learning_item_create;
    use super::*;

    #[tokio::test]
    async fn selection_and_analysis_sse_routes_stream_events() {
        use axum::body::to_bytes;
        use axum::response::IntoResponse;

        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(|Json(body): Json<Value>| async move {
                let prompt = body["messages"][0]["content"].as_str().unwrap_or_default();
                let sse = if prompt.contains("Answer the user's question") {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"world\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                } else {
                    concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"summary\\\":\\\"Anal\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"ysis\\\",\\\"confidence\\\":\\\"high\\\"}\"},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    )
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    sse,
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("sse-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        {
            let mut config = state.config.config.write().unwrap();
            config.asr.api_profiles.push(crate::config::ApiProfile {
                id: "core".into(),
                name: "Core".into(),
                provider: "openai_compatible".into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: crate::config::ApiAuthMode::None,
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            });
            config.model_defaults.text = crate::config::ModelBinding {
                backend: crate::config::TranslationBackend::Api,
                profile_id: Some("core".into()),
                model: "core-model".into(),
            };
            config.resolve_model_assignments();
        }
        let (_, Json(item)) = learning_item_create(
            State(state.clone()),
            Json(serde_json::from_value(json!({"kind":"sentence","source_text":"I eat"})).unwrap()),
        )
        .await
        .unwrap();

        let selection_req: SelectionQueryRequest = serde_json::from_value(json!({
            "selected_text":"eat", "source_text":"I eat", "question":"Explain", "explanation_language":"en", "level":"intermediate"
        }))
        .unwrap();
        let sse_resp = selection_query_stream(State(state.clone()), Json(selection_req))
            .await
            .unwrap()
            .into_response();
        let sse_text = String::from_utf8(
            to_bytes(sse_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(sse_text.contains("event: delta"));
        assert!(sse_text.contains("event: done"));
        assert!(sse_text.contains("Hello world"));

        let analysis_req: AnalyzeLearningItemRequest = serde_json::from_value(json!({
            "task_type":"sentence_analysis", "profile_id":"core", "model":"core-model", "explanation_language":"en", "level":"intermediate"
        }))
        .unwrap();
        let analysis_resp = learning_item_analysis_stream(
            State(state),
            Path(item["id"].as_i64().unwrap()),
            Json(analysis_req),
        )
        .await
        .unwrap()
        .into_response();
        let analysis_text = String::from_utf8(
            to_bytes(analysis_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(analysis_text.contains("event: stage"));
        assert!(analysis_text.contains("event: partial"));
        assert!(analysis_text.contains("event: done"));
        assert!(analysis_text.contains("\"Analysis\""));

        provider.abort();
        handle.shutdown().await.unwrap();
    }
}
