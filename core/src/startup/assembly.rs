use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;

use tokio::sync::{Mutex as AsyncMutex, Semaphore, broadcast, watch};
use tokio::task::JoinHandle;

use crate::db::Database;
use crate::microphone_monitor::MicrophoneMonitor;
use crate::pipeline::TranscriptionPipeline;
use crate::runtime::{
    AppState, CaptureRuntime, ConfigRuntime, ContentServices, IntegrationRuntime,
    LanDisplayRuntimeStatus, LanDisplayServerHandle, McpRuntimeStatus, McpServerHandle,
    ModelCatalogCache,
};
use crate::{
    asr, credentials, domain_events, external_api, glossary, learning, osc, smart_turn,
    subtitle_output, translation, unitext, vad, vrchat_mute_sync, vrcx,
};

use super::plan::StartupPlan;

pub(crate) struct RuntimeAssembly {
    pub(crate) requested_address: std::net::SocketAddr,
    pub(crate) session_token: String,
    pub(crate) shutdown_tx: watch::Sender<bool>,
    pub(crate) shutdown_rx: watch::Receiver<bool>,
    pub(crate) state: Arc<AppState>,
    pub(crate) model_manager: Arc<asr::ModelManager>,
    pub(crate) vad_runtime: vad::VadRuntimeState,
    pub(crate) vad_prepare_task: Option<JoinHandle<()>>,
}

