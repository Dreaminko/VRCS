use crate::config::{VrOcrWristConfig, VrOverlayWristConfig};

pub(super) fn validate_range(
    label: &str,
    value: f32,
    minimum: f32,
    maximum: f32,
) -> Result<(), String> {
    if !(minimum..=maximum).contains(&value) {
        return Err(format!("{label} must be between {minimum} and {maximum}"));
    }
    Ok(())
}

pub(super) fn contains_control(value: &str) -> bool {
    value.chars().any(char::is_control)
}

pub(crate) fn is_vrchat_user_id(value: &str) -> bool {
    value.strip_prefix("usr_").is_some_and(|id| {
        id.len() == 36
            && uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.hyphenated().to_string() == id)
    })
}

pub fn validate_gpu_preference(value: &str) -> Result<(), String> {
    if value == "auto" {
        return Ok(());
    }
    if let Some(name) = value.strip_prefix("gpu:") {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed != name
            || trimmed.len() > 160
            || trimmed.chars().any(char::is_control)
        {
            return Err("Invalid GPU device selector".into());
        }
        return Ok(());
    }
    Err(format!("Unsupported GPU preference: {value}"))
}

pub(super) struct WristGeometry<'a> {
    pub hand: &'a str,
    pub dominant_hand: &'a str,
    pub offset_x_m: f32,
    pub offset_y_m: f32,
    pub offset_z_m: f32,
    pub pitch_deg: f32,
    pub yaw_deg: f32,
    pub roll_deg: f32,
    pub width_m: f32,
    pub opacity: f32,
    pub font_size_px: u32,
}

impl<'a> From<&'a VrOcrWristConfig> for WristGeometry<'a> {
    fn from(wrist: &'a VrOcrWristConfig) -> Self {
        Self {
            hand: &wrist.hand,
            dominant_hand: &wrist.dominant_hand,
            offset_x_m: wrist.offset_x_m,
            offset_y_m: wrist.offset_y_m,
            offset_z_m: wrist.offset_z_m,
            pitch_deg: wrist.pitch_deg,
            yaw_deg: wrist.yaw_deg,
            roll_deg: wrist.roll_deg,
            width_m: wrist.width_m,
            opacity: wrist.opacity,
            font_size_px: wrist.font_size_px,
        }
    }
}

impl<'a> From<&'a VrOverlayWristConfig> for WristGeometry<'a> {
    fn from(wrist: &'a VrOverlayWristConfig) -> Self {
        Self {
            hand: &wrist.hand,
            dominant_hand: &wrist.dominant_hand,
            offset_x_m: wrist.offset_x_m,
            offset_y_m: wrist.offset_y_m,
            offset_z_m: wrist.offset_z_m,
            pitch_deg: wrist.pitch_deg,
            yaw_deg: wrist.yaw_deg,
            roll_deg: wrist.roll_deg,
            width_m: wrist.width_m,
            opacity: wrist.opacity,
            font_size_px: wrist.font_size_px,
        }
    }
}

pub(super) enum WristHandError {
    Detailed(&'static str),
    Combined(&'static str),
}

pub(super) struct WristGeometrySpec {
    pub field_prefix: &'static str,
    pub hand_error: WristHandError,
}

pub(super) fn validate_wrist_geometry(
    geometry: WristGeometry<'_>,
    spec: WristGeometrySpec,
) -> Result<(), String> {
    match spec.hand_error {
        WristHandError::Detailed(label) => {
            if !["left", "right", "dominant"].contains(&geometry.hand) {
                return Err(format!("Unsupported {label} hand: {}", geometry.hand));
            }
            if !["left", "right"].contains(&geometry.dominant_hand) {
                return Err(format!(
                    "Unsupported {label} dominant_hand: {}",
                    geometry.dominant_hand
                ));
            }
        }
        WristHandError::Combined(message) => {
            if !["left", "right", "dominant"].contains(&geometry.hand)
                || !["left", "right"].contains(&geometry.dominant_hand)
            {
                return Err(message.into());
            }
        }
    }
    let prefix = spec.field_prefix;
    for (field, value) in [
        ("offset_x_m", geometry.offset_x_m),
        ("offset_y_m", geometry.offset_y_m),
        ("offset_z_m", geometry.offset_z_m),
    ] {
        validate_range(&format!("{prefix}{field}"), value, -0.5, 0.5)?;
    }
    for (field, value) in [
        ("pitch_deg", geometry.pitch_deg),
        ("yaw_deg", geometry.yaw_deg),
        ("roll_deg", geometry.roll_deg),
    ] {
        validate_range(&format!("{prefix}{field}"), value, -180.0, 180.0)?;
    }
    validate_range(&format!("{prefix}width_m"), geometry.width_m, 0.1, 1.0)?;
    validate_range(&format!("{prefix}opacity"), geometry.opacity, 0.1, 1.0)?;
    if !(18..=72).contains(&geometry.font_size_px) {
        return Err(format!("{prefix}font_size_px must be between 18 and 72"));
    }
    Ok(())
}
