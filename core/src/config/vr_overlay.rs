use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VrOverlayConfig {
    #[serde(default)]
    pub enabled: bool,
    /// `auto`, `openvr` or `openxr`; one backend is active per process.
    #[serde(default = "default_vr_backend")]
    pub backend: String,
    #[serde(default = "default_translation_display")]
    pub translation_display: String,
    #[serde(default)]
    pub headset: VrOverlayHeadsetConfig,
    #[serde(default)]
    pub wrist: VrOverlayWristConfig,
    #[serde(default)]
    pub wrist_menu: VrOverlayWristMenuConfig,
}

pub const AUTOMATION_WRIST_MENU_PREFIX: &str = "automation:";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WristMenuItemId {
    Wrist,
    Headset,
    Osc,
    OcrGesture,
    Players,
    NetworkCapture,
    Capture,
    Settings,
    Unitext,
    OscMuteSync,
    Translation,
    Ocr,
    Vision,
    LayoutEdit,
    Automation(String),
}

impl WristMenuItemId {
    pub fn is_valid_automation_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    }

    pub fn automation_id(&self) -> Option<&str> {
        match self {
            Self::Automation(id) => Some(id.as_str()),
            _ => None,
        }
    }
}

impl Serialize for WristMenuItemId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Wrist => serializer.serialize_str("wrist"),
            Self::Headset => serializer.serialize_str("headset"),
            Self::Osc => serializer.serialize_str("osc"),
            Self::OcrGesture => serializer.serialize_str("ocr_gesture"),
            Self::Players => serializer.serialize_str("players"),
            Self::NetworkCapture => serializer.serialize_str("network_capture"),
            Self::Capture => serializer.serialize_str("capture"),
            Self::Settings => serializer.serialize_str("settings"),
            Self::Unitext => serializer.serialize_str("unitext"),
            Self::OscMuteSync => serializer.serialize_str("osc_mute_sync"),
            Self::Translation => serializer.serialize_str("translation"),
            Self::Ocr => serializer.serialize_str("ocr"),
            Self::Vision => serializer.serialize_str("vision"),
            Self::LayoutEdit => serializer.serialize_str("layout_edit"),
            Self::Automation(id) => {
                serializer.serialize_str(&format!("{AUTOMATION_WRIST_MENU_PREFIX}{id}"))
            }
        }
    }
}

impl<'de> Deserialize<'de> for WristMenuItemId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.as_str() {
            "wrist" => Ok(Self::Wrist),
            "headset" => Ok(Self::Headset),
            "osc" => Ok(Self::Osc),
            "ocr_gesture" => Ok(Self::OcrGesture),
            "players" => Ok(Self::Players),
            "network_capture" => Ok(Self::NetworkCapture),
            "capture" => Ok(Self::Capture),
            "settings" => Ok(Self::Settings),
            "unitext" => Ok(Self::Unitext),
            "osc_mute_sync" => Ok(Self::OscMuteSync),
            "translation" => Ok(Self::Translation),
            "ocr" => Ok(Self::Ocr),
            "vision" => Ok(Self::Vision),
            "layout_edit" => Ok(Self::LayoutEdit),
            other => {
                if let Some(id) = other.strip_prefix(AUTOMATION_WRIST_MENU_PREFIX)
                    && Self::is_valid_automation_id(id)
                {
                    return Ok(Self::Automation(id.to_owned()));
                }
                Err(serde::de::Error::custom(format!(
                    "unknown wrist menu item `{other}`"
                )))
            }
        }
    }
}

pub const DEFAULT_WRIST_MENU_ITEMS: [WristMenuItemId; 8] = [
    WristMenuItemId::Wrist,
    WristMenuItemId::Headset,
    WristMenuItemId::Osc,
    WristMenuItemId::OcrGesture,
    WristMenuItemId::Players,
    WristMenuItemId::NetworkCapture,
    WristMenuItemId::Capture,
    WristMenuItemId::Settings,
];