impl RuntimeAssembly {
    pub(crate) async fn build<F>(
        plan: StartupPlan,
        prepare_model: impl FnOnce(std::path::PathBuf, Arc<crate::downloads::DownloadSources>) -> F,
    ) -> Result<Self, String>
    where
        F: std::future::Future<Output = Result<(), String>> + Send + 'static,
    {
        let effective = crate::config::apply_feature_gates(&plan.config);
        let mut database = Database::open(&plan.database_path).map_err(|error| {
            format!(
                "Failed to open database {}: {error}",
                plan.database_path.display()
            )
        })?;
        database
            .set_subtitle_history_max_bytes(plan.config.storage.subtitle_history_max_bytes)
            .map_err(|error| format!("Failed to apply subtitle history storage quota: {error}"))?;

        let shared_ocr_directory = crate::ocr::model_directory(&plan.asr_model_dir);
        let legacy_ocr_directory = plan
            .config_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("models/ocr/ppocrv6-small");
        if let Err(error) =
            crate::ocr::migrate_legacy_model_directory(&legacy_ocr_directory, &shared_ocr_directory)
        {
            tracing::warn!(
                %error,
                source = %legacy_ocr_directory.display(),
                destination = %shared_ocr_directory.display(),
                "Legacy OCR model directory could not be moved into shared model storage"
            );
        }
        let config_runtime = ConfigRuntime::new(
            plan.config_path.clone(),
            plan.asr_model_dir.clone(),
            plan.asr_model_dir_override.clone(),
            plan.config.clone(),
        );
        let vad_preparer = vad::VadPreparer::new(
            plan.vad_model_path.clone(),
            plan.managed_vad_model,
            Arc::clone(&config_runtime.download_sources),
        );
        let preparation = prepare_model(
            plan.vad_model_path.clone(),
            Arc::clone(&config_runtime.download_sources),
        );
        let (vad_runtime, vad_prepare_task) = prepare_vad(&plan, preparation).await;
        let model_manager = Arc::new(
            asr::ModelManager::new(plan.asr_model_dir.clone())?
                .with_download_sources(Arc::clone(&config_runtime.download_sources)),
        );

        let (live_tx, _) = broadcast::channel(100);
        let (conversation_catalog_tx, _) = broadcast::channel(50);
        let domain_events = domain_events::DomainEventHub::new();
        let exact_subtitle_bytes_cache = database.exact_subtitle_bytes_cache();
        let db = Arc::new(Mutex::new(database));
        let (db_read, db_read_pool) = if plan.database_path == std::path::Path::new(":memory:") {
            (Arc::clone(&db), vec![Arc::clone(&db)])
        } else {
            const READ_POOL_SIZE: usize = 4;
            let mut pool = Vec::with_capacity(READ_POOL_SIZE);
            for _ in 0..READ_POOL_SIZE {
                let mut reader =
                    Database::open_read_only(&plan.database_path).map_err(|error| {
                        format!(
                            "Failed to open read-only database {}: {error}",
                            plan.database_path.display()
                        )
                    })?;
                reader.set_read_only_quota(plan.config.storage.subtitle_history_max_bytes);
                reader.set_exact_subtitle_bytes_cache(Arc::clone(&exact_subtitle_bytes_cache));
                pool.push(Arc::new(Mutex::new(reader)));
            }
            (Arc::clone(&pool[0]), pool)
        };
        let osc = osc::OscChatboxDispatcher::new_with_db_and_events(
            effective.osc.clone(),
            Arc::clone(&db),
            domain_events.clone(),
        );
        let subtitle_output = subtitle_output::SubtitleLifecyclePublisher::with_domain_events(
            osc.clone(),
            domain_events.clone(),
        );
        let glossary = Arc::new(
            glossary::GlossaryStore::new(
                plan.glossary_cache_path.clone(),
                effective.glossary.clone(),
            )?
            .with_domain_events(domain_events.clone()),
        );
        let qwen_runtime_dir = plan.config_path.with_file_name("runtimes").join("qwen");
        let gpu_catalog = Arc::clone(&config_runtime.gpu_catalog);
        let local_translation_models = Arc::new(translation::LocalTranslationModels::new(
            plan.asr_model_dir.clone(),
            Arc::clone(&config_runtime.download_sources),
        )?);
        let plamo_runtime = Arc::new(
            translation::PlamoRuntime::new(qwen_runtime_dir.clone())
                .with_gpu_catalog(Arc::clone(&gpu_catalog))
                .with_config(plan.config.local_translation.clone()),
        );
        let local_llama_models = Arc::new(crate::llm::local_models::CustomLocalModels::load(
            plan.custom_local_models_path.clone(),
        )?);
        let local_llama_runtime = Arc::new(
            crate::llm::local_runtime::LocalLlamaRuntime::new(
                qwen_runtime_dir.clone(),
                Arc::clone(&local_llama_models),
            )
            .with_gpu_catalog(Arc::clone(&gpu_catalog)),
        );
        let llm = crate::llm::LlmClient::with_local_llama(
            crate::http_client(),
            Arc::clone(&local_llama_runtime),
        );
        let translation_service =
            Arc::new(translation::TranslationService::with_local_translation(
                Arc::clone(&glossary),
                Arc::clone(&plamo_runtime),
                Arc::clone(&local_translation_models),
                llm.clone(),
            )?);
        let learning_service = Arc::new(learning::LearningService::with_llm_client(llm.clone()));

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        crate::llm::models_dev::initialize(
            &plan.config_path,
            &plan.config.asr.api_profiles,
            shutdown_rx.clone(),
        );
        let vrcx = vrcx::VrcxIntegration::new(shutdown_rx.clone());
        let vrcx_token = if effective.vrcx.enabled {
            match credentials::blocking(credentials::read_vrcx_token).await {
                Ok(token) => token,
                Err(error) => {
                    tracing::warn!(%error, "VRCX-0 token could not be read");
                    None
                }
            }
        } else {
            None
        };
        vrcx.reconfigure(effective.vrcx.clone(), vrcx_token).await;
        let vrchat_log = crate::vrchat_log::VrchatLog::start(shutdown_rx.clone());
        let room_context = crate::room_context::RoomContextStore::default();
        room_context.sync_log(&vrchat_log.snapshot());
        let translation_dispatcher = translation::TranslationDispatcher::new_with_read_db(
            Arc::clone(&translation_service),
            Arc::clone(&db),
            Arc::clone(&db_read),
            conversation_catalog_tx.clone(),
            subtitle_output.clone(),
            vrcx.clone(),
            room_context.reader(),
            Arc::clone(&config_runtime.config),
        );
        let (external_api_server, external_api_status) =
            start_external_api(&plan, domain_events.clone(), shutdown_rx.clone()).await;
        let oscquery_discovery = osc::oscquery::OscQueryDiscovery::new(shutdown_rx.clone());
        let vrchat_mute_sync = vrchat_mute_sync::VrchatMuteSync::new_with_discovery(
            effective.osc.mute_sync_enabled || effective.unitext.mute_sync_enabled,
            shutdown_rx.clone(),
            oscquery_discovery.clone(),
        );
        let unitext = unitext::UniTextDispatcher::new_with_discovery(
            effective.unitext.clone(),
            effective.vrchat_player_id.clone(),
            subtitle_output.subscribe_presentation_events(),
            shutdown_rx.clone(),
            oscquery_discovery,
        );

        let smart_turn_runtime = smart_turn::SmartTurnRuntime::new(
            plan.vad_model_path
                .with_file_name(smart_turn::MODEL_FILENAME),
        )
        .with_download_sources(Arc::clone(&model_manager.download_sources));
        let (capture_requested_tx, _) = watch::channel(false);
        let capture_runtime = CaptureRuntime {
            live_tx,
            vad_runtime: vad_runtime.clone(),
            vad_preparer: vad_preparer.clone(),
            model_manager: Arc::clone(&model_manager),
            qwen_runtime: Arc::new(
                asr::QwenRuntime::new(qwen_runtime_dir).with_gpu_catalog(gpu_catalog),
            ),
            capture_control: AsyncMutex::new(()),
            capture_requested: AtomicBool::new(false),
            capture_requested_tx,
            network_capture_requested: AtomicBool::new(false),
            vrchat_log,
            room_context: room_context.clone(),
            network_session: Default::default(),
            chatbox_task: AsyncMutex::new(None),
            speaker_pipeline: TranscriptionPipeline::new(
                crate::audio::CaptureSource::Speaker,
                "speaker",
                plan.vad_model_path.clone(),
                vad_runtime.clone(),
                vad_preparer.clone(),
                smart_turn_runtime.clone(),
                shutdown_rx.clone(),
            ),
            microphone_pipeline: TranscriptionPipeline::new(
                crate::audio::CaptureSource::Microphone,
                "microphone",
                plan.vad_model_path,
                vad_runtime.clone(),
                vad_preparer,
                smart_turn_runtime,
                shutdown_rx.clone(),
            ),
            microphone_monitor: MicrophoneMonitor::new(),
        };
        capture_runtime
            .qwen_runtime
            .set_keep_loaded(effective.asr.managed_qwen.keep_loaded);
        let content_services = ContentServices {
            conversation_title_slots: Arc::new(Semaphore::new(1)),
            db,
            db_read,
            db_read_pool,
            db_read_cursor: AtomicUsize::new(0),
            dictionary_lookup_cache: Mutex::new(HashMap::new()),
            conversation_catalog_tx,
            subtitle_output,
            translation_service,
            learning_service,
            translation_dispatcher,
            glossary,
            local_translation_models,
            plamo_runtime,
            local_llama_models,
            text_ai: crate::llm::TextAiService::with_llm_client(llm.clone()),
            local_llama_runtime,
            llm,
            room_context: room_context.reader(),
            chatbox_preferences: RwLock::new(crate::chatbox::ChatboxPreferences::default()),
        };
        let integration_runtime = IntegrationRuntime {
            osc,
            osc_inbound_server: AsyncMutex::new(None),
            osc_inbound_status: Arc::new(RwLock::new(
                crate::osc::OscInboundRuntimeStatus::disabled(),
            )),
            unitext,
            http: crate::anki::client(),
            model_catalogs: ModelCatalogCache::default(),
            bearer_token: format!("Bearer {}", plan.session_token),
            session_token: plan.session_token.clone(),
            domain_events,
            external_api_server: AsyncMutex::new(external_api_server),
            external_api_status: RwLock::new(external_api_status),
            mcp_server: AsyncMutex::new(None),
            mcp_status: RwLock::new(McpRuntimeStatus::disabled()),
            lan_server: AsyncMutex::new(None),
            lan_server_status: RwLock::new(crate::lan_server::LanServerRuntimeStatus::disabled()),
            lan_display_server: AsyncMutex::new(None),
            lan_display_status: RwLock::new(LanDisplayRuntimeStatus::disabled()),
            mcp_reconfigure: OnceLock::new(),
            lan_display_reconfigure: OnceLock::new(),
            shutdown: shutdown_rx.clone(),
            vrchat_mute_sync,
            vrcx,
            automation: Arc::new(crate::automation::AutomationRuntime::default()),
        };
        let state = Arc::new(AppState::new(
            config_runtime,
            capture_runtime,
            content_services,
            integration_runtime,
        ));
        state
            .integrations
            .set_mcp_reconfigure(Arc::new(crate::mcp::reconfigure_handle));
        state
            .integrations
            .set_lan_display_reconfigure(Arc::new(crate::lan_display::reconfigure_handle));
        start_mcp(&state, &effective.mcp, shutdown_rx.clone()).await;
        start_lan_server(&state, &effective.lan_server, shutdown_rx.clone()).await;
        start_lan_display(&state, &effective.lan_display, shutdown_rx.clone()).await;
        start_osc_inbound(&state, &effective.osc, shutdown_rx.clone()).await;

        Ok(Self {
            requested_address: plan.requested_address,
            session_token: plan.session_token,
            shutdown_tx,
            shutdown_rx,
            state,
            model_manager,
            vad_runtime,
            vad_prepare_task,
        })
    }
}

