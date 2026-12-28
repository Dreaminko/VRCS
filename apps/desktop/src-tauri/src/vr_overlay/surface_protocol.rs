//! Platform-neutral surface identity, layout and bridge validation.
//! Only OCR-specific view payloads remain gated with their platform implementation.
use super::dashboard::DashboardCommand;
#[cfg(windows)]
use super::ocr_wrist::{Action, Button};
#[cfg(any(windows, linux_vr, test))]
use super::{
    control_protocol::ControlSnapshot,
    dashboard::{DashboardUi, DashboardViewModel},
    placement::Mode,
    presentation::WristMessage,
};
#[cfg(windows)]
use super::{
    ocr_plane::OcrScene, ocr_progress::ProgressView, ocr_wrist::View, wrist_labels::WristLabels,
};
use serde::{Deserialize, Serialize};
#[cfg(any(windows, linux_vr, test))]
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceId {
    Menu,
    Dialogue,
    Reader,
    Headset,
    OcrProgress,
    Dashboard,
    DashboardThumbnail,
    OcrSelection,
    OcrResult,
    PlayerAudio,
    EditToolbar,
    MenuPanel,
}

impl SurfaceId {
    #[cfg(any(windows, linux_vr))]
    pub(crate) fn index(self) -> usize {
        self as usize
    }
    #[cfg_attr(
        not(any(test, all(windows, debug_assertions, feature = "vr-preview"))),
        allow(dead_code)
    )]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Dialogue => "dialogue",
            Self::Reader => "reader",
            Self::Headset => "headset",
            Self::OcrProgress => "ocr_progress",
            Self::Dashboard => "dashboard",
            Self::DashboardThumbnail => "dashboard_thumbnail",
            Self::OcrSelection => "ocr_selection",
            Self::OcrResult => "ocr_result",
            Self::PlayerAudio => "player_audio",
            Self::EditToolbar => "edit_toolbar",
            Self::MenuPanel => "menu_panel",
        }
    }
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Menu => (1920, 384),
            Self::MenuPanel => (1280, 1024),
            Self::Dialogue => (768, 768),
            Self::Reader => (1024, 1024),
            Self::PlayerAudio => (1024, 1024),
            // A centered card can grow to four languages with four lines each.
            Self::Headset => (1024, 1360),
            Self::OcrProgress => (768, 224),
            Self::Dashboard => (1440, 900),
            Self::DashboardThumbnail | Self::OcrSelection => (256, 256),
            Self::OcrResult => (2048, 2048),
            Self::EditToolbar => (960, 272),
        }
    }
    #[cfg(any(debug_assertions, test))]
    pub(crate) fn region_count(self) -> usize {
        match self {
            Self::Menu => 80,
            Self::MenuPanel => 64,
            Self::Dialogue => 4,
            Self::Reader => 12,
            Self::PlayerAudio => 4,
            Self::Dashboard => 192,
            Self::Headset => 2,
            Self::EditToolbar => 16,
            Self::OcrProgress | Self::DashboardThumbnail | Self::OcrSelection | Self::OcrResult => {
                0
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceKey {
    pub generation: u32,
    pub revision: u32,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EditSurfaceOverlay {
    pub title: String,
    pub scale_label: String,
    pub selected: bool,
    pub active_grab: bool,
    pub active_resize: bool,
    pub shared_hint: Option<String>,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EditToolbarView {
    pub title: String,
    pub target_label: String,
    pub status_label: String,
    pub auto_level: bool,
    pub face_head: bool,
    pub show_headset: bool,
    pub show_wrist: bool,
    pub show_wrist_menu: bool,
    pub dirty: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub label_auto_level: String,
    pub label_face_head: String,
    pub label_headset: String,
    pub label_wrist: String,
    pub label_wrist_menu: String,
    pub label_reset_selected: String,
    pub label_reset_all: String,
    pub label_cancel: String,
    pub label_save: String,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SurfaceView {
    PlayerAudio {
        dark: bool,
        notice: super::player_audio_ui::Prompt,
    },
    Menu {
        controls: ControlSnapshot,
        players_open: bool,
        players_title: String,
        items: Vec<vrcs_core::WristMenuItemId>,
        hold_progress: Option<f32>,
        edit_mode: Option<EditSurfaceOverlay>,
    },
    MenuPanel {
        dark: bool,
        players: super::player_display::View,
        ui: super::wrist_menu::Ui,
    },
    Dialogue {
        visibility: super::dashboard::CaptionVisibility,
        max_visible_players: Option<usize>,
        max_entries: usize,
        controls: ControlSnapshot,
        messages: Vec<WristMessage>,
        notice: Option<String>,
        notice_error: bool,
        labels: super::caption_status::CaptionLabels,
        mode: Mode,
        follow_view: bool,
        busy: bool,
        error: Option<String>,
        font_size: u32,
        opacity: f32,
        edit_mode: Option<EditSurfaceOverlay>,
    },
    #[cfg(windows)]
    Reader {
        dark: bool,
        labels: WristLabels,
        reader: View,
        font_size: u32,
        opacity: f32,
    },
    Headset {
        visibility: super::dashboard::CaptionVisibility,
        max_visible_players: Option<usize>,
        dark: bool,
        messages: Vec<WristMessage>,
        notice: Option<String>,
        notice_error: bool,
        labels: super::caption_status::CaptionLabels,
        lines_per_language: u32,
        font_size: u32,
        opacity: f32,
        edit_mode: Option<EditSurfaceOverlay>,
    },
    #[cfg(windows)]
    VisionDraft {
        dark: bool,
        text: String,
        placeholder: String,
        font_size: u32,
        opacity: f32,
    },
    #[cfg(windows)]
    OcrProgress {
        dark: bool,
        progress: Option<ProgressView>,
    },
    Dashboard {
        dark: bool,
        dashboard: Arc<DashboardViewModel>,
        ui: DashboardUi,
    },
    EditToolbar {
        dark: bool,
        toolbar: EditToolbarView,
    },
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    DashboardThumbnail { dark: bool },
    #[cfg(windows)]
    OcrSelection { dark: bool },
    #[cfg(windows)]
    #[cfg_attr(
        not(any(test, all(windows, debug_assertions, feature = "vr-preview"))),
        allow(dead_code)
    )]
    OcrResult { dark: bool, scene: Arc<OcrScene> },
}

#[cfg(any(windows, linux_vr, test))]
impl SurfaceView {
    pub(crate) fn same_scroll_view(&self, other: &Self) -> bool {
        match (self, other) {
            #[cfg(windows)]
            (Self::Reader { .. }, Self::Reader { .. }) => {
                reader_identity(self) == reader_identity(other)
            }
            (
                Self::Dialogue {
                    controls: a,
                    mode: am,
                    visibility: av,
                    max_entries: ae,
                    max_visible_players: ap,
                    ..
                },
                Self::Dialogue {
                    controls: b,
                    mode: bm,
                    visibility: bv,
                    max_entries: be,
                    max_visible_players: bp,
                    ..
                },
            ) => a.owner_epoch == b.owner_epoch && am == bm && av == bv && ae == be && ap == bp,
            (
                Self::Dashboard {
                    dashboard: a,
                    ui: au,
                    ..
                },
                Self::Dashboard {
                    dashboard: b,
                    ui: bu,
                    ..
                },
            ) => {
                au == bu
                    && a.player_audio_notice.is_some()
                    && a.player_audio_notice.as_ref().map(|n| n.request_id)
                        == b.player_audio_notice.as_ref().map(|n| n.request_id)
            }
            _ => false,
        }
    }

    pub(super) fn same_layout(&self, other: &Self) -> bool {
        match (self, other) {
            #[cfg(windows)]
            (Self::OcrResult { dark: a, scene: av }, Self::OcrResult { dark: b, scene: bv }) => {
                a == b && (Arc::ptr_eq(av, bv) || av == bv)
            }
            (
                Self::Dashboard {
                    dark: a,
                    dashboard: av,
                    ui: au,
                },
                Self::Dashboard {
                    dark: b,
                    dashboard: bv,
                    ui: bu,
                },
            ) => a == b && au == bu && (Arc::ptr_eq(av, bv) || av == bv),
            (
                Self::Menu {
                    controls: a,
                    players_open: ao,
                    players_title: at,
                    items: ai,
                    edit_mode: ae,
                    ..
                },
                Self::Menu {
                    controls: b,
                    players_open: bo,
                    players_title: bt,
                    items: bi,
                    edit_mode: be,
                    ..
                },
            ) => a == b && ao == bo && at == bt && ai == bi && ae == be,
            _ => self == other,
        }
    }
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Clone, Serialize)]
pub struct SurfaceState {
    pub key: SurfaceKey,
    pub scroll_key: SurfaceKey,
    pub view: SurfaceView,
    pub hovered: Option<u8>,
    pub pressed: Option<u8>,
    pub pointer: Option<[f32; 2]>,
}

#[cfg(windows)]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct ReaderIdentity(
    super::ocr_wrist::ViewMode,
    usize,
    String,
    String,
    bool,
    usize,
);

#[cfg(not(windows))]
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct ReaderIdentity;

#[cfg(windows)]
pub(crate) fn reader_identity(view: &SurfaceView) -> Option<ReaderIdentity> {
    if let SurfaceView::Reader { reader, .. } = view {
        Some(ReaderIdentity(
            reader.mode,
            reader.block_index,
            reader.source.clone(),
            reader.translation_label.clone(),
            reader.source_only,
            reader.page,
        ))
    } else {
        None
    }
}

#[cfg(not(windows))]
pub(crate) fn reader_identity(_view: &SurfaceView) -> Option<ReaderIdentity> {
    None
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(Deserialize, Serialize))]
pub struct Region {
    pub id: u8,
    pub bounds: [f32; 4],
    #[cfg_attr(test, serde(default))]
    pub circle: bool,
    #[cfg_attr(test, serde(default, skip_serializing_if = "Option::is_none"))]
    pub dashboard: Option<DashboardCommand>,
    #[cfg_attr(test, serde(default, skip_serializing_if = "Option::is_none"))]
    pub menu: Option<super::wrist_menu::Command>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(Deserialize, Serialize))]
