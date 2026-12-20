use crate::config::AppConfig;

#[test]
fn headset_lines_per_language_are_bounded() {
    let mut config = AppConfig::default();
    for lines in 1..=4 {
        config.vr_overlay.headset.lines_per_language = lines;
        assert!(config.validate_settings().is_ok());
    }
    for lines in [0, 5, u32::MAX] {
        config.vr_overlay.headset.lines_per_language = lines;
        assert_eq!(
            config.validate_settings().unwrap_err(),
            "VR Overlay headset lines_per_language must be between 1 and 4"
        );
    }
}

#[test]
fn validates_vr_overlay_boundaries_and_cross_fields() {
    let mut config = AppConfig::default();
    config.vr_overlay.headset.offset_x_m = -2.0;
    config.vr_overlay.headset.offset_y_m = 2.0;
    config.vr_overlay.headset.distance_m = 0.25;
    config.vr_overlay.headset.pitch_deg = 90.0;
    config.vr_overlay.headset.yaw_deg = -180.0;
    config.vr_overlay.headset.roll_deg = 180.0;
    config.vr_overlay.headset.width_m = 3.0;
    config.vr_overlay.headset.opacity = 0.10;
    config.vr_overlay.headset.display_seconds = 5.0;
    config.vr_overlay.headset.fade_seconds = 5.0;
    config.vr_overlay.headset.font_size_px = 96;
    config.vr_overlay.headset.background_opacity = 0.0;
    config.vr_overlay.wrist.max_entries = 10;
    config.vr_overlay.wrist.idle_hide_seconds = 120;
    config.vr_overlay.wrist.offset_x_m = -0.5;
    config.vr_overlay.wrist.offset_y_m = 0.5;
    config.vr_overlay.wrist.offset_z_m = -0.5;
    config.vr_overlay.wrist.pitch_deg = -180.0;
    config.vr_overlay.wrist.yaw_deg = 180.0;
    config.vr_overlay.wrist.roll_deg = -180.0;
    config.vr_overlay.wrist.width_m = 1.0;
    config.vr_overlay.wrist.opacity = 1.0;
    config.vr_overlay.wrist.font_size_px = 72;
    config.vr_overlay.wrist.background_opacity = 1.0;
    config.vr_overlay.wrist_menu.offset_x_m = -0.5;
    config.vr_overlay.wrist_menu.offset_y_m = 0.5;
    config.vr_overlay.wrist_menu.offset_z_m = -0.5;
    config.vr_overlay.wrist_menu.pitch_deg = -180.0;
    config.vr_overlay.wrist_menu.yaw_deg = 180.0;
    config.vr_overlay.wrist_menu.roll_deg = -180.0;
    config.vr_overlay.wrist_menu.width_m = 0.50;
    assert!(config.validate_settings().is_ok());

    config.vr_overlay.wrist_menu.roll_deg = 181.0;
    assert!(config.validate_settings().is_err());
    config.vr_overlay.wrist_menu.roll_deg = 0.0;

    config.vr_overlay.wrist_menu.offset_y_m = 0.6;
    assert!(config.validate_settings().is_err());
    config.vr_overlay.wrist_menu.offset_y_m = 0.06;

    config.vr_overlay.headset.fade_seconds = 5.1;
    assert!(config.validate_settings().is_err());
    config.vr_overlay.headset.fade_seconds = 1.0;
    config.vr_overlay.wrist.max_entries = 2;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "VR Overlay wrist max_entries must be between 3 and 10"
    );
    config.vr_overlay.wrist.max_entries = 5;
    config.vr_overlay.wrist.idle_hide_seconds = 4;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "VR Overlay wrist idle_hide_seconds must be 0 or between 5 and 120"
    );
}

#[test]
fn rejects_invalid_vr_overlay_enums_and_non_finite_values() {
    let mut config = AppConfig::default();
    config.vr_overlay.backend = "steamvr".into();
    assert!(config.validate_settings().is_err());
    config.vr_overlay.backend = "auto".into();
    config.vr_overlay.translation_display = "unknown".into();
    assert!(config.validate_settings().is_err());
    config.vr_overlay.translation_display = "all_languages".into();
    config.vr_overlay.wrist.hand = "either".into();
    assert!(config.validate_settings().is_err());
    config.vr_overlay.wrist.hand = "dominant".into();
    config.vr_overlay.wrist.dominant_hand = "either".into();
    assert!(config.validate_settings().is_err());
    config.vr_overlay.wrist.dominant_hand = "right".into();
    config.vr_overlay.headset.opacity = f32::NAN;
    assert!(config.validate_settings().is_err());
}
