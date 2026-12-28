use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::AppHandle;
#[cfg(windows)]
use tauri::Manager as _;
use tokio::sync::watch;
use vrcs_core::{PresentationEvent, VrOcrConfig, VrOverlayConfig};

use super::probe::{
    detach_for_reconnect, detach_to_waiting_runtime, is_openxr_session_end, reconnect_backoff,
    recover_from_panic,
};
#[cfg(any(windows, linux_vr))]
use super::state::SurfaceRuntimeState;
use super::state::{ConnectionState, DashboardRuntimeState, PresentationState, WorkerState};
use super::tick::tick;
use super::{
    BusinessClock, EVENT_QUEUE_CAPACITY, IDLE_DISABLED_INTERVAL, IDLE_WAITING_INTERVAL,
    PendingControl, RECONNECT_INTERVAL, ResourceState, RuntimeState, SURFACE_FRAME_INTERVAL,
    UPDATE_INTERVAL, VrOverlayStatus, lock_unpoisoned, unix_timestamp, update_status,
};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::backend::OverlayKind;
use crate::vr_overlay::backend::{Backend, BackendKind};
use crate::vr_overlay::bridge::BridgeCoordinator;
use crate::vr_overlay::dashboard::{DashboardState, DashboardViewModel};
use crate::vr_overlay::presentation::{HeadsetPresentation, WristPresentation};
use crate::vr_overlay::process::OpenVrSession;

#[allow(clippy::too_many_arguments)]
fn init_worker_state(
    app: &AppHandle,
    bridge: Arc<Mutex<BridgeCoordinator>>,
    config: (VrOverlayConfig, VrOcrConfig),
    ocr_service: Option<vrcs_core::ocr::VrOcrService>,
    vision_service: vrcs_core::vision::VisionService,
) -> WorkerState {
    #[cfg(all(not(windows), not(linux_vr)))]
    let _ = (app, ocr_service, vision_service);
    #[cfg(linux_vr)]
    let _ = (app, ocr_service, vision_service);
    #[cfg(windows)]
    let ocr_directory = app
        .path()
        .app_config_dir()
        .ok()
        .map(|path| path.join("steamvr-ocr"));
    #[cfg(windows)]
    let ocr = {
        let mut ocr = crate::vr_overlay::ocr_runtime::OcrRuntime::new(ocr_service, ocr_directory);
        ocr.vision.set_service(vision_service);
        ocr
    };
    let (config, ocr_config) = config;
    let (mut headset, mut wrist) = (HeadsetPresentation::default(), WristPresentation::default());
    // Send uncapped candidates: the overlay UI views share the desktop visibility
    // policy and apply player/history limits after filtering original text.
    headset.set_player_limit(Some(0));
    wrist.set_player_limit(Some(0));
    let now = Instant::now();
    WorkerState {
        #[cfg(any(windows, linux_vr))]
        surfaces: SurfaceRuntimeState {
            store: crate::vr_overlay::surface::SurfaceStore::default(),
            font_revision: 0,
            ui: crate::vr_overlay::ui_runtime::UiRuntime::new(bridge.clone()),
            edit_toolbar: crate::vr_overlay::surface::SurfaceRenderer::new(
                crate::vr_overlay::surface_protocol::SurfaceId::EditToolbar,
            ),
            headset: crate::vr_overlay::surface::SurfaceRenderer::new(
                crate::vr_overlay::surface_protocol::SurfaceId::Headset,
            ),
            player_audio: Default::default(),
            headset_cache: None,
            dialogue_cache: None,
            dormant: false,
        },
        bridge,
        config,
        ocr_config,
        conn: ConnectionState {
            selected_backend: None,
            backend: None,
            session: OpenVrSession::default(),
            next_reconnect: now,
            next_probe: now,
            probe_ready: false,
            probe_incompatibility: None,
            incompatible_openvr: None,
            xr_session_ready: false,
            xr_stall_count: 0,
            last_connect_error: None,
        },
        dashboard: DashboardRuntimeState {
            view: None,
            state: DashboardState::default(),
            #[cfg(any(windows, linux_vr))]
            surface: crate::vr_overlay::surface::SurfaceRenderer::new(
                crate::vr_overlay::surface_protocol::SurfaceId::Dashboard,
            ),
            #[cfg(any(windows, linux_vr))]
            pressed_key: None,
            #[cfg(any(windows, linux_vr))]
            repeat: None,
            retry_at: None,
            last_error: None,
        },
        presentation: PresentationState {
            caption_status: Default::default(),
            headset,
            wrist,
            headset_sample: false,
            wrist_sample: false,
            #[cfg(any(windows, linux_vr))]
            dialogue_policy: 1,
            #[cfg(any(windows, linux_vr))]
            config_revision: 0,
            #[cfg(any(windows, linux_vr))]
            dashboard_caption_revision: 0,
            #[cfg(windows)]
            player_progress: None,
        },
        #[cfg(linux_vr)]
        ocr_manifest: None,
        #[cfg(linux_vr)]
        last_input_error: None,
        #[cfg(windows)]
        ocr,
    }
}

