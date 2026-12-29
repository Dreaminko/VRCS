mod dashboard;
mod headset;
mod probe;
mod state;
#[cfg(test)]
mod tests;
mod tick;
mod worker;
mod wrist;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::{broadcast, watch};
use vrcs_core::{
    CommittedConfigSnapshot, PresentationEvent, PresentationEventReceiver, VrOcrConfig,
    VrOverlayConfig, VrOverlayVisibilityOverride,
};

use super::backend::BackendKind;
use super::bridge::BridgeCoordinator;
use super::dashboard::DashboardViewModel;
use super::ocr_status::OcrStatus;
use super::placement::Mode;
use super::sync::lock_unpoisoned;

pub const STATUS_EVENT: &str = "vr-overlay-status-changed";
pub(super) const UPDATE_INTERVAL: Duration = Duration::from_millis(50);
pub(super) const IDLE_WAITING_INTERVAL: Duration = Duration::from_millis(250);
pub(super) const IDLE_DISABLED_INTERVAL: Duration = Duration::from_millis(500);
pub(super) const SURFACE_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_700);
pub(super) const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);
pub(super) const MAX_RECONNECT_INTERVAL: Duration = Duration::from_secs(30);
pub(super) const EVENT_QUEUE_CAPACITY: usize = 256;
const DROP_WARNING_INTERVAL: Duration = Duration::from_secs(5);

pub(super) struct BusinessClock(pub(super) Instant);