pub const MAX_WRIST_MENU_ITEMS: usize = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VrOverlayWristMenuConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_wrist_hand")]
    pub hand: String,
    #[serde(default)]
    pub offset_x_m: f32,
    #[serde(default = "default_wrist_menu_offset_y_m")]
    pub offset_y_m: f32,
    #[serde(default = "default_wrist_menu_offset_z_m")]
    pub offset_z_m: f32,
    #[serde(default = "default_wrist_menu_pitch_deg")]
    pub pitch_deg: f32,
    #[serde(default)]
    pub yaw_deg: f32,
    #[serde(default)]
    pub roll_deg: f32,
    #[serde(default = "default_wrist_menu_width_m")]
    pub width_m: f32,
    #[serde(default = "default_wrist_menu_opacity")]
    pub opacity: f32,
    #[serde(default = "default_wrist_menu_items")]
    pub items: Vec<WristMenuItemId>,
}

fn default_wrist_menu_offset_y_m() -> f32 {
    0.06
}

fn default_wrist_menu_offset_z_m() -> f32 {
    0.18
}

fn default_wrist_menu_pitch_deg() -> f32 {
    -90.0
}

fn default_wrist_menu_width_m() -> f32 {
    0.225
}

fn default_wrist_menu_opacity() -> f32 {
    1.0
}

fn default_wrist_menu_items() -> Vec<WristMenuItemId> {
    DEFAULT_WRIST_MENU_ITEMS.to_vec()
}

