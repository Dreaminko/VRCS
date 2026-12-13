use super::{
    backend::{Backend, OverlayKind},
    ocr_capture::{CropTransform, StereoCapture, center_crop, dump_debug_capture},
    ocr_input::{InputActions, install_manifest},
    ocr_plane::{MAX_OCR_PLANES, OcrPresentation, PlaneRenderer, scene_texture_size},
    ocr_progress::{Feedback, ProgressLabels},
    ocr_selection::Selection,
    ocr_status::{OcrState, OcrStatus, OcrWristState, failure_code},
    ocr_wrist::Button,
    ocr_wrist::{Action, LaserEvent, Pointer, Reader, View},
    pose::{DeviceId, SpaceId},
    surface::{SurfaceHub, SurfaceRenderer, frame, render_ocr_result_direct},
    surface_protocol::{READER_DRAG_REGION, SurfaceId, SurfaceKey, SurfaceView},
    transform,
    vision_runtime::{VisionAnchor, VisionDrag, compute_vision_anchor, drag_hand_input},
};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Manager as _};
use tokio::sync::{mpsc, watch};
use vrcs_core::{
    VrOcrConfig, VrOcrDisplayMode,
    ocr::{
        BlockUpdate, OcrImage, OcrImageData, Phase, PipelineProgress, ScanConfiguration,
        ScanOutcome, ScanResult, ScanSummary, TextBlock, TranslatedBlock, VrOcrService,
        group_polygons, source_view,
    },
};

enum Update {
    Anchor(u64, Option<VisionAnchor>),
    Phase(u64, Phase),
    Geometry(u64, Box<super::ocr_plane::Geometry>),
    Finished(u64, Result<OcrFrame, String>),
}

struct OcrFrame {
    blocks: [Vec<TranslatedBlock>; 2],
    summary: ScanSummary,
}

struct CaptureMetadata {
    scene_pid: u32,
    origin: SpaceId,
    captured_at: std::time::Instant,
}

impl From<&StereoCapture> for CaptureMetadata {
    fn from(capture: &StereoCapture) -> Self {
        Self {
            scene_pid: capture.scene_pid,
            origin: capture.origin,
            captured_at: capture.captured_at,
        }
    }
}

struct ScanProgress {
    scan_id: u64,
    blocks: [Vec<TranslatedBlock>; 2],
    dirty: bool,
}

impl ScanProgress {
    fn new(scan_id: u64) -> Self {
        Self {
            scan_id,
            blocks: Default::default(),
            dirty: false,
        }
    }

    fn apply(&mut self, update: BlockUpdate) {
        if update.scan_id != self.scan_id || update.eye >= 2 {
            return;
        }
        let blocks = &mut self.blocks[update.eye];
        if let Some(block) = blocks
            .iter_mut()
            .find(|block| block.source.id == update.block.source.id)
        {
            *block = update.block;
        } else {
            blocks.push(update.block);
        }
        self.dirty = true;
    }
}

pub struct OcrRuntime {
    pub vision: super::vision_runtime::VisionRuntime,
    service: Option<VrOcrService>,
    directory: Option<PathBuf>,
    manifest: Option<PathBuf>,
    ui_events: Vec<LaserEvent>,
    ui_focus: bool,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    sender: mpsc::Sender<Update>,
    receiver: mpsc::Receiver<Update>,
    capture: Option<CaptureMetadata>,
    pending_capture: Option<std::time::Instant>,
    source_capture: Option<Arc<StereoCapture>>,
    plane_renderer: PlaneRenderer,
    last_progress: Option<std::time::Instant>,
    fallback_blocks: Vec<TranslatedBlock>,
    result_dirty: bool,
    result_presentations: Vec<OcrPresentation>,
    result_targets: [Option<Rc<RefCell<frame::Capture>>>; MAX_OCR_PLANES],
    result_hidden_since: Option<std::time::Instant>,
    result_version: u32,
    result_rendered_rev: u32,
    result_dark: bool,
    result_unplaced: Vec<usize>,
    debug_dumped: bool,
    selection_surface: SurfaceRenderer,
    summary: Option<ScanSummary>,
    progress: Option<Arc<Mutex<ScanProgress>>>,
    pipeline: Option<watch::Receiver<Option<PipelineProgress>>>,
    feedback: Option<Feedback>,
    pub progress_labels: ProgressLabels,
    reader_labels: super::wrist_labels::WristLabels,
    progress_surface: SurfaceRenderer,
    configuration: Option<Arc<ScanConfiguration>>,
    selecting: bool,
    selection: Option<Selection>,
    vision_frame_valid: bool,
    displayed_at: Option<std::time::Instant>,
    reader: Reader,
    wrist_eye: Option<usize>,
    wrist_view: Option<View>,
    wrist_buttons: Vec<Button>,
    wrist_pages: usize,
    wrist_pointer: Pointer,
    wrist_hovered: Option<Action>,
    reader_dirty: bool,
    reader_surface: SurfaceRenderer,
    reader_anchor: Option<VisionAnchor>,
    reader_anchor_ready: bool,
    reader_forced_wrist: bool,
    reader_drag: Option<VisionDrag>,
    head_pose: Option<[[f32; 4]; 3]>,
    encoder: Arc<tokio::sync::Semaphore>,
    local_detector_ready: Arc<AtomicBool>,
    local_detector_checked_at: Option<std::time::Instant>,
    pub blocks: [Vec<TranslatedBlock>; 2],
    pub status: OcrStatus,
}

impl OcrRuntime {
    pub fn new(service: Option<VrOcrService>, directory: Option<PathBuf>) -> Self {
        let (sender, receiver) = mpsc::channel(32);
        Self {
            vision: super::vision_runtime::VisionRuntime::new(),
            service,
            directory,
            manifest: None,
            ui_events: Vec::new(),
            ui_focus: false,
            task: None,
            sender,
            receiver,
            capture: None,
            pending_capture: None,
            source_capture: None,
            plane_renderer: PlaneRenderer::default(),
            last_progress: None,
            fallback_blocks: Vec::new(),
            result_dirty: false,
            result_presentations: Vec::new(),
            result_targets: std::array::from_fn(|_| None),
            result_hidden_since: None,
            result_version: 0,
            result_rendered_rev: 0,
            result_dark: false,
            result_unplaced: Vec::new(),
            debug_dumped: false,
            selection_surface: SurfaceRenderer::new(SurfaceId::OcrSelection),
            summary: None,
            progress: None,
            pipeline: None,
            feedback: None,
            progress_labels: ProgressLabels::default(),
            reader_labels: super::wrist_labels::WristLabels::default(),
            progress_surface: SurfaceRenderer::new(SurfaceId::OcrProgress),
            configuration: None,
            selecting: false,
            selection: None,
            vision_frame_valid: false,
            displayed_at: None,
            reader: Reader::default(),
            wrist_eye: None,
            wrist_view: None,
            wrist_buttons: Vec::new(),
            wrist_pages: 1,
            wrist_pointer: Pointer::default(),
            wrist_hovered: None,
            reader_dirty: false,
            reader_surface: SurfaceRenderer::new(SurfaceId::Reader),
            reader_anchor: None,
            reader_anchor_ready: false,
            reader_forced_wrist: false,
            reader_drag: None,
            head_pose: None,
            encoder: Arc::new(tokio::sync::Semaphore::new(1)),
            local_detector_ready: Arc::new(AtomicBool::new(false)),
            local_detector_checked_at: None,
            blocks: Default::default(),
            status: OcrStatus::default(),
        }
    }

