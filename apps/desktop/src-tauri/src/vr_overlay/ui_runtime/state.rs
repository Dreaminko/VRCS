use std::sync::{Arc, Mutex};
use std::time::Instant;
use vrcs_core::VrOverlayConfig;

use super::super::backend::OverlayKind;
use super::super::control_protocol::ControlSnapshot;
use super::super::interaction::{Key, Router};
use super::super::layout_edit::LayoutEditSession;
use super::super::placement::{Mode, Placement};
use super::super::player_display;
use super::super::pose::{DeviceId, PointerId, SpaceId};
use super::super::surface::SurfaceRenderer;
use super::super::surface_protocol::{EditSurfaceOverlay, SurfaceId, SurfaceView};
use super::super::visibility::Fade;
use super::super::wrist_menu;

#[derive(Clone, Copy)]
pub(super) struct Pointer {
    pub(super) device: u32,
    pub(super) key: Key,
    pub(super) point: [f32; 2],
    pub(super) position: [f32; 3],
    pub(super) distance: f32,
    pub(super) scroll_y: f32,
    pub(super) origin: SpaceId,
    pub(super) panel: [[f32; 4]; 3],
    pub(super) panel_width: f32,
}

#[derive(Clone)]
pub(in crate::vr_overlay) struct UiTick {
    pub reader_revision: u64,
    pub content_owns_input: bool,
    pub business: bool,
    pub dialogue_sample: bool,
    pub dialogue_content_active: bool,
    pub dialogue_retention: DialogueRetentionKey,
    pub menu_edit_overlay: Option<EditSurfaceOverlay>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vr_overlay) struct DialogueRetentionKey {
    pub content: u64,
    pub policy: u64,
}

#[derive(Clone, serde::Serialize)]
pub struct PlacementRequest {
    pub owner_epoch: u32,
    pub id: u64,
    pub mode: Mode,
    pub follow_view: bool,
}

#[derive(Default)]
pub(super) struct ContextChanges {
    pub(super) owner: bool,
    pub(super) menu: bool,
    pub(super) dialogue: bool,
}

#[derive(Default)]
pub(super) struct UiContext {
    initialized: bool,
    menu_hand: String,
    wrist_hand: String,
    dominant_hand: String,
    owner_epoch: u32,
    owner_active: bool,
    wrist_enabled: bool,
    menu_enabled: bool,
}

impl UiContext {
    pub(super) fn diff(
        &self,
        config: &VrOverlayConfig,
        owner_epoch: u32,
        owner_active: bool,
    ) -> ContextChanges {
        if !self.initialized {
            return ContextChanges {
                owner: true,
                menu: true,
                dialogue: true,
            };
        }
        let owner = self.owner_epoch != owner_epoch || self.owner_active != owner_active;
        let menu = owner
            || self.menu_hand != config.wrist_menu.hand
            || self.menu_enabled != config.wrist_menu.enabled;
        let dialogue = owner
            || self.wrist_hand != config.wrist.hand
            || self.dominant_hand != config.wrist.dominant_hand
            || self.wrist_enabled != (config.enabled && config.wrist.enabled);
        ContextChanges {
            owner,
            menu,
            dialogue,
        }
    }

    pub(super) fn update(
        &mut self,
        config: &VrOverlayConfig,
        owner_epoch: u32,
        owner_active: bool,
    ) {
        self.initialized = true;
        self.menu_hand.clear();
        self.menu_hand.push_str(&config.wrist_menu.hand);
        self.wrist_hand.clear();
        self.wrist_hand.push_str(&config.wrist.hand);
        self.dominant_hand.clear();
        self.dominant_hand.push_str(&config.wrist.dominant_hand);
        self.owner_epoch = owner_epoch;
        self.owner_active = owner_active;
        self.wrist_enabled = config.enabled && config.wrist.enabled;
        self.menu_enabled = config.wrist_menu.enabled;
    }
}

