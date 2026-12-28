//! Shared runtime state and context projections below HTTP and MCP transport adapters.

pub(crate) mod mcp;
pub(crate) mod model_cache;

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};

use tokio::sync::{Mutex as AsyncMutex, Semaphore, broadcast, watch};

use crate::config::{AppConfig, McpConfig, VrOcrConfig, VrOverlayConfig};
use crate::conversation_catalog::CatalogBroadcast;
use crate::db::{Database, db_call};
use crate::microphone_monitor::MicrophoneMonitor;
use crate::models::LiveTranscription;
use crate::osc::OscChatboxDispatcher;
use crate::pipeline::TranscriptionPipeline;
use crate::subtitle_output::SubtitleLifecyclePublisher;
use crate::translation::{TranslationDispatcher, TranslationService};
use crate::unitext::UniTextDispatcher;
use crate::{asr, smart_turn, vad};

pub(crate) use mcp::{McpBoxFuture, McpReconfigureFn, McpRuntimeStatus, McpServerHandle};
pub(crate) use model_cache::ModelCatalogCache;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) fn revision_token_for(config: &ConfigRuntime, revision: u64) -> String {
    format!("{}:{revision}", config.config_epoch)
}

#[derive(Clone)]
pub(crate) struct CommittedConfigSnapshot {
    pub(crate) config: Arc<AppConfig>,
    pub(crate) revision: u64,
}

pub(crate) struct ConfigRuntime {
    pub(crate) features_tx: watch::Sender<crate::config::FeatureConfig>,
    pub(crate) vision_config_tx: watch::Sender<crate::config::VisionConfig>,
    pub(crate) ruby_config_tx: watch::Sender<crate::config::RubyConfig>,
    pub(crate) vr_overlay_config_tx: watch::Sender<(VrOverlayConfig, VrOcrConfig)>,
    committed_tx: watch::Sender<CommittedConfigSnapshot>,
    pub(crate) question_microphone: Arc<AtomicBool>,
    pub(crate) local_ocr: Arc<crate::ocr::LocalOcrRuntime>,
    pub(crate) ruby_service: Arc<crate::ruby::RubyService>,
    pub(crate) gpu_catalog: Arc<crate::gpu::GpuCatalog>,
    pub(crate) download_sources: Arc<crate::downloads::DownloadSources>,
    pub(crate) config_path: PathBuf,
    pub(crate) asr_model_dir_override: Option<PathBuf>,
    pub(crate) config: Arc<RwLock<AppConfig>>,
    pub(crate) language_session: Arc<RwLock<crate::language_session::ActiveLanguageSession>>,
    pub(crate) prefer_traditional_chinese_asr: Arc<AtomicBool>,
    pub(crate) config_epoch: String,
    pub(crate) config_control: AsyncMutex<()>,
}

pub(crate) struct ConfigRuntimeInput {
    pub(crate) config_path: PathBuf,
    pub(crate) model_directory: PathBuf,
    pub(crate) asr_model_dir_override: Option<PathBuf>,
    pub(crate) config: AppConfig,
}

impl ConfigRuntime {
    pub(crate) fn new(input: ConfigRuntimeInput) -> Self {
        let download_sources = Arc::new(crate::downloads::DownloadSources::new(
            input.config.storage.model_download_source,
        ));
        let ocr_directory = crate::ocr::model_directory(&input.model_directory);
        let ruby_directory = crate::ruby::model_directory(&input.model_directory);
        let qwen_runtime_dir = input.config_path.with_file_name("runtimes").join("qwen");
        let gpu_catalog = Arc::new(crate::gpu::GpuCatalog::new(
            qwen_runtime_dir,
            input.config.local_inference.gpu_preference.clone(),
        ));
        let ruby_service = crate::ruby::RubyService::new(
            ruby_directory,
            Arc::clone(&download_sources),
            input.config.ruby.clone(),
        );
        let mut initial_snapshot = input.config.clone();
        initial_snapshot.resolve_model_assignments();
        let initial_effective = crate::config::apply_feature_gates(&initial_snapshot);
        Self {
            features_tx: watch::channel(input.config.features.clone()).0,
            vision_config_tx: watch::channel(initial_effective.vision).0,
            ruby_config_tx: watch::channel(input.config.ruby.clone()).0,
            vr_overlay_config_tx: watch::channel((
                initial_effective.vr_overlay,
                initial_effective.ocr,
            ))
            .0,
            committed_tx: watch::channel(CommittedConfigSnapshot {
                config: Arc::new(initial_snapshot),
                revision: 0,
            })
            .0,
            question_microphone: Arc::new(AtomicBool::new(false)),
            local_ocr: Arc::new(
                crate::ocr::LocalOcrRuntime::new(ocr_directory)
                    .with_download_sources(Arc::clone(&download_sources))
                    .with_gpu_catalog(Arc::clone(&gpu_catalog))
                    .with_keep_loaded(input.config.ocr.keep_loaded),
            ),
            ruby_service,
            gpu_catalog,
            download_sources,
            config_path: input.config_path,
            asr_model_dir_override: input.asr_model_dir_override,
            config: Arc::new(RwLock::new(input.config)),
            language_session: Arc::new(RwLock::new(
                crate::language_session::ActiveLanguageSession::Global,
            )),
            prefer_traditional_chinese_asr: Arc::new(AtomicBool::new(false)),
            config_epoch: uuid::Uuid::new_v4().to_string(),
            config_control: AsyncMutex::new(()),
        }
    }

