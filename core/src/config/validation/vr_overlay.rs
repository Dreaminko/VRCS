use std::collections::HashSet;

use super::shared::{
    WristGeometry, WristGeometrySpec, WristHandError, validate_range, validate_wrist_geometry,
};
use crate::config::{MAX_WRIST_MENU_ITEMS, VrOverlayConfig, WristMenuItemId};

pub(super) fn validate_vr_overlay(config: &VrOverlayConfig) -> Result<(), String> {
    if !["auto", "openvr", "openxr"].contains(&config.backend.as_str()) {
        return Err(format!(
            "Unsupported VR Overlay backend: {}",
            config.backend
        ));
    }
    if !["left", "right"].contains(&config.wrist_menu.hand.as_str()) {
        return Err("VR Overlay wrist menu hand must be left or right".into());
    }
    for (field, value) in [
        ("offset_x_m", config.wrist_menu.offset_x_m),
        ("offset_y_m", config.wrist_menu.offset_y_m),
        ("offset_z_m", config.wrist_menu.offset_z_m),
    ] {
        validate_range(&format!("VR Overlay wrist_menu {field}"), value, -0.5, 0.5)?;
    }
    for (field, value) in [
        ("pitch_deg", config.wrist_menu.pitch_deg),
        ("yaw_deg", config.wrist_menu.yaw_deg),
        ("roll_deg", config.wrist_menu.roll_deg),
    ] {
        validate_range(
            &format!("VR Overlay wrist_menu {field}"),
            value,
            -180.0,
            180.0,
        )?;
    }
    validate_range(
        "VR Overlay wrist_menu width_m",
        config.wrist_menu.width_m,
        0.12,
        0.50,
    )?;
    validate_range(
        "VR Overlay wrist_menu opacity",
        config.wrist_menu.opacity,
        0.10,
        1.0,
    )?;
    if config.wrist_menu.items.is_empty() || config.wrist_menu.items.len() > MAX_WRIST_MENU_ITEMS {
        return Err(format!(
            "VR Overlay wrist_menu items must contain 1 to {MAX_WRIST_MENU_ITEMS} items"
        ));
    }
    let mut seen_items = HashSet::with_capacity(config.wrist_menu.items.len());
    for item in &config.wrist_menu.items {
        if let WristMenuItemId::Automation(id) = item
            && !WristMenuItemId::is_valid_automation_id(id)
        {
            return Err("VR Overlay wrist_menu automation item ID is invalid".into());
        }
        if !seen_items.insert(item) {
            return Err("VR Overlay wrist_menu items must not contain duplicates".into());
        }
    }
    if !["wrist", "world"].contains(&config.wrist.anchor_mode.as_str()) {
        return Err("VR Overlay wrist anchor_mode must be wrist or world".into());
    }
    if !["preferred_only", "all_languages"].contains(&config.translation_display.as_str()) {
        return Err(format!(
            "Unsupported VR Overlay translation_display: {}",
            config.translation_display
        ));
    }
    validate_range(
        "VR Overlay headset offset_x_m",
        config.headset.offset_x_m,
        -2.0,
        2.0,
    )?;
    validate_range(
        "VR Overlay headset offset_y_m",
        config.headset.offset_y_m,
        -2.0,
        2.0,
    )?;
    validate_range(
        "VR Overlay headset distance_m",
        config.headset.distance_m,
        0.25,
        5.0,
    )?;
    validate_range(
        "VR Overlay headset pitch_deg",
        config.headset.pitch_deg,
        -90.0,
        90.0,
    )?;
    validate_range(
        "VR Overlay headset yaw_deg",
        config.headset.yaw_deg,
        -180.0,
        180.0,
    )?;
    validate_range(
        "VR Overlay headset roll_deg",
        config.headset.roll_deg,
        -180.0,
        180.0,
    )?;
    validate_range(
        "VR Overlay headset width_m",
        config.headset.width_m,
        0.25,
        3.0,
    )?;
    validate_range(
        "VR Overlay headset opacity",
        config.headset.opacity,
        0.10,
        1.0,
    )?;
    validate_range(
        "VR Overlay headset display_seconds",
        config.headset.display_seconds,
        1.0,
        30.0,
    )?;
    validate_range(
        "VR Overlay headset fade_seconds",
        config.headset.fade_seconds,
        0.0,
        5.0,
    )?;
    if config.headset.fade_seconds > config.headset.display_seconds {
        return Err("VR Overlay headset fade_seconds cannot exceed display_seconds".into());
    }
    if !(1..=4).contains(&config.headset.lines_per_language) {
        return Err("VR Overlay headset lines_per_language must be between 1 and 4".into());
    }
    if !(24..=96).contains(&config.headset.font_size_px) {
        return Err("VR Overlay headset font_size_px must be between 24 and 96".into());
    }
    validate_range(
        "VR Overlay headset background_opacity",
        config.headset.background_opacity,
        0.0,
        1.0,
    )?;

    validate_wrist_geometry(
        WristGeometry::from(&config.wrist),
        WristGeometrySpec {
            field_prefix: "VR Overlay wrist ",
            hand_error: WristHandError::Detailed("VR Overlay wrist"),
        },
    )?;
    if !(3..=10).contains(&config.wrist.max_entries) {
        return Err("VR Overlay wrist max_entries must be between 3 and 10".into());
    }
    if config.wrist.idle_hide_seconds != 0 && !(5..=120).contains(&config.wrist.idle_hide_seconds) {
        return Err("VR Overlay wrist idle_hide_seconds must be 0 or between 5 and 120".into());
    }
    validate_range(
        "VR Overlay wrist background_opacity",
        config.wrist.background_opacity,
        0.0,
        1.0,
    )?;
    Ok(())
}