    fn reading_blocks(&mut self, mode: VrOcrDisplayMode) -> Vec<TranslatedBlock> {
        if mode == VrOcrDisplayMode::Stereo {
            self.fallback_blocks.clone()
        } else {
            if self.wrist_eye.is_none() {
                self.wrist_eye = self
                    .blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, blocks)| !blocks.is_empty())
                    .max_by_key(|(_, blocks)| {
                        blocks
                            .iter()
                            .map(|block| block.source.text.len())
                            .sum::<usize>()
                    })
                    .map(|(eye, _)| eye);
            }
            self.wrist_eye
                .map(|eye| self.blocks[eye].clone())
                .unwrap_or_default()
        }
    }

    fn expired(&self, now: std::time::Instant, seconds: f32) -> bool {
        !self.reader.pinned
            && self.task.is_none()
            && self.reader_drag.is_none()
            && self.displayed_at.is_some_and(|started| {
                now.saturating_duration_since(started).as_secs_f32() > seconds
            })
    }

    fn reader_dragging(&self) -> bool {
        self.reader_drag.is_some()
    }

    fn effective_wrist_config(
        config: &VrOcrConfig,
        subtitle_wrist: &vrcs_core::VrOverlayWristConfig,
    ) -> vrcs_core::VrOcrWristConfig {
        let mut config_wrist = vrcs_core::VrOcrWristConfig::from(subtitle_wrist);
        if let Some(ocr_wrist) = &config.wrist {
            config_wrist.opacity = ocr_wrist.opacity;
            config_wrist.font_size_px = ocr_wrist.font_size_px;
        }
        config_wrist
    }

    fn reader_grab_start(
        &mut self,
        device: u32,
        controller: [[f32; 4]; 3],
        panel: [[f32; 4]; 3],
        origin: SpaceId,
        scene_pid: u32,
        width_m: f32,
    ) {
        if self.reader_drag.is_some() {
            return;
        }
        let (depth_m, stereo_measured) = self
            .reader_anchor
            .map_or((1.2, false), |a| (a.depth_m, a.stereo_measured));
        self.reader_drag = Some(VisionDrag {
            device,
            relative: transform::compose(transform::inverse(controller), panel),
            pose: panel,
            origin,
            scene_pid,
            width_m,
            depth_m,
            stereo_measured,
            last_tick: std::time::Instant::now(),
        });
    }

    fn reader_grab_move(
        &mut self,
        device: u32,
        controller: [[f32; 4]; 3],
        ray: Option<[[f32; 4]; 3]>,
        scroll_y: f32,
        dt_secs: f32,
    ) {
        if let Some(drag) = &mut self.reader_drag
            && drag.device == device
        {
            drag.update(controller, ray, scroll_y, dt_secs);
        }
    }

    fn reader_grab_release(&mut self, device: u32) {
        let Some(drag) = self.reader_drag.take_if(|d| d.device == device) else {
            return;
        };
        let follow_view = !self.reader_forced_wrist
            && self.reader_anchor.is_some_and(|anchor| anchor.follow_view);
        let head_relative = follow_view
            .then(|| {
                self.head_pose
                    .map(|head| transform::compose(transform::inverse(head), drag.pose))
            })
            .flatten();
        self.reader_anchor = Some(VisionAnchor {
            origin: drag.origin,
            scene_pid: drag.scene_pid,
            pose: drag.pose,
            width_m: drag.width_m,
            depth_m: drag.depth_m,
            stereo_measured: drag.stereo_measured,
            follow_view,
            head_relative,
        });
        self.reader_anchor_ready = true;
        self.reader_forced_wrist = false;
        self.reader_dirty = true;
        if self.displayed_at.is_some() {
            self.displayed_at = Some(std::time::Instant::now());
        }
    }

    pub fn set_reader_labels(&mut self, labels: super::wrist_labels::WristLabels) {
        if self.reader_labels != labels {
            self.reader_labels = labels.clone();
            self.wrist_view = None;
            self.vision.set_labels(labels);
        }
    }

    pub fn clear(&mut self) {
        self.vision.clear();
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.status.scan_id = self.status.scan_id.wrapping_add(1);
        self.capture = None;
        self.pending_capture = None;
        self.source_capture = None;
        self.plane_renderer = PlaneRenderer::default();
        self.last_progress = None;
        self.fallback_blocks.clear();
        self.result_dirty = false;
        self.result_presentations.clear();
        self.result_version = 0;
        self.result_rendered_rev = 0;
        self.result_unplaced.clear();
        self.debug_dumped = false;
        self.summary = None;
        self.progress = None;
        self.pipeline = None;
        self.feedback = None;
        self.status.progress = None;
        self.status.progress_error = None;
        self.configuration = None;
        self.selecting = false;
        self.selection = None;
        self.vision_frame_valid = false;
        self.displayed_at = None;
        self.reader = Reader::default();
        self.reader.sync(self.status.scan_id, &[]);
        self.wrist_eye = None;
        self.wrist_view = None;
        self.wrist_buttons.clear();
        self.wrist_pages = 1;
        self.wrist_pointer = Pointer::default();
        self.wrist_hovered = None;
        self.reader_dirty = true;
        self.reader_anchor = None;
        self.reader_anchor_ready = false;
        self.reader_forced_wrist = false;
        self.reader_drag = None;
        self.head_pose = None;
        self.blocks = Default::default();
        self.status.block_count = 0;
        self.status.layout_limited = false;
        self.status.completed_translations = 0;
        self.status.failed_translations = 0;
        self.status.timed_out = false;
        self.status.last_error_code = None;
        self.status.last_error = None;
        self.status.state = OcrState::Ready;
        self.status.wrist_state = OcrWristState::Hidden;
        self.status.wrist_error = None;
    }

    pub fn unavailable(&mut self, enabled: bool) {
        self.vision.clear();
        let state = if enabled {
            OcrState::WaitingVr
        } else {
            OcrState::Disabled
        };
        if self.status.state != state {
            self.clear();
        }
        if !enabled {
            self.result_targets = std::array::from_fn(|_| None);
            self.result_rendered_rev = 0;
            self.result_hidden_since = None;
        }
        self.status.state = state;
        self.status.controller_bound = false;
        self.status.gesture_available = false;
    }

    // Call after the previous OpenVR backend has released its submitted textures.
    pub fn finish_surfaces(&mut self, app: &AppHandle, mut backend: Option<&mut Backend>) {
        self.reader_surface
            .finish_tick(app, backend.as_deref_mut(), OverlayKind::OcrWrist);
        self.progress_surface
            .finish_tick(app, backend.as_deref_mut(), OverlayKind::OcrProgress);
        self.selection_surface
            .finish_tick(app, backend.as_deref_mut(), OverlayKind::OcrFrame);
        if self.result_targets.iter().any(Option::is_some)
            && self
                .result_hidden_since
                .is_some_and(|at| at.elapsed() >= std::time::Duration::from_secs(5))
        {
            if let Some(backend) = backend {
                backend.clear_ocr_results();
                backend.release_ocr_staging();
            }
            self.result_targets = std::array::from_fn(|_| None);
            self.result_rendered_rev = 0;
            self.result_hidden_since = None;
        }
    }

    pub fn stop_surfaces(&mut self, app: &AppHandle, mut backend: Option<&mut Backend>) {
        self.reader_surface
            .stop(app, backend.as_deref_mut(), OverlayKind::OcrWrist);
        self.progress_surface
            .stop(app, backend.as_deref_mut(), OverlayKind::OcrProgress);
        self.selection_surface
            .stop(app, backend.as_deref_mut(), OverlayKind::OcrFrame);
        if let Some(backend) = backend {
            backend.clear_ocr_results();
        }
        self.result_targets = std::array::from_fn(|_| None);
        self.result_rendered_rev = 0;
    }

    pub fn reset_surfaces(&mut self) {
        self.reader_surface.reset();
        self.progress_surface.reset();
        self.selection_surface.reset();
        self.result_targets = std::array::from_fn(|_| None);
        self.result_rendered_rev = 0;
    }

    fn invalidate(&mut self, config: &VrOcrConfig) {
        let feedback = self.feedback.take();
        // Otherwise a dropped frame is only visible as a wrist message.
        tracing::warn!(
            scan_id = self.status.scan_id,
            "VR OCR frame invalidated: source view changed"
        );
        self.clear();
        self.status.state = OcrState::Invalid;
        let now = std::time::Instant::now();
        let mut feedback = feedback
            .unwrap_or_else(|| Feedback::new(self.status.scan_id, source_view(config), now));
        feedback.results_changed();
        feedback.fail(OcrState::Invalid, "view_changed", now);
        self.feedback = Some(feedback);
        self.displayed_at = Some(now);
    }

    fn reject_disabled_request(&mut self, config: &VrOcrConfig, input: &InputActions) -> bool {
        let requested = self.selecting && input.frame_confirmed && input.frame.is_some();
        if config.enabled || !requested {
            return false;
        }
        self.clear();
        let now = std::time::Instant::now();
        self.status.state = OcrState::Disabled;
        self.status.last_error_code = Some("ocr_disabled".into());
        self.status.last_error =
            Some("OCR is disabled; enable OCR in Settings to scan text".into());
        let mut feedback = Feedback::new(self.status.scan_id, source_view(config), now);
        feedback.fail(OcrState::Disabled, "ocr_disabled", now);
        self.feedback = Some(feedback);
        self.displayed_at = Some(now);
        true
    }

    pub fn tick_with_cadence(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        config: &VrOcrConfig,
        wrist: &vrcs_core::VrOverlayWristConfig,
        player_progress: Option<&super::ocr_progress::ProgressView>,
        business: bool,
    ) {
        if self.pending_capture.is_none() && !self.vision.capturing() {
            backend.cancel_ocr_capture();
        }
        self.vision.poll_capture(backend);
        if business {
            self.vision.tick();
        }
        if self.capture.is_none() && !self.selecting {
            backend.hide_ocr();
        }
        if !config.enabled && !self.vision.enabled() {
            backend.hide_ocr();
            backend.reset(OverlayKind::OcrWrist);
            self.unavailable(false);
            backend.cancel_ocr_capture();
            if let Err(error) = self.update_feedback(app, backend, player_progress, business) {
                backend.reset(OverlayKind::OcrProgress);
                self.progress_surface.reset();
                self.status.progress_error = Some(error);
            }
            return;
        }
        let result = self
            .update(app, backend, config, wrist, business)
            .and_then(|_| {
                if self.update_result(app, backend, config, business)? {
                    let blocks = self.reading_blocks(config.display_mode);
                    self.reader.sync(self.status.scan_id, &blocks);
                    self.reader_dirty = true;
                }
                Ok(())
            });
        if let Err(error) = result {
            let feedback = self.feedback.take();
            // clear() bumps the scan id and drops the previous error, so read both first.
            let scan_id = self.status.scan_id;
            // A failure that persists across frames must not repeat once per poll.
            let repeated = self.status.last_error.as_deref() == Some(error.as_str());
            self.clear();
            backend.hide_ocr();
            let code = failure_code(&error);
            if !repeated {
                tracing::warn!(scan_id, code, %error, "VR OCR failed");
            }
            self.status.state = if code == "timeout" {
                OcrState::TimedOut
            } else {
                OcrState::Error
            };
            self.status.last_error = Some(error);
            self.status.last_error_code = Some(code.into());
            self.status.timed_out = code == "timeout";
            self.displayed_at = Some(std::time::Instant::now());
            let now = std::time::Instant::now();
            let mut feedback = feedback
                .unwrap_or_else(|| Feedback::new(self.status.scan_id, source_view(config), now));
            feedback.results_changed();
            feedback.fail(self.status.state, code, now);
            self.feedback = Some(feedback);
        }
        let wrist_result = if self.vision.visible() {
            self.wrist_view = None;
            self.vision
                .render_with_cadence(app, backend, &mut self.reader_surface, wrist, business)
                .map(|visible| {
                    self.status.wrist_state = if visible {
                        OcrWristState::Visible
                    } else {
                        OcrWristState::DeviceUnavailable
                    };
                    self.status.wrist_error = None;
                })
        } else {
            self.update_wrist(app, backend, config, wrist, business)
        };
        if let Err(error) = wrist_result {
            backend.reset(OverlayKind::OcrWrist);
            self.vision.invalidate_render();
            self.wrist_view = None;
            self.reader_drag = None;
            if self.status.wrist_error.as_deref() != Some(error.as_str()) {
                tracing::warn!(%error, "VR OCR result overlay unavailable");
            }
            self.status.wrist_state = OcrWristState::Error;
            self.status.wrist_error = Some(error);
        }
        if self.task.is_none()
            && self.summary.is_some()
            && let Some(feedback) = &mut self.feedback
        {
            let state = if self.status.timed_out {
                OcrState::TimedOut
            } else {
                self.status.state
            };
            feedback.finish(state, std::time::Instant::now());
        }
        if let Err(error) = self.update_feedback(app, backend, player_progress, business) {
            if self.status.progress_error.as_deref() != Some(error.as_str()) {
                tracing::warn!(error, "OCR progress overlay unavailable");
            }
            backend.reset(OverlayKind::OcrProgress);
            self.status.progress_error = Some(error);
        }
        if self.pending_capture.is_none() && !self.vision.capturing() {
            backend.cancel_ocr_capture();
        }
    }

    fn sync_pipeline(&mut self) {
        if let Some(receiver) = &mut self.pipeline {
            // The worker can close the channel before this tick; its final value is still valid.
            if let (Some(snapshot), Some(feedback)) =
                (receiver.borrow_and_update().clone(), &mut self.feedback)
            {
                feedback.apply(snapshot, std::time::Instant::now());
            }
        }
    }

    fn update_feedback(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        player_progress: Option<&super::ocr_progress::ProgressView>,
        business: bool,
    ) -> Result<(), String> {
        if !business {
            return self
                .progress_surface
                .refresh(app, backend, OverlayKind::OcrProgress, None)
                .and_then(|visible| {
                    if visible {
                        backend.show(OverlayKind::OcrProgress)
                    } else {
                        backend.hide(OverlayKind::OcrProgress);
                        Ok(())
                    }
                });
        }
        let now = std::time::Instant::now();
        self.status.progress = self
            .feedback
            .as_ref()
            .and_then(|feedback| feedback.view_with_labels(now, &self.progress_labels));
        let Some(view) = player_progress.or(self.status.progress.as_ref()) else {
            backend.hide(OverlayKind::OcrProgress);
            return Ok(());
        };
        if let Err(error) = backend.ensure_ocr_progress() {
            backend.reset(OverlayKind::OcrProgress);
            self.progress_surface.reset();
            return Err(error);
        }
        let dark = app
            .state::<super::runtime::Manager>()
            .controls
            .lock()
            .map(|hub| hub.dark())
            .unwrap_or(false);
        let visible = self.progress_surface.present(
            app,
            backend,
            OverlayKind::OcrProgress,
            SurfaceView::OcrProgress {
                dark,
                progress: Some(view.clone()),
            },
            None,
            None,
        )?;
        let shown = backend
            .set_opacity(OverlayKind::OcrProgress, 0.94)
            .and_then(|()| {
                if visible {
                    backend.show(OverlayKind::OcrProgress)
                } else {
                    backend.hide(OverlayKind::OcrProgress);
                    Ok(())
                }
            });
        if shown.is_err() {
            backend.reset(OverlayKind::OcrProgress);
            self.progress_surface.reset();
        }
        shown?;
        self.status.progress_error = None;
        Ok(())
    }

    fn update_wrist_pointer(&mut self, events: &[LaserEvent], focused: bool) -> bool {
        // Suppress scan/clear even if a complete click and focus loss arrive in the same tick.
        let reading_focus = focused || events.iter().any(|event| event.point().is_some());
        if self.status.wrist_state == OcrWristState::Visible {
            for event in events.iter().copied() {
                self.wrist_hovered = event.point().and_then(|[x, y]| {
                    self.wrist_buttons
                        .iter()
                        .find(|button| {
                            let [left, top, right, bottom] = button.bounds;
                            x >= left && x < right && y >= top && y < bottom
                        })
                        .map(|button| button.action)
                });
                if let Some(action) = self.wrist_pointer.event(event, self.wrist_hovered) {
                    tracing::info!(?action, "SteamVR OCR wrist button clicked");
                    self.reading_action(action);
                    if action == Action::Close {
                        break;
                    }
                }
            }
        }
        if !focused || self.status.wrist_state != OcrWristState::Visible {
            self.wrist_pointer = Pointer::default();
            self.wrist_hovered = None;
        }
        reading_focus
    }

    fn handle_reader_pointer(
        &mut self,
        events: &[LaserEvent],
        focused: bool,
        backend: &Backend,
        config: &VrOcrConfig,
        subtitle_wrist: &vrcs_core::VrOverlayWristConfig,
    ) -> bool {
        self.head_pose = backend.ocr_tracking().ok().map(|t| t.0);
        if let Some(device) = self.reader_drag.as_ref().map(|d| d.device) {
            if let Some(ctrl) = backend.controller_pose(DeviceId(device)) {
                let (ray, scroll_y) = drag_hand_input(backend, device, ctrl.space);
                let dt = self
                    .reader_drag
                    .as_mut()
                    .map_or(0.0, |drag| drag.take_dt(std::time::Instant::now()));
                self.reader_grab_move(device, ctrl.pose, ray, scroll_y, dt);
            } else {
                self.reader_drag = None;
                self.reader_dirty = true;
            }
        }
        let mut pointer_events = Vec::with_capacity(events.len());
        for event in events.iter().copied() {
            match event {
                LaserEvent::Grab { device } => {
                    if self.status.wrist_state == OcrWristState::Visible
                        && let (Ok((_, pid, origin)), Some(ctrl)) = (
                            backend.ocr_tracking(),
                            backend.controller_pose(DeviceId(device)),
                        )
                    {
                        let current = (!self.reader_forced_wrist)
                            .then_some(self.reader_anchor)
                            .flatten();
                        let wrist_cfg =
                            Self::effective_wrist_config(config, subtitle_wrist).overlay_config();
                        if let Some((panel, width_m)) = current
                            .filter(|a| a.scene_pid == pid && a.origin == origin)
                            .map(|a| (a.pose, a.width_m))
                            .or_else(|| {
                                backend
                                    .wrist_pose(&wrist_cfg)
                                    .map(|pose| (pose, wrist_cfg.width_m))
                            })
                        {
                            self.reader_grab_start(device, ctrl.pose, panel, origin, pid, width_m);
                            self.reader_dirty = true;
                        }
                    }
                }
                LaserEvent::Release { device } => self.reader_grab_release(device),
                LaserEvent::Cancel { device } => {
                    if self.reader_drag.take_if(|d| d.device == device).is_some() {
                        self.reader_dirty = true;
                    }
                }
                _ => pointer_events.push(event),
            }
        }
        let reading_focus =
            self.update_wrist_pointer(&pointer_events, focused || self.reader_dragging());
        reading_focus || self.reader_dragging()
    }

    pub fn prepare_input(&mut self, backend: &mut Backend) -> Result<(), String> {
        if self.manifest.is_none() {
            self.manifest = Some(install_manifest(
                self.directory
                    .as_deref()
                    .ok_or("SteamVR input directory unavailable")?,
            )?);
        }
        backend.update_ocr_input(self.manifest.as_deref().ok_or("OCR manifest unavailable")?)?;
        Ok(())
    }

    pub fn pointer_input(&mut self, events: Vec<LaserEvent>, focused: bool) {
        self.ui_events = events;
        self.ui_focus = focused;
    }

    pub fn owns_input(&self) -> bool {
        self.selecting
    }

    pub fn needs_fast_tick(&self) -> bool {
        self.selecting
            || self.vision.busy()
            || self.vision.needs_fast_tick()
            || self.reader_drag.is_some()
            || (!self.reader_forced_wrist && self.reader_anchor.is_some_and(|a| a.follow_view))
            || self.pending_capture.is_some()
    }

    pub fn input_revision(&self) -> u64 {
        if self.vision.visible() {
            self.vision.input_revision()
        } else {
            super::ocr_wrist::input_revision(self.wrist_view.as_ref(), self.status.scan_id)
        }
    }

    fn update(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        config: &VrOcrConfig,
        wrist: &vrcs_core::VrOverlayWristConfig,
        business: bool,
    ) -> Result<(), String> {
        let events = std::mem::take(&mut self.ui_events);
        let focused = self.ui_focus;
        let reading_focus = if self.vision.visible() {
            self.vision.pointer(&events, focused, backend, wrist);
            focused || self.vision.dragging() || events.iter().any(|event| event.point().is_some())
        } else {
            self.handle_reader_pointer(&events, focused, backend, config, wrist)
        };
        if !business
            && !focused
            && !self.selecting
            && !self.vision.busy()
            && !self.vision.dragging()
            && !self.reader_dragging()
            && self.pending_capture.is_none()
            && !events.iter().any(|e| !matches!(e, LaserEvent::Leave))
        {
            if self.expired(std::time::Instant::now(), config.display_seconds) {
                self.clear();
                backend.hide_ocr();
            }
            return Ok(());
        }
        if business
            && config.use_vision_model
            && config.display_mode == VrOcrDisplayMode::Stereo
            && self
                .local_detector_checked_at
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(5))
            && let Some(service) = self.service.clone()
        {
            self.local_detector_checked_at = Some(std::time::Instant::now());
            let flag = self.local_detector_ready.clone();
            tauri::async_runtime::spawn(async move {
                flag.store(service.has_local_detector().await, Ordering::Release);
            });
        }
        let input = backend.ocr_input(
            config.hand_gesture_enabled,
            reading_focus,
            self.vision.enabled(),
        )?;
        if input.cancel {
            self.clear();
            backend.hide_ocr();
            return Ok(());
        }
        self.vision.trigger(&input.vision_trigger);
        if self.vision.busy() {
            backend.freeze_ocr_frame();
            // The image and audio window are frozen. Grip release cannot cancel them.
            return Ok(());
        }
        for action in input.navigation.iter().copied() {
            self.reading_action(action);
        }
        self.status.controller_bound = input.available;
        self.status.gesture_available = input.gesture_available;
        if input.clear && !(self.vision.enabled() && self.selecting && self.vision_frame_valid) {
            self.clear();
            backend.freeze_ocr_frame();
            backend.hide_ocr();
            return Ok(());
        }
        if self.expired(std::time::Instant::now(), config.display_seconds) {
            self.clear();
            backend.hide_ocr();
        }
        if let Some(capture) = &self.capture {
            let configuration_valid = !business
                || self.configuration.as_deref().is_some_and(|snapshot| {
                    self.service
                        .as_ref()
                        .is_some_and(|service| service.configuration_matches(snapshot))
                });
            let valid = backend
                .ocr_tracking()
                .is_ok_and(|(pose, pid, origin)| tracking_valid(capture, pose, pid, origin));
            if !configuration_valid {
                self.clear();
                backend.hide_ocr();
            } else if !valid {
                self.invalidate(config);
                backend.hide_ocr();
            }
        }
        if input.frame_cancelled && self.selecting {
            self.clear();
            backend.hide_ocr();
            return Ok(());
        }
        if self.reject_disabled_request(config, &input) {
            backend.freeze_ocr_frame();
            backend.hide_ocr();
            return Ok(());
        }
        let mut capture_requested = false;
        if let Some(frame) = input
            .frame
            .as_ref()
            .filter(|_| self.pending_capture.is_none())
        {
            let was_selecting = self.selecting;
            self.vision_frame_valid = false;
            if !self.selecting {
                self.clear();
                backend.hide_ocr();
                self.selecting = true;
            }
            let (eyes, pid, origin) = backend.ocr_view()?;
            if frame.origin != origin
                || self.selection.as_ref().is_some_and(|selection| {
                    selection.scene_pid != pid || selection.origin != origin
                })
            {
                self.invalidate(config);
                backend.hide_ocr();
                return Ok(());
            }
            let selection = if let Some(selection) = &self.selection {
                if input.frame_confirming || input.frame_confirmed {
                    Some(selection.clone())
                } else {
                    selection.with_corners(frame.corners).or_else(|| {
                        Selection::from_corners(frame.corners, frame.head_pose, pid, origin)
                    })
                }
            } else {
                Selection::from_corners(frame.corners, frame.head_pose, pid, origin)
            };
            let Some(selection) = selection else {
                // The hands can pass through the same row while the user adjusts the diagonal.
                // Keep the initial axes while the current frame is degenerate.
                backend.hide_ocr();
                self.status.state = OcrState::Selecting;
                if input.frame_confirmed {
                    self.invalidate(config);
                }
                return Ok(());
            };
            let left_visible = selection.crop_bounds(&eyes[0]).is_some();
            let stereo_ocr = config.enabled
                && config.display_mode == VrOcrDisplayMode::Stereo
                && (!config.use_vision_model || self.local_detector_ready.load(Ordering::Acquire));
            let ocr_visible = if stereo_ocr {
                eyes.iter().all(|eye| selection.crop_bounds(eye).is_some())
            } else {
                left_visible
            };
            let visible =
                (self.vision.enabled() && left_visible) || (config.enabled && ocr_visible);
            self.selection = Some(selection);
            self.vision_frame_valid = left_visible;
            // Hide an off-screen preview without ending the frame session.
            if !visible {
                backend.hide_ocr();
                self.status.state = OcrState::Selecting;
                if input.frame_confirmed {
                    self.invalidate(config);
                }
                return Ok(());
            }
            if was_selecting
                && self.vision.enabled()
                && input.vision_trigger.pressed
                && !reading_focus
            {
                let selection = self.selection.clone().ok_or("Invalid visual frame")?;
                self.clear();
                backend.hide_ocr();
                backend.freeze_ocr_frame();
                self.vision.begin(backend, &selection);
                return Ok(());
            }
            if was_selecting && input.frame_confirmed && config.enabled {
                if !ocr_visible {
                    self.invalidate(config);
                    backend.hide_ocr();
                    return Ok(());
                }
                self.selecting = false;
                backend.hide_ocr();
                self.status.state = OcrState::Capturing;
                capture_requested = true;
            } else {
                self.status.state = OcrState::Selecting;
                let plane = self
                    .selection
                    .as_ref()
                    .ok_or("Invalid OCR frame position")?
                    .preview();
                backend.ensure_ocr_plane(OverlayKind::OcrFrame, &plane, origin)?;
                let dark = app
                    .state::<super::runtime::Manager>()
                    .controls
                    .lock()
                    .map(|hub| hub.dark())
                    .unwrap_or(false);
                let ready = self.selection_surface.present(
                    app,
                    backend,
                    OverlayKind::OcrFrame,
                    SurfaceView::OcrSelection { dark },
                    None,
                    None,
                )?;
                backend.set_opacity(OverlayKind::OcrFrame, 1.)?;
                if ready {
                    backend.show(OverlayKind::OcrFrame)?;
                } else {
                    backend.hide(OverlayKind::OcrFrame);
                }
            }
        }
        if capture_requested {
            backend.hide(OverlayKind::OcrProgress);
            let started = std::time::Instant::now();
            let capture_mode =
                if config.display_mode == VrOcrDisplayMode::Stereo || self.selection.is_some() {
                    VrOcrDisplayMode::Stereo
                } else {
                    VrOcrDisplayMode::Wrist
                };
            let capture_config = VrOcrConfig {
                display_mode: capture_mode,
                ..config.clone()
            };
            backend.begin_ocr_capture(&capture_config, self.selection.as_ref())?;
            self.pending_capture = Some(started);
        }
        if let Some(started) = self.pending_capture {
            if !self.service.as_ref().is_some_and(|service| {
                service
                    .configuration()
                    .is_ok_and(|settings| settings.ocr() == config)
            }) {
                return Err("OCR configuration changed".into());
            }
            let Some(capture) = backend.poll_ocr_capture()? else {
                return Ok(());
            };
            self.pending_capture = None;
            let capture = Arc::new(capture);
            if self.selection.as_ref().is_some_and(|selection| {
                selection.scene_pid != capture.scene_pid || selection.origin != capture.origin
            }) {
                return Err("OCR scene changed before capture".into());
            }
            tracing::info!(
                scan_id = self.status.scan_id,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "OCR captured"
            );
            self.start(capture, config)?;
        }
        if !business {
            return Ok(());
        }
        self.sync_pipeline();
        while let Some(update) = self.next_current_update() {
            match update {
                Update::Anchor(id, anchor) if id == self.status.scan_id => {
                    self.reader_anchor = anchor;
                    self.reader_anchor_ready = true;
                    self.reader_dirty = true;
                }
                Update::Phase(id, phase) if id == self.status.scan_id => {
                    self.status.state = match phase {
                        Phase::WaitingWorker => OcrState::Recognizing,
                        Phase::LoadingModel => OcrState::LoadingModel,
                        Phase::Recognizing => OcrState::Recognizing,
                        Phase::Translating => OcrState::Translating,
                    }
                }
                Update::Geometry(id, geometry) if id == self.status.scan_id => {
                    self.plane_renderer.set_geometry(*geometry);
                }
                Update::Finished(id, result) if id == self.status.scan_id => {
                    self.sync_pipeline();
                    self.finish_frame(result?);
                }
                _ => {}
            }
        }
        self.sync_progress();
        if self.capture.is_none()
            && self.status.last_error.is_none()
            && self.status.last_error_code.is_none()
            && matches!(
                self.status.state,
                OcrState::Ready | OcrState::Disabled | OcrState::WaitingVr | OcrState::Unbound
            )
        {
            self.status.state = if input.available {
                OcrState::Ready
            } else {
                OcrState::Unbound
            };
        }
        Ok(())
    }

    fn finish_frame(&mut self, frame: OcrFrame) {
        self.task = None;
        self.progress = None;
        self.pipeline = None;
        if let Some(feedback) = &mut self.feedback {
            feedback.results_changed();
        }
        self.blocks = frame.blocks;
        self.summary = Some(frame.summary.clone());
        self.result_dirty = true;
        self.status.layout_limited = false;
        self.status.block_count = self.blocks.iter().map(Vec::len).max().unwrap_or(0);
        let visible = !self.wrist_texts().is_empty();
        self.complete_status(&frame.summary, visible);
        self.displayed_at = Some(std::time::Instant::now());
        if !visible {
            self.capture = None;
            self.configuration = None;
        }
    }

    fn reading_action(&mut self, action: Action) {
        if self.vision.visible() {
            self.vision.action(action);
            return;
        }
        self.reader_dirty = true;
        if action == Action::Close {
            self.clear();
            return;
        }
        match action {
            Action::AnchorWrist => {
                self.reader_drag = None;
                self.reader_forced_wrist = true;
                if let Some(anchor) = &mut self.reader_anchor {
                    anchor.follow_view = false;
                    anchor.head_relative = None;
                }
            }
            Action::ToggleFollowView => {
                if !self.reader_forced_wrist
                    && let Some(anchor) = &mut self.reader_anchor
                {
                    anchor.follow_view = !anchor.follow_view;
                    anchor.head_relative = if anchor.follow_view {
                        self.head_pose
                            .map(|head| transform::compose(transform::inverse(head), anchor.pose))
                    } else {
                        None
                    };
                }
            }
            _ => self.reader.act(action, self.wrist_pages),
        }
        if self.displayed_at.is_some() {
            self.displayed_at = Some(std::time::Instant::now());
        }
    }

    fn place_reader(
        &mut self,
        backend: &mut Backend,
        config_wrist: &vrcs_core::VrOcrWristConfig,
        waiting_anchor: bool,
    ) -> Result<bool, String> {
        let placed_world = if let Some(drag) = &self.reader_drag {
            backend.ensure_ocr_wrist_world(drag.origin, drag.pose, drag.width_m, true)?;
            true
        } else if !self.reader_forced_wrist
            && let Some(anchor) = &mut self.reader_anchor
        {
            if let Ok((head, pid, origin)) = backend.ocr_tracking()
                && pid == anchor.scene_pid
                && origin == anchor.origin
            {
                self.head_pose = Some(head);
                if anchor.follow_view {
                    anchor.head_relative = anchor.head_relative.or_else(|| {
                        Some(transform::compose(transform::inverse(head), anchor.pose))
                    });
                    if let Some(rel) = anchor.head_relative {
                        anchor.pose = transform::compose(head, rel);
                    }
                }
                backend.ensure_ocr_wrist_world(anchor.origin, anchor.pose, anchor.width_m, true)?;
                true
            } else {
                self.reader_anchor = None;
                self.reader_dirty = true;
                false
            }
        } else {
            false
        };
        if !placed_world {
            if waiting_anchor {
                return Ok(false);
            }
            if !backend.ensure_ocr_wrist(config_wrist, true)?.available {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn update_wrist(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        config: &VrOcrConfig,
        subtitle_wrist: &vrcs_core::VrOverlayWristConfig,
        business: bool,
    ) -> Result<(), String> {
        let config_wrist = Self::effective_wrist_config(config, subtitle_wrist);
        if !business && !self.reader_dirty {
            if self.wrist_view.is_none() {
                backend.hide(OverlayKind::OcrWrist);
                self.status.wrist_state = OcrWristState::Hidden;
                return Ok(());
            }
            if !self.place_reader(backend, &config_wrist, false)? {
                backend.hide(OverlayKind::OcrWrist);
                self.status.wrist_state = OcrWristState::DeviceUnavailable;
                self.status.wrist_error = None;
                return Ok(());
            }
            backend.set_opacity(OverlayKind::OcrWrist, config_wrist.opacity)?;
            let hovered = super::surface_protocol::reader_hover(self.wrist_hovered);
            let pressed = self.reader_drag.is_some().then_some(READER_DRAG_REGION);
            let visible = self.reader_surface.refresh(
                app,
                backend,
                OverlayKind::OcrWrist,
                Some((hovered, pressed, None)),
            )?;
            self.status.wrist_state = if visible {
                OcrWristState::Visible
            } else {
                OcrWristState::Hidden
            };
            if visible {
                backend.show(OverlayKind::OcrWrist)
            } else {
                backend.hide(OverlayKind::OcrWrist);
                Ok(())
            }
        } else {
            self.reader_dirty = false;
            let mut view = self.reader.view_with_labels(
                self.status.state,
                source_view(config),
                config.display_mode == VrOcrDisplayMode::Stereo,
                &self.reader_labels,
            );
            let visible = match config.display_mode {
                VrOcrDisplayMode::Stereo => view.block_count > 0,
                VrOcrDisplayMode::Wrist => {
                    view.block_count > 0
                        || matches!(
                            self.status.state,
                            OcrState::LoadingModel
                                | OcrState::Recognizing
                                | OcrState::Translating
                                | OcrState::NoText
                                | OcrState::LowConfidence
                                | OcrState::Error
                                | OcrState::TimedOut
                        )
                }
            };
            if !visible {
                self.reader_drag = None;
                backend.reset(OverlayKind::OcrWrist);
                self.wrist_view = None;
                self.status.wrist_state = OcrWristState::Hidden;
                self.status.wrist_error = None;
                return Ok(());
            }
            let waiting_anchor =
                !self.reader_forced_wrist && !self.reader_anchor_ready && self.task.is_some();
            if !self.place_reader(backend, &config_wrist, waiting_anchor)? {
                backend.hide(OverlayKind::OcrWrist);
                self.status.wrist_state = if waiting_anchor {
                    OcrWristState::Hidden
                } else {
                    OcrWristState::DeviceUnavailable
                };
                self.status.wrist_error = None;
                return Ok(());
            }
            if self.reader_drag.is_some() {
                if let Some(prev) = &self.wrist_view {
                    view.world_anchored = prev.world_anchored;
                    view.follow_view = prev.follow_view;
                }
            } else {
                view.world_anchored = !self.reader_forced_wrist && self.reader_anchor.is_some();
                view.follow_view = !self.reader_forced_wrist
                    && self.reader_anchor.is_some_and(|anchor| anchor.follow_view);
            }
            view.hovered = self.wrist_hovered;
            let has_blocks = view.block_count > 0;
            let hovered = super::surface_protocol::reader_hover(view.hovered);
            let pressed = self.reader_drag.is_some().then_some(READER_DRAG_REGION);
            let mut reader = view.clone();
            reader.hovered = None;
            let dark = app
                .state::<super::runtime::Manager>()
                .controls
                .lock()
                .map(|hub| hub.dark())
                .unwrap_or(false);
            let visible = self.reader_surface.present(
                app,
                backend,
                OverlayKind::OcrWrist,
                SurfaceView::Reader {
                    dark,
                    labels: self.reader_labels.clone(),
                    reader,
                    font_size: config_wrist.font_size_px,
                    opacity: config.background_opacity,
                },
                hovered,
                pressed,
            )?;
            self.wrist_buttons.clear();
            if let Some(layout) = app.state::<SurfaceHub>().layout(SurfaceId::Reader) {
                self.reader.clamp_page(layout.page_count);
                self.wrist_pages = layout.page_count;
                self.wrist_buttons = layout.reader_buttons();
                self.wrist_view = Some(view);
            }
            backend.set_opacity(OverlayKind::OcrWrist, config_wrist.opacity)?;
            if !visible {
                backend.hide(OverlayKind::OcrWrist);
                self.status.wrist_state = OcrWristState::Hidden;
                return Ok(());
            }
            backend.show(OverlayKind::OcrWrist)?;
            if has_blocks && let Some(feedback) = &mut self.feedback {
                feedback.displayed();
            }
            self.status.wrist_state = OcrWristState::Visible;
            self.status.wrist_error = None;
            Ok(())
        }
    }

    fn sync_progress(&mut self) {
        let Some(progress) = &self.progress else {
            return;
        };
        let mut progress = progress.lock().expect("ocr progress lock");
        let first_update = self.blocks[0].is_empty() && !progress.blocks[0].is_empty();
        if self
            .last_progress
            .is_some_and(|last| last.elapsed() < std::time::Duration::from_millis(100))
            && !first_update
        {
            return;
        }
        if self.capture.is_some() && progress.scan_id == self.status.scan_id && progress.dirty {
            self.blocks = progress.blocks.clone();
            self.last_progress = Some(std::time::Instant::now());
            self.result_dirty = true;
            progress.dirty = false;
            self.status.block_count = self.blocks.iter().map(Vec::len).max().unwrap_or(0);
        }
    }

    fn next_current_update(&mut self) -> Option<Update> {
        while let Ok(update) = self.receiver.try_recv() {
            let id = match &update {
                Update::Anchor(id, _)
                | Update::Phase(id, _)
                | Update::Geometry(id, _)
                | Update::Finished(id, _) => *id,
            };
            if id == self.status.scan_id && self.capture.is_some() {
                return Some(update);
            }
        }
        None
    }

    fn result_frame(&mut self, config: &VrOcrConfig) -> Result<Vec<OcrPresentation>, String> {
        self.fallback_blocks.clear();
        if config.display_mode != VrOcrDisplayMode::Stereo || self.blocks[0].is_empty() {
            return Ok(Vec::new());
        }
        let result = if let Some(capture) = &self.source_capture {
            if capture.eyes.len() >= 2 {
                let eyes_arr: &[super::ocr_capture::EyeCapture; 2] = capture
                    .eyes
                    .as_slice()
                    .try_into()
                    .map_err(|_| "Missing stereo capture")?;
                let (presentations, fallback, diagnostics) = self.plane_renderer.render(
                    eyes_arr,
                    &self.blocks[0],
                    config.background_opacity,
                    source_view(config),
                )?;
                if !self.debug_dumped {
                    self.debug_dumped = true;
                    tracing::debug!(
                        scan_id = self.status.scan_id,
                        planes = presentations.len(),
                        samples = diagnostics.total_samples,
                        matched = diagnostics.total_matched,
                        vertical_residual_px = diagnostics.vertical_residual_median_px,
                        "VR OCR stereo plane fit"
                    );
                    dump_debug_capture(
                        self.status.scan_id,
                        capture,
                        diagnostics.vertical_residual_median_px,
                        presentations.len(),
                        self.blocks[0].len(),
                    );
                }
                Some((presentations, fallback))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((planes, fallback)) = result {
            self.fallback_blocks = fallback;
            Ok(planes)
        } else {
            self.fallback_blocks = self.preferred_blocks().to_vec();
            Ok(Vec::new())
        }
    }

    fn apply_result_unplaced(&mut self, unplaced: &[usize]) -> bool {
        if self.result_unplaced == unplaced {
            return false;
        }
        let placed_blocks: Vec<&TranslatedBlock> = self
            .result_presentations
            .iter()
            .flat_map(|p| p.blocks.iter())
            .collect();
        self.fallback_blocks.retain(|block| {
            !placed_blocks
                .iter()
                .any(|placed| placed.source.id == block.source.id)
        });
        self.fallback_blocks.extend(
            placed_blocks
                .into_iter()
                .filter(|block| unplaced.contains(&block.source.id))
                .cloned(),
        );
        self.result_unplaced = unplaced.to_vec();
        true
    }

    fn update_result(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        config: &VrOcrConfig,
        business: bool,
    ) -> Result<bool, String> {
        if self.selecting {
            return Ok(false);
        }
        if config.display_mode != VrOcrDisplayMode::Stereo || self.capture.is_none() {
            backend.hide_ocr();
            self.result_presentations.clear();
            self.result_unplaced.clear();
            if self.result_targets.iter().any(Option::is_some) {
                self.result_hidden_since
                    .get_or_insert_with(std::time::Instant::now);
            }
            return Ok(std::mem::take(&mut self.result_dirty));
        }
        if self.result_dirty && self.task.is_some() && self.blocks[0].is_empty() {
            return Ok(false);
        }
        let changed = self.result_dirty;
        if changed {
            backend.hide_ocr();
            self.result_presentations = self.result_frame(config)?;
            if self.task.is_none() {
                self.source_capture = self
                    .source_capture
                    .as_ref()
                    .map(|capture| Arc::new(capture.calibration()));
            }
            self.result_version = self.result_version.wrapping_add(1).max(1);
            self.result_unplaced.clear();
            self.result_dirty = false;
        }
        if self.result_presentations.is_empty() {
            backend.hide_ocr_results_from(0);
            if self.result_targets.iter().any(Option::is_some) {
                self.result_hidden_since
                    .get_or_insert_with(std::time::Instant::now);
            }
            self.status.layout_limited = !self.blocks.iter().all(Vec::is_empty);
            if let Some(summary) = self.summary.clone() {
                self.complete_status(&summary, !self.fallback_texts().is_empty());
            }
            return Ok(changed);
        }
        let origin = self
            .capture
            .as_ref()
            .ok_or("OCR capture is missing")?
            .origin;
        let dark = app
            .state::<super::runtime::Manager>()
            .controls
            .lock()
            .map(|hub| hub.dark())
            .unwrap_or(false);
        let need_render = (business || changed)
            && (self.result_rendered_rev != self.result_version || self.result_dark != dark);
        let mut layout_changed = false;
        if need_render {
            let adapter_index = backend.surface_adapter_index()?;
            let mut combined_unplaced = Vec::new();
            let key = SurfaceKey {
                generation: 1,
                revision: self.result_version,
            };
            for (slot, presentation) in self.result_presentations.iter().enumerate() {
                if slot >= MAX_OCR_PLANES {
                    break;
                }
                backend.ensure_ocr_result_plane(slot, &presentation.plane, origin)?;
                let (tw, th) = scene_texture_size(presentation.scene.aspect);
                let target = self.result_targets[slot]
                    .get_or_insert_with(|| Rc::new(RefCell::new(frame::Capture::new(tw, th))))
                    .clone();
                let (layout, captured) = {
                    let mut cap = target.borrow_mut();
                    render_ocr_result_direct(
                        app,
                        adapter_index,
                        &mut cap,
                        key,
                        dark,
                        &presentation.scene,
                    )?
                };
                backend.upload_ocr_result_plane(slot, &captured, target.clone())?;
                target.borrow_mut().submitted(&captured)?;
                for id in layout.unplaced {
                    if !combined_unplaced.contains(&id) {
                        combined_unplaced.push(id);
                    }
                }
            }
            let first_display = self.result_rendered_rev != self.result_version;
            self.result_rendered_rev = self.result_version;
            self.result_dark = dark;
            layout_changed = self.apply_result_unplaced(&combined_unplaced) || first_display;
            self.status.layout_limited = !self.fallback_blocks.is_empty();
        }
        for (slot, presentation) in self.result_presentations.iter().enumerate() {
            if slot >= MAX_OCR_PLANES {
                break;
            }
            backend.ensure_ocr_result_plane(slot, &presentation.plane, origin)?;
            backend.set_ocr_result_opacity(slot, 1.0)?;
            backend.show_ocr_result_plane(slot)?;
        }
        self.result_hidden_since = None;
        backend.hide_ocr_results_from(self.result_presentations.len());
        if layout_changed {
            if let Some(feedback) = &mut self.feedback {
                feedback.plane_displayed(self.status.layout_limited);
            }
            if let Some(summary) = self.summary.clone() {
                self.complete_status(&summary, true);
            }
        }
        Ok(changed || layout_changed)
    }

    pub fn fallback_texts(&self) -> Vec<String> {
        block_texts(&self.fallback_blocks).1
    }

    pub fn wrist_texts(&self) -> Vec<String> {
        block_texts(self.preferred_blocks()).1
    }

    fn preferred_blocks(&self) -> &[TranslatedBlock] {
        self.blocks
            .iter()
            .max_by_key(|blocks| {
                let (translated, texts) = block_texts(blocks);
                (translated, texts.iter().map(String::len).sum::<usize>())
            })
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    fn complete_status(&mut self, summary: &ScanSummary, visible: bool) {
        self.status.completed_translations = summary.success_count;
        self.status.failed_translations = summary.failure_count;
        self.status.timed_out = summary.timed_out;
        self.status.state = match summary.outcome {
            ScanOutcome::NoText => OcrState::NoText,
            ScanOutcome::LowConfidence => OcrState::LowConfidence,
            ScanOutcome::SourceOnly if visible => OcrState::SourceVisible,
            ScanOutcome::PartialFailure if visible => OcrState::PartialVisible,
            ScanOutcome::TotalFailure => OcrState::TranslationFailed,
            ScanOutcome::TimedOut => OcrState::TimedOut,
            _ if visible => OcrState::Visible,
            _ => OcrState::Recognized,
        };
        self.status.last_error_code = match summary.outcome {
            ScanOutcome::TotalFailure => Some("translation_failed".into()),
            ScanOutcome::TimedOut => Some("timeout".into()),
            ScanOutcome::PartialFailure if summary.timed_out => Some("partial_timeout".into()),
            ScanOutcome::PartialFailure => Some("partial_failure".into()),
            _ => None,
        };
    }

    fn start(&mut self, capture: Arc<StereoCapture>, config: &VrOcrConfig) -> Result<(), String> {
        let service = self.service.clone().ok_or("OCR service unavailable")?;
        let settings = Arc::new(service.configuration()?);
        if settings.ocr() != config {
            return Err("OCR configuration changed".into());
        }
        self.configuration = Some(settings.clone());
        let metadata = CaptureMetadata::from(capture.as_ref());
        let scan_started = metadata.captured_at;
        self.feedback = Some(Feedback::new(
            self.status.scan_id,
            source_view(config),
            scan_started,
        ));
        self.capture = Some(metadata);
        // Keep stereo capture for epipolar ZNCC refinement; pixels are stripped after final layout.
        let stereo_planes = config.display_mode == VrOcrDisplayMode::Stereo
            && (!config.use_vision_model || self.local_detector_ready.load(Ordering::Acquire));
        self.source_capture = (stereo_planes && capture.eyes.len() >= 2).then(|| capture.clone());
        let id = self.status.scan_id;
        let selection = self.selection.take();
        self.reader_anchor = None;
        self.reader_anchor_ready = selection.is_none();
        self.reader_forced_wrist = false;
        self.reader_drag = None;
        let sender = self.sender.clone();
        let encoder = self.encoder.clone();
        let completed_blocks = Arc::new(Mutex::new(ScanProgress::new(id)));
        let (pipeline_sender, pipeline_receiver) = watch::channel(None);
        self.pipeline = Some(pipeline_receiver);
        self.progress = Some(completed_blocks.clone());
        let deadline = tokio::time::Instant::from_std(
            scan_started + std::time::Duration::from_secs(config.timeout_seconds as u64),
        );
        self.task = Some(tauri::async_runtime::spawn(async move {
            let saved_blocks = completed_blocks.clone();
            let work = async {
                let permit = encoder
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| "OCR encoder unavailable")?;
                let encoding_capture = capture.clone();
                let preparing_settings = settings.clone();
                let anchor_sender = sender.clone();
                let (images, crops) = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    let anchor = selection
                        .as_ref()
                        .and_then(|sel| compute_vision_anchor(&encoding_capture, sel));
                    let _ = anchor_sender.try_send(Update::Anchor(id, anchor));
                    prepare_images(
                        &encoding_capture,
                        preparing_settings.ocr(),
                        selection.as_ref(),
                        id,
                    )
                })
                .await
                .map_err(|_| "OCR encoding worker failed")??;
                if settings.ocr().use_vision_model
                    && settings.ocr().display_mode == VrOcrDisplayMode::Stereo
                    && !images.is_empty()
                {
                    let progress_sender = sender.clone();
                    let (mut raw_boxes, mut images) = service
                        .detect_vr_polygons(images, &settings, deadline, move |phase| {
                            let _ = progress_sender.try_send(Update::Phase(id, phase));
                        })
                        .await?;
                    for (eye_boxes, crop) in raw_boxes.iter_mut().zip(&crops) {
                        for quad in eye_boxes {
                            crop.restore(quad);
                        }
                    }
                    if raw_boxes.first().is_none_or(Vec::is_empty) {
                        let single = images.remove(0);
                        let progress_sender = sender.clone();
                        let completed_blocks_inner = saved_blocks.clone();
                        let pipeline_sender_inner = pipeline_sender.clone();
                        let result = service
                            .process_vr_scan_with_progress(
                                vec![single],
                                &settings,
                                id,
                                deadline,
                                move |phase| {
                                    let _ = progress_sender.try_send(Update::Phase(id, phase));
                                },
                                move |update| {
                                    let mut saved =
                                        completed_blocks_inner.lock().expect("ocr progress lock");
                                    saved.apply(update);
                                },
                                move |snapshot| {
                                    pipeline_sender_inner.send_replace(Some(snapshot));
                                },
                            )
                            .await?;
                        return Ok::<_, String>(result);
                    }
                    let primary_boxes = &raw_boxes[0];
                    let groups = group_polygons(primary_boxes);
                    let crop_groups: Vec<_> = groups
                        .iter()
                        .map(|group| vrcs_core::ocr::PolygonGroup {
                            polygon: crops[0].to_crop_quad(group.polygon),
                            fragments: group
                                .fragments
                                .iter()
                                .copied()
                                .map(|quad| crops[0].to_crop_quad(quad))
                                .collect(),
                            fragment_indices: group.fragment_indices.clone(),
                        })
                        .collect();
                    let progress_sender = sender.clone();
                    let pipeline_sender_inner = pipeline_sender.clone();
                    let marked = service
                        .process_vr_vision_marked(
                            images.remove(0),
                            &crop_groups,
                            &settings,
                            id,
                            deadline,
                            move |phase| {
                                let _ = progress_sender.try_send(Update::Phase(id, phase));
                            },
                            move |snapshot| {
                                pipeline_sender_inner.send_replace(Some(snapshot));
                            },
                        )
                        .await?;
                    let mut left_blocks = Vec::new();
                    for (group_id, group) in groups.iter().enumerate() {
                        let Some((source_text, translations)) = marked.get(&group_id) else {
                            continue;
                        };
                        let left_frags: Vec<_> = group
                            .fragment_indices
                            .iter()
                            .enumerate()
                            .map(|(fi, &pi)| TextBlock {
                                id: fi,
                                text: format!("p{pi}"),
                                confidence: 1.0,
                                polygon: primary_boxes[pi],
                            })
                            .collect();
                        left_blocks.push(TranslatedBlock {
                            source: TextBlock {
                                id: group_id,
                                text: source_text.clone(),
                                confidence: 1.0,
                                polygon: group.polygon,
                            },
                            fragments: left_frags,
                            translations: translations.clone(),
                        });
                    }
                    let blocks = [left_blocks, Vec::new()];
                    let summary =
                        ScanSummary::from_blocks(&blocks, source_view(settings.ocr()), false);
                    return Ok::<_, String>(ScanResult { blocks, summary });
                }
                let progress_sender = sender.clone();
                let completed_crops = &crops;
                let mut result = service
                    .process_vr_scan_with_progress(
                        images,
                        &settings,
                        id,
                        deadline,
                        move |phase| {
                            let _ = progress_sender.try_send(Update::Phase(id, phase));
                        },
                        move |mut update| {
                            if update.scan_id != id || update.eye >= 2 {
                                return;
                            }
                            completed_crops[update.eye].restore_group(&mut update.block);
                            let mut saved = saved_blocks.lock().expect("ocr progress lock");
                            saved.apply(update);
                        },
                        move |snapshot| {
                            pipeline_sender.send_replace(Some(snapshot));
                        },
                    )
                    .await?;
                for (eye_blocks, crop) in result.blocks.iter_mut().zip(crops) {
                    for block in eye_blocks {
                        crop.restore_group(block);
                    }
                }
                Ok::<_, String>(result)
            };
            let result = match tokio::time::timeout_at(deadline, work).await {
                Ok(result) => result,
                Err(_) => {
                    let blocks = completed_blocks
                        .lock()
                        .expect("ocr progress lock")
                        .blocks
                        .clone();
                    let summary =
                        ScanSummary::from_blocks(&blocks, source_view(settings.ocr()), true);
                    Ok(ScanResult { blocks, summary })
                }
            };
            let result = result.map(|result| OcrFrame {
                blocks: result.blocks,
                summary: result.summary,
            });
            tracing::info!(
                scan_id = id,
                elapsed_ms = scan_started.elapsed().as_millis() as u64,
                success = result.is_ok(),
                "OCR worker finished"
            );
            if let Ok(frame) = &result
                && settings.ocr().display_mode == VrOcrDisplayMode::Stereo
                && capture.eyes.len() >= 2
                && !frame.blocks[0].is_empty()
            {
                let cap = capture.clone();
                let blocks = frame.blocks[0].clone();
                if let Ok(Some(geometry)) = tokio::task::spawn_blocking(move || {
                    let eyes_arr: &[super::ocr_capture::EyeCapture; 2] =
                        cap.eyes.as_slice().try_into().ok()?;
                    Some(Box::new(super::ocr_plane::Geometry::build(
                        eyes_arr, &blocks,
                    )))
                })
                .await
                {
                    let _ = sender.send(Update::Geometry(id, geometry)).await;
                }
            }
            let _ = sender.send(Update::Finished(id, result)).await;
        }));
        Ok(())
    }
}

fn prepare_images(
    capture: &StereoCapture,
    _config: &VrOcrConfig,
    selection: Option<&Selection>,
    scan_id: u64,
) -> Result<(Vec<OcrImage>, Vec<CropTransform>), String> {
    let started = std::time::Instant::now();
    let Some(eye) = capture.eyes.first() else {
        return Err("Missing OCR eye capture".into());
    };
    let eye_started = std::time::Instant::now();
    let crop = if let Some(selection) = selection {
        selection.crop(eye)?
    } else {
        // The compositor readback has already selected the requested region.
        center_crop(&eye.image, 1.0)?
    };
    let transform = crop.transform();
    let (width, height) = (crop.image.width, crop.image.height);
    let data = OcrImageData::Rgba(crop.image.pixels);
    tracing::debug!(
        scan_id,
        eye = 0,
        elapsed_ms = eye_started.elapsed().as_millis() as u64,
        "OCR eye prepared"
    );
    tracing::info!(
        scan_id,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "OCR cropped and encoded"
    );
    Ok((
        vec![OcrImage {
            data,
            width,
            height,
        }],
        vec![transform],
    ))
}

fn block_texts(blocks: &[TranslatedBlock]) -> (bool, Vec<String>) {
    let mut translated = false;
    let mut texts = Vec::new();
    for block in blocks {
        let translations: Vec<_> = block
            .translations
            .iter()
            .filter_map(|translation| translation.text.as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .collect();
        if translations.is_empty() {
            let source = block.source.text.trim();
            if !source.is_empty() {
                texts.push(source.to_owned());
            }
        } else {
            translated = true;
            texts.extend(translations.into_iter().map(str::to_owned));
        }
    }
    (translated, texts)
}

fn tracking_valid(
    capture: &CaptureMetadata,
    pose: [[f32; 4]; 3],
    scene_pid: u32,
    origin: SpaceId,
) -> bool {
    scene_pid == capture.scene_pid
        && origin == capture.origin
        && pose.iter().flatten().all(|value| value.is_finite())
}

impl Drop for OcrRuntime {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stale_confirmation_without_a_frame_does_not_show_the_disabled_ocr_prompt() {
        use super::*;
        let mut runtime = OcrRuntime::new(None, None);
        let input = InputActions {
            vision_trigger: Default::default(),
            cancel: false,
            clear: false,
            available: true,
            gesture_available: false,
            frame: None,
            frame_confirming: false,
            frame_confirmed: true,
            frame_cancelled: false,
            navigation: vec![],
        };
        assert!(!runtime.reject_disabled_request(
            &VrOcrConfig {
                enabled: false,
                ..Default::default()
            },
            &input,
        ));
        assert!(runtime.feedback.is_none());
    }

    #[test]
    fn disabled_ocr_request_ends_selection_and_shows_enable_prompt() {
        use super::*;
        let config = VrOcrConfig {
            enabled: false,
            ..Default::default()
        };
        for confirmed in [false, true] {
            let mut runtime = OcrRuntime::new(None, None);
            runtime.selecting = confirmed;
            runtime.selection = Selection::from_corners(
                [[-0.2, -0.1, -1.], [0.2, 0.1, -1.]],
                super::super::transform::matrix(0., 0., 0., [0.; 3]),
                1,
                SpaceId(1),
            );
            runtime.vision_frame_valid = confirmed;
            let input = InputActions {
                vision_trigger: Default::default(),
                cancel: false,
                clear: false,
                available: true,
                gesture_available: true,
                frame: confirmed.then(|| super::super::ocr_input::Frame {
                    corners: [[-0.2, -0.1, -1.], [0.2, 0.1, -1.]],
                    head_pose: super::super::transform::matrix(0., 0., 0., [0.; 3]),
                    origin: SpaceId(1),
                }),
                frame_confirming: false,
                frame_confirmed: confirmed,
                frame_cancelled: false,
                navigation: vec![],
            };
            assert!(!runtime.reject_disabled_request(
                &VrOcrConfig {
                    enabled: true,
                    ..config.clone()
                },
                &input
            ));
            assert_eq!(runtime.selecting, confirmed);
            if !confirmed {
                assert!(!runtime.reject_disabled_request(&config, &input));
                assert!(runtime.feedback.is_none());
                continue;
            }
            assert!(runtime.reject_disabled_request(&config, &input));
            assert!(!runtime.selecting);
            assert!(runtime.selection.is_none());
            assert!(!runtime.vision_frame_valid);
            assert!(runtime.capture.is_none());
            assert!(runtime.task.is_none());
            assert_eq!(runtime.status.state, OcrState::Disabled);
            assert_eq!(
                runtime.status.last_error_code.as_deref(),
                Some("ocr_disabled")
            );
            let view = runtime
                .feedback
                .as_ref()
                .unwrap()
                .view(std::time::Instant::now())
                .unwrap();
            assert!(view.detail.contains("Enable OCR in Settings"));
            let idle = InputActions {
                frame_confirmed: false,
                ..input
            };
            assert!(!runtime.reject_disabled_request(&config, &idle));
            assert!(
                runtime.feedback.is_some(),
                "Idle input must preserve the prompt"
            );
            runtime.clear();
            assert!(runtime.feedback.is_none());
        }
    }

    #[test]
    fn invalid_view_ends_feedback_and_clear_removes_it() {
        let now = std::time::Instant::now();
        let mut runtime = super::OcrRuntime::new(None, None);
        let id = runtime.status.scan_id;
        runtime.feedback = Some(super::Feedback::new(id, false, now));
        runtime.invalidate(&vrcs_core::VrOcrConfig::default());
        let view = runtime.feedback.as_ref().unwrap().view(now).unwrap();
        assert!(
            !view
                .stages
                .contains(&super::super::ocr_progress::Stage::Active)
        );
        assert!(view.status.contains("View changed"));
        runtime.clear();
        assert!(runtime.feedback.is_none());
        assert!(runtime.pipeline.is_none());
        assert!(runtime.status.progress.is_none());
    }

    #[test]
    fn latest_pipeline_snapshot_survives_sender_drop() {
        let mut runtime = super::OcrRuntime::new(None, None);
        let id = runtime.status.scan_id;
        runtime.feedback = Some(super::Feedback::new(id, false, std::time::Instant::now()));
        let (sender, receiver) = tokio::sync::watch::channel(None);
        runtime.pipeline = Some(receiver);
        sender.send_replace(Some(super::PipelineProgress {
            scan_id: id,
            images_total: 1,
            images_done: 1,
            recognition_done: true,
            translation_started: true,
            translation_total: 3,
            translation_completed: 2,
            translation_total_final: true,
            ..Default::default()
        }));
        drop(sender);
        runtime.sync_pipeline();
        assert_eq!(
            runtime
                .feedback
                .as_ref()
                .unwrap()
                .view(std::time::Instant::now())
                .unwrap()
                .translation_fraction,
            Some((2, 3))
        );
    }

    use super::super::{ocr_capture::EyeCapture, renderer::Texture, transform};
    use super::*;
    use vrcs_core::ocr::{BlockTranslation, TextBlock};

    #[test]
    fn wrist_preparation_skips_the_other_eye() {
        let mut capture = capture().as_ref().clone();
        capture.eyes[1].image.pixels.clear();
        let config = VrOcrConfig {
            display_mode: VrOcrDisplayMode::Wrist,
            ..Default::default()
        };
        let (images, crops) = prepare_images(&capture, &config, None, 1).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(crops.len(), 1);
        assert_eq!((images[0].width, images[0].height), (2, 2));
        let OcrImageData::Rgba(pixels) = &images[0].data;
        assert_eq!(pixels, &[0; 16]);
    }

    #[test]
    fn stereo_preparation_uses_primary_eye_and_restores_coordinates() {
        let mut capture = capture().as_ref().clone();
        capture.eyes[0].image.pixels = [10, 20, 30, 255].repeat(4);
        capture.eyes[1].image.pixels = [40, 50, 60, 255].repeat(4);
        let config = VrOcrConfig {
            display_mode: VrOcrDisplayMode::Stereo,
            ..Default::default()
        };
        let (images, crops) = prepare_images(&capture, &config, None, 1).unwrap();
        assert_eq!(images.len(), 1);
        let OcrImageData::Rgba(pixels) = &images[0].data;
        assert_eq!(pixels, &capture.eyes[0].image.pixels);
        let mut polygon = [[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
        crops[0].restore(&mut polygon);
        assert_eq!(polygon, [[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
    }

    #[test]
    fn native_laser_events_operate_reader_controls_and_keep_scan_suppressed_for_the_batch() {
        use super::super::ocr_wrist::LaserEvent;
        for action in [Action::NextPage, Action::TogglePin, Action::Close] {
            let mut runtime = OcrRuntime::new(None, None);
            runtime.status.wrist_state = OcrWristState::Visible;
            runtime.wrist_pages = 2;
            runtime.wrist_buttons = vec![Button {
                action,
                bounds: [0.75, 0.9, 0.95, 0.99],
            }];
            let events = [
                LaserEvent::Down {
                    device: 2,
                    point: [0.9, 0.95],
                },
                LaserEvent::Up {
                    device: 2,
                    point: [0.9, 0.95],
                },
                LaserEvent::Leave,
            ];
            assert!(runtime.update_wrist_pointer(&events, false));
            let view = runtime.reader.view(OcrState::Visible, false, false);
            match action {
                Action::NextPage => assert_eq!(view.page, 1),
                Action::TogglePin => assert!(view.pinned),
                Action::Close => assert_eq!(runtime.status.wrist_state, OcrWristState::Hidden),
                _ => unreachable!(),
            }
            assert!(runtime.wrist_hovered.is_none());
            assert!(!runtime.update_wrist_pointer(&[], false));
        }
    }

    #[test]
    fn native_laser_focus_loss_clears_hover_and_prevents_an_orphan_release() {
        use super::super::ocr_wrist::LaserEvent;
        let mut runtime = OcrRuntime::new(None, None);
        runtime.status.wrist_state = OcrWristState::Visible;
        runtime.wrist_buttons = vec![Button {
            action: Action::TogglePin,
            bounds: [0., 0., 1., 1.],
        }];
        runtime.update_wrist_pointer(
            &[LaserEvent::Down {
                device: 2,
                point: [0.5, 0.5],
            }],
            true,
        );
        assert_eq!(runtime.wrist_hovered, Some(Action::TogglePin));
        runtime.update_wrist_pointer(&[LaserEvent::Leave], false);
        assert!(runtime.wrist_hovered.is_none());
        runtime.update_wrist_pointer(
            &[LaserEvent::Up {
                device: 2,
                point: [0.5, 0.5],
            }],
            true,
        );
        assert!(!runtime.reader.pinned);
    }

    #[test]
    fn wrist_reading_source_does_not_switch_eyes_when_translation_arrives() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.blocks = [
            vec![block(1, "complete original", None)],
            vec![block(1, "short", None)],
        ];
        assert_eq!(
            runtime.reading_blocks(VrOcrDisplayMode::Wrist)[0]
                .source
                .text,
            "complete original"
        );
        runtime.blocks[1][0].translations[0].text = Some("translated".into());
        assert_eq!(
            runtime.reading_blocks(VrOcrDisplayMode::Wrist)[0]
                .source
                .text,
            "complete original"
        );
    }

    #[test]
    fn pinned_reader_survives_expiry_but_new_scan_resets_pin() {
        let mut runtime = OcrRuntime::new(None, None);
        let now = std::time::Instant::now();
        runtime.displayed_at = Some(now - std::time::Duration::from_secs(20));
        assert!(runtime.expired(now, 15.));
        runtime.reader.pinned = true;
        assert!(!runtime.expired(now, 15.));
        runtime.clear();
        assert!(!runtime.reader.pinned);
    }

    #[test]
    fn wrist_fallback_keeps_only_unplaced_paired_blocks() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.blocks = [vec![block(1, "placed", Some("已放置"))], vec![]];
        runtime.fallback_blocks = vec![block(2, "unplaced", Some("未放置"))];
        let result = runtime.reading_blocks(VrOcrDisplayMode::Stereo);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].source.text, "unplaced");
        assert_eq!(result[0].translations[0].text.as_deref(), Some("未放置"));
    }

    fn capture() -> Arc<StereoCapture> {
        let pose = transform::matrix(0., 0., 0., [0.; 3]);
        let eye = EyeCapture {
            image: Texture {
                width: 2,
                height: 2,
                pixels: vec![0; 16],
            },
            projection: [-1., 1., -1., 1.],
            eye_to_head: pose,
            head_pose: pose,
        };
        Arc::new(StereoCapture {
            eyes: vec![eye.clone(), eye],
            pose,
            scene_pid: 1,
            origin: SpaceId(1),
            captured_at: std::time::Instant::now(),
            motion: Default::default(),
        })
    }

    #[test]
    fn display_calibration_does_not_retain_captured_pixels() {
        let capture = capture();
        let calibration = capture.calibration();
        assert_eq!(calibration.eyes[0].image.width, 2);
        assert!(
            calibration
                .eyes
                .iter()
                .all(|eye| eye.image.pixels.is_empty())
        );
        assert_eq!(capture.eyes[0].image.pixels.len(), 16);
    }

    #[test]
    fn clearing_ocr_discards_a_pending_capture() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.pending_capture = Some(std::time::Instant::now());
        runtime.status.state = OcrState::Capturing;
        runtime.clear();
        assert!(runtime.pending_capture.is_none());
        assert!(runtime.capture.is_none());
        assert_eq!(runtime.status.state, OcrState::Ready);
    }

    #[test]
    fn finished_result_flushes_a_coalesced_partial_without_waiting() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.capture = Some(capture().as_ref().into());
        runtime.last_progress = Some(std::time::Instant::now());
        let blocks = [vec![block(0, "source", Some("final"))], vec![]];
        let summary = ScanSummary::from_blocks(&blocks, false, false);
        runtime.finish_frame(OcrFrame { blocks, summary });
        assert_eq!(runtime.wrist_texts(), ["final"]);
        assert!(runtime.result_dirty);
    }

    #[test]
    fn first_primary_eye_update_is_not_delayed_by_partial_coalescing() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.capture = Some(capture().as_ref().into());
        let progress = Arc::new(Mutex::new(ScanProgress::new(runtime.status.scan_id)));
        runtime.progress = Some(progress.clone());
        progress.lock().unwrap().apply(BlockUpdate {
            scan_id: runtime.status.scan_id,
            eye: 0,
            target_language: None,
            block: block(0, "source", None),
        });
        runtime.sync_progress();
        assert!(!runtime.blocks[0].is_empty());
    }

    fn block(id: usize, source: &str, translation: Option<&str>) -> TranslatedBlock {
        TranslatedBlock {
            fragments: vec![],
            source: TextBlock {
                id,
                text: source.into(),
                confidence: 0.95,
                polygon: [[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            },
            translations: vec![BlockTranslation {
                target_language: "zh-Hans".into(),
                text: translation.map(str::to_string),
                error_code: translation.is_none().then(|| "translation_failed".into()),
            }],
        }
    }

    fn result_fixture() -> (OcrRuntime, VrOcrConfig) {
        let mut runtime = OcrRuntime::new(None, None);
        let quad = [[92.4, 80.], [232.4, 80.], [232.4, 150.], [92.4, 150.]];
        let eyes =
            super::super::ocr_stereo::tests::make_textured_stereo(2.0, [0., 0.], quad, false);
        runtime.source_capture = Some(Arc::new(StereoCapture {
            eyes: eyes.to_vec(),
            ..capture().as_ref().clone()
        }));
        let mut left = block(0, "source", Some("VR"));
        left.source.polygon = quad;
        runtime.blocks = [vec![left], Vec::new()];
        let mut config = VrOcrConfig {
            display_mode: VrOcrDisplayMode::Stereo,
            background_opacity: 0.4,
            ..Default::default()
        };
        config.targets[0].profile_id = Some("translation-profile".into());
        (runtime, config)
    }

    #[test]
    fn result_display_keeps_geometry_and_sends_background_to_the_browser() {
        let (mut runtime, config) = result_fixture();
        let presentations = runtime.result_frame(&config).unwrap();
        assert_eq!(presentations.len(), 1);
        let presentation = &presentations[0];
        assert!((presentation.plane.pose[2][3] + 2.).abs() < 0.05);
        assert!(presentation.plane.texel_aspect > 0.);
        assert_eq!(presentation.scene.opacity, 0.4);
        assert_eq!(presentation.scene.blocks.len(), 1);
        assert_eq!(presentation.scene.blocks[0].text, "VR");
        assert!(
            presentation.scene.blocks[0]
                .quad
                .iter()
                .flatten()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        );
        assert!(
            runtime
                .result_frame(&VrOcrConfig {
                    display_mode: VrOcrDisplayMode::Wrist,
                    ..config.clone()
                })
                .unwrap()
                .is_empty()
        );
        runtime.clear();
        assert!(runtime.result_frame(&config).unwrap().is_empty());
    }

    #[test]
    fn uniform_stereo_capture_falls_back_to_wrist_without_duplicating() {
        let (mut runtime, config) = result_fixture();
        let quad = runtime.blocks[0][0].source.polygon;
        let eyes = super::super::ocr_stereo::tests::make_textured_stereo(2.0, [0., 0.], quad, true);
        Arc::make_mut(runtime.source_capture.as_mut().unwrap()).eyes = eyes.to_vec();
        assert!(runtime.result_frame(&config).unwrap().is_empty());
        assert_eq!(runtime.wrist_texts(), ["VR"]);
    }

    #[test]
    fn placed_result_does_not_duplicate_text_on_the_wrist() {
        let (mut runtime, config) = result_fixture();
        assert!(!runtime.result_frame(&config).unwrap().is_empty());
        assert!(runtime.fallback_texts().is_empty());
    }

    #[test]
    fn browser_overflow_preserves_the_selected_translation_and_does_not_duplicate() {
        let (mut runtime, config) = result_fixture();
        let long = "More text ".repeat(2000);
        let mut extra = block(1, "extra", Some(&long));
        extra.source.polygon = [[92.4, 160.], [232.4, 160.], [232.4, 190.], [92.4, 190.]];
        runtime.blocks[0].push(extra);
        runtime.result_presentations = runtime.result_frame(&config).unwrap();
        assert!(!runtime.result_presentations.is_empty());
        assert!(runtime.fallback_texts().is_empty());
        assert!(runtime.apply_result_unplaced(&[1]));
        assert!(!runtime.apply_result_unplaced(&[1]));
        assert_eq!(runtime.fallback_texts().len(), 1);
        assert_eq!(runtime.fallback_texts()[0], long.trim());
        assert!(runtime.apply_result_unplaced(&[]));
        assert!(runtime.fallback_texts().is_empty());
        runtime.clear();
        assert!(runtime.result_presentations.is_empty());
    }

    #[test]
    fn ocr_wrist_keeps_untranslated_blocks_between_translations() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.blocks = [
            vec![
                block(0, "first", Some("translated")),
                block(1, "pending", None),
            ],
            vec![],
        ];
        assert_eq!(runtime.wrist_texts(), ["translated", "pending"]);
    }

    #[test]
    fn ocr_progress_shows_source_then_translation_and_rejects_old_scans() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.capture = Some(capture().as_ref().into());
        runtime.status.state = OcrState::Translating;
        let progress = Arc::new(Mutex::new(ScanProgress::new(runtime.status.scan_id)));
        runtime.progress = Some(progress.clone());
        let update = |scan_id, text| BlockUpdate {
            scan_id,
            eye: 0,
            target_language: None,
            block: block(0, "source", text),
        };
        progress
            .lock()
            .unwrap()
            .apply(update(runtime.status.scan_id, None));
        runtime.sync_progress();
        assert_eq!(runtime.wrist_texts(), ["source"]);
        assert!(!progress.lock().unwrap().dirty);
        assert!(runtime.displayed_at.is_none());
        progress
            .lock()
            .unwrap()
            .apply(update(runtime.status.scan_id, Some("translated")));
        runtime.sync_progress();
        assert_eq!(
            runtime.wrist_texts(),
            ["source"],
            "partial translations must coalesce"
        );
        runtime.last_progress =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(101));
        runtime.sync_progress();
        assert_eq!(runtime.wrist_texts(), ["translated"]);
        assert_eq!(runtime.status.state, OcrState::Translating);
        progress.lock().unwrap().apply(update(
            runtime.status.scan_id.wrapping_add(1),
            Some("stale"),
        ));
        runtime.sync_progress();
        assert_eq!(runtime.wrist_texts(), ["translated"]);
        runtime.clear();
        progress.lock().unwrap().apply(update(0, Some("late")));
        runtime.sync_progress();
        assert!(runtime.wrist_texts().is_empty());
    }

    #[test]
    fn ocr_timeout_keeps_recognized_sources_and_starts_display_time_on_finish() {
        let mut runtime = OcrRuntime::new(None, None);
        let mut metadata: CaptureMetadata = capture().as_ref().into();
        metadata.captured_at -= std::time::Duration::from_secs(60);
        runtime.capture = Some(metadata);
        let blocks = [vec![block(0, "source", None)], vec![]];
        let summary = ScanSummary::from_blocks(&blocks, false, true);
        let finishing = std::time::Instant::now();
        runtime.finish_frame(OcrFrame { blocks, summary });
        assert_eq!(runtime.wrist_texts(), ["source"]);
        assert_eq!(runtime.status.state, OcrState::TimedOut);
        assert!(runtime.status.timed_out);
        assert!(runtime.displayed_at.unwrap() >= finishing);
        let blocks = Default::default();
        let summary = ScanSummary::from_blocks(&blocks, false, true);
        runtime.finish_frame(OcrFrame { blocks, summary });
        assert!(runtime.wrist_texts().is_empty());
        assert!(runtime.capture.is_none());
        assert_eq!(runtime.status.state, OcrState::TimedOut);
    }

    #[test]
    fn wrist_texts_use_the_more_complete_eye_without_stereo_duplicates() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.blocks = [
            vec![block(1, "hello", Some("你好"))],
            vec![
                block(1, "hello", Some("你好")),
                block(2, "world", Some("世界")),
            ],
        ];

        assert_eq!(runtime.wrist_texts(), vec!["你好", "世界"]);
    }

    #[test]
    fn wrist_texts_fall_back_to_recognized_source_when_translation_is_missing() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.blocks = [
            vec![block(1, "recognized text", None)],
            vec![block(1, "recognized", None)],
        ];

        assert_eq!(runtime.wrist_texts(), vec!["recognized text"]);
    }

    #[test]
    fn wrist_texts_prefer_a_translation_over_a_longer_source_fallback() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.blocks = [
            vec![block(1, "source", Some("译文"))],
            vec![block(1, "a much longer recognized source line", None)],
        ];

        assert_eq!(runtime.wrist_texts(), vec!["译文"]);
    }

    #[test]
    fn ocr_runtime_distinguishes_translation_failure_partial_timeout_and_source_view() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.complete_status(
            &ScanSummary {
                outcome: ScanOutcome::TotalFailure,
                success_count: 0,
                failure_count: 2,
                timed_out: false,
            },
            false,
        );
        assert_eq!(runtime.status.state, OcrState::TranslationFailed);
        assert_eq!(
            runtime.status.last_error_code.as_deref(),
            Some("translation_failed")
        );
        runtime.complete_status(
            &ScanSummary {
                outcome: ScanOutcome::PartialFailure,
                success_count: 2,
                failure_count: 1,
                timed_out: true,
            },
            true,
        );
        assert_eq!(runtime.status.state, OcrState::PartialVisible);
        assert_eq!(
            (
                runtime.status.completed_translations,
                runtime.status.failed_translations
            ),
            (2, 1)
        );
        assert_eq!(
            runtime.status.last_error_code.as_deref(),
            Some("partial_timeout")
        );
        assert!(runtime.status.timed_out);
        runtime.complete_status(
            &ScanSummary {
                outcome: ScanOutcome::SourceOnly,
                success_count: 0,
                failure_count: 0,
                timed_out: false,
            },
            true,
        );
        assert_eq!(runtime.status.state, OcrState::SourceVisible);
        assert!(runtime.status.last_error_code.is_none());
        runtime.complete_status(
            &ScanSummary {
                outcome: ScanOutcome::PartialFailure,
                success_count: 2,
                failure_count: 1,
                timed_out: false,
            },
            false,
        );
        assert_ne!(
            runtime.status.state,
            OcrState::PartialVisible,
            "Unplaceable text must not report visible"
        );
    }

    #[test]
    fn new_scan_rejects_previous_finished_frame() {
        let mut runtime = OcrRuntime::new(None, None);
        let previous = runtime.status.scan_id;
        runtime.clear();
        runtime.capture = Some(capture().as_ref().into());
        runtime
            .sender
            .try_send(Update::Finished(
                previous,
                Ok(OcrFrame {
                    blocks: [vec![block(0, "previous image", Some("old result"))], vec![]],
                    summary: ScanSummary {
                        outcome: ScanOutcome::Complete,
                        success_count: 1,
                        failure_count: 0,
                        timed_out: false,
                    },
                }),
            ))
            .unwrap();
        runtime
            .sender
            .try_send(Update::Phase(runtime.status.scan_id, Phase::Recognizing))
            .unwrap();
        assert!(matches!(
            runtime.next_current_update(),
            Some(Update::Phase(_, Phase::Recognizing))
        ));
        assert!(runtime.next_current_update().is_none());
        assert!(runtime.wrist_texts().is_empty());
    }

    #[test]
    fn ocr_clearing_rejects_late_phases() {
        let mut runtime = OcrRuntime::new(None, None);
        runtime.capture = Some(capture().as_ref().into());
        let old = runtime.status.scan_id;
        runtime
            .sender
            .try_send(Update::Phase(old, Phase::Translating))
            .unwrap();
        runtime.status.failed_translations = 2;
        runtime.clear();
        assert!(runtime.capture.is_none());
        assert!(runtime.blocks.iter().all(|eye| eye.is_empty()));
        assert_eq!(runtime.status.failed_translations, 0);
        runtime.capture = Some(capture().as_ref().into());
        runtime
            .sender
            .try_send(Update::Phase(runtime.status.scan_id, Phase::Recognizing))
            .unwrap();
        assert!(matches!(
            runtime.next_current_update(),
            Some(Update::Phase(_, Phase::Recognizing))
        ));
        assert!(runtime.next_current_update().is_none());
        runtime.clear();
        runtime
            .sender
            .try_send(Update::Phase(runtime.status.scan_id, Phase::Translating))
            .unwrap();
        assert!(
            runtime.next_current_update().is_none(),
            "An idle scan must not revive processing"
        );
    }

    #[test]
    fn scan_result_is_not_cancelled_by_head_movement() {
        let reference: CaptureMetadata = capture().as_ref().into();
        let moved = transform::matrix(0., 15., 0., [0.08, 0., 0.]);
        assert!(tracking_valid(&reference, moved, 1, SpaceId(1)));
        let walked = transform::matrix(0., 15., 0., [0.15, 0., 0.]);
        assert!(tracking_valid(&reference, walked, 1, SpaceId(1)));
        assert!(!tracking_valid(&reference, moved, 2, SpaceId(1)));
        let mut invalid = moved;
        invalid[0][0] = f32::NAN;
        assert!(!tracking_valid(&reference, invalid, 1, SpaceId(1)));
    }

    #[test]
    fn ocr_reader_world_anchor_follow_view_wrist_and_drag_rules() {
        let mut runtime = OcrRuntime::new(None, None);
        let now = std::time::Instant::now();
        runtime.displayed_at = Some(now - std::time::Duration::from_secs(20));
        runtime.head_pose = Some(transform::matrix(0., 0., 0., [0., 1.6, 0.]));
        runtime.reader_anchor = Some(VisionAnchor {
            origin: SpaceId(1),
            scene_pid: 1,
            pose: transform::matrix(0., 0., 0., [0.2, 1.4, -1.0]),
            width_m: 0.45,
            depth_m: 1.0,
            stereo_measured: true,
            follow_view: false,
            head_relative: None,
        });
        runtime.reader_anchor_ready = true;
        assert!(!runtime.needs_fast_tick());

        runtime.reading_action(Action::ToggleFollowView);
        assert!(runtime.reader_anchor.unwrap().follow_view);
        assert!(runtime.reader_anchor.unwrap().head_relative.is_some());
        assert!(runtime.needs_fast_tick());

        runtime.reading_action(Action::AnchorWrist);
        assert!(runtime.reader_forced_wrist);
        assert!(!runtime.reader_anchor.unwrap().follow_view);
        assert!(runtime.reader_anchor.unwrap().head_relative.is_none());
        assert!(!runtime.needs_fast_tick());

        let ctrl = transform::matrix(0., 0., 0., [0.3, 1.2, -0.4]);
        let panel = transform::matrix(0., 0., 0., [0.0, 1.4, -1.0]);
        runtime.reader_grab_start(2, ctrl, panel, SpaceId(1), 1, 0.45);
        assert!(runtime.reader_dragging());
        assert!(runtime.needs_fast_tick());
        assert!(!runtime.expired(now, 15.0));

        let moved_ctrl = transform::matrix(0., 0., 0., [0.5, 1.2, -0.4]);
        runtime.reader_grab_move(2, moved_ctrl, None, 0.0, 0.016);
        runtime.reader_grab_release(2);
        assert!(!runtime.reader_dragging());
        assert!(!runtime.reader_forced_wrist);
        assert!(runtime.reader_anchor_ready);
        let anchor = runtime.reader_anchor.unwrap();
        assert!((anchor.pose[0][3] - 0.2).abs() < 1e-4);
    }

    #[test]
    fn ocr_reader_drag_thumbstick_adjusts_distance_and_persists_into_anchor() {
        let mut runtime = OcrRuntime::new(None, None);
        let ctrl = transform::matrix(0., 0., 0., [0.0, 1.2, -0.4]);
        let ray = transform::compose(ctrl, transform::matrix(0., 0., 0., [0.0, 0.0, -0.05]));
        let panel = transform::matrix(0., 0., 0., [0.0, 1.4, -1.0]);

        runtime.reader_grab_start(2, ctrl, panel, SpaceId(1), 1, 0.45);
        runtime.reader_grab_move(2, ctrl, Some(ray), 1.0, 0.05);
        runtime.reader_grab_move(2, ctrl, Some(ray), -0.5, 0.04);
        runtime.reader_grab_release(2);

        let anchor = runtime
            .reader_anchor
            .expect("reader anchor after depth drag");
        // Net delta: (+1.0 * 0.05 - 0.5 * 0.04) * 1.2 = 0.036m further along -Z.
        assert!((anchor.pose[2][3] + 1.036).abs() < 1e-4);
    }
}