pub struct MenuState {
    pub(super) lift: wrist_menu::Visibility,
    pub(super) fade: Fade,
    pub(super) frame: Option<SurfaceView>,
    pub(super) panel_frame: Option<SurfaceView>,
    pub(super) ui: wrist_menu::Ui,
    pub visible: bool,
    pub(super) generation: u64,
    pub(super) pressed: Option<u8>,
    pub(super) panel_pressed: Option<u8>,
    pub(super) error: Option<String>,
    pub(super) surface: SurfaceRenderer,
    pub(super) panel_surface: SurfaceRenderer,
}

impl Default for MenuState {
    fn default() -> Self {
        Self {
            lift: Default::default(),
            fade: Default::default(),
            frame: None,
            panel_frame: None,
            ui: Default::default(),
            visible: false,
            generation: 1,
            pressed: None,
            panel_pressed: None,
            error: None,
            surface: SurfaceRenderer::new(SurfaceId::Menu),
            panel_surface: SurfaceRenderer::new(SurfaceId::MenuPanel),
        }
    }
}

pub struct DialogueState {
    pub(super) lift: wrist_menu::Visibility,
    pub fade: Fade,
    pub active: bool,
    pub available: bool,
    pub occluded: bool,
    pub retention: Option<DialogueRetentionKey>,
    pub pending: Option<DialogueRetentionKey>,
    pub hover: Option<u8>,
    pub visible: bool,
    pub revision: Option<u64>,
    pub(super) generation: u64,
    pub surface: SurfaceRenderer,
}

impl Default for DialogueState {
    fn default() -> Self {
        Self {
            lift: Default::default(),
            fade: Default::default(),
            active: false,
            available: false,
            occluded: false,
            retention: None,
            pending: None,
            hover: None,
            visible: false,
            revision: None,
            generation: 1,
            surface: SurfaceRenderer::new(SurfaceId::Dialogue),
        }
    }
}

pub struct PointerState {
    pub(super) router: Router,
    pub(super) last_input: Instant,
    pub(super) targets: Vec<(OverlayKind, Key, Option<u32>)>,
    pub(super) devices: Vec<(DeviceId, PointerId)>,
    pub(super) active: Option<Pointer>,
    pub(super) cursor_error: Option<String>,
    pub(super) origin: Option<SpaceId>,
    pub(super) current_origin: Option<SpaceId>,
}

impl Default for PointerState {
    fn default() -> Self {
        Self {
            router: Router::default(),
            last_input: Instant::now(),
            targets: Vec::new(),
            devices: Vec::new(),
            active: None,
            cursor_error: None,
            origin: None,
            current_origin: None,
        }
    }
}

pub struct LayoutEditState {
    pub placement: Arc<Mutex<Placement>>,
    pub layout_edit: Arc<Mutex<LayoutEditSession>>,
    pub headset_hover: Option<u8>,
    pub headset_pressed: Option<u8>,
    pub toolbar_hover: Option<u8>,
    pub toolbar_pressed: Option<u8>,
}

impl LayoutEditState {
    pub(super) fn new(
        placement: Arc<Mutex<Placement>>,
        layout_edit: Arc<Mutex<LayoutEditSession>>,
    ) -> Self {
        Self {
            placement,
            layout_edit,
            headset_hover: None,
            headset_pressed: None,
            toolbar_hover: None,
            toolbar_pressed: None,
        }
    }
}

pub type UiSnapshot = Arc<(ControlSnapshot, player_display::View, u32, bool)>;

pub struct SnapshotState {
    pub generation: u64,
    pub(super) context: UiContext,
    pub(super) snapshot_version: Option<u64>,
    pub(super) snapshot: UiSnapshot,
}

impl Default for SnapshotState {
    fn default() -> Self {
        Self {
            generation: 1,
            context: Default::default(),
            snapshot_version: None,
            snapshot: Default::default(),
        }
    }
}
