//! Shared runtime state below HTTP and MCP transport adapters.

pub(crate) mod lan_display;
pub(crate) mod mcp;
pub(crate) mod model_cache;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use tokio::sync::{Mutex as AsyncMutex, Semaphore, broadcast, watch};

use crate::config::{
    AppConfig, FeatureConfig, LanDisplayConfig, McpConfig, VisionConfig, VrOcrConfig,
    VrOverlayConfig,
};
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

pub(crate) use lan_display::{
    LanDisplayBoxFuture, LanDisplayReconfigureFn, LanDisplayRuntimeStatus, LanDisplayServerHandle,
};
pub(crate) use mcp::{McpBoxFuture, McpReconfigureFn, McpRuntimeStatus, McpServerHandle};
pub(crate) use model_cache::ModelCatalogCache;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) fn revision_token_for(config: &ConfigRuntime, revision: u64) -> String {
    format!("{}:{revision}", config.config_epoch)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct VrOverlayVisibilityOverride {
    pub headset_enabled: Option<bool>,
    pub wrist_enabled: Option<bool>,
}

impl VrOverlayVisibilityOverride {
    pub fn apply_to(&self, mut config: VrOverlayConfig) -> VrOverlayConfig {
        if let Some(enabled) = self.headset_enabled {
            config.headset.enabled = enabled;
        }
        if let Some(enabled) = self.wrist_enabled {
            config.wrist.enabled = enabled;
        }
        config
    }
}

#[derive(Clone)]
pub struct CommittedConfigSnapshot {
    pub(crate) config: Arc<AppConfig>,
    pub(crate) effective: Arc<AppConfig>,
    pub(crate) revision: u64,
}

impl CommittedConfigSnapshot {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn vision(&self) -> &VisionConfig {
        &self.effective.vision
    }

    pub fn ocr(&self) -> &VrOcrConfig {
        &self.effective.ocr
    }

    pub fn vr_overlay(&self) -> &VrOverlayConfig {
        &self.effective.vr_overlay
    }

    pub fn features(&self) -> &FeatureConfig {
        &self.config.features
    }
}

pub(crate) struct ConfigRuntime {
    pub(crate) features_tx: watch::Sender<FeatureConfig>,
    pub(crate) vr_overlay_override_tx: watch::Sender<VrOverlayVisibilityOverride>,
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
        let initial_effective = crate::config::apply_feature_gates(&initial_snapshot);
        Self {
            features_tx: watch::channel(config.features.clone()).0,
            vr_overlay_override_tx: watch::channel(VrOverlayVisibilityOverride::default()).0,
            committed_tx: watch::channel(CommittedConfigSnapshot {
                config: Arc::new(initial_snapshot),
                effective: Arc::new(initial_effective),
                revision: 0,
            })
            .0,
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

    pub(crate) fn subscribe_vr_overlay_override(
        &self,
    ) -> watch::Receiver<VrOverlayVisibilityOverride> {
        self.vr_overlay_override_tx.subscribe()
    }

    pub(crate) fn effective_vr_overlay_config(&self) -> VrOverlayConfig {
        let persisted = self.committed_tx.borrow().effective.vr_overlay.clone();
        self.vr_overlay_override_tx.borrow().apply_to(persisted)
    }

    pub(crate) fn publish_committed(&self, mut config: AppConfig) -> u64 {
        config.resolve_model_assignments();
        let next_config = Arc::new(config);
        let next_effective = Arc::new(crate::config::apply_feature_gates(&next_config));
        let mut revision = 0;
        self.committed_tx.send_modify(|snapshot| {
            snapshot.revision = snapshot.revision.wrapping_add(1);
            snapshot.config = Arc::clone(&next_config);
            snapshot.effective = Arc::clone(&next_effective);
            revision = snapshot.revision;
        });

        self.features_tx.send_if_modified(|features| {
            if *features == next_config.features {
                return false;
            }
            *features = next_config.features.clone();
            true
        });
        revision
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
    pub(crate) lan_display_server: AsyncMutex<Option<Box<dyn LanDisplayServerHandle>>>,
    pub(crate) lan_display_status: RwLock<LanDisplayRuntimeStatus>,
    pub(crate) mcp_reconfigure: OnceLock<McpReconfigureFn>,
    pub(crate) lan_display_reconfigure: OnceLock<LanDisplayReconfigureFn>,
    pub(crate) shutdown: watch::Receiver<bool>,
    pub(crate) vrchat_mute_sync: crate::vrchat_mute_sync::VrchatMuteSync,
    pub(crate) vrcx: crate::vrcx::VrcxIntegration,
    pub(crate) automation: Arc<crate::automation::AutomationRuntime>,
}

impl IntegrationRuntime {
    pub(crate) fn set_mcp_reconfigure(&self, handler: McpReconfigureFn) {
        let _ = self.mcp_reconfigure.set(handler);
    }

    pub(crate) fn set_lan_display_reconfigure(&self, handler: LanDisplayReconfigureFn) {
        let _ = self.lan_display_reconfigure.set(handler);
    }

    pub(crate) async fn reconfigure_lan_display(
        &self,
        server: &mut Option<Box<dyn LanDisplayServerHandle>>,
        config: &LanDisplayConfig,
        app: Arc<AppState>,
        secret: Option<String>,
        environment_override: bool,
        shutdown: watch::Receiver<bool>,
    ) -> Result<(), String> {
        let handler = self
            .lan_display_reconfigure
            .get()
            .ok_or_else(|| "LAN display reconfiguration handler is not registered".to_string())?;
        handler(server, config, app, secret, environment_override, shutdown).await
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
#[cfg(test)]
mod tests {
    use super::*;

    fn test_config_runtime(config: AppConfig) -> (tempfile::TempDir, ConfigRuntime) {
        let dir = tempfile::tempdir().unwrap();
        let runtime = ConfigRuntime::new(
            dir.path().join("config.json"),
            dir.path().join("models"),
            None,
            config,
        );
        (dir, runtime)
    }

    #[test]
    fn publish_committed_notifies_committed_and_preserves_vr_overlay_override() {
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
        let mut override_rx = runtime.subscribe_vr_overlay_override();

        // Simulate ephemeral automation override on vr_overlay_override_tx.
        let expected_ephemeral = !initial.vr_overlay.headset.enabled;
        runtime
            .vr_overlay_override_tx
            .send_replace(VrOverlayVisibilityOverride {
                headset_enabled: Some(expected_ephemeral),
                wrist_enabled: None,
            });
        let _ = override_rx.borrow_and_update();
        assert_eq!(
            runtime.effective_vr_overlay_config().headset.enabled,
            expected_ephemeral
        );

        // Credential change with no AppConfig diff must still bump committed revision and
        // notify committed_tx, without clobbering vr_overlay_override_tx or notifying features_tx.
        let rev1 = runtime.publish_committed(initial.clone());
        assert_eq!(rev1, 1);
        assert_eq!(runtime.committed_revision(), 1);
        assert_eq!(runtime.committed_snapshot().revision(), 1);
        assert!(committed_rx.has_changed().unwrap());
        assert_eq!(committed_rx.borrow_and_update().revision(), 1);
        assert!(!features_rx.has_changed().unwrap());
        assert!(!override_rx.has_changed().unwrap());
        assert_eq!(
            runtime.vr_overlay_override_tx.borrow().headset_enabled,
            Some(expected_ephemeral)
        );
        assert_eq!(
            runtime.effective_vr_overlay_config().headset.enabled,
            expected_ephemeral
        );

        // Changing persisted vr_overlay settings updates committed_tx without clobbering the
        // active visibility override.
        let mut overlay_update = initial;
        overlay_update.vr_overlay.enabled = !overlay_update.vr_overlay.enabled;
        overlay_update.vr_overlay.wrist.max_entries = 5;
        let rev2 = runtime.publish_committed(overlay_update.clone());
        assert_eq!(rev2, 2);
        assert!(committed_rx.has_changed().unwrap());
        let snapshot = committed_rx.borrow_and_update().clone();
        assert_eq!(
            snapshot.vr_overlay().enabled,
            overlay_update.vr_overlay.enabled
        );
        assert_eq!(snapshot.vr_overlay().wrist.max_entries, 5);
        assert!(!override_rx.has_changed().unwrap());
        let effective = runtime.effective_vr_overlay_config();
        assert_eq!(effective.enabled, overlay_update.vr_overlay.enabled);
        assert_eq!(effective.wrist.max_entries, 5);
        assert_eq!(effective.headset.enabled, expected_ephemeral);

        // Clearing the override restores the persisted headset visibility while keeping newer
        // persisted overlay settings intact.
        runtime
            .vr_overlay_override_tx
            .send_replace(VrOverlayVisibilityOverride::default());
        assert!(override_rx.has_changed().unwrap());
        let restored = runtime.effective_vr_overlay_config();
        assert_eq!(
            restored.headset.enabled,
            overlay_update.vr_overlay.headset.enabled
        );
        assert_eq!(restored.wrist.max_entries, 5);
    }
}
