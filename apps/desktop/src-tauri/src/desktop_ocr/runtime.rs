use super::status::DesktopOcrStatus;
use std::sync::Mutex;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Emitter, Manager as _};
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use tauri::{WebviewUrl, WebviewWindowBuilder};
use tokio::sync::watch;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use vrcs_core::ocr::{BlockUpdate, Phase, ScanOutcome, TranslatedBlock};
use vrcs_core::{CommittedConfigSnapshot, VrOcrConfig, ocr::VrOcrService};

const STATUS_EVENT: &str = "desktop-ocr-status-changed";
const IDLE_WINDOW_DESTROY_DELAY: std::time::Duration = std::time::Duration::from_secs(180);

type MainSummaryKey = (u64, &'static str, Option<String>, Option<String>, bool);

#[derive(Default)]
struct State {
    service: Option<VrOcrService>,
    config: Option<VrOcrConfig>,
    active_config: Option<VrOcrConfig>,
    status: DesktopOcrStatus,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    block_flush: Option<tauri::async_runtime::JoinHandle<()>>,
    idle_destroy: Option<tauri::async_runtime::JoinHandle<()>>,
    window_epoch: u64,
    last_main_summary: Option<MainSummaryKey>,

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    selection_cancelled: Arc<AtomicBool>,
    #[cfg(target_os = "linux")]
    selection_cancel_notify: Arc<tokio::sync::Notify>,
}

impl State {
    fn cancel_idle_destroy(&mut self) {
        self.window_epoch += 1;
        if let Some(handle) = self.idle_destroy.take() {
            handle.abort();
        }
    }

    fn begin_idle_destroy(&mut self) -> u64 {
        if let Some(handle) = self.idle_destroy.take() {
            handle.abort();
        }
        self.window_epoch += 1;
        self.window_epoch
    }

    fn should_destroy_idle_window(&self, scan_id: u64, window_epoch: u64) -> bool {
        self.status.scan_id == scan_id
            && self.window_epoch == window_epoch
            && self.task.is_none()
            && matches!(self.status.state, "idle" | "disabled")
    }

    fn cancel(&mut self) {
        self.cancel_idle_destroy();
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        self.selection_cancelled.store(true, Ordering::Release);
        #[cfg(windows)]
        crate::desktop_capture::selection_window::cancel_active(&self.selection_cancelled);
        #[cfg(target_os = "macos")]
        crate::desktop_capture::macos::cancel_active(&self.selection_cancelled);
        #[cfg(target_os = "linux")]
        self.selection_cancel_notify.notify_waiters();
        if let Some(flush) = self.block_flush.take() {
            flush.abort();
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.status.scan_id += 1;
        self.status.revision += 1;
        self.active_config = None;
    }

    fn configure(&mut self, config: &VrOcrConfig) -> bool {
        if self
            .config
            .as_ref()
            .is_some_and(|current| current.same_runtime_settings(config))
        {
            return false;
        }
        if !self
            .active_config
            .as_ref()
            .is_some_and(|active| desktop_scan_config_matches(active, config))
        {
            self.cancel();
            self.status.state = if config.desktop_enabled
                && cfg!(any(windows, target_os = "linux", target_os = "macos"))
            {
                "idle"
            } else {
                "disabled"
            };
            self.status.blocks.clear();
            self.status.error = None;
            self.status.timed_out = false;
        }
        self.config = Some(config.clone());
        true
    }
}

fn desktop_scan_config_matches(a: &VrOcrConfig, b: &VrOcrConfig) -> bool {
    a.master_enabled == b.master_enabled
        && a.desktop_enabled == b.desktop_enabled
        && a.device == b.device
        && a.timeout_seconds == b.timeout_seconds
        && a.minimum_confidence == b.minimum_confidence
        && a.targets == b.targets
        && a.model_selection == b.model_selection
        && a.use_vision_model == b.use_vision_model
        && a.vision_model == b.vision_model
}

pub struct Manager {
    app: AppHandle,
    state: Mutex<State>,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    window_creation: Mutex<()>,
    bridge: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    #[cfg(any(windows, target_os = "macos"))]
    hotkey: Mutex<Option<super::hotkey::Hotkey>>,
}

impl Manager {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            state: Mutex::new(State::default()),
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            window_creation: Mutex::new(()),
            bridge: Mutex::new(None),
            #[cfg(any(windows, target_os = "macos"))]
            hotkey: Mutex::new(None),
        }
    }

    pub fn status(&self) -> DesktopOcrStatus {
        self.state.lock().unwrap().status.clone()
    }

    #[cfg(target_os = "linux")]
    pub fn shortcut_binding(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap()
            .config
            .as_ref()
            .filter(|config| config.desktop_enabled)
            .map(|config| config.shortcut.clone())
    }

    pub fn start(
        &self,
        service: Option<VrOcrService>,
        mut config: watch::Receiver<CommittedConfigSnapshot>,
    ) {
        self.stop();
        {
            let mut state = self.state.lock().unwrap();
            state.service = service;
            // A replacement worker needs a binding even when the config is unchanged.
            state.config = None;
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            // Serialize installation with recording transitions, including worker startup.
            let mut worker = self.hotkey.lock().unwrap();
            match super::hotkey::Hotkey::new(
                self.app.clone(),
                super::hotkey::Action::new(
                    "desktop_ocr",
                    |app| {
                        if let Err(error) = app.state::<Self>().scan() {
                            tracing::warn!(%error, "Desktop OCR shortcut trigger failed");
                        }
                    },
                    |app, error| app.state::<Self>().shortcut_error(error),
                ),
            ) {
                Ok(hotkey) => *worker = Some(hotkey),
                Err(error) => {
                    tracing::warn!(%error, "Desktop OCR shortcut thread failed");
                    self.shortcut_error(Some("desktop_ocr.unavailable".into()));
                }
            }
        }
        self.configure(config.borrow_and_update().ocr().clone());
        let app = self.app.clone();
        *self.bridge.lock().unwrap() = Some(tauri::async_runtime::spawn(async move {
            while config.changed().await.is_ok() {
                app.state::<Self>()
                    .configure(config.borrow_and_update().ocr().clone());
            }
        }));
    }

    fn configure(&self, config: VrOcrConfig) {
        {
            let mut state = self.state.lock().unwrap();
            if !state.configure(&config) {
                return;
            }
            self.publish_state(&mut state);
        }
        if !config.desktop_enabled {
            self.close();
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(hotkey) = self.hotkey.lock().unwrap().as_ref()
            && let Err(error) =
                hotkey.update(config.desktop_enabled.then(|| config.shortcut.clone()))
        {
            tracing::warn!(%error, "Desktop OCR shortcut update failed");
            self.shortcut_error(Some("desktop_ocr.unavailable".into()));
        }
        #[cfg(target_os = "linux")]
        crate::desktop_capture::portal_shortcuts::sync(self.app.clone());
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn set_hotkey_paused(&self, paused: bool) -> Result<(), String> {
        if let Some(hotkey) = self.hotkey.lock().unwrap().as_ref()
            && let Err(error) = hotkey.set_paused(paused)
        {
            if !paused {
                self.shortcut_error(Some("desktop_ocr.unavailable".into()));
            }
            return Err(error);
        }
        Ok(())
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn shortcut_error(&self, error: Option<String>) {
        let mut state = self.state.lock().unwrap();
        if state.status.shortcut_error != error {
            state.status.shortcut_error = error;
            state.status.revision += 1;
            self.publish_state(&mut state);
        }
    }

    fn matches_window_epoch(&self, scan_id: u64, window_epoch: u64) -> bool {
        let state = self.state.lock().unwrap();
        state.status.scan_id == scan_id && state.window_epoch == window_epoch
    }

    fn should_destroy_idle_window(&self, scan_id: u64, window_epoch: u64) -> bool {
        self.state
            .lock()
            .unwrap()
            .should_destroy_idle_window(scan_id, window_epoch)
    }

    pub fn close(&self) {
        let mut state = self.state.lock().unwrap();
        state.cancel();
        state.status.state = if state
            .config
            .as_ref()
            .is_some_and(|config| config.desktop_enabled)
        {
            "idle"
        } else {
            "disabled"
        };
        self.publish_state(&mut state);
        let scan_id = state.status.scan_id;
        let window_epoch = state.begin_idle_destroy();
        drop(state);
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if !app
                .state::<Self>()
                .matches_window_epoch(scan_id, window_epoch)
            {
                return;
            }
            if let Some(window) = app.get_webview_window("ocr") {
                #[cfg(windows)]
                if let Ok(hwnd) = window.hwnd() {
                    unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                            hwnd.0 as _,
                            windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE,
                        );
                    }
                }
                #[cfg(not(windows))]
                let _ = window.hide();
                crate::webview_memory::suspend_window(&window);
            }
        });
        self.schedule_idle_window_destroy(scan_id, window_epoch);
    }

    fn schedule_idle_window_destroy(&self, scan_id: u64, window_epoch: u64) {
        let app = self.app.clone();
        let handle = tauri::async_runtime::spawn(async move {
            tokio::time::sleep(IDLE_WINDOW_DESTROY_DELAY).await;
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let manager = app.state::<Self>();
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                let _creation = manager.window_creation.lock().unwrap();
                {
                    let mut state = manager.state.lock().unwrap();
                    if !state.should_destroy_idle_window(scan_id, window_epoch) {
                        return;
                    }
                    state.idle_destroy = None;
                }
                let (sender, receiver) = tokio::sync::oneshot::channel();
                let app_main = app.clone();
                if app
                    .run_on_main_thread(move || {
                        let should_destroy = app_main
                            .state::<Self>()
                            .should_destroy_idle_window(scan_id, window_epoch);
                        if should_destroy
                            && let Some(window) = app_main.get_webview_window("ocr")
                            && !window.is_visible().unwrap_or(false)
                        {
                            let _ = window.destroy();
                        }
                        let _ = sender.send(());
                    })
                    .is_ok()
                {
                    let _ = receiver.blocking_recv();
                }
            })
            .await;
        });
        let mut state = self.state.lock().unwrap();
        if state.should_destroy_idle_window(scan_id, window_epoch) {
            state.idle_destroy = Some(handle);
        } else {
            handle.abort();
        }
    }

    pub fn stop(&self) {
        if let Some(bridge) = self.bridge.lock().unwrap().take() {
            bridge.abort();
        }
        self.close();
        self.state.lock().unwrap().service = None;
        #[cfg(any(windows, target_os = "macos"))]
        self.hotkey.lock().unwrap().take();
    }

    fn publish_state(&self, state: &mut State) {
        let _ = self.app.emit_to("ocr", STATUS_EVENT, &state.status);
        let summary = (
            state.status.scan_id,
            state.status.state,
            state.status.error.clone(),
            state.status.shortcut_error.clone(),
            state.status.timed_out,
        );
        if state.last_main_summary.as_ref() != Some(&summary) {
            state.last_main_summary = Some(summary);
            let main_status = DesktopOcrStatus {
                scan_id: state.status.scan_id,
                revision: state.status.revision,
                state: state.status.state,
                blocks: Vec::new(),
                error: state.status.error.clone(),
                shortcut_error: state.status.shortcut_error.clone(),
                timed_out: state.status.timed_out,
            };
            let _ = self.app.emit_to("main", STATUS_EVENT, &main_status);
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn update(&self, scan_id: u64, update: impl FnOnce(&mut DesktopOcrStatus)) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.status.update(scan_id, update) {
            return false;
        }
        if let Some(flush) = state.block_flush.take() {
            flush.abort();
        }
        self.publish_state(&mut state);
        true
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn update_block(&self, scan_id: u64, update: BlockUpdate) {
        let mut state = self.state.lock().unwrap();
        if !state
            .status
            .update(scan_id, |status| upsert_block(&mut status.blocks, update))
        {
            return;
        }
        if state.block_flush.is_none() {
            let app = self.app.clone();
            state.block_flush = Some(tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                let manager = app.state::<Self>();
                let mut state = manager.state.lock().unwrap();
                state.block_flush = None;
                if state.status.scan_id == scan_id {
                    manager.publish_state(&mut state);
                }
            }));
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn show_result(&self, scan_id: u64) {
        {
            let mut state = self.state.lock().unwrap();
            if state.status.scan_id != scan_id {
                return;
            }
            state.cancel_idle_destroy();
        }
        let app = self.app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let manager = app.state::<Self>();
            let _creation = manager.window_creation.lock().unwrap();
            if manager.status().scan_id != scan_id {
                return;
            }
            let window = match app.get_webview_window("ocr") {
                Some(window) => Ok(window),
                None => WebviewWindowBuilder::new(
                    &app,
                    "ocr",
                    WebviewUrl::App("index.html?window=ocr".into()),
                )
                .title("OCR")
                .decorations(false)
                .inner_size(560.0, 640.0)
                .min_inner_size(360.0, 300.0)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .focused(false)
                .build(),
            };
            let app = app.clone();
            let _ = app.clone().run_on_main_thread(move || {
                if app.state::<Self>().status().scan_id != scan_id {
                    return;
                }
                match window {
                    Ok(window) => {
                        crate::webview_memory::resume_window(&window);
                        #[cfg(windows)]
                        if let Ok(hwnd) = window.hwnd() {
                            unsafe {
                                windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                                    hwnd.0 as _,
                                    windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
                                );
                            }
                        }
                        #[cfg(target_os = "macos")]
                        {
                            let _ = crate::apply_macos_overlay_window_behavior(&window, true);
                            if let Ok(ptr) = window.ns_window()
                                && !ptr.is_null()
                            {
                                // SAFETY: Running on the AppKit main thread for a live NSWindow.
                                let ns_window = unsafe { &*ptr.cast::<objc2_app_kit::NSWindow>() };
                                ns_window.orderFrontRegardless();
                            }
                        }
                        #[cfg(not(any(windows, target_os = "macos")))]
                        let _ = window.show();
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Desktop OCR result window failed");
                        app.state::<Self>().update(scan_id, |status| {
                            status.state = "error";
                            status.error = Some("desktop_ocr.unavailable".into());
                        });
                    }
                }
            });
        });
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    pub fn scan(&self) -> Result<(), String> {
        Err("desktop_ocr.unavailable".into())
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub fn scan(&self) -> Result<(), String> {
        #[cfg(windows)]
        use vrcs_core::ocr::desktop_capture::capture_desktop;
        if self.status().state == "selecting" {
            self.close();
            return Ok(());
        }
        // Native getters can wait for the UI thread. Do not hold scan state here.
        #[cfg(windows)]
        let result_windows: Vec<isize> = ["ocr", "vision"]
            .into_iter()
            .filter_map(|label| self.app.get_webview_window(label))
            .filter_map(|window| window.hwnd().ok())
            .map(|hwnd| hwnd.0 as isize)
            .collect();
        #[cfg(target_os = "macos")]
        let result_window_ids =
            crate::desktop_capture::macos::window_ids(&self.app, &["ocr", "vision"]);
        #[cfg(any(windows, target_os = "macos"))]
        let hint = crate::desktop_capture::selection_hint(&self.app, "ocrWindow");
        let mut state = self.state.lock().unwrap();
        let service = state
            .service
            .clone()
            .ok_or("desktop_ocr.core_unavailable")?;
        let config = service.configuration()?;
        if !config.ocr().desktop_enabled {
            return Err("desktop_ocr.disabled".into());
        }
        #[cfg(any(windows, target_os = "macos"))]
        let picker =
            crate::desktop_capture::reserve_picker().map_err(|_| "desktop_ocr.selection_busy")?;
        state.cancel();
        let scan_id = state.status.scan_id;
        state.active_config = Some(config.ocr().clone());
        let selection_cancelled = Arc::new(AtomicBool::new(false));
        state.selection_cancelled = selection_cancelled.clone();
        #[cfg(target_os = "linux")]
        let selection_cancel_notify = Arc::new(tokio::sync::Notify::new());
        #[cfg(target_os = "linux")]
        {
            state.selection_cancel_notify = selection_cancel_notify.clone();
        }
        state.status.state = "capturing";
        state.status.blocks.clear();
        state.status.error = None;
        state.status.timed_out = false;
        self.publish_state(&mut state);

        let app = self.app.clone();
        state.task = Some(tauri::async_runtime::spawn(async move {
            let result = async {
                #[cfg(target_os = "macos")]
                let capture = {
                    let selected = crate::desktop_capture::macos::capture_and_select(
                        &app,
                        result_window_ids,
                        hint,
                        selection_cancelled.clone(),
                        picker,
                        || {
                            app.state::<Self>()
                                .update(scan_id, |status| status.state = "selecting")
                        },
                    )
                    .await?;
                    let Some(image) = selected else {
                        return Ok(None);
                    };
                    image
                };
                #[cfg(target_os = "linux")]
                let capture = {
                    let selected = crate::desktop_capture::portal::capture_region(
                        selection_cancelled.clone(),
                        selection_cancel_notify,
                        || {
                            app.state::<Self>()
                                .update(scan_id, |status| status.state = "selecting");
                        },
                    )
                    .await?;
                    let Some(image) = selected else {
                        return Ok(None);
                    };
                    image
                };
                #[cfg(windows)]
                let capture = {
                    let mut capture = tauri::async_runtime::spawn_blocking(move || {
                        capture_desktop(&result_windows)
                    })
                    .await
                    .map_err(|_| "desktop_ocr.capture_failed".to_string())??;

                    if !app
                        .state::<Self>()
                        .update(scan_id, |status| status.state = "selecting")
                    {
                        return Ok(None);
                    }
                    let selected = tauri::async_runtime::spawn_blocking(move || {
                        let region = super::selection_window::select_region_reserved(
                            &capture,
                            &selection_cancelled,
                            &hint,
                            &picker,
                        )?;
                        let Some(region) = region else {
                            return Ok::<_, String>(None);
                        };
                        if selection_cancelled.load(Ordering::Acquire) {
                            return Ok(None);
                        }
                        capture.pixels =
                            region.crop(capture.width, capture.height, &capture.pixels)?;
                        capture.width = region.width;
                        capture.height = region.height;
                        Ok(Some(capture))
                    })
                    .await
                    .map_err(|_| "desktop_ocr.capture_failed".to_string())??;
                    let Some(capture) = selected else {
                        return Ok(None);
                    };
                    capture
                };
                if !app
                    .state::<Self>()
                    .update(scan_id, |status| status.state = "recognizing")
                {
                    return Ok(None);
                }
                app.state::<Self>().show_result(scan_id);
                // Time spent choosing the region does not consume the OCR deadline.
                let deadline = tokio::time::Instant::now()
                    + std::time::Duration::from_secs(config.ocr().timeout_seconds as u64);
                let image = prepare_image(capture);
                service
                    .process_scan(
                        [image],
                        &config,
                        scan_id,
                        deadline,
                        |phase| {
                            app.state::<Self>().update(scan_id, |status| {
                                status.state = if phase == Phase::Translating {
                                    "translating"
                                } else {
                                    "recognizing"
                                }
                            });
                        },
                        |update| {
                            app.state::<Self>().update_block(scan_id, update);
                        },
                    )
                    .await
                    .map(Some)
            }
            .await;
            let manager = app.state::<Self>();
            match result {
                Ok(Some(result)) => {
                    manager.update(scan_id, |status| {
                        status.blocks = result.blocks.into_iter().next().unwrap_or_default();
                        sort_blocks(&mut status.blocks);
                        status.timed_out = result.summary.timed_out;
                        status.state = match result.summary.outcome {
                            ScanOutcome::NoText | ScanOutcome::LowConfidence => "no_text",
                            ScanOutcome::PartialFailure
                            | ScanOutcome::TotalFailure
                            | ScanOutcome::TimedOut => "partial_failure",
                            _ => "complete",
                        };
                    });
                }
                Ok(None) => {
                    manager.update(scan_id, |status| status.state = "idle");
                }
                Err(error) => {
                    tracing::warn!(scan_id, %error, "Desktop OCR scan failed");
                    if manager.update(scan_id, |status| {
                        status.state = "error";
                        status.error = Some(
                            if error.starts_with("desktop_ocr.")
                                || error.starts_with("capture.")
                                || error.starts_with("platform.")
                            {
                                error
                            } else {
                                "desktop_ocr.failed".into()
                            },
                        );
                    }) {
                        manager.show_result(scan_id);
                    }
                }
            }
        }));
        Ok(())
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn upsert_block(blocks: &mut Vec<TranslatedBlock>, update: BlockUpdate) {
    if let Some(block) = blocks
        .iter_mut()
        .find(|block| block.source.id == update.block.source.id)
    {
        *block = update.block;
    } else {
        blocks.push(update.block);
    }
    sort_blocks(blocks);
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn sort_blocks(blocks: &mut [TranslatedBlock]) {
    blocks.sort_by_key(|block| block.source.id);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn prepare_image(capture: crate::desktop_capture::image::Image) -> vrcs_core::ocr::OcrImage {
    vrcs_core::ocr::OcrImage {
        data: vrcs_core::ocr::OcrImageData::Rgba(capture.pixels),
        width: capture.width,
        height: capture.height,
    }
}

#[cfg(windows)]
fn prepare_image(
    capture: vrcs_core::ocr::desktop_capture::DesktopCapture,
) -> vrcs_core::ocr::OcrImage {
    vrcs_core::ocr::OcrImage {
        data: vrcs_core::ocr::OcrImageData::Rgba(capture.pixels),
        width: capture.width,
        height: capture.height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn cancelling_a_scan_signals_its_native_picker() {
        let mut state = State::default();
        let picker = state.selection_cancelled.clone();
        assert!(!picker.load(Ordering::Acquire));
        state.cancel();
        assert!(picker.load(Ordering::Acquire));
        state.selection_cancelled = Arc::new(AtomicBool::new(false));
        assert!(picker.load(Ordering::Acquire));
        assert!(!state.selection_cancelled.load(Ordering::Acquire));
    }

    #[cfg(windows)]
    #[test]
    fn local_desktop_ocr_keeps_original_pixels_for_recognition() {
        use vrcs_core::ocr::{OcrImageData, desktop_capture::DesktopCapture};
        let pixels = vec![42; 3840 * 2 * 4];
        let image = prepare_image(DesktopCapture {
            origin: (0, 0),
            width: 3840,
            height: 2,
            pixels: pixels.clone(),
        });
        assert_eq!((image.width, image.height), (3840, 2));
        let OcrImageData::Rgba(actual) = image.data;
        assert_eq!(actual, pixels);
    }

    #[test]
    fn delayed_config_notification_keeps_a_scan_using_the_new_config() {
        let previous = VrOcrConfig::default();
        let mut next = previous.clone();
        next.desktop_enabled = true;
        let mut state = State {
            config: Some(previous),
            active_config: Some(next.clone()),
            status: DesktopOcrStatus {
                scan_id: 8,
                state: "recognizing",
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(state.configure(&next));
        assert_eq!(
            (state.status.scan_id, state.status.state),
            (8, "recognizing")
        );
        next.desktop_enabled = false;
        assert!(state.configure(&next));
        assert_eq!((state.status.scan_id, state.status.state), (9, "disabled"));
    }

    #[test]
    fn idle_window_destroy_requires_matching_scan_and_epoch_and_cancels_on_rescan() {
        let mut state = State::default();
        state.status.state = "idle";
        let scan_id = state.status.scan_id;
        let epoch = state.begin_idle_destroy();
        assert!(state.should_destroy_idle_window(scan_id, epoch));

        // Showing results or starting a new scan invalidates the scheduled idle destroy.
        state.cancel_idle_destroy();
        assert!(!state.should_destroy_idle_window(scan_id, epoch));

        let next_epoch = state.begin_idle_destroy();
        state.status.state = "recognizing";
        assert!(!state.should_destroy_idle_window(scan_id, next_epoch));

        state.cancel();
        state.status.state = "idle";
        assert!(!state.should_destroy_idle_window(scan_id, next_epoch));
    }
}
