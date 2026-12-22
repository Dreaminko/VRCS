#[cfg(windows)]
pub mod hotkey;
pub mod image;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub mod macos_shortcuts;
#[cfg(target_os = "macos")]
pub use macos_shortcuts as hotkey;
#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(target_os = "linux")]
pub mod portal_shortcuts;
#[cfg(any(windows, target_os = "macos", test))]
mod selection;
#[cfg(windows)]
pub mod selection_window;
pub mod shortcut;
#[cfg(target_os = "linux")]
pub mod x11_shortcuts;

#[cfg(any(windows, target_os = "macos"))]
type TriggerHook = std::sync::Arc<dyn Fn(&tauri::AppHandle) + Send + Sync>;

#[cfg(any(windows, target_os = "macos"))]
type ErrorHook = std::sync::Arc<dyn Fn(&tauri::AppHandle, Option<String>) + Send + Sync>;

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone)]
pub struct Action {
    error_prefix: &'static str,
    on_trigger: TriggerHook,
    on_error: ErrorHook,
}

#[cfg(any(windows, target_os = "macos"))]
impl std::fmt::Debug for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Action")
            .field("error_prefix", &self.error_prefix)
            .finish_non_exhaustive()
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl Action {
    pub fn new(
        error_prefix: &'static str,
        on_trigger: impl Fn(&tauri::AppHandle) + Send + Sync + 'static,
        on_error: impl Fn(&tauri::AppHandle, Option<String>) + Send + Sync + 'static,
    ) -> Self {
        Self {
            error_prefix,
            on_trigger: std::sync::Arc::new(on_trigger),
            on_error: std::sync::Arc::new(on_error),
        }
    }

    pub(crate) fn error(&self, code: &str) -> String {
        format!("{}.{code}", self.error_prefix)
    }

    pub(crate) fn report(&self, app: &tauri::AppHandle, error: Option<String>) {
        (self.on_error)(app, error);
    }

    pub(crate) fn trigger(&self, app: &tauri::AppHandle) {
        (self.on_trigger)(app);
    }
}

#[cfg(any(windows, target_os = "macos"))]
type PauseHook =
    std::sync::Arc<dyn Fn(&tauri::AppHandle, bool) -> Result<(), String> + Send + Sync>;

#[derive(Default)]
pub struct ShortcutRecording {
    active: std::sync::atomic::AtomicBool,
    transition: std::sync::Mutex<()>,
    #[cfg(any(windows, target_os = "macos"))]
    pause_hooks: std::sync::Mutex<Vec<PauseHook>>,
}

impl ShortcutRecording {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn register_pause_hook(
        &self,
        hook: impl Fn(&tauri::AppHandle, bool) -> Result<(), String> + Send + Sync + 'static,
    ) {
        self.pause_hooks
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(std::sync::Arc::new(hook));
    }