    pub(crate) fn committed_snapshot(&self) -> CommittedConfigSnapshot {
        self.committed_tx.borrow().clone()
    }

    pub(crate) fn committed_revision(&self) -> u64 {
        self.committed_tx.borrow().revision
    }

    pub(crate) fn subscribe_committed(&self) -> watch::Receiver<CommittedConfigSnapshot> {
        self.committed_tx.subscribe()
    }

    pub(crate) fn publish_committed(
        &self,
        mut config: AppConfig,
        changed_profile_id: Option<&str>,
    ) -> u64 {
        config.resolve_model_assignments();
        let next_config = Arc::new(config);
        let mut previous_config: Option<Arc<AppConfig>> = None;
        let mut revision = 0;
        self.committed_tx.send_modify(|snapshot| {
            previous_config = Some(Arc::clone(&snapshot.config));
            snapshot.revision = snapshot.revision.wrapping_add(1);
            snapshot.config = Arc::clone(&next_config);
            revision = snapshot.revision;
        });
        let previous_config = previous_config.expect("committed snapshot update");
        let prev_effective = crate::config::apply_feature_gates(&previous_config);
        let next_effective = crate::config::apply_feature_gates(&next_config);

        let vision_changed =
            vision_config_changed(&prev_effective, &next_effective, changed_profile_id);
        let vr_overlay_changed = vr_overlay_config_changed(&prev_effective, &next_effective);

        self.features_tx.send_if_modified(|features| {
            if *features == next_config.features {
                return false;
            }
            *features = next_config.features.clone();
            true
        });
        if vision_changed {
            self.vision_config_tx.send_replace(next_effective.vision);
        }
        self.ruby_config_tx.send_if_modified(|ruby| {
            if *ruby == next_config.ruby {
                return false;
            }
            *ruby = next_config.ruby.clone();
            true
        });
        if vr_overlay_changed {
            self.vr_overlay_config_tx
                .send_replace((next_effective.vr_overlay, next_effective.ocr));
        }
        revision
    }
}

fn vision_config_changed(
    prev_effective: &AppConfig,
    next_effective: &AppConfig,
    changed_profile_id: Option<&str>,
) -> bool {
    changed_profile_id.is_some_and(|id| next_effective.vision.profile_id.as_deref() == Some(id))
        || next_effective.vision != prev_effective.vision
        || next_effective.features != prev_effective.features
        || prev_effective.vision.profile_id.as_ref().is_some_and(|id| {
            prev_effective
                .asr
                .api_profiles
                .iter()
                .find(|profile| &profile.id == id)
                != next_effective
                    .asr
                    .api_profiles
                    .iter()
                    .find(|profile| &profile.id == id)
        })
}

fn vr_overlay_config_changed(prev_effective: &AppConfig, next_effective: &AppConfig) -> bool {
    next_effective.vr_overlay != prev_effective.vr_overlay
        || !next_effective
            .ocr
            .same_runtime_settings(&prev_effective.ocr)
}