impl Default for VrOverlayWristMenuConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            hand: default_wrist_hand(),
            offset_x_m: 0.0,
            offset_y_m: default_wrist_menu_offset_y_m(),
            offset_z_m: default_wrist_menu_offset_z_m(),
            pitch_deg: default_wrist_menu_pitch_deg(),
            yaw_deg: 0.0,
            roll_deg: 0.0,
            width_m: default_wrist_menu_width_m(),
            opacity: default_wrist_menu_opacity(),
            items: default_wrist_menu_items(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VrOverlayHeadsetConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub show_partials: bool,
    #[serde(default = "default_true")]
    pub show_translation_partials: bool,
    #[serde(default = "default_true")]
    pub include_speaker: bool,
    #[serde(default = "default_true")]
    pub include_microphone: bool,
    #[serde(default)]
    pub include_chatbox: bool,
    #[serde(default)]
    pub offset_x_m: f32,
    #[serde(default = "default_headset_offset_y_m")]
    pub offset_y_m: f32,
    #[serde(default = "default_headset_distance_m")]
    pub distance_m: f32,
    #[serde(default = "default_headset_pitch_deg")]
    pub pitch_deg: f32,
    #[serde(default)]
    pub yaw_deg: f32,
    #[serde(default)]
    pub roll_deg: f32,
    #[serde(default = "default_headset_width_m")]
    pub width_m: f32,
    #[serde(default = "default_headset_opacity")]
    pub opacity: f32,
    #[serde(default = "default_headset_display_seconds")]
    pub display_seconds: f32,
    #[serde(default = "default_headset_fade_seconds")]
    pub fade_seconds: f32,
    #[serde(default = "default_headset_font_size_px")]
    pub font_size_px: u32,
    #[serde(default = "default_headset_lines_per_language")]
    pub lines_per_language: u32,
    #[serde(default = "default_headset_background_opacity")]
    pub background_opacity: f32,
    #[serde(default)]
    pub vr_drag_edit_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VrOverlayWristConfig {
    #[serde(default = "default_anchor_mode")]
    pub anchor_mode: String,
    #[serde(default)]
    pub follow_view: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_wrist_hand")]
    pub hand: String,
    #[serde(default = "default_dominant_hand")]
    pub dominant_hand: String,
    #[serde(default = "default_true")]
    pub show_partials: bool,
    #[serde(default = "default_true")]
    pub show_translation_partials: bool,
    #[serde(default = "default_true")]
    pub include_speaker: bool,
    #[serde(default = "default_true")]
    pub include_microphone: bool,
    #[serde(default)]
    pub include_chatbox: bool,
    #[serde(default = "default_wrist_max_entries")]
    pub max_entries: u32,
    #[serde(default = "default_wrist_idle_hide_seconds")]
    pub idle_hide_seconds: u32,
    #[serde(default = "default_wrist_offset_x_m")]
    pub offset_x_m: f32,
    #[serde(default = "default_wrist_offset_y_m")]
    pub offset_y_m: f32,
    #[serde(default = "default_wrist_offset_z_m")]
    pub offset_z_m: f32,
    #[serde(default = "default_wrist_pitch_deg")]
    pub pitch_deg: f32,
    #[serde(default)]
    pub yaw_deg: f32,
    #[serde(default)]
    pub roll_deg: f32,
    #[serde(default = "default_wrist_width_m")]
    pub width_m: f32,
    #[serde(default = "default_wrist_opacity")]
    pub opacity: f32,
    #[serde(default = "default_wrist_font_size_px")]
    pub font_size_px: u32,
    #[serde(default = "default_wrist_background_opacity")]
    pub background_opacity: f32,
}

fn default_true() -> bool {
    true
}

fn default_anchor_mode() -> String {
    "wrist".into()
}

fn default_translation_display() -> String {
    "all_languages".into()
}

fn default_vr_backend() -> String {
    "auto".into()
}

fn default_headset_offset_y_m() -> f32 {
    -0.28
}

fn default_headset_distance_m() -> f32 {
    1.2
}

fn default_headset_pitch_deg() -> f32 {
    -8.0
}

fn default_headset_width_m() -> f32 {
    1.2
}

fn default_headset_opacity() -> f32 {
    0.9
}

fn default_headset_display_seconds() -> f32 {
    6.0
}

fn default_headset_fade_seconds() -> f32 {
    1.0
}

fn default_headset_font_size_px() -> u32 {
    54
}

fn default_headset_lines_per_language() -> u32 {
    2
}

fn default_headset_background_opacity() -> f32 {
    0.55
}

fn default_wrist_hand() -> String {
    "left".into()
}

fn default_dominant_hand() -> String {
    "right".into()
}

fn default_wrist_max_entries() -> u32 {
    5
}

fn default_wrist_idle_hide_seconds() -> u32 {
    15
}

fn default_wrist_offset_x_m() -> f32 {
    0.03
}

fn default_wrist_offset_y_m() -> f32 {
    0.08
}

fn default_wrist_offset_z_m() -> f32 {
    -0.06
}

fn default_wrist_pitch_deg() -> f32 {
    -55.0
}

fn default_wrist_width_m() -> f32 {
    0.32
}

fn default_wrist_opacity() -> f32 {
    0.9
}

fn default_wrist_font_size_px() -> u32 {
    32
}

fn default_wrist_background_opacity() -> f32 {
    0.65
}

impl Default for VrOverlayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: default_vr_backend(),
            translation_display: default_translation_display(),
            headset: VrOverlayHeadsetConfig::default(),
            wrist: VrOverlayWristConfig::default(),
            wrist_menu: VrOverlayWristMenuConfig::default(),
        }
    }
}

impl Default for VrOverlayHeadsetConfig {
    fn default() -> Self {
        Self {
            enabled: default_true(),
            show_partials: default_true(),
            show_translation_partials: default_true(),
            include_speaker: default_true(),
            include_microphone: default_true(),
            include_chatbox: false,
            offset_x_m: 0.0,
            offset_y_m: default_headset_offset_y_m(),
            distance_m: default_headset_distance_m(),
            pitch_deg: default_headset_pitch_deg(),
            yaw_deg: 0.0,
            roll_deg: 0.0,
            width_m: default_headset_width_m(),
            opacity: default_headset_opacity(),
            display_seconds: default_headset_display_seconds(),
            fade_seconds: default_headset_fade_seconds(),
            font_size_px: default_headset_font_size_px(),
            lines_per_language: default_headset_lines_per_language(),
            background_opacity: default_headset_background_opacity(),
            vr_drag_edit_enabled: false,
        }
    }
}