async fn prepare_vad<F>(
    plan: &StartupPlan,
    preparation: F,
) -> (vad::VadRuntimeState, Option<JoinHandle<()>>)
where
    F: std::future::Future<Output = Result<(), String>> + Send + 'static,
{
    if (plan.config.audio.output.mode == "disabled"
        && plan.config.audio.microphone.mode == "disabled")
        || !crate::providers::requires_local_vad(&plan.config.asr.backend)
    {
        return (vad::VadRuntimeState::default(), None);
    }
    let prepare_task = if plan.managed_vad_model && plan.defer_managed_vad {
        Some(tokio::spawn(async move {
            let started = Instant::now();
            match preparation.await {
                Ok(()) => tracing::info!(
                    elapsed_ms = started.elapsed().as_millis(),
                    "Silero VAD model prepared in background"
                ),
                Err(error) => tracing::warn!(
                    %error,
                    elapsed_ms = started.elapsed().as_millis(),
                    "Silero VAD model unavailable; energy fallback remains active"
                ),
            }
        }))
    } else {
        if plan.managed_vad_model
            && let Err(error) = preparation.await
        {
            tracing::warn!(%error, "Silero VAD model unavailable; using energy fallback");
        }
        None
    };
    let runtime = vad::VadRuntimeState::default();
    if !plan.defer_managed_vad {
        let _ = vad::VoiceDetector::load_with_runtime(&plan.vad_model_path, runtime.clone());
    }
    (runtime, prepare_task)
}