pub struct Panel {
    pub bounds: [f32; 4],
    pub radius: [f32; 2],
}

impl Panel {
    fn contains(&self, [x, y]: [f32; 2]) -> bool {
        let [l, t, r, b] = self.bounds;
        if !(l..r).contains(&x) || !(t..b).contains(&y) {
            return false;
        }
        let rx = self.radius[0].min((r - l) / 2.);
        let ry = self.radius[1].min((b - t) / 2.);
        if rx == 0. || ry == 0. {
            return true;
        }
        let x = x - l;
        let y = y - t;
        ((x - x.clamp(rx, r - l - rx)) / rx).powi(2) + ((y - y.clamp(ry, b - t - ry)) / ry).powi(2)
            <= 1.
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Deserialize, Serialize))]
pub struct SurfaceLayout {
    pub key: SurfaceKey,
    pub regions: Vec<Region>,
    #[cfg_attr(test, serde(default, skip_serializing_if = "Option::is_none"))]
    pub menu_bounds: Option<[f32; 4]>,
    #[cfg_attr(test, serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub panels: Vec<Panel>,
    #[cfg_attr(
        not(any(windows, debug_assertions, test, feature = "vr-preview")),
        allow(dead_code)
    )]
    pub page_count: usize,
    #[cfg_attr(not(any(windows, debug_assertions, test)), allow(dead_code))]
    #[cfg_attr(test, serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub unplaced: Vec<usize>,
    #[cfg_attr(not(any(debug_assertions, test)), allow(dead_code))]
    #[cfg_attr(test, serde(default, skip_serializing_if = "Option::is_none"))]
    pub capture_bounds: Option<[u32; 4]>,
}

