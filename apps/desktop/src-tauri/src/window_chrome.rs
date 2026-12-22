use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WindowEvent};

use crate::tray::minimize_to_tray_enabled;
use crate::{
    compact_lock, desktop_capture, desktop_ocr, desktop_vision, platform_capabilities, vr_overlay,
    webview_memory,
};

#[derive(Default)]
pub(crate) struct CompactWindowState {
    pub(crate) compact_topmost: AtomicBool,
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
pub(crate) struct CompactWindowResizeArgs {
    base_height: f64,
    chatbox_height: f64,
    overlay_open: bool,
    sync_user_height: bool,
    previous_native_height: f64,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompactWindowResizeResult {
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
pub(crate) fn resize_compact_window(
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
pub(crate) fn set_compact_window_topmost(
    window: tauri::WebviewWindow,
    enabled: bool,
    compact_window: State<'_, CompactWindowState>,
) -> Result<(), String> {
    if enabled && cfg!(target_os = "linux") && platform_capabilities::session_type() != "x11" {
        return Err("platform.window_stacking_unavailable".into());
    }
    apply_compact_topmost(&window, enabled, "mode_change")?;
    compact_window
        .compact_topmost
        .store(enabled, Ordering::Release);
    Ok(())
}

fn reassert_compact_topmost(window: &tauri::WebviewWindow, reason: &'static str) {
    if !window
        .app_handle()
        .state::<CompactWindowState>()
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

pub(crate) fn show_main_window(app: &tauri::AppHandle) {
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

pub(crate) fn handle_page_load(
    webview: &tauri::Webview,
    payload: &tauri::webview::PageLoadPayload<'_>,
) {
    if webview.label() == "main"
        && matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
    {
        compact_lock::reset(webview.app_handle());
        if let Some(manager) = webview.app_handle().try_state::<vr_overlay::Manager>() {
            manager.revoke_controls();
        }
    }
}

pub(crate) fn handle_window_event(window: &tauri::Window, event: &WindowEvent) {
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    if window.label() == "vr-preview" && matches!(event, WindowEvent::CloseRequested { .. }) {
        window.app_handle().exit(0);
    }
    if window.label() == "ocr"
        && let WindowEvent::CloseRequested { api, .. } = event
    {
        api.prevent_close();
        window.app_handle().state::<desktop_ocr::Manager>().close();
    }
    if window.label() == "vision"
        && let WindowEvent::CloseRequested { api, .. } = event
    {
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
            && minimize_to_tray_enabled(window.app_handle())
        {
            api.prevent_close();
            let _ = window.hide();
            if let Some(webview) = window.app_handle().get_webview_window("main") {
                webview_memory::set_window_memory_low(&webview, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CompactWindowResizeArgs, CompactWindowResizeResult, compute_compact_window_resize,
    };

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
}