async fn start_external_api(
    plan: &StartupPlan,
    domain_events: domain_events::DomainEventHub,
    shutdown: watch::Receiver<bool>,
) -> (
    Option<external_api::ExternalApiServer>,
    external_api::ExternalApiRuntimeStatus,
) {
    let config = crate::config::apply_feature_gates(&plan.config).external_api;
    let result = if config.enabled {
        let token_needed = config.require_token
            || !config
                .host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        let token = if token_needed {
            credentials::blocking(credentials::read_external_api_token)
                .await
                .map_err(|error| format!("Failed to read the External API token: {error}"))
        } else {
            Ok(None)
        };
        match token {
            Ok(token) => external_api::start(&config, domain_events, token, shutdown).await,
            Err(error) => Err(error),
        }
    } else {
        Ok(None)
    };
    match result {
        Ok(Some(server)) => {
            let status = external_api::ExternalApiRuntimeStatus::running(server.address);
            (Some(server), status)
        }
        Ok(None) => (None, external_api::ExternalApiRuntimeStatus::disabled()),
        Err(error) => {
            tracing::error!(%error, "External API listener could not start");
            (None, external_api::ExternalApiRuntimeStatus::failed(error))
        }
    }
}

async fn start_mcp(
    state: &Arc<AppState>,
    config: &crate::config::McpConfig,
    shutdown: watch::Receiver<bool>,
) {
    let result = if config.enabled {
        let token_needed = config.require_token
            || !config
                .host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        let token = if token_needed {
            credentials::blocking(credentials::read_mcp_token)
                .await
                .map_err(|error| format!("Failed to read the MCP token: {error}"))
        } else {
            Ok(None)
        };
        match token {
            Ok(token) => crate::mcp::start(config, Arc::clone(state), token, shutdown).await,
            Err(error) => Err(error),
        }
    } else {
        Ok(None)
    };
    let (server, status) = match result {
        Ok(Some(server)) => {
            let active_tools = crate::mcp::active_tool_count(&crate::config::AppConfig {
                mcp: config.clone(),
                ..Default::default()
            });
            let status = McpRuntimeStatus::running(server.address, active_tools);
            (Some(Box::new(server) as Box<dyn McpServerHandle>), status)
        }
        Ok(None) => (None, McpRuntimeStatus::disabled()),
        Err(error) => {
            tracing::error!(%error, "MCP listener could not start");
            (None, McpRuntimeStatus::failed(error))
        }
    };
    *state.integrations.mcp_server.lock().await = server;
    *state
        .integrations
        .mcp_status
        .write()
        .expect("MCP status lock") = status;
}