    pub fn is_active(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn set(&self, app: &tauri::AppHandle, recording: bool) -> Result<(), String> {
        let _transition = self.transition.lock().unwrap();
        if self.is_active() == recording {
            return Ok(());
        }
        self.active
            .store(recording, std::sync::atomic::Ordering::Release);
        #[cfg(any(windows, target_os = "macos"))]
        {
            // Attempt all workers even if one cannot acknowledge the transition.
            let hooks = self
                .pause_hooks
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let mut first_error = None;
            for hook in &hooks {
                if let Err(error) = hook(app, recording)
                    && first_error.is_none()
                {
                    first_error = Some(error);
                }
            }
            if let Some(error) = first_error {
                self.active
                    .store(false, std::sync::atomic::Ordering::Release);
                for hook in &hooks {
                    let _ = hook(app, false);
                }
                return Err(error);
            }
        }
        #[cfg(target_os = "linux")]
        portal_shortcuts::set_paused(app, recording);
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = app;
        Ok(())
    }
}

#[tauri::command]
pub fn set_shortcut_recording(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ShortcutRecording>,
    recording: bool,
) -> Result<(), String> {
    use tauri::Manager as _;
    if window.label() != "main" {
        return Err("Unsupported shortcut recording window".into());
    }
    // Reject a late start request after native focus-loss cleanup has run.
    if recording && !window.is_focused().map_err(|error| error.to_string())? {
        return Err("Shortcut recording requires the main window to be focused".into());
    }
    state.set(window.app_handle(), recording)
}

pub fn finish_shortcut_recording(app: &tauri::AppHandle) {
    use tauri::Manager as _;
    if let Some(state) = app.try_state::<ShortcutRecording>()
        && let Err(error) = state.set(app, false)
    {
        tracing::warn!(%error, "Desktop shortcut recording cleanup failed");
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
static PICKER_RESERVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub struct PickerPermit {
    _private: (),
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub fn reserve_picker() -> Result<PickerPermit, &'static str> {
    use std::sync::atomic::Ordering;
    PICKER_RESERVED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map(|_| PickerPermit { _private: () })
        .map_err(|_| "selection_busy")
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
impl Drop for PickerPermit {
    fn drop(&mut self) {
        PICKER_RESERVED.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn collect_concurrent_results<T>(
    rx: &std::sync::mpsc::Receiver<(usize, Result<T, String>)>,
    expected: usize,
    deadline: std::time::Instant,
) -> Result<Vec<T>, String> {
    if expected == 0 {
        return Ok(Vec::new());
    }
    let mut slots: Vec<Option<T>> = (0..expected).map(|_| None).collect();
    let mut received = 0usize;
    while received < expected {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let (index, outcome) = match rx.recv_timeout(remaining) {
            Ok(item) => item,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Err("desktop_ocr.capture_timeout".into());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err("desktop_ocr.capture_failed".into());
            }
        };
        let value = outcome?;
        let Some(slot) = slots.get_mut(index) else {
            return Err("desktop_ocr.capture_failed".into());
        };
        if slot.is_some() {
            return Err("desktop_ocr.capture_failed".into());
        }
        *slot = Some(value);
        received += 1;
    }
    slots
        .into_iter()
        .map(|slot| slot.ok_or_else(|| "desktop_ocr.capture_failed".to_string()))
        .collect()
}

#[cfg(any(windows, target_os = "macos"))]
pub fn selection_hint(app: &tauri::AppHandle, window: &str) -> String {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use tauri_plugin_store::StoreExt;

    static CACHE: OnceLock<Mutex<HashMap<(&'static str, String), String>>> = OnceLock::new();

    let locale = app
        .store("preferences.json")
        .ok()
        .and_then(|store| store.get("uiLanguage"))
        .and_then(|value| value.as_str().map(str::to_owned))
        .filter(|value| value != "system")
        .unwrap_or_else(|| {
            #[cfg(windows)]
            {
                match unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } {
                    0x0404 | 0x0c04 | 0x1404 => "zh-Hant",
                    0x0804 | 0x1004 => "zh-CN",
                    0x0411 => "ja-JP",
                    _ => "en-US",
                }
                .into()
            }
            #[cfg(target_os = "macos")]
            {
                macos::preferred_locale()
            }
        });
    let locale_key = match locale.as_str() {
        "zh-CN" => "zh-CN",
        "zh-Hant" => "zh-Hant",
        "ja-JP" => "ja-JP",
        _ => "en-US",
    };
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache
        .lock()
        .expect("selection hint cache lock")
        .get(&(locale_key, window.to_owned()))
    {
        return cached.clone();
    }
    static HINTS: OnceLock<serde_json::Value> = OnceLock::new();
    let hints = HINTS.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/selection_hints.json"
        )))
        .expect("embedded selection hints JSON is valid")
    });
    let hint = hints
        .pointer(&format!("/{locale_key}/{window}"))
        .and_then(|text| text.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| "Drag to select an area. Esc / right-click to cancel.".into());
    cache
        .lock()
        .expect("selection hint cache lock")
        .insert((locale_key, window.to_owned()), hint.clone());
    hint
}

