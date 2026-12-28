//! Shared runtime state below HTTP and MCP transport adapters.

pub(crate) mod mcp;
pub(crate) mod model_cache;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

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
use crate::{asr, vad};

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
    pub(crate) config_changed: watch::Sender<u64>,
    pub(crate) question_microphone: Arc<AtomicBool>,
    pub(crate) local_ocr: Arc<crate::ocr::LocalOcrRuntime>,
    pub(crate) ruby_service: Arc<crate::ruby::RubyService>,
    pub(crate) gpu_catalog: Arc<crate::gpu::GpuCatalog>,
    pub(crate) download_sources: Arc<crate::downloads::DownloadSources>,
    pub(crate) config_path: PathBuf,
    pub(crate) asr_model_dir_override: Option<PathBuf>,
    pub(crate) config: Arc<RwLock<AppConfig>>,
    pub(crate) committed_snapshot: RwLock<CommittedConfigSnapshot>,
    pub(crate) language_session: Arc<RwLock<crate::language_session::ActiveLanguageSession>>,
    pub(crate) prefer_traditional_chinese_asr: Arc<AtomicBool>,
    pub(crate) config_epoch: String,
    pub(crate) config_revision: AtomicU64,
    pub(crate) config_control: AsyncMutex<()>,
}

impl ConfigRuntime {
    pub(crate) fn new(
        config_path: PathBuf,
        model_directory: PathBuf,
        asr_model_dir_override: Option<PathBuf>,
        config: AppConfig,
    ) -> Self {
        let download_sources = Arc::new(crate::downloads::DownloadSources::new(
            config.storage.model_download_source,
        ));
        let ocr_directory = crate::ocr::model_directory(&model_directory);
        let ruby_directory = crate::ruby::model_directory(&model_directory);
        let qwen_runtime_dir = config_path.with_file_name("runtimes").join("qwen");
        let gpu_catalog = Arc::new(crate::gpu::GpuCatalog::new(
            qwen_runtime_dir,
            config.local_inference.gpu_preference.clone(),
        ));
        let ruby_service = crate::ruby::RubyService::new(
            ruby_directory,
            Arc::clone(&download_sources),
            config.ruby.clone(),
        );
        let mut initial_snapshot = config.clone();
        initial_snapshot.resolve_model_assignments();
        Self {
            features_tx: watch::channel(config.features.clone()).0,
            vision_config_tx: watch::channel(crate::config::apply_feature_gates(&config).vision).0,
            ruby_config_tx: watch::channel(config.ruby.clone()).0,
            config_changed: watch::channel(0).0,
            question_microphone: Arc::new(AtomicBool::new(false)),
            local_ocr: Arc::new(
                crate::ocr::LocalOcrRuntime::new(ocr_directory)
                    .with_download_sources(Arc::clone(&download_sources))
                    .with_gpu_catalog(Arc::clone(&gpu_catalog))
                    .with_keep_loaded(config.ocr.keep_loaded),
            ),
            ruby_service,
            gpu_catalog,
            download_sources,
            config_path,
            asr_model_dir_override,
            config: Arc::new(RwLock::new(config)),
            committed_snapshot: RwLock::new(CommittedConfigSnapshot {
                config: Arc::new(initial_snapshot),
                revision: 0,
            }),
            language_session: Arc::new(RwLock::new(
                crate::language_session::ActiveLanguageSession::Global,
            )),
            prefer_traditional_chinese_asr: Arc::new(AtomicBool::new(false)),
            config_epoch: uuid::Uuid::new_v4().to_string(),
            config_revision: AtomicU64::new(0),
            config_control: AsyncMutex::new(()),
        }
    }

    pub(crate) fn committed_snapshot(&self) -> CommittedConfigSnapshot {
        self.committed_snapshot
            .read()
            .expect("committed config snapshot lock")
            .clone()
    }

    pub(crate) fn publish_committed_config(&self, mut config: AppConfig) -> u64 {
        config.resolve_model_assignments();
        let config = Arc::new(config);
        let mut guard = self
            .committed_snapshot
            .write()
            .expect("committed config snapshot lock");
        let revision = self.config_revision.fetch_add(1, Ordering::SeqCst) + 1;
        *guard = CommittedConfigSnapshot { config, revision };
        revision
    }

    pub(crate) fn bump_committed_revision(&self) -> u64 {
        let current = self.config.read().expect("config lock").clone();
        self.publish_committed_config(current)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn refresh_committed_snapshot_for_test(&self) {
        let mut current = self.config.read().expect("config lock").clone();
        current.resolve_model_assignments();
        let mut guard = self
            .committed_snapshot
            .write()
            .expect("committed config snapshot lock");
        guard.config = Arc::new(current);
    }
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

impl CaptureRuntime {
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
    pub(crate) llm: crate::llm::LlmClient,
    pub(crate) text_ai: crate::llm::TextAiService,
    pub(crate) room_context: crate::room_context::RoomContextReader,
    pub(crate) chatbox_preferences: RwLock<crate::chatbox::ChatboxPreferences>,
}

impl ContentServices {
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
    pub(crate) vr_overlay_config_tx: watch::Sender<(VrOverlayConfig, VrOcrConfig)>,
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
    pub(crate) mcp_reconfigure: OnceLock<McpReconfigureFn>,
    pub(crate) shutdown: watch::Receiver<bool>,
    pub(crate) vrchat_mute_sync: crate::vrchat_mute_sync::VrchatMuteSync,
    pub(crate) vrcx: crate::vrcx::VrcxIntegration,
    pub(crate) automation: Arc<crate::automation::AutomationRuntime>,
}

impl IntegrationRuntime {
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

    pub(crate) fn lan_server_deps(&self) -> crate::lan_server::LanServerDeps {
        crate::lan_server::LanServerDeps {
            config_path: self.config.config_path.clone(),
            config: Arc::clone(&self.config.config),
            model_manager: Arc::clone(&self.capture.model_manager),
            qwen_runtime: Arc::clone(&self.capture.qwen_runtime),
            local_translation_models: Arc::clone(&self.content.local_translation_models),
            plamo_runtime: Arc::clone(&self.content.plamo_runtime),
            local_llama_runtime: Arc::clone(&self.content.local_llama_runtime),
            llm: self.content.llm.clone(),
            domain_events: self.integrations.domain_events.clone(),
        }
    }
}