async fn start_lan_server(
    state: &Arc<AppState>,
    config: &crate::config::LanServerConfig,
    shutdown: watch::Receiver<bool>,
) {
    let result = if config.enabled {
        let token = credentials::blocking(credentials::read_lan_server_token)
            .await
            .map_err(|error| format!("Failed to read the LAN server token: {error}"));
        match token {
            Ok(token) => {
                crate::lan_server::start(config, state.lan_server_deps(), token, shutdown).await
            }
            Err(error) => Err(error),
        }
    } else {
        Ok(None)
    };
    let (server, status) = match result {
        Ok(Some(server)) => {
            let status = server.status();
            (Some(server), status)
        }
        Ok(None) => (None, crate::lan_server::LanServerRuntimeStatus::disabled()),
        Err(error) => {
            tracing::error!(%error, "LAN inference server could not start");
            (
                None,
                crate::lan_server::LanServerRuntimeStatus::failed(error),
            )
        }
    };
    *state.integrations.lan_server.lock().await = server;
    *state
        .integrations
        .lan_server_status
        .write()
        .expect("LAN server status lock") = status;
}

async fn start_lan_display(
    state: &Arc<AppState>,
    config: &crate::config::LanDisplayConfig,
    shutdown: watch::Receiver<bool>,
) {
    let result = if config.enabled {
        let (secret, env_override) =
            crate::app_ops::settings::resolve_lan_display_secret(config).await;
        crate::lan_display::start(config, Arc::clone(state), secret, env_override, shutdown).await
    } else {
        Ok(None)
    };
    let (server, status) = match result {
        Ok(Some(server)) => {
            let status = server.current_status();
            (
                Some(Box::new(server) as Box<dyn LanDisplayServerHandle>),
                status,
            )
        }
        Ok(None) => (None, LanDisplayRuntimeStatus::disabled()),
        Err(error) => {
            tracing::error!(%error, "LAN display server could not start");
            (None, LanDisplayRuntimeStatus::failed(error))
        }
    };
    *state.integrations.lan_display_server.lock().await = server;
    *state
        .integrations
        .lan_display_status
        .write()
        .expect("LAN display status lock") = status;
}

async fn start_osc_inbound(
    state: &Arc<AppState>,
    config: &crate::config::OscConfig,
    shutdown: watch::Receiver<bool>,
) {
    if !config.inbound.enabled {
        return;
    }
    let callback = crate::app_ops::chatbox::osc_inbound_callback(Arc::clone(state));
    let status = Arc::clone(&state.integrations.osc_inbound_status);
    match osc::OscInboundServer::start(config, callback, Arc::clone(&status), shutdown).await {
        Ok(Some(server)) => {
            *state.integrations.osc_inbound_server.lock().await = Some(server);
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(%error, "OSC inbound listener could not start");
            *status.write().expect("OSC inbound status lock") =
                osc::OscInboundRuntimeStatus::failed(error);
        }
    }
}