impl Default for VrOverlayWristConfig {
    fn default() -> Self {
        Self {
            anchor_mode: default_anchor_mode(),
            follow_view: false,
            enabled: default_true(),
            hand: default_wrist_hand(),
            dominant_hand: default_dominant_hand(),
            show_partials: default_true(),
            show_translation_partials: default_true(),
            include_speaker: default_true(),
            include_microphone: default_true(),
            include_chatbox: false,
            max_entries: default_wrist_max_entries(),
            idle_hide_seconds: default_wrist_idle_hide_seconds(),
            offset_x_m: default_wrist_offset_x_m(),
            offset_y_m: default_wrist_offset_y_m(),
            offset_z_m: default_wrist_offset_z_m(),
            pitch_deg: default_wrist_pitch_deg(),
            yaw_deg: 0.0,
            roll_deg: 0.0,
            width_m: default_wrist_width_m(),
            opacity: default_wrist_opacity(),
            font_size_px: default_wrist_font_size_px(),
            background_opacity: default_wrist_background_opacity(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::VrOcrConfig;
    use super::*;

    #[test]
    fn old_configs_default_to_opt_in_menu_and_wrist_anchor() {
        let old: VrOverlayConfig = serde_json::from_str(r#"{"wrist":{"hand":"right"}}"#).unwrap();
        assert!(!old.wrist_menu.enabled);
        assert_eq!(old.wrist_menu.hand, "left");
        assert_eq!(old.wrist.anchor_mode, "wrist");
        let config: VrOverlayConfig = serde_json::from_str(
            r#"{"wrist_menu":{"enabled":true,"hand":"right"},"wrist":{"anchor_mode":"world"}}"#,
        )
        .unwrap();
        assert_eq!(
            config,
            serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap()
        );
    }

    #[test]
    fn backend_defaults_to_auto_and_round_trips() {
        let default: VrOverlayConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(default.backend, "auto");
        for backend in ["auto", "openvr", "openxr"] {
            let value = serde_json::json!({ "backend": backend });
            let config: VrOverlayConfig = serde_json::from_value(value).unwrap();
            assert_eq!(config.backend, backend);
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["backend"], backend);
        }
    }

    #[test]
    fn wrist_idle_hide_default_and_saved_values_are_preserved() {
        assert_eq!(VrOverlayWristConfig::default().idle_hide_seconds, 15);
        let missing: VrOverlayWristConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(missing.idle_hide_seconds, 15);
        for seconds in [0, 5, 120] {
            let saved: VrOverlayWristConfig =
                serde_json::from_value(serde_json::json!({"idle_hide_seconds": seconds})).unwrap();
            assert_eq!(saved.idle_hide_seconds, seconds);
            let restored: VrOverlayWristConfig =
                serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
            assert_eq!(restored.idle_hide_seconds, seconds);
        }
    }

    #[test]
    fn wrist_follow_view_is_opt_in_and_round_trips() {
        assert!(!VrOverlayWristConfig::default().follow_view);
        let old: VrOverlayWristConfig =
            serde_json::from_value(serde_json::json!({"anchor_mode": "world"})).unwrap();
        assert!(!old.follow_view);
        let enabled: VrOverlayWristConfig = serde_json::from_value(
            serde_json::json!({"anchor_mode": "world", "follow_view": true}),
        )
        .unwrap();
        let restored: VrOverlayWristConfig =
            serde_json::from_value(serde_json::to_value(&enabled).unwrap()).unwrap();
        assert!(restored.follow_view);
        assert_eq!(enabled, restored);
    }

    #[test]
    fn missing_ocr_display_uses_stereo_and_saved_display_choices_round_trip() {
        let mut value = serde_json::to_value(VrOcrConfig::default()).unwrap();
        value.as_object_mut().unwrap().remove("display_mode");
        let config: VrOcrConfig = serde_json::from_value(value).unwrap();
        assert_eq!(
            serde_json::to_value(config).unwrap()["display_mode"],
            "stereo"
        );

        let value = serde_json::json!({"display_mode": "stereo"});
        let config: VrOcrConfig = serde_json::from_value(value).unwrap();
        let saved = serde_json::to_value(config).unwrap();
        assert_eq!(saved["display_mode"], "stereo");
        let value = serde_json::json!({"display_mode":"wrist", "background_opacity":0.75});
        let config: VrOcrConfig = serde_json::from_value(value).unwrap();
        let saved = serde_json::to_value(config).unwrap();
        assert_eq!(saved["display_mode"], "wrist");
        assert_eq!(saved["background_opacity"], 0.75);
        assert!(
            serde_json::from_value::<VrOcrConfig>(serde_json::json!({"display_mode": "unknown"}))
                .is_err()
        );
    }

    #[test]
    fn missing_vision_display_uses_world_and_saved_display_choices_round_trip() {
        let mut value = serde_json::to_value(super::super::VisionConfig::default()).unwrap();
        value.as_object_mut().unwrap().remove("display_mode");
        let config: super::super::VisionConfig = serde_json::from_value(value).unwrap();
        assert_eq!(
            serde_json::to_value(&config).unwrap()["display_mode"],
            "world"
        );
        for mode in ["world", "wrist"] {
            let parsed: super::super::VisionConfig =
                serde_json::from_value(serde_json::json!({ "display_mode": mode })).unwrap();
            assert_eq!(serde_json::to_value(&parsed).unwrap()["display_mode"], mode);
        }
        assert!(
            serde_json::from_value::<super::super::VisionConfig>(
                serde_json::json!({ "display_mode": "unknown" })
            )
            .is_err()
        );
    }

    #[test]
    fn recognition_partials_can_be_enabled_explicitly() {
        let mut value = serde_json::to_value(VrOverlayConfig::default()).unwrap();
        value["headset"]["show_partials"] = serde_json::json!(true);
        value["wrist"]["show_partials"] = serde_json::json!(true);

        let config: VrOverlayConfig = serde_json::from_value(value).unwrap();

        assert!(config.headset.show_partials);
        assert!(config.wrist.show_partials);
    }

    #[test]
    fn old_headset_settings_get_two_lines_per_language_and_custom_values_round_trip() {
        let mut value = serde_json::to_value(VrOverlayConfig::default()).unwrap();
        value["headset"]
            .as_object_mut()
            .unwrap()
            .remove("lines_per_language");
        let mut config: VrOverlayConfig = serde_json::from_value(value).unwrap();
        assert_eq!(config.headset.lines_per_language, 2);
        config.headset.lines_per_language = 4;
        let restored: VrOverlayConfig =
            serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
        assert_eq!(restored.headset.lines_per_language, 4);
    }

    #[test]
    fn translation_display_defaults_to_all_languages() {
        let config: VrOverlayConfig = serde_json::from_value(serde_json::json!({})).unwrap();

        assert_eq!(config.translation_display, "all_languages");
    }

    #[test]
    fn subtitle_sources_default_to_speaker_and_microphone_enabled() {
        let defaults = VrOverlayConfig::default();
        let deserialized: VrOverlayConfig = serde_json::from_value(serde_json::json!({})).unwrap();

        for config in [&defaults, &deserialized] {
            assert!(config.headset.include_speaker);
            assert!(config.headset.include_microphone);
            assert!(!config.headset.include_chatbox);
            assert!(config.wrist.include_speaker);
            assert!(config.wrist.include_microphone);
            assert!(!config.wrist.include_chatbox);
        }

        let explicit: VrOverlayConfig = serde_json::from_value(serde_json::json!({
            "headset": { "include_speaker": false, "include_microphone": false },
            "wrist": { "include_speaker": false, "include_microphone": false }
        }))
        .unwrap();
        let round_tripped: VrOverlayConfig =
            serde_json::from_value(serde_json::to_value(&explicit).unwrap()).unwrap();
        assert!(!round_tripped.headset.include_speaker);
        assert!(!round_tripped.headset.include_microphone);
        assert!(!round_tripped.wrist.include_speaker);
        assert!(!round_tripped.wrist.include_microphone);
    }

    #[test]
    fn wrist_menu_items_default_and_validate_constraints() {
        let legacy: VrOverlayConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(legacy.wrist_menu.items, DEFAULT_WRIST_MENU_ITEMS);
        assert_eq!(legacy.wrist_menu.opacity, 1.0);

        let custom: VrOverlayConfig = serde_json::from_value(serde_json::json!({
            "wrist_menu": { "items": ["capture", "wrist", "unitext", "layout_edit"] }
        }))
        .unwrap();
        assert_eq!(
            custom.wrist_menu.items,
            vec![
                WristMenuItemId::Capture,
                WristMenuItemId::Wrist,
                WristMenuItemId::Unitext,
                WristMenuItemId::LayoutEdit,
            ]
        );
        let mut full = super::super::AppConfig::default();
        full.vr_overlay.wrist_menu.items = custom.wrist_menu.items;
        assert!(full.validate_settings().is_ok());

        full.vr_overlay.wrist_menu.items.clear();
        assert!(full.validate_settings().is_err());

        full.vr_overlay.wrist_menu.items = vec![WristMenuItemId::Wrist, WristMenuItemId::Wrist];
        assert!(full.validate_settings().is_err());

        full.vr_overlay.wrist_menu.items = DEFAULT_WRIST_MENU_ITEMS.to_vec();
        for invalid_opacity in [0.05, 1.2] {
            full.vr_overlay.wrist_menu.opacity = invalid_opacity;
            assert!(full.validate_settings().is_err());
        }
        full.vr_overlay.wrist_menu.opacity = 0.65;
        assert!(full.validate_settings().is_ok());

        full.vr_overlay.wrist_menu.items = vec![
            WristMenuItemId::Wrist,
            WristMenuItemId::Headset,
            WristMenuItemId::Osc,
            WristMenuItemId::OcrGesture,
            WristMenuItemId::Players,
            WristMenuItemId::NetworkCapture,
            WristMenuItemId::Capture,
            WristMenuItemId::Settings,
            WristMenuItemId::Unitext,
            WristMenuItemId::OscMuteSync,
            WristMenuItemId::LayoutEdit,
        ];
        assert!(full.validate_settings().is_err());

        // Automation shortcuts serialize as "automation:<id>" and validate IDs.
        let with_auto: VrOverlayConfig = serde_json::from_value(serde_json::json!({
            "wrist_menu": { "items": ["capture", "automation:rule_123", "wrist"] }
        }))
        .unwrap();
        assert_eq!(
            with_auto.wrist_menu.items,
            vec![
                WristMenuItemId::Capture,
                WristMenuItemId::Automation("rule_123".into()),
                WristMenuItemId::Wrist,
            ]
        );
        let serialized = serde_json::to_value(&with_auto.wrist_menu.items).unwrap();
        assert_eq!(
            serialized,
            serde_json::json!(["capture", "automation:rule_123", "wrist"])
        );
        full.vr_overlay.wrist_menu.items = with_auto.wrist_menu.items;
        assert!(full.validate_settings().is_ok());

        // Invalid or empty automation IDs are rejected.
        assert!(
            serde_json::from_value::<VrOverlayConfig>(serde_json::json!({
                "wrist_menu": { "items": ["automation:"] }
            }))
            .is_err()
        );
        full.vr_overlay.wrist_menu.items = vec![WristMenuItemId::Automation(String::new())];
        assert!(full.validate_settings().is_err());
    }
}