pub(crate) struct CaptureRuntime {
    pub(crate) live_tx: broadcast::Sender<LiveTranscription>,
    pub(crate) vad_runtime: vad::VadRuntimeState,
    pub(crate) vad_preparer: vad::VadPreparer,
    pub(crate) model_manager: Arc<asr::ModelManager>,
    pub(crate) qwen_runtime: Arc<asr::QwenRuntime>,
    pub(crate) capture_control: AsyncMutex<()>,
    pub(crate) capture_requested: AtomicBool,
    pub(crate) capture_requested_tx: watch::Sender<bool>,
    pub(crate) network_capture_requested: AtomicBool,
    /// Standalone VRChat log watcher; consumers read `snapshot()` here.
    pub(crate) vrchat_log: crate::vrchat_log::VrchatLog,
    pub(crate) room_context: crate::room_context::RoomContextStore,
    pub(crate) network_session: crate::player_audio::session::VrchatNetworkSession,
    pub(crate) chatbox_task: AsyncMutex<Option<tokio::task::JoinHandle<()>>>,
    pub(crate) speaker_pipeline: TranscriptionPipeline,
    pub(crate) microphone_pipeline: TranscriptionPipeline,
    pub(crate) microphone_monitor: MicrophoneMonitor,
}

pub(crate) struct CaptureRuntimeInput {
    pub(crate) qwen_runtime_dir: PathBuf,
    pub(crate) gpu_catalog: Arc<crate::gpu::GpuCatalog>,
    pub(crate) live_tx: broadcast::Sender<LiveTranscription>,
    pub(crate) vad_runtime: vad::VadRuntimeState,
    pub(crate) vad_preparer: vad::VadPreparer,
    pub(crate) model_manager: Arc<asr::ModelManager>,
    pub(crate) vad_model_path: PathBuf,
    pub(crate) shutdown: watch::Receiver<bool>,
    pub(crate) vrchat_log: crate::vrchat_log::VrchatLog,
    pub(crate) room_context: crate::room_context::RoomContextStore,
}

impl CaptureRuntime {
    pub(crate) fn new(input: CaptureRuntimeInput) -> Self {
        let smart_turn_runtime = smart_turn::SmartTurnRuntime::new(
            input
                .vad_model_path
                .with_file_name(smart_turn::MODEL_FILENAME),
        )
        .with_download_sources(Arc::clone(&input.model_manager.download_sources));

        let (capture_requested_tx, _) = watch::channel(false);

        Self {
            live_tx: input.live_tx,
            vad_runtime: input.vad_runtime.clone(),
            vad_preparer: input.vad_preparer.clone(),
            model_manager: input.model_manager,
            qwen_runtime: Arc::new(
                asr::QwenRuntime::new(input.qwen_runtime_dir).with_gpu_catalog(input.gpu_catalog),
            ),
            capture_control: AsyncMutex::new(()),
            capture_requested: AtomicBool::new(false),
            capture_requested_tx,
            network_capture_requested: AtomicBool::new(false),
            vrchat_log: input.vrchat_log,
            room_context: input.room_context,
            network_session: Default::default(),
            chatbox_task: AsyncMutex::new(None),
            speaker_pipeline: TranscriptionPipeline::new(
                crate::audio::CaptureSource::Speaker,
                "speaker",
                input.vad_model_path.clone(),
                input.vad_runtime.clone(),
                input.vad_preparer.clone(),
                smart_turn_runtime.clone(),
                input.shutdown.clone(),
            ),
            microphone_pipeline: TranscriptionPipeline::new(
                crate::audio::CaptureSource::Microphone,
                "microphone",
                input.vad_model_path,
                input.vad_runtime,
                input.vad_preparer,
                smart_turn_runtime,
                input.shutdown,
            ),
            microphone_monitor: MicrophoneMonitor::new(),
        }
    }

    pub(crate) fn set_capture_requested(&self, requested: bool) {
        self.capture_requested.store(requested, Ordering::SeqCst);
        let _ = self.capture_requested_tx.send(requested);
    }

    pub(crate) fn set_network_capture_requested(&self, requested: bool) {
        self.network_capture_requested
            .store(requested, Ordering::SeqCst);
    }

    pub(crate) fn subscribe_capture_requested(&self) -> watch::Receiver<bool> {
        self.capture_requested_tx.subscribe()
    }
}

