use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use uuid::Uuid;

use crate::{compact_lock, desktop_ocr, desktop_vision, diagnostics, vr_overlay};

const CORE_STARTUP_CHANGED_EVENT: &str = "core-startup-changed";
const DEFAULT_CORE_PORT: u16 = 8766;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CoreConnection {
    http_url: String,
    ws_url: String,
    pub(crate) token: String,
}

impl CoreConnection {
    pub(crate) fn port(&self) -> Result<u16, std::io::Error> {
        self.http_url
            .rsplit(':')
            .next()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| std::io::Error::other("core URL is missing a valid port"))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CoreStartup {
    state: CoreStartupState,
    error: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum CoreStartupState {
    Starting,
    Ready,
    Failed,
}

#[derive(Clone)]
struct CoreLaunchOptions {
    config_path: PathBuf,
    port: u16,
    token: String,
}

pub(crate) struct CoreRuntime {
    handle: Mutex<Option<vrcs_core::CoreHandle>>,
    launch_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    startup: Mutex<CoreStartup>,
    options: Mutex<CoreLaunchOptions>,
    stop_requested: AtomicBool,
}

impl CoreRuntime {
    pub(crate) fn new(config_path: PathBuf, port: u16, token: String) -> Self {
        Self {
            handle: Mutex::new(None),
            launch_task: Mutex::new(None),
            startup: Mutex::new(CoreStartup {
                state: CoreStartupState::Failed,
                error: None,
            }),
            options: Mutex::new(CoreLaunchOptions {
                config_path,
                port,
                token,
            }),
            stop_requested: AtomicBool::new(false),
        }
    }

    pub(crate) fn download_sources(&self) -> std::sync::Arc<vrcs_core::downloads::DownloadSources> {
        if let Ok(handle) = self.handle.lock()
            && let Some(core) = handle.as_ref()
        {
            return core.download_sources();
        }
        let config_path = self
            .options
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .config_path
            .clone();
        std::sync::Arc::new(vrcs_core::downloads::DownloadSources::from_config_path(
            &config_path,
        ))
    }

    pub(crate) fn require_feature(&self, feature: vrcs_core::FeatureKey) -> Result<(), String> {
        let handle = self.handle.lock().map_err(|error| error.to_string())?;
        if handle
            .as_ref()
            .is_some_and(|core| core.feature_enabled(feature))
        {
            Ok(())
        } else {
            Err("feature.disabled".into())
        }
    }
}

fn available_port() -> Result<u16, String> {
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|error| format!("failed to allocate a local port for VRCS Core: {error}"))
}

pub(crate) fn core_connection_config() -> CoreConnection {
    let token = Uuid::new_v4().simple().to_string();
    let port = if cfg!(debug_assertions) {
        DEFAULT_CORE_PORT
    } else {
        available_port().unwrap_or(DEFAULT_CORE_PORT)
    };
    CoreConnection {
        http_url: format!("http://127.0.0.1:{port}"),
        ws_url: format!("ws://127.0.0.1:{port}/ws"),
        token,
    }
}

#[tauri::command]
pub(crate) fn core_connection(connection: State<'_, Mutex<CoreConnection>>) -> CoreConnection {
    connection
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

#[tauri::command]
pub(crate) fn core_startup(runtime: State<'_, CoreRuntime>) -> Result<CoreStartup, String> {
    runtime
        .startup
        .lock()
        .map(|startup| startup.clone())
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn retry_core(app: tauri::AppHandle) -> Result<(), String> {
    launch_core(&app)
}

pub(crate) fn launch_core(app: &tauri::AppHandle) -> Result<(), String> {
    let runtime = app.state::<CoreRuntime>();
    let is_retry = {
        let mut startup = runtime
            .startup
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if matches!(
            startup.state,
            CoreStartupState::Starting | CoreStartupState::Ready
        ) {
            return Ok(());
        }
        let is_retry = startup.error.is_some();
        *startup = CoreStartup {
            state: CoreStartupState::Starting,
            error: None,
        };
        is_retry
    };
    runtime.stop_requested.store(false, Ordering::Release);

    let options = {
        let mut options = runtime
            .options
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if is_retry
            && !cfg!(debug_assertions)
            && let Ok(port) = available_port()
        {
            options.port = port;
            let connection_state = app.state::<Mutex<CoreConnection>>();
            let mut connection = connection_state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            connection.http_url = format!("http://127.0.0.1:{port}");
            connection.ws_url = format!("ws://127.0.0.1:{port}/ws");
        }
        options.clone()
    };
    let app = app.clone();
    let launch_task = tauri::async_runtime::spawn(async move {
        struct LaunchPanicGuard<'a> {
            app: &'a tauri::AppHandle,
            disarmed: bool,
        }
        impl Drop for LaunchPanicGuard<'_> {
            fn drop(&mut self) {
                if self.disarmed {
                    return;
                }
                let detail = "Core startup task terminated unexpectedly".to_string();
                let report_id = diagnostics::record_error(
                    self.app.state::<diagnostics::DiagnosticState>().inner(),
                    "core",
                    "core_startup",
                    "core.startup_failed",
                    &detail,
                    None,
                );
                tracing::error!(%report_id, "desktop Core startup panicked");
                let failed = CoreStartup {
                    state: CoreStartupState::Failed,
                    error: Some(detail),
                };
                *self
                    .app
                    .state::<CoreRuntime>()
                    .startup
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = failed.clone();
                let _ = self.app.emit(CORE_STARTUP_CHANGED_EVENT, &failed);
            }
        }

        let mut panic_guard = LaunchPanicGuard {
            app: &app,
            disarmed: false,
        };
        let started = Instant::now();
        let result = vrcs_core::start_with_deferred_vad(vrcs_core::CoreOptions {
            config_path: options.config_path,
            host: Some("127.0.0.1".into()),
            port: Some(options.port),
            session_token: Some(options.token),
            vad_model_path: None,
            asr_model_dir: None,
        })
        .await;
        let runtime = app.state::<CoreRuntime>();
        match result {
            Ok(core) if runtime.stop_requested.load(Ordering::Acquire) => {
                if let Err(error) = core.shutdown().await {
                    tracing::warn!(%error, "Core shutdown after cancelled startup failed");
                }
            }
            Ok(core) => {
                let presentation_events = core.subscribe_presentation_events();
                let vr_overlay_config = core.subscribe_vr_overlay_config();
                let ocr_service = Some(core.vr_ocr_service());
                app.state::<desktop_ocr::Manager>()
                    .start(ocr_service.clone(), vr_overlay_config.clone());
                app.state::<desktop_vision::Manager>().start(
                    core.vision_service(),
                    core.subscribe_vision_config(),
                    vr_overlay_config.clone(),
                );
                if let Err(error) = app.state::<vr_overlay::Manager>().start(
                    presentation_events,
                    vr_overlay_config,
                    core.subscribe_features(),
                    ocr_service,
                    core.vision_service(),
                    core.ruby_service(),
                    core.subscribe_ruby_config(),
                ) {
                    tracing::warn!(%error, "VR Overlay startup failed");
                    diagnostics::record_error(
                        app.state::<diagnostics::DiagnosticState>().inner(),
                        "vr_overlay",
                        "vr_overlay_startup",
                        "vr_overlay.startup_failed",
                        &error,
                        None,
                    );
                }
                *runtime
                    .handle
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = Some(core);
                let ready = CoreStartup {
                    state: CoreStartupState::Ready,
                    error: None,
                };
                *runtime
                    .startup
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = ready.clone();
                let _ = app.emit(CORE_STARTUP_CHANGED_EVENT, &ready);
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis(),
                    "desktop Core startup ready"
                );
            }
            Err(error) => {
                let report_id = diagnostics::record_error(
                    app.state::<diagnostics::DiagnosticState>().inner(),
                    "core",
                    "core_startup",
                    "core.startup_failed",
                    &error,
                    None,
                );
                tracing::info!(
                    %report_id,
                    elapsed_ms = started.elapsed().as_millis(),
                    "desktop Core startup failure recorded"
                );
                let failed = CoreStartup {
                    state: CoreStartupState::Failed,
                    error: Some(error),
                };
                *runtime
                    .startup
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = failed.clone();
                let _ = app.emit(CORE_STARTUP_CHANGED_EVENT, &failed);
            }
        }
        panic_guard.disarmed = true;
    });
    *runtime
        .launch_task
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some(launch_task);
    Ok(())
}

