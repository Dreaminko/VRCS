use super::{
    backend::{Backend, OverlayKind},
    ocr_capture::{StereoCapture, eye_ray},
    ocr_input_state::TriggerUpdate,
    ocr_selection::Selection,
    ocr_wrist::Button,
    ocr_wrist::{Action, LaserEvent, Pointer, View, ViewMode},
    pose::{DeviceId, SpaceId},
    surface::{SurfaceHub, SurfaceRenderer},
    surface_protocol::{READER_DRAG_REGION, SurfaceId, SurfaceView},
    transform,
};
use crate::vision_image::prepare_image;
#[cfg(test)]
use crate::{vision_image::resize, vr_overlay::renderer::Texture};
use std::{sync::mpsc, time::Instant};
use tauri::{AppHandle, Manager as _};
use vrcs_core::{
    VisionConfig, VisionDisplayMode, VrOcrConfig, VrOcrDisplayMode,
    vision::{VisionAnswer, VisionMode, VisionProgress, VisionService, VisionSession},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VisionAnchor {
    pub origin: SpaceId,
    pub scene_pid: u32,
    pub pose: [[f32; 4]; 3],
    pub width_m: f32,
    pub depth_m: f32,
    pub stereo_measured: bool,
    pub follow_view: bool,
    pub head_relative: Option<[[f32; 4]; 3]>,
}

pub(crate) struct VisionDrag {
    pub device: u32,
    pub relative: [[f32; 4]; 3],
    pub pose: [[f32; 4]; 3],
    pub origin: SpaceId,
    pub scene_pid: u32,
    pub width_m: f32,
    pub depth_m: f32,
    pub stereo_measured: bool,
    pub last_tick: Instant,
}

impl VisionDrag {
    pub(crate) fn update(
        &mut self,
        controller: [[f32; 4]; 3],
        ray: Option<[[f32; 4]; 3]>,
        scroll_y: f32,
        dt_secs: f32,
    ) {
        transform::adjust_drag_depth(&mut self.relative, controller, ray, scroll_y, dt_secs);
        self.pose = transform::compose(controller, self.relative);
    }

    pub(crate) fn take_dt(&mut self, now: Instant) -> f32 {
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        dt
    }
}

pub(crate) fn drag_hand_input(
    backend: &Backend,
    device: u32,
    space: SpaceId,
) -> (Option<[[f32; 4]; 3]>, f32) {
    let inputs = backend.pointer_inputs();
    let Some(input) = inputs.into_iter().find(|input| input.device.0 == device) else {
        return (None, 0.0);
    };
    let ray = backend
        .pointer_pose(input.pointer)
        .filter(|ray| ray.space == space)
        .map(|ray| ray.pose);
    (ray, input.scroll_y)
}

enum Update {
    Anchor(u64, Option<VisionAnchor>),
    Progress(u64, VisionProgress),
    Finished(u64, Result<VisionAnswer, String>),
}

struct PendingCapture {
    selection: Selection,
    sender: tokio::sync::oneshot::Sender<Result<StereoCapture, String>>,
}

pub struct VisionRuntime {
    service: Option<VisionService>,
    configuration: Option<VisionConfig>,
    session: Option<VisionSession>,
    pending_capture: Option<PendingCapture>,
    image: Option<tauri::async_runtime::JoinHandle<Result<Vec<u8>, String>>>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    started: Option<Instant>,
    finished: Option<Instant>,
    last_stream_render: Option<Instant>,
    id: u64,
    sender: mpsc::Sender<Update>,
    receiver: mpsc::Receiver<Update>,
    question: String,
    view: Option<View>,
    rendered: Option<View>,
    anchor: Option<VisionAnchor>,
    anchor_ready: bool,
    forced_wrist: bool,
    drag: Option<VisionDrag>,
    head_pose: Option<[[f32; 4]; 3]>,
    buttons: Vec<Button>,
    pages: usize,
    labels: super::wrist_labels::WristLabels,
    pointer: Pointer,
}

impl VisionRuntime {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            service: None,
            configuration: None,
            session: None,
            pending_capture: None,
            image: None,
            task: None,
            started: None,
            finished: None,
            last_stream_render: None,
            id: 0,
            sender,
            receiver,
            question: String::new(),
            view: None,
            rendered: None,
            anchor: None,
            anchor_ready: false,
            forced_wrist: false,
            drag: None,
            head_pose: None,
            buttons: Vec::new(),
            pages: 1,
            labels: super::wrist_labels::WristLabels::default(),
            pointer: Pointer::default(),
        }
    }

    pub fn set_service(&mut self, service: VisionService) {
        self.service = Some(service);
    }

    pub fn set_labels(&mut self, labels: super::wrist_labels::WristLabels) {
        if self.labels != labels {
            self.labels = labels;
            self.invalidate_render();
        }
    }

    pub fn enabled(&self) -> bool {
        self.service
            .as_ref()
            .is_some_and(|service| service.is_enabled_for(VisionMode::Vr))
    }

    pub fn visible(&self) -> bool {
        self.view.is_some()
    }

    pub fn capturing(&self) -> bool {
        self.pending_capture.is_some()
    }

    pub fn busy(&self) -> bool {
        self.session.is_some() || self.task.is_some() || self.pending_capture.is_some()
    }

    pub fn draft(&self) -> Option<String> {
        self.session.as_ref().map(VisionSession::draft)
    }

    pub fn listening_label(&self) -> &str {
        self.labels.text("listening")
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn needs_fast_tick(&self) -> bool {
        self.drag.is_some()
            || (!self.forced_wrist && self.anchor.is_some_and(|anchor| anchor.follow_view))
    }

    pub fn clear(&mut self) {
        self.id = self.id.wrapping_add(1);
        self.session = None;
        self.pending_capture = None;
        if let Some(task) = self.image.take() {
            task.abort();
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.configuration = None;
        self.started = None;
        self.finished = None;
        self.last_stream_render = None;
        self.question.clear();
        self.view = None;
        self.rendered = None;
        self.anchor = None;
        self.anchor_ready = false;
        self.forced_wrist = false;
        self.drag = None;
        self.head_pose = None;
        self.buttons.clear();
        self.pages = 1;
        self.pointer = Pointer::default();
    }

    fn fail(&mut self, error: String) {
        let config = self.configuration.clone();
        let question = if !self.question.is_empty() {
            self.question.clone()
        } else {
            self.view
                .as_ref()
                .map(|view| view.source.clone())
                .unwrap_or_default()
        };
        let pinned = self.view.as_ref().is_some_and(|view| view.pinned);
        self.clear();
        self.configuration = config;
        let mut view = Self::view("visionError", &question, &error);
        view.pinned = pinned;
        self.view = Some(view);
        self.finished = Some(Instant::now());
    }

    fn view(status: &str, question: &str, answer: &str) -> View {
        View {
            mode: ViewMode::Vision,
            source: question.into(),
            translation: answer.into(),
            translation_label: "answer".into(),
            title: "visionTitle".into(),
            status: status.into(),
            detail: String::new(),
            block_index: 0,
            block_count: 0,
            page: 0,
            pinned: false,
            world_anchored: false,
            follow_view: false,
            source_only: false,
            language_count: 0,
            hovered: None,
        }
    }

    pub fn tick(&mut self) {
        if let (Some(service), Some(config)) = (&self.service, &self.configuration)
            && !service.configuration_matches(config)
        {
            self.clear();
        }
        if self.session.is_some()
            && self
                .started
                .zip(self.configuration.as_ref())
                .is_some_and(|(start, config)| {
                    start.elapsed().as_secs_f64() >= f64::from(config.max_capture_seconds)
                })
        {
            self.fail("Recording timed out. Release the trigger and ask again.".into());
        }
        if let Some(error) = self.session.as_ref().and_then(VisionSession::error) {
            self.fail(error);
        }
        if let Some(session) = &self.session {
            self.question = session.draft();
            if let Some(view) = &mut self.view {
                view.source = self.question.clone();
            }
        }
        while let Ok(update) = self.receiver.try_recv() {
            match update {
                Update::Anchor(id, anchor) if id == self.id => {
                    self.anchor = anchor;
                    self.anchor_ready = true;
                }
                Update::Progress(id, progress) if id == self.id => {
                    let world_mode = self.world_mode();
                    match progress {
                        VisionProgress::FinalizingAsr => {
                            if let Some(view) = &mut self.view {
                                view.status = "finalizing".into();
                            } else if world_mode {
                                self.view = Some(Self::view("finalizing", &self.question, ""));
                            }
                        }
                        VisionProgress::Requesting { question } => {
                            self.question = question.clone();
                            if let Some(view) = &mut self.view {
                                view.status = "requesting".into();
                                view.source = question;
                            } else if world_mode {
                                self.view = Some(Self::view("requesting", &question, ""));
                            }
                        }
                        VisionProgress::Streaming { question, answer } => {
                            self.question = question.clone();
                            if let Some(view) = &mut self.view {
                                view.status = "streaming".into();
                                view.source = question;
                                view.translation = answer;
                            } else if world_mode {
                                self.view = Some(Self::view("streaming", &question, &answer));
                            }
                        }
                    }
                }
                Update::Finished(id, result) if id == self.id => {
                    self.task = None;
                    match result {
                        Ok(answer) => {
                            let mut view = Self::view("complete", &answer.question, &answer.answer);
                            if let Some(previous) = &self.view {
                                view.pinned = previous.pinned;
                            }
                            self.view = Some(view);
                            self.finished = Some(Instant::now());
                        }
                        Err(error) => self.fail(error),
                    }
                }
                _ => {}
            }
        }
        if let Some(view) = &mut self.view {
            view.detail = if let (Some(started), Some(config)) = (self.started, &self.configuration)
            {
                format!(
                    "{} / {} s",
                    started.elapsed().as_secs(),
                    config.max_capture_seconds
                )
            } else if let (Some(finished), Some(config)) = (self.finished, &self.configuration) {
                if view.pinned {
                    self.labels.text("pinned").into()
                } else {
                    self.labels.text("hideAfter").replace(
                        "{{seconds}}",
                        &((config.display_seconds - finished.elapsed().as_secs_f32())
                            .max(0.)
                            .ceil() as u32)
                            .to_string(),
                    )
                }
            } else {
                String::new()
            };
        }
        if self
            .finished
            .zip(self.configuration.as_ref())
            .is_some_and(|(finished, config)| {
                self.drag.is_none()
                    && !self.view.as_ref().is_some_and(|view| view.pinned)
                    && finished.elapsed().as_secs_f32() > config.display_seconds
            })
        {
            self.clear();
        }
    }

    fn world_mode(&self) -> bool {
        self.configuration
            .as_ref()
            .is_some_and(|config| config.display_mode == VisionDisplayMode::World)
    }

    /// Freeze the image on press before opening question audio.
    pub fn begin(&mut self, backend: &mut Backend, selection: &Selection) {
        self.clear();
        let Some(service) = &self.service else {
            return;
        };
        let config = service.configuration();
        self.configuration = Some(config.clone());
        let world_mode = config.display_mode == VisionDisplayMode::World;
        let capture_config = VrOcrConfig {
            display_mode: if world_mode {
                VrOcrDisplayMode::Stereo
            } else {
                VrOcrDisplayMode::Wrist
            },
            ..VrOcrConfig::default()
        };
        if let Err(error) = backend.begin_ocr_capture(&capture_config, Some(selection)) {
            self.fail(error);
            return;
        }
        let session = match service.begin() {
            Ok(session) => session,
            Err(error) => {
                backend.cancel_ocr_capture();
                self.fail(error);
                return;
            }
        };
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.pending_capture = Some(PendingCapture {
            selection: selection.clone(),
            sender,
        });
        self.session = Some(session);
        self.started = Some(Instant::now());
        self.anchor_ready = !world_mode;
        let id = self.id;
        let update_sender = self.sender.clone();
        let selection = selection.clone();
        self.image = Some(tauri::async_runtime::spawn(async move {
            let capture = receiver
                .await
                .map_err(|_| "Visual image unavailable".to_string())??;
            tauri::async_runtime::spawn_blocking(move || {
                if world_mode {
                    let anchor = compute_vision_anchor(&capture, &selection);
                    let _ = update_sender.send(Update::Anchor(id, anchor));
                }
                let eye = capture
                    .eyes
                    .into_iter()
                    .next()
                    .ok_or_else(|| "Missing left eye capture".to_string())?;
                let image =
                    selection.crop_for_vision(&eye, config.image_max_edge.clamp(1, 4096))?;
                prepare_image(image, &config)
            })
            .await
            .map_err(|error| format!("Image encoding failed: {error}"))?
        }));
    }

    pub fn poll_capture(&mut self, backend: &mut Backend) {
        if self.pending_capture.is_none() {
            return;
        }
        match backend.poll_ocr_capture() {
            Ok(None) => {}
            Ok(Some(capture)) => {
                let pending = self.pending_capture.take().expect("pending capture");
                let result = if capture.scene_pid != pending.selection.scene_pid
                    || capture.origin != pending.selection.origin
                {
                    Err("Scene changed before visual capture".into())
                } else if capture.eyes.is_empty() {
                    Err("Missing left eye capture".into())
                } else {
                    Ok(capture)
                };
                let failure = result.as_ref().err().cloned();
                let _ = pending.sender.send(result);
                if let Some(error) = failure {
                    self.fail(error);
                }
            }
            Err(error) => {
                let pending = self.pending_capture.take().expect("pending capture");
                let _ = pending.sender.send(Err(error.clone()));
                self.fail(error);
            }
        }
    }

    pub fn trigger(&mut self, trigger: &TriggerUpdate) {
        if trigger.lost && self.session.is_some() {
            self.fail("Trigger input was lost. Release the trigger and ask again.".into());
            return;
        }
        if !trigger.released {
            return;
        }
        let Some(mut session) = self.session.take() else {
            return;
        };
        // This must happen on the VR worker, before spawning or waiting for encoding.
        self.question = session.draft();
        if let Some(view) = &mut self.view {
            view.source = self.question.clone();
            view.status = "finalizing".into();
        } else if self.world_mode() {
            self.view = Some(Self::view("finalizing", &self.question, ""));
        }
        session.release();
        self.started = None;
        let Some(image) = self.image.take() else {
            self.fail("Visual image unavailable".into());
            return;
        };
        let id = self.id;
        let sender = self.sender.clone();
        self.task = Some(tauri::async_runtime::spawn(async move {
            let progress_sender = sender.clone();
            let result = async {
                let image = image
                    .await
                    .map_err(|error| format!("Image encoding failed: {error}"))??;
                session
                    .answer(image, move |progress| {
                        let _ = progress_sender.send(Update::Progress(id, progress));
                    })
                    .await
            }
            .await;
            let _ = sender.send(Update::Finished(id, result));
        }));
    }

    pub fn action(&mut self, action: Action) {
        if action == Action::Close {
            self.clear();
            return;
        }
        if let Some(view) = &mut self.view {
            if view.busy()
                && view.status != "streaming"
                && matches!(action, Action::PreviousPage | Action::NextPage)
            {
                return;
            }
            match action {
                Action::PreviousPage => view.page = view.page.saturating_sub(1),
                Action::NextPage => view.page = (view.page + 1).min(self.pages.saturating_sub(1)),
                Action::TogglePin => view.pinned.toggle(),
                Action::AnchorWrist => {
                    self.drag = None;
                    self.forced_wrist = true;
                    if let Some(anchor) = &mut self.anchor {
                        anchor.follow_view = false;
                        anchor.head_relative = None;
                    }
                }
                Action::ToggleFollowView => {
                    if !self.forced_wrist
                        && let Some(anchor) = &mut self.anchor
                    {
                        anchor.follow_view.toggle();
                        anchor.head_relative = if anchor.follow_view {
                            self.head_pose.map(|head| {
                                transform::compose(transform::inverse(head), anchor.pose)
                            })
                        } else {
                            None
                        };
                    }
                }
                _ => {}
            }
            if self.finished.is_some() {
                self.finished = Some(Instant::now());
            }
        }
    }

    fn effective_wrist_config(
        config: &VisionConfig,
        subtitle_wrist: &vrcs_core::VrOverlayWristConfig,
    ) -> vrcs_core::VrOcrWristConfig {
        let mut wrist = vrcs_core::VrOcrWristConfig::from(subtitle_wrist);
        if let Some(vision_wrist) = &config.wrist {
            wrist.opacity = vision_wrist.opacity;
            wrist.font_size_px = vision_wrist.font_size_px;
        }
        wrist
    }

    fn grab_start(
        &mut self,
        device: u32,
        controller: [[f32; 4]; 3],
        panel: [[f32; 4]; 3],
        origin: SpaceId,
        scene_pid: u32,
        width_m: f32,
    ) {
        if self.drag.is_some() {
            return;
        }
        let (depth_m, stereo_measured) = self
            .anchor
            .map_or((1.2, false), |a| (a.depth_m, a.stereo_measured));
        self.drag = Some(VisionDrag {
            device,
            relative: transform::compose(transform::inverse(controller), panel),
            pose: panel,
            origin,
            scene_pid,
            width_m,
            depth_m,
            stereo_measured,
            last_tick: Instant::now(),
        });
    }

    fn grab_move(
        &mut self,
        device: u32,
        controller: [[f32; 4]; 3],
        ray: Option<[[f32; 4]; 3]>,
        scroll_y: f32,
        dt_secs: f32,
    ) {
        if let Some(drag) = &mut self.drag
            && drag.device == device
        {
            drag.update(controller, ray, scroll_y, dt_secs);
        }
    }

    fn grab_release(&mut self, device: u32) {
        let Some(drag) = self.drag.take_if(|d| d.device == device) else {
            return;
        };
        let follow_view =
            !self.forced_wrist && self.anchor.is_some_and(|anchor| anchor.follow_view);
        let head_relative = follow_view
            .then(|| {
                self.head_pose
                    .map(|head| transform::compose(transform::inverse(head), drag.pose))
            })
            .flatten();
        self.anchor = Some(VisionAnchor {
            origin: drag.origin,
            scene_pid: drag.scene_pid,
            pose: drag.pose,
            width_m: drag.width_m,
            depth_m: drag.depth_m,
            stereo_measured: drag.stereo_measured,
            follow_view,
            head_relative,
        });
        self.anchor_ready = true;
        self.forced_wrist = false;
        if self.finished.is_some() {
            self.finished = Some(Instant::now());
        }
    }

    pub fn pointer(
        &mut self,
        events: &[LaserEvent],
        focused: bool,
        backend: &Backend,
        subtitle_wrist: &vrcs_core::VrOverlayWristConfig,
    ) {
        self.head_pose = backend.ocr_tracking().ok().map(|t| t.0);
        if let Some(device) = self.drag.as_ref().map(|d| d.device) {
            if let Some(ctrl) = backend.controller_pose(DeviceId(device)) {
                let (ray, scroll_y) = drag_hand_input(backend, device, ctrl.space);
                let dt = self
                    .drag
                    .as_mut()
                    .map_or(0.0, |drag| drag.take_dt(Instant::now()));
                self.grab_move(device, ctrl.pose, ray, scroll_y, dt);
            } else {
                self.drag = None;
            }
        }
        for event in events.iter().copied() {
            match event {
                LaserEvent::Grab { device } => {
                    if let (Ok((_, pid, origin)), Some(ctrl), Some(config)) = (
                        backend.ocr_tracking(),
                        backend.controller_pose(DeviceId(device)),
                        &self.configuration,
                    ) {
                        let current = (!self.forced_wrist).then_some(self.anchor).flatten();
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
                            self.grab_start(device, ctrl.pose, panel, origin, pid, width_m);
                        }
                    }
                    continue;
                }
                LaserEvent::Release { device } => {
                    self.grab_release(device);
                    continue;
                }
                LaserEvent::Cancel { device } => {
                    let _ = self.drag.take_if(|d| d.device == device);
                    continue;
                }
                _ => {}
            }
            let hovered = event.point().and_then(|[x, y]| {
                self.buttons
                    .iter()
                    .find(|button| {
                        let [left, top, right, bottom] = button.bounds;
                        x >= left && x < right && y >= top && y < bottom
                    })
                    .map(|button| button.action)
            });
            if let Some(view) = &mut self.view {
                view.hovered = hovered;
            }
            if let Some(action) = self.pointer.event(event, hovered) {
                self.action(action);
            }
        }
        if (!focused || self.view.is_none()) && self.drag.is_none() {
            self.pointer = Pointer::default();
            if let Some(view) = &mut self.view {
                view.hovered = None;
            }
        }
    }

    pub fn invalidate_render(&mut self) {
        self.rendered = None;
        self.buttons.clear();
        self.pointer = Pointer::default();
    }

    pub fn input_revision(&self) -> u64 {
        super::ocr_wrist::input_revision(self.rendered.as_ref(), self.id)
    }

    pub fn render_with_cadence(
        &mut self,
        app: &AppHandle,
        backend: &mut Backend,
        surface: &mut SurfaceRenderer,
        subtitle_wrist: &vrcs_core::VrOverlayWristConfig,
        business: bool,
    ) -> Result<bool, String> {
        let (Some(view), Some(config)) = (&mut self.view, &self.configuration) else {
            return Ok(false);
        };
        let world_mode = config.display_mode == VisionDisplayMode::World;
        let wrist = Self::effective_wrist_config(config, subtitle_wrist);
        let interactive = self.session.is_none();
        let placed_world = if let Some(drag) = &self.drag {
            backend.ensure_ocr_wrist_world(drag.origin, drag.pose, drag.width_m, interactive)?;
            true
        } else if !self.forced_wrist
            && let Some(anchor) = &mut self.anchor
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
                backend.ensure_ocr_wrist_world(
                    anchor.origin,
                    anchor.pose,
                    anchor.width_m,
                    interactive,
                )?;
                true
            } else {
                self.anchor = None;
                false
            }
        } else {
            false
        };
        if !placed_world {
            if world_mode
                && !self.forced_wrist
                && !self.anchor_ready
                && (self.pending_capture.is_some() || view.busy())
            {
                return Ok(false);
            }
            if !backend.ensure_ocr_wrist(&wrist, interactive)?.available {
                return Ok(false);
            }
        }
        if self.drag.is_none() {
            view.world_anchored = !self.forced_wrist && self.anchor.is_some();
            view.follow_view =
                !self.forced_wrist && self.anchor.is_some_and(|anchor| anchor.follow_view);
        }
        backend.set_opacity(OverlayKind::OcrWrist, wrist.opacity)?;
        let hovered = super::surface_protocol::reader_hover(view.hovered);
        let pressed = self.drag.is_some().then_some(READER_DRAG_REGION);
        let is_streaming = view.status == "streaming";
        let throttle_stream = is_streaming
            && self
                .rendered
                .as_ref()
                .is_some_and(|rendered| rendered.status == "streaming")
            && self
                .last_stream_render
                .is_some_and(|last| last.elapsed() < std::time::Duration::from_millis(120));
        if !business || throttle_stream {
            let visible = surface.refresh(
                app,
                backend,
                OverlayKind::OcrWrist,
                Some((hovered, pressed, None)),
            )?;
            if visible {
                backend.show(OverlayKind::OcrWrist)?;
            } else {
                backend.hide(OverlayKind::OcrWrist);
            }
            return Ok(visible);
        }
        let mut reader = view.clone();
        reader.hovered = None;
        let dark = app
            .state::<super::runtime::Manager>()
            .controls
            .lock()
            .map(|hub| hub.dark())
            .unwrap_or(false);
        let visible = surface.present(
            app,
            backend,
            OverlayKind::OcrWrist,
            SurfaceView::Reader {
                dark,
                labels: self.labels.clone(),
                reader,
                font_size: wrist.font_size_px,
                opacity: 0.9,
            },
            hovered,
            pressed,
        )?;
        self.last_stream_render = is_streaming.then(Instant::now);
        self.buttons.clear();
        if let Some(layout) = app.state::<SurfaceHub>().layout(SurfaceId::Reader) {
            view.page = view.page.min(layout.page_count.saturating_sub(1));
            self.pages = layout.page_count;
            self.buttons = layout.reader_buttons();
            self.rendered = Some(view.clone());
        }
        if !visible {
            backend.hide(OverlayKind::OcrWrist);
            return Ok(false);
        }
        backend.show(OverlayKind::OcrWrist)?;
        Ok(true)
    }
}

