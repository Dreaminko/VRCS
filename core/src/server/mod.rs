//! HTTP/WebSocket server layer.
//! Exposes data-plane, audio recognition pipeline, and management endpoints.

mod anki;
mod automations;
pub(crate) mod capabilities;
pub(crate) mod capture;
mod chatbox;
mod cloud;
mod command_ai;
mod conversations;
mod dictionary;
mod external;
mod feature_gate;
mod glossaries;
mod health;
mod lan;
mod learning;
mod local_llama;
mod local_translation;
mod mcp;
mod ocr;
mod osc;
mod provider_diagnostics;
mod qwen_models;
mod routes;
mod ruby;
mod runtime;
pub(crate) mod search;
mod settings;
mod sse;
mod storage;
mod token_handlers;
mod translation;
mod vrcx;
mod ws;

use std::sync::Arc;

use axum::extract::State;
use axum::http::{Method, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{Value, json};

use tower_http::cors::CorsLayer;

use crate::db::db_call;
use crate::error::AppError;

pub(crate) use crate::runtime::{
    AppState, CaptureContext, ContentState, HealthContext, IntegrationState, ModelContext,
    OutputContext, RealtimeContext, ServiceContext, SettingsContext, revision_token_for,
};

const CONFIG_REVISION_HEADER: &str = "x-vrcs-config-revision";
const ALLOWED_ORIGINS: [&str; 4] = [
    "http://tauri.localhost",
    "https://tauri.localhost",
    "tauri://localhost",
    "http://localhost:1420",
];

type ApiResult<T> = Result<T, (StatusCode, Json<Value>)>;

fn api_error(
    status: StatusCode,
    code: impl Into<String>,
    detail: impl Into<String>,
) -> (StatusCode, Json<Value>) {
    api_error_with_params(status, code, json!({}), detail)
}

fn api_error_with_params(
    status: StatusCode,
    code: impl Into<String>,
    params: Value,
    detail: impl Into<String>,
) -> (StatusCode, Json<Value>) {
    let code = code.into();
    let detail = detail.into();
    if status.is_server_error() {
        tracing::error!(status = status.as_u16(), %code, %detail, "HTTP server error response");
    }
    (
        status,
        Json(json!({
            "code": code,
            "params": params,
            "detail": detail,
        })),
    )
}

fn map_app_op_error(error: crate::app_ops::AppOpError) -> (StatusCode, Json<Value>) {
    let status = match error.kind {
        crate::app_ops::AppOpErrorKind::UnprocessableEntity => StatusCode::UNPROCESSABLE_ENTITY,
        crate::app_ops::AppOpErrorKind::Conflict => StatusCode::CONFLICT,
        crate::app_ops::AppOpErrorKind::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        crate::app_ops::AppOpErrorKind::GatewayTimeout => StatusCode::GATEWAY_TIMEOUT,
        crate::app_ops::AppOpErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    };
    api_error_with_params(status, error.code, error.params, error.detail)
}

fn map_text_ai_error(error: crate::llm::TextAiError) -> (StatusCode, Json<Value>) {
    let status = match error.kind {
        crate::llm::TextAiErrorKind::InvalidInput | crate::llm::TextAiErrorKind::NotConfigured => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        crate::llm::TextAiErrorKind::AuthenticationFailed => StatusCode::UNAUTHORIZED,
        crate::llm::TextAiErrorKind::RateLimited => StatusCode::TOO_MANY_REQUESTS,
        crate::llm::TextAiErrorKind::Timeout => StatusCode::GATEWAY_TIMEOUT,
        crate::llm::TextAiErrorKind::ProviderUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        crate::llm::TextAiErrorKind::UpstreamFailed => StatusCode::BAD_GATEWAY,
    };
    api_error_with_params(
        status,
        error.code,
        json!({ "retryable": error.retryable }),
        error.detail,
    )
}

fn api_domain_error(error: AppError, code: &'static str) -> (StatusCode, Json<Value>) {
    api_domain_error_with_params(error, code, json!({}))
}

fn api_domain_error_with_params(
    error: AppError,
    code: &'static str,
    params: Value,
) -> (StatusCode, Json<Value>) {
    let (status, detail) = match &error {
        AppError::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()),
        AppError::Conflict(_) => (StatusCode::CONFLICT, error.to_string()),
        AppError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, error.to_string()),
        AppError::Storage(_) => {
            tracing::error!(code, %error, "Internal storage domain error");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "A storage error occurred".to_owned(),
            )
        }
        AppError::Internal(_) => {
            tracing::error!(code, %error, "Internal domain error");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "An internal error occurred".to_owned(),
            )
        }
    };
    api_error_with_params(status, code, params, detail)
}

fn dictionary_import_error(error: AppError) -> (StatusCode, Json<Value>) {
    let code = match &error {
        AppError::Validation(_) => "dictionary.import_invalid",
        AppError::Conflict(_) => "dictionary.import_conflict",
        AppError::Unavailable(_) => "dictionary.import_unavailable",
        AppError::Storage(_) => "dictionary.import_storage_failed",
        AppError::Internal(_) => "dictionary.import_failed",
    };
    api_domain_error(error, code)
}

