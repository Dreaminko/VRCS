//! VRCS Rust Core, runnable either as a standalone binary or embedded in the Tauri host process.

mod anki;
mod app_ops;
mod asr;
mod audio;
mod automation;
mod chatbox;
mod command_ai;
mod config;
mod conversation_catalog;
mod conversation_titles;
mod credentials;
mod db;
mod domain_events;
pub mod downloads;
mod error;
mod external_api;
mod glossary;
pub(crate) mod gpu;
mod lan_display;
pub(crate) mod lan_server;
mod language_detect;
mod language_session;
mod language_tags;
mod learning;
mod llm;
mod mcp;
mod microphone_monitor;
mod models;
pub mod ocr;
mod ort_runtime;
mod osc;
mod pipeline;
pub mod platform_capabilities;
mod player_audio;
#[cfg(target_os = "linux")]
mod procfs;
mod providers;
mod proxy;
mod room_context;
pub mod ruby;
mod runtime;
mod server;
mod smart_turn;
mod startup;
mod subtitle_output;
mod translation;
mod unitext;
mod vad;
pub mod vision;
mod vrchat_chatbox;
mod vrchat_log;
mod vrchat_mute_sync;
mod vrchat_process;
mod vrcx;
mod work_priority;
mod yomitan;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::runtime::AppState;
use crate::startup::{RuntimeAssembly, RuntimeTasks, StartupPlan};

pub use crate::config::{
    DEFAULT_WRIST_MENU_ITEMS, FeatureConfig, FeatureKey, JaRubyLanguageConfig, JaRubyScript,
    MAX_WRIST_MENU_ITEMS, OcrVisionModelConfig, RubyAnkiExportMode, RubyConfig,
    RubyLanguagesConfig, RubySurfacesConfig, VisionConfig, VisionDisplayMode, VrOcrConfig,
    VrOcrDisplayMode, VrOcrWristConfig, VrOverlayConfig, VrOverlayHeadsetConfig,
    VrOverlayWristConfig, VrOverlayWristMenuConfig, WristMenuItemId,
};
pub use crate::language_detect::{
    attach_detected_language_json, detect_language, has_explicit_language,
};
pub use crate::models::{
    LiveTranslation, LiveTranslationPreview, SpeakerIdentity, Subtitle, SubtitleTranslation,
    TranslationSourceGroup,
};
pub use crate::ruby::{RubyAnnotation, RubyRun, RubyService};
pub use crate::subtitle_output::{PresentationEvent, PresentationEventReceiver};
pub use crate::translation::same_translation_language;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn run_network_helper(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    player_audio::run_network_helper(args)
}

pub fn run_mcp_stdio(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    mcp::stdio::run(args)
}

pub struct CoreOptions {
    pub config_path: PathBuf,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub session_token: Option<String>,
    pub vad_model_path: Option<PathBuf>,
    pub asr_model_dir: Option<PathBuf>,
}

impl CoreOptions {
    pub fn from_env() -> Self {
        Self {
            config_path: std::env::var("VRCS_CONFIG")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("config.json")),
            host: std::env::var("VRCS_HOST").ok(),
            port: std::env::var("VRCS_PORT")
                .ok()
                .and_then(|value| value.parse().ok()),
            session_token: std::env::var("VRCS_SESSION_TOKEN").ok(),
            vad_model_path: std::env::var("VRCS_SILERO_MODEL").ok().map(PathBuf::from),
            asr_model_dir: std::env::var("VRCS_ASR_MODEL_DIR").ok().map(PathBuf::from),
        }
    }
}

pub struct CoreHandle {
    address: SocketAddr,
    session_token: String,
    shutdown: watch::Sender<bool>,
    runtime_tasks: RuntimeTasks,
    state: Arc<AppState>,
    model_manager: Arc<asr::ModelManager>,
    vad_runtime: vad::VadRuntimeState,
    vad_prepare_task: Option<JoinHandle<()>>,
}

impl CoreHandle {
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn session_token(&self) -> &str {
        &self.session_token
    }