impl Drop for VisionRuntime {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(crate) fn compute_vision_anchor(
    capture: &StereoCapture,
    selection: &Selection,
) -> Option<VisionAnchor> {
    let eye0 = capture.eyes.first()?;
    let quad = selection.project(eye0)?;

    let mut stereo_measured = false;
    let mut z_med = 1.25_f32;
    if capture.eyes.len() >= 2 {
        let bilerp = |u: f32, v: f32| -> [f32; 2] {
            [
                (1.0 - v) * ((1.0 - u) * quad[0][0] + u * quad[1][0])
                    + v * ((1.0 - u) * quad[3][0] + u * quad[2][0]),
                (1.0 - v) * ((1.0 - u) * quad[0][1] + u * quad[1][1])
                    + v * ((1.0 - u) * quad[3][1] + u * quad[2][1]),
            ]
        };
        let sub_quads = vec![
            [
                bilerp(0.0, 0.0),
                bilerp(0.5, 0.0),
                bilerp(0.5, 0.5),
                bilerp(0.0, 0.5),
            ],
            [
                bilerp(0.5, 0.0),
                bilerp(1.0, 0.0),
                bilerp(1.0, 0.5),
                bilerp(0.5, 0.5),
            ],
            [
                bilerp(0.0, 0.5),
                bilerp(0.5, 0.5),
                bilerp(0.5, 1.0),
                bilerp(0.0, 1.0),
            ],
            [
                bilerp(0.5, 0.5),
                bilerp(1.0, 0.5),
                bilerp(1.0, 1.0),
                bilerp(0.5, 1.0),
            ],
        ];
        let depth_map = super::ocr_stereo::estimate_block_depths(
            &[&capture.eyes[0], &capture.eyes[1]],
            &[sub_quads],
        );
        let mut depths: Vec<f32> = depth_map.block_points[0]
            .iter()
            .map(|p| -p.point_eye0[2])
            .filter(|z| z.is_finite() && (0.35..=12.0).contains(z))
            .collect();
        if depths.len() >= 5 {
            depths.sort_by(f32::total_cmp);
            z_med = depths[depths.len() / 2];
            stereo_measured = true;
        }
    }

    let d_card = (z_med - 0.05).clamp(0.65, 3.5);
    let width_m = (d_card * 0.38).clamp(0.24, 1.25);

    let eye0_pose = transform::compose(eye0.head_pose, eye0.eye_to_head);
    let mut world_corners = [[0.0_f32; 3]; 4];
    let mut obj_center = [0.0_f32; 3];
    for (i, &px) in quad.iter().enumerate() {
        let ray = eye_ray(eye0, px)?;
        let p_eye = [ray[0] * d_card, ray[1] * d_card, ray[2] * d_card];
        let p_world: [f32; 3] = std::array::from_fn(|r| {
            eye0_pose[r][3] + (0..3).map(|c| eye0_pose[r][c] * p_eye[c]).sum::<f32>()
        });
        world_corners[i] = p_world;
        for c in 0..3 {
            obj_center[c] += p_world[c] * 0.25;
        }
    }

    let head_pos = [
        eye0.head_pose[0][3],
        eye0.head_pose[1][3],
        eye0.head_pose[2][3],
    ];
    let horiz_norm = |v: [f32; 3]| -> Option<[f32; 3]> {
        let len = v[0].hypot(v[2]);
        (len.is_finite() && len > 1e-5).then_some([v[0] / len, 0.0, v[2] / len])
    };
    let y_axis = [0.0_f32, 1.0, 0.0];
    let z_init = horiz_norm([
        head_pos[0] - obj_center[0],
        0.0,
        head_pos[2] - obj_center[2],
    ])
    .or_else(|| horiz_norm([eye0.head_pose[0][2], 0.0, eye0.head_pose[2][2]]))
    .unwrap_or([0.0, 0.0, 1.0]);
    let x_init = [z_init[2], 0.0, -z_init[0]];

    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut sel_half_w = 0.0_f32;
    let mut sel_half_h = 0.0_f32;
    for corner in world_corners {
        let delta = [
            corner[0] - obj_center[0],
            corner[1] - obj_center[1],
            corner[2] - obj_center[2],
        ];
        sel_half_w = sel_half_w.max(dot(delta, x_init).abs());
        sel_half_h = sel_half_h.max(dot(delta, y_axis).abs());
    }
    sel_half_w = sel_half_w.min(d_card * 0.45);
    sel_half_h = sel_half_h.min(d_card * 0.40);

    let gap = 0.04 * (d_card / 1.5).clamp(0.6, 1.5);
    let side_offset = sel_half_w + width_m * 0.5 + gap;
    let center_px_x = quad.iter().map(|p| p[0]).sum::<f32>() * 0.25;
    let card_center = if side_offset <= d_card * 0.55 {
        let dir = if center_px_x > eye0.image.width as f32 * 0.60 {
            -1.0
        } else {
            1.0
        };
        [
            obj_center[0] + x_init[0] * (dir * side_offset),
            obj_center[1],
            obj_center[2] + x_init[2] * (dir * side_offset),
        ]
    } else {
        let up_offset = (sel_half_h + width_m * 0.5 + gap).min(d_card * 0.45);
        [obj_center[0], obj_center[1] + up_offset, obj_center[2]]
    };

    let z_axis = horiz_norm([
        head_pos[0] - card_center[0],
        0.0,
        head_pos[2] - card_center[2],
    ])
    .unwrap_or(z_init);
    let x_axis = [z_axis[2], 0.0, -z_axis[0]];
    let pose = [
        [x_axis[0], y_axis[0], z_axis[0], card_center[0]],
        [x_axis[1], y_axis[1], z_axis[1], card_center[1]],
        [x_axis[2], y_axis[2], z_axis[2], card_center[2]],
    ];

    Some(VisionAnchor {
        origin: capture.origin,
        scene_pid: capture.scene_pid,
        pose,
        width_m,
        depth_m: d_card,
        stereo_measured,
        follow_view: false,
        head_relative: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_preserves_pixels_and_bounds() {
        let image = Texture {
            width: 4,
            height: 2,
            pixels: (0..32).collect(),
        };
        let result = resize(&image, 2);
        assert_eq!((result.width, result.height), (2, 1));
        assert_eq!(result.pixels, vec![10, 11, 12, 13, 18, 19, 20, 21]);
    }
    #[test]
    fn completed_answer_keeps_pin_and_starts_at_the_first_page() {
        let mut runtime = VisionRuntime::new();
        let mut view = VisionRuntime::view("Requesting answer", "question", "");
        view.pinned = true;
        view.page = 2;
        runtime.view = Some(view);
        runtime
            .sender
            .send(Update::Finished(
                runtime.id,
                Ok(VisionAnswer {
                    question: "question".into(),
                    answer: "answer".into(),
                }),
            ))
            .unwrap();
        runtime.tick();
        let view = runtime.view.as_ref().unwrap();
        assert!(view.pinned);
        assert_eq!(view.page, 0);
        assert_eq!(view.translation, "answer");
    }

    #[test]
    fn finalizing_speech_preserves_the_recognized_question() {
        let mut runtime = VisionRuntime::new();
        runtime.view = Some(VisionRuntime::view("Listening", "recognized question", ""));
        runtime
            .sender
            .send(Update::Progress(runtime.id, VisionProgress::FinalizingAsr))
            .unwrap();
        runtime.tick();
        assert_eq!(runtime.view.as_ref().unwrap().source, "recognized question");
    }

    #[test]
    fn paging_is_disabled_while_busy_and_close_hides_view() {
        let mut runtime = VisionRuntime::new();
        runtime.view = Some(VisionRuntime::view("complete", "question", "answer"));
        runtime.pages = 3;
        runtime.view.as_mut().unwrap().status = "requesting".into();
        runtime.action(Action::NextPage);
        let view = runtime.view.as_ref().unwrap();
        assert_eq!(view.page, 0);
        runtime.action(Action::Close);
        assert!(!runtime.visible());
    }

    #[test]
    fn render_reset_keeps_the_answer_and_requires_a_fresh_upload() {
        let mut runtime = VisionRuntime::new();
        let view = VisionRuntime::view("Ready", "question", "answer");
        runtime.view = Some(view.clone());
        runtime.rendered = Some(view.clone());
        runtime.buttons.push(Button {
            action: Action::Close,
            bounds: [0.0, 0.0, 1.0, 1.0],
        });
        runtime.invalidate_render();
        assert_eq!(runtime.view.as_ref(), Some(&view));
        assert!(runtime.rendered.is_none());
        assert!(runtime.buttons.is_empty());
        runtime.clear();
        assert!(runtime.view.is_none());
    }

    #[test]
    fn old_results_are_rejected_after_cancel() {
        let mut runtime = VisionRuntime::new();
        let id = runtime.id;
        runtime.clear();
        runtime
            .sender
            .send(Update::Finished(id, Err("late".into())))
            .unwrap();
        runtime.tick();
        assert!(!runtime.visible());
    }

    #[test]
    fn wrist_panel_stays_hidden_until_model_returns_result() {
        let mut runtime = VisionRuntime::new();
        runtime.question = "recognized question".into();
        assert!(!runtime.visible());

        runtime
            .sender
            .send(Update::Progress(runtime.id, VisionProgress::FinalizingAsr))
            .unwrap();
        runtime.tick();
        assert!(!runtime.visible());
        assert_eq!(runtime.question, "recognized question");

        runtime
            .sender
            .send(Update::Progress(
                runtime.id,
                VisionProgress::Requesting {
                    question: "final question".into(),
                },
            ))
            .unwrap();
        runtime.tick();
        assert!(!runtime.visible());
        assert_eq!(runtime.question, "final question");

        runtime
            .sender
            .send(Update::Finished(
                runtime.id,
                Ok(VisionAnswer {
                    question: "final question".into(),
                    answer: "model answer".into(),
                }),
            ))
            .unwrap();
        runtime.tick();
        assert!(runtime.visible());
        let view = runtime.view.as_ref().unwrap();
        assert_eq!(view.status, "complete");
        assert_eq!(view.source, "final question");
        assert_eq!(view.translation, "model answer");
    }

    #[test]
    fn error_while_hidden_shows_wrist_error_with_preserved_question() {
        let mut runtime = VisionRuntime::new();
        runtime.question = "final question".into();
        assert!(!runtime.visible());

        runtime
            .sender
            .send(Update::Finished(runtime.id, Err("network failed".into())))
            .unwrap();
        runtime.tick();
        assert!(runtime.visible());
        let view = runtime.view.as_ref().unwrap();
        assert_eq!(view.status, "visionError");
        assert_eq!(view.source, "final question");
        assert_eq!(view.translation, "network failed");
    }

    #[test]
    fn compute_vision_anchor_tracks_depth_clamps_far_and_falls_back_on_uniform() {
        let identity = transform::matrix(0.0, 0.0, 0.0, [0.0, 0.0, 0.0]);
        let selection = Selection::from_corners(
            [[-0.25, 0.25, -1.0], [0.25, -0.25, -1.0]],
            identity,
            1,
            SpaceId(1),
        )
        .unwrap();
        let temp_eyes = super::super::ocr_stereo::tests::make_textured_stereo(
            1.4,
            [0.0, 0.0],
            [[80.0, 60.0], [240.0, 60.0], [240.0, 180.0], [80.0, 180.0]],
            true,
        );
        let quad = selection.project(&temp_eyes[0]).unwrap();

        let make_capture = |eyes| StereoCapture {
            eyes,
            pose: identity,
            scene_pid: 1,
            captured_at: Instant::now(),
            origin: SpaceId(1),
            motion: Default::default(),
        };

        let near = make_capture(
            super::super::ocr_stereo::tests::make_textured_stereo(1.4, [0.0, 0.0], quad, false)
                .to_vec(),
        );
        let near_anchor = compute_vision_anchor(&near, &selection).unwrap();
        assert!(near_anchor.stereo_measured);
        assert!(
            (near_anchor.depth_m - 1.35).abs() < 0.08,
            "got {}",
            near_anchor.depth_m
        );
        assert!(
            (near_anchor.pose[0][3]).abs() > 0.2,
            "expected side offset from object"
        );
        assert_eq!(
            near_anchor.pose[1][1], 1.0,
            "expected gravity-upright Y axis"
        );

        let far = make_capture(
            super::super::ocr_stereo::tests::make_textured_stereo(8.0, [0.0, 0.0], quad, false)
                .to_vec(),
        );
        let far_anchor = compute_vision_anchor(&far, &selection).unwrap();
        assert_eq!(far_anchor.depth_m, 3.5);
        assert!(far_anchor.width_m > near_anchor.width_m);

        let uniform = make_capture(
            super::super::ocr_stereo::tests::make_textured_stereo(2.0, [0.0, 0.0], quad, true)
                .to_vec(),
        );
        let fallback_anchor = compute_vision_anchor(&uniform, &selection).unwrap();
        assert!(!fallback_anchor.stereo_measured);
        assert!((fallback_anchor.depth_m - 1.2).abs() < 1e-4);

        let wide_selection = Selection::from_corners(
            [[-0.9, 0.2, -1.0], [0.9, -0.2, -1.0]],
            identity,
            1,
            SpaceId(1),
        )
        .unwrap();
        let wide_anchor = compute_vision_anchor(&uniform, &wide_selection).unwrap();
        assert!(
            wide_anchor.pose[1][3] > 0.1,
            "expected wide selection card above, got y={}",
            wide_anchor.pose[1][3]
        );
    }

    #[test]
    fn world_mode_shows_thinking_card_during_request_and_clears_anchor() {
        let mut runtime = VisionRuntime::new();
        runtime.configuration = Some(VisionConfig {
            display_mode: VisionDisplayMode::World,
            ..Default::default()
        });
        runtime.question = "what is this?".into();

        runtime
            .sender
            .send(Update::Progress(runtime.id, VisionProgress::FinalizingAsr))
            .unwrap();
        runtime
            .sender
            .send(Update::Progress(
                runtime.id,
                VisionProgress::Requesting {
                    question: "what is this sign?".into(),
                },
            ))
            .unwrap();
        runtime.anchor = Some(VisionAnchor {
            origin: SpaceId(1),
            scene_pid: 1,
            pose: transform::matrix(0.0, 0.0, 0.0, [0.0, 0.0, -1.2]),
            width_m: 0.45,
            depth_m: 1.2,
            stereo_measured: true,
            follow_view: false,
            head_relative: None,
        });
        runtime.anchor_ready = true;
        runtime.tick();

        assert!(runtime.visible());
        let view = runtime.view.as_ref().unwrap();
        assert_eq!(view.status, "requesting");
        assert_eq!(view.source, "what is this sign?");

        runtime.clear();
        assert!(!runtime.visible());
        assert!(runtime.anchor.is_none());
        assert!(!runtime.anchor_ready);
    }

    #[test]
    fn world_drag_pin_wrist_attach_and_follow_view_behave_consistently() {
        let mut runtime = VisionRuntime::new();
        runtime.configuration = Some(VisionConfig::default());
        runtime.view = Some(VisionRuntime::view("complete", "q", "a"));
        runtime.head_pose = Some(transform::matrix(0.0, 0.0, 0.0, [0.0, 1.5, 0.0]));

        let initial_pose = transform::matrix(0.0, 0.0, 0.0, [0.2, 1.5, -1.2]);
        let ctrl_start = transform::matrix(0.0, 0.0, 0.0, [0.1, 1.1, -0.4]);
        let ctrl_moved = transform::matrix(0.0, 0.0, 0.0, [0.4, 1.3, -0.5]);

        runtime.grab_start(2, ctrl_start, initial_pose, SpaceId(1), 7, 0.42);
        assert!(runtime.dragging());
        assert!(runtime.needs_fast_tick());
        runtime.grab_move(2, ctrl_moved, None, 0.0, 0.016);
        runtime.grab_release(2);
        assert!(!runtime.dragging());
        let anchored = runtime.anchor.expect("world anchor after drag");
        assert!((anchored.pose[0][3] - 0.5).abs() < 1e-4);
        assert!((anchored.pose[1][3] - 1.7).abs() < 1e-4);
        assert!((anchored.pose[2][3] + 1.3).abs() < 1e-4);

        runtime.action(Action::TogglePin);
        assert!(runtime.view.as_ref().unwrap().pinned);
        runtime.action(Action::ToggleFollowView);
        assert!(runtime.anchor.unwrap().follow_view);
        assert!(runtime.anchor.unwrap().head_relative.is_some());
        assert!(runtime.needs_fast_tick());

        runtime.action(Action::AnchorWrist);
        assert!(runtime.forced_wrist);
        assert!(!runtime.anchor.unwrap().follow_view);
        assert!(!runtime.needs_fast_tick());
    }

    #[test]
    fn vision_drag_thumbstick_adjusts_distance_and_persists_into_anchor() {
        let mut runtime = VisionRuntime::new();
        runtime.configuration = Some(VisionConfig::default());
        runtime.view = Some(VisionRuntime::view("complete", "q", "a"));
        runtime.head_pose = Some(transform::matrix(0.0, 0.0, 0.0, [0.0, 1.5, 0.0]));

        let initial_pose = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.5, -1.2]);
        let ctrl = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.3, -0.4]);
        let ray = transform::compose(ctrl, transform::matrix(0.0, 0.0, 0.0, [0.0, 0.0, -0.05]));

        runtime.grab_start(2, ctrl, initial_pose, SpaceId(1), 7, 0.42);
        runtime.grab_move(2, ctrl, Some(ray), 1.0, 0.05);
        runtime.grab_move(2, ctrl, Some(ray), -0.5, 0.04);
        runtime.grab_release(2);

        let anchored = runtime.anchor.expect("world anchor after depth drag");
        // Net delta: (+1.0 * 0.05 - 0.5 * 0.04) * 1.2 = 0.036m further along -Z.
        assert!((anchored.pose[2][3] + 1.236).abs() < 1e-4);
    }
}
