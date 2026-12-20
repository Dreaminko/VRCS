mod app_updates;
mod compact_lock;
mod custom_font;
mod desktop_capture;
mod desktop_ocr;
mod desktop_vision;
mod diagnostics;
mod memory_compression;
pub mod platform_capabilities;
mod player_audio_elevation;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod vision_image;
mod vr_overlay;
mod webview_memory;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
#[cfg(target_os = "macos")]
use tauri::tray::TrayIconBuilder;
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_store::StoreExt;
use uuid::Uuid;

const CORE_STARTUP_CHANGED_EVENT: &str = "core-startup-changed";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CoreConnection {
    http_url: String,
    ws_url: String,
    token: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CoreStartup {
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

    fn require_feature(&self, feature: vrcs_core::FeatureKey) -> Result<(), String> {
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

struct NativeUiState {
    show_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    quit_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    tray_available: AtomicBool,
    compact_topmost: AtomicBool,
}

const DEFAULT_CORE_PORT: u16 = 8766;
const VRCX_REPOSITORY_URL: &str = "https://github.com/Map1en/VRCX-0";

fn available_port() -> Result<u16, String> {
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|error| format!("failed to allocate a local port for VRCS Core: {error}"))
}

fn core_connection_config() -> CoreConnection {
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
fn core_connection(connection: State<'_, Mutex<CoreConnection>>) -> CoreConnection {
    connection
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

#[tauri::command]
fn core_startup(runtime: State<'_, CoreRuntime>) -> Result<CoreStartup, String> {
    runtime
        .startup
        .lock()
        .map(|startup| startup.clone())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn retry_core(app: tauri::AppHandle) -> Result<(), String> {
    launch_core(&app)
}

pub(crate) fn sanitize_default_filename(name: &str, fallback: &str) -> String {
    let candidate = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = candidate
        .chars()
        .filter(|ch| !ch.is_control())
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']);
    let trimmed: String = cleaned.chars().take(128).collect();
    let trimmed = trimmed.trim_end_matches(['.', ' ']).to_string();
    let stem = trimmed.split('.').next().unwrap_or("").trim_end();
    let reserved = matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else if reserved {
        format!("_{trimmed}")
    } else {
        trimmed
    }
}

#[tauri::command]
async fn write_glossary_file(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    default_name: String,
    contents: String,
) -> Result<bool, String> {
    let file_name = sanitize_default_filename(&default_name, "glossary.json");
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt as _;
        let Some(selected) = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name(&file_name)
            .add_filter("JSON", &["json"])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        std::fs::write(path, contents.as_bytes()).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn open_vrcx_repository() -> Result<(), String> {
    open_browser(VRCX_REPOSITORY_URL)
}

fn project_link(target: &str) -> Result<String, String> {
    if let Some(login) = target.strip_prefix("contributor:") {
        if !login.is_empty()
            && login.len() <= 39
            && login.starts_with(|c: char| c.is_ascii_alphanumeric())
            && login.ends_with(|c: char| c.is_ascii_alphanumeric())
            && login
                .bytes()
                .all(|character| character.is_ascii_alphanumeric() || character == b'-')
        {
            return Ok(format!("https://github.com/{login}"));
        }
        return Err("Invalid GitHub username".into());
    }
    if let Ok(url) = tauri::Url::parse(target)
        && url.scheme() == "https"
        && url.host_str().is_some()
    {
        return Ok(url.to_string());
    }
    let links: serde_json::Value =
        serde_json::from_str(include_str!("../../src/about/project-links.json"))
            .map_err(|error| error.to_string())?;
    links
        .get(target)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Unknown project link".into())
}

#[tauri::command]
fn open_project_link(target: String) -> Result<(), String> {
    open_browser(&project_link(&target)?)
}

pub(crate) fn open_external(target: &std::ffi::OsStr) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");

    #[cfg(all(unix, not(target_os = "macos")))]
    if std::env::var_os("APPIMAGE").is_some() {
        command
            .env_remove("LD_LIBRARY_PATH")
            .env_remove("LD_PRELOAD");
    }

    let mut child = command
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn open_browser(url: &str) -> Result<(), String> {
    open_external(url.as_ref()).map_err(|error| format!("Failed to open browser: {error}"))
}

fn launch_core(app: &tauri::AppHandle) -> Result<(), String> {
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

#[tauri::command]
fn update_native_labels(
    show: String,
    quit: String,
    native_ui: State<'_, NativeUiState>,
) -> Result<(), String> {
    if let Some(item) = native_ui
        .show_item
        .lock()
        .map_err(|error| error.to_string())?
        .as_ref()
    {
        item.set_text(show).map_err(|error| error.to_string())?;
    }
    if let Some(item) = native_ui
        .quit_item
        .lock()
        .map_err(|error| error.to_string())?
        .as_ref()
    {
        item.set_text(quit).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(windows)]
fn apply_native_topmost(window: &tauri::WebviewWindow, enabled: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
    };

    let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as _;
    let insert_after = if enabled {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let result = unsafe {
        SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOOWNERZORDER | SWP_NOSIZE,
        )
    };
    if result == 0 {
        return Err(format!(
            "Windows failed to update the compact subtitle window Z-order: {}",
            std::io::Error::last_os_error()
        ));
    }

    let extended_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let actual = extended_style & WS_EX_TOPMOST != 0;
    if actual != enabled {
        return Err("Windows did not retain the requested compact subtitle Z-order".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn run_on_main_thread_sync<T, F>(app: &tauri::AppHandle, task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(objc2::MainThreadMarker) -> Result<T, String> + Send + 'static,
{
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        return task(mtm);
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    app.run_on_main_thread(move || {
        let result = match objc2::MainThreadMarker::new() {
            Some(mtm) => task(mtm),
            None => Err("macOS main thread marker unavailable".into()),
        };
        let _ = tx.send(result);
    })
    .map_err(|error| error.to_string())?;
    rx.recv().map_err(|error| error.to_string())?
}

#[cfg(target_os = "macos")]
pub(crate) fn apply_macos_overlay_window_behavior(
    window: &tauri::WebviewWindow,
    topmost: bool,
) -> Result<(), String> {
    let window_for_task = window.clone();
    run_on_main_thread_sync(window.app_handle(), move |_mtm| {
        use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};

        let ptr = window_for_task
            .ns_window()
            .map_err(|error| error.to_string())?;
        if ptr.is_null() {
            return Err("macOS NSWindow handle is null".into());
        }
        // SAFETY: `ns_window()` returns a valid AppKit NSWindow pointer owned by Tauri
        // and we are executing on the AppKit main thread.
        let ns_window = unsafe { &*ptr.cast::<NSWindow>() };
        let current = ns_window.collectionBehavior();
        if topmost {
            // AppKit throws NSInternalInconsistencyException if mutually exclusive
            // behaviors (MoveToActiveSpace vs CanJoinAllSpaces, FullScreenPrimary vs
            // FullScreenAuxiliary) are enabled at the same time.
            let behavior = (current
                & !(NSWindowCollectionBehavior::MoveToActiveSpace
                    | NSWindowCollectionBehavior::FullScreenPrimary))
                | NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary;
            ns_window.setCollectionBehavior(behavior);
            // NSStatusWindowLevel (25) floats above Obelisk FX native fullscreen Spaces
            // while remaining below NSScreenSaverWindowLevel (1000).
            ns_window.setLevel(25);
            ns_window.setHidesOnDeactivate(false);
        } else {
            let behavior = current
                & !(NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary);
            ns_window.setCollectionBehavior(behavior);
            ns_window.setLevel(0);
        }
        Ok(())
    })
}

fn apply_compact_topmost(
    window: &tauri::WebviewWindow,
    enabled: bool,
    reason: &'static str,
) -> Result<(), String> {
    window
        .set_always_on_top(enabled)
        .map_err(|error| error.to_string())?;

    #[cfg(windows)]
    apply_native_topmost(window, enabled)?;

    #[cfg(target_os = "macos")]
    apply_macos_overlay_window_behavior(window, enabled)?;

    tracing::debug!(enabled, reason, "compact window topmost state applied");
    Ok(())
}

const COMPACT_WINDOW_MIN_WIDTH: f64 = 480.0;
const COMPACT_WINDOW_MIN_HEIGHT: f64 = 160.0;
const COMPACT_WINDOW_MAX_HEIGHT: f64 = 720.0;
const COMPACT_PANEL_WINDOW_HEIGHT: f64 = 520.0;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompactWindowResizeArgs {
    base_height: f64,
    chatbox_height: f64,
    overlay_open: bool,
    sync_user_height: bool,
    previous_native_height: f64,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct CompactWindowResizeResult {
    width: f64,
    height: f64,
    base_height: f64,
}

fn logical_constraints(min_height: f64, max_height: f64) -> tauri::WindowSizeConstraints {
    tauri::WindowSizeConstraints {
        min_width: Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(
            COMPACT_WINDOW_MIN_WIDTH,
        ))),
        min_height: Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(min_height))),
        max_width: None,
        max_height: Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(max_height))),
    }
}

fn compute_compact_window_resize(
    current_width: f64,
    current_height: f64,
    args: &CompactWindowResizeArgs,
) -> (CompactWindowResizeResult, tauri::WindowSizeConstraints) {
    let base_height = if args.sync_user_height {
        (args.base_height + current_height - args.previous_native_height)
            .round()
            .clamp(COMPACT_WINDOW_MIN_HEIGHT, COMPACT_WINDOW_MAX_HEIGHT)
    } else {
        args.base_height
            .round()
            .clamp(COMPACT_WINDOW_MIN_HEIGHT, COMPACT_WINDOW_MAX_HEIGHT)
    };
    let (target_height, constraints) = if args.overlay_open {
        (
            COMPACT_PANEL_WINDOW_HEIGHT,
            logical_constraints(COMPACT_PANEL_WINDOW_HEIGHT, COMPACT_PANEL_WINDOW_HEIGHT),
        )
    } else {
        let extra = args
            .chatbox_height
            .ceil()
            .clamp(0.0, COMPACT_WINDOW_MAX_HEIGHT - COMPACT_WINDOW_MIN_HEIGHT);
        let target = (base_height + extra)
            .round()
            .clamp(COMPACT_WINDOW_MIN_HEIGHT, COMPACT_WINDOW_MAX_HEIGHT);
        (
            target,
            logical_constraints(COMPACT_WINDOW_MIN_HEIGHT + extra, COMPACT_WINDOW_MAX_HEIGHT),
        )
    };
    (
        CompactWindowResizeResult {
            width: current_width.max(COMPACT_WINDOW_MIN_WIDTH),
            height: target_height,
            base_height,
        },
        constraints,
    )
}

#[tauri::command]
fn resize_compact_window(
    window: tauri::WebviewWindow,
    args: CompactWindowResizeArgs,
) -> Result<Option<CompactWindowResizeResult>, String> {
    if compact_lock::is_locked(&window) {
        return Ok(None);
    }
    if !args.base_height.is_finite()
        || !args.chatbox_height.is_finite()
        || !args.previous_native_height.is_finite()
    {
        return Err("Compact window dimensions must be finite".into());
    }
    let inner_size = window.inner_size().map_err(|error| error.to_string())?;
    let scale_factor = window.scale_factor().map_err(|error| error.to_string())?;
    if window.is_minimized().unwrap_or(false)
        || inner_size.width == 0
        || inner_size.height == 0
        || !scale_factor.is_finite()
        || scale_factor <= 0.0
    {
        return Ok(Some(CompactWindowResizeResult {
            width: COMPACT_WINDOW_MIN_WIDTH,
            height: args
                .previous_native_height
                .round()
                .clamp(COMPACT_WINDOW_MIN_HEIGHT, COMPACT_WINDOW_MAX_HEIGHT),
            base_height: args
                .base_height
                .round()
                .clamp(COMPACT_WINDOW_MIN_HEIGHT, COMPACT_WINDOW_MAX_HEIGHT),
        }));
    }
    let current_width = f64::from(inner_size.width) / scale_factor;
    let current_height = f64::from(inner_size.height) / scale_factor;
    let (result, constraints) = compute_compact_window_resize(current_width, current_height, &args);
    let target_size = tauri::Size::Logical(tauri::LogicalSize::new(result.width, result.height));
    if result.height > current_height {
        if result.height > COMPACT_PANEL_WINDOW_HEIGHT {
            window
                .set_size_constraints(logical_constraints(
                    COMPACT_WINDOW_MIN_HEIGHT,
                    COMPACT_WINDOW_MAX_HEIGHT,
                ))
                .map_err(|error| error.to_string())?;
        }
        window
            .set_size(target_size)
            .map_err(|error| error.to_string())?;
        window
            .set_size_constraints(constraints)
            .map_err(|error| error.to_string())?;
    } else {
        window
            .set_size_constraints(constraints)
            .map_err(|error| error.to_string())?;
        window
            .set_size(target_size)
            .map_err(|error| error.to_string())?;
    }
    Ok(Some(result))
}

#[tauri::command]
fn set_compact_window_topmost(
    window: tauri::WebviewWindow,
    enabled: bool,
    native_ui: State<'_, NativeUiState>,
) -> Result<(), String> {
    if enabled && cfg!(target_os = "linux") && platform_capabilities::session_type() != "x11" {
        return Err("platform.window_stacking_unavailable".into());
    }
    apply_compact_topmost(&window, enabled, "mode_change")?;
    native_ui.compact_topmost.store(enabled, Ordering::Release);
    Ok(())
}

fn reassert_compact_topmost(window: &tauri::WebviewWindow, reason: &'static str) {
    if !window
        .app_handle()
        .state::<NativeUiState>()
        .compact_topmost
        .load(Ordering::Acquire)
    {
        return;
    }
    if let Err(error) = apply_compact_topmost(window, true, reason) {
        tracing::warn!(%error, reason, "compact window topmost reassertion failed");
    }
}

static MAIN_MINIMIZED: AtomicBool = AtomicBool::new(false);

fn show_main_window(app: &tauri::AppHandle) {
    MAIN_MINIMIZED.store(false, Ordering::Relaxed);
    if let Some(window) = app.get_webview_window("main") {
        webview_memory::set_window_memory_low(&window, false);
        let _ = window.unminimize();
        let _ = window.show();
        reassert_compact_topmost(&window, "window_shown");
        if !compact_lock::is_locked(&window) {
            let _ = window.set_focus();
        }
    }
}

#[cfg(target_os = "macos")]
fn install_macos_menu(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, SubmenuBuilder};

    let app_submenu = SubmenuBuilder::new(app, "VRCS")
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit_submenu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window_submenu = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;
    let menu = MenuBuilder::new(app)
        .items(&[&app_submenu, &edit_submenu, &window_submenu])
        .build()?;
    app.set_menu(menu)?;
    Ok(())
}

#[cfg(target_os = "linux")]
async fn tray_host_registered() -> bool {
    let check = async {
        let connection = ashpd::zbus::Connection::session().await.ok()?;
        let proxy = ashpd::zbus::Proxy::new(
            &connection,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        )
        .await
        .ok()?;
        proxy
            .get_property::<bool>("IsStatusNotifierHostRegistered")
            .await
            .ok()
    };
    tokio::time::timeout(Duration::from_millis(500), check)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

fn minimize_to_tray_enabled(app: &tauri::AppHandle) -> bool {
    if !app
        .state::<NativeUiState>()
        .tray_available
        .load(Ordering::Acquire)
    {
        return false;
    }
    app.store("preferences.json")
        .ok()
        .and_then(|store| store.get("minimizeToTray"))
        .and_then(|value| value.as_bool())
        .unwrap_or(true)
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

#[cfg(windows)]
fn launch_as_administrator_enabled() -> bool {
    let Some(app_data) = std::env::var_os("APPDATA") else {
        return false;
    };
    let path = std::path::PathBuf::from(app_data)
        .join("app.vrcs.desktop")
        .join("preferences.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|value| {
            value
                .get("runAsAdministrator")
                .and_then(serde_json::Value::as_bool)
        })
        .unwrap_or(false)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let resume_player_audio = match player_audio_elevation::startup() {
        Ok(resume) => resume,
        Err(error) => {
            eprintln!("{error}");
            return;
        }
    };
    let log_dir = diagnostics::desktop_log_dir();
    let _logging_guard = match vrcs_core::init_tracing(Some(&log_dir)) {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("VRCS file logging is unavailable: {error}");
            vrcs_core::init_tracing(None).ok()
        }
    };
    let diagnostic_state = diagnostics::DiagnosticState::new(log_dir.clone());
    diagnostics::install_panic_hook(diagnostic_state.clone());

    #[cfg(windows)]
    if launch_as_administrator_enabled() {
        match player_audio_elevation::relaunch_for_startup() {
            Ok(player_audio_elevation::Outcome::Relaunching) => return,
            Ok(_) => {}
            Err(error) => tracing::warn!(
                %error,
                "Default administrator launch failed; continuing without elevation"
            ),
        }
    }

    let connection = core_connection_config();
    diagnostics::register_redacted_secret(&connection.token);
    let setup_connection = connection.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .manage(Mutex::new(connection))
        .manage(diagnostic_state)
        .manage(app_updates::UpdateState::new())
        .manage(player_audio_elevation::ElevationState::new(
            resume_player_audio,
        ))
        .manage(memory_compression::MemoryCompressionState::default())
        .manage(desktop_capture::ShortcutRecording::default())
        .manage(NativeUiState {
            show_item: Mutex::new(None),
            quit_item: Mutex::new(None),
            compact_topmost: AtomicBool::new(false),
            tray_available: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            core_connection,
            #[cfg(target_os = "linux")]
            desktop_capture::portal_shortcuts::desktop_capture_register_shortcuts,
            core_startup,
            platform_capabilities::platform_capabilities,
            retry_core,
            player_audio_elevation::player_audio_pending_action,
            player_audio_elevation::player_audio_consume_action,
            player_audio_elevation::player_audio_ensure_privileges,
            memory_compression::player_audio_memory_status,
            memory_compression::player_audio_set_memory_compression,
            write_glossary_file,
            open_vrcx_repository,
            open_project_link,
            diagnostics::diagnostic_status,
            diagnostics::report_frontend_error,
            diagnostics::open_log_directory,
            diagnostics::export_error_report,
            app_updates::app_build_info,
            app_updates::check_for_update,
            app_updates::set_receive_nightly_updates,
            app_updates::download_and_install_update,
            update_native_labels,
            set_compact_window_topmost,
            compact_lock::configure_compact_lock,
            compact_lock::set_compact_lock,
            resize_compact_window,
            vr_overlay::vr_overlay_status,
            vr_overlay::vr_overlay_retry,
            vr_overlay::vr_ocr_open_bindings,
            vr_overlay::vr_overlay_show_sample,
            vr_overlay::vr_overlay_hide_sample,
            vr_overlay::vr_dashboard_update_view,
            vr_overlay::vr_overlay_control_ready,
            vr_overlay::vr_overlay_control_update,
            vr_overlay::vr_overlay_player_audio_update,
            vr_overlay::vr_overlay_player_display_update,
            vr_overlay::vr_overlay_player_display_result,
            vr_overlay::vr_overlay_control_result,
            vr_overlay::vr_overlay_control_release,
            vr_overlay::vr_overlay_placement_result,
            vr_overlay::vr_overlay_layout_edit_result,
            vr_overlay::vr_overlay_place_dialogue,




            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            vr_overlay::preview::vr_preview_open,
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            vr_overlay::preview::vr_preview_update,
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            vr_overlay::preview::vr_preview_frame,
            desktop_capture::set_shortcut_recording,
            desktop_ocr::desktop_ocr_status,
            desktop_ocr::desktop_ocr_scan,
            desktop_ocr::desktop_ocr_close,
            desktop_vision::desktop_vision_status,
            desktop_vision::desktop_vision_open,
            desktop_vision::desktop_vision_capture,
            desktop_vision::desktop_vision_image,
            desktop_vision::desktop_vision_start_recording,
            desktop_vision::desktop_vision_finish_recording,
            desktop_vision::desktop_vision_ask,
            desktop_vision::desktop_vision_cancel,
            desktop_vision::desktop_vision_close,
            custom_font::list_system_fonts,
            custom_font::set_custom_font
        ])
        .setup(move |app| {
            #[cfg(any(windows, target_os = "macos"))]
            app.manage(compact_lock::State::default());
            tracing::info!(
                session_id = %app.state::<diagnostics::DiagnosticState>().session_id(),
                version = %app.package_info().version,
                "VRCS desktop starting"
            );
            app_updates::register_plugin(app)?;
            #[cfg(target_os = "macos")]
            install_macos_menu(app)?;
            // Preference writers save explicitly so a failed Nightly save can roll back.
            app.store_builder("preferences.json")
                .disable_auto_save()
                .build()?;

            let show_item = MenuItem::with_id(app, "show", "Show VRCS", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit VRCS", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&show_item, &quit_item])?;
            let native_ui = app.state::<NativeUiState>();
            *native_ui
                .show_item
                .lock()
                .expect("native UI state lock poisoned") = Some(show_item.clone());
            *native_ui
                .quit_item
                .lock()
                .expect("native UI state lock poisoned") = Some(quit_item.clone());
            let mut tray = TrayIconBuilder::new()
                .tooltip("VRCS")
                .menu(&tray_menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                });
            #[cfg(target_os = "macos")]
            {
                tray = tray
                    .show_menu_on_left_click(true)
                    .autosave_name("app.vrcs.desktop.tray")
                    .icon_templated(tauri::include_image!("icons/tray-macos-template.png"));
            }
            #[cfg(not(target_os = "macos"))]
            {
                tray = tray
                    .show_menu_on_left_click(false)
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            show_main_window(tray.app_handle());
                        }
                    });
                if let Some(icon) = app.default_window_icon() {
                    tray = tray.icon(icon.clone());
                }
            }
            match tray.build(app) {
                Ok(_) => {
                    #[cfg(not(target_os = "linux"))]
                    native_ui.tray_available.store(true, Ordering::Release);
                    #[cfg(target_os = "linux")]
                    {
                        let handle = app.handle().clone();
                        tauri::async_runtime::spawn(async move {
                            if tray_host_registered().await {
                                handle
                                    .state::<NativeUiState>()
                                    .tray_available
                                    .store(true, Ordering::Release);
                            } else {
                                tracing::info!(
                                    "StatusNotifierHost not registered; closing the main window will exit VRCS"
                                );
                            }
                        });
                    }
                }
                Err(error) => tracing::warn!(%error, "Tray unavailable; closing the main window will exit VRCS"),
            }

            let data_dir = app.path().local_data_dir()?.join(".vrcs");
            #[cfg(unix)]
            {
                use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&data_dir)?;
                std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700))?;
            }
            std::fs::create_dir_all(data_dir.join("models"))?;

            let port = setup_connection
                .http_url
                .rsplit(':')
                .next()
                .and_then(|value| value.parse().ok())
                .ok_or_else(|| std::io::Error::other("core URL is missing a valid port"))?;
            #[cfg(target_os = "linux")]
            app.manage(desktop_capture::portal_shortcuts::Manager::default());
            app.manage(vr_overlay::Manager::new(app.handle().clone()));
            #[cfg(any(windows, linux_vr))]
            app.manage(vr_overlay::surface::SurfaceHub::default());
            custom_font::restore_vr_overlay_font(app.handle());
            app.manage(desktop_ocr::Manager::new(app.handle().clone()));
            app.manage(desktop_vision::Manager::new(app.handle().clone()));
            app.manage(CoreRuntime {
                handle: Mutex::new(None),
                launch_task: Mutex::new(None),
                startup: Mutex::new(CoreStartup {
                    state: CoreStartupState::Failed,
                    error: None,
                }),
                options: Mutex::new(CoreLaunchOptions {
                    config_path: data_dir.join("config.json"),
                    port,
                    token: setup_connection.token.clone(),
                }),
                stop_requested: AtomicBool::new(false),
            });
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            if let Some(live) = vr_overlay::preview::mode() {
                vr_overlay::preview::setup(app.handle(), live)?;
                if !live {
                    return Ok(());
                }
            }
            launch_core(app.handle()).map_err(std::io::Error::other)?;
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
            {
                compact_lock::reset(webview.app_handle());
                if let Some(manager) = webview.app_handle().try_state::<vr_overlay::Manager>() {
                    manager.revoke_controls();
                }
            }
        })
        .on_window_event(|window, event| {
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            if window.label() == "vr-preview" && matches!(event, WindowEvent::CloseRequested { .. })
            {
                window.app_handle().exit(0);
            }
            if window.label() == "ocr"
                && let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    window.app_handle().state::<desktop_ocr::Manager>().close();
                }
            if window.label() == "vision"
                && let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    window
                        .app_handle()
                        .state::<desktop_vision::Manager>()
                        .close();
                }
            if window.label() == "main" {
                if matches!(event, WindowEvent::Destroyed) {
                    compact_lock::reset(window.app_handle());
                    window
                        .app_handle()
                        .state::<vr_overlay::Manager>()
                        .revoke_controls();
                }
                if matches!(
                    event,
                    WindowEvent::Focused(false)
                        | WindowEvent::Destroyed
                        | WindowEvent::CloseRequested { .. }
                ) {
                    desktop_capture::finish_shortcut_recording(window.app_handle());
                }
                if let WindowEvent::Resized(_) = event {
                    let minimized = window.is_minimized().unwrap_or(false);
                    if MAIN_MINIMIZED.swap(minimized, Ordering::Relaxed) != minimized
                        && let Some(webview) = window.app_handle().get_webview_window("main")
                    {
                        webview_memory::set_window_memory_low(&webview, minimized);
                    }
                }
                if let WindowEvent::CloseRequested { api, .. } = event
                    && minimize_to_tray_enabled(window.app_handle()) {
                        api.prevent_close();
                        let _ = window.hide();
                        if let Some(webview) = window.app_handle().get_webview_window("main") {
                            webview_memory::set_window_memory_low(&webview, true);
                        }
                    }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building VRCS");

    app.run(|app_handle, event| {
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } = event
        {
            show_main_window(app_handle);
        }
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            prepare_for_exit(app_handle);
        }
    });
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
    use super::{
        CompactWindowResizeArgs, CompactWindowResizeResult, DEFAULT_CORE_PORT,
        compute_compact_window_resize, core_connection_config, project_link,
        sanitize_default_filename,
    };

    const CAPABILITIES: &str = include_str!("../capabilities/default.json");

    #[test]
    fn project_links_accept_known_destinations_and_github_users_only() {
        assert_eq!(
            project_link("vrchat").unwrap(),
            "https://vrc.group/VRCS.0627"
        );
        assert_eq!(
            project_link("contributor:Dreaminko").unwrap(),
            "https://github.com/Dreaminko"
        );
        assert_eq!(
            project_link("https://plamo.preferredai.jp/info/plamo-community-license-en").unwrap(),
            "https://plamo.preferredai.jp/info/plamo-community-license-en"
        );
        for target in [
            "http://example.com",
            "javascript:alert(1)",
            "file:///C:/Windows/win.ini",
            "contributor:",
            "contributor:../settings",
        ] {
            assert!(project_link(target).is_err(), "accepted {target}");
        }
    }

    #[test]
    fn custom_window_actions_are_allowed() {
        for permission in [
            "core:window:allow-start-dragging",
            "core:window:allow-minimize",
            "core:window:allow-toggle-maximize",
            "core:window:allow-close",
            "core:window:allow-set-resizable",
            "autostart:allow-enable",
            "autostart:allow-disable",
            "autostart:allow-is-enabled",
            "dialog:allow-open",
            "dialog:allow-save",
            "store:default",
        ] {
            assert!(CAPABILITIES.contains(permission), "missing {permission}");
        }
    }

    #[test]
    fn content_windows_cannot_reach_privileged_commands() {
        for capabilities in [
            include_str!("../capabilities/ocr.json"),
            include_str!("../capabilities/vision.json"),
        ] {
            for permission in [
                "allow-core-connection",
                "allow-player-audio-ensure-privileges",
                "allow-player-audio-consume-action",
                "allow-player-audio-pending-action",
                "allow-player-audio-memory-status",
                "allow-player-audio-set-memory-compression",
                "allow-write-glossary-file",
                "allow-open-project-link",
                "allow-export-error-report",
                "allow-download-and-install-update",
            ] {
                assert!(
                    !capabilities.contains(permission),
                    "unexpected {permission}"
                );
            }
        }
    }

    #[test]
    fn development_core_port_avoids_anki_and_vrchat_osc_defaults() {
        assert_eq!(DEFAULT_CORE_PORT, 8766);
        assert!(![8765, 9000, 9001].contains(&DEFAULT_CORE_PORT));
        assert!(!core_connection_config().token.is_empty());
    }

    #[test]
    fn resize_compact_window_computes_bounds_and_syncs_user_height() {
        let (result, constraints) = compute_compact_window_resize(
            720.0,
            160.0,
            &CompactWindowResizeArgs {
                base_height: 160.0,
                chatbox_height: 70.0,
                overlay_open: false,
                sync_user_height: true,
                previous_native_height: 160.0,
            },
        );
        assert_eq!(
            result,
            CompactWindowResizeResult {
                width: 720.0,
                height: 230.0,
                base_height: 160.0,
            }
        );
        assert_eq!(
            constraints.min_height,
            Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(230.0)))
        );
        assert_eq!(
            constraints.max_height,
            Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(720.0)))
        );

        let (capped, _) = compute_compact_window_resize(
            880.0,
            600.0,
            &CompactWindowResizeArgs {
                base_height: 500.0,
                chatbox_height: 300.0,
                overlay_open: false,
                sync_user_height: true,
                previous_native_height: 500.0,
            },
        );
        assert_eq!(capped.base_height, 600.0);
        assert_eq!(capped.height, 720.0);

        let (overlay, overlay_constraints) = compute_compact_window_resize(
            880.0,
            240.0,
            &CompactWindowResizeArgs {
                base_height: 240.0,
                chatbox_height: 0.0,
                overlay_open: true,
                sync_user_height: false,
                previous_native_height: 240.0,
            },
        );
        assert_eq!(overlay.height, 520.0);
        assert_eq!(
            overlay_constraints.min_height,
            Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(520.0)))
        );
        assert_eq!(
            overlay_constraints.max_height,
            Some(tauri::PixelUnit::Logical(tauri::LogicalUnit(520.0)))
        );
    }

    #[test]
    fn sanitize_default_filename_strips_paths_and_controls() {
        assert_eq!(
            sanitize_default_filename("../nested/my report?.json", "fallback.json"),
            "my report_.json"
        );
        assert_eq!(
            sanitize_default_filename("...///\\", "fallback.json"),
            "fallback.json"
        );
        assert_eq!(sanitize_default_filename("COM1", "fallback.txt"), "_COM1");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_tray_template_icon_meets_hig_constraints() {
        let icon = tauri::include_image!("icons/tray-macos-template.png");
        let width = icon.width();
        let height = icon.height();
        assert_eq!((width, height), (44, 44));

        let rgba = icon.rgba();
        assert_eq!(rgba.len(), (width * height * 4) as usize);

        let mut opaque_count = 0usize;
        let mut min_x = width;
        let mut max_x = 0u32;
        let mut min_y = height;
        let mut max_y = 0u32;

        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 4) as usize;
                let (r, g, b, a) = (rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]);
                assert_eq!(
                    (r, g, b),
                    (0, 0, 0),
                    "template icon pixel ({x}, {y}) must be pure black RGB"
                );
                if x < 2 || x >= width - 2 || y < 2 || y >= height - 2 {
                    assert_eq!(
                        a, 0,
                        "outer 2px margin pixel ({x}, {y}) must be transparent"
                    );
                }
                if a > 128 {
                    opaque_count += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }

        let total = (width * height) as usize;
        assert!(
            (total * 15 / 100..=total * 75 / 100).contains(&opaque_count),
            "unexpected opaque pixel coverage: {opaque_count}/{total}"
        );

        let bw = max_x - min_x;
        let bh = max_y - min_y;
        let inner_x0 = min_x + bw / 4;
        let inner_x1 = max_x - bw / 4;
        let inner_y0 = min_y + bh / 5;
        let inner_y1 = max_y - (bh * 2) / 5;
        let mut cutout_count = 0usize;
        for y in inner_y0..=inner_y1 {
            for x in inner_x0..=inner_x1 {
                let idx = ((y * width + x) * 4) as usize;
                if rgba[idx + 3] == 0 {
                    cutout_count += 1;
                }
            }
        }
        assert!(
            cutout_count > 0,
            "template icon must retain transparent interior cutouts for 文A"
        );
    }
}