    pub fn subscribe_features(&self) -> watch::Receiver<FeatureConfig> {
        self.state.config.features_tx.subscribe()
    }

    pub fn feature_enabled(&self, feature: FeatureKey) -> bool {
        feature.enabled(
            &self
                .state
                .config
                .config
                .read()
                .expect("config lock")
                .features,
        )
    }

    #[cfg(test)]
    pub fn external_api_address(&self) -> Option<SocketAddr> {
        self.state
            .integrations
            .external_api_status
            .read()
            .expect("External API status lock")
            .address
            .as_deref()
            .and_then(|address| address.parse().ok())
    }

    #[cfg(test)]
    pub fn mcp_address(&self) -> Option<SocketAddr> {
        self.state
            .integrations
            .mcp_status
            .read()
            .expect("MCP status lock")
            .address
            .as_deref()
            .and_then(|address| address.parse().ok())
    }

    pub fn subscribe_presentation_events(&self) -> PresentationEventReceiver {
        self.state
            .content
            .subtitle_output
            .subscribe_presentation_events()
    }

    pub fn subscribe_vr_overlay_config(&self) -> watch::Receiver<(VrOverlayConfig, VrOcrConfig)> {
        self.state.config.vr_overlay_config_tx.subscribe()
    }

    pub fn vr_ocr_service(&self) -> ocr::VrOcrService {
        ocr::VrOcrService::with_llm_client(
            self.state.config.config.clone(),
            self.state.content.translation_service.clone(),
            self.state.config.local_ocr.clone(),
            self.state.content.llm.clone(),
        )
        .with_config_changed(self.state.config.subscribe_committed())
    }

    /// Common effective settings; query `configuration_for` for mode availability.
    pub fn subscribe_vision_config(&self) -> watch::Receiver<VisionConfig> {
        self.state.config.vision_config_tx.subscribe()
    }

    pub fn ruby_service(&self) -> Arc<ruby::RubyService> {
        Arc::clone(&self.state.config.ruby_service)
    }

    pub fn subscribe_ruby_config(&self) -> watch::Receiver<RubyConfig> {
        self.state.config.ruby_config_tx.subscribe()
    }

    pub fn vision_service(&self) -> vision::VisionService {
        vision::VisionService::new(
            vision::VisionDeps {
                config: Arc::clone(&self.state.config.config),
                question_microphone: Arc::clone(&self.state.config.question_microphone),
                qwen_runtime: Arc::clone(&self.state.capture.qwen_runtime),
                model_manager: Arc::clone(&self.state.capture.model_manager),
                shutdown: self.state.integrations.shutdown.clone(),
            },
            self.state.content.llm.clone(),
        )
    }

    pub fn vad_backend(&self) -> &'static str {
        self.vad_runtime.backend()
    }

    pub fn vad_model_version(&self) -> Option<&'static str> {
        self.vad_runtime.model_version()
    }

    pub fn download_sources(&self) -> Arc<downloads::DownloadSources> {
        Arc::clone(&self.state.config.download_sources)
    }

    pub fn stop(&mut self) {
        if let Some(task) = self.vad_prepare_task.take() {
            task.abort();
        }
        self.model_manager.cancel_all();
        let _ = self.shutdown.send(true);
    }

    pub async fn wait(mut self) -> Result<(), String> {
        if let Some(task) = self.vad_prepare_task.take() {
            task.abort();
            let _ = task.await;
        }
        let result = self.runtime_tasks.wait_server().await;
        let _ = self.shutdown.send(true);
        self.runtime_tasks.stop_auxiliaries().await;
        if let Some(server) = self
            .state
            .integrations
            .external_api_server
            .lock()
            .await
            .take()
        {
            server.stop().await;
        }
        if let Some(server) = self.state.integrations.mcp_server.lock().await.take() {
            server.stop().await;
        }
        if let Some(server) = self.state.integrations.lan_server.lock().await.take() {
            server.stop().await;
        }
        if let Some(server) = self
            .state
            .integrations
            .lan_display_server
            .lock()
            .await
            .take()
        {
            server.stop().await;
        }
        if let Some(server) = self
            .state
            .integrations
            .osc_inbound_server
            .lock()
            .await
            .take()
        {
            server.stop().await;
        }
        let _control = self.state.capture.capture_control.lock().await;
        self.state.capture.network_session.stop().await;
        if let Some(task) = self.state.capture.chatbox_task.lock().await.take() {
            task.abort();
            let _ = task.await;
        }
        self.state.capture.speaker_pipeline.stop().await;
        self.state.capture.microphone_pipeline.stop().await;
        self.state.capture.microphone_monitor.stop().await;
        self.state.content.local_translation_models.cancel().await;
        self.state.config.ruby_service.cancel_download().await;
        let plamo_stop = self.state.content.plamo_runtime.stop().await;
        let local_llama_stop = self.state.content.local_llama_runtime.stop().await;
        let qwen_stop = self.state.capture.qwen_runtime.force_stop().await;
        self.model_manager.cancel_all_and_wait().await;
        plamo_stop?;
        local_llama_stop?;
        qwen_stop?;
        result
    }

    pub async fn shutdown(mut self) -> Result<(), String> {
        self.stop();
        self.wait().await
    }
}