pub(crate) struct ContentServices {
    pub(crate) conversation_title_slots: Arc<Semaphore>,
    pub(crate) db: Arc<Mutex<Database>>,
    pub(crate) db_read: Arc<Mutex<Database>>,
    pub(crate) db_read_pool: Vec<Arc<Mutex<Database>>>,
    pub(crate) db_read_cursor: std::sync::atomic::AtomicUsize,
    pub(crate) dictionary_lookup_cache:
        Mutex<std::collections::HashMap<(String, u32), Vec<crate::models::DictionaryEntry>>>,
    pub(crate) conversation_catalog_tx: broadcast::Sender<CatalogBroadcast>,
    pub(crate) subtitle_output: SubtitleLifecyclePublisher,
    pub(crate) translation_service: Arc<TranslationService>,
    pub(crate) learning_service: Arc<crate::learning::LearningService>,
    pub(crate) translation_dispatcher: TranslationDispatcher,
    pub(crate) glossary: Arc<crate::glossary::GlossaryStore>,
    pub(crate) local_translation_models: Arc<crate::translation::LocalTranslationModels>,
    pub(crate) plamo_runtime: Arc<crate::translation::PlamoRuntime>,
    pub(crate) local_llama_models: Arc<crate::llm::local_models::CustomLocalModels>,
    pub(crate) local_llama_runtime: Arc<crate::llm::local_runtime::LocalLlamaRuntime>,
    pub(crate) text_ai: crate::llm::TextAiService,
    pub(crate) room_context: crate::room_context::RoomContextReader,
    pub(crate) chatbox_preferences: RwLock<crate::chatbox::ChatboxPreferences>,
}

pub(crate) struct ContentServicesInput {
    pub(crate) db: Arc<Mutex<Database>>,
    pub(crate) db_read: Arc<Mutex<Database>>,
    pub(crate) db_read_pool: Vec<Arc<Mutex<Database>>>,
    pub(crate) conversation_catalog_tx: broadcast::Sender<CatalogBroadcast>,
    pub(crate) subtitle_output: SubtitleLifecyclePublisher,
    pub(crate) translation_service: Arc<TranslationService>,
    pub(crate) learning_service: Arc<crate::learning::LearningService>,
    pub(crate) translation_dispatcher: TranslationDispatcher,
    pub(crate) glossary: Arc<crate::glossary::GlossaryStore>,
    pub(crate) local_translation_models: Arc<crate::translation::LocalTranslationModels>,
    pub(crate) plamo_runtime: Arc<crate::translation::PlamoRuntime>,
    pub(crate) local_llama_models: Arc<crate::llm::local_models::CustomLocalModels>,
    pub(crate) local_llama_runtime: Arc<crate::llm::local_runtime::LocalLlamaRuntime>,
    pub(crate) room_context: crate::room_context::RoomContextReader,
}

impl ContentServices {
    pub(crate) fn new(input: ContentServicesInput) -> Self {
        let db_read_pool = if input.db_read_pool.is_empty() {
            vec![Arc::clone(&input.db_read)]
        } else {
            input.db_read_pool
        };
        Self {
            conversation_title_slots: Arc::new(Semaphore::new(1)),
            db: input.db,
            db_read: input.db_read,
            db_read_pool,
            db_read_cursor: std::sync::atomic::AtomicUsize::new(0),
            dictionary_lookup_cache: Mutex::new(std::collections::HashMap::new()),
            conversation_catalog_tx: input.conversation_catalog_tx,
            subtitle_output: input.subtitle_output,
            translation_service: input.translation_service,
            learning_service: input.learning_service,
            translation_dispatcher: input.translation_dispatcher,
            glossary: input.glossary,
            local_translation_models: input.local_translation_models,
            plamo_runtime: input.plamo_runtime,
            local_llama_models: input.local_llama_models,
            text_ai: crate::llm::TextAiService::with_local_llama(
                crate::http_client(),
                Arc::clone(&input.local_llama_runtime),
            ),
            local_llama_runtime: input.local_llama_runtime,
            room_context: input.room_context,
            chatbox_preferences: RwLock::new(crate::chatbox::ChatboxPreferences::default()),
        }
    }

    pub(crate) fn next_read_db(&self) -> Arc<Mutex<Database>> {
        let index = self.db_read_cursor.fetch_add(1, Ordering::Relaxed) % self.db_read_pool.len();
        Arc::clone(&self.db_read_pool[index])
    }

    pub(crate) async fn db_read_call<T, F>(&self, operation: F) -> crate::error::AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Database) -> crate::error::AppResult<T> + Send + 'static,
    {
        db_call(self.next_read_db(), operation).await
    }
}