impl SurfaceLayout {
    #[cfg(any(debug_assertions, test))]
    pub fn validate(&self, surface: SurfaceId) -> Result<(), String> {
        if let Some([l, t, r, b]) = self.capture_bounds {
            let (width, height) = surface.size();
            if surface != SurfaceId::OcrResult || l >= r || t >= b || r > width || b > height {
                return Err("Invalid OCR capture bounds".into());
            }
        }
        if self.regions.len() > surface.region_count()
            || !(1..=10000).contains(&self.page_count)
            || surface.region_count() == 0 && self.page_count != 1
        {
            return Err("Invalid surface layout size".into());
        }
        if let Some([l, t, r, b]) = self.menu_bounds {
            let (width, height) = SurfaceId::Menu.size();
            if surface != SurfaceId::Menu
                || ![l, t, r, b]
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                || l >= r
                || t >= b
                || (r - l) * (width as f32) < (b - t) * height as f32
            {
                return Err("Invalid menu background bounds".into());
            }
        }
        let panel_limit = match surface {
            SurfaceId::Dialogue => 2,
            SurfaceId::MenuPanel
            | SurfaceId::Reader
            | SurfaceId::PlayerAudio
            | SurfaceId::Headset
            | SurfaceId::EditToolbar => 1,
            _ => 0,
        };
        if self.panels.len() > panel_limit {
            return Err("Invalid surface panel count".into());
        }
        for panel in &self.panels {
            let [l, t, r, b] = panel.bounds;
            let [rx, ry] = panel.radius;
            if ![l, t, r, b]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                || l >= r
                || t >= b
                || !rx.is_finite()
                || !ry.is_finite()
                || rx < 0.
                || ry < 0.
                || rx > (r - l) / 2. + f32::EPSILON
                || ry > (b - t) / 2. + f32::EPSILON
            {
                return Err("Invalid surface panel contour".into());
            }
        }
        if self.unplaced.len() > 256
            || surface != SurfaceId::OcrResult && !self.unplaced.is_empty()
            || self
                .unplaced
                .iter()
                .enumerate()
                .any(|(i, id)| self.unplaced[..i].contains(id))
        {
            return Err("Invalid OCR overflow layout".into());
        }
        for (i, region) in self.regions.iter().enumerate() {
            let [l, t, r, b] = region.bounds;
            if usize::from(region.id) >= surface.region_count()
                || ![l, t, r, b]
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                || l >= r
                || t >= b
                || (surface == SurfaceId::Dashboard) != region.dashboard.is_some()
                || matches!(surface, SurfaceId::Menu | SurfaceId::MenuPanel)
                    != region.menu.is_some()
            {
                return Err("Invalid surface hit region".into());
            }
            if let Some(command) = &region.menu {
                use super::wrist_menu::Command;
                let valid = match command {
                    Command::Control(action) if action.automation_id().is_some() => {
                        (64..80).contains(&region.id)
                    }
                    Command::Control(action) => region.id == action.region_id(),
                    Command::Slider(slider) => slider.valid() && region.id >= 4,
                    _ => region.id >= 4,
                };
                if !valid {
                    return Err("Invalid menu command region".into());
                }
            }
            if region.circle
                && ((r - l) * surface.size().0 as f32 - (b - t) * surface.size().1 as f32).abs()
                    > 2.0
            {
                return Err("Invalid circular hit region".into());
            }
            if self.regions[..i].iter().any(|other| {
                let [ol, ot, or, ob] = other.bounds;
                other.id == region.id || l < or && r > ol && t < ob && b > ot
            }) {
                return Err("Duplicate or overlapping surface hit region".into());
            }
        }
        Ok(())
    }

