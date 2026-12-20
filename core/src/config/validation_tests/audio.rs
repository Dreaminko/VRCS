use crate::config::validation::validate_audio;
use crate::config::{AppConfig, AudioConfig, PlayerAudioConfig, VadConfig};

#[test]
fn player_audio_is_opt_in_and_validates_resource_limits() {
    let mut audio = AudioConfig::default();
    let vad = VadConfig::default();
    assert_eq!(audio.output.mode, "system");
    assert_eq!(audio.output.player_audio.max_players, 0);
    audio.output.player_audio.enabled = true;
    audio.output.mode = "vrchat_players".into();
    assert!(validate_audio(&audio, &vad).is_ok());
    audio.output.player_audio.max_players = 9;
    assert!(validate_audio(&audio, &vad).is_err());
    audio.output.player_audio.max_players = 0;
    assert!(validate_audio(&audio, &vad).is_ok());
    audio.output.player_audio.max_players = 4;
    audio.output.device_id = Some(1);
    assert!(validate_audio(&audio, &vad).is_err());
    audio.output.device_id = None;
    #[cfg(windows)]
    {
        audio.output.player_audio.pagefile_drive = "C:\\other".into();
        assert!(validate_audio(&audio, &vad).is_err());
    }
    let legacy: AudioConfig = serde_json::from_str(r#"{"output":{"mode":"vrchat"}}"#).unwrap();
    assert_eq!(legacy.output.player_audio, PlayerAudioConfig::default());
}

#[test]
fn player_view_priority_angle_is_validated_even_when_disabled() {
    let mut config = AppConfig::default();
    config
        .audio
        .output
        .player_audio
        .view_priority
        .horizontal_fov_deg = 29.0;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("view_priority.horizontal_fov_deg")
    );
    config
        .audio
        .output
        .player_audio
        .view_priority
        .horizontal_fov_deg = 180.0;
    assert!(config.validate_settings().is_ok());
    config
        .audio
        .output
        .player_audio
        .view_priority
        .horizontal_fov_deg = f32::NAN;
    assert!(config.validate_settings().is_err());
}

#[test]
fn player_proximity_radius_is_validated_even_when_disabled() {
    let mut config = AppConfig::default();
    config.audio.output.player_audio.proximity.radius_m = f32::NAN;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("proximity.radius_m")
    );
    config.audio.output.player_audio.proximity.radius_m = 0.0;
    assert!(config.validate_settings().is_ok());
    config.audio.output.player_audio.proximity.radius_m = 10.0;
    assert!(config.validate_settings().is_ok());
    config.audio.output.player_audio.proximity.radius_m = 10.1;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("between 0 and 10")
    );
}

#[test]
fn disabled_output_mode_cannot_select_a_device() {
    let mut config = AppConfig::default();
    config.audio.output.mode = "disabled".into();
    assert!(config.validate_settings().is_ok());

    config.audio.output.device_id = Some(3);
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "VRChat or disabled output mode cannot specify a system output device"
    );
}

#[test]
fn string_device_keys_are_explicit_device_selections() {
    let mut config = AppConfig::default();
    config.audio.microphone.mode = "device".into();
    config.audio.microphone.device_key = Some("pipewire:source:saved".into());
    config.audio.output.device_key = Some("pipewire:sink:saved".into());
    assert!(config.validate_settings().is_ok());
    config.audio.microphone.mode = "default".into();
    assert!(config.validate_settings().is_err());
    config.audio.microphone.mode = "device".into();
    config.audio.output.mode = "disabled".into();
    assert!(config.validate_settings().is_err());
}

#[test]
fn output_trigger_threshold_is_bounded() {
    let mut config = AppConfig::default();
    config.audio.output.trigger_threshold_dbfs = -80.0;
    assert!(config.validate_settings().is_ok());

    config.audio.output.trigger_threshold_dbfs = -10.0;
    assert!(config.validate_settings().is_ok());

    config.audio.output.trigger_threshold_dbfs = -81.0;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Output trigger_threshold_dbfs must be between -80 and -10"
    );
}

#[test]
fn microphone_trigger_threshold_is_bounded() {
    let mut config = AppConfig::default();
    config.audio.microphone.trigger_threshold_dbfs = -80.0;
    assert!(config.validate_settings().is_ok());

    config.audio.microphone.trigger_threshold_dbfs = -10.0;
    assert!(config.validate_settings().is_ok());

    config.audio.microphone.trigger_threshold_dbfs = -81.0;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Microphone trigger_threshold_dbfs must be between -80 and -10"
    );
}
