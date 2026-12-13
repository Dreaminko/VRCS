#[cfg(windows)]
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
#[cfg(windows)]
use tauri::{Emitter, Manager};

#[cfg(windows)]
use crate::desktop_capture::hotkey::{Action, Hotkey};

#[cfg(windows)]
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
    #[cfg(windows)]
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
            let worker = Hotkey::new(window.app_handle().clone(), Action::CompactLock)?;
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
    #[cfg(not(windows))]
    {
        let _ = (window, shortcut);
        Err("Compact subtitle locking requires Windows".into())
    }
}

#[tauri::command]
pub fn set_compact_lock(window: tauri::WebviewWindow, locked: bool) -> Result<(), String> {
    #[cfg(windows)]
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
    #[cfg(not(windows))]
    {
        let _ = (window, locked);
        Err("Compact subtitle locking requires Windows".into())
    }
}

pub fn is_locked(window: &tauri::WebviewWindow) -> bool {
    #[cfg(windows)]
    {
        window.label() == "main" && window.state::<State>().locked.load(Ordering::Acquire)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

#[cfg(windows)]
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
    #[cfg(windows)]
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
    #[cfg(not(windows))]
    {
        let _ = app;
    }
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