pub(crate) fn prepare_for_exit(app: &tauri::AppHandle) {
    static EXIT_PREPARED: AtomicBool = AtomicBool::new(false);
    if EXIT_PREPARED.swap(true, Ordering::AcqRel) {
        return;
    }
    compact_lock::reset(app);
    app.state::<desktop_ocr::Manager>().stop();
    app.state::<desktop_vision::Manager>().stop();
    let vr_stopped = app.state::<vr_overlay::Manager>().stop();
    let _ = vr_stopped;
    stop_core(app);
}

fn stop_core(app: &tauri::AppHandle) {
    let runtime = app.state::<CoreRuntime>();
    runtime.stop_requested.store(true, Ordering::Release);
    let launch_task = runtime
        .launch_task
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    let app_handle = app.clone();
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    tauri::async_runtime::spawn(async move {
        if let Some(task) = launch_task
            && let Err(error) = task.await
        {
            tracing::warn!(%error, "Core launch task exited with error during shutdown");
        }
        let core = app_handle
            .state::<CoreRuntime>()
            .handle
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let result = match core {
            Some(core) => core.shutdown().await,
            None => Ok(()),
        };
        let _ = done_tx.send(result);
    });

    match done_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            diagnostics::record_error(
                app.state::<diagnostics::DiagnosticState>().inner(),
                "core",
                "core_shutdown",
                "core.shutdown_failed",
                &error,
                None,
            );
        }
        Err(error) => {
            diagnostics::record_error(
                app.state::<diagnostics::DiagnosticState>().inner(),
                "core",
                "core_shutdown",
                "core.shutdown_timeout",
                &error.to_string(),
                None,
            );
        }
    }
}

pub fn release_self_test() -> Result<(), String> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "vrcs-release-self-test-{}-{nonce}",
        std::process::id()
    ));
    let result = tauri::async_runtime::block_on(async {
        let handle = vrcs_core::start(vrcs_core::CoreOptions {
            config_path: directory.join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: None,
            vad_model_path: None,
            asr_model_dir: None,
        })
        .await?;
        let vad_error = (handle.vad_backend() != "silero-onnx"
            || handle.vad_model_version() != Some("v6.2.1"))
        .then(|| "Silero v6.2.1 failed the first-start download and load self-test".to_string());
        let shutdown_result = handle.shutdown().await;
        if let Some(error) = vad_error {
            return Err(error);
        }
        shutdown_result
    });
    let _ = std::fs::remove_dir_all(&directory);
    result
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_CORE_PORT, core_connection_config};

    #[test]
    fn development_core_port_avoids_anki_and_vrchat_osc_defaults() {
        assert_eq!(DEFAULT_CORE_PORT, 8766);
        assert!(![8765, 9000, 9001].contains(&DEFAULT_CORE_PORT));
        assert!(!core_connection_config().token.is_empty());
    }
}