pub(crate) struct IntegrationRuntime {
    pub(crate) osc: OscChatboxDispatcher,
    pub(crate) osc_inbound_server: AsyncMutex<Option<crate::osc::OscInboundServer>>,
    pub(crate) osc_inbound_status: Arc<RwLock<crate::osc::OscInboundRuntimeStatus>>,
    pub(crate) unitext: UniTextDispatcher,
    pub(crate) http: reqwest::Client,
    pub(crate) model_catalogs: ModelCatalogCache,
    pub(crate) session_token: String,
    pub(crate) bearer_token: String,
    pub(crate) domain_events: crate::domain_events::DomainEventHub,
    pub(crate) external_api_server: AsyncMutex<Option<crate::external_api::ExternalApiServer>>,
    pub(crate) external_api_status: RwLock<crate::external_api::ExternalApiRuntimeStatus>,
    pub(crate) mcp_server: AsyncMutex<Option<Box<dyn McpServerHandle>>>,
    pub(crate) mcp_status: RwLock<McpRuntimeStatus>,
    pub(crate) lan_server: AsyncMutex<Option<crate::lan_server::LanInferenceServer>>,
    pub(crate) lan_server_status: RwLock<crate::lan_server::LanServerRuntimeStatus>,
    mcp_reconfigure: OnceLock<McpReconfigureFn>,
    app_state: OnceLock<Weak<AppState>>,
    pub(crate) shutdown: watch::Receiver<bool>,
    pub(crate) vrchat_mute_sync: crate::vrchat_mute_sync::VrchatMuteSync,
    pub(crate) vrcx: crate::vrcx::VrcxIntegration,
    pub(crate) automation: Arc<crate::automation::AutomationRuntime>,
}

pub(crate) struct IntegrationRuntimeInput {
    pub(crate) osc: OscChatboxDispatcher,
    pub(crate) unitext: UniTextDispatcher,
    pub(crate) session_token: String,
    pub(crate) domain_events: crate::domain_events::DomainEventHub,
    pub(crate) external_api_server: Option<crate::external_api::ExternalApiServer>,
    pub(crate) external_api_status: crate::external_api::ExternalApiRuntimeStatus,
    pub(crate) shutdown: watch::Receiver<bool>,
    pub(crate) vrchat_mute_sync: crate::vrchat_mute_sync::VrchatMuteSync,
    pub(crate) vrcx: crate::vrcx::VrcxIntegration,
}

impl IntegrationRuntime {
    pub(crate) fn new(input: IntegrationRuntimeInput) -> Self {
        Self {
            osc: input.osc,
            osc_inbound_server: AsyncMutex::new(None),
            osc_inbound_status: Arc::new(RwLock::new(
                crate::osc::OscInboundRuntimeStatus::disabled(),
            )),
            unitext: input.unitext,
            http: crate::anki::client(),
            model_catalogs: ModelCatalogCache::default(),
            bearer_token: format!("Bearer {}", input.session_token),
            session_token: input.session_token,
            domain_events: input.domain_events,
            external_api_server: AsyncMutex::new(input.external_api_server),
            external_api_status: RwLock::new(input.external_api_status),
            mcp_server: AsyncMutex::new(None),
            mcp_status: RwLock::new(McpRuntimeStatus::disabled()),
            lan_server: AsyncMutex::new(None),
            lan_server_status: RwLock::new(crate::lan_server::LanServerRuntimeStatus::disabled()),
            mcp_reconfigure: OnceLock::new(),
            app_state: OnceLock::new(),
            shutdown: input.shutdown,
            vrchat_mute_sync: input.vrchat_mute_sync,
            vrcx: input.vrcx,
            automation: Arc::new(crate::automation::AutomationRuntime::default()),
        }
    }

    pub(crate) fn set_app_state(&self, state: &Arc<AppState>) {
        let _ = self.app_state.set(Arc::downgrade(state));
    }

    pub(crate) fn app_state(&self) -> Option<Arc<AppState>> {
        self.app_state.get().and_then(Weak::upgrade)
    }

    pub(crate) fn set_mcp_reconfigure(&self, handler: McpReconfigureFn) {
        let _ = self.mcp_reconfigure.set(handler);
    }

