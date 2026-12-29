//! Development-only interactive preview powered by the shared `VrUiDriver`.
mod mock;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager as _, State, WebviewWindow};
use vrcs_core::VrOverlayConfig;

use super::bridge::BridgeCoordinator;
use super::control_protocol::{ControlAction, ControlSnapshot, ControlSource};
use super::dashboard::{DashboardAction, DashboardSaveState, DashboardState, DashboardViewModel};
use super::gpu_ui::SurfaceRuntimeState;
use super::gpu_ui::draw::DrawList;
#[cfg(windows)]
use super::gpu_ui::painter_d3d11::{D3d11Painter, D3d11SurfaceTarget};
use super::interaction::{Hit, Key, Kind, Router, Sample, Surface};
use super::layout_edit::{EditPhase, EditTarget, EditToolbarAction, GrabTarget, LayoutEditSession};
use super::ocr_wrist::{self, Action, LaserEvent, View};
use super::placement::{self, Mode, Pose, Request};
use super::surface_protocol::{
    READER_DRAG_REGION, SurfaceId, SurfaceKey, SurfaceLayout, SurfaceState, SurfaceView,
    reader_action,
};
use super::ui_driver::{self, LayoutEditEventOutcome, MenuEventOutcome, SurfaceDrag, VrUiDriver};
use super::{player_display, wrist_menu};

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

pub struct PreviewState(Mutex<Preview>);

