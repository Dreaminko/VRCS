//! Development-only interactive preview powered by Rust GPU UI rendering.
use super::control_protocol::{ControlAction, ControlSnapshot, ControlSource};
use super::dashboard::{
    DashboardAction, DashboardChoice, DashboardOption, DashboardSaveState, DashboardState,
    DashboardViewModel, DisplayKind, TargetGroup,
};
use super::gpu_ui::draw::DrawList;
#[cfg(windows)]
use super::gpu_ui::painter_d3d11::{D3d11Painter, D3d11SurfaceTarget};
use super::gpu_ui::{GpuUiEngine, SurfaceRuntimeState};
use super::interaction::{Hit, Key, Kind, Router, Sample, Surface};
use super::layout_edit::{EditPhase, EditTarget, EditToolbarAction, GrabTarget, LayoutEditSession};
use super::ocr_plane::{OcrScene, OcrSceneBlock};
use super::ocr_wrist::{self, Action, LaserEvent, View, ViewMode};
use super::placement::{Mode, Placement, Pose, Request};
use super::player_audio_ui;
use super::presentation::{CaptionLine, CaptionLineKind, MessageSide, WristMessage};
use super::surface_protocol::{
    READER_DRAG_REGION, SurfaceId, SurfaceKey, SurfaceLayout, SurfaceState, SurfaceView,
    reader_action,
};
use super::{dialogue, player_display, transform, wrist_menu};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager as _, State, WebviewWindow};
use vrcs_core::VrOverlayConfig;
use vrcs_core::ocr::{BlockTranslation, TextBlock, TranslatedBlock};