pub struct LoggingGuard {
    _guard: Option<tracing_appender::non_blocking::WorkerGuard>,
}

#[cfg(target_os = "linux")]
pub fn linux_log_directory() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .expect("Linux requires HOME or an absolute XDG_STATE_HOME for persistent logs");
    state.join("vrcs/logs")
}

#[cfg(target_os = "macos")]
pub fn macos_log_directory() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| home.join("Library/Logs/VRCS"))
        .unwrap_or_else(|| std::env::temp_dir().join("VRCS/logs"))
}

pub fn init_tracing(log_dir: Option<&Path>) -> Result<LoggingGuard, String> {
    use tracing_subscriber::fmt::writer::MakeWriterExt;

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "vrcs_core=info,vrcs_desktop_lib=info,tower_http=info".into());
    if let Some(log_dir) = log_dir {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(log_dir)
                .map_err(|error| format!("Failed to create private log directory: {error}"))?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir_all(log_dir).map_err(|error| {
            format!(
                "Failed to create log directory {}: {error}",
                log_dir.display()
            )
        })?;
        let appender = tracing_appender::rolling::RollingFileAppender::builder()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("errorlog")
            .filename_suffix("log")
            .max_log_files(7)
            .build(log_dir)
            .map_err(|error| format!("Failed to create log file: {error}"))?;
        let (file_writer, guard) = tracing_appender::non_blocking(appender);
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_env_filter(filter)
            .with_writer(file_writer.and(std::io::stderr))
            .try_init()
            .map_err(|error| format!("Failed to initialize logging: {error}"))?;
        Ok(LoggingGuard {
            _guard: Some(guard),
        })
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .try_init()
            .map_err(|error| format!("Failed to initialize logging: {error}"))?;
        Ok(LoggingGuard { _guard: None })
    }
}

pub(crate) fn resolve_config_path(config_path: &Path, value: &str) -> PathBuf {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(path)
    }
}

pub async fn start(options: CoreOptions) -> Result<CoreHandle, String> {
    start_inner(options, false).await
}

/// Starts the Core without putting managed VAD preparation on the critical path.
///
/// A missing or invalid managed model is downloaded and validated in the
/// background. Capture can start immediately with the existing energy fallback;
/// a later capture start will use Silero after the model becomes available.
pub async fn start_with_deferred_vad(options: CoreOptions) -> Result<CoreHandle, String> {
    start_inner(options, true).await
}

async fn start_inner(options: CoreOptions, defer_managed_vad: bool) -> Result<CoreHandle, String> {
    ort_runtime::set_runtime_dir(
        options
            .config_path
            .with_file_name("runtimes")
            .join("onnxruntime"),
    );
    start_inner_with_vad_preparation(options, defer_managed_vad, |path, sources| async move {
        ort_runtime::ensure_installed(&sources).await?;
        vad::ensure_model_with_sources(&path, &sources).await
    })
    .await
}