    pub fn menu_contains(&self, [x, y]: [f32; 2]) -> bool {
        // The capsule background determines cursor visibility; buttons determine clicks.
        self.menu_bounds.is_some_and(|[l, t, r, b]| {
            if !(l..r).contains(&x) || !(t..b).contains(&y) {
                return false;
            }
            let (width, height) = SurfaceId::Menu.size();
            let radius = (b - t) * height as f32 / 2.;
            let span = (r - l) * width as f32;
            let x = (x - l) * width as f32;
            let y = (y - t) * height as f32 - radius;
            (x - x.clamp(radius, span - radius)).powi(2) + y.powi(2) <= radius.powi(2)
        })
    }

    pub fn pointer_contains(&self, point: [f32; 2]) -> bool {
        self.menu_contains(point)
            || self.panels.iter().any(|panel| panel.contains(point))
            || self.hit(point).is_some()
    }

    pub fn hit(&self, [x, y]: [f32; 2]) -> Option<u8> {
        self.regions
            .iter()
            .find(|region| {
                let [l, t, r, b] = region.bounds;
                x >= l
                    && x < r
                    && y >= t
                    && y < b
                    && (!region.circle
                        || ((x - (l + r) / 2.) / ((r - l) / 2.)).powi(2)
                            + ((y - (t + b) / 2.) / ((b - t) / 2.)).powi(2)
                            <= 1.)
            })
            .map(|region| region.id)
    }

