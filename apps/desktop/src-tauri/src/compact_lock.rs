#[cfg(any(windows, target_os = "macos"))]
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
#[cfg(any(windows, target_os = "macos"))]
use tauri::{Emitter, Manager};

#[cfg(any(windows, target_os = "macos"))]
use crate::desktop_capture::hotkey::{Action, Hotkey};

#[cfg(any(windows, target_os = "macos"))]
#[derive(Default)]
pub struct State {
    hotkey: Mutex<Option<Hotkey>>,
    locked: AtomicBool,
}

#[tauri::command]
pub fn configure_compact_lock(
    window: tauri::WebviewWindow,
    shortcut: Option<String>,
) -> Result<(), String> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        if window.label() != "main" {
            return Err("Unsupported compact subtitle window".into());
        }
        let state = window.state::<State>();
        let mut hotkey = state
            .hotkey
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(shortcut) = shortcut {
            if hotkey.is_some() {
                return Err("Compact subtitle shortcut is already registered".into());
            }
            let worker = Hotkey::new(
                window.app_handle().clone(),
                Action::new("compact_lock", toggle, |_, _| {}),
            )?;
            worker.register(shortcut)?;
            *hotkey = Some(worker);
        } else {
            if state.locked.load(Ordering::Acquire) {
                apply(&window, false)?;
                state.locked.store(false, Ordering::Release);
            }
            hotkey.take();
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (window, shortcut);
        Err("Compact subtitle locking is unavailable on this platform".into())
    }
}

#[tauri::command]
pub fn set_compact_lock(window: tauri::WebviewWindow, locked: bool) -> Result<(), String> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        if window.label() != "main" {
            return Err("Unsupported compact subtitle window".into());
        }
        let state = window.state::<State>();
        let hotkey = state
            .hotkey
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if locked && hotkey.is_none() {
            return Err("Compact subtitle shortcut is not registered".into());
        }
        if state.locked.load(Ordering::Acquire) == locked {
            return Ok(());
        }
        match apply(&window, locked) {
            Ok(()) => {
                state.locked.store(locked, Ordering::Release);
                drop(hotkey);
                let _ = window.emit(
                    "compact-lock-changed",
                    serde_json::json!({ "locked": locked }),
                );
                Ok(())
            }
            Err(error) => {
                tracing::warn!(%error, "Compact subtitle lock could not be changed");
                drop(hotkey);
                Err(error)
            }
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (window, locked);
        Err("Compact subtitle locking is unavailable on this platform".into())
    }
}

pub fn is_locked(window: &tauri::WebviewWindow) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    {
        window.label() == "main" && window.state::<State>().locked.load(Ordering::Acquire)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = window;
        false
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub fn toggle(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let state = app.state::<State>();
    let hotkey = state
        .hotkey
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if hotkey.is_none() {
        return;
    }
    let locked = state.locked.load(Ordering::Acquire);
    let event = match apply(&window, !locked) {
        Ok(()) => {
            state.locked.store(!locked, Ordering::Release);
            serde_json::json!({ "locked": !locked })
        }
        Err(error) => {
            tracing::warn!(%error, "Compact subtitle lock could not be changed");
            serde_json::json!({ "locked": locked, "error": error })
        }
    };
    drop(hotkey);
    let _ = window.emit("compact-lock-changed", event);
}

pub fn reset(app: &tauri::AppHandle) {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let Some(state) = app.try_state::<State>() else {
            return;
        };
        let mut hotkey = state
            .hotkey
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if state.locked.swap(false, Ordering::AcqRel)
            && let Some(window) = app.get_webview_window("main")
            && let Err(error) = apply(&window, false)
        {
            tracing::warn!(%error, "Compact subtitle lock reset failed");
        }
        hotkey.take();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
    }
}

#[cfg(target_os = "macos")]
fn apply(window: &tauri::WebviewWindow, locked: bool) -> Result<(), String> {
    window
        .set_focusable(!locked)
        .map_err(|error| error.to_string())?;
    if let Err(error) = window.set_ignore_cursor_events(locked) {
        let _ = window.set_focusable(locked);
        return Err(error.to_string());
    }
    if locked {
        let window_for_task = window.clone();
        crate::run_on_main_thread_sync(window.app_handle(), move |_mtm| {
            use objc2_app_kit::NSWindow;

            let ptr = window_for_task
                .ns_window()
                .map_err(|error| error.to_string())?;
            if ptr.is_null() {
                return Err("macOS NSWindow handle is null".into());
            }
            // SAFETY: Executed on the AppKit main thread for a live Tauri NSWindow.
            let ns_window = unsafe { &*ptr.cast::<NSWindow>() };
            if ns_window.isKeyWindow() {
                ns_window.resignKeyWindow();
            }
            ns_window.orderFrontRegardless();
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(windows)]
fn apply(window: &tauri::WebviewWindow, locked: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::SetActiveWindow,
        WindowsAndMessaging::{GetForegroundWindow, SendMessageW, WM_CANCELMODE},
    };

    let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as _;
    window
        .set_focusable(!locked)
        .map_err(|error| error.to_string())?;
    if let Err(error) = window.set_ignore_cursor_events(locked) {
        let _ = window.set_focusable(locked);
        return Err(error.to_string());
    }
    if let Err(error) = window.set_skip_taskbar(locked) {
        let _ = window.set_ignore_cursor_events(!locked);
        let _ = window.set_focusable(locked);
        return Err(error.to_string());
    }
    if locked {
        unsafe {
            // A hotkey pressed from the game must leave its active window alone.
            if GetForegroundWindow() == hwnd {
                SendMessageW(hwnd, WM_CANCELMODE, 0, 0);
                SetActiveWindow(std::ptr::null_mut());
            }
        }
    }
    Ok(())
}