const PANELS: [&str; 15] = [
    "Wrist menu",
    "SteamVR Dashboard",
    "Dialogue",
    "Headset subtitles",
    "OCR reader",
    "Vision answer",
    "OCR selection",
    "Spatial OCR result",
    "OCR progress",
    "Vision recording / confirmation",
    "Dashboard thumbnail",
    "Voice key acquisition",
    "Vision voice draft",
    "Layout edit toolbar",
    "Player audio consent",
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scene {
    Normal,
    Empty,
    Long,
    Partial,
    Expired,
    Busy,
    Unavailable,
    Error,
    Timeout,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Operation {
    Refresh,
    Select {
        panel: u32,
    },
    Scene {
        scene: Scene,
    },
    Pointer {
        input: Input,
    },
    Cancel,
    Advance,
    Reset,
    Dark {
        enabled: bool,
    },
    SaveFailure {
        enabled: bool,
    },
    Tracking {
        available: bool,
    },
    OriginChanged,
    Place {
        mode: Mode,
    },
    Text {
        source: String,
        translation: String,
    },
    Scroll {
        delta: f32,
    },
    EditMode {
        enabled: bool,
    },
    MenuItems {
        items: Vec<vrcs_core::WristMenuItemId>,
    },
    MenuOpacity {
        opacity: f32,
    },
    MenuOpenxrSettings {
        enabled: bool,
    },
}

#[derive(Clone, Copy, Deserialize)]
pub struct Input {
    pub panel: u32,
    pub generation: u32,
    pub revision: u32,
    pub point: Option<[f32; 2]>,
    pub buttons: u8,
    pub depth: f32,
    pub rotation: [f32; 3],
}

#[derive(Serialize)]
pub struct Info {
    session: u32,
    live: bool,
    panels: [&'static str; 15],
    panel: u32,
    scene: Scene,
    generation: u32,
    revision: u32,
    dark: bool,
    fail_save: bool,
    tracking: bool,
    mode: Mode,
    follow_view: bool,
    edit_mode: bool,
    dragging: bool,
    busy: bool,
    pose: Option<Pose>,
    last_action: String,
    frame_id: u64,
    width: u32,
    height: u32,
    has_pointer: bool,
    pointer: Option<[f32; 2]>,
    menu_pointer: bool,
    can_scroll: bool,
    closed: bool,
    menu_items: Vec<vrcs_core::WristMenuItemId>,
    menu_opacity: f32,
    menu_openxr_settings: bool,
}

#[cfg(windows)]
struct PreviewGpu {
    painter: D3d11Painter,
    target: D3d11SurfaceTarget,
}

#[cfg(windows)]
thread_local! {
    static PREVIEW_GPU: RefCell<Option<PreviewGpu>> = const { RefCell::new(None) };
}

enum Effect {
    Control(ControlAction),
    PlayerDisplay(player_display::Action),
    Dashboard(DashboardAction),
    Placement(Request),
}

struct ReaderPreviewDrag {
    relative: Pose,
    pose: Pose,
}

pub struct PreviewState(Mutex<Preview>);

struct Preview {
    session: u32,
    live: bool,
    panel: u32,
    scene: Scene,
    generation: u32,
    revision: u32,
    dirty: bool,
    engine: GpuUiEngine,
    runtime: SurfaceRuntimeState,
    draw_list: Option<DrawList>,
    frame_id: u64,
    frame_rgba: Option<(u64, Vec<u8>)>,
    surface: Option<SurfaceState>,
    layout: Option<SurfaceLayout>,
    controls: ControlSnapshot,
    players: player_display::View,
    menu_ui: wrist_menu::Ui,
    view: DashboardViewModel,
    dashboard: DashboardState,
    router: Router,
    pointer: ocr_wrist::Pointer,
    hover: Option<u8>,
    pressed: Option<u8>,
    hold_progress: Option<f32>,
    cursor: Option<[f32; 2]>,
    placement: Arc<Mutex<Placement>>,
    placement_revision: u64,
    layout_edit: LayoutEditSession,
    edit_config: VrOverlayConfig,
    edit_pending_commit: Option<(u64, Instant)>,
    reader: ocr_wrist::Reader,
    reader_world_anchored: bool,
    reader_follow_view: bool,
    reader_pose: Option<Pose>,
    reader_drag: Option<ReaderPreviewDrag>,
    vision: View,
    vision_pose: Option<Pose>,
    vision_drag: Option<ReaderPreviewDrag>,
    menu_items: Vec<vrcs_core::WristMenuItemId>,
    menu_opacity: f32,
    menu_openxr_settings: bool,
    page_count: usize,
    closed: bool,
    source: String,
    translation: String,
    advance: usize,
    pending: [Option<(bool, Instant)>; super::control_protocol::CONTROL_COUNT],
    player_pending: Option<(player_display::Action, Instant)>,
    fail_save: bool,
    tracking: bool,
    last_action: String,
}

impl Preview {
    fn new(live: bool, placement: Arc<Mutex<Placement>>) -> Self {
        let view: DashboardViewModel = serde_json::from_str(include_str!("preview-fixture.json"))
            .expect("valid preview fixture");
        let mut controls = ControlSnapshot {
            owner_epoch: 1,
            revision: 1,
            ..Default::default()
        };
        for (item, label) in controls.items.iter_mut().zip([
            "Dialogue",
            "Subtitles",
            "OSC",
            "Transcribe",
            "Frame gesture",
            "Network capture",
            "UniText",
            "Mute sync",
            "Translation",
            "OCR",
            "Vision",
        ]) {
            item.available = !live;
            item.label = label.into();
        }
        controls.labels = [
            ("emptyDialogue", "No recent dialogue"),
            (
                "dragHint",
                "Point at the handle and hold grip to drag; move stick up/down to adjust distance",
            ),
            ("anchorWrist", "Attach to wrist"),
            ("anchorWorld", "Anchor in space"),
            ("followView", "Follow view"),
            ("controlBusy", "Working"),
            ("waitingContent", "Enabled, waiting for content"),
            ("settings", "Settings"),
            ("layoutEdit", "Layout edit"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        controls.items[4].requested = view.ocr.gesture;
        controls.items[4].effective = view.ocr.gesture;
        controls.items[4].hidden = !view.ocr_available && !view.vision_available;
        controls.items[5].hidden = !view.network_capture.visible;
        controls.items[6].requested = view.unitext.enabled;
        controls.items[6].effective = view.unitext.enabled;
        controls.items[7].requested = view.osc.mute_sync;
        controls.items[7].effective = view.osc.mute_sync;
        let auto_tl = view.language.mode.value != "source_only";
        controls.items[8].requested = auto_tl;
        controls.items[8].effective = auto_tl;
        controls.items[9].requested = view.ocr.enabled;
        controls.items[9].effective = view.ocr.enabled;
        controls.items[9].hidden = !view.ocr_available;
        controls.items[10].requested = view.vision.enabled;
        controls.items[10].effective = view.vision.enabled;
        controls.items[10].hidden = !view.vision_available;
        let mut dashboard = DashboardState::new();
        dashboard.update_view(&view);
        dashboard.set_interactive(true);
        let mut engine = GpuUiEngine::new();
        let _ = engine.text.set_locale(&view.locale);
        if let Some(dic_root) = std::env::var_os("VRCS_PREVIEW_RUBY_DIC").map(std::path::PathBuf::from) {
            let root = if dic_root.is_file() {
                dic_root
                    .parent()
                    .and_then(|p| p.parent())
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or(dic_root)
            } else {
                dic_root
            };
            let mut ruby_cfg = vrcs_core::RubyConfig::default();
            ruby_cfg.enabled = true;
            let sources = Arc::new(vrcs_core::downloads::DownloadSources::default());
            let svc = vrcs_core::ruby::RubyService::new(root, sources, ruby_cfg);
            let _ = svc.annotate_blocking("食べ物を申し込む", Some("ja"), None);
            engine.set_ruby_service(Some(svc));
        }
        let mut edit_config = VrOverlayConfig {
            enabled: true,
            ..Default::default()
        };
        edit_config.headset.width_m = 1.20;
        edit_config.wrist.width_m = 0.32;
        edit_config.wrist_menu.enabled = true;
        edit_config.wrist_menu.width_m = 0.28;
        edit_config.wrist_menu.items = vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec();
        edit_config.wrist_menu.opacity = 1.0;
        let mut preview = Self {
            session: 0,
            live,
            panel: 0,
            scene: Scene::Normal,
            generation: 1,
            revision: 1,
            dirty: true,
            engine,
            runtime: SurfaceRuntimeState::default(),
            draw_list: None,
            frame_id: 0,
            frame_rgba: None,
            surface: None,
            layout: None,
            controls,
            players: Default::default(),
            menu_ui: Default::default(),
            view,
            dashboard,
            router: Default::default(),
            pointer: Default::default(),
            hover: None,
            pressed: None,
            hold_progress: None,
            cursor: None,
            placement,
            placement_revision: 0,
            layout_edit: LayoutEditSession::default(),
            edit_config,
            edit_pending_commit: None,
            reader: Default::default(),
            reader_world_anchored: true,
            reader_follow_view: false,
            reader_pose: Some(dialogue::in_front(head_pose())),
            reader_drag: None,
            vision: View {
                mode: ViewMode::Vision,
                source: "What does this panel show?".into(),
                translation: String::new(),
                translation_label: "answer".into(),
                target_language: None,
                title: "visionTitle".into(),
                status: "complete".into(),
                detail: String::new(),
                block_index: 0,
                block_count: 1,
                page: 0,
                pinned: false,
                world_anchored: true,
                follow_view: false,
                source_only: false,
                language_count: 1,
                hovered: None,
            },
            vision_pose: Some(dialogue::in_front(head_pose())),
            vision_drag: None,
            menu_items: vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec(),
            menu_opacity: 1.0,
            menu_openxr_settings: false,
            page_count: 1,
            closed: false,
            source: "Welcome to VRCS.\n欢迎使用 VRCS。".into(),
            translation: "You can move while using the overlay.\n操作面板时仍可移动。".into(),
            advance: 0,
            pending: Default::default(),
            player_pending: None,
            fail_save: false,
            tracking: true,
            last_action: "Synthetic content and poses; OpenVR is not initialized.".into(),
        };
        preview.set_scene(Scene::Normal);
        preview
    }

    fn surface_dimensions(&self) -> (u32, u32) {
        self.draw_list
            .as_ref()
            .filter(|_| {
                self.surface
                    .as_ref()
                    .is_some_and(|s| s.key.generation == self.generation)
            })
            .map(|draw| (draw.width, draw.height))
            .or_else(|| self.surface_id().map(SurfaceId::size))
            .unwrap_or((0, 0))
    }

    fn info(&self) -> Info {
        let p = self.placement.lock().expect("vr placement lock");
        let (width, height) = self.surface_dimensions();
        let edit_mode = self.layout_edit.is_active()
            || self.layout_edit.phase == EditPhase::WaitingForDashboardClose;
        let (mode, follow_view, dragging, pose) = if self.panel == 4 {
            let mode = if self.reader_world_anchored {
                Mode::World
            } else {
                Mode::Wrist
            };
            let pose = self
                .reader_drag
                .as_ref()
                .map(|d| d.pose)
                .or_else(|| {
                    self.reader_world_anchored
                        .then_some(self.reader_pose)
                        .flatten()
                })
                .or_else(|| self.tracking.then(wrist_pose));
            (
                mode,
                self.reader_world_anchored && self.reader_follow_view,
                self.reader_drag.is_some(),
                pose,
            )
        } else if matches!(self.panel, 5 | 9) {
            let mode = if self.vision.world_anchored {
                Mode::World
            } else {
                Mode::Wrist
            };
            let pose = self
                .vision_drag
                .as_ref()
                .map(|d| d.pose)
                .or_else(|| {
                    self.vision
                        .world_anchored
                        .then_some(self.vision_pose)
                        .flatten()
                })
                .or_else(|| self.tracking.then(wrist_pose));
            (
                mode,
                self.vision.world_anchored && self.vision.follow_view,
                self.vision_drag.is_some(),
                pose,
            )
        } else if self.panel == 13 {
            (
                p.display_mode(),
                false,
                self.layout_edit.grabbing_target().is_some(),
                self.layout_edit
                    .toolbar_pose
                    .or_else(|| self.tracking.then(head_pose)),
            )
        } else {
            (
                p.display_mode(),
                p.display_mode() == Mode::World && p.follow_view(),
                p.dragging().is_some()
                    || (self.layout_edit.is_active()
                        && self.layout_edit.grabbing_target().is_some()),
                p.absolute_pose().or_else(|| self.tracking.then(wrist_pose)),
            )
        };
        Info {
            session: self.session,
            live: self.live,
            panels: PANELS,
            panel: self.panel,
            scene: self.scene,
            generation: self.generation,
            revision: self.revision,
            dark: self.controls.dark,
            fail_save: self.fail_save,
            tracking: self.tracking,
            mode,
            follow_view,
            edit_mode,
            dragging,
            busy: p.busy() || self.layout_edit.is_saving(),
            pose,
            last_action: self.last_action.clone(),
            frame_id: self.frame_id,
            width,
            height,
            has_pointer: matches!(self.panel, 0 | 1 | 2 | 4 | 5 | 9 | 13 | 14)
                || (self.panel == 3 && self.layout_edit.is_active()),
            pointer: self.surface.as_ref().and_then(|s| s.pointer),
            menu_pointer: self.panel == 0,
            can_scroll: matches!(self.panel, 2 | 4 | 5 | 9 | 14)
                || (self.panel == 1 && self.view.player_audio_notice.is_some()),
            closed: self.closed,
            menu_items: self.menu_items.clone(),
            menu_opacity: self.menu_opacity,
            menu_openxr_settings: self.menu_openxr_settings,
        }
    }

    fn cancel(&mut self) {
        self.router.cancel();
        self.pointer.event(LaserEvent::Leave, None);
        self.dashboard.clear_pointer();
        self.placement
            .lock()
            .expect("vr placement lock")
            .cancel_drag();
        self.layout_edit.cancel_grab();
        self.reader_drag = None;
        self.vision_drag = None;
        self.hover = None;
        self.pressed = None;
        self.hold_progress = None;
        self.cursor = None;
        self.dirty = true;
    }

    fn layout_changed(&mut self) {
        if self.panel == 0 && !self.layout_edit.is_active() {
            self.cancel();
        }
        self.revision += 1;
        self.layout = None;
        self.cursor = None;
        self.dirty = true;
    }

    fn set_scene(&mut self, scene: Scene) {
        self.cancel();
        self.scene = scene;
        self.closed = false;
        self.advance = 0;
        self.pending = Default::default();
        self.player_pending = None;
        if !self.live {
            self.players = sample_player_display(scene);
            self.menu_ui.clamp(&self.players);
            for (index, item) in self.controls.items.iter_mut().enumerate() {
                item.available = scene != Scene::Unavailable;
                item.busy = matches!(scene, Scene::Busy | Scene::Timeout) && index == 3;
                item.reason = match scene {
                    Scene::Unavailable => Some("Feature unavailable".into()),
                    Scene::Error => Some("Save failed".into()),
                    _ => None,
                };
            }
        }
        self.reader = Default::default();
        let blocks = if matches!(scene, Scene::Empty | Scene::Expired) {
            Vec::new()
        } else {
            sample_blocks(scene == Scene::Long)
        };
        self.reader.sync(1, &blocks);
        self.reader_world_anchored = true;
        self.reader_follow_view = false;
        self.reader_pose = Some(dialogue::in_front(head_pose()));
        self.reader_drag = None;
        self.vision.page = 0;
        self.vision.pinned = false;
        self.vision.world_anchored = true;
        self.vision.follow_view = false;
        self.vision_pose = Some(dialogue::in_front(head_pose()));
        self.vision_drag = None;
        self.vision.status = match scene {
            Scene::Busy => "requesting",
            Scene::Error | Scene::Unavailable | Scene::Timeout => "visionError",
            _ => "complete",
        }
        .into();
        self.vision.detail = if matches!(scene, Scene::Error | Scene::Timeout) {
            "Synthetic request failed".into()
        } else {
            String::new()
        };
        self.vision.translation = if matches!(scene, Scene::Empty | Scene::Expired) {
            String::new()
        } else {
            sample_answer(scene == Scene::Long)
        };
        if scene == Scene::Partial {
            self.vision.translation = "## Streaming answer\n\nThe panel shows".into();
        }
        if self.panel == 13 {
            if !self.layout_edit.is_active() {
                self.layout_edit
                    .enter(&self.edit_config, false, Some(head_pose()));
                self.layout_edit.selected = Some(EditTarget::Headset);
            }
            self.layout_edit.error = if scene == Scene::Error {
                Some("Synthetic layout save failed".into())
            } else {
                None
            };
            if scene == Scene::Empty {
                self.layout_edit.selected = None;
            } else if self.layout_edit.selected.is_none() {
                self.layout_edit.selected = Some(EditTarget::Headset);
            }
        }
        self.layout_changed();
    }

    fn update(&mut self, operation: Operation) -> Result<Vec<Effect>, String> {
        let mut effects = Vec::new();
        match operation {
            Operation::Refresh => {
                if matches!(self.panel, 8 | 11)
                    && !matches!(self.scene, Scene::Empty | Scene::Expired)
                {
                    self.dirty = true;
                }
            }
            Operation::Scroll { delta } => {
                if let Some(surface_id) = self.surface_id()
                    && GpuUiEngine::apply_scroll(
                        surface_id,
                        delta,
                        self.surface.as_ref().map(|s| &s.view),
                        &mut self.runtime,
                    )
                {
                    self.dirty = true;
                }
            }
            Operation::Select { panel } => {
                if panel >= PANELS.len() as u32 {
                    return Err("Unknown preview panel".into());
                }
                self.cancel();
                self.panel = panel;
                self.advance = 0;
                self.closed = false;
                self.generation += 1;
                if panel == 13 && !self.layout_edit.is_active() {
                    self.layout_edit
                        .enter(&self.edit_config, false, Some(head_pose()));
                    self.layout_edit.selected = Some(EditTarget::Headset);
                }
                self.layout_changed();
            }
            Operation::Scene { scene } => self.set_scene(scene),
            Operation::Pointer { input } => return self.input(input),
            Operation::Cancel => self.cancel(),
            Operation::Reset => {
                if self.live {
                    return Err("Live preview cannot reset user settings".into());
                }
                let session = self.session;
                let generation = self.generation + 1;
                *self = Self::new(false, Arc::new(Mutex::new(Placement::default())));
                self.session = session;
                self.generation = generation;
            }
            Operation::Advance => {
                self.advance += 1;
                if self.layout_edit.phase == EditPhase::WaitingForDashboardClose {
                    self.layout_edit
                        .on_dashboard_visibility(false, Some(head_pose()));
                    self.last_action = "Dashboard closed; layout edit active".into();
                }
                if self.scene == Scene::Partial {
                    self.vision
                        .translation
                        .push_str(" more translated text.\n\n- Keep moving\n- Read the answer");
                }
                if self.scene == Scene::Busy {
                    self.vision.status = match self.advance % 4 {
                        1 => "listening",
                        2 => "finalizing",
                        3 => "requesting",
                        _ => "complete",
                    }
                    .into();
                }
                if self.scene == Scene::Timeout && !self.live {
                    self.controls.items[3].busy = false;
                    self.controls.items[3].reason =
                        Some("Timeout: current capture state checked".into());
                    self.players.busy = false;
                    self.players.error =
                        Some("Timeout: previous personnel settings retained".into());
                }
                // Dialogue and VisionDraft toolbar/capsule identity stays stable during streaming.
                if !matches!(self.panel, 2 | 12) {
                    self.layout_changed();
                } else {
                    self.dirty = true;
                }
            }
            Operation::Dark { enabled } => {
                self.controls.dark = enabled;
                self.dirty = true;
            }
            Operation::SaveFailure { enabled } => {
                if self.live {
                    return Err("Failure injection is only available in mock mode".into());
                }
                self.fail_save = enabled;
            }
            Operation::Tracking { available } => {
                self.cancel();
                self.tracking = available;
                if !available {
                    self.menu_ui = Default::default();
                    self.layout_changed();
                }
                self.last_action = "Synthetic controller tracking changed".into();
            }
            Operation::OriginChanged => {
                self.cancel();
                self.placement
                    .lock()
                    .expect("vr placement lock")
                    .reset_tracking();
                self.layout_edit.cancel_grab();
                self.reader_world_anchored = false;
                self.reader_follow_view = false;
                self.reader_pose = None;
                self.reader_drag = None;
                self.vision.world_anchored = false;
                self.vision.follow_view = false;
                self.vision_pose = None;
                self.vision_drag = None;
                self.generation += 1;
                self.menu_ui = Default::default();
                self.layout_changed();
                self.last_action =
                    "Synthetic tracking origin reset; previous world pose discarded".into();
            }
            Operation::Place { mode } => {
                if matches!(self.panel, 4 | 5 | 9) {
                    if !self.tracking {
                        self.last_action = "Synthetic tracking is unavailable".into();
                    } else if self.panel == 4 {
                        self.reader_drag = None;
                        match mode {
                            Mode::Wrist => {
                                self.reader_world_anchored = false;
                                self.reader_follow_view = false;
                                self.reader_pose = None;
                                self.last_action = "OCR card attached to wrist".into();
                            }
                            Mode::World => {
                                self.reader_world_anchored = true;
                                self.reader_pose = Some(dialogue::in_front(head_pose()));
                                self.last_action = "OCR card anchored in world space".into();
                            }
                        }
                        self.layout_changed();
                    } else {
                        self.vision_drag = None;
                        match mode {
                            Mode::Wrist => {
                                self.vision.world_anchored = false;
                                self.vision.follow_view = false;
                                self.vision_pose = None;
                                self.last_action = "Vision card attached to wrist".into();
                            }
                            Mode::World => {
                                self.vision.world_anchored = true;
                                self.vision_pose = Some(dialogue::in_front(head_pose()));
                                self.last_action = "Vision card anchored in world space".into();
                            }
                        }
                        self.layout_changed();
                    }
                } else if let Some(effect) = self.place(mode) {
                    effects.push(effect);
                }
            }
            Operation::Text {
                source,
                translation,
            } => {
                if source.len() > 32768 || translation.len() > 32768 {
                    return Err("Preview text exceeds the limit".into());
                }
                self.source = source;
                self.translation = translation;
                self.dirty = true;
            }
            Operation::EditMode { enabled } => {
                if enabled {
                    self.layout_edit
                        .enter(&self.edit_config, false, Some(head_pose()));
                    self.layout_edit.selected = Some(match self.panel {
                        0 => EditTarget::WristMenu,
                        2 => EditTarget::Wrist,
                        _ => EditTarget::Headset,
                    });
                    self.closed = false;
                    self.last_action = "Layout edit mode enabled".into();
                } else {
                    self.layout_edit.cancel();
                    self.edit_pending_commit = None;
                    self.last_action = "Layout edit mode disabled".into();
                }
                self.layout_changed();
            }
            Operation::MenuItems { items } => {
                if self.live {
                    return Err(
                        "Wrist menu customization is synced from real settings in live mode".into(),
                    );
                }
                let mut next = Vec::with_capacity(vrcs_core::MAX_WRIST_MENU_ITEMS);
                for id in items {
                    if !next.contains(&id) {
                        next.push(id);
                        if next.len() >= vrcs_core::MAX_WRIST_MENU_ITEMS {
                            break;
                        }
                    }
                }
                if next.is_empty() {
                    return Err("Wrist menu requires at least one item".into());
                }
                self.menu_items = next.clone();
                self.edit_config.wrist_menu.items = next;
                if !self
                    .menu_items
                    .contains(&vrcs_core::WristMenuItemId::Players)
                    && self.menu_ui.page != wrist_menu::Page::Home
                {
                    self.menu_ui.page = wrist_menu::Page::Home;
                }
                self.last_action =
                    format!("Wrist menu items updated ({} items)", self.menu_items.len());
                self.layout_changed();
            }
            Operation::MenuOpacity { opacity } => {
                if self.live {
                    return Err(
                        "Wrist menu opacity is synced from real settings in live mode".into(),
                    );
                }
                if !opacity.is_finite() {
                    return Err("Invalid wrist menu opacity".into());
                }
                let clamped = opacity.clamp(0.1, 1.0);
                self.menu_opacity = clamped;
                self.edit_config.wrist_menu.opacity = clamped;
                set_view_wrist_menu_opacity(&mut self.view, (clamped * 100.0).round() as i32);
                self.last_action = format!(
                    "Wrist menu opacity set to {}%",
                    (clamped * 100.0).round() as u32
                );
                self.dirty = true;
            }
            Operation::MenuOpenxrSettings { enabled } => {
                if self.live {
                    return Err("OpenXR settings toggle is only available in mock mode".into());
                }
                self.menu_openxr_settings = enabled;
                self.last_action = if enabled {
                    "Wrist menu OpenXR settings button shown"
                } else {
                    "Wrist menu OpenXR settings button hidden"
                }
                .into();
                self.layout_changed();
            }
        }
        Ok(effects)
    }

    fn key(&self) -> Key {
        Key {
            surface: match self.panel {
                0 if !self.layout_edit.is_active()
                    && self.menu_ui.page != wrist_menu::Page::Home =>
                {
                    Surface::MenuPanel
                }
                0 => Surface::Menu,
                2 => Surface::Dialogue,
                3 => Surface::Headset,
                13 => Surface::EditToolbar,
                _ => Surface::Reader,
            },
            generation: u64::from(self.generation),
            revision: if self.panel == 2 {
                self.placement.lock().expect("vr placement lock").revision
            } else {
                u64::from(self.revision)
            },
        }
    }

    fn surface_id(&self) -> Option<SurfaceId> {
        match self.panel {
            0 if !self.layout_edit.is_active() && self.menu_ui.page != wrist_menu::Page::Home => {
                Some(SurfaceId::MenuPanel)
            }
            0 => Some(SurfaceId::Menu),
            1 => Some(SurfaceId::Dashboard),
            2 => Some(SurfaceId::Dialogue),
            3 | 12 => Some(SurfaceId::Headset),
            4 | 5 | 9 => Some(SurfaceId::Reader),
            6 => Some(SurfaceId::OcrSelection),
            7 => Some(SurfaceId::OcrResult),
            8 | 11 => Some(SurfaceId::OcrProgress),
            10 => Some(SurfaceId::DashboardThumbnail),
            13 => Some(SurfaceId::EditToolbar),
            14 => Some(SurfaceId::PlayerAudio),
            _ => None,
        }
    }

    fn surface_key(&self) -> SurfaceKey {
        SurfaceKey {
            generation: self.generation,
            revision: self.revision,
        }
    }

    fn input(&mut self, input: Input) -> Result<Vec<Effect>, String> {
        let continuing_drag = (self.panel == 2
            && self
                .placement
                .lock()
                .expect("vr placement lock")
                .dragging()
                .is_some())
            || (self.panel == 4 && self.reader_drag.is_some())
            || (matches!(self.panel, 5 | 9) && self.vision_drag.is_some())
            || ((self.panel == 13 || self.layout_edit.is_active())
                && self.layout_edit.grabbing_target().is_some());
        if input.panel != self.panel
            || input.generation != self.generation
            || input.revision != self.revision && !continuing_drag
        {
            self.cancel();
            return Err("Stale preview layout".into());
        }
        if input
            .point
            .is_some_and(|point| !point.iter().all(|v| v.is_finite() && (0. ..1.).contains(v)))
            || !input.depth.is_finite()
            || !input.rotation.iter().all(|v| v.is_finite())
        {
            self.cancel();
            return Err("Invalid preview input".into());
        }
        if !self.tracking {
            self.cancel();
            return Ok(Vec::new());
        }
        let point = input.point;
        let has_pointer = matches!(self.panel, 0 | 1 | 2 | 4 | 5 | 9 | 13 | 14)
            || (self.panel == 3 && self.layout_edit.is_active());
        let cursor = point.filter(|point| {
            !self.closed
                && has_pointer
                && self.layout.as_ref().is_some_and(|layout| {
                    layout.key == self.surface_key()
                        && (self.panel == 1 || layout.pointer_contains(*point))
                })
        });
        self.dirty |= self.cursor != cursor;
        self.cursor = cursor;
        let point = cursor;
        let mut effects = Vec::new();
        let key = self.key();
        let edit_routing =
            self.panel == 13 || (self.layout_edit.is_active() && matches!(self.panel, 0 | 2 | 3));
        let hit = point.and_then(|point| {
            if self.closed && matches!(self.panel, 4 | 5 | 9 | 13 | 14) {
                return None;
            }
            let layout = self
                .layout
                .as_ref()
                .filter(|layout| layout.key == self.surface_key())?;
            let region = if edit_routing {
                match self.panel {
                    0 => {
                        if layout.hit(point) == Some(60) {
                            60
                        } else {
                            0
                        }
                    }
                    2 | 3 => {
                        if layout.hit(point) == Some(1) {
                            1
                        } else {
                            0
                        }
                    }
                    13 => layout.hit(point).unwrap_or(0),
                    _ => return None,
                }
            } else {
                layout.hit(point)?
            };
            Some(Hit {
                key,
                region,
                point,
                distance: 1.,
            })
        });
        let sample = Sample {
            device: 1,
            trigger: Some(input.buttons & 1 != 0),
            grip: Some(input.buttons & 2 != 0),
            hit,
        };
        let can_recenter = !edit_routing
            && self.panel == 0
            && self.controls.items[0].requested
            && matches!(
                self.layout
                    .as_ref()
                    .filter(|layout| layout.key == self.surface_key())
                    .and_then(|layout| layout.menu_command(0)),
                Some(wrist_menu::Command::Control(
                    ControlAction::SetWristEnabled(_)
                ))
            )
            && {
                let placement = self.placement.lock().expect("vr placement lock");
                placement.display_mode() == Mode::World && !placement.busy()
            };
        let mut output = self.router.step_mode(&[sample], &[key], edit_routing);
        let now = Instant::now();
        if can_recenter && let Some(event) = self.router.long_press(now) {
            output.events.push(event);
        }
        let hold_progress = can_recenter
            .then(|| self.router.hold_progress(now))
            .flatten();
        self.dirty |= self.hold_progress != hold_progress;
        self.hold_progress = hold_progress;
        let hover = output.hover.map(|(_, hit)| hit.region);
        self.dirty |= self.hover != hover || !output.events.is_empty();
        self.hover = hover;
        if matches!(self.panel, 4 | 5 | 9) {
            let action = point.and_then(|point| self.reader_hit(point).map(|v| v.1));
            self.pointer.event(
                point
                    .map(|p| LaserEvent::Move {
                        device: 1,
                        point: p.map(|v| v * 1024.),
                    })
                    .unwrap_or(LaserEvent::Leave),
                action,
            );
        }
        let controller = synthetic_controller(input);
        {
            let mut p = self.placement.lock().expect("vr placement lock");
            if self.panel == 2 && !edit_routing && p.dragging().is_some() {
                p.drag(1, controller, None, 0.0, 0.0);
            }
        }
        if self.panel == 4
            && let Some(drag) = &mut self.reader_drag
        {
            drag.pose = transform::compose(controller, drag.relative);
            self.dirty = true;
        }
        if matches!(self.panel, 5 | 9)
            && let Some(drag) = &mut self.vision_drag
        {
            drag.pose = transform::compose(controller, drag.relative);
            self.dirty = true;
        }
        if edit_routing && let Some(grab_target) = self.layout_edit.grabbing_target() {
            let ray = match grab_target {
                GrabTarget::Component(target) => {
                    let (panel_world, width_m, aspect) = self.edit_target_geometry(target);
                    panel_world
                        .and_then(|pw| point.map(|pt| synthetic_edit_ray(pw, pt, width_m, aspect)))
                }
                GrabTarget::Toolbar => None,
            };
            let anchor = match grab_target {
                GrabTarget::Component(EditTarget::Wrist | EditTarget::WristMenu) => {
                    Some(wrist_pose())
                }
                _ => None,
            };
            if self.layout_edit.update_drag(
                1,
                controller,
                ray,
                Some(head_pose()),
                anchor,
                0.0,
                0.016,
            ) {
                self.dirty = true;
            }
        }
        for event in output.events {
            if edit_routing {
                match (self.panel, event.kind) {
                    (0 | 2 | 3, Kind::Grab) => {
                        let target = match self.panel {
                            0 => EditTarget::WristMenu,
                            2 => EditTarget::Wrist,
                            _ => EditTarget::Headset,
                        };
                        let resize_id = if self.panel == 0 { 60 } else { 1 };
                        let (panel_world, width_m, aspect) = self.edit_target_geometry(target);
                        if let Some(panel_world) = panel_world {
                            if event.hit.region == resize_id {
                                let ray = synthetic_edit_ray(
                                    panel_world,
                                    event.hit.point,
                                    width_m,
                                    aspect,
                                );
                                if self.layout_edit.begin_resize(target, 1, ray, panel_world) {
                                    self.pressed = Some(resize_id);
                                    self.last_action = format!("Layout edit: resizing {target:?}");
                                }
                            } else if self.layout_edit.begin_move(
                                GrabTarget::Component(target),
                                1,
                                controller,
                                panel_world,
                            ) {
                                self.pressed = Some(0);
                                self.last_action = format!("Layout edit: moving {target:?}");
                            }
                            self.dirty = true;
                        }
                    }
                    (0 | 2 | 3, Kind::Release) => {
                        self.pressed = None;
                        self.layout_edit.end_grab(1, Some(head_pose()));
                        self.last_action = "Layout edit: placement updated".into();
                        self.layout_changed();
                    }
                    (0 | 2 | 3, Kind::Cancel) => {
                        self.pressed = None;
                        self.layout_edit.cancel_grab();
                        self.layout_changed();
                    }
                    (13, Kind::Grab) => {
                        if let Some(panel_world) = self.layout_edit.toolbar_pose {
                            self.pressed = Some(0);
                            self.layout_edit.begin_move(
                                GrabTarget::Toolbar,
                                1,
                                controller,
                                panel_world,
                            );
                            self.last_action = "Layout edit toolbar: moving".into();
                            self.dirty = true;
                        }
                    }
                    (13, Kind::Release) => {
                        self.pressed = None;
                        self.layout_edit.end_grab(1, Some(head_pose()));
                        self.last_action = "Layout edit toolbar: positioned".into();
                        self.layout_changed();
                    }
                    (13, Kind::Cancel) => {
                        self.pressed = None;
                        self.layout_edit.cancel_grab();
                        self.layout_changed();
                    }
                    (13, Kind::Down) => {
                        self.pressed = Some(event.hit.region);
                    }
                    (13, Kind::Up) => {
                        self.pressed = None;
                        let act = match event.hit.region {
                            1 => Some(EditToolbarAction::ToggleAutoLevel),
                            2 => Some(EditToolbarAction::ToggleFaceHead),
                            3 => Some(EditToolbarAction::ToggleVisible(EditTarget::Headset)),
                            4 => Some(EditToolbarAction::ToggleVisible(EditTarget::Wrist)),
                            5 => Some(EditToolbarAction::ToggleVisible(EditTarget::WristMenu)),
                            6 => Some(EditToolbarAction::ResetSelected),
                            7 => Some(EditToolbarAction::ResetAll),
                            8 => Some(EditToolbarAction::Cancel),
                            9 => Some(EditToolbarAction::Save),
                            _ => None,
                        };
                        if let Some(act) = act {
                            self.handle_edit_toolbar_action(act);
                        }
                    }
                    _ => self.pressed = None,
                }
                continue;
            }
            match self.panel {
                0 => match event.kind {
                    Kind::Down => self.pressed = Some(event.hit.region),
                    Kind::LongPress => effects.extend(self.place(Mode::World)),
                    Kind::Up => {
                        self.pressed = None;
                        let command = self
                            .layout
                            .as_ref()
                            .filter(|layout| layout.key == self.surface_key())
                            .and_then(|layout| {
                                layout.menu_action(event.hit.region, event.hit.point)
                            });
                        match command {
                            Some(wrist_menu::Command::Control(action)) => {
                                effects.push(Effect::Control(action))
                            }
                            Some(wrist_menu::Command::Display(action)) => {
                                effects.push(Effect::PlayerDisplay(action))
                            }
                            Some(wrist_menu::Command::LayoutEdit) => {
                                self.menu_ui.page = wrist_menu::Page::Home;
                                self.layout_edit
                                    .enter(&self.edit_config, false, Some(head_pose()));
                                self.layout_edit.selected = Some(EditTarget::WristMenu);
                                self.last_action =
                                    "Layout edit mode enabled from wrist menu".into();
                                self.layout_changed();
                            }
                            Some(wrist_menu::Command::Dashboard) => {
                                self.last_action =
                                    "OpenXR settings toggle requested from wrist menu".into();
                                self.dirty = true;
                            }
                            Some(command) if self.menu_ui.apply(&command, &self.players) => {
                                self.layout_changed()
                            }
                            _ => {}
                        }
                    }
                    _ => self.pressed = None,
                },
                1 => match event.kind {
                    Kind::Down => self.pressed = Some(event.hit.region),
                    Kind::Up => {
                        self.pressed = None;
                        let command = self
                            .layout
                            .as_ref()
                            .filter(|layout| layout.key == self.surface_key())
                            .and_then(|layout| {
                                layout
                                    .regions
                                    .iter()
                                    .find(|region| region.id == event.hit.region)
                            })
                            .and_then(|region| region.dashboard.clone());
                        if let Some(command) = command {
                            if let Some(action) = self.dashboard.activate(command, &self.view) {
                                effects.extend(self.dashboard_action(action));
                            }
                            self.layout_changed();
                        }
                    }
                    _ => self.pressed = None,
                },
                2 => {
                    let mut p = self.placement.lock().expect("vr placement lock");
                    let request = match event.kind {
                        Kind::Grab => {
                            let panel = p.absolute_pose().unwrap_or_else(wrist_pose);
                            p.grab(1, controller, panel);
                            None
                        }
                        Kind::Release => p.release(1),
                        Kind::Cancel => {
                            p.cancel_drag();
                            None
                        }
                        Kind::Up if event.hit.region == 1 => p.set_mode(Mode::Wrist, None),
                        Kind::Up if event.hit.region == 2 => {
                            let pose = p.absolute_pose().unwrap_or_else(wrist_pose);
                            p.set_mode(Mode::World, Some(pose))
                        }
                        Kind::Up if event.hit.region == 3 => {
                            let enabled = !p.follow_view();
                            p.set_follow_view(enabled)
                        }
                        _ => None,
                    };
                    if let Some(request) = request {
                        effects.push(Effect::Placement(request));
                    }
                }
                4 | 5 | 9 => match event.kind {
                    Kind::Grab if event.hit.region == READER_DRAG_REGION => {
                        if self.panel == 4 {
                            let panel = self.reader_pose.unwrap_or_else(wrist_pose);
                            self.reader_drag = Some(ReaderPreviewDrag {
                                relative: transform::compose(transform::inverse(controller), panel),
                                pose: panel,
                            });
                            self.pressed = Some(READER_DRAG_REGION);
                            self.last_action = "Synthetic OCR card: dragging".into();
                        } else {
                            let panel = self.vision_pose.unwrap_or_else(wrist_pose);
                            self.vision_drag = Some(ReaderPreviewDrag {
                                relative: transform::compose(transform::inverse(controller), panel),
                                pose: panel,
                            });
                            self.pressed = Some(READER_DRAG_REGION);
                            self.last_action = "Synthetic vision card: dragging".into();
                        }
                        self.dirty = true;
                    }
                    Kind::Release => {
                        self.pressed = None;
                        if self.panel == 4 {
                            if let Some(drag) = self.reader_drag.take() {
                                self.reader_pose = Some(drag.pose);
                                self.reader_world_anchored = true;
                                self.last_action =
                                    "Synthetic OCR card: anchored in world space".into();
                                self.layout_changed();
                            }
                        } else if let Some(drag) = self.vision_drag.take() {
                            self.vision_pose = Some(drag.pose);
                            self.vision.world_anchored = true;
                            self.last_action =
                                "Synthetic vision card: anchored in world space".into();
                            self.layout_changed();
                        }
                    }
                    Kind::Cancel => {
                        self.pressed = None;
                        self.reader_drag = None;
                        self.vision_drag = None;
                        self.pointer.event(LaserEvent::Leave, None);
                        self.dirty = true;
                    }
                    Kind::Down | Kind::Up => {
                        self.pressed = (event.kind == Kind::Down).then_some(event.hit.region);
                        let action = self.reader_hit(event.hit.point).map(|v| v.1);
                        let point = event.hit.point.map(|v| v * 1024.);
                        let laser = match event.kind {
                            Kind::Down => LaserEvent::Down { device: 1, point },
                            Kind::Up => LaserEvent::Up { device: 1, point },
                            _ => LaserEvent::Leave,
                        };
                        if let Some(action) = self.pointer.event(laser, action) {
                            self.reader_action(action);
                        }
                    }
                    _ => {
                        self.pressed = None;
                    }
                },
                14 => match event.kind {
                    Kind::Down => self.pressed = Some(event.hit.region),
                    Kind::Up => {
                        self.pressed = None;
                        match event.hit.region {
                            0 => {
                                self.closed = true;
                                self.last_action = "Player audio consent cancelled".into();
                            }
                            1 => {
                                self.closed = true;
                                self.last_action = "Player audio consent confirmed".into();
                            }
                            2 => {
                                GpuUiEngine::apply_scroll(
                                    SurfaceId::PlayerAudio,
                                    -0.85,
                                    self.surface.as_ref().map(|s| &s.view),
                                    &mut self.runtime,
                                );
                                self.last_action = "Player audio consent scrolled up".into();
                            }
                            3 => {
                                GpuUiEngine::apply_scroll(
                                    SurfaceId::PlayerAudio,
                                    0.85,
                                    self.surface.as_ref().map(|s| &s.view),
                                    &mut self.runtime,
                                );
                                self.last_action = "Player audio consent scrolled down".into();
                            }
                            _ => {}
                        }
                        self.dirty = true;
                    }
                    _ => self.pressed = None,
                },
                _ => {}
            }
        }
        Ok(effects)
    }

    fn edit_target_geometry(&self, target: EditTarget) -> (Option<Pose>, f32, f32) {
        let draft = self.layout_edit.draft.as_ref();
        match target {
            EditTarget::Headset => (
                self.layout_edit.headset_world_pose(head_pose()),
                draft.map_or(self.edit_config.headset.width_m, |d| d.headset.width_m),
                1024.0 / 1360.0,
            ),
            EditTarget::Wrist => (
                self.layout_edit.wrist_world_pose(wrist_pose()),
                draft.map_or(self.edit_config.wrist.width_m, |d| d.wrist.width_m),
                1.0,
            ),
            EditTarget::WristMenu => {
                let (mw, mh) = SurfaceId::Menu.size();
                (
                    self.layout_edit.wrist_menu_world_pose(wrist_pose()),
                    draft.map_or(self.edit_config.wrist_menu.width_m, |d| {
                        d.wrist_menu.width_m
                    }) * (mw as f32 / 1280.0),
                    mw as f32 / mh as f32,
                )
            }
        }
    }

    fn commit_layout_edit(&mut self) {
        if self.live {
            self.layout_edit.cancel();
            self.edit_pending_commit = None;
            self.last_action = "Layout edit save requires a real SteamVR headset".into();
            if self.panel == 13 {
                self.closed = true;
            }
            self.layout_changed();
            return;
        }
        match self.layout_edit.begin_commit(1) {
            Ok(Some(req)) => {
                self.edit_pending_commit = Some((req.id, Instant::now()));
                self.last_action = "Mock layout edit: saving".into();
            }
            Ok(None) => {
                self.last_action = "Layout edit: no changes to save".into();
                if self.panel == 13 {
                    self.closed = true;
                }
            }
            Err(error) => {
                self.last_action = format!("Layout edit save error: {error}");
            }
        }
        self.layout_changed();
    }

    fn handle_edit_toolbar_action(&mut self, act: EditToolbarAction) {
        match act {
            EditToolbarAction::Save => self.commit_layout_edit(),
            EditToolbarAction::Cancel => {
                self.layout_edit
                    .apply_toolbar_action(EditToolbarAction::Cancel);
                self.edit_pending_commit = None;
                self.last_action = "Layout edit cancelled".into();
                if self.panel == 13 {
                    self.closed = true;
                }
                self.layout_changed();
            }
            other => {
                self.layout_edit.apply_toolbar_action(other);
                self.last_action = format!("Layout edit toolbar: {other:?}");
                self.layout_changed();
            }
        }
    }

    fn reader_hit(&self, point: [f32; 2]) -> Option<(u8, Action)> {
        let id = self.layout.as_ref()?.hit(point)?;
        Some((id, reader_action(id)?))
    }

    fn reader_action(&mut self, action: Action) {
        if self.panel == 4 {
            match action {
                Action::AnchorWrist => {
                    self.reader_drag = None;
                    self.reader_world_anchored = false;
                    self.reader_follow_view = false;
                    self.reader_pose = None;
                }
                Action::ToggleFollowView if self.reader_world_anchored => {
                    self.reader_follow_view = !self.reader_follow_view;
                }
                _ => {}
            }
            self.reader.act(action, self.page_count);
        } else {
            match action {
                Action::PreviousPage => self.vision.page = self.vision.page.saturating_sub(1),
                Action::NextPage => {
                    self.vision.page = (self.vision.page + 1).min(self.page_count.saturating_sub(1))
                }
                Action::TogglePin => self.vision.pinned = !self.vision.pinned,
                Action::AnchorWrist => {
                    self.vision_drag = None;
                    self.vision.world_anchored = false;
                    self.vision.follow_view = false;
                    self.vision_pose = None;
                }
                Action::ToggleFollowView if self.vision.world_anchored => {
                    self.vision.follow_view = !self.vision.follow_view;
                }
                _ => {}
            }
        }
        if action == Action::Close {
            self.closed = true;
        }
        self.last_action = format!("Synthetic reader: {action:?}");
        self.layout_changed();
    }

    fn place(&mut self, mode: Mode) -> Option<Effect> {
        if !self.tracking {
            self.last_action = "Synthetic tracking is unavailable".into();
            return None;
        }
        self.dirty = true;
        self.placement
            .lock()
            .expect("vr placement lock")
            .set_mode(
                mode,
                (mode == Mode::World).then(|| dialogue::in_front(head_pose())),
            )
            .map(Effect::Placement)
    }

    fn dashboard_action(&mut self, action: DashboardAction) -> Vec<Effect> {
        use DashboardAction::*;
        let control = match &action {
            ToggleWrist => Some(ControlAction::SetWristEnabled(
                !self.controls.items[0].requested,
            )),
            ToggleHeadset => Some(ControlAction::SetHeadsetEnabled(
                !self.controls.items[1].requested,
            )),
            ToggleOsc => Some(ControlAction::SetOscEnabled(
                !self.controls.items[2].requested,
            )),
            ToggleCapture => Some(ControlAction::SetCaptureRunning(
                !self.controls.items[3].requested,
            )),
            ToggleNetworkCapture => Some(ControlAction::SetNetworkCaptureRunning(
                !self.controls.items[5].requested,
            )),
            ToggleOcrGesture => Some(ControlAction::SetOcrGestureEnabled(
                !self.controls.items[4].requested,
            )),
            _ => None,
        };
        if let Some(control) = control {
            return vec![Effect::Control(control)];
        }
        match action {
            EnterLayoutEdit => {
                self.layout_edit
                    .enter(&self.edit_config, true, Some(head_pose()));
                self.dashboard.ui.display_editor = None;
                self.dashboard.ui.picker = None;
                self.last_action =
                    "Layout edit requested (click Advance to close dashboard banner)".into();
                Vec::new()
            }
            CommitLayoutEdit => {
                self.commit_layout_edit();
                Vec::new()
            }
            CancelLayoutEdit => {
                self.layout_edit.cancel();
                self.edit_pending_commit = None;
                self.last_action = "Layout edit cancelled".into();
                Vec::new()
            }
            ResetLayoutEdit => {
                self.layout_edit.reset_all();
                self.last_action = "Layout edit reset all".into();
                Vec::new()
            }
            RecenterDialogue => self.place(Mode::World).into_iter().collect(),
            AttachDialogue => self.place(Mode::Wrist).into_iter().collect(),
            OpenOcrBindings => {
                self.last_action = "Controller bindings require a real SteamVR headset".into();
                Vec::new()
            }
            PreviewHeadset => {
                self.view.headset.preview_visible.toggle();
                Vec::new()
            }
            PreviewWrist => {
                self.view.wrist.preview_visible.toggle();
                Vec::new()
            }
            _ => vec![Effect::Dashboard(action)],
        }
    }

    fn apply_mock(&mut self, effect: Effect) {
        match effect {
            Effect::PlayerDisplay(action) => {
                if !self.players.available || self.players.busy || !action.allowed(&self.players) {
                    return;
                }
                self.players.busy = true;
                self.players.error = None;
                self.last_action = format!("Mock personnel: {action:?}");
                self.player_pending = Some((action, Instant::now()));
            }
            Effect::Control(action) => {
                if let Some(index) = action.index() {
                    let item = &mut self.controls.items[index];
                    if item.hidden || !item.available || item.busy {
                        return;
                    }
                    item.busy = true;
                    item.reason = None;
                    if let Some(target) = action.target() {
                        self.pending[index] = Some((target, Instant::now()));
                    }
                }
                self.last_action = format!("Mock: {action:?}");
            }
            Effect::Placement(request) => {
                self.placement.lock().expect("vr placement lock").resolve(
                    request.id,
                    !self.fail_save,
                    self.fail_save
                        .then(|| "Synthetic save failed; previous anchor restored".into()),
                );
                self.last_action = format!(
                    "Mock anchor: {:?}{}",
                    request.mode,
                    if self.fail_save { " (save failed)" } else { "" }
                );
                if self.panel != 0 {
                    self.layout_changed();
                }
            }
            Effect::Dashboard(action) => {
                self.last_action = format!("Mock Dashboard: {action:?}");
                if self.fail_save {
                    self.view.error = Some("Synthetic save failed".into());
                    self.view.save_state = DashboardSaveState::Error;
                } else {
                    let is_wrist_menu_opacity =
                        matches!(action, DashboardAction::AdjustWristMenuOpacity { .. });
                    apply_dashboard(&mut self.view, action);
                    if is_wrist_menu_opacity {
                        let pct = self
                            .view
                            .wrist_menu
                            .opacity
                            .trim_end_matches('%')
                            .parse::<f32>()
                            .unwrap_or(100.0);
                        let clamped = (pct / 100.0).clamp(0.1, 1.0);
                        self.menu_opacity = clamped;
                        self.edit_config.wrist_menu.opacity = clamped;
                    }
                    self.view.error = None;
                    self.view.save_state = DashboardSaveState::Saved;
                    let synced = [
                        (6usize, self.view.unitext.enabled),
                        (7, self.view.osc.mute_sync),
                        (8, self.view.language.mode.value != "source_only"),
                        (9, self.view.ocr.enabled),
                        (10, self.view.vision.enabled),
                    ];
                    for (idx, val) in synced {
                        self.controls.items[idx].requested = val;
                        self.controls.items[idx].effective = val;
                    }
                }
                self.dashboard.update_view(&self.view);
            }
        }
        self.dirty = true;
    }

    fn sync_control_views(&mut self, controls: ControlSnapshot, players: player_display::View) {
        if controls == self.controls && players == self.players {
            return;
        }
        if controls.owner_epoch != self.controls.owner_epoch
            || self.players.available
                && !players.available
                && controls.items.iter().all(|item| !item.available)
        {
            self.cancel();
            self.generation += 1;
            self.menu_ui = Default::default();
        }
        self.controls = controls;
        self.players = players;
        self.menu_ui.clamp(&self.players);
        if self.panel == 0 {
            self.layout_changed();
        } else {
            self.dirty = true;
        }
    }

    fn sync_dashboard_view(&mut self, view: DashboardViewModel) -> Result<(), String> {
        if view != self.view {
            let _ = self.engine.text.set_locale(&view.locale);
            self.view = view;
            if self.panel == 1 {
                self.layout_changed();
            } else {
                self.dirty = true;
            }
        }
        let mut placement = self.placement.lock().expect("vr placement lock");
        placement.sync_mode(Mode::from_config(&self.view.wrist.anchor_mode));
        placement.sync_follow_view(self.view.wrist.follow_view);
        Ok(())
    }

    fn sync_overlay_config(&mut self, config: &VrOverlayConfig) {
        let mut items = Vec::with_capacity(vrcs_core::MAX_WRIST_MENU_ITEMS);
        for id in &config.wrist_menu.items {
            if !items.contains(id) {
                items.push(id.clone());
                if items.len() >= vrcs_core::MAX_WRIST_MENU_ITEMS {
                    break;
                }
            }
        }
        if items.is_empty() {
            items = vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec();
        }
        let opacity = config.wrist_menu.opacity.clamp(0.1, 1.0);
        if items != self.menu_items {
            self.menu_items = items.clone();
            self.edit_config.wrist_menu.items = items;
            if !self
                .menu_items
                .contains(&vrcs_core::WristMenuItemId::Players)
                && self.menu_ui.page != wrist_menu::Page::Home
            {
                self.menu_ui.page = wrist_menu::Page::Home;
            }
            if self.panel == 0 {
                self.layout_changed();
            } else {
                self.dirty = true;
            }
        }
        if (opacity - self.menu_opacity).abs() > f32::EPSILON {
            self.menu_opacity = opacity;
            self.edit_config.wrist_menu.opacity = opacity;
            self.dirty = true;
        }
    }

    fn refresh(&mut self) {
        if self
            .player_pending
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(300))
        {
            let (action, _) = self
                .player_pending
                .take()
                .expect("pending mock personnel action");
            self.players.busy = false;
            if self.fail_save {
                self.players.error =
                    Some("Synthetic save failed; previous settings retained".into());
            } else if !action.allowed(&self.players) {
                self.players.error = Some("Personnel state changed; try again".into());
            } else {
                apply_player_display(&mut self.players, action);
                self.players.error = None;
                self.menu_ui.clamp(&self.players);
            }
            self.dirty = true;
        }
        for (index, pending) in self.pending.iter_mut().enumerate() {
            if pending.is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(300)) {
                let target = pending.take().expect("pending mock action").0;
                let item = &mut self.controls.items[index];
                item.busy = false;
                if self.fail_save {
                    item.reason = Some("Synthetic operation failed".into());
                } else {
                    item.requested = target;
                    item.effective = target;
                }
                self.dirty = true;
            }
        }
        if let Some((req_id, at)) = self.edit_pending_commit
            && at.elapsed() >= Duration::from_millis(300)
        {
            self.edit_pending_commit = None;
            if self.fail_save {
                self.layout_edit
                    .resolve_commit(req_id, Some("Synthetic layout save failed".into()));
                self.last_action = "Mock layout edit save failed".into();
            } else {
                if let Some(draft) = &self.layout_edit.draft {
                    self.edit_config.headset = draft.headset.clone();
                    self.edit_config.wrist = draft.wrist.clone();
                    self.edit_config.wrist_menu = draft.wrist_menu.clone();
                }
                self.layout_edit.resolve_commit(req_id, None);
                self.last_action = "Mock layout edit saved".into();
                if self.panel == 13 {
                    self.closed = true;
                }
            }
            self.layout_changed();
        }
        if !self.live {
            self.view.wrist.enabled = self.controls.items[0].requested;
            self.view.headset.enabled = self.controls.items[1].requested;
            self.view.osc.enabled = self.controls.items[2].requested;
            self.view.capture.running = self.controls.items[3].requested;
            self.view.ocr.gesture = self.controls.items[4].requested;
            self.view.network_capture.running = self.controls.items[5].requested;
            self.view.unitext.enabled = self.controls.items[6].requested;
            self.view.osc.mute_sync = self.controls.items[7].requested;
            let auto_tl = self.controls.items[8].requested;
            if auto_tl && self.view.language.mode.value == "source_only" {
                self.view.language.mode.value = "bilingual".into();
            } else if !auto_tl && self.view.language.mode.value != "source_only" {
                self.view.language.mode.value = "source_only".into();
            }
            self.view.ocr.enabled = self.controls.items[9].requested;
            self.view.vision.enabled = self.controls.items[10].requested;
            let placement = self.placement.lock().expect("vr placement lock");
            self.view.wrist.anchor_mode = match placement.mode() {
                Mode::Wrist => "wrist",
                Mode::World => "world",
            }
            .into();
            self.view.wrist.follow_view = placement.follow_view();
        }
        self.dashboard.update_view(&self.view);
        self.dashboard.ui.edit_active = self.layout_edit.is_active();
        self.dashboard.ui.edit_waiting_close =
            self.layout_edit.phase == EditPhase::WaitingForDashboardClose;
        self.dashboard.ui.edit_dirty = self.layout_edit.is_dirty();
        self.dashboard.ui.edit_saving = self.layout_edit.is_saving();
        self.dashboard.ui.edit_error = self.layout_edit.error.clone();
        let mut placement = self.placement.lock().expect("vr placement lock");
        if self.tracking {
            placement.update_head(head_pose());
            placement.initialize_world(dialogue::in_front(head_pose()));
        }
        self.dirty |= placement.revision != self.placement_revision;
    }

    fn surface_view(&self) -> Option<SurfaceView> {
        Some(match self.panel {
            0 if !self.layout_edit.is_active() && self.menu_ui.page != wrist_menu::Page::Home => {
                SurfaceView::MenuPanel {
                    dark: self.controls.dark,
                    players: self.players.clone(),
                    ui: self.menu_ui.clone(),
                }
            }
            0 => {
                let mut controls = self.controls.clone();
                if !self.live && self.menu_openxr_settings {
                    controls
                        .labels
                        .insert("settings_available".into(), "1".into());
                }
                SurfaceView::Menu {
                    controls,
                    players_open: self.menu_ui.page != wrist_menu::Page::Home,
                    players_title: self
                        .players
                        .labels
                        .get("title")
                        .cloned()
                        .unwrap_or_default(),
                    items: self.menu_items.clone(),
                    hold_progress: self.hold_progress,
                    edit_mode: self
                        .layout_edit
                        .surface_overlay(EditTarget::WristMenu, &self.view.labels),
                }
            }
            1 => SurfaceView::Dashboard {
                dark: self.controls.dark,
                dashboard: Arc::new(self.view.clone()),
                ui: self.dashboard.ui.clone(),
            },
            2 => {
                let p = self.placement.lock().expect("vr placement lock");
                let messages = if matches!(self.scene, Scene::Empty | Scene::Expired) {
                    Vec::new()
                } else {
                    let src_text = self
                        .source
                        .repeat(if self.scene == Scene::Long { 8 } else { 1 });
                    let lines = if self.view.wrist.ruby_enabled {
                        vec![sample_ruby_caption_line()]
                    } else {
                        Vec::new()
                    };
                    vec![
                        WristMessage {
                            original: None,
                            speaker: None,
                            text: if self.view.wrist.ruby_enabled && self.engine.ruby.is_none() {
                                "東京で食べ物を申し込む。".into()
                            } else {
                                src_text
                            },
                            side: MessageSide::Left,
                            lines,
                        },
                        WristMessage {
                            original: None,
                            speaker: None,
                            text: self.translation.clone(),
                            side: MessageSide::Right,
                            lines: Vec::new(),
                        },
                    ]
                };
                SurfaceView::Dialogue {
                    visibility: super::dashboard::CaptionVisibility::default(),
                    max_visible_players: None,
                    max_entries: 10,
                    controls: self.controls.clone(),
                    messages,
                    notice: None,
                    notice_error: false,
                    labels: Default::default(),
                    mode: p.display_mode(),
                    follow_view: p.follow_view(),
                    busy: p.busy(),
                    error: p.error.clone(),
                    font_size: 28,
                    opacity: 0.94,
                    edit_mode: self
                        .layout_edit
                        .surface_overlay(EditTarget::Wrist, &self.view.labels),
                }
            }
            3 => SurfaceView::Headset {
                visibility: super::dashboard::CaptionVisibility::default(),
                max_visible_players: None,
                dark: self.controls.dark,
                messages: if matches!(self.scene, Scene::Empty | Scene::Expired) {
                    Vec::new()
                } else {
                    vec![WristMessage {
                        original: None,
                        speaker: Some("Alex".into()),
                        side: MessageSide::Left,
                        lines: if self.view.headset.ruby_enabled {
                            vec![
                                sample_ruby_caption_line(),
                                CaptionLine {
                                    kind: CaptionLineKind::Translation,
                                    text: self.translation.clone(),
                                    language: Some("en".into()),
                                    preset_ruby: Vec::new(),
                                },
                            ]
                        } else {
                            Vec::new()
                        },
                        text: if matches!(self.scene, Scene::Empty | Scene::Expired) {
                            String::new()
                        } else if self.scene == Scene::Partial {
                            format!("{} …", self.source)
                        } else if self.scene == Scene::Long {
                            format!(
                                "{}\n{}",
                                self.source.repeat(20),
                                self.translation.repeat(20)
                            )
                        } else {
                            format!("{}\n{}", self.source, self.translation)
                        },
                    }]
                },
                notice: None,
                notice_error: false,
                labels: Default::default(),
                lines_per_language: 2,
                font_size: 38,
                opacity: 0.65,
                edit_mode: self
                    .layout_edit
                    .surface_overlay(EditTarget::Headset, &self.view.labels),
            },
            4 | 5 | 9 => {
                let mut reader = if self.panel == 4 {
                    let mut view = self.reader.view_with_labels(
                        super::ocr_status::OcrState::Visible,
                        false,
                        false,
                        &self.view.labels.wrist_reader,
                    );
                    view.world_anchored = self.reader_world_anchored;
                    view.follow_view = self.reader_world_anchored && self.reader_follow_view;
                    view
                } else {
                    self.vision.clone()
                };
                if self.panel == 9 {
                    reader.status = ["listening", "finalizing", "requesting", "complete"]
                        [self.advance % 4]
                        .into();
                }
                reader.hovered = None;
                SurfaceView::Reader {
                    dark: self.controls.dark,
                    labels: self.view.labels.wrist_reader.clone(),
                    reader,
                    font_size: 28,
                    opacity: 0.94,
                }
            }
            6 => SurfaceView::OcrSelection {
                dark: self.controls.dark,
            },
            7 => SurfaceView::OcrResult {
                dark: self.controls.dark,
                scene: sample_scene(self.scene).into(),
            },
            8 => {
                use super::ocr_progress::{ProgressTask, ProgressView, Stage};
                let step = self.advance % 4;
                let failed = matches!(self.scene, Scene::Error | Scene::Timeout);
                SurfaceView::OcrProgress {
                    dark: self.controls.dark,
                    progress: (!matches!(self.scene, Scene::Empty | Scene::Expired)).then(|| {
                        ProgressView {
                            task: ProgressTask::Ocr,
                            scan_id: 1,
                            status: if self.scene == Scene::Timeout {
                                "Timed out"
                            } else {
                                "Synthetic OCR"
                            }
                            .into(),
                            detail: if failed {
                                "Recognition failed"
                            } else {
                                "Advance to inspect recognition and translation stages"
                            }
                            .into(),
                            elapsed_seconds: self.advance as u64,
                            stages: std::array::from_fn(|i| {
                                if i < step {
                                    Stage::Complete
                                } else if i == step {
                                    if failed { Stage::Failed } else { Stage::Active }
                                } else {
                                    Stage::Pending
                                }
                            }),
                            stage_labels: [
                                "Capture".into(),
                                "Recognize".into(),
                                "Translate".into(),
                                "Display".into(),
                            ],
                            translation_fraction: Some((self.advance.min(3), 3)),
                        }
                    }),
                }
            }
            10 => SurfaceView::DashboardThumbnail {
                dark: self.controls.dark,
            },
            11 => SurfaceView::OcrProgress {
                dark: self.controls.dark,
                progress: sample_key_progress(self.scene, self.advance),
            },
            12 => {
                let placeholder = if self.scene == Scene::Expired {
                    String::new()
                } else {
                    self.view.labels.wrist_reader.text("listening").to_owned()
                };
                let text = match self.scene {
                    Scene::Empty | Scene::Expired => String::new(),
                    Scene::Long => format!(
                        "{} {}",
                        self.source.replace('\n', " ").repeat(10),
                        self.translation.replace('\n', " ").repeat(10)
                    ),
                    Scene::Partial => {
                        let extra = " show when streaming".repeat(self.advance % 4);
                        format!("What does this panel{extra}")
                    }
                    _ => {
                        if self.advance > 0 {
                            format!("{} ({})", self.source, self.advance)
                        } else {
                            self.source.clone()
                        }
                    }
                };
                SurfaceView::VisionDraft {
                    dark: self.controls.dark,
                    text,
                    placeholder,
                    font_size: 38,
                    opacity: 0.92,
                }
            }
            13 => {
                let mut toolbar = self
                    .layout_edit
                    .toolbar_view(&self.view.labels)
                    .unwrap_or_else(|| {
                        let mut fallback = LayoutEditSession::default();
                        fallback.enter(&self.edit_config, false, Some(head_pose()));
                        fallback
                            .toolbar_view(&self.view.labels)
                            .expect("active fallback toolbar")
                    });
                if self.scene == Scene::Busy {
                    toolbar.saving = true;
                    toolbar.status_label = self.view.labels.saving.clone();
                }
                if self.scene == Scene::Error && toolbar.error.is_none() {
                    toolbar.error = Some("Synthetic layout save failed".into());
                }
                SurfaceView::EditToolbar {
                    dark: self.controls.dark,
                    toolbar,
                }
            }
            14 => SurfaceView::PlayerAudio {
                dark: self.controls.dark,
                notice: sample_player_audio_prompt(self.scene, self.advance),
            },
            _ => return None,
        })
    }

    fn render(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let placement_revision = self.placement.lock().expect("vr placement lock").revision;
        let mut view = self.surface_view().ok_or("Unknown preview panel")?;
        if self
            .surface
            .as_ref()
            .is_some_and(|state| state.key == self.surface_key() && !state.view.same_layout(&view))
        {
            self.layout_changed();
            view = self.surface_view().ok_or("Unknown preview panel")?;
        }
        let key = self.surface_key();
        let scroll_key = self
            .surface
            .as_ref()
            .filter(|prev| prev.view.same_scroll_view(&view))
            .map_or(key, |prev| prev.scroll_key);
        let state = SurfaceState {
            key,
            scroll_key,
            view,
            hovered: self.hover,
            pressed: self.pressed,
            pointer: self.cursor,
        };
        let surface_id = self.surface_id().ok_or("Unknown preview panel")?;
        let (layout, draw) = self
            .engine
            .render_surface(&state, &mut self.runtime, Instant::now());
        layout.validate(surface_id)?;
        self.page_count = layout.page_count;
        self.layout = Some(layout);
        self.draw_list = Some(draw);
        self.surface = Some(state);
        self.frame_id = self.frame_id.wrapping_add(1).max(1);
        self.frame_rgba = None;
        self.dirty = false;
        self.placement_revision = placement_revision;
        Ok(())
    }

    fn render_rgba(&mut self) -> Result<Vec<u8>, String> {
        self.render()?;
        if let Some((frame_id, rgba)) = &self.frame_rgba
            && *frame_id == self.frame_id
        {
            return Ok(rgba.clone());
        }
        #[cfg(windows)]
        {
            let draw = self.draw_list.as_ref().ok_or("Missing preview draw list")?;
            let (w, h) = (draw.width, draw.height);
            let rgba = PREVIEW_GPU.with(|cell| -> Result<Vec<u8>, String> {
                let mut slot = cell.borrow_mut();
                let gpu = match slot.as_mut() {
                    Some(gpu) => gpu,
                    None => slot.insert(PreviewGpu {
                        painter: D3d11Painter::new(0)?,
                        target: D3d11SurfaceTarget::new(w, h),
                    }),
                };
                gpu.target.resize(w, h);
                let (shared_handle, _) =
                    gpu.painter
                        .render(&mut gpu.target, &self.engine.text.atlas, draw)?;
                let mut rgba =
                    gpu.painter
                        .readback_rgba(&gpu.target, shared_handle, [0, 0, w, h])?;
                let _ = gpu.target.submitted_handle(shared_handle);
                // Convert premultiplied GPU output to straight alpha for HTML5 canvas ImageData.
                for px in rgba.as_chunks_mut::<4>().0 {
                    let a = px[3] as u32;
                    if a > 0 && a < 255 {
                        px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
                        px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
                        px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
                Ok(rgba)
            })?;
            self.frame_rgba = Some((self.frame_id, rgba.clone()));
            Ok(rgba)
        }
        #[cfg(not(windows))]
        Err("GPU preview frame rendering is only supported on Windows".into())
    }
}

fn head_pose() -> Pose {
    transform::matrix(0., 0., 0., [0., 1.6, 0.])
}
fn wrist_pose() -> Pose {
    transform::matrix(0., 0., 0., [0., 1.2, -0.6])
}
fn synthetic_controller(input: Input) -> Pose {
    let [u, v] = input.point.unwrap_or([0.5, 0.5]);
    transform::matrix(
        input.rotation[0].clamp(-180., 180.),
        input.rotation[1].clamp(-180., 180.),
        input.rotation[2].clamp(-180., 180.),
        [
            (u - 0.5) * 2.,
            1.6 + (0.5 - v) * 2.,
            -input.depth.clamp(0.2, 3.),
        ],
    )
}
fn synthetic_edit_ray(panel_world: Pose, point: [f32; 2], width_m: f32, aspect: f32) -> Pose {
    let height_m = width_m / aspect.max(0.1);
    let x = (point[0] - 0.5) * width_m;
    let y = (0.5 - point[1]) * height_m;
    transform::compose(panel_world, transform::matrix(0.0, 0.0, 0.0, [x, y, 1.0]))
}
fn sample_player_audio_prompt(scene: Scene, advance: usize) -> player_audio_ui::Prompt {
    let remaining_seconds = if scene == Scene::Busy {
        5u32.saturating_sub(advance as u32)
    } else {
        0
    };
    let section_count = if scene == Scene::Long { 6 } else { 2 };
    let sections = (0..section_count)
        .map(|i| player_audio_ui::Section {
            title: format!("Section {}: Audio processing scope", i + 1),
            paragraphs: vec![
                "Only explicitly selected player audio tracks are transcribed and translated."
                    .into(),
                if scene == Scene::Long {
                    "You can pause, hide, or disable individual players at any time from the wrist menu or desktop app."
                        .into()
                } else {
                    "Audio data is processed strictly according to your active ASR provider."
                        .into()
                },
            ],
        })
        .collect();
    player_audio_ui::Prompt {
        request_id: 1,
        title: "Player audio consent".into(),
        intro: "Review how per-player VRChat audio capture works before enabling it.".into(),
        sections,
        remaining_seconds,
        reading_status: if remaining_seconds > 0 {
            format!("Please read ({remaining_seconds}s)")
        } else {
            "Ready".into()
        },
        confirm: "Confirm".into(),
        cancel: "Cancel".into(),
        previous: "Previous".into(),
        next: "Next".into(),
        scroll_hint: "Scroll to read".into(),
    }
}
fn sample_answer(long: bool) -> String {
    let answer = "## VR overlay\n\nThe panel keeps recent **transcriptions** and translations visible.\n\n- Trigger: activate a button\n- Grip: move the dialogue panel\n\n| Mode | Anchor |\n| --- | --- |\n| Wrist | Controller |\n| World | Tracking space |\n\n```rust\nlet overlay = \"VRCS\";\n```\n\n> Game movement continues while you use the panel.\n\n";
    answer.repeat(if long { 12 } else { 1 })
}
fn sample_blocks(long: bool) -> Vec<TranslatedBlock> {
    ["Welcome to VRCS", "Recent dialogue and translated text"]
        .into_iter()
        .enumerate()
        .map(|(id, text)| {
            let top = 100. + id as f32 * 160.;
            TranslatedBlock {
                source: TextBlock {
                    id,
                    text: text.repeat(if long { 30 } else { 1 }),
                    confidence: 0.99,
                    polygon: [[80., top], [680., top], [680., top + 90.], [80., top + 90.]],
                },
                fragments: Vec::new(),
                translations: vec![
                    BlockTranslation {
                        target_language: "zh-CN".into(),
                        text: Some(
                            "欢迎使用 VRCS。面板交互期间可以继续在游戏内移动。".repeat(if long {
                                25
                            } else {
                                1
                            }),
                        ),
                        error_code: None,
                    },
                    BlockTranslation {
                        target_language: "ja".into(),
                        text: Some("VRCS へようこそ。".into()),
                        error_code: None,
                    },
                ],
            }
        })
        .collect()
}
fn sample_scene(scene: Scene) -> OcrScene {
    let blocks = if matches!(scene, Scene::Normal | Scene::Long | Scene::Partial) {
        sample_blocks(scene == Scene::Long)
            .into_iter()
            .take(if scene == Scene::Partial { 1 } else { 2 })
            .map(|block| {
                let quad = block.source.polygon.map(|[x, y]| [x / 768., y / 512.]);
                OcrSceneBlock {
                    id: block.source.id,
                    text: block.translations[0].text.clone().unwrap_or_default(),
                    quad,
                    masks: vec![quad],
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    OcrScene {
        blocks,
        excluded: Vec::new(),
        opacity: 0.94,
        aspect: 1.5,
    }
}

fn sample_key_progress(scene: Scene, advance: usize) -> Option<super::ocr_progress::ProgressView> {
    use super::ocr_progress::{ProgressTask, ProgressView, Stage};
    if matches!(scene, Scene::Empty | Scene::Expired) {
        return None;
    }
    let mut stages = [
        Stage::Complete,
        Stage::Complete,
        Stage::Active,
        Stage::Pending,
    ];
    let mut fraction = None;
    let (status, detail) = match scene {
        Scene::Unavailable => {
            stages = [
                Stage::Failed,
                Stage::Pending,
                Stage::Pending,
                Stage::Pending,
            ];
            (
                "System preparation needs attention",
                "Complete the required steps on the desktop.",
            )
        }
        Scene::Busy => {
            stages = [
                Stage::Active,
                Stage::Pending,
                Stage::Pending,
                Stage::Pending,
            ];
            (
                [
                    "Checking administrator access",
                    "Checking memory compression",
                    "Restarting with administrator access",
                ][advance % 3],
                "Advance to inspect system preparation.",
            )
        }
        Scene::Error => {
            stages[2] = Stage::Failed;
            (
                "Voice key acquisition failed",
                "Check the pagefile drive and Windows memory compression.",
            )
        }
        Scene::Timeout => (
            "Retrying voice key acquisition",
            "The scan timed out; acquisition will retry.",
        ),
        _ => match advance % 6 {
            0 => ("Preparing memory pages", "The game may pause briefly."),
            step @ (1 | 2) => {
                fraction = Some((step * 2 - 1, 4));
                (
                    "Scanning for the voice key",
                    "Checking key candidates for the current session.",
                )
            }
            3 => (
                "Verifying the voice key",
                "Checking the key against current session traffic.",
            ),
            4 => {
                stages.fill(Stage::Complete);
                ("Voice key acquired", "Audio reception is ready.")
            }
            _ => return None,
        },
    };
    Some(ProgressView {
        task: ProgressTask::Key,
        scan_id: 0,
        status: status.into(),
        detail: format!("Elapsed {}s · {detail}", advance + 1),
        elapsed_seconds: advance as u64 + 1,
        stages,
        stage_labels: ["System", "Game", "Voice key", "Audio ready"].map(String::from),
        translation_fraction: fraction,
    })
}

fn sample_player_display(scene: Scene) -> player_display::View {
    let mut players = Vec::new();
    if !matches!(scene, Scene::Empty | Scene::Expired) {
        let current = if scene == Scene::Long { 13 } else { 4 };
        let history = if scene == Scene::Long { 8 } else { 3 };
        for index in 0..current + history {
            let user = if index == 3 { 1 } else { index + 1 };
            players.push(player_display::Player {
                track_id: Some(format!("track-{}", index + 1)),
                user_id: (index != 2).then(|| format!("usr_00000000-0000-0000-0000-{user:012}")),
                name: if index == 2 {
                    "Identity pending".into()
                } else if index == 0 && scene == Scene::Long {
                    "Alex with a deliberately long display name for a two-line wrist row".into()
                } else if matches!(index, 0 | 1 | 3) {
                    "Alex".into()
                } else {
                    format!("Player {}", index + 1)
                },
                detail: if index == 2 {
                    "Track 3 - waiting for player identity".into()
                } else {
                    format!("Track {} - account {user:04}", index + 1)
                },
                current: index < current,
                hidden: false,
                chatbox_disabled: index == 1,
                voice_disabled: index == 3,
                voice_locked: index == 3,
            });
        }
        players.push(player_display::Player {
            track_id: None,
            user_id: Some("usr_00000000-0000-0000-0000-000000000999".into()),
            name: "Saved offline player".into(),
            detail: "Saved selection - account 0999".into(),
            current: false,
            hidden: false,
            chatbox_disabled: false,
            voice_disabled: true,
            voice_locked: false,
        });
    }
    player_display::View {
        available: scene != Scene::Unavailable,
        processing_available: scene != Scene::Unavailable,
        player_mode: true,
        proximity_available: true,
        source_mode: "allowlist".into(),
        players,
        proximity: Some(player_display::Proximity {
            enabled: false,
            radius_m: 10.0,
        }),
        view_priority: Some(player_display::ViewPriority {
            enabled: false,
            horizontal_fov_deg: 120.0,
            local_view: !matches!(scene, Scene::Unavailable | Scene::Expired | Scene::Empty),
        }),
        languages: [
            ("en", "English"),
            ("ja", "Japanese"),
            ("zh-CN", "Simplified Chinese"),
            ("zh-TW", "Traditional Chinese"),
            ("ko", "Korean"),
            ("fr", "French"),
            ("de", "German"),
            ("es", "Spanish"),
            ("it", "Italian"),
            ("pt", "Portuguese"),
            ("ru", "Russian"),
            ("ar", "Arabic"),
            ("hi", "Hindi"),
            ("th", "Thai"),
            ("vi", "Vietnamese"),
            ("id", "Indonesian"),
        ]
        .into_iter()
        .map(|(code, label)| player_display::Language {
            code: code.into(),
            label: label.into(),
            hidden: matches!(code, "en" | "ja"),
        })
        .collect(),
        follow_default: true,
        default_languages: vec!["English".into(), "Japanese".into()],
        labels: [
            ("title", "Capture management"),
            ("playersTab", "People"),
            ("rulesTab", "Rules"),
            ("languagesTab", "Languages"),
            ("historySaved", "History"),
            ("sourceMode", "Player sources"),
            ("sourceModeEveryone", "Everyone"),
            ("sourceModeAllowlist", "Allowlist"),
            (
                "processingUnavailable",
                "Distance filtering requires per-player audio or Chatbox capture; view priority requires per-player audio and a connected Core.",
            ),
            (
                "unavailable",
                "Open the main VRCS window to use these settings.",
            ),
            ("languages", "Hidden original languages"),
            ("hiddenLanguagesCount", "{{count}} hidden"),
            ("followDefault", "Follow default"),
            ("noHiddenLanguages", "No languages hidden"),
            ("showAll", "Restore people display"),
            ("proximityOff", "Off"),
            ("proximityRadius", "Recognition distance"),
            ("viewPriority", "Prioritize players in view (experimental)"),
            ("viewAngle", "Horizontal view"),
            (
                "viewWaiting",
                "Waiting for view data; players currently run at normal priority.",
            ),
            ("outOfRange", "Out of range"),
            ("voiceLocked", "Hidden record · voice locked"),
            ("chatboxLabel", "Chatbox"),
            ("voiceLabel", "Voice"),
            ("empty", "Waiting for tracks or loading history."),
            (
                "currentEmpty",
                "No players in the current world yet. Players appear here after capture starts.",
            ),
            ("historyEmpty", "No history or saved people yet."),
            ("show", "Show"),
            ("hide", "Hide"),
            ("current", "Current world"),
            ("close", "Close"),
            ("previous", "Previous"),
            ("next", "Next"),
            ("busy", "Saving..."),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .collect(),
        busy: matches!(scene, Scene::Busy | Scene::Timeout),
        error: (scene == Scene::Error)
            .then(|| "Synthetic save failed; previous settings retained".into()),
    }
}

fn apply_player_display(view: &mut player_display::View, action: player_display::Action) {
    use player_display::Action;
    match action {
        Action::SetViewPriority {
            enabled,
            horizontal_fov_deg,
        } => {
            if let Some(view_priority) = &mut view.view_priority {
                view_priority.enabled = enabled;
                view_priority.horizontal_fov_deg = horizontal_fov_deg;
            }
        }
        Action::SetUserSourceDisabled {
            user_id,
            source,
            disabled,
        } => {
            for player in &mut view.players {
                if player.user_id.as_ref() == Some(&user_id) {
                    if source == "vrchat_chatbox" {
                        player.chatbox_disabled = disabled;
                    } else {
                        player.voice_disabled = disabled;
                    }
                }
            }
        }
        Action::SetTrackHidden { track_id, hidden } => {
            for player in &mut view.players {
                if player.track_id.as_ref() == Some(&track_id) {
                    player.hidden = hidden;
                    // Hiding also stops voice processing for the account.
                    player.voice_disabled = hidden;
                    player.voice_locked = hidden;
                }
            }
        }
        Action::ShowAllTracks(()) => {
            for player in &mut view.players {
                player.hidden = false;
            }
        }
        Action::SetFollowDefault(follow) => {
            view.follow_default = follow;
            if follow {
                for language in &mut view.languages {
                    language.hidden = view.default_languages.contains(&language.label);
                }
            }
        }
        Action::SetSourceLanguageHidden { language, hidden } => {
            if let Some(candidate) = view
                .languages
                .iter_mut()
                .find(|candidate| candidate.code == language)
            {
                candidate.hidden = hidden;
            }
        }
        Action::ClearHiddenLanguages(()) => {
            view.follow_default = false;
            for language in &mut view.languages {
                language.hidden = false;
            }
        }
        Action::SetProximityRadius(radius_m) => {
            if let Some(proximity) = &mut view.proximity {
                proximity.enabled = radius_m > 0.0;
                proximity.radius_m = radius_m;
            }
        }
        Action::SetSourceMode(mode) => view.source_mode = mode,
    }
}

fn apply_dashboard(view: &mut DashboardViewModel, action: DashboardAction) {
    use DashboardAction::*;
    fn targets(group: TargetGroup, view: &mut DashboardViewModel) -> &mut Vec<DashboardChoice> {
        match group {
            TargetGroup::Speaker => &mut view.language.speaker_targets,
            TargetGroup::Microphone => &mut view.language.microphone_targets,
        }
    }
    fn recognition(
        group: TargetGroup,
        view: &mut DashboardViewModel,
    ) -> &mut super::dashboard::DashboardRecognitionChoice {
        match group {
            TargetGroup::Speaker => &mut view.language.speaker_recognition,
            TargetGroup::Microphone => &mut view.language.microphone_recognition,
        }
    }
    fn sync_recognition(
        choice: &mut super::dashboard::DashboardRecognitionChoice,
        auto_label: &str,
    ) {
        for (idx, item) in choice.selected.iter_mut().enumerate() {
            item.can_prioritize = idx > 0 && choice.options.iter().any(|o| o.value == item.value);
        }
        choice.summary = if choice.selected.is_empty() {
            auto_label.to_owned()
        } else {
            choice
                .selected
                .iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
        };
    }
    let auto_label = if view.labels.recognition_auto.is_empty() {
        "Auto".to_owned()
    } else {
        view.labels.recognition_auto.clone()
    };
    match action {
        ToggleMaster => view.enabled = !view.enabled,
        ToggleHeadsetRuby => view.headset.ruby_enabled = !view.headset.ruby_enabled,
        ToggleWristRuby => view.wrist.ruby_enabled = !view.wrist.ruby_enabled,
        ToggleWristFollowView => view.wrist.follow_view = !view.wrist.follow_view,
        ToggleWristMenu => view.wrist_menu.enabled = !view.wrist_menu.enabled,
        ToggleOcr => view.ocr.enabled = !view.ocr.enabled,
        ToggleVision => view.vision.enabled = !view.vision.enabled,
        ToggleOcrGesture => view.ocr.gesture = !view.ocr.gesture,
        ToggleOscOriginal => view.osc.original = !view.osc.original,
        ToggleOscMuteSync => view.osc.mute_sync = !view.osc.mute_sync,
        ToggleUnitext => view.unitext.enabled = !view.unitext.enabled,
        ToggleUnitextIncludeMicrophone => {
            view.unitext.include_microphone = !view.unitext.include_microphone;
        }
        ToggleUnitextMuteSync => view.unitext.mute_sync = !view.unitext.mute_sync,
        ToggleUnitextIncludeSpeaker => {
            view.unitext.include_speaker = !view.unitext.include_speaker;
        }
        ToggleUnitextPreserveOriginal => {
            view.unitext.preserve_original = !view.unitext.preserve_original;
        }
        SetDisplayContent(value) => view.content.value = value,
        SetWristHand(value) => view.wrist.hand.value = value,
        SetOscStrategy(value) => view.osc.strategy.value = value,
        ToggleRecognitionLanguage { group, value } => {
            let choice = recognition(group, view);
            if let Some(pos) = choice.selected.iter().position(|item| item.value == value) {
                choice.selected.remove(pos);
            } else if choice.selected.len() < choice.max_selected
                && let Some(opt) = choice.options.iter().find(|opt| opt.value == value)
            {
                choice
                    .selected
                    .push(super::dashboard::DashboardRecognitionOption {
                        value: opt.value.clone(),
                        label: opt.label.clone(),
                        can_prioritize: !choice.selected.is_empty(),
                    });
            }
            sync_recognition(choice, &auto_label);
        }
        PrioritizeRecognitionLanguage { group, index } => {
            let choice = recognition(group, view);
            if index > 0 && index < choice.selected.len() {
                let picked = choice.selected.remove(index);
                choice.selected.insert(0, picked);
                sync_recognition(choice, &auto_label);
            }
        }
        ClearRecognitionLanguages(group) => {
            let choice = recognition(group, view);
            choice.selected.clear();
            sync_recognition(choice, &auto_label);
        }
        SetTranslationMode(value) => view.language.mode.value = value,
        SetTargetLanguage {
            group,
            index,
            value,
        } => {
            if let Some(choice) = targets(group, view).get_mut(index) {
                choice.value = value;
            }
        }
        AddTarget(group) => {
            let list = targets(group, view);
            if list.len() < 3 {
                list.push(list.first().cloned().unwrap_or_default());
            }
        }
        DeleteTarget { group, index } => {
            let list = targets(group, view);
            if index < list.len() {
                list.remove(index);
            }
        }
        MoveTarget {
            group,
            index,
            offset,
        } => {
            let list = targets(group, view);
            let next = index as i32 + offset;
            if index < list.len() && next >= 0 && (next as usize) < list.len() {
                list.swap(index, next as usize);
            }
        }
        SaveLanguagePreset(_) => {
            let id = format!("preview-{}", view.language.presets.options.len() + 1);
            view.language.presets.options.push(DashboardOption {
                value: id,
                label: "Preview preset".into(),
            });
        }
        ApplyLanguagePreset(value) => view.language.presets.value = value,
        DeleteLanguagePreset(value) => view.language.presets.options.retain(|v| v.value != value),
        HeadsetWidthDown | HeadsetWidthUp => step_number(
            &mut view.headset.width,
            if action == HeadsetWidthUp {
                0.02
            } else {
                -0.02
            },
            " m",
        ),
        WristWidthDown | WristWidthUp => step_number(
            &mut view.wrist.width,
            if action == WristWidthUp { 0.02 } else { -0.02 },
            " m",
        ),
        HeadsetOpacityDown | HeadsetOpacityUp => step_number(
            &mut view.headset.opacity,
            if action == HeadsetOpacityUp { 5. } else { -5. },
            "%",
        ),
        WristOpacityDown | WristOpacityUp => step_number(
            &mut view.wrist.opacity,
            if action == WristOpacityUp { 5. } else { -5. },
            "%",
        ),
        AdjustDisplayPosition {
            kind,
            field,
            direction,
            coarse,
        } => {
            let list = if kind == DisplayKind::Wrist {
                &mut view.wrist.position
            } else {
                &mut view.headset.position
            };
            let rotation = matches!(
                field,
                super::dashboard::PositionField::Pitch
                    | super::dashboard::PositionField::Yaw
                    | super::dashboard::PositionField::Roll
            );
            if let Some(value) = list.iter_mut().find(|v| v.field == field) {
                step_number(
                    &mut value.value,
                    direction as f32
                        * if rotation { 5. } else { 0.01 }
                        * if coarse { 5. } else { 1. },
                    if rotation { "°" } else { " m" },
                );
            }
        }
        AdjustDisplayAppearance {
            kind,
            field,
            direction,
            coarse,
        } => {
            let list = if kind == DisplayKind::Wrist {
                &mut view.wrist.appearance
            } else {
                &mut view.headset.appearance
            };
            let delta = direction as f32
                * match field {
                    super::dashboard::AppearanceField::Width => {
                        if kind == DisplayKind::Wrist {
                            if coarse { 0.05 } else { 0.01 }
                        } else if coarse {
                            0.15
                        } else {
                            0.05
                        }
                    }
                    super::dashboard::AppearanceField::Opacity => {
                        if coarse {
                            10.
                        } else {
                            5.
                        }
                    }
                    super::dashboard::AppearanceField::FontSize => {
                        if coarse {
                            5.
                        } else {
                            1.
                        }
                    }
                };
            if let Some(item) = list.iter_mut().find(|v| v.field == field) {
                let unit = match field {
                    super::dashboard::AppearanceField::Width => " m",
                    super::dashboard::AppearanceField::FontSize => " px",
                    _ => "%",
                };
                let number = item
                    .value
                    .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
                    .parse::<f32>()
                    .unwrap_or(0.);
                let next = number + delta;
                item.value = if field == super::dashboard::AppearanceField::Width {
                    format!("{next:.2}{unit}")
                } else {
                    format!("{}{unit}", next.round() as i32)
                };
                if field == super::dashboard::AppearanceField::Width {
                    if kind == DisplayKind::Wrist {
                        view.wrist.width = item.value.clone();
                    } else {
                        view.headset.width = item.value.clone();
                    }
                } else if field == super::dashboard::AppearanceField::Opacity {
                    if kind == DisplayKind::Wrist {
                        view.wrist.opacity = item.value.clone();
                    } else {
                        view.headset.opacity = item.value.clone();
                    }
                }
            }
        }
        ResetDisplayPosition(kind) => {
            let defaults: DashboardViewModel =
                serde_json::from_str(include_str!("preview-fixture.json")).expect("valid fixture");
            if kind == DisplayKind::Wrist {
                view.wrist.position = defaults.wrist.position;
            } else {
                view.headset.position = defaults.headset.position;
            }
        }
        AdjustWristMenuOpacity { direction, coarse } => {
            let current = view
                .wrist_menu
                .opacity
                .trim_end_matches('%')
                .parse::<i32>()
                .unwrap_or(100);
            let step = if coarse { 10 } else { 5 };
            set_view_wrist_menu_opacity(view, current + direction * step);
        }
        _ => {}
    }
}

fn set_view_wrist_menu_opacity(view: &mut DashboardViewModel, pct: i32) {
    let clamped = pct.clamp(10, 100);
    view.wrist_menu.opacity = format!("{clamped}%");
    view.wrist_menu.can_decrease_opacity = clamped > 10;
    view.wrist_menu.can_increase_opacity = clamped < 100;
}
fn step_number(value: &mut String, delta: f32, unit: &str) {
    let number = value
        .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
        .parse::<f32>()
        .unwrap_or(0.);
    *value = format!("{:.2}{unit}", number + delta);
}

fn sample_ruby_caption_line() -> CaptionLine {
    use vrcs_core::RubyRun;
    CaptionLine {
        kind: CaptionLineKind::Original,
        text: "東京で食べ物を申し込む。".into(),
        language: Some("ja".into()),
        preset_ruby: vec![
            RubyRun::Ruby {
                b: "東京".into(),
                r: "とうきょう".into(),
            },
            RubyRun::Plain { t: "で".into() },
            RubyRun::Ruby {
                b: "食".into(),
                r: "た".into(),
            },
            RubyRun::Plain { t: "べ".into() },
            RubyRun::Ruby {
                b: "物".into(),
                r: "もの".into(),
            },
            RubyRun::Plain { t: "を".into() },
            RubyRun::Ruby {
                b: "申".into(),
                r: "もう".into(),
            },
            RubyRun::Plain { t: "し".into() },
            RubyRun::Ruby {
                b: "込".into(),
                r: "こ".into(),
            },
            RubyRun::Plain { t: "む。".into() },
        ],
    }
}

pub fn mode() -> Option<bool> {
    match std::env::var("VRCS_VR_PREVIEW").as_deref() {
        Ok("mock") => Some(false),
        Ok("live") => Some(true),
        _ => None,
    }
}
pub fn setup(app: &tauri::AppHandle, live: bool) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("VRCS_VR_SURFACE_SMOKE").is_some() {
        let mut preview = Preview::new(false, Arc::new(Mutex::new(Placement::default())));
        let mut views = Vec::new();
        for panel in [0, 2, 3, 5, 8, 10, 12, 13] {
            if panel == 13 {
                preview
                    .layout_edit
                    .enter(&preview.edit_config, false, Some(head_pose()));
                preview.layout_edit.selected = Some(EditTarget::Headset);
            }
            preview.panel = panel;
            views.push((
                preview.surface_id().unwrap(),
                preview.surface_view().unwrap(),
            ));
        }
        preview.layout_edit.cancel();
        preview.panel = 0;
        preview.menu_items = vec![
            vrcs_core::WristMenuItemId::Wrist,
            vrcs_core::WristMenuItemId::Headset,
            vrcs_core::WristMenuItemId::Osc,
            vrcs_core::WristMenuItemId::Unitext,
            vrcs_core::WristMenuItemId::OscMuteSync,
            vrcs_core::WristMenuItemId::Translation,
            vrcs_core::WristMenuItemId::Ocr,
            vrcs_core::WristMenuItemId::Vision,
            vrcs_core::WristMenuItemId::LayoutEdit,
            vrcs_core::WristMenuItemId::Settings,
        ];
        preview.menu_openxr_settings = true;
        views.push((SurfaceId::Menu, preview.surface_view().unwrap()));
        preview.menu_items = vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec();
        preview.menu_openxr_settings = false;
        preview.menu_ui.apply(
            &wrist_menu::Command::Page(wrist_menu::Page::Players),
            &preview.players,
        );
        views.push((SurfaceId::MenuPanel, preview.surface_view().unwrap()));
        preview.view.headset.ruby_enabled = true;
        preview.view.wrist.ruby_enabled = true;
        preview.panel = 2;
        views.push((SurfaceId::Dialogue, preview.surface_view().unwrap()));
        preview.panel = 3;
        views.push((SurfaceId::Headset, preview.surface_view().unwrap()));
        preview.view.headset.ruby_enabled = false;
        preview.view.wrist.ruby_enabled = false;
        let dark = preview.controls.dark;
        views.extend([
            (SurfaceId::PlayerAudio, SurfaceView::PlayerAudio {
                dark,
                notice: super::player_audio_ui::Prompt {
                    request_id: 1,
                    title: "Player audio consent".into(),
                    intro: "Read the notice before continuing.".into(),
                    sections: vec![super::player_audio_ui::Section {
                        title: "Audio use".into(),
                        paragraphs: vec!["Only explicitly selected audio is processed.".repeat(30)],
                    }],
                    remaining_seconds: 0,
                    reading_status: "Ready".into(),
                    confirm: "Confirm".into(), cancel: "Cancel".into(),
                    previous: "Previous".into(), next: "Next".into(), scroll_hint: "Scroll to read".into(),
                },
            }),
            (SurfaceId::Dashboard, SurfaceView::Dashboard {
                dark,
                dashboard: Arc::new(preview.view.clone()),
                ui: super::dashboard::DashboardUi::default(),
            }),
            (SurfaceId::OcrSelection, SurfaceView::OcrSelection { dark }),
            (SurfaceId::OcrResult, SurfaceView::OcrResult {
                dark,
                scene: super::ocr_plane::OcrScene {
                    aspect: 1.6,
                    opacity: 0.94,
                    blocks: vec![
                        super::ocr_plane::OcrSceneBlock {
                            id: 0,
                            text: "Open settings · 打开设置".into(),
                            quad: [[0.12, 0.18], [0.54, 0.20], [0.52, 0.34], [0.11, 0.32]],
                            masks: vec![[[0.12, 0.18], [0.54, 0.20], [0.52, 0.34], [0.11, 0.32]]],
                        },
                        super::ocr_plane::OcrSceneBlock {
                            id: 1,
                            text: "A longer translation can expand beside the original label without covering nearby text.".into(),
                            quad: [[0.58, 0.58], [0.71, 0.58], [0.71, 0.63], [0.58, 0.63]],
                            masks: vec![[[0.58, 0.58], [0.71, 0.58], [0.71, 0.63], [0.58, 0.63]]],
                        },
                    ],
                    excluded: vec![[[0.78, 0.52], [0.90, 0.52], [0.90, 0.74], [0.78, 0.74]]],
                }.into(),
            }),
        ]);
        super::surface::smoke(app.clone(), views);
        return Ok(());
    }
    app.add_capability(include_str!("../../vr-preview.capability.json"))?;
    let manager = app.state::<super::Manager>();
    let placement = if live {
        manager.placement.clone()
    } else {
        Arc::new(Mutex::new(Placement::default()))
    };
    app.manage(PreviewState(Mutex::new(Preview::new(live, placement))));
    tauri::WebviewWindowBuilder::new(
        app,
        "vr-preview",
        tauri::WebviewUrl::App("index.html?window=vr-preview".into()),
    )
    .title(if live {
        "VRCS · VR Preview · LIVE"
    } else {
        "VRCS · VR Preview · MOCK"
    })
    .inner_size(1280., 900.)
    .min_inner_size(900., 680.)
    .build()?;
    Ok(())
}
fn require_window(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "vr-preview" {
        Ok(())
    } else {
        Err("Preview commands require the preview window".into())
    }
}

#[tauri::command]
pub fn vr_preview_open(
    window: WebviewWindow,
    state: State<'_, PreviewState>,
) -> Result<Info, String> {
    require_window(&window)?;
    let mut p = state.0.lock().map_err(|e| e.to_string())?;
    p.cancel();
    p.session += 1;
    p.generation += 1;
    p.render()?;
    Ok(p.info())
}

#[tauri::command]
pub fn vr_preview_update(
    window: WebviewWindow,
    state: State<'_, PreviewState>,
    manager: State<'_, super::Manager>,
    session: u32,
    operation: Operation,
) -> Result<Info, String> {
    require_window(&window)?;
    let mut p = state.0.lock().map_err(|e| e.to_string())?;
    if p.session != session {
        return Err("Stale preview session".into());
    }
    let expected_players = if p.live {
        let (controls, players, revision) = {
            let hub = manager.controls.lock().map_err(|e| e.to_string())?;
            (
                hub.snapshot(),
                hub.player_display().clone(),
                hub.player_display_revision(),
            )
        };
        let expected = (controls.owner_epoch, revision);
        p.sync_control_views(controls, players);
        if let Some(view) = manager.preview_view() {
            p.sync_dashboard_view(view)?;
        }
        if let Some(config) = manager.preview_config() {
            p.sync_overlay_config(&config);
        }
        expected
    } else {
        (0, 0)
    };
    let effects = p.update(operation)?;
    let mut dispatch = Vec::new();
    for effect in effects {
        if p.live {
            dispatch.push(effect);
        } else {
            p.apply_mock(effect);
        }
    }
    p.refresh();
    p.render()?;
    let info = p.info();
    drop(p);
    for effect in dispatch {
        match effect {
            Effect::PlayerDisplay(action) => super::control_dispatch::dispatch_player_display(
                window.app_handle(),
                &manager.controls,
                ControlSource::DevPreview,
                expected_players,
                action,
            ),
            Effect::Control(action) => super::control_dispatch::dispatch_control(
                window.app_handle(),
                &manager.controls,
                ControlSource::DevPreview,
                action,
            ),
            Effect::Dashboard(action) => window
                .emit_to("main", "vr-dashboard-action", action)
                .map_err(|e| e.to_string())?,
            Effect::Placement(request) => {
                let hub = manager.controls.lock().map_err(|e| e.to_string())?;
                let epoch = if hub.active() {
                    hub.snapshot().owner_epoch
                } else {
                    0
                };
                drop(hub);
                super::ui_runtime::dispatch_placement(
                    window.app_handle(),
                    epoch,
                    &manager.placement,
                    request,
                );
            }
        }
    }
    Ok(info)
}

#[tauri::command]
pub fn vr_preview_frame(
    window: WebviewWindow,
    state: State<'_, PreviewState>,
    session: u32,
) -> Result<tauri::ipc::Response, String> {
    require_window(&window)?;
    let mut p = state.0.lock().map_err(|e| e.to_string())?;
    if p.session != session {
        return Err("Stale preview session".into());
    }
    let rgba = p.render_rgba()?;
    Ok(tauri::ipc::Response::new(rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds_center(bounds: [f32; 4]) -> [f32; 2] {
        [(bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5]
    }

    fn region_center(p: &Preview, id: u8) -> [f32; 2] {
        bounds_center(
            p.layout
                .as_ref()
                .expect("preview layout")
                .regions
                .iter()
                .find(|r| r.id == id)
                .unwrap_or_else(|| panic!("missing region {id}"))
                .bounds,
        )
    }

    fn menu_region_center(p: &Preview, pred: impl Fn(&wrist_menu::Command) -> bool) -> [f32; 2] {
        bounds_center(
            p.layout
                .as_ref()
                .expect("preview layout")
                .regions
                .iter()
                .find(|r| r.menu.as_ref().is_some_and(&pred))
                .expect("missing matching menu region")
                .bounds,
        )
    }

    #[test]
    fn personnel_entry_navigates_without_capture_and_stale_release_cannot_hide_a_track() {
        let mut p = mock();
        p.render().unwrap();
        let point = menu_region_center(&p, |cmd| {
            matches!(cmd, wrist_menu::Command::Page(wrist_menu::Page::Players))
        });
        p.input(input(&p, point, 0)).unwrap();
        p.input(input(&p, point, 1)).unwrap();
        assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
        p.render().unwrap();
        let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(view["ui"]["page"], "players");
        assert!(p.pending.iter().all(Option::is_none));
        let track_point = menu_region_center(&p, |cmd| {
            matches!(
                cmd,
                wrist_menu::Command::Display(player_display::Action::SetUserSourceDisabled { .. })
            )
        });
        p.input(input(&p, track_point, 0)).unwrap();
        p.input(input(&p, track_point, 1)).unwrap();
        let release = input(&p, track_point, 0);
        p.layout_changed();
        assert!(p.input(release).is_err());
        assert!(p.pressed.is_none());
    }

    #[test]
    fn mock_personnel_source_and_visibility_controls_are_independent() {
        let mut p = mock();
        let first = p.players.players[0].clone();
        let languages = p.players.languages.clone();
        let select = |p: &mut Preview, action| {
            p.apply_mock(Effect::PlayerDisplay(action));
            assert!(p.players.busy);
            p.player_pending.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
            p.refresh();
            assert!(!p.players.busy);
            assert!(p.players.error.is_none());
        };
        select(
            &mut p,
            player_display::Action::SetUserSourceDisabled {
                user_id: first.user_id.clone().unwrap(),
                source: "vrchat_chatbox".into(),
                disabled: true,
            },
        );
        assert!(
            p.players
                .players
                .iter()
                .filter(|player| player.user_id == first.user_id)
                .all(|player| player.chatbox_disabled)
        );
        assert_eq!(p.players.languages, languages);
        select(
            &mut p,
            player_display::Action::SetTrackHidden {
                track_id: first.track_id.clone().unwrap(),
                hidden: true,
            },
        );
        assert!(p.players.players[0].hidden);
        assert!(
            p.players
                .players
                .iter()
                .filter(|player| player.user_id == first.user_id)
                .all(|player| player.voice_disabled && player.voice_locked)
        );
        select(&mut p, player_display::Action::ShowAllTracks(()));
        assert!(p.players.players.iter().all(|player| !player.hidden));
        select(&mut p, player_display::Action::SetFollowDefault(false));
        assert_eq!(p.players.languages, languages);
        select(
            &mut p,
            player_display::Action::SetSourceLanguageHidden {
                language: "fr".into(),
                hidden: true,
            },
        );
        assert!(
            p.players
                .languages
                .iter()
                .find(|language| language.code == "fr")
                .unwrap()
                .hidden
        );
        select(&mut p, player_display::Action::SetFollowDefault(true));
        assert!(p.players.follow_default);
        assert!(
            p.players
                .languages
                .iter()
                .find(|language| language.code == "en")
                .unwrap()
                .hidden
        );
    }

    #[test]
    fn mock_personnel_failure_keeps_confirmed_values_and_does_not_block_quick_controls() {
        let mut p = mock();
        p.fail_save = true;
        let before = p.players.players.clone();
        let action = player_display::Action::SetTrackHidden {
            track_id: before[0].track_id.clone().unwrap(),
            hidden: true,
        };
        p.apply_mock(Effect::PlayerDisplay(action));
        assert!(p.players.busy);
        assert_eq!(p.players.players, before);
        p.apply_mock(Effect::PlayerDisplay(
            player_display::Action::ShowAllTracks(()),
        ));
        p.apply_mock(Effect::Control(ControlAction::SetOscEnabled(true)));
        assert!(p.pending[2].is_some());
        p.pending[2].as_mut().unwrap().1 = Instant::now() + Duration::from_secs(1);
        p.player_pending.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
        p.refresh();
        assert!(!p.players.busy);
        assert!(p.players.error.as_deref().unwrap().contains("failed"));
        assert_eq!(p.players.players, before);
        assert!(p.pending[2].is_some());
    }

    #[test]
    fn live_personnel_sync_invalidates_old_hits_and_owner_or_tracking_reset_closes_settings() {
        let mut p = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        let players = sample_player_display(Scene::Long);
        p.sync_control_views(p.controls.clone(), players);
        p.menu_ui.apply(
            &wrist_menu::Command::Page(wrist_menu::Page::Players),
            &p.players,
        );
        p.menu_ui.player_page = 2;
        p.render().unwrap();
        let point = region_center(&p, 5);
        p.input(input(&p, point, 0)).unwrap();
        p.input(input(&p, point, 1)).unwrap();
        let release = input(&p, point, 0);
        let mut players = p.players.clone();
        players.players.truncate(1);
        p.sync_control_views(p.controls.clone(), players.clone());
        assert_eq!(p.menu_ui.player_page, 0);
        assert!(p.pressed.is_none());
        assert!(p.layout.is_none());
        assert!(p.input(release).is_err());
        let mut controls = p.controls.clone();
        controls.owner_epoch += 1;
        p.sync_control_views(controls, players);
        assert_eq!(p.menu_ui.page, wrist_menu::Page::Home);
        for operation in [
            Operation::Tracking { available: false },
            Operation::OriginChanged,
        ] {
            p.menu_ui.page = wrist_menu::Page::Languages;
            p.update(operation).unwrap();
            assert_eq!(p.menu_ui.page, wrist_menu::Page::Home);
        }
    }

    #[test]
    fn live_personnel_release_emits_a_request_without_mutating_the_snapshot() {
        let mut p = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        p.sync_control_views(p.controls.clone(), sample_player_display(Scene::Normal));
        p.menu_ui.apply(
            &wrist_menu::Command::Page(wrist_menu::Page::Players),
            &p.players,
        );
        p.render().unwrap();
        let before = p.players.clone();
        let region = p
            .layout
            .as_ref()
            .unwrap()
            .regions
            .iter()
            .find(|r| {
                matches!(
                    &r.menu,
                    Some(wrist_menu::Command::Display(
                        player_display::Action::SetUserSourceDisabled { disabled: true, .. }
                    ))
                )
            })
            .expect("source toggle region")
            .clone();
        let Some(wrist_menu::Command::Display(action)) = region.menu else {
            unreachable!();
        };
        let point = bounds_center(region.bounds);
        for buttons in [0, 1] {
            assert!(p.input(input(&p, point, buttons)).unwrap().is_empty());
        }
        let effects = p.input(input(&p, point, 0)).unwrap();
        assert!(matches!(effects.as_slice(), [Effect::PlayerDisplay(value)] if value == &action));
        assert_eq!(p.players, before);
        assert!(p.player_pending.is_none());
    }

    fn mock() -> Preview {
        Preview::new(false, Arc::new(Mutex::new(Placement::default())))
    }
    fn input(p: &Preview, point: [f32; 2], buttons: u8) -> Input {
        Input {
            panel: p.panel,
            generation: p.generation,
            revision: p.revision,
            point: Some(point),
            buttons,
            depth: 0.8,
            rotation: [0.; 3],
        }
    }
    fn apply(p: &mut Preview, operation: Operation) {
        for effect in p.update(operation).unwrap() {
            p.apply_mock(effect);
        }
        p.refresh();
        p.render().unwrap();
    }

    #[test]
    fn passive_panels_use_gpu_ui_without_pointer_actions_and_hide_expired_content() {
        let mut p = mock();
        for (panel, kind, content) in [
            (3, "headset", "messages"),
            (8, "ocr_progress", "progress"),
            (11, "ocr_progress", "progress"),
        ] {
            apply(&mut p, Operation::Select { panel });
            let surface = p.surface.as_ref().expect("passive panel uses GpuUi");
            let view = serde_json::to_value(&surface.view).unwrap();
            assert_eq!(view["kind"], kind);
            assert!(!view[content].is_null());
            let pointer = input(&p, [0.5, 0.5], 1);
            assert!(p.input(pointer).unwrap().is_empty());
            p.render().unwrap();
            assert_eq!(p.info().pointer, None);
            apply(
                &mut p,
                Operation::Scene {
                    scene: Scene::Expired,
                },
            );
            let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
            assert!(view[content].is_null() || view[content].as_array().is_some_and(Vec::is_empty));
            apply(
                &mut p,
                Operation::Scene {
                    scene: Scene::Normal,
                },
            );
        }
    }

    #[test]
    fn key_progress_preview_confirms_success_before_hiding() {
        use super::super::ocr_progress::Stage;
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 11 });
        let mut steps = Vec::new();
        for _ in 0..6 {
            let SurfaceView::OcrProgress { progress, .. } = p.surface_view().unwrap() else {
                panic!("Key acquisition must use the production progress surface");
            };
            steps.push(progress.map(|view| (view.stages, view.translation_fraction)));
            apply(&mut p, Operation::Advance);
        }
        let acquiring = [
            Stage::Complete,
            Stage::Complete,
            Stage::Active,
            Stage::Pending,
        ];
        assert_eq!(
            steps,
            vec![
                Some((acquiring, None)),
                Some((acquiring, Some((1, 4)))),
                Some((acquiring, Some((3, 4)))),
                Some((acquiring, None)),
                Some(([Stage::Complete; 4], None)),
                None,
            ]
        );
        for (scene, failed_stage) in [(Scene::Unavailable, 0), (Scene::Error, 2)] {
            apply(&mut p, Operation::Scene { scene });
            let SurfaceView::OcrProgress {
                progress: Some(view),
                ..
            } = p.surface_view().unwrap()
            else {
                panic!("Key failures must remain visible in the preview");
            };
            assert_eq!(view.stages[failed_stage], Stage::Failed);
        }
    }

    #[test]
    fn every_panel_renders_gpu_layout_and_reset_invalidates_old_input() {
        let mut p = mock();
        for panel in 0..PANELS.len() as u32 {
            apply(&mut p, Operation::Select { panel });
            assert!(p.surface_id().is_some());
            assert!(p.layout.is_some());
            assert!(p.draw_list.is_some());
            assert!(p.info().frame_id > 0);
            assert!(p.info().width > 0 && p.info().height > 0);
        }
        let old = input(&p, [0.5, 0.5], 0);
        apply(&mut p, Operation::Reset);
        assert!(p.input(old).is_err());
    }

    #[test]
    fn gpu_preview_pointer_tracks_panel_background_and_clears_on_leave_or_tracking_loss() {
        let mut p = mock();
        for panel in [1, 2, 4, 5, 9] {
            apply(&mut p, Operation::Select { panel });
            let key = p.surface_key();
            let idle = input(&p, [0.5, 0.5], 0);
            apply(&mut p, Operation::Pointer { input: idle });
            assert_eq!(p.info().pointer, Some([0.5, 0.5]));
            let surface = p.surface.as_ref().unwrap();
            assert_eq!(surface.pointer, Some([0.5, 0.5]));
            assert_eq!(surface.hovered, None);
            assert_eq!(surface.key, key);
            let moved = input(&p, [0.6, 0.6], 0);
            apply(&mut p, Operation::Pointer { input: moved });
            assert_eq!(p.info().pointer, Some([0.6, 0.6]));
            let mut leave = moved;
            leave.point = None;
            apply(&mut p, Operation::Pointer { input: leave });
            assert_eq!(p.info().pointer, None);
            apply(&mut p, Operation::Pointer { input: moved });
            apply(&mut p, Operation::Cancel);
            assert_eq!(p.info().pointer, None);
            apply(&mut p, Operation::Pointer { input: moved });
            apply(&mut p, Operation::Tracking { available: false });
            assert_eq!(p.info().pointer, None);
            apply(&mut p, Operation::Tracking { available: true });
        }
    }

    #[test]
    fn mock_menu_cursor_covers_background_without_expanding_button_hits() {
        let mut p = mock();
        p.render().unwrap();
        let btn0 = region_center(&p, 0);
        let layout = p.layout.as_ref().unwrap();
        let [ml, mt, _, mb] = layout.menu_bounds.unwrap();
        let b0 = layout.regions.iter().find(|r| r.id == 0).unwrap().bounds;
        let b1 = layout.regions.iter().find(|r| r.id == 1).unwrap().bounds;
        let b0_left = b0[0];
        let gap_01 = [(b0[2] + b1[0]) * 0.5, (mt + mb) * 0.5];
        let cap_left_bg = [(ml + b0_left) * 0.5, (mt + mb) * 0.5];
        let outer_corner = [ml + 0.005, mt + 0.005];
        let left_margin = [ml * 0.5, (mt + mb) * 0.5];
        for (point, visible, hit) in [
            (btn0, true, true),
            (gap_01, true, false),
            ([0.5, 364. / 384.], true, false),
            ([0.5, 148. / 384.], true, false),
            (cap_left_bg, true, false),
            (outer_corner, false, false),
            (left_margin, false, false),
            ([0.5, 64. / 384.], false, false),
        ] {
            let idle = input(&p, point, 0);
            apply(&mut p, Operation::Pointer { input: idle });
            assert_eq!(p.info().pointer, visible.then_some(point), "{point:?}");
            let surface = p.surface.as_ref().unwrap();
            assert_eq!(surface.hovered, hit.then_some(0), "{point:?}");
            if !hit {
                let down = input(&p, point, 1);
                assert!(p.input(down).unwrap().is_empty());
                let up = input(&p, point, 0);
                assert!(p.input(up).unwrap().is_empty());
                assert!(p.pending.iter().all(Option::is_none));
            }
        }
        let idle = input(&p, btn0, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        let down = input(&p, btn0, 1);
        apply(&mut p, Operation::Pointer { input: down });
        assert!(p.pending.iter().all(Option::is_none));
        let up = input(&p, btn0, 0);
        apply(&mut p, Operation::Pointer { input: up });
        assert!(p.pending[0].is_some());
        p.pending[0].as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
        p.refresh();
        assert!(p.controls.items[0].requested);
    }

    #[test]
    fn menu_hold_recenters_world_dialogue_once_without_toggling_it() {
        let mut p = mock();
        p.controls.items[0].requested = true;
        let original = transform::matrix(0., 90., 0., [3., 1., 2.]);
        {
            let mut placement = p.placement.lock().unwrap();
            placement.sync_mode(Mode::World);
            placement.initialize_world(original);
        }
        p.render().unwrap();
        let key = p.surface_key();
        let point = region_center(&p, 0);
        let idle = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        let down = input(&p, point, 1);
        apply(&mut p, Operation::Pointer { input: down });
        std::thread::sleep(Duration::from_millis(350));
        apply(&mut p, Operation::Pointer { input: down });
        let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        let progress = view["hold_progress"].as_f64().expect("hold progress");
        assert!((0. ..1.).contains(&progress));
        assert_eq!(p.info().pose, Some(original));
        assert_eq!(p.surface_key(), key);
        assert!(p.layout.is_some());

        std::thread::sleep(Duration::from_millis(350));
        apply(&mut p, Operation::Pointer { input: down });
        assert_eq!(p.info().pose, Some(dialogue::in_front(head_pose())));
        assert_eq!(p.info().mode, Mode::World);
        let revision = p.placement.lock().unwrap().revision;
        apply(&mut p, Operation::Pointer { input: down });
        assert_eq!(p.placement.lock().unwrap().revision, revision);
        assert_eq!(p.surface_key(), key);

        let up = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: up });
        assert!(p.pending.iter().all(Option::is_none));
        assert!(p.controls.items[0].requested);
        assert!(
            serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap()["hold_progress"]
                .is_null()
        );
        assert_eq!(p.placement.lock().unwrap().revision, revision);
    }

    #[test]
    fn menu_hold_clears_when_cancelled_and_requires_world_dialogue() {
        let mut p = mock();
        p.controls.items[0].requested = true;
        p.placement.lock().unwrap().sync_mode(Mode::World);
        p.refresh();
        p.render().unwrap();
        let original = p.info().pose;
        let point = region_center(&p, 0);
        for operation in [Operation::Cancel, Operation::Tracking { available: false }] {
            let idle = input(&p, point, 0);
            apply(&mut p, Operation::Pointer { input: idle });
            let down = input(&p, point, 1);
            apply(&mut p, Operation::Pointer { input: down });
            assert!(p.hold_progress.is_some());
            apply(&mut p, operation);
            assert_eq!(p.hold_progress, None);
            assert_eq!(p.pressed, None);
            assert_eq!(p.info().pose, original);
            assert!(p.pending.iter().all(Option::is_none));
            apply(&mut p, Operation::Tracking { available: true });
        }
        for (mode, enabled) in [(Mode::Wrist, true), (Mode::World, false)] {
            p.placement.lock().unwrap().sync_mode(mode);
            p.controls.items[0].requested = enabled;
            p.dirty = true;
            p.render().unwrap();
            let idle = input(&p, point, 0);
            apply(&mut p, Operation::Pointer { input: idle });
            let down = input(&p, point, 1);
            apply(&mut p, Operation::Pointer { input: down });
            assert_eq!(p.hold_progress, None);
            assert_eq!(p.pressed, Some(0));
            let up = input(&p, point, 0);
            let effects = p.input(up).unwrap();
            assert!(matches!(effects.as_slice(), [Effect::Control(_)]));
        }
    }

    #[test]
    fn dashboard_activates_current_gpu_command_only_after_a_matching_release() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 1 });
        let region = p
            .layout
            .as_ref()
            .unwrap()
            .regions
            .iter()
            .find(|r| {
                matches!(
                    r.dashboard,
                    Some(super::super::dashboard::DashboardCommand::Action(_))
                )
            })
            .expect("dashboard action region")
            .clone();
        let point = bounds_center(region.bounds);
        assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
        assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
        assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
        assert_eq!(p.pressed, Some(region.id));
        let effects = p.input(input(&p, point, 0)).unwrap();
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::Dashboard(_) | Effect::Control(_)))
        );
        assert!(p.layout.is_none());

        p.render().unwrap();
        assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
        assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
        let old_release = input(&p, point, 0);
        p.layout_changed();
        p.render().unwrap();
        assert!(p.input(old_release).is_err());
        assert!(p.pressed.is_none());
    }

    #[test]
    fn live_placement_receipt_redraws_without_a_control_or_dashboard_change() {
        let mut p = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        p.panel = 2;
        let Some(Effect::Placement(request)) = p.place(Mode::World) else {
            panic!("expected placement request");
        };
        p.refresh();
        p.render().unwrap();
        let view = serde_json::to_value(&p.surface).unwrap();
        p.placement
            .lock()
            .unwrap()
            .resolve(request.id, false, Some("Save failed".into()));
        p.refresh();
        p.render().unwrap();
        assert!(!p.info().busy);
        assert_ne!(serde_json::to_value(&p.surface).unwrap(), view);
    }

    #[test]
    fn dialogue_drag_survives_streaming_but_cancel_and_save_failure_restore_anchor() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 2 });
        let point = region_center(&p, 0);
        let idle = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        let down = input(&p, point, 2);
        apply(&mut p, Operation::Pointer { input: down });
        assert_eq!(p.placement.lock().unwrap().dragging(), Some(1));
        apply(
            &mut p,
            Operation::Text {
                source: "A new partial".into(),
                translation: "更新".into(),
            },
        );
        assert_eq!(p.placement.lock().unwrap().dragging(), Some(1));
        let mut moved = input(&p, [0.8, 0.7], 2);
        moved.depth = 1.5;
        apply(&mut p, Operation::Pointer { input: moved });
        assert_ne!(p.info().pose, Some(wrist_pose()));
        apply(&mut p, Operation::SaveFailure { enabled: true });
        moved.buttons = 0;
        apply(&mut p, Operation::Pointer { input: moved });
        assert_eq!(p.placement.lock().unwrap().mode(), Mode::Wrist);
        assert!(p.placement.lock().unwrap().error.is_some());
        let idle = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        let down = input(&p, point, 2);
        apply(&mut p, Operation::Pointer { input: down });
        apply(&mut p, Operation::Tracking { available: false });
        assert!(p.placement.lock().unwrap().dragging().is_none());
        assert_eq!(p.placement.lock().unwrap().mode(), Mode::Wrist);
    }

    #[test]
    fn dialogue_follow_button_saves_and_rolls_back_through_the_placement_flow() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 2 });
        assert!(!p.layout.as_ref().unwrap().regions.iter().any(|r| r.id == 3));
        assert!(!p.placement.lock().unwrap().follow_view());
        apply(&mut p, Operation::Place { mode: Mode::World });
        let pose = p.info().pose;
        for (fail, expected) in [(false, true), (true, true), (false, false)] {
            apply(&mut p, Operation::SaveFailure { enabled: fail });
            let point = region_center(&p, 3);
            for buttons in [0, 1, 0] {
                let sample = input(&p, point, buttons);
                apply(&mut p, Operation::Pointer { input: sample });
            }
            let placement = p.placement.lock().unwrap();
            assert_eq!(placement.follow_view(), expected);
            assert_eq!(placement.error.is_some(), fail);
            assert!(!placement.busy());
            drop(placement);
            assert_eq!(p.info().pose, pose);
            let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
            assert_eq!(view["follow_view"], expected);
        }
    }

    #[test]
    fn live_dialogue_follow_button_dispatches_and_resolves_a_placement_request() {
        let mut p = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        apply(&mut p, Operation::Select { panel: 2 });
        let Some(Effect::Placement(anchor)) = p.place(Mode::World) else {
            panic!("expected world placement request");
        };
        p.placement.lock().unwrap().resolve(anchor.id, true, None);
        p.refresh();
        p.render().unwrap();
        let pose = p.info().pose;
        let point = region_center(&p, 3);
        for buttons in [0, 1] {
            assert!(p.input(input(&p, point, buttons)).unwrap().is_empty());
        }
        let effects = p.input(input(&p, point, 0)).unwrap();
        let [Effect::Placement(request)] = effects.as_slice() else {
            panic!("expected follow-view placement request");
        };
        assert_eq!(request.mode, Mode::World);
        assert!(request.follow_view);
        assert!(p.placement.lock().unwrap().busy());
        p.placement.lock().unwrap().resolve(request.id, true, None);
        p.refresh();
        p.render().unwrap();
        assert!(!p.info().busy);
        assert!(p.placement.lock().unwrap().follow_view());
        assert!(p.placement.lock().unwrap().head_relative_pose().is_some());
        assert_eq!(p.info().pose, pose);
        let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(view["follow_view"], true);
    }

    #[test]
    fn live_preview_loads_saved_follow_preference_and_can_disable_it() {
        let mut p = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        apply(&mut p, Operation::Select { panel: 2 });
        let mut view = p.view.clone();
        view.wrist.anchor_mode = "world".into();
        view.wrist.follow_view = true;
        p.sync_dashboard_view(view).unwrap();
        p.refresh();
        p.render().unwrap();
        assert_eq!(p.info().mode, Mode::World);
        assert!(p.placement.lock().unwrap().follow_view());
        assert!(p.placement.lock().unwrap().head_relative_pose().is_some());
        let pose = p.info().pose;
        let surface = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(surface["follow_view"], true);

        let point = region_center(&p, 3);
        for buttons in [0, 1] {
            assert!(p.input(input(&p, point, buttons)).unwrap().is_empty());
        }
        let effects = p.input(input(&p, point, 0)).unwrap();
        let [Effect::Placement(request)] = effects.as_slice() else {
            panic!("expected follow-view placement request");
        };
        assert!(!request.follow_view);
        let mut view = p.view.clone();
        view.wrist.follow_view = false;
        p.sync_dashboard_view(view).unwrap();
        assert!(p.placement.lock().unwrap().busy());
        p.placement.lock().unwrap().resolve(request.id, true, None);
        p.refresh();
        p.render().unwrap();
        assert!(!p.info().busy);
        assert_eq!(p.info().pose, pose);
        assert!(!p.placement.lock().unwrap().follow_view());
        let surface = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(surface["follow_view"], false);
    }

    #[test]
    fn live_preview_rejects_reset_and_failure_injection() {
        let mut p = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        assert!(p.update(Operation::Reset).is_err());
        assert!(p.update(Operation::SaveFailure { enabled: true }).is_err());
    }

    #[test]
    fn gpu_input_requires_current_layout_and_scroll_updates_runtime_and_rgba_frame() {
        let mut p = mock();
        p.render().unwrap();
        let point = region_center(&p, 0);
        p.layout = None;
        assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
        assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
        assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
        apply(&mut p, Operation::Select { panel: 5 });
        let close_region = p
            .layout
            .as_ref()
            .unwrap()
            .regions
            .iter()
            .find(|r| reader_action(r.id) == Some(Action::Close))
            .expect("reader close button")
            .clone();
        let close_point = bounds_center(close_region.bounds);
        for buttons in [0, 1, 0] {
            let sample = input(&p, close_point, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.info().closed);

        apply(&mut p, Operation::Select { panel: 4 });
        apply(&mut p, Operation::Scene { scene: Scene::Long });
        let rgba = p.render_rgba().unwrap();
        let info = p.info();
        assert_eq!(rgba.len(), (info.width * info.height * 4) as usize);
        assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        let frame_before = info.frame_id;
        let scroll_before = p.runtime.scroll_y;
        apply(&mut p, Operation::Scroll { delta: 0.4 });
        assert!(p.runtime.scroll_y > scroll_before);
        assert!(p.info().frame_id > frame_before);
    }

    #[test]
    fn vision_draft_panel_renders_placeholder_text_and_expired_states() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 12 });
        assert_eq!(p.surface_id(), Some(SurfaceId::Headset));
        let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(view["kind"], "vision_draft");
        assert!(!view["text"].as_str().unwrap().is_empty());

        apply(
            &mut p,
            Operation::Scene {
                scene: Scene::Empty,
            },
        );
        let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(view["text"], "");
        assert!(!view["placeholder"].as_str().unwrap().is_empty());

        apply(
            &mut p,
            Operation::Scene {
                scene: Scene::Expired,
            },
        );
        let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
        assert_eq!(view["text"], "");
        assert_eq!(view["placeholder"], "");
    }

    #[test]
    fn vision_card_supports_world_drag_wrist_anchor_and_follow_view() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 5 });
        assert_eq!(p.info().mode, Mode::World);
        assert!(!p.info().follow_view);

        // Toggle follow-view (region 10).
        let follow_pt = region_center(&p, 10);
        for buttons in [0, 1, 0] {
            let sample = input(&p, follow_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.info().follow_view);

        // Attach to wrist (region 9).
        let wrist_pt = region_center(&p, 9);
        for buttons in [0, 1, 0] {
            let sample = input(&p, wrist_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert_eq!(p.info().mode, Mode::Wrist);
        assert!(!p.info().follow_view);

        // Drag title handle (READER_DRAG_REGION) with grip and release to re-anchor in world.
        let drag_pt = region_center(&p, READER_DRAG_REGION);
        let drag_idle = input(&p, drag_pt, 0);
        apply(&mut p, Operation::Pointer { input: drag_idle });
        let drag_down = input(&p, drag_pt, 2);
        apply(&mut p, Operation::Pointer { input: drag_down });
        assert!(p.info().dragging);
        let mut moved = input(&p, [0.75, 0.3], 2);
        moved.depth = 1.6;
        apply(&mut p, Operation::Pointer { input: moved });
        moved.buttons = 0;
        apply(&mut p, Operation::Pointer { input: moved });
        assert!(!p.info().dragging);
        assert_eq!(p.info().mode, Mode::World);
        assert_ne!(p.info().pose, Some(wrist_pose()));
    }

    #[test]
    fn layout_edit_mode_and_toolbar_sync_with_dashboard_and_overlays() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 1 });
        let enter_region = p
            .layout
            .as_ref()
            .unwrap()
            .regions
            .iter()
            .find(|r| {
                matches!(
                    r.dashboard,
                    Some(super::super::dashboard::DashboardCommand::Action(
                        DashboardAction::EnterLayoutEdit
                    ))
                )
            })
            .expect("enter layout edit button")
            .clone();
        let enter_pt = bounds_center(enter_region.bounds);
        for buttons in [0, 1, 0] {
            let sample = input(&p, enter_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.info().edit_mode);
        assert!(p.dashboard.ui.edit_waiting_close);
        apply(&mut p, Operation::Advance);
        assert!(p.dashboard.ui.edit_active);
        assert!(!p.dashboard.ui.edit_waiting_close);

        for panel in [0, 2, 3] {
            apply(&mut p, Operation::Select { panel });
            let view = serde_json::to_value(&p.surface.as_ref().unwrap().view).unwrap();
            assert!(!view["edit_mode"].is_null());
        }

        // Move headset in edit mode so draft becomes dirty, then test EditToolbar save & failure.
        let before_x = p.layout_edit.draft.as_ref().unwrap().headset.offset_x_m;
        let center_pt = [0.5, 0.5];
        for (point, buttons) in [
            (center_pt, 0),
            (center_pt, 1),
            ([0.7, 0.5], 1),
            ([0.7, 0.5], 0),
        ] {
            let sample = input(&p, point, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        let after_x = p.layout_edit.draft.as_ref().unwrap().headset.offset_x_m;
        assert_ne!(after_x, before_x);
        assert!(p.layout_edit.is_dirty());

        apply(&mut p, Operation::Select { panel: 13 });
        let auto_level_pt = region_center(&p, 1);
        for buttons in [0, 1, 0] {
            let sample = input(&p, auto_level_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.layout_edit.auto_level);

        apply(&mut p, Operation::SaveFailure { enabled: true });
        let save_pt = region_center(&p, 9);
        for buttons in [0, 1, 0] {
            let sample = input(&p, save_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.layout_edit.is_saving());
        p.edit_pending_commit.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
        p.refresh();
        p.render().unwrap();
        assert!(!p.layout_edit.is_saving());
        assert!(p.layout_edit.error.is_some());
        assert!(!p.info().closed);

        apply(&mut p, Operation::SaveFailure { enabled: false });
        let save_pt = region_center(&p, 9);
        for buttons in [0, 1, 0] {
            let sample = input(&p, save_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        p.edit_pending_commit.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
        p.refresh();
        p.render().unwrap();
        assert!(!p.info().edit_mode);
        assert!(p.info().closed);
    }

    #[test]
    fn ocr_result_uses_dynamic_texture_dimensions_for_readback() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 7 });
        let draw = p.draw_list.as_ref().unwrap();
        let info = p.info();
        assert_eq!((info.width, info.height), (draw.width, draw.height));
        assert_ne!((info.width, info.height), SurfaceId::OcrResult.size());
        let rgba = p.render_rgba().unwrap();
        assert_eq!(rgba.len(), (info.width * info.height * 4) as usize);
    }

    #[test]
    fn player_audio_panel_scrolls_and_confirms() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 14 });
        apply(&mut p, Operation::Scene { scene: Scene::Long });
        assert!(p.info().can_scroll);
        assert!(p.runtime.scroll_height > p.runtime.client_height);
        let next_pt = region_center(&p, 3);
        for buttons in [0, 1, 0] {
            let sample = input(&p, next_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.runtime.scroll_y > 0.0);

        let confirm_pt = region_center(&p, 1);
        for buttons in [0, 1, 0] {
            let sample = input(&p, confirm_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.info().closed);
    }

    #[test]
    fn wrist_menu_customization_renders_new_actions_and_triggers_layout_edit() {
        use vrcs_core::WristMenuItemId;

        let mut p = mock();
        let custom_items = vec![
            WristMenuItemId::Wrist,
            WristMenuItemId::Headset,
            WristMenuItemId::Osc,
            WristMenuItemId::Unitext,
            WristMenuItemId::OscMuteSync,
            WristMenuItemId::Translation,
            WristMenuItemId::Ocr,
            WristMenuItemId::Vision,
            WristMenuItemId::LayoutEdit,
            WristMenuItemId::Settings,
        ];
        apply(
            &mut p,
            Operation::MenuItems {
                items: custom_items.clone(),
            },
        );
        apply(&mut p, Operation::MenuOpenxrSettings { enabled: true });
        assert_eq!(p.info().menu_items, custom_items);
        assert!(p.info().menu_openxr_settings);

        let regions = &p.layout.as_ref().unwrap().regions;
        for id in [0u8, 1, 2, 56, 57, 58, 59, 61, 62, 31] {
            assert!(
                regions.iter().any(|r| r.id == id),
                "missing custom wrist menu region {id}"
            );
        }

        let layout_edit_pt = region_center(&p, 62);
        for buttons in [0, 1, 0] {
            let sample = input(&p, layout_edit_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.info().edit_mode);
        assert_eq!(p.layout_edit.selected, Some(EditTarget::WristMenu));

        apply(&mut p, Operation::EditMode { enabled: false });
        apply(
            &mut p,
            Operation::MenuItems {
                items: vec![WristMenuItemId::Players, WristMenuItemId::Capture],
            },
        );
        let players_pt = region_center(&p, 4);
        for buttons in [0, 1, 0] {
            let sample = input(&p, players_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert_eq!(p.menu_ui.page, wrist_menu::Page::Players);

        apply(
            &mut p,
            Operation::MenuItems {
                items: vec![WristMenuItemId::Capture],
            },
        );
        assert_eq!(p.menu_ui.page, wrist_menu::Page::Home);
    }

    #[test]
    fn wrist_menu_opacity_and_live_config_sync() {
        use vrcs_core::WristMenuItemId;

        let mut p = mock();
        apply(&mut p, Operation::MenuOpacity { opacity: 0.45 });
        assert!((p.info().menu_opacity - 0.45).abs() < 1e-4);
        assert_eq!(p.view.wrist_menu.opacity, "45%");
        assert!(p.view.wrist_menu.can_decrease_opacity);
        assert!(p.view.wrist_menu.can_increase_opacity);

        p.apply_mock(Effect::Dashboard(DashboardAction::AdjustWristMenuOpacity {
            direction: 1,
            coarse: true,
        }));
        assert!((p.info().menu_opacity - 0.55).abs() < 1e-4);
        assert_eq!(p.view.wrist_menu.opacity, "55%");

        apply(&mut p, Operation::MenuOpacity { opacity: 0.01 });
        assert!((p.info().menu_opacity - 0.1).abs() < 1e-4);
        assert_eq!(p.view.wrist_menu.opacity, "10%");
        assert!(!p.view.wrist_menu.can_decrease_opacity);
        assert!(p.view.wrist_menu.can_increase_opacity);
        assert!(
            p.update(Operation::MenuOpacity { opacity: f32::NAN })
                .is_err()
        );

        let mut live = Preview::new(true, Arc::new(Mutex::new(Placement::default())));
        assert!(
            live.update(Operation::MenuItems {
                items: vec![WristMenuItemId::Capture],
            })
            .is_err()
        );
        assert!(
            live.update(Operation::MenuOpacity { opacity: 0.5 })
                .is_err()
        );
        assert!(
            live.update(Operation::MenuOpenxrSettings { enabled: true })
                .is_err()
        );

        let mut cfg = VrOverlayConfig::default();
        cfg.wrist_menu.items = vec![WristMenuItemId::Unitext, WristMenuItemId::Capture];
        cfg.wrist_menu.opacity = 0.65;
        live.sync_overlay_config(&cfg);
        assert_eq!(
            live.info().menu_items,
            vec![WristMenuItemId::Unitext, WristMenuItemId::Capture]
        );
        assert!((live.info().menu_opacity - 0.65).abs() < 1e-4);
    }

    #[test]
    fn ocr_reader_supports_world_drag_wrist_anchor_and_follow_view() {
        let mut p = mock();
        apply(&mut p, Operation::Select { panel: 4 });
        assert_eq!(p.info().mode, Mode::World);
        assert!(!p.info().follow_view);

        let follow_pt = region_center(&p, 10);
        for buttons in [0, 1, 0] {
            let sample = input(&p, follow_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert!(p.info().follow_view);

        let wrist_pt = region_center(&p, 9);
        for buttons in [0, 1, 0] {
            let sample = input(&p, wrist_pt, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        assert_eq!(p.info().mode, Mode::Wrist);
        assert!(!p.info().follow_view);

        let drag_pt = region_center(&p, READER_DRAG_REGION);
        let drag_idle = input(&p, drag_pt, 0);
        apply(&mut p, Operation::Pointer { input: drag_idle });
        let drag_down = input(&p, drag_pt, 2);
        apply(&mut p, Operation::Pointer { input: drag_down });
        assert!(p.info().dragging);
        let mut moved = input(&p, [0.75, 0.3], 2);
        moved.depth = 1.6;
        apply(&mut p, Operation::Pointer { input: moved });
        moved.buttons = 0;
        apply(&mut p, Operation::Pointer { input: moved });
        assert!(!p.info().dragging);
        assert_eq!(p.info().mode, Mode::World);
        assert_ne!(p.info().pose, Some(wrist_pose()));
    }
}