    pub fn menu_command(&self, id: u8) -> Option<super::wrist_menu::Command> {
        self.regions
            .iter()
            .find(|region| region.id == id)?
            .menu
            .clone()
    }

    pub fn menu_action(&self, id: u8, point: [f32; 2]) -> Option<super::wrist_menu::Command> {
        let region = self.regions.iter().find(|region| region.id == id)?;
        match region.menu.as_ref()? {
            super::wrist_menu::Command::Slider(slider) => {
                let [left, _, right, _] = region.bounds;
                let width = right - left;
                if width <= 0.0 {
                    return None;
                }
                slider.command((point[0] - left) / width)
            }
            command => Some(command.clone()),
        }
    }

    #[cfg(windows)]
    pub fn reader_buttons(&self) -> Vec<Button> {
        self.regions
            .iter()
            .filter_map(|region| {
                Some(Button {
                    action: reader_action(region.id)?,
                    bounds: region.bounds.map(|v| v * SurfaceId::Reader.size().0 as f32),
                })
            })
            .collect()
    }
}

#[cfg(windows)]
pub const READER_DRAG_REGION: u8 = 8;

#[cfg(windows)]
pub fn reader_action(id: u8) -> Option<Action> {
    Some(match id {
        0 => Action::PreviousBlock,
        1 => Action::NextBlock,
        2 => Action::PreviousPage,
        3 => Action::NextPage,
        4 => Action::NextLanguage,
        6 => Action::TogglePin,
        7 => Action::Close,
        8 => Action::DragHandle,
        9 => Action::AnchorWrist,
        10 => Action::ToggleFollowView,
        _ => return None,
    })
}