struct Preview {
    session: u32,
    live: bool,
    panel: u32,
    scene: Scene,
    generation: u32,
    revision: u32,
    dirty: bool,
    driver: VrUiDriver,
    runtime: SurfaceRuntimeState,
    draw_list: Option<DrawList>,
    frame_id: u64,
    frame_rgba: Option<(u64, Vec<u8>)>,
    surface: Option<SurfaceState>,
    surface_generation: Option<u32>,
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
    bridge: Arc<Mutex<BridgeCoordinator>>,
    placement_revision: u64,
    layout_edit: LayoutEditSession,
    edit_config: VrOverlayConfig,
    edit_pending_commit: Option<(u64, Instant)>,
    reader: ocr_wrist::Reader,
    reader_world_anchored: bool,
    reader_follow_view: bool,
    reader_pose: Option<Pose>,
    reader_drag: Option<SurfaceDrag>,
    vision: View,
    vision_pose: Option<Pose>,
    vision_drag: Option<SurfaceDrag>,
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
    fn new(live: bool, bridge: Arc<Mutex<BridgeCoordinator>>) -> Self {
        let view = mock::load_fixture_view();
        let controls = mock::default_controls(live, &view);
        let mut dashboard = DashboardState::new();
        dashboard.update_view(&view);
        dashboard.set_interactive(true);
        let mut driver = VrUiDriver::new();
        let _ = driver.set_locale(&view.locale);
        if let Some(dic_root) =
            std::env::var_os("VRCS_PREVIEW_RUBY_DIC").map(std::path::PathBuf::from)
        {
            let root = if dic_root.is_file() {
                dic_root
                    .parent()
                    .and_then(|p| p.parent())
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or(dic_root)
            } else {
                dic_root
            };
            let ruby_cfg = vrcs_core::RubyConfig {
                enabled: true,
                ..Default::default()
            };
            let sources = Arc::new(vrcs_core::downloads::DownloadSources::default());
            let svc = vrcs_core::ruby::RubyService::new(root, sources, ruby_cfg);
            let _ = svc.annotate_blocking("食べ物を申し込む", Some("ja"), None);
            driver.set_ruby_service(Some(svc));
        }
        let edit_config = mock::default_edit_config();
        let mut preview = Self {
            session: 0,
            live,
            panel: 0,
            scene: Scene::Normal,
            generation: 1,
            revision: 1,
            dirty: true,
            driver,
            runtime: SurfaceRuntimeState::default(),
            draw_list: None,
            frame_id: 0,
            frame_rgba: None,
            surface: None,
            surface_generation: None,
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
            bridge,
            placement_revision: 0,
            layout_edit: LayoutEditSession::default(),
            edit_config,
            edit_pending_commit: None,
            reader: Default::default(),
            reader_world_anchored: true,
            reader_follow_view: false,
            reader_pose: Some(placement::in_front(mock::head_pose())),
            reader_drag: None,
            vision: mock::default_vision_view(),
            vision_pose: Some(placement::in_front(mock::head_pose())),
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
            .filter(|_| self.surface.is_some() && self.surface_generation == Some(self.generation))
            .map(|draw| (draw.width, draw.height))
            .or_else(|| self.surface_id().map(SurfaceId::size))
            .unwrap_or((0, 0))
    }

    fn info(&self) -> Info {
        let bridge = self.bridge.lock().expect("vr bridge lock");
        let p = bridge.placement();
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
                .or_else(|| self.tracking.then(mock::wrist_pose));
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
                .or_else(|| self.tracking.then(mock::wrist_pose));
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
                    .or_else(|| self.tracking.then(mock::head_pose)),
            )
        } else {
            (
                p.display_mode(),
                p.display_mode() == Mode::World && p.follow_view(),
                p.dragging().is_some()
                    || (self.layout_edit.is_active()
                        && self.layout_edit.grabbing_target().is_some()),
                p.absolute_pose()
                    .or_else(|| self.tracking.then(mock::wrist_pose)),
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
        self.bridge
            .lock()
            .expect("vr bridge lock")
            .placement_mut()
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
            self.players = mock::sample_player_display(scene);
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
            mock::sample_blocks(scene == Scene::Long)
        };
        self.reader.sync(1, &blocks);
        self.reader_world_anchored = true;
        self.reader_follow_view = false;
        self.reader_pose = Some(placement::in_front(mock::head_pose()));
        self.reader_drag = None;
        self.vision.page = 0;
        self.vision.pinned = false;
        self.vision.world_anchored = true;
        self.vision.follow_view = false;
        self.vision_pose = Some(placement::in_front(mock::head_pose()));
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
            mock::sample_answer(scene == Scene::Long)
        };
        if scene == Scene::Partial {
            self.vision.translation = "## Streaming answer\n\nThe panel shows".into();
        }
        if self.panel == 13 {
            if !self.layout_edit.is_active() {
                self.layout_edit
                    .enter(&self.edit_config, false, Some(mock::head_pose()));
                self.layout_edit.selected = Some(EditTarget::Headset);
            }
            self.layout_edit.set_error(if scene == Scene::Error {
                Some("Synthetic layout save failed".into())
            } else {
                None
            });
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
                    && ui_driver::apply_scroll(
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
                        .enter(&self.edit_config, false, Some(mock::head_pose()));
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
                *self = Self::new(false, Arc::new(Mutex::new(BridgeCoordinator::default())));
                self.session = session;
                self.generation = generation;
            }
            Operation::Advance => {
                self.advance += 1;
                if self.layout_edit.phase == EditPhase::WaitingForDashboardClose {
                    self.layout_edit
                        .on_dashboard_visibility(false, Some(mock::head_pose()));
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
                self.bridge
                    .lock()
                    .expect("vr bridge lock")
                    .placement_mut()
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
                                self.reader_pose = Some(placement::in_front(mock::head_pose()));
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
                                self.vision_pose = Some(placement::in_front(mock::head_pose()));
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
                        .enter(&self.edit_config, false, Some(mock::head_pose()));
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
                mock::set_view_wrist_menu_opacity(&mut self.view, (clamped * 100.0).round() as i32);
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
                self.bridge
                    .lock()
                    .expect("vr bridge lock")
                    .placement()
                    .revision()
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
            revision: self.revision,
        }
    }

    fn current_layout(&self) -> Option<&SurfaceLayout> {
        (self.surface_generation == Some(self.generation))
            .then_some(self.layout.as_ref())
            .flatten()
            .filter(|layout| layout.key == self.surface_key())
    }

    fn input(&mut self, input: Input) -> Result<Vec<Effect>, String> {
        let continuing_drag = (self.panel == 2
            && self
                .bridge
                .lock()
                .expect("vr bridge lock")
                .placement()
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
            .is_some_and(|point| !ui_driver::is_valid_pointer_point(point, false))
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
        let has_pointer = matches!(self.panel, 0 | 1 | 2 | 4 | 5 | 9 | 13 | 14)
            || (self.panel == 3 && self.layout_edit.is_active());
        let cursor = input.point.filter(|point| {
            !self.closed
                && has_pointer
                && self
                    .current_layout()
                    .is_some_and(|layout| self.panel == 1 || layout.pointer_contains(*point))
        });
        self.dirty |= self.cursor != cursor;
        self.cursor = cursor;
        let point = cursor;
        let key = self.key();
        let edit_routing =
            self.panel == 13 || (self.layout_edit.is_active() && matches!(self.panel, 0 | 2 | 3));
        let active_slider = (!edit_routing && key.surface == Surface::MenuPanel)
            .then_some(self.pressed)
            .flatten()
            .filter(|&region| {
                self.current_layout().is_some_and(|layout| {
                    matches!(
                        layout.menu_command(region),
                        Some(wrist_menu::Command::Slider(_))
                    )
                })
            });
        let hit = point.and_then(|point| {
            if self.closed && matches!(self.panel, 4 | 5 | 9 | 13 | 14) {
                return None;
            }
            let layout = self.current_layout()?;
            let region = ui_driver::resolve_hit_region(
                key.surface,
                layout,
                point,
                edit_routing,
                active_slider,
            )?;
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
                self.current_layout()
                    .and_then(|layout| layout.menu_command(0)),
                Some(wrist_menu::Command::Control(
                    ControlAction::SetWristEnabled(_)
                ))
            )
            && {
                let bridge = self.bridge.lock().expect("vr bridge lock");
                let placement = bridge.placement();
                placement.display_mode() == Mode::World && !placement.busy()
            };
        let stepped = ui_driver::step_router(
            &mut self.router,
            &[sample],
            &[key],
            edit_routing,
            can_recenter,
            Instant::now(),
        );
        self.dirty |= self.hold_progress != stepped.hold_progress;
        self.hold_progress = stepped.hold_progress;
        let hover = stepped.output.hover.map(|(_, hit)| hit.region);
        self.dirty |= self.hover != hover || !stepped.output.events.is_empty();
        self.hover = hover;
        if matches!(self.panel, 4 | 5 | 9) {
            let action = point.and_then(|point| self.reader_hit(point).map(|v| v.1));
            self.pointer.event(
                point
                    .map(|p| LaserEvent::Move {
                        device: 1,
                        point: p.map(|v| v * SurfaceId::Reader.size().0 as f32),
                    })
                    .unwrap_or(LaserEvent::Leave),
                action,
            );
        }
        let controller = mock::synthetic_controller(input);
        self.update_active_drags(edit_routing, point, controller);
        let mut effects = Vec::new();
        for event in stepped.output.events {
            if edit_routing {
                self.dispatch_edit_event(event, controller);
            } else {
                self.dispatch_normal_event(event, controller, &mut effects);
            }
        }
        Ok(effects)
    }

    fn update_active_drags(
        &mut self,
        edit_routing: bool,
        point: Option<[f32; 2]>,
        controller: Pose,
    ) {
        {
            let mut bridge = self.bridge.lock().expect("vr bridge lock");
            let p = bridge.placement_mut();
            if self.panel == 2 && !edit_routing && p.dragging().is_some() {
                p.drag(1, controller, None, 0.0, 0.0);
            }
        }
        if self.panel == 4
            && let Some(drag) = &mut self.reader_drag
        {
            drag.update(controller);
            self.dirty = true;
        }
        if matches!(self.panel, 5 | 9)
            && let Some(drag) = &mut self.vision_drag
        {
            drag.update(controller);
            self.dirty = true;
        }
        if edit_routing && let Some(grab_target) = self.layout_edit.grabbing_target() {
            let ray = match grab_target {
                GrabTarget::Component(target) => {
                    let (panel_world, width_m, aspect) = self.edit_target_geometry(target);
                    panel_world.and_then(|pw| {
                        point.map(|pt| mock::synthetic_edit_ray(pw, pt, width_m, aspect))
                    })
                }
                GrabTarget::Toolbar => None,
            };
            let anchor = match grab_target {
                GrabTarget::Component(EditTarget::Wrist | EditTarget::WristMenu) => {
                    Some(mock::wrist_pose())
                }
                _ => None,
            };
            if self.layout_edit.update_drag(
                1,
                controller,
                ray,
                Some(mock::head_pose()),
                anchor,
                0.0,
                0.016,
            ) {
                self.dirty = true;
            }
        }
    }

    fn dispatch_edit_event(&mut self, event: super::interaction::Event, controller: Pose) {
        let (panel_world, ray_pose) = match event.hit.key.surface {
            Surface::Menu | Surface::Dialogue | Surface::Headset => {
                let target = match event.hit.key.surface {
                    Surface::Menu => EditTarget::WristMenu,
                    Surface::Dialogue => EditTarget::Wrist,
                    _ => EditTarget::Headset,
                };
                let (pw, width_m, aspect) = self.edit_target_geometry(target);
                let ray =
                    pw.map(|pw| mock::synthetic_edit_ray(pw, event.hit.point, width_m, aspect));
                (pw, ray)
            }
            Surface::EditToolbar => (self.layout_edit.toolbar_pose, None),
            _ => (None, None),
        };
        match ui_driver::route_layout_edit_event(
            &mut self.layout_edit,
            event,
            Some(mock::head_pose()),
            Some(controller),
            ray_pose,
            panel_world,
        ) {
            LayoutEditEventOutcome::StartedResize {
                target,
                resize_region,
            } => {
                self.pressed = Some(resize_region);
                self.last_action = format!("Layout edit: resizing {target:?}");
                self.dirty = true;
            }
            LayoutEditEventOutcome::StartedMove { target } => {
                self.pressed = Some(0);
                self.last_action = match target {
                    GrabTarget::Toolbar => "Layout edit toolbar: moving".into(),
                    GrabTarget::Component(t) => format!("Layout edit: moving {t:?}"),
                };
                self.dirty = true;
            }
            LayoutEditEventOutcome::Released => {
                self.pressed = None;
                self.last_action = if self.panel == 13 {
                    "Layout edit toolbar: positioned"
                } else {
                    "Layout edit: placement updated"
                }
                .into();
                self.layout_changed();
            }
            LayoutEditEventOutcome::Cancelled => {
                self.pressed = None;
                self.layout_changed();
            }
            LayoutEditEventOutcome::ToolbarPressed(region) => {
                self.pressed = Some(region);
            }
            LayoutEditEventOutcome::ToolbarAction(act) => {
                self.pressed = None;
                self.handle_edit_toolbar_action(act);
            }
            LayoutEditEventOutcome::ToolbarReleased | LayoutEditEventOutcome::None => {
                if !matches!(event.kind, Kind::Grab) {
                    self.pressed = None;
                }
            }
        }
    }

    fn dispatch_normal_event(
        &mut self,
        event: super::interaction::Event,
        controller: Pose,
        effects: &mut Vec<Effect>,
    ) {
        match self.panel {
            0 => match ui_driver::route_menu_event(event, self.current_layout()) {
                MenuEventOutcome::Pressed(region) => self.pressed = Some(region),
                MenuEventOutcome::LongPress => effects.extend(self.place(Mode::World)),
                MenuEventOutcome::Command(command) => {
                    self.pressed = None;
                    match command {
                        Some(wrist_menu::Command::Control(action)) => {
                            effects.push(Effect::Control(action))
                        }
                        Some(wrist_menu::Command::Display(action)) => {
                            effects.push(Effect::PlayerDisplay(action))
                        }
                        Some(wrist_menu::Command::LayoutEdit) => {
                            self.menu_ui.page = wrist_menu::Page::Home;
                            self.layout_edit.enter(
                                &self.edit_config,
                                false,
                                Some(mock::head_pose()),
                            );
                            self.layout_edit.selected = Some(EditTarget::WristMenu);
                            self.last_action = "Layout edit mode enabled from wrist menu".into();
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
                MenuEventOutcome::Cleared => self.pressed = None,
            },
            1 => match event.kind {
                Kind::Down => self.pressed = Some(event.hit.region),
                Kind::Up => {
                    self.pressed = None;
                    let command = self
                        .current_layout()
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
                let mut bridge = self.bridge.lock().expect("vr bridge lock");
                let p = bridge.placement_mut();
                let panel_pose = Some(p.absolute_pose().unwrap_or_else(mock::wrist_pose));
                if let Some(request) =
                    ui_driver::route_dialogue_event(p, event, Some(controller), panel_pose)
                {
                    effects.push(Effect::Placement(request));
                }
            }
            4 | 5 | 9 => match event.kind {
                Kind::Grab if event.hit.region == READER_DRAG_REGION => {
                    if self.panel == 4 {
                        let panel = self.reader_pose.unwrap_or_else(mock::wrist_pose);
                        self.reader_drag = Some(SurfaceDrag::begin(controller, panel));
                        self.pressed = Some(READER_DRAG_REGION);
                        self.last_action = "Synthetic OCR card: dragging".into();
                    } else {
                        let panel = self.vision_pose.unwrap_or_else(mock::wrist_pose);
                        self.vision_drag = Some(SurfaceDrag::begin(controller, panel));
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
                            self.last_action = "Synthetic OCR card: anchored in world space".into();
                            self.layout_changed();
                        }
                    } else if let Some(drag) = self.vision_drag.take() {
                        self.vision_pose = Some(drag.pose);
                        self.vision.world_anchored = true;
                        self.last_action = "Synthetic vision card: anchored in world space".into();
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
                    let laser = ui_driver::reader_laser_event(event.kind, 1, event.hit.point);
                    if let Some(action) = self.pointer.event(laser, action) {
                        self.reader_action(action);
                    }
                }
                _ => self.pressed = None,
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
                            ui_driver::apply_scroll(
                                SurfaceId::PlayerAudio,
                                -0.85,
                                self.surface.as_ref().map(|s| &s.view),
                                &mut self.runtime,
                            );
                            self.last_action = "Player audio consent scrolled up".into();
                        }
                        3 => {
                            ui_driver::apply_scroll(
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

    fn edit_target_geometry(&self, target: EditTarget) -> (Option<Pose>, f32, f32) {
        let draft = self.layout_edit.draft.as_ref();
        match target {
            EditTarget::Headset => (
                self.layout_edit.headset_world_pose(mock::head_pose()),
                draft.map_or(self.edit_config.headset.width_m, |d| d.headset.width_m),
                1024.0 / 1360.0,
            ),
            EditTarget::Wrist => (
                self.layout_edit.wrist_world_pose(mock::wrist_pose()),
                draft.map_or(self.edit_config.wrist.width_m, |d| d.wrist.width_m),
                1.0,
            ),
            EditTarget::WristMenu => {
                let (mw, mh) = SurfaceId::Menu.size();
                (
                    self.layout_edit.wrist_menu_world_pose(mock::wrist_pose()),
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
        self.bridge
            .lock()
            .expect("vr bridge lock")
            .placement_mut()
            .set_mode(
                mode,
                (mode == Mode::World).then(|| placement::in_front(mock::head_pose())),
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
                    .enter(&self.edit_config, true, Some(mock::head_pose()));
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
                self.bridge
                    .lock()
                    .expect("vr bridge lock")
                    .placement_mut()
                    .resolve(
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
                    mock::apply_dashboard(&mut self.view, action);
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
            let _ = self.driver.set_locale(&view.locale);
            self.view = view;
            if self.panel == 1 {
                self.layout_changed();
            } else {
                self.dirty = true;
            }
        }
        let mut bridge = self.bridge.lock().expect("vr bridge lock");
        let placement = bridge.placement_mut();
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
                mock::apply_player_display(&mut self.players, action);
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
            let bridge = self.bridge.lock().expect("vr bridge lock");
            mock::sync_mock_dashboard_from_controls(
                &mut self.view,
                &self.controls,
                bridge.placement(),
            );
        }
        self.dashboard.update_view(&self.view);
        self.dashboard.ui.edit_active = self.layout_edit.is_active();
        self.dashboard.ui.edit_waiting_close =
            self.layout_edit.phase == EditPhase::WaitingForDashboardClose;
        self.dashboard.ui.edit_dirty = self.layout_edit.is_dirty();
        self.dashboard.ui.edit_saving = self.layout_edit.is_saving();
        self.dashboard.ui.edit_error = self.layout_edit.error_cloned();
        let mut bridge = self.bridge.lock().expect("vr bridge lock");
        let placement = bridge.placement_mut();
        if self.tracking {
            placement.update_head(mock::head_pose());
            placement.initialize_world(placement::in_front(mock::head_pose()));
        }
        self.dirty |= placement.revision() != self.placement_revision;
    }

    fn surface_view(&self) -> Option<SurfaceView> {
        if self.panel == 0 {
            return Some(
                if !self.layout_edit.is_active() && self.menu_ui.page != wrist_menu::Page::Home {
                    ui_driver::build_menu_panel_view(
                        self.controls.dark,
                        &self.players,
                        &self.menu_ui,
                    )
                } else {
                    ui_driver::build_menu_view(
                        &self.controls,
                        &self.players,
                        &self.menu_items,
                        self.menu_ui.page != wrist_menu::Page::Home,
                        self.hold_progress,
                        !self.live && self.menu_openxr_settings,
                        self.layout_edit
                            .surface_overlay(EditTarget::WristMenu, &self.view.labels),
                    )
                },
            );
        }
        let bridge = self.bridge.lock().expect("vr bridge lock");
        mock::build_fixture_panel_view(mock::FixtureViewContext {
            panel: self.panel,
            scene: self.scene,
            advance: self.advance,
            controls: &self.controls,
            view: &self.view,
            dashboard_ui: &self.dashboard.ui,
            placement: bridge.placement(),
            layout_edit: &self.layout_edit,
            edit_config: &self.edit_config,
            reader: &self.reader,
            reader_world_anchored: self.reader_world_anchored,
            reader_follow_view: self.reader_follow_view,
            vision: &self.vision,
            source: &self.source,
            translation: &self.translation,
            has_ruby_service: self.driver.engine().ruby.is_some(),
        })
    }

    fn render(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let placement_revision = self
            .bridge
            .lock()
            .expect("vr bridge lock")
            .placement()
            .revision();
        let mut view = self.surface_view().ok_or("Unknown preview panel")?;
        let same_generation = self.surface_generation == Some(self.generation);
        if same_generation
            && self.surface.as_ref().is_some_and(|state| {
                state.key == self.surface_key() && !state.view.same_layout(&view)
            })
        {
            self.layout_changed();
            view = self.surface_view().ok_or("Unknown preview panel")?;
        }
        let key = self.surface_key();
        let prev_surface = same_generation.then_some(self.surface.as_ref()).flatten();
        let scroll_key = ui_driver::resolve_scroll_key(prev_surface, key, &view);
        let state = SurfaceState {
            key,
            scroll_key,
            view,
            hovered: self.hover,
            pressed: self.pressed,
            pointer: self.cursor,
        };
        let surface_id = self.surface_id().ok_or("Unknown preview panel")?;
        let prev_layout = same_generation.then_some(self.layout.as_ref()).flatten();
        let (layout, draw) = self.driver.render_surface(
            surface_id,
            &state,
            &mut self.runtime,
            prev_layout,
            Instant::now(),
        )?;
        self.page_count = layout.page_count;
        self.layout = Some(layout);
        self.draw_list = Some(draw);
        self.surface = Some(state);
        self.surface_generation = Some(self.generation);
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
                        .render(&mut gpu.target, &self.driver.engine().text.atlas, draw)?;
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

pub fn mode() -> Option<bool> {
    match std::env::var("VRCS_VR_PREVIEW").as_deref() {
        Ok("mock") => Some(false),
        Ok("live") => Some(true),
        _ => None,
    }
}

pub fn setup(app: &tauri::AppHandle, live: bool) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("VRCS_VR_SURFACE_SMOKE").is_some() {
        let mut preview = Preview::new(false, Arc::new(Mutex::new(BridgeCoordinator::default())));
        let mut views = Vec::new();
        for panel in [0, 2, 3, 5, 8, 10, 12, 13] {
            if panel == 13 {
                preview
                    .layout_edit
                    .enter(&preview.edit_config, false, Some(mock::head_pose()));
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
            (
                SurfaceId::PlayerAudio,
                SurfaceView::PlayerAudio {
                    dark,
                    notice: super::player_audio_ui::Prompt {
                        request_id: 1,
                        title: "Player audio consent".into(),
                        intro: "Read the notice before continuing.".into(),
                        sections: vec![super::player_audio_ui::Section {
                            title: "Audio use".into(),
                            paragraphs: vec![
                                "Only explicitly selected audio is processed.".repeat(30),
                            ],
                        }],
                        remaining_seconds: 0,
                        reading_status: "Ready".into(),
                        confirm: "Confirm".into(),
                        cancel: "Cancel".into(),
                        previous: "Previous".into(),
                        next: "Next".into(),
                        scroll_hint: "Scroll to read".into(),
                    },
                },
            ),
            (
                SurfaceId::Dashboard,
                SurfaceView::Dashboard {
                    dark,
                    dashboard: Arc::new(preview.view.clone()),
                    ui: super::dashboard::DashboardUi::default(),
                },
            ),
            (SurfaceId::OcrSelection, SurfaceView::OcrSelection { dark }),
            (
                SurfaceId::OcrResult,
                SurfaceView::OcrResult {
                    dark,
                    scene: super::ocr_plane::OcrScene {
                        aspect: 1.6,
                        opacity: 0.94,
                        blocks: vec![
                            super::ocr_plane::OcrSceneBlock {
                                id: 0,
                                text: "Open settings · 打开设置".into(),
                                quad: [[0.12, 0.18], [0.54, 0.20], [0.52, 0.34], [0.11, 0.32]],
                                masks: vec![[
                                    [0.12, 0.18],
                                    [0.54, 0.20],
                                    [0.52, 0.34],
                                    [0.11, 0.32],
                                ]],
                            },
                            super::ocr_plane::OcrSceneBlock {
                                id: 1,
                                text: "A longer translation can expand beside the original label without covering nearby text.".into(),
                                quad: [[0.58, 0.58], [0.71, 0.58], [0.71, 0.63], [0.58, 0.63]],
                                masks: vec![[
                                    [0.58, 0.58],
                                    [0.71, 0.58],
                                    [0.71, 0.63],
                                    [0.58, 0.63],
                                ]],
                            },
                        ],
                        excluded: vec![[[0.78, 0.52], [0.90, 0.52], [0.90, 0.74], [0.78, 0.74]]],
                    }
                    .into(),
                },
            ),
        ]);
        super::surface::smoke(app.clone(), views);
        return Ok(());
    }
    app.add_capability(include_str!("../../../vr-preview.capability.json"))?;
    let manager = app.state::<super::Manager>();
    let bridge = if live {
        manager.bridge.clone()
    } else {
        Arc::new(Mutex::new(BridgeCoordinator::default()))
    };
    app.manage(PreviewState(Mutex::new(Preview::new(live, bridge))));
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
            let bridge = manager.bridge.lock().map_err(|e| e.to_string())?;
            (
                bridge.snapshot(),
                bridge.player_display().clone(),
                bridge.player_display_revision(),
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
                &manager.bridge,
                ControlSource::DevPreview,
                expected_players,
                action,
            ),
            Effect::Control(action) => super::control_dispatch::dispatch_control(
                window.app_handle(),
                &manager.bridge,
                ControlSource::DevPreview,
                action,
            ),
            Effect::Dashboard(action) => window
                .emit_to("main", "vr-dashboard-action", action)
                .map_err(|e| e.to_string())?,
            Effect::Placement(request) => {
                let epoch = {
                    let bridge = manager.bridge.lock().map_err(|e| e.to_string())?;
                    bridge.active_owner_epoch()
                };
                super::ui_runtime::dispatch_placement(
                    window.app_handle(),
                    epoch,
                    &manager.bridge,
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