fn shutdown_worker(
    app: &AppHandle,
    shared_status: &Arc<Mutex<VrOverlayStatus>>,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
) {
    status.state = RuntimeState::ShuttingDown;
    update_status(app, shared_status, status);
    #[cfg(any(windows, linux_vr))]
    state.surfaces.headset.stop(
        &mut state.surfaces.store,
        state.conn.backend.as_mut(),
        OverlayKind::Headset,
    );
    #[cfg(any(windows, linux_vr))]
    state.dashboard.surface.stop(
        &mut state.surfaces.store,
        state.conn.backend.as_mut(),
        OverlayKind::Dashboard,
    );
    #[cfg(any(windows, linux_vr))]
    state
        .surfaces
        .ui
        .stop_surfaces(&mut state.surfaces.store, state.conn.backend.as_mut());
    #[cfg(any(windows, linux_vr))]
    state.surfaces.edit_toolbar.stop(
        &mut state.surfaces.store,
        state.conn.backend.as_mut(),
        OverlayKind::EditToolbar,
    );
    #[cfg(any(windows, linux_vr))]
    state
        .surfaces
        .player_audio
        .stop_surfaces(&mut state.surfaces.store, state.conn.backend.as_mut());
    #[cfg(windows)]
    state
        .ocr
        .stop_surfaces(&mut state.surfaces.store, state.conn.backend.as_mut());
    if let Some(mut backend) = state.conn.backend.take() {
        backend.hide_all();
    }
}