/// Constant-time comparison to avoid timing side channels when checking tokens.
fn token_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

async fn authenticate(
    State(state): State<IntegrationState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    // Browser WebSockets cannot send custom `Authorization` headers; `/ws` validates the query token in its handler.
    if request.method() != Method::OPTIONS && request.uri().path() != "/ws" {
        let supplied = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if !token_eq(supplied, &state.bearer_token) {
            return api_error(
                StatusCode::UNAUTHORIZED,
                "auth.unauthorized",
                "Unauthorized",
            )
            .into_response();
        }
    }
    next.run(request).await
}

pub fn router(state: Arc<AppState>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(ALLOWED_ORIGINS.map(|origin| origin.parse().unwrap()))
        .allow_methods(tower_http::cors::Any)
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::HeaderName::from_static("x-vrcs-import-id"),
            header::HeaderName::from_static(CONFIG_REVISION_HEADER),
        ])
        .expose_headers([header::HeaderName::from_static(CONFIG_REVISION_HEADER)]);

    Router::new()
        .merge(routes::core_routes())
        .merge(routes::capture_routes())
        .merge(routes::chatbox_and_osc_routes())
        .merge(routes::conversations_and_search_routes())
        .merge(routes::translation_and_glossary_routes())
        .merge(routes::cloud_and_models_routes())
        .merge(routes::dictionary_and_learning_routes())
        .merge(routes::automation_routes())
        .merge(routes::integrations_routes())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            feature_gate::enforce,
        ))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .layer(cors)
        .with_state(state)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct UiLanguageInput {
    locale: String,
}