#[cfg(windows)]
pub fn reader_hover(action: Option<Action>) -> Option<u8> {
    (0..=10).find(|&id| reader_action(id) == action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(key: SurfaceKey) -> SurfaceLayout {
        SurfaceLayout {
            key,
            regions: vec![Region {
                id: 0,
                bounds: [0., 0., 256. / 1920., 256. / 384.],
                circle: true,
                dashboard: None,
                menu: Some(crate::vr_overlay::wrist_menu::Command::Control(
                    crate::vr_overlay::control_protocol::ControlAction::SetWristEnabled(true),
                )),
            }],
            menu_bounds: None,
            panels: vec![],
            page_count: 1,
            unplaced: vec![],
            capture_bounds: None,
        }
    }

    #[test]
    fn expanded_menu_keeps_capsule_and_panel_hits_separate() {
        assert_eq!(SurfaceId::Menu.size(), (1920, 384));
        assert_eq!(SurfaceId::MenuPanel.size(), (1280, 1024));
        let capsule: SurfaceLayout = serde_json::from_value(serde_json::json!({
            "key": {"generation": 1, "revision": 1},
            "regions": [
                {"id": 4, "bounds": [0.6, 176. / 384., 0.6 + 160. / 1920., 336. / 384.], "circle": true, "menu": {"page": "players"}}
            ],
            "menu_bounds": [16. / 1920., 136. / 384., 1904. / 1920., 376. / 384.],
            "page_count": 1
        })).unwrap();
        capsule.validate(SurfaceId::Menu).unwrap();
        assert!(capsule.pointer_contains([0.5, 256. / 384.]));
        assert!(!capsule.pointer_contains([0.5, 100. / 384.]));
        assert!(capsule.validate(SurfaceId::Dialogue).is_err());

        let panel: SurfaceLayout = serde_json::from_value(serde_json::json!({
            "key": {"generation": 1, "revision": 1},
            "regions": [
                {"id": 17, "bounds": [0.1, 0.3, 0.4, 0.4], "menu": {"display": {"show_all_tracks": null}}}
            ],
            "panels": [{"bounds": [16. / 1280., 16. / 1024., 1264. / 1280., 1008. / 1024.], "radius": [32. / 1280., 32. / 1024.]}],
            "page_count": 1
        })).unwrap();
        panel.validate(SurfaceId::MenuPanel).unwrap();
        assert!(panel.pointer_contains([0.5, 0.5]));
        assert_eq!(panel.hit([0.2, 0.35]), Some(17));
        assert!(panel.validate(SurfaceId::Menu).is_err());
    }

    #[test]
    fn photo_gesture_region_keeps_the_personnel_navigation_region() {
        use crate::vr_overlay::{control_protocol::ControlAction, wrist_menu};
        let mut layout = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        let gesture = wrist_menu::Command::Control(ControlAction::SetOcrGestureEnabled(false));
        layout.regions[0].id = 4;
        layout.regions[0].menu = Some(wrist_menu::Command::Page(wrist_menu::Page::Players));
        layout.regions.push(Region {
            id: 30,
            bounds: [0.3, 0., 0.3 + 256. / 1920., 256. / 384.],
            circle: true,
            dashboard: None,
            menu: Some(gesture.clone()),
        });
        assert!(layout.validate(SurfaceId::Menu).is_ok());
        assert_eq!(layout.hit([0.3 + 128. / 1920., 128. / 384.]), Some(30));
        assert_eq!(layout.menu_command(30), Some(gesture.clone()));
        assert_eq!(
            layout.menu_command(4),
            Some(wrist_menu::Command::Page(wrist_menu::Page::Players))
        );
        layout.regions[0].menu = Some(gesture);
        assert!(layout.validate(SurfaceId::Menu).is_err());
    }

    #[test]
    fn slider_regions_resolve_release_positions_to_quantized_values() {
        use crate::vr_overlay::{
            player_display::Action,
            wrist_menu::{Command, Slider, SliderAction},
        };
        let mut layout = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        layout.regions[0] = Region {
            id: 32,
            bounds: [0.1, 0.4, 0.9, 0.5],
            circle: false,
            dashboard: None,
            menu: Some(Command::Slider(Slider {
                action: SliderAction::ProximityRadius,
                min: 0.0,
                max: 10.0,
                step: 0.1,
            })),
        };
        assert!(layout.validate(SurfaceId::Menu).is_ok());
        assert_eq!(
            layout.menu_action(32, [0.1, 0.45]),
            Some(Command::Display(Action::SetProximityRadius(0.0)))
        );
        assert_eq!(
            layout.menu_action(32, [0.5, 0.45]),
            Some(Command::Display(Action::SetProximityRadius(5.0)))
        );
        assert_eq!(
            layout.menu_action(32, [0.9, 0.45]),
            Some(Command::Display(Action::SetProximityRadius(10.0)))
        );
    }

    #[test]
    fn network_capture_capsule_region_does_not_collide_with_rules_slider() {
        use crate::vr_overlay::{
            control_protocol::ControlAction,
            wrist_menu::{Command, Slider, SliderAction},
        };
        let mut menu_layout = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        let network = ControlAction::SetNetworkCaptureRunning(true);
        menu_layout.regions[0] = Region {
            id: network.region_id(),
            bounds: [0.6, 176. / 384., 0.6 + 160. / 1920., 336. / 384.],
            circle: true,
            dashboard: None,
            menu: Some(Command::Control(network.clone())),
        };
        menu_layout.validate(SurfaceId::Menu).unwrap();

        let mut panel_layout = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        panel_layout.regions[0] = Region {
            id: 32,
            bounds: [0.1, 0.4, 0.9, 0.5],
            circle: false,
            dashboard: None,
            menu: Some(Command::Slider(Slider {
                action: SliderAction::ProximityRadius,
                min: 0.0,
                max: 10.0,
                step: 0.1,
            })),
        };
        panel_layout.validate(SurfaceId::MenuPanel).unwrap();
        assert_ne!(network.region_id(), 32);
    }

    #[test]
    fn malformed_and_overlapping_regions_are_rejected() {
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        let mut value = layout(key);
        assert!(value.validate(SurfaceId::Menu).is_ok());
        value.regions.push(value.regions[0].clone());
        assert!(value.validate(SurfaceId::Menu).is_err());
        value.regions.pop();
        value.regions[0].bounds[0] = f32::NAN;
        assert!(value.validate(SurfaceId::Menu).is_err());
    }

    #[test]
    fn dialogue_toolbar_accepts_the_follow_button_with_the_existing_controls() {
        let mut value = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        value.regions = [
            (0, 0.05, 0.55),
            (1, 0.6, 0.7),
            (3, 0.72, 0.82),
            (2, 0.84, 0.94),
        ]
        .into_iter()
        .map(|(id, left, right)| Region {
            id,
            bounds: [left, 0.02, right, 0.12],
            circle: id != 0,
            dashboard: None,
            menu: None,
        })
        .collect();
        assert!(value.validate(SurfaceId::Dialogue).is_ok());
        assert_eq!(value.hit([0.77, 0.07]), Some(3));
    }

    #[test]
    fn menu_background_bounds_require_a_valid_capsule() {
        let mut value = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        value.regions.clear();
        value.menu_bounds = Some([0.015625, 0.03125, 0.984375, 0.96875]);
        assert!(value.validate(SurfaceId::Menu).is_ok());
        assert!(value.validate(SurfaceId::Dialogue).is_err());
        for bounds in [
            [-0.1, 0., 1., 1.],
            [f32::NAN, 0., 1., 1.],
            [0.9, 0., 0.1, 1.],
            [0., 0.5, 1., 0.5],
            [0.45, 0., 0.55, 1.],
        ] {
            value.menu_bounds = Some(bounds);
            assert!(value.validate(SurfaceId::Menu).is_err());
        }
    }

    #[test]
    fn passive_surfaces_cannot_publish_input_regions_or_pages() {
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        for name in [
            "ocr_progress",
            "dashboard_thumbnail",
            "ocr_selection",
            "ocr_result",
        ] {
            let surface: SurfaceId = serde_json::from_value(serde_json::json!(name)).unwrap();
            let mut value = SurfaceLayout {
                key,
                regions: vec![],
                menu_bounds: None,
                panels: vec![],
                page_count: 1,
                unplaced: vec![],
                capture_bounds: None,
            };
            assert!(value.validate(surface).is_ok());
            assert_eq!(value.hit([0.5, 0.5]), None);
            value.page_count = 2;
            assert!(value.validate(surface).is_err());
            value.page_count = 1;
            value.regions = layout(key).regions;
            assert!(value.validate(surface).is_err());
        }
    }

    #[test]
    fn dashboard_regions_keep_their_dom_ids_and_require_dashboard_commands() {
        let mut value = layout(SurfaceKey {
            generation: 1,
            revision: 1,
        });
        value.regions[0].id = 42;
        value.regions[0].circle = false;
        value.regions[0].menu = None;
        assert!(value.validate(SurfaceId::Dashboard).is_err());
        value.regions[0].dashboard = Some(DashboardCommand::Page(
            crate::vr_overlay::dashboard::DashboardPage::Language,
        ));
        assert!(value.validate(SurfaceId::Dashboard).is_ok());
        assert_eq!(value.hit([0.1, 0.1]), Some(42));
        assert!(value.validate(SurfaceId::Menu).is_err());
    }

    #[cfg(any(windows, linux_vr))]
    #[test]
    fn menu_same_layout_detects_photo_gesture_visibility_changes() {
        let mut shown = ControlSnapshot::default();
        shown.items[4].hidden = false;
        let mut hidden = shown.clone();
        hidden.items[4].hidden = true;
        let view = |controls, items| SurfaceView::Menu {
            players_open: false,
            players_title: String::new(),
            controls,
            items,
            hold_progress: None,
            edit_mode: None,
        };
        let defaults = vrcs_core::DEFAULT_WRIST_MENU_ITEMS.to_vec();
        assert!(
            view(shown.clone(), defaults.clone())
                .same_layout(&view(shown.clone(), defaults.clone()))
        );
        assert!(
            !view(shown.clone(), defaults.clone()).same_layout(&view(hidden, defaults.clone()))
        );
        assert!(
            !view(shown.clone(), defaults)
                .same_layout(&view(shown, vec![vrcs_core::WristMenuItemId::Wrist]))
        );
    }
}