async fn start_inner_with_vad_preparation<F>(
    options: CoreOptions,
    defer_managed_vad: bool,
    prepare_model: impl FnOnce(PathBuf, Arc<downloads::DownloadSources>) -> F,
) -> Result<CoreHandle, String>
where
    F: std::future::Future<Output = Result<(), String>> + Send + 'static,
{
    let startup_started = Instant::now();
    let plan = StartupPlan::resolve(options, defer_managed_vad)?;
    let RuntimeAssembly {
        requested_address,
        session_token,
        shutdown_tx,
        shutdown_rx,
        state,
        model_manager,
        vad_runtime,
        mut vad_prepare_task,
    } = RuntimeAssembly::build(plan, prepare_model).await?;

    let runtime_tasks =
        match RuntimeTasks::spawn(requested_address, Arc::clone(&state), shutdown_rx).await {
            Ok(tasks) => tasks,
            Err(error) => {
                let _ = shutdown_tx.send(true);
                if let Some(task) = vad_prepare_task.take() {
                    task.abort();
                    let _ = task.await;
                }
                if let Some(server) = state.integrations.external_api_server.lock().await.take() {
                    server.stop().await;
                }
                if let Some(server) = state.integrations.mcp_server.lock().await.take() {
                    server.stop().await;
                }
                if let Some(server) = state.integrations.lan_server.lock().await.take() {
                    server.stop().await;
                }
                if let Some(server) = state.integrations.osc_inbound_server.lock().await.take() {
                    server.stop().await;
                }
                model_manager.cancel_all_and_wait().await;
                return Err(error);
            }
        };
    let address = runtime_tasks.address();
    tracing::info!(
        elapsed_ms = startup_started.elapsed().as_millis(),
        deferred_vad = defer_managed_vad,
        "vrcs-core startup ready"
    );

    Ok(CoreHandle {
        address,
        session_token,
        shutdown: shutdown_tx,
        runtime_tasks,
        state,
        model_manager,
        vad_runtime,
        vad_prepare_task,
    })
}

pub fn configure_http_proxy(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder.proxy(reqwest::Proxy::custom(proxy::resolve_http_proxy))
}

pub(crate) fn tls_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    static PROVIDER: std::sync::LazyLock<Arc<rustls::crypto::CryptoProvider>> =
        std::sync::LazyLock::new(|| {
            // Keep ring as the TLS crypto provider to avoid CMake/NASM build toolchain requirements.
            #[allow(deprecated)]
            let provider = rustls::crypto::ring::default_provider();
            Arc::new(provider)
        });
    Arc::clone(&PROVIDER)
}

pub(crate) fn ensure_tls_crypto_provider() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let _ = tls_crypto_provider().as_ref().clone().install_default();
    });
}

pub(crate) fn http_client_builder() -> reqwest::ClientBuilder {
    ensure_tls_crypto_provider();
    configure_http_proxy(reqwest::Client::builder())
}

pub(crate) fn http_client() -> reqwest::Client {
    static CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
        http_client_builder()
            .build()
            .expect("default reqwest client")
    });
    CLIENT.clone()
}

pub(crate) fn ort_environment() -> ort::Result<ort::environment::Environment> {
    ort_runtime::environment()
}

pub(crate) fn hex_lower(bytes: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = bytes.as_ref();
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", target_feature = "neon")
))]
pub(crate) fn base64_standard() -> &'static base64::engine::simd::Simd {
    static ENGINE: std::sync::LazyLock<base64::engine::simd::Simd> =
        std::sync::LazyLock::new(|| {
            base64::engine::simd::Simd::standard(base64::engine::general_purpose::PAD)
        });
    &ENGINE
}

#[cfg(not(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", target_feature = "neon")
)))]
pub(crate) fn base64_standard() -> &'static base64::engine::general_purpose::GeneralPurpose {
    &base64::engine::general_purpose::STANDARD
}

#[cfg(test)]
mod tests;
