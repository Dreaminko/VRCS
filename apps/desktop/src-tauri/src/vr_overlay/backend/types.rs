#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::pose::{Pose, SpaceId};

#[cfg(any(windows, linux_vr))]
#[derive(Debug, Clone, Copy)]
pub struct CursorTarget {
    pub kind: OverlayKind,
    pub position: [f32; 3],
    pub origin: SpaceId,
    pub panel: Pose,
    pub panel_width: f32,
    pub texture_width: u32,
}

#[cfg(any(windows, linux_vr))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub point: [f32; 2],
    pub position: [f32; 3],
    pub distance: f32,
    pub panel: Pose,
    pub panel_width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum BackendKind {
    #[serde(rename = "openvr")]
    OpenVr,
    #[serde(rename = "openxr")]
    OpenXr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenXrProbe {
    pub runtime_installed: bool,
    pub hmd_present: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Not every platform constructs every overlay kind.
pub enum OverlayKind {
    PlayerAudio,
    Headset,
    Wrist,
    WristMenu,
    WristMenuPanel,
    EditToolbar,
    OcrWrist,
    OcrProgress,
    OcrFrame,
    OcrResult,
    Dashboard,
}

#[cfg(any(windows, linux_vr))]
#[derive(Debug, Clone)]
pub struct ControllerBinding {
    pub role: Option<String>,
    pub available: bool,
}

#[cfg(any(windows, linux_vr))]
pub fn menu_wrist_config(
    config: &vrcs_core::VrOverlayWristMenuConfig,
) -> vrcs_core::VrOverlayWristConfig {
    let (menu_w, _) = crate::vr_overlay::surface_protocol::SurfaceId::Menu.size();
    let (pitch_deg, yaw_deg, roll_deg, translation) =
        crate::vr_overlay::transform::decompose(crate::vr_overlay::transform::wrist_menu(config));
    vrcs_core::VrOverlayWristConfig {
        hand: config.hand.clone(),
        width_m: config.width_m * (menu_w as f32 / 1280.0),
        offset_x_m: translation[0],
        offset_y_m: translation[1],
        offset_z_m: translation[2],
        pitch_deg,
        yaw_deg,
        roll_deg,
        ..Default::default()
    }
}

#[cfg(any(windows, linux_vr))]
pub fn menu_panel_wrist_config(
    config: &vrcs_core::VrOverlayWristMenuConfig,
) -> vrcs_core::VrOverlayWristConfig {
    let (panel_w, _) = crate::vr_overlay::surface_protocol::SurfaceId::MenuPanel.size();
    let (pitch_deg, yaw_deg, roll_deg, translation) = crate::vr_overlay::transform::decompose(
        crate::vr_overlay::transform::wrist_menu_panel(config),
    );
    vrcs_core::VrOverlayWristConfig {
        hand: config.hand.clone(),
        width_m: config.width_m * (panel_w as f32 / 1280.0),
        offset_x_m: translation[0],
        offset_y_m: translation[1],
        offset_z_m: translation[2],
        pitch_deg,
        yaw_deg,
        roll_deg,
        ..Default::default()
    }
}

#[cfg(all(test, windows))]
#[test]
fn expanded_menu_keeps_quick_buttons_at_the_original_wrist_anchor() {
    let (menu_w, menu_h) = crate::vr_overlay::surface_protocol::SurfaceId::Menu.size();
    let (panel_w, panel_h) = crate::vr_overlay::surface_protocol::SurfaceId::MenuPanel.size();
    for hand in ["left", "right"] {
        let cfg = vrcs_core::VrOverlayWristMenuConfig {
            hand: hand.into(),
            ..Default::default()
        };
        let config = menu_wrist_config(&cfg);
        assert_eq!(config.hand, hand);
        assert_eq!(config.pitch_deg, -90.0);
        assert!((config.width_m / menu_w as f32 - 0.18 / 1024.0).abs() < 0.000001);
        // Overlay -Y maps to controller +Z at pitch -90 degrees; capsule center is at y=256 in 384px.
        let height_m = config.width_m * menu_h as f32 / menu_w as f32;
        let capsule_z = config.offset_z_m + (256.0 - 192.0) * height_m / menu_h as f32;
        assert!((capsule_z - 0.18).abs() < 0.000001);
        assert!((config.offset_y_m - 0.06).abs() < 0.000001);

        let panel_cfg = menu_panel_wrist_config(&cfg);
        let panel_height_m = panel_cfg.width_m * panel_h as f32 / panel_w as f32;
        let panel_bottom_z =
            panel_cfg.offset_z_m + (1008.0 - 512.0) * panel_height_m / panel_h as f32;
        let capsule_top_z = config.offset_z_m + (136.0 - 192.0) * height_m / menu_h as f32;
        assert!(((capsule_top_z - panel_bottom_z) - 24.0 * 0.18 / 1024.0).abs() < 0.000001);
    }
}
