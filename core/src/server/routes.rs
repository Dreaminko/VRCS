use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{delete, get, patch, post, put};

use crate::yomitan;

use super::{
    AppState, anki, automations, capabilities, capture, chatbox, cloud, command_ai, conversations,
    dictionary, external, glossaries, health, lan, lan_display, learning, local_llama,
    local_translation, mcp, ocr, osc, provider_diagnostics, qwen_models, ruby, search, settings,
    storage, translation, update_ui_language, vrcx, ws,
};

pub(super) fn core_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/health", get(health::health))
        .route("/api/diagnostics/logs", get(health::diagnostic_logs))
        .route("/api/capabilities", get(capabilities::get))
        .route(
            "/api/settings",
            get(settings::get_settings).put(settings::update_settings),
        )
        .route("/api/ui-language", put(update_ui_language))
        .route("/ws", get(ws::ws_handler))
}

pub(super) fn capture_routes() -> Router<Arc<AppState>> {
    Router::new()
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
}

pub(super) fn chatbox_and_osc_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/osc/test", post(osc::test_message))
        .route("/api/unitext/test", post(osc::test_unitext))
        .route("/api/unitext/clear", post(osc::clear_unitext_handler))
        .route("/api/chatbox/preview", post(chatbox::preview))
        .route("/api/chatbox/messages", post(chatbox::send))
        .route(
            "/api/chatbox/preferences",
            get(chatbox::get_preferences).put(chatbox::update_preferences),
        )
}

pub(super) fn conversations_and_search_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/subtitles",
            get(dictionary::subtitle_history).delete(storage::clear_subtitle_history),
        )
        .route("/api/subtitles/search", get(search::subtitles))
        .route("/api/subtitles/search/facets", get(search::facets))
        .route("/api/search/ai/plan", post(command_ai::plan_command))
        .route(
            "/api/search/ai/plan/stream",
            post(command_ai::plan_command_stream),
        )
        .route("/api/search/ai/execute", post(command_ai::execute_command))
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
        .route("/api/conversations/{id}/export", get(conversations::export))
        .route(
            "/api/conversations/{id}/subtitles",
            get(conversations::subtitles),
        )
        .route(
            "/api/conversations/{id}/subtitles/{subtitle_id}/context",
            get(conversations::subtitle_context),
        )
        .route("/api/storage/stats", get(storage::database_stats))
}

pub(super) fn translation_and_glossary_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/translations/preview",
            post(translation::translation_preview),
        )
        .route(
            "/api/translations/prompt-preview",
            post(translation::prompt_preview),
        )
        .route(
            "/api/subtitles/{subtitle_id}/translation",
            post(translation::subtitle_translate),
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
            "/api/local-translation/models/{id}",
            delete(local_translation::delete),
        )
        .route("/api/glossaries/status", get(glossaries::statuses))
        .route("/api/glossaries/{id}/refresh", post(glossaries::refresh))
        .route(
            "/api/glossaries/{id}/entries",
            get(glossaries::get_entries).put(glossaries::put_entries),
        )
}

pub(super) fn cloud_and_models_routes() -> Router<Arc<AppState>> {
    Router::new()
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
        .route(
            "/api/ocr/models",
            get(ocr::model_status).delete(ocr::model_delete),
        )
        .route("/api/ocr/models/download", post(ocr::model_download))
        .route("/api/ocr/runtime", get(ocr::runtime_status))
        .route(
            "/api/ocr/recognize",
            post(ocr::recognize).layer(DefaultBodyLimit::max(ocr::MAX_IMAGE_BODY_BYTES)),
        )
        .route(
            "/api/vision/ask/stream",
            post(ocr::vision_ask_stream).layer(DefaultBodyLimit::max(ocr::MAX_IMAGE_BODY_BYTES)),
        )
        .route("/api/ruby/annotate", post(ruby::annotate))
        .route("/api/ruby/assets", get(ruby::assets_list))
        .route("/api/ruby/assets/{id}/download", post(ruby::asset_download))
        .route("/api/ruby/assets/{id}/cancel", post(ruby::asset_cancel))
        .route("/api/ruby/assets/{id}", delete(ruby::asset_delete))
        .route("/api/providers", get(cloud::provider_list))
        .route(
            "/api/profile",
            get(cloud::profile_list).post(cloud::profile_create),
        )
        .route(
            "/api/profile/{profile_id}",
            put(cloud::profile_update).delete(cloud::profile_delete),
        )
        .route(
            "/api/profile/{profile_id}/credential",
            put(cloud::credential_write).delete(cloud::credential_delete),
        )
        .route("/api/asr/active", put(cloud::profile_activate))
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
}

pub(super) fn dictionary_and_learning_routes() -> Router<Arc<AppState>> {
    Router::new()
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
            "/api/learning/items/{id}/translate",
            post(learning::learning_item_translate),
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
}

pub(super) fn automation_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/automations",
            get(automations::list).post(automations::create),
        )
        .route("/api/automations/reorder", patch(automations::reorder))
        .route("/api/automations/paused", put(automations::set_paused))
        .route("/api/automations/undo", post(automations::undo))
        .route("/api/automations/ai/chat", post(automations::ai_chat))
        .route(
            "/api/automations/{id}",
            put(automations::update).delete(automations::delete),
        )
        .route(
            "/api/automations/{id}/enabled",
            patch(automations::set_enabled),
        )
        .route("/api/automations/{id}/run", post(automations::run_now))
        .route("/api/automations/{id}/test", post(automations::test_rule))
        .route("/api/automations/{id}/runs", get(automations::runs))
}

pub(super) fn integrations_routes() -> Router<Arc<AppState>> {
    Router::new()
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
            "/api/lan-server/token",
            get(lan::token_status)
                .put(lan::token_write)
                .delete(lan::token_delete),
        )
        .route("/api/lan-server/status", get(lan::runtime_status))
        .route(
            "/api/lan-server/pair-pin",
            get(lan::pair_pin_status)
                .post(lan::pair_pin_create)
                .delete(lan::pair_pin_cancel),
        )
        .route("/api/lan-client/discover", get(lan::discover))
        .route("/api/lan-client/pair/request", post(lan::pair_request))
        .route("/api/lan-client/pair", post(lan::pair_with_pin))
        .route("/api/lan-display/status", get(lan_display::runtime_status))
        .route("/api/lan-display/reset-auth", post(lan_display::reset_auth))
        .route(
            "/api/vrcx/token",
            get(vrcx::token_status)
                .put(vrcx::token_write)
                .delete(vrcx::token_delete),
        )
        .route("/api/vrcx/status", get(vrcx::runtime_status))
        .route("/api/vrcx/test", post(vrcx::test_connection))
}