async fn update_ui_language(
    State(state): State<Arc<AppState>>,
    Json(input): Json<UiLanguageInput>,
) -> Json<Value> {
    let prefer_traditional = crate::language_detect::is_traditional_chinese_locale(&input.locale);
    state
        .config
        .prefer_traditional_chinese_asr
        .store(prefer_traditional, std::sync::atomic::Ordering::Relaxed);
    Json(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use serde_json::json;

    use super::{api_error_with_params, dictionary_import_error, settings::parse_settings_update};
    use crate::error::AppError;

    #[test]
    fn settings_reject_unknown_nested_fields() {
        let mut settings = serde_json::to_value(crate::config::AppConfig::default()).unwrap();
        settings["audio"]["unknown"] = serde_json::json!(true);
        let body = serde_json::to_vec(&settings).unwrap();

        assert!(
            parse_settings_update(&body)
                .err()
                .unwrap()
                .contains("audio.unknown")
        );
    }

    #[test]
    fn api_errors_include_stable_code_params_and_diagnostic_detail() {
        let (status, body) = api_error_with_params(
            StatusCode::CONFLICT,
            "asr.model.not_downloaded",
            json!({ "model": "small" }),
            "Recognition model small has not been downloaded",
        );

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "asr.model.not_downloaded");
        assert_eq!(body["params"], json!({ "model": "small" }));
        assert_eq!(
            body["detail"],
            "Recognition model small has not been downloaded"
        );
    }

    #[test]
    fn dictionary_storage_errors_are_not_reported_as_validation_errors() {
        let (status, body) = dictionary_import_error(AppError::Storage("disk full".into()));

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["code"], "dictionary.import_storage_failed");
    }

    #[tokio::test]
    async fn health_snapshot_stays_fast_during_delayed_capture_startup_and_shutdown() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        use tokio::sync::watch;

        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.json");
        let handle = crate::start(crate::CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("health-concurrency-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();

        let health_ctx = super::HealthContext {
            config: Arc::clone(&handle.state.config),
            capture: Arc::clone(&handle.state.capture),
            integrations: Arc::clone(&handle.state.integrations),
        };

        // 1. Trigger a delayed speaker pipeline startup (blocked in spawn_blocking audio init).
        let (start_entered_tx, start_entered_rx) = tokio::sync::oneshot::channel();
        let (start_release_tx, start_release_rx) = std::sync::mpsc::channel();
        let dependencies = crate::pipeline::PipelineDependencies::new(
            Arc::clone(&handle.state.content.db),
            handle.state.capture.live_tx.clone(),
            handle.state.content.conversation_catalog_tx.clone(),
            handle.state.content.translation_dispatcher.clone(),
            Arc::clone(&handle.state.config.config),
            Arc::clone(&handle.state.config.language_session),
            handle.state.content.subtitle_output.clone(),
        );
        let capture_for_start = Arc::clone(&handle.state.capture);
        let delayed_start = tokio::spawn(async move {
            let asr_config = crate::config::AsrConfig {
                backend: crate::config::QWEN_MANAGED_BACKEND.into(),
                ..Default::default()
            };
            capture_for_start
                .speaker_pipeline
                .start_with_audio(
                    16_000,
                    None,
                    &crate::config::VadConfig::default(),
                    asr_config,
                    dependencies,
                    move || {
                        let _ = start_entered_tx.send(());
                        let _ = start_release_rx.recv();
                        Err(crate::audio::AudioError::with_code(
                            "audio.simulated_delay",
                            "Simulated delayed audio start",
                        ))
                    },
                )
                .await
        });

        // 2. Trigger delayed shutdowns on microphone pipeline, microphone monitor, and network session.
        let (mic_stop_tx, mut mic_stop_rx) = watch::channel(false);
        let (mic_stop_seen_tx, mic_stop_seen_rx) = tokio::sync::oneshot::channel();
        let (mic_release_tx, mic_release_rx) = tokio::sync::oneshot::channel();
        handle.state.capture.microphone_pipeline.install_test_task(
            crate::models::AudioDevice {
                id: 1,
                device_key: Some("mic-1".into()),
                name: "Mic".into(),
                is_default: true,
                is_loopback: false,
                sample_rate: 16_000,
                channels: 1,
            },
            mic_stop_tx,
            tokio::spawn(async move {
                mic_stop_rx.changed().await.unwrap();
                let _ = mic_stop_seen_tx.send(());
                let _ = mic_release_rx.await;
            }),
        );
        let capture_for_mic_stop = Arc::clone(&handle.state.capture);
        let delayed_mic_stop = tokio::spawn(async move {
            capture_for_mic_stop.microphone_pipeline.stop().await;
        });

        let (mon_stop_tx, mut mon_stop_rx) = watch::channel(false);
        let (mon_stop_seen_tx, mon_stop_seen_rx) = tokio::sync::oneshot::channel();
        let (mon_release_tx, mon_release_rx) = tokio::sync::oneshot::channel();
        handle.state.capture.microphone_monitor.install_test_task(
            crate::models::AudioDevice {
                id: 2,
                device_key: Some("mic-mon".into()),
                name: "Mic Monitor".into(),
                is_default: true,
                is_loopback: false,
                sample_rate: 16_000,
                channels: 1,
            },
            mon_stop_tx,
            tokio::spawn(async move {
                mon_stop_rx.changed().await.unwrap();
                let _ = mon_stop_seen_tx.send(());
                let _ = mon_release_rx.await;
            }),
        );
        let capture_for_mon_stop = Arc::clone(&handle.state.capture);
        let delayed_mon_stop = tokio::spawn(async move {
            capture_for_mon_stop.microphone_monitor.stop().await;
        });

        let (net_stop_seen_tx, net_stop_seen_rx) = tokio::sync::oneshot::channel();
        let (net_release_tx, net_release_rx) = std::sync::mpsc::channel();
        let net_stop = Arc::new(AtomicBool::new(false));
        let net_worker_stop = Arc::clone(&net_stop);
        let net_thread = std::thread::spawn(move || {
            while !net_worker_stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = net_stop_seen_tx.send(());
            let _ = net_release_rx.recv();
        });
        handle.state.capture.network_session.install_test_capture(
            crate::player_audio::session::NetworkConsumers {
                voice: true,
                chatbox: false,
            },
            crate::player_audio::Capture::for_test(net_stop, net_thread),
        );
        let capture_for_net_stop = Arc::clone(&handle.state.capture);
        let delayed_net_stop = tokio::spawn(async move {
            capture_for_net_stop.network_session.stop().await;
        });

        // Wait until all four capture components are actively inside their slow startup/shutdown.
        start_entered_rx.await.unwrap();
        mic_stop_seen_rx.await.unwrap();
        mon_stop_seen_rx.await.unwrap();
        net_stop_seen_rx.await.unwrap();

        // Poll health_snapshot repeatedly while all four components are blocked.
        for _ in 0..5 {
            let poll_started = Instant::now();
            let snapshot = crate::app_ops::health::health_snapshot(&health_ctx).await;
            let elapsed = poll_started.elapsed();
            assert!(
                elapsed < Duration::from_millis(100),
                "health_snapshot blocked for {elapsed:?} during slow capture startup/shutdown"
            );
            assert_eq!(snapshot["status"], "ok");
            assert_eq!(snapshot["service"], "vrcs-core");
            assert_eq!(snapshot["capture_running"], false);
            assert_eq!(snapshot["microphone_test_running"], false);
            assert_eq!(snapshot["network_capture_running"], false);
        }

        // Release all delayed operations and ensure they complete cleanly.
        start_release_tx.send(()).unwrap();
        let _ = mic_release_tx.send(());
        let _ = mon_release_tx.send(());
        net_release_tx.send(()).unwrap();

        assert!(delayed_start.await.unwrap().is_err());
        delayed_mic_stop.await.unwrap();
        delayed_mon_stop.await.unwrap();
        delayed_net_stop.await.unwrap();

        handle.shutdown().await.unwrap();
    }
}