fn drive_xr_begin_frame(
    app: &AppHandle,
    shared_status: &Arc<Mutex<VrOverlayStatus>>,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    xr_not_ready: &mut Option<Instant>,
) -> bool {
    match state
        .conn
        .backend
        .as_mut()
        .expect("XR backend checked")
        .begin_frame()
    {
        Ok(true) => {
            *xr_not_ready = None;
            if !state.conn.xr_session_ready {
                state.conn.xr_session_ready = true;
                state.conn.xr_stall_count = 0;
                state.conn.last_connect_error = None;
                status.state = RuntimeState::Ready;
                status.last_connected_at = Some(unix_timestamp());
                status.reconnect_attempt = 0;
                status.last_error_detail = None;
            }
            false
        }
        Ok(false) => {
            // `pump` can stay false while the runtime is STOPPING and
            // never deliver another frame. Detach instead of sleeping forever.
            let since = xr_not_ready.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_secs(2) {
                *xr_not_ready = None;
                if state.conn.xr_session_ready {
                    tracing::warn!("OpenXR session did not become ready; reconnecting");
                    detach_for_reconnect(
                        app,
                        state,
                        status,
                        "vr.openxr_session_stalled".into(),
                        true,
                    );
                } else {
                    state.conn.xr_stall_count = state.conn.xr_stall_count.saturating_add(1);
                    if state.conn.xr_stall_count == 1 {
                        tracing::info!(
                            "OpenXR session stayed idle before becoming ready; waiting for VR runtime"
                        );
                    }
                    let retry_delay = reconnect_backoff(state.conn.xr_stall_count);
                    detach_to_waiting_runtime(app, state, status, None, retry_delay);
                }
                update_status(app, shared_status, status);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
            true
        }
        Err(error) => {
            *xr_not_ready = None;
            if is_openxr_session_end(&error) {
                tracing::info!(%error, "OpenXR session ended; waiting for VR runtime");
                detach_to_waiting_runtime(app, state, status, None, RECONNECT_INTERVAL);
            } else {
                tracing::warn!(%error, "OpenXR frame wait failed");
                detach_for_reconnect(app, state, status, error, true);
            }
            update_status(app, shared_status, status);
            true
        }
    }
}

fn park_until_next_tick(
    state: &mut WorkerState,
    started: Instant,
    next_tick: Instant,
    #[cfg(any(windows, linux_vr))] next_pointer: &mut Instant,
) {
    #[cfg(not(any(windows, linux_vr)))]
    let _ = (state, started);
    #[cfg(not(any(windows, linux_vr)))]
    let wake = next_tick;
    #[cfg(any(windows, linux_vr))]
    let mut wake = next_tick;
    #[cfg(any(windows, linux_vr))]
    if (state.surfaces.ui.pointer_fast_tick() || state.surfaces.player_audio.active())
        && let Some(backend) = state.conn.backend.as_mut()
    {
        if started >= *next_pointer {
            backend.clear_tick_cache();
            if state.surfaces.player_audio.active() {
                state
                    .surfaces
                    .player_audio
                    .update_pointer(&mut state.surfaces.store, backend);
            } else {
                state
                    .surfaces
                    .ui
                    .update_pointer(&mut state.surfaces.store, backend);
            }
            *next_pointer = Instant::now() + backend.cursor_interval();
        }
        wake = wake.min(*next_pointer);
    }
    if let Some(delay) = wake.checked_duration_since(Instant::now()) {
        std::thread::park_timeout(delay);
    }
}

#[derive(Default)]
struct BusinessCommands {
    #[cfg(windows)]
    open_ocr_bindings: bool,
    #[cfg(any(windows, linux_vr))]
    placement_mode: Option<crate::vr_overlay::placement::Mode>,
}

fn apply_config_update(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    config: VrOverlayConfig,
    ocr_config: VrOcrConfig,
) {
    #[cfg(any(windows, linux_vr))]
    if state.config != config {
        state.presentation.config_revision = state.presentation.config_revision.wrapping_add(1);
    }
    #[cfg(any(windows, linux_vr))]
    if state.config.wrist != config.wrist
        || state.config.translation_display != config.translation_display
    {
        state.presentation.dialogue_policy += 1;
    }
    #[cfg(windows)]
    if !state.ocr_config.same_runtime_settings(&ocr_config)
        && !state.ocr.vision.visible()
        && !state.ocr.vision.busy()
    {
        state.ocr.clear();
    }
    state
        .presentation
        .wrist
        .set_max_entries(config.wrist.max_entries);
    state.presentation.headset.set_show_partials(
        config.headset.show_partials || config.headset.show_translation_partials,
    );
    state
        .presentation
        .wrist
        .set_show_partials(config.wrist.show_partials || config.wrist.show_translation_partials);
    if !config.enabled || !config.headset.enabled {
        state.presentation.headset_sample = false;
    }
    if !config.enabled || !config.wrist.enabled {
        state.presentation.wrist_sample = false;
    }
    let backend_changed = state.config.backend != config.backend;
    state.config = config;
    if backend_changed {
        if let Some(mut backend) = state.conn.backend.take() {
            backend.hide_all();
        }
        #[cfg(any(windows, linux_vr))]
        state.reset_ui();
        state.reset_headset();
        state.reset_dashboard();
        state.conn.next_reconnect = Instant::now();
        state.conn.next_probe = Instant::now();
        state.conn.probe_ready = false;
        state.conn.probe_incompatibility = None;
        state.conn.incompatible_openvr = None;
        state.conn.xr_session_ready = false;
        state.conn.xr_stall_count = 0;
        state.conn.last_connect_error = None;
        status.reconnect_attempt = 0;
        status.last_error_detail = None;
        state.conn.selected_backend = None;
    }
    state.ocr_config = ocr_config;
}

fn apply_business_updates(
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    latest_config: &Arc<Mutex<Option<(VrOverlayConfig, VrOcrConfig)>>>,
    latest_dashboard: &Arc<Mutex<Option<Arc<DashboardViewModel>>>>,
    pending_control: &Arc<Mutex<PendingControl>>,
    event_receiver: &Receiver<PresentationEvent>,
) -> BusinessCommands {
    if let Some((config, ocr_config)) = lock_unpoisoned(latest_config).take() {
        apply_config_update(state, status, config, ocr_config);
    }
    if let Some(view) = lock_unpoisoned(latest_dashboard).take()
        && state.dashboard.view.as_ref() != Some(&view)
    {
        #[cfg(any(windows, linux_vr))]
        if state.dashboard.view.as_ref().is_none_or(|previous| {
            previous.caption_visibility != view.caption_visibility
                || previous.max_visible_players != view.max_visible_players
        }) {
            state.presentation.dialogue_policy += 1;
        }
        #[cfg(any(windows, linux_vr))]
        if state.dashboard.view.as_ref().is_none_or(|previous| {
            previous.caption_visibility != view.caption_visibility
                || previous.max_visible_players != view.max_visible_players
                || previous.labels.captions != view.labels.captions
                || previous.labels.wrist_reader != view.labels.wrist_reader
        }) {
            state.presentation.dashboard_caption_revision = state
                .presentation
                .dashboard_caption_revision
                .wrapping_add(1);
        }
        #[cfg(windows)]
        {
            state.ocr.progress_labels = view.labels.ocr_progress.clone();
            state
                .ocr
                .set_reader_labels(view.labels.wrist_reader.clone());
        }
        state
            .presentation
            .caption_status
            .update(view.caption_notice.clone(), Instant::now());
        #[cfg(any(windows, linux_vr))]
        state.surfaces.store.set_locale(&view.locale);
        state.dashboard.state.update_view(&view);
        state.dashboard.view = Some(view);
    }
    let control = std::mem::take(&mut *lock_unpoisoned(pending_control));
    let commands = BusinessCommands {
        #[cfg(windows)]
        open_ocr_bindings: control.ocr_bindings,
        #[cfg(any(windows, linux_vr))]
        placement_mode: control.placement_mode,
    };
    if control.retry {
        if let Some(mut backend) = state.conn.backend.take() {
            backend.hide_all();
        }
        state.conn.selected_backend = None;
        #[cfg(windows)]
        {
            state.ocr.clear();
            state.reset_ui();
        }
        #[cfg(linux_vr)]
        state.reset_ui();
        state.reset_headset();
        state.reset_dashboard();
        state.conn.next_reconnect = Instant::now();
        state.conn.next_probe = Instant::now();
        state.conn.probe_ready = false;
        state.conn.probe_incompatibility = None;
        state.conn.incompatible_openvr = None;
        state.conn.xr_session_ready = false;
        state.conn.xr_stall_count = 0;
        state.conn.last_connect_error = None;
        status.reconnect_attempt = 0;
        status.last_error_detail = None;
    }
    if let Some(visible) = control.headset_sample {
        state.presentation.headset_sample = visible;
    }
    if let Some(visible) = control.wrist_sample {
        #[cfg(any(windows, linux_vr))]
        if state.presentation.wrist_sample != visible {
            state.presentation.dialogue_policy += 1;
        }
        state.presentation.wrist_sample = visible;
    }
    for event in event_receiver.try_iter().take(EVENT_QUEUE_CAPACITY) {
        let now = Instant::now();
        state
            .presentation
            .headset
            .apply(event.clone(), now, &state.config.headset);
        state
            .presentation
            .wrist
            .apply(event, now, &state.config.wrist);
    }
    commands
}

#[allow(clippy::too_many_arguments)]
fn finish_worker_tick(
    app: &AppHandle,
    shared_status: &Arc<Mutex<VrOverlayStatus>>,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
    business: bool,
    available: bool,
    features: &watch::Receiver<vrcs_core::FeatureConfig>,
    commands: BusinessCommands,
    started: Instant,
    next_tick: &mut Instant,
    business_clock: &mut BusinessClock,
    #[cfg(any(windows, linux_vr))] next_pointer: &mut Instant,
) {
    #[cfg(not(windows))]
    let _ = (available, features, commands);
    status.requested_backend = state.config.backend.clone();
    status.backend = state.conn.backend.as_ref().map(Backend::kind);
    #[cfg(windows)]
    if commands.open_ocr_bindings
        && available
        && (features.borrow().ocr || features.borrow().visual_question_answering)
    {
        state.ocr.clear();
        let result = state
            .conn
            .backend
            .as_mut()
            .ok_or("SteamVR is unavailable".to_string())
            .and_then(|backend| {
                backend.hide_ocr();
                backend.open_ocr_bindings()
            });
        if let Err(error) = result {
            state.ocr.status.last_error = Some(error);
        }
    }
    #[cfg(any(windows, linux_vr))]
    if state.conn.backend.is_some() || !state.surfaces.dormant {
        state.surfaces.headset.finish_tick(
            &mut state.surfaces.store,
            state.conn.backend.as_mut(),
            OverlayKind::Headset,
        );
        state.surfaces.edit_toolbar.finish_tick(
            &mut state.surfaces.store,
            state.conn.backend.as_mut(),
            OverlayKind::EditToolbar,
        );
        state
            .surfaces
            .ui
            .finish_surfaces(&mut state.surfaces.store, state.conn.backend.as_mut());
        state.dashboard.surface.finish_tick(
            &mut state.surfaces.store,
            state.conn.backend.as_mut(),
            OverlayKind::Dashboard,
        );
        state
            .surfaces
            .player_audio
            .finish_surfaces(&mut state.surfaces.store, state.conn.backend.as_mut());
        #[cfg(windows)]
        state
            .ocr
            .finish_surfaces(&mut state.surfaces.store, state.conn.backend.as_mut());
        state.surfaces.dormant = state.conn.backend.is_none();
    }
    if business {
        #[cfg(windows)]
        {
            status.ocr = state.ocr.status.clone();
        }
        update_status(app, shared_status, status);
        let ready = |resource: &ResourceState| {
            matches!(
                resource,
                ResourceState::ReadyHidden | ResourceState::Visible | ResourceState::Fading
            )
        };
        lock_unpoisoned(&state.bridge).set_overlay_effective(
            status.state == RuntimeState::Ready && ready(&status.wrist.state),
            status.state == RuntimeState::Ready && ready(&status.headset.state),
        );
    }
    #[cfg(any(windows, linux_vr))]
    let ui_active = state.conn.backend.is_some()
        && (state.surfaces.ui.fast_tick()
            || state.surfaces.player_audio.active()
            || state.surfaces.store.needs_fast_tick());
    #[cfg(windows)]
    let ui_active = ui_active || (state.conn.backend.is_some() && state.ocr.needs_fast_tick());
    #[cfg(not(any(windows, linux_vr)))]
    let ui_active = false;
    let interval = if state.conn.backend.is_none() {
        if status.state == RuntimeState::Disabled {
            IDLE_DISABLED_INTERVAL
        } else {
            IDLE_WAITING_INTERVAL
        }
    } else if status.dashboard.visible || ui_active {
        SURFACE_FRAME_INTERVAL
    } else {
        UPDATE_INTERVAL
    };
    if state.conn.backend.is_none() {
        *next_tick = started + interval;
        business_clock.0 = *next_tick;
    } else {
        *next_tick = (started + interval).min(business_clock.0);
    }
    #[cfg(any(windows, linux_vr))]
    if let Some(backend) = state.conn.backend.as_mut() {
        if state.surfaces.player_audio.active() {
            state.surfaces.player_audio.sync_cursor(backend);
        } else {
            state
                .surfaces
                .ui
                .sync_cursor(&mut state.surfaces.store, backend);
        }
        *next_pointer = Instant::now() + backend.cursor_interval();
    }
}

fn drive_xr_end_frame(
    app: &AppHandle,
    shared_status: &Arc<Mutex<VrOverlayStatus>>,
    state: &mut WorkerState,
    status: &mut VrOverlayStatus,
) {
    let accepted = match state.conn.backend.as_mut().map(Backend::end_frame) {
        Some(Ok(submitted)) => submitted,
        Some(Err(error)) => {
            if is_openxr_session_end(&error) {
                tracing::info!(%error, "OpenXR session ended; waiting for VR runtime");
                detach_to_waiting_runtime(app, state, status, None, RECONNECT_INTERVAL);
            } else {
                tracing::warn!(%error, "OpenXR frame submission failed");
                detach_for_reconnect(app, state, status, error, true);
            }
            update_status(app, shared_status, status);
            false
        }
        None => false,
    };
    #[cfg(not(any(windows, linux_vr)))]
    let _ = accepted;
    #[cfg(any(windows, linux_vr))]
    {
        state.surfaces.headset.confirm_frame(accepted);
        state.surfaces.edit_toolbar.confirm_frame(accepted);
        state.dashboard.surface.confirm_frame(accepted);
        state.surfaces.ui.confirm_frames(accepted);
        state.surfaces.player_audio.confirm_frames(accepted);
    }
}

// Keep the existing worker spawn boundary explicit.
#[allow(clippy::too_many_arguments)]
pub(super) fn worker_loop(
    app: AppHandle,
    shared_status: Arc<Mutex<VrOverlayStatus>>,
    event_receiver: Receiver<PresentationEvent>,
    pending_control: Arc<Mutex<PendingControl>>,
    latest_config: Arc<Mutex<Option<(VrOverlayConfig, VrOcrConfig)>>>,
    latest_dashboard: Arc<Mutex<Option<Arc<DashboardViewModel>>>>,
    latest_ruby_revision: Arc<AtomicU64>,
    #[cfg(any(windows, linux_vr))] ruby_service: Arc<vrcs_core::ruby::RubyService>,
    bridge: Arc<Mutex<BridgeCoordinator>>,
    #[cfg(any(windows, linux_vr))] custom_font: Arc<Mutex<Option<String>>>,
    #[cfg(any(windows, linux_vr))] custom_font_revision: Arc<AtomicU64>,
    stopping: Arc<AtomicBool>,
    wakeup: Arc<AtomicBool>,
    config: (VrOverlayConfig, VrOcrConfig),
    features: watch::Receiver<vrcs_core::FeatureConfig>,
    ocr_service: Option<vrcs_core::ocr::VrOcrService>,
    vision_service: vrcs_core::vision::VisionService,
) {
    let mut state = init_worker_state(&app, bridge, config, ocr_service, vision_service);
    #[cfg(any(windows, linux_vr))]
    state.surfaces.store.set_ruby_service(Some(ruby_service));
    let mut status = VrOverlayStatus::initial();
    status.requested_backend = state.config.backend.clone();
    let mut next_tick = Instant::now();
    let mut business_clock = BusinessClock(next_tick);
    let mut applied_ruby_revision = latest_ruby_revision.load(Ordering::Acquire);
    #[cfg(any(windows, linux_vr))]
    let mut next_pointer = Instant::now();
    let mut xr_not_ready: Option<Instant> = None;

    loop {
        let started = Instant::now();
        let woken = wakeup.swap(false, Ordering::Acquire);
        if stopping.load(Ordering::Acquire) {
            shutdown_worker(&app, &shared_status, &mut state, &mut status);
            break;
        }

        // Drive frames from the backend that is actually connected. A cached
        // preference can differ after a probe/connect fallback; using it here
        // would either leave the XR session unpumped or busy-spin OpenVR.
        let xr_driving = state
            .conn
            .backend
            .as_ref()
            .is_some_and(|backend| backend.kind() == BackendKind::OpenXr);
        if !xr_driving {
            xr_not_ready = None;
        }
        if xr_driving
            && drive_xr_begin_frame(
                &app,
                &shared_status,
                &mut state,
                &mut status,
                &mut xr_not_ready,
            )
        {
            continue;
        }

        if !xr_driving && !woken && started < next_tick {
            park_until_next_tick(
                &mut state,
                started,
                next_tick,
                #[cfg(any(windows, linux_vr))]
                &mut next_pointer,
            );
            continue;
        }

        #[cfg(any(windows, linux_vr))]
        {
            let revision = custom_font_revision.load(Ordering::Acquire);
            if revision != state.surfaces.font_revision {
                let font = lock_unpoisoned(&custom_font).clone();
                state.surfaces.store.set_custom_font(font);
                state.surfaces.font_revision = revision;
            }
        }

        let business = woken || business_clock.due(started);
        if woken {
            business_clock.0 = started + UPDATE_INTERVAL;
        }
        let commands = if business {
            let next_ruby_rev = latest_ruby_revision.load(Ordering::Acquire);
            if next_ruby_rev != applied_ruby_revision {
                applied_ruby_revision = next_ruby_rev;
                #[cfg(any(windows, linux_vr))]
                {
                    state.surfaces.store.notify_ruby_revision(next_ruby_rev);
                    state.presentation.config_revision =
                        state.presentation.config_revision.wrapping_add(1);
                    state.presentation.dialogue_policy =
                        state.presentation.dialogue_policy.wrapping_add(1);
                }
                #[cfg(windows)]
                state.ocr.invalidate_ruby();
            }
            apply_business_updates(
                &mut state,
                &mut status,
                &latest_config,
                &latest_dashboard,
                &pending_control,
                &event_receiver,
            )
        } else {
            BusinessCommands::default()
        };

        let available = features.borrow().vr_overlay;
        #[cfg(any(windows, linux_vr))]
        if let Some(mode) = commands.placement_mode
            && let Some(backend) = state.conn.backend.as_ref()
        {
            state.surfaces.ui.place(&app, backend, mode);
        }
        // The panic hook records details; keep the worker alive and reconnect.
        let ticked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tick(&app, &mut state, &mut status, available, business)
        }));
        if ticked.is_err() {
            recover_from_panic(&mut state, &mut status);
        }
        finish_worker_tick(
            &app,
            &shared_status,
            &mut state,
            &mut status,
            business,
            available,
            &features,
            commands,
            started,
            &mut next_tick,
            &mut business_clock,
            #[cfg(any(windows, linux_vr))]
            &mut next_pointer,
        );
        if xr_driving {
            drive_xr_end_frame(&app, &shared_status, &mut state, &mut status);
            continue;
        }
    }
}