#[cfg(all(any(windows, target_os = "macos"), test))]
mod tests {
    #[test]
    fn another_picker_or_focusing_window_cannot_take_the_reservation() {
        let permit = super::reserve_picker().unwrap();
        assert!(super::reserve_picker().is_err());
        drop(permit);
        assert!(super::reserve_picker().is_ok());
    }
}

#[cfg(test)]
mod concurrent_tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::collect_concurrent_results;

    #[test]
    fn preserves_display_order_when_completions_arrive_out_of_order() {
        let (tx, rx) = mpsc::sync_channel::<(usize, Result<&'static str, String>)>(3);
        let t2 = tx.clone();
        let t0 = tx.clone();
        let t1 = tx;

        thread::spawn(move || {
            let _ = t2.send((2, Ok("display-2")));
        });
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(15));
            let _ = t0.send((0, Ok("display-0")));
        });
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            let _ = t1.send((1, Ok("display-1")));
        });

        let result =
            collect_concurrent_results(&rx, 3, Instant::now() + Duration::from_secs(2)).unwrap();
        assert_eq!(result, vec!["display-0", "display-1", "display-2"]);
    }

    #[test]
    fn enforces_single_shared_deadline_across_all_displays() {
        let (tx, rx) = mpsc::sync_channel::<(usize, Result<u32, String>)>(2);
        let t0 = tx.clone();
        // Keep display 1's sender open without sending so jitter on CI runners cannot
        // race a delayed recv_timeout wakeup against a late send.
        let _stalled_t1 = tx;

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            let _ = t0.send((0, Ok(10)));
        });

        let start = Instant::now();
        let err = collect_concurrent_results(&rx, 2, start + Duration::from_millis(80))
            .expect_err("shared deadline should time out");
        let elapsed = start.elapsed();

        assert_eq!(err, "desktop_ocr.capture_timeout");
        assert!(
            elapsed < Duration::from_secs(2),
            "expected shared deadline timeout promptly, got {elapsed:?}"
        );

        // An already-elapsed shared deadline after display 0 completes must time out
        // immediately instead of granting a fresh per-display window.
        let (tx_expired, rx_expired) = mpsc::sync_channel::<(usize, Result<u32, String>)>(2);
        let _ = tx_expired.send((0, Ok(10)));
        let _stalled_expired = tx_expired;

        let expired_start = Instant::now();
        let expired_deadline = expired_start
            .checked_sub(Duration::from_millis(1))
            .unwrap_or(expired_start);
        let expired_err = collect_concurrent_results(&rx_expired, 2, expired_deadline)
            .expect_err("elapsed shared deadline should time out immediately");
        let expired_elapsed = expired_start.elapsed();

        assert_eq!(expired_err, "desktop_ocr.capture_timeout");
        assert!(
            expired_elapsed < Duration::from_secs(2),
            "expected immediate timeout on elapsed deadline, got {expired_elapsed:?}"
        );
    }

    #[test]
    fn fails_fast_on_permission_denied_without_waiting_for_other_displays() {
        let (tx, rx) = mpsc::sync_channel::<(usize, Result<u32, String>)>(2);
        let t0 = tx.clone();
        let _stalled_t1 = tx;

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            let _ = t0.send((
                0,
                Err("platform.screen_recording_permission_required".into()),
            ));
        });

        let start = Instant::now();
        let err = collect_concurrent_results(&rx, 2, start + Duration::from_secs(5))
            .expect_err("permission error should fail fast");

        assert_eq!(err, "platform.screen_recording_permission_required");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "expected immediate fail-fast without waiting for deadline"
        );
    }

    #[test]
    fn returns_capture_failed_when_channel_disconnects_early() {
        let (tx, rx) = mpsc::sync_channel::<(usize, Result<u32, String>)>(2);
        let _ = tx.send((0, Ok(1)));
        drop(tx);

        let err = collect_concurrent_results(&rx, 2, Instant::now() + Duration::from_secs(1))
            .expect_err("disconnected channel should fail");
        assert_eq!(err, "desktop_ocr.capture_failed");
    }
}
