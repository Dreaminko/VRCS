//! HTTP/WebSocket server layer.
//! Exposes data-plane, audio recognition pipeline, and management endpoints.

mod anki;
pub(crate) mod capabilities;
pub(crate) mod capture;
mod chatbox;
mod cloud;
mod conversations;
mod dictionary;
mod external;
mod feature_gate;
mod glossaries;
mod learning;
mod local_llama;
mod local_translation;
mod mcp;
mod model_cache;
mod ocr;
mod osc;
mod provider_diagnostics;
mod qwen_models;
mod runtime;
mod search;
mod settings;
mod storage;
mod translation;
mod vision;
mod vrcx;
mod ws;

use std::sync::{Arc, Mutex};

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{Method, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use tower_http::cors::CorsLayer;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::yomitan;

pub(crate) use capture::{capture_start, capture_stop};
pub(crate) use chatbox::{osc_inbound_callback, send_input as send_chatbox_input};
pub(crate) use conversations::archive_active_conversation;
pub(crate) use osc::clear_unitext;
pub(crate) use runtime::{
    AppState, CaptureContext, CaptureRuntime, CaptureRuntimeInput, ConfigRuntime,
    ConfigRuntimeInput, ContentServices, ContentServicesInput, ContentState, HealthContext,
    IntegrationRuntime, IntegrationRuntimeInput, IntegrationState, ModelContext, OutputContext,
    RealtimeContext, ServiceContext, SettingsContext,
};
pub(crate) use settings::{apply_validated_candidate_update, dry_run_candidate_update};
pub(crate) use translation::translate_chatbox_text;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
const CONFIG_REVISION_HEADER: &str = "x-vrcs-config-revision";

pub(crate) fn revision_token_for(config: &ConfigRuntime, revision: u64) -> String {
    format!("{}:{revision}", config.config_epoch)
}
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

pub(crate) async fn db_call<T, F>(db: Arc<Mutex<Database>>, operation: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Database) -> AppResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let mut database = db
            .lock()
            .map_err(|_| AppError::internal("Database lock is unavailable"))?;
        operation(&mut database)
    })
    .await
    .map_err(|error| AppError::internal(format!("Database task exited unexpectedly: {error}")))?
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
        .route("/health", get(health))
        .route("/api/capabilities", get(capabilities::get))
        .route("/api/audio/devices", get(capture::audio_devices))
        .route("/api/capture/start", post(capture::capture_start))
        .route("/api/capture/stop", post(capture::capture_stop))
        .route(
            "/api/capture/network/start",
            post(capture::network_capture_start),
        )
        .route(
            "/api/capture/network/stop",
            post(capture::network_capture_stop),
        )
        .route(
            "/api/audio/microphone-test/start",
            post(capture::microphone_test_start),
        )
        .route(
            "/api/audio/microphone-test/stop",
            post(capture::microphone_test_stop),
        )
        .route("/api/osc/test", post(osc::test_message))
        .route("/api/unitext/test", post(osc::test_unitext))
        .route("/api/unitext/clear", post(osc::clear_unitext))
        .route("/api/chatbox/preview", post(chatbox::preview))
        .route("/api/chatbox/messages", post(chatbox::send))
        .route(
            "/api/chatbox/preferences",
            get(chatbox::get_preferences).put(chatbox::update_preferences),
        )
        .route(
            "/api/subtitles",
            get(dictionary::subtitle_history).delete(storage::clear_subtitle_history),
        )
        .route("/api/subtitles/search", get(search::subtitles))
        .route("/api/subtitles/search/facets", get(search::facets))
        .route(
            "/api/conversations",
            get(conversations::catalog).post(conversations::create),
        )
        .route(
            "/api/conversations/{id}",
            patch(conversations::update).delete(conversations::delete_conversation),
        )
        .route(
            "/api/conversations/{id}/title",
            post(conversations::generate_title),
        )
        .route(
            "/api/conversations/{id}/summary",
            post(conversations::generate_summary),
        )
        .route(
            "/api/conversations/{id}/preview",
            get(conversations::preview),
        )
        .route(
            "/api/conversations/{id}/subtitles",
            get(conversations::subtitles),
        )
        .route(
            "/api/conversations/{id}/subtitles/{subtitle_id}/context",
            get(conversations::subtitle_context),
        )
        .route("/api/storage/stats", get(storage::database_stats))
        .route(
            "/api/translations/preview",
            post(translation::translation_preview),
        )
        .route(
            "/api/translations/prompt-preview",
            post(translation::prompt_preview),
        )
        .route("/api/local-translation", get(local_translation::status))
        .route(
            "/api/local-translation/download",
            post(local_translation::download),
        )
        .route(
            "/api/local-translation/cancel",
            post(local_translation::cancel),
        )
        .route(
            "/api/local-translation/verify",
            post(local_translation::verify),
        )
        .route(
            "/api/local-translation/unload",
            post(local_translation::unload),
        )
        .route(
            "/api/local-translation/models/{id}",
            delete(local_translation::delete),
        )
        .route("/api/local-models/llama", get(local_llama::status))
        .route("/api/local-models/gpus", get(local_llama::gpus))
        .route(
            "/api/local-models/llama/inspect",
            post(local_llama::inspect),
        )
        .route("/api/local-models/llama/import", post(local_llama::import))
        .route(
            "/api/local-models/llama/{id}",
            patch(local_llama::update).delete(local_llama::delete),
        )
        .route("/api/local-models/llama/{id}/load", post(local_llama::load))
        .route("/api/local-models/llama/unload", post(local_llama::unload))
        .route(
            "/api/local-models/llama/{id}/test",
            post(local_llama::test_model),
        )
        .route("/api/glossaries/status", get(glossaries::statuses))
        .route("/api/glossaries/{id}/refresh", post(glossaries::refresh))
        .route(
            "/api/glossaries/{id}/entries",
            get(glossaries::get_entries).put(glossaries::put_entries),
        )
        .route(
            "/api/subtitles/{subtitle_id}/translation",
            post(translation::subtitle_translate),
        )
        .route(
            "/api/settings",
            get(settings::get_settings).put(settings::update_settings),
        )
        .route("/api/ui-language", axum::routing::put(update_ui_language))
        .route(
            "/api/external-api/token",
            get(external::token_status)
                .put(external::token_write)
                .delete(external::token_delete),
        )
        .route("/api/external-api/status", get(external::runtime_status))
        .route(
            "/api/mcp/token",
            get(mcp::token_status)
                .put(mcp::token_write)
                .delete(mcp::token_delete),
        )
        .route("/api/mcp/status", get(mcp::runtime_status))
        .route(
            "/api/vrcx/token",
            get(vrcx::token_status)
                .put(vrcx::token_write)
                .delete(vrcx::token_delete),
        )
        .route("/api/vrcx/status", get(vrcx::runtime_status))
        .route("/api/vrcx/test", post(vrcx::test_connection))
        .route(
            "/api/ocr/models",
            get(ocr::model_status).delete(ocr::model_delete),
        )
        .route("/api/ocr/models/download", post(ocr::model_download))
        .route("/api/ocr/runtime", get(ocr::runtime_status))
        .route("/api/vision/test", post(vision::test_image))
        .route("/api/providers", get(cloud::provider_list))
        .route(
            "/api/profile",
            get(cloud::profile_list).post(cloud::profile_create),
        )
        .route(
            "/api/profile/{profile_id}",
            axum::routing::put(cloud::profile_update).delete(cloud::profile_delete),
        )
        .route(
            "/api/profile/{profile_id}/credential",
            axum::routing::put(cloud::credential_write).delete(cloud::credential_delete),
        )
        .route(
            "/api/asr/active",
            axum::routing::put(cloud::profile_activate),
        )
        .route(
            "/api/profile/{profile_id}/test",
            post(provider_diagnostics::credential_test),
        )
        .route(
            "/api/profile/{profile_id}/models",
            get(cloud::profile_models),
        )
        .route(
            "/api/profile/{profile_id}/services/{service_id}/models",
            get(cloud::profile_service_models),
        )
        .route("/api/asr/local-models/qwen", get(qwen_models::list))
        .route(
            "/api/asr/local-models/qwen/runtime",
            get(qwen_models::runtime_status),
        )
        .route(
            "/api/asr/local-models/qwen/runtime/download",
            post(qwen_models::download_runtime),
        )
        .route(
            "/api/asr/local-models/qwen/runtime/cancel",
            post(qwen_models::cancel_runtime),
        )
        .route(
            "/api/asr/local-models/qwen/{package}/download",
            post(qwen_models::download),
        )
        .route(
            "/api/asr/local-models/qwen/{package}/cancel",
            post(qwen_models::cancel),
        )
        .route(
            "/api/asr/local-models/qwen/{package}/verify",
            post(qwen_models::verify),
        )
        .route(
            "/api/asr/local-models/qwen/{package}",
            delete(qwen_models::delete),
        )
        .route("/api/dictionary", get(dictionary::dictionary_lookup))
        .route("/api/dictionaries", get(dictionary::dictionary_list))
        .route(
            "/api/dictionaries/import",
            post(dictionary::dictionary_import)
                .layer(DefaultBodyLimit::max(yomitan::MAX_ARCHIVE_BYTES))
                .layer(middleware::from_fn(dictionary::limit_dictionary_import)),
        )
        .route(
            "/api/dictionaries/import/{import_id}",
            get(dictionary::dictionary_import_progress),
        )
        .route(
            "/api/dictionaries/{source_id}",
            delete(dictionary::dictionary_delete),
        )
        .route("/api/anki/status", get(anki::anki_status))
        .route("/api/anki/cards", post(anki::anki_add_card))
        .route(
            "/api/learning/items",
            get(learning::learning_items).post(learning::learning_item_create),
        )
        .route(
            "/api/learning/capture-keys",
            get(learning::learning_capture_keys),
        )
        .route(
            "/api/learning/items/{id}",
            get(learning::learning_item_get)
                .patch(learning::learning_item_patch)
                .delete(learning::learning_item_delete),
        )
        .route(
            "/api/learning/items/{id}/archive",
            post(learning::learning_item_archive),
        )
        .route(
            "/api/learning/items/{id}/restore",
            post(learning::learning_item_restore),
        )
        .route(
            "/api/learning/items/{id}/analysis",
            post(learning::learning_item_analyze),
        )
        .route(
            "/api/learning/items/{id}/analysis/stream",
            post(learning::learning_item_analysis_stream),
        )
        .route(
            "/api/learning/selection-query",
            post(learning::selection_query),
        )
        .route(
            "/api/learning/selection-query/stream",
            post(learning::selection_query_stream),
        )
        .route(
            "/api/learning/items/{id}/draft",
            post(learning::learning_item_draft),
        )
        .route(
            "/api/learning/items/{id}/fill-blank/prepare",
            post(learning::learning_item_fill_blank_prepare),
        )
        .route(
            "/api/learning/items/{id}/fill-blank/generate",
            post(learning::learning_item_fill_blank_generate),
        )
        .route(
            "/api/learning/items/{id}/export",
            post(learning::learning_item_export),
        )
        .route("/ws", get(ws::ws_handler))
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