impl BusinessClock {
    pub(super) fn due(&mut self, now: Instant) -> bool {
        if now < self.0 {
            return false;
        }
        self.0 = now + UPDATE_INTERVAL;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleKind {
    Headset,
    Wrist,
}

impl SampleKind {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "headset" => Ok(Self::Headset),
            "wrist" => Ok(Self::Wrist),
            _ => Err("Unknown VR Overlay kind".into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    Unsupported,
    Disabled,
    WaitingRuntime,
    Initializing,
    Ready,
    Reconnecting,
    ShuttingDown,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResourceState {
    Disabled,
    Creating,
    ReadyHidden,
    Visible,
    Fading,
    DeviceUnavailable,
    Error,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ResourceStatus {
    pub state: ResourceState,
    pub sample_visible: bool,
    pub last_error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WristStatus {
    pub state: ResourceState,
    pub sample_visible: bool,
    pub bound_role: Option<String>,
    pub tracked_device_available: bool,
    pub last_error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DashboardStatus {
    pub state: ResourceState,
    pub visible: bool,
    pub last_error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct VrOverlayStatus {
    pub state: RuntimeState,
    pub requested_backend: String,
    pub backend: Option<BackendKind>,
    pub runtime_installed: bool,
    pub hmd_present: bool,
    pub last_connected_at: Option<String>,
    pub reconnect_attempt: u32,
    pub headset: ResourceStatus,
    pub wrist: WristStatus,
    pub ocr: OcrStatus,
    pub dashboard: DashboardStatus,
    pub last_error_detail: Option<String>,
}

impl VrOverlayStatus {
    pub fn initial() -> Self {
        let supported = cfg!(any(windows, linux_vr));
        Self {
            state: if supported {
                RuntimeState::Initializing
            } else {
                RuntimeState::Unsupported
            },
            requested_backend: "auto".into(),
            backend: None,
            runtime_installed: false,
            hmd_present: false,
            last_connected_at: None,
            reconnect_attempt: 0,
            headset: ResourceStatus {
                state: ResourceState::Disabled,
                sample_visible: false,
                last_error_code: None,
            },
            wrist: WristStatus {
                state: ResourceState::Disabled,
                sample_visible: false,
                bound_role: None,
                tracked_device_available: false,
                last_error_code: None,
            },
            ocr: OcrStatus::default(),
            dashboard: DashboardStatus {
                state: ResourceState::Disabled,
                visible: false,
                last_error_code: None,
            },
            last_error_detail: None,
        }
    }
}

#[derive(Default)]
pub(super) struct PendingControl {
    pub(super) retry: bool,
    pub(super) ocr_bindings: bool,
    pub(super) headset_sample: Option<bool>,
    pub(super) wrist_sample: Option<bool>,
    pub(super) placement_mode: Option<Mode>,
}

pub struct Manager {
    app: AppHandle,
    pub(super) bridge: Arc<Mutex<BridgeCoordinator>>,
    status: Arc<Mutex<VrOverlayStatus>>,
    event_sender: Mutex<Option<SyncSender<PresentationEvent>>>,
    pending_control: Arc<Mutex<PendingControl>>,
    latest_config: Arc<Mutex<Option<(VrOverlayConfig, VrOcrConfig)>>>,
    latest_dashboard: Arc<Mutex<Option<Arc<DashboardViewModel>>>>,
    latest_ruby_revision: Arc<AtomicU64>,
    #[cfg(any(windows, linux_vr))]
    custom_font: Arc<Mutex<Option<String>>>,
    #[cfg(any(windows, linux_vr))]
    custom_font_revision: Arc<AtomicU64>,
    stopping: Mutex<Option<Arc<AtomicBool>>>,
    wakeup: Arc<AtomicBool>,
    worker_thread: Arc<Mutex<Option<std::thread::Thread>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    bridges: Mutex<Vec<tauri::async_runtime::JoinHandle<()>>>,
}

impl Manager {
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    pub(super) fn preview_view(&self) -> Option<DashboardViewModel> {
        lock_unpoisoned(&self.latest_dashboard).as_deref().cloned()
    }
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    pub(super) fn preview_config(&self) -> Option<VrOverlayConfig> {
        lock_unpoisoned(&self.latest_config)
            .as_ref()
            .map(|(overlay, _)| overlay.clone())
    }
    pub fn revoke_controls(&self) {
        lock_unpoisoned(&self.bridge).revoke();
    }
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            bridge: Arc::new(Mutex::new(BridgeCoordinator::default())),
            status: Arc::new(Mutex::new(VrOverlayStatus::initial())),
            event_sender: Mutex::new(None),
            pending_control: Arc::new(Mutex::new(PendingControl::default())),
            latest_config: Arc::new(Mutex::new(None)),
            latest_dashboard: Arc::new(Mutex::new(None)),
            latest_ruby_revision: Arc::new(AtomicU64::new(0)),
            #[cfg(any(windows, linux_vr))]
            custom_font: Arc::new(Mutex::new(None)),
            #[cfg(any(windows, linux_vr))]
            custom_font_revision: Arc::new(AtomicU64::new(0)),
            stopping: Mutex::new(None),
            wakeup: Arc::new(AtomicBool::new(false)),
            worker_thread: Arc::new(Mutex::new(None)),
            worker: Mutex::new(None),
            bridges: Mutex::new(Vec::new()),
        }
    }

    fn wake_worker(&self) {
        wake_worker_thread(&self.wakeup, &self.worker_thread);
    }

    pub fn status(&self) -> Result<VrOverlayStatus, String> {
        Ok(lock_unpoisoned(&self.status).clone())
    }

    pub fn open_ocr_bindings(&self) -> Result<(), String> {
        let status = self.status()?;
        if !cfg!(windows) || !status.hmd_present || !status.runtime_installed {
            return Err("SteamVR headset is unavailable".into());
        }
        self.update_control(|control| control.ocr_bindings = true)
    }

    pub fn update_dashboard(&self, view: DashboardViewModel) -> Result<(), String> {
        *lock_unpoisoned(&self.latest_dashboard) = Some(Arc::new(view));
        Ok(())
    }

    #[cfg(any(windows, linux_vr))]
    pub fn set_custom_font(&self, font: Option<String>) {
        if update_custom_font_slot(&self.custom_font, &self.custom_font_revision, font) {
            self.wake_worker();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        mut events: PresentationEventReceiver,
        mut config: watch::Receiver<CommittedConfigSnapshot>,
        mut overlay_override: watch::Receiver<VrOverlayVisibilityOverride>,
        features: watch::Receiver<vrcs_core::FeatureConfig>,
        ocr_service: Option<vrcs_core::ocr::VrOcrService>,
        vision_service: vrcs_core::vision::VisionService,
        ruby_service: Arc<vrcs_core::ruby::RubyService>,
    ) -> Result<(), String> {
        #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
        if let Some(live) = super::preview::mode() {
            if live {
                self.stop();
                let initial = resolve_overlay_config(
                    &config.borrow_and_update(),
                    &overlay_override.borrow_and_update(),
                );
                *lock_unpoisoned(&self.latest_config) = Some(initial);
                let latest_config = self.latest_config.clone();
                let config_bridge = tauri::async_runtime::spawn(async move {
                    loop {
                        let changed = tokio::select! {
                            res = config.changed() => res.is_ok(),
                            res = overlay_override.changed() => res.is_ok(),
                        };
                        if !changed {
                            break;
                        }
                        let next = resolve_overlay_config(
                            &config.borrow_and_update(),
                            &overlay_override.borrow_and_update(),
                        );
                        *lock_unpoisoned(&latest_config) = Some(next);
                    }
                });
                *lock_unpoisoned(&self.bridges) = vec![config_bridge];
            }
            return Ok(());
        }
        tracing::info!("Starting VR Overlay manager");
        self.stop();
        let mut ruby_revision_rx = ruby_service.subscribe_revision();
        self.latest_ruby_revision
            .store(*ruby_revision_rx.borrow(), Ordering::Release);
        let initial_config = resolve_overlay_config(
            &config.borrow_and_update(),
            &overlay_override.borrow_and_update(),
        );
        let mut last_applied_config = initial_config.clone();
        let (event_sender, event_receiver) = mpsc::sync_channel(EVENT_QUEUE_CAPACITY);
        let stopping = Arc::new(AtomicBool::new(false));
        *lock_unpoisoned(&self.stopping) = Some(stopping.clone());

        let app = self.app.clone();
        let status = self.status.clone();
        let pending_control = self.pending_control.clone();
        let latest_config = self.latest_config.clone();
        let latest_dashboard = self.latest_dashboard.clone();
        let latest_ruby_revision = self.latest_ruby_revision.clone();
        #[cfg(any(windows, linux_vr))]
        let worker_ruby_service = Arc::clone(&ruby_service);
        let bridge = self.bridge.clone();
        #[cfg(any(windows, linux_vr))]
        let custom_font = self.custom_font.clone();
        #[cfg(any(windows, linux_vr))]
        let custom_font_revision = self.custom_font_revision.clone();
        let wakeup = self.wakeup.clone();
        self.wakeup.store(false, Ordering::Release);
        let worker = std::thread::Builder::new()
            .name("vrcs-vr-overlay".into())
            .spawn(move || {
                worker::worker_loop(
                    app,
                    status,
                    event_receiver,
                    pending_control,
                    latest_config,
                    latest_dashboard,
                    latest_ruby_revision,
                    #[cfg(any(windows, linux_vr))]
                    worker_ruby_service,
                    bridge,
                    #[cfg(any(windows, linux_vr))]
                    custom_font,
                    #[cfg(any(windows, linux_vr))]
                    custom_font_revision,
                    stopping,
                    wakeup,
                    initial_config,
                    features,
                    ocr_service,
                    vision_service,
                )
            })
            .map_err(|error| format!("Failed to start VR Overlay thread: {error}"))?;
        *lock_unpoisoned(&self.worker_thread) = Some(worker.thread().clone());
        *lock_unpoisoned(&self.event_sender) = Some(event_sender.clone());
        *lock_unpoisoned(&self.worker) = Some(worker);

        let event_bridge = tauri::async_runtime::spawn(async move {
            let mut dropped = 0_u64;
            let mut last_warning = None;
            loop {
                match events.recv().await {
                    Ok(event) => match event_sender.try_send(event) {
                        Ok(()) => {}
                        Err(TrySendError::Full(_)) => {
                            dropped = dropped.saturating_add(1);
                            if last_warning
                                .is_none_or(|last: Instant| last.elapsed() >= DROP_WARNING_INTERVAL)
                            {
                                tracing::warn!(
                                    dropped,
                                    "VR Overlay dropped stale presentation events"
                                );
                                dropped = 0;
                                last_warning = Some(Instant::now());
                            }
                        }
                        Err(TrySendError::Disconnected(_)) => break,
                    },
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        tracing::warn!(count, "VR Overlay presentation events lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let latest_config = self.latest_config.clone();
        let wakeup = self.wakeup.clone();
        let worker_thread = self.worker_thread.clone();
        let config_bridge = tauri::async_runtime::spawn(async move {
            loop {
                let changed = tokio::select! {
                    res = config.changed() => res.is_ok(),
                    res = overlay_override.changed() => res.is_ok(),
                };
                if !changed {
                    break;
                }
                let next = resolve_overlay_config(
                    &config.borrow_and_update(),
                    &overlay_override.borrow_and_update(),
                );
                if next.0 == last_applied_config.0
                    && next.1.same_runtime_settings(&last_applied_config.1)
                {
                    continue;
                }
                last_applied_config = next.clone();
                *lock_unpoisoned(&latest_config) = Some(next);
                wake_worker_thread(&wakeup, &worker_thread);
            }
        });
        let latest_ruby_revision = self.latest_ruby_revision.clone();
        let wakeup_ruby = self.wakeup.clone();
        let worker_thread_ruby = self.worker_thread.clone();
        let ruby_bridge = tauri::async_runtime::spawn(async move {
            while ruby_revision_rx.changed().await.is_ok() {
                let rev = *ruby_revision_rx.borrow_and_update();
                latest_ruby_revision.store(rev, Ordering::Release);
                wake_worker_thread(&wakeup_ruby, &worker_thread_ruby);
            }
        });
        *lock_unpoisoned(&self.bridges) = vec![event_bridge, config_bridge, ruby_bridge];
        Ok(())
    }

    pub fn retry(&self) -> Result<(), String> {
        self.update_control(|control| control.retry = true)
    }

    pub fn place_dialogue(&self, mode: Mode) -> Result<(), String> {
        self.update_control(|control| control.placement_mode = Some(mode))
    }

    pub fn set_sample(&self, kind: SampleKind, visible: bool) -> Result<(), String> {
        self.update_control(|control| match kind {
            SampleKind::Headset => control.headset_sample = Some(visible),
            SampleKind::Wrist => control.wrist_sample = Some(visible),
        })
    }

    pub fn stop(&self) -> bool {
        for task in lock_unpoisoned(&self.bridges).drain(..) {
            task.abort();
        }
        if let Some(stopping) = lock_unpoisoned(&self.stopping).take() {
            stopping.store(true, Ordering::Release);
        }
        self.wake_worker();
        lock_unpoisoned(&self.event_sender).take();
        *lock_unpoisoned(&self.pending_control) = PendingControl::default();
        lock_unpoisoned(&self.latest_config).take();
        let worker = lock_unpoisoned(&self.worker).take();
        let mut stopped_cleanly = true;
        if let Some(worker) = worker {
            // A running OpenXR session can block the worker in `xrWaitFrame`
            // when the headset stops delivering frames. Give shutdown a brief
            // grace window so native host teardown runs after the worker exits,
            // without holding the caller hostage if the runtime stays hung.
            let timeout = Duration::from_secs(if cfg!(linux_vr) { 2 } else { 5 });
            let (done, wait) = mpsc::channel();
            let reaper = std::thread::Builder::new()
                .name("vrcs-vr-overlay-join".into())
                .spawn(move || {
                    if worker.join().is_err() {
                        tracing::warn!("VR Overlay thread panicked during shutdown");
                    }
                    let _ = done.send(());
                });
            match reaper {
                Ok(_) if wait.recv_timeout(timeout).is_err() => {
                    tracing::warn!("VR Overlay worker is blocked; detaching it");
                    stopped_cleanly = false;
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "VR Overlay join thread failed");
                    stopped_cleanly = false;
                }
            }
        }
        lock_unpoisoned(&self.worker_thread).take();
        stopped_cleanly
    }

    fn update_control(&self, update: impl FnOnce(&mut PendingControl)) -> Result<(), String> {
        let sender = lock_unpoisoned(&self.event_sender);
        if sender.is_none() {
            return Err("VR Overlay is waiting for Core startup".into());
        }
        let mut control = lock_unpoisoned(&self.pending_control);
        update(&mut control);
        drop(control);
        drop(sender);
        self.wake_worker();
        Ok(())
    }
}

fn wake_worker_thread(wakeup: &AtomicBool, worker_thread: &Mutex<Option<std::thread::Thread>>) {
    wakeup.store(true, Ordering::Release);
    if let Some(thread) = lock_unpoisoned(worker_thread).as_ref() {
        thread.unpark();
    }
}

pub(super) fn resource_error(
    resource: &mut ResourceStatus,
    code: &str,
    detail: String,
    global_detail: &mut Option<String>,
) {
    resource.state = ResourceState::Error;
    resource.last_error_code = Some(code.into());
    *global_detail = Some(detail);
}

#[cfg(any(windows, linux_vr))]
pub(super) fn wrist_error(status: &mut VrOverlayStatus, code: &str, detail: String) {
    status.wrist.state = ResourceState::Error;
    status.wrist.last_error_code = Some(code.into());
    status.last_error_detail = Some(detail);
}

pub(super) fn update_status(
    app: &AppHandle,
    shared: &Arc<Mutex<VrOverlayStatus>>,
    next: &VrOverlayStatus,
) {
    let changed = {
        let mut current = lock_unpoisoned(shared);
        if *current != *next {
            *current = next.clone();
            true
        } else {
            false
        }
    };
    if changed {
        let _ = app.emit(STATUS_EVENT, next);
    }
}

pub(super) fn unix_timestamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

fn resolve_overlay_config(
    snapshot: &CommittedConfigSnapshot,
    visibility_override: &VrOverlayVisibilityOverride,
) -> (VrOverlayConfig, VrOcrConfig) {
    (
        visibility_override.apply_to(snapshot.vr_overlay().clone()),
        snapshot.ocr().clone(),
    )
}

#[cfg(any(windows, linux_vr))]
fn update_custom_font_slot(
    slot: &Mutex<Option<String>>,
    revision: &AtomicU64,
    font: Option<String>,
) -> bool {
    let mut guard = lock_unpoisoned(slot);
    if *guard == font {
        return false;
    }
    *guard = font;
    revision.fetch_add(1, Ordering::Release);
    true
}