    pub(crate) async fn reconfigure_mcp(
        &self,
        server: &mut Option<Box<dyn McpServerHandle>>,
        config: &McpConfig,
        app: Arc<AppState>,
        token: Option<String>,
        shutdown: watch::Receiver<bool>,
    ) -> Result<(), String> {
        let handler = self
            .mcp_reconfigure
            .get()
            .ok_or_else(|| "MCP reconfiguration handler is not registered".to_string())?;
        handler(server, config, app, token, shutdown).await
    }
}

pub(crate) struct AppState {
    pub(crate) config: Arc<ConfigRuntime>,
    pub(crate) capture: Arc<CaptureRuntime>,
    pub(crate) content: Arc<ContentServices>,
    pub(crate) integrations: Arc<IntegrationRuntime>,
}

impl AppState {
    pub(crate) fn new(
        config: ConfigRuntime,
        capture: CaptureRuntime,
        content: ContentServices,
        integrations: IntegrationRuntime,
    ) -> Self {
        Self {
            config: Arc::new(config),
            capture: Arc::new(capture),
            content: Arc::new(content),
            integrations: Arc::new(integrations),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ContentState(pub(crate) Arc<ContentServices>);

impl Deref for ContentState {
    type Target = ContentServices;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone)]
pub(crate) struct IntegrationState(pub(crate) Arc<IntegrationRuntime>);

impl Deref for IntegrationState {
    type Target = IntegrationRuntime;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone)]
pub(crate) struct CaptureContext {
    pub(crate) config: Arc<ConfigRuntime>,
    pub(crate) capture: Arc<CaptureRuntime>,
    pub(crate) content: Arc<ContentServices>,
    pub(crate) integrations: Arc<IntegrationRuntime>,
}

impl CaptureContext {
    pub(crate) fn from_app(state: &AppState) -> Self {
        Self {
            config: Arc::clone(&state.config),
            capture: Arc::clone(&state.capture),
            content: Arc::clone(&state.content),
            integrations: Arc::clone(&state.integrations),
        }
    }
}

impl AppState {
    pub(crate) fn lan_server_deps(&self) -> crate::lan_server::LanServerDeps {
        crate::lan_server::LanServerDeps {
            config_path: self.config.config_path.clone(),
            config: Arc::clone(&self.config.config),
            model_manager: Arc::clone(&self.capture.model_manager),
            qwen_runtime: Arc::clone(&self.capture.qwen_runtime),
            local_translation_models: Arc::clone(&self.content.local_translation_models),
            plamo_runtime: Arc::clone(&self.content.plamo_runtime),
            local_llama_runtime: Arc::clone(&self.content.local_llama_runtime),
            domain_events: self.integrations.domain_events.clone(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct SettingsContext(pub(crate) CaptureContext);

impl SettingsContext {
    pub(crate) fn from_app(state: &AppState) -> Self {
        Self(CaptureContext::from_app(state))
    }
}

impl Deref for SettingsContext {
    type Target = CaptureContext;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone)]
pub(crate) struct ServiceContext {
    pub(crate) config: Arc<ConfigRuntime>,
    pub(crate) content: Arc<ContentServices>,
    pub(crate) integrations: Arc<IntegrationRuntime>,
}

impl ServiceContext {
    pub(crate) fn from_app(state: &AppState) -> Self {
        Self {
            config: Arc::clone(&state.config),
            content: Arc::clone(&state.content),
            integrations: Arc::clone(&state.integrations),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ModelContext {
    pub(crate) capture: Arc<CaptureRuntime>,
}

#[derive(Clone)]
pub(crate) struct OutputContext {
    pub(crate) content: Arc<ContentServices>,
    pub(crate) integrations: Arc<IntegrationRuntime>,
}

#[derive(Clone)]
pub(crate) struct RealtimeContext {
    pub(crate) config: Arc<ConfigRuntime>,
    pub(crate) capture: Arc<CaptureRuntime>,
    pub(crate) content: Arc<ContentServices>,
    pub(crate) integrations: Arc<IntegrationRuntime>,
}

#[derive(Clone)]
pub(crate) struct HealthContext {
    pub(crate) config: Arc<ConfigRuntime>,
    pub(crate) capture: Arc<CaptureRuntime>,
    pub(crate) integrations: Arc<IntegrationRuntime>,
}

impl HealthContext {
    pub(crate) fn from_app(state: &AppState) -> Self {
        Self {
            config: Arc::clone(&state.config),
            capture: Arc::clone(&state.capture),
            integrations: Arc::clone(&state.integrations),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config_runtime(config: AppConfig) -> (tempfile::TempDir, ConfigRuntime) {
        let dir = tempfile::tempdir().unwrap();
        let runtime = ConfigRuntime::new(ConfigRuntimeInput {
            config_path: dir.path().join("config.json"),
            model_directory: dir.path().join("models"),
            asr_model_dir_override: None,
            config,
        });
        (dir, runtime)
    }

    #[test]
    fn selected_profile_metadata_changes_notify_vision() {
        let mut current = AppConfig::default();
        current.vision.profile_id = Some("images".into());
        current.asr.api_profiles.push(crate::config::ApiProfile {
            id: "images".into(),
            name: "Images".into(),
            ..Default::default()
        });
        let mut candidate = current.clone();
        candidate.asr.api_profiles[0].name = "Renamed images".into();
        assert_eq!(candidate.vision, current.vision);
        assert!(vision_config_changed(&current, &candidate, None));

        candidate = current.clone();
        candidate.asr.api_profiles.clear();
        assert!(vision_config_changed(&current, &candidate, None));

        candidate = current.clone();
        candidate.asr.api_profiles.push(crate::config::ApiProfile {
            id: "unrelated".into(),
            name: "Other service".into(),
            ..Default::default()
        });
        assert!(!vision_config_changed(&current, &candidate, None));
    }

    #[test]
    fn publish_committed_fans_out_slices_and_preserves_ephemeral_overlay_override() {
        let mut initial = AppConfig::default();
        initial.vision.use_default_model = false;
        initial.vision.profile_id = Some("vision-prof".into());
        initial.asr.api_profiles.push(crate::config::ApiProfile {
            id: "vision-prof".into(),
            name: "Vision".into(),
            ..Default::default()
        });
        let (_dir, runtime) = test_config_runtime(initial.clone());

        let mut committed_rx = runtime.subscribe_committed();
        let features_rx = runtime.features_tx.subscribe();
        let mut vision_rx = runtime.vision_config_tx.subscribe();
        let mut overlay_rx = runtime.vr_overlay_config_tx.subscribe();

        // Simulate ephemeral automation override on vr_overlay_config_tx.
        let (mut ephemeral_overlay, ocr_cfg) = runtime.vr_overlay_config_tx.borrow().clone();
        ephemeral_overlay.headset.enabled = !ephemeral_overlay.headset.enabled;
        let expected_ephemeral = ephemeral_overlay.headset.enabled;
        runtime
            .vr_overlay_config_tx
            .send_replace((ephemeral_overlay, ocr_cfg));
        let _ = overlay_rx.borrow_and_update();

        // Credential change for matching vision profile with no AppConfig diff must bump revision
        // and notify vision_config_tx, without clobbering vr_overlay_config_tx or notifying features_tx.
        let rev1 = runtime.publish_committed(initial.clone(), Some("vision-prof"));
        assert_eq!(rev1, 1);
        assert_eq!(runtime.committed_revision(), 1);
        assert_eq!(runtime.committed_snapshot().revision, 1);
        assert!(committed_rx.has_changed().unwrap());
        assert_eq!(committed_rx.borrow_and_update().revision, 1);
        assert!(vision_rx.has_changed().unwrap());
        let _ = vision_rx.borrow_and_update();
        assert!(!features_rx.has_changed().unwrap());
        assert!(!overlay_rx.has_changed().unwrap());
        assert_eq!(
            runtime.vr_overlay_config_tx.borrow().0.headset.enabled,
            expected_ephemeral
        );

        // Changing ocr.keep_loaded only does not change overlay runtime settings.
        let mut keep_loaded = initial.clone();
        keep_loaded.ocr.keep_loaded = !keep_loaded.ocr.keep_loaded;
        let rev2 = runtime.publish_committed(keep_loaded.clone(), None);
        assert_eq!(rev2, 2);
        assert!(!overlay_rx.has_changed().unwrap());
        assert!(!vision_rx.has_changed().unwrap());

        // Changing vr_overlay settings updates vr_overlay_config_tx.
        let mut overlay_update = keep_loaded;
        overlay_update.vr_overlay.enabled = !overlay_update.vr_overlay.enabled;
        let rev3 = runtime.publish_committed(overlay_update, None);
        assert_eq!(rev3, 3);
        assert!(overlay_rx.has_changed().unwrap());
    }
}