async fn health(State(state): State<HealthContext>) -> Json<Value> {
    Json(health_snapshot(&state).await)
}

pub(crate) async fn health_snapshot(state: &HealthContext) -> Value {
    let (config_schema, microphone_enabled, managed_qwen) = {
        let config = state.config.config.read().expect("config lock");
        (
            config.schema_version,
            config.audio.microphone.mode != "disabled",
            config.asr.backend == crate::config::QWEN_MANAGED_BACKEND,
        )
    };
    let vad_backend = state.capture.vad_runtime.backend();
    let vad_model_version = state.capture.vad_runtime.model_version();
    let (asr_status, asr_error) = if managed_qwen {
        let snapshot = state.capture.qwen_runtime.snapshot().await;
        (snapshot.status, snapshot.error)
    } else {
        ("not_loaded", None)
    };
    let (speaker_running, audio_device, speaker_error) = {
        let pipeline = state.capture.speaker_pipeline.lock().await;
        (
            pipeline.running(),
            pipeline.device().cloned(),
            pipeline.last_error(),
        )
    };
    let capture_requested = state
        .capture
        .capture_requested
        .load(std::sync::atomic::Ordering::SeqCst);
    let network_capture_requested = state
        .capture
        .network_capture_requested
        .load(std::sync::atomic::Ordering::SeqCst);
    let (
        network_running,
        network_capture_running,
        network_capture,
        player_audio,
        vrchat_chatbox,
        network_players,
    ) = {
        let network = state.capture.network_session.lock().await;
        let running = network.running();
        let (net_status, voice, text, players) = network.health_snapshot();
        let receiving_text = text
            .as_ref()
            .is_some_and(|status| status.phase != "failed" && status.phase != "stopped");
        (
            capture_requested && running && receiving_text,
            running,
            net_status,
            voice,
            text,
            players,
        )
    };
    let (microphone_running, microphone_device, microphone_error) = {
        let pipeline = state.capture.microphone_pipeline.lock().await;
        (
            pipeline.running(),
            pipeline.device().cloned(),
            pipeline.last_error(),
        )
    };
    let (microphone_test_running, microphone_test_device) = {
        let monitor = state.capture.microphone_monitor.lock().await;
        (monitor.running(), monitor.device().cloned())
    };
    let last_error = speaker_error.or(microphone_error).or(asr_error);
    let osc = state.integrations.osc.status();
    let osc_inbound = state
        .integrations
        .osc_inbound_status
        .read()
        .expect("OSC inbound status lock")
        .clone();
    let unitext = state.integrations.unitext.status();
    let vrchat_mute_sync = state.integrations.vrchat_mute_sync.status();
    let language_session = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .clone();
    json!({
        "status": "ok",
        "service": "vrcs-core",
        "version": CORE_VERSION,
        "config_schema": config_schema,
        "capture_running": speaker_running || microphone_running || network_running,
        "capture_requested": capture_requested,
        "network_capture_requested": network_capture_requested,
        "network_capture_running": network_capture_running,
        "network_capture": network_capture,
        "microphone_capture_state": if capture_requested && microphone_enabled
            && vrchat_mute_sync.muted == Some(true) {
            "paused_vrchat_muted"
        } else if microphone_running {
            "running"
        } else {
            "stopped"
        },
        "audio_device": audio_device,
        "player_audio": player_audio,
        "network_players": network_players,
        "vrchat_chatbox": vrchat_chatbox,
        "room_context": state.capture.room_context.reader().health(),
        "microphone_device": microphone_device,
        "microphone_test_running": microphone_test_running,
        "microphone_test_device": microphone_test_device,
        "asr_status": asr_status,
        "vad_backend": vad_backend,
        "vad_model_version": vad_model_version,
        "last_error": last_error,
        "osc": osc,
        "osc_inbound": osc_inbound,
        "unitext": unitext,
        "language_session": language_session,
        "vrchat_mute_sync": vrchat_mute_sync,
    })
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
}
