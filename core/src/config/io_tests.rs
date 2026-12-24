use std::fs;

use super::{AppConfig, load_config};

#[cfg(unix)]
#[test]
fn config_and_existing_backups_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let parent = directory.path().join("settings");
    let path = parent.join("config.json");
    let config = AppConfig::default();
    super::save_config(&path, &config).unwrap();
    assert_eq!(
        fs::metadata(&parent).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let backup = path.with_extension("v41.backup.json");
    fs::copy(&path, &backup).unwrap();
    for file in [&path, &backup] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o644)).unwrap();
    }
    assert_eq!(load_config(&path).unwrap(), config);
    for file in [&path, &backup] {
        assert_eq!(
            fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(fs::read(&backup).unwrap(), fs::read(&path).unwrap());
}

#[test]
fn v41_audio_device_keys_upgrade_preserves_settings_and_backup() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut expected = AppConfig::default();
    expected.audio.output.device_id = Some(10);
    expected.audio.microphone.mode = "device".into();
    expected.audio.microphone.device_id = Some(20);
    expected.asr.managed_qwen.device = "cpu".into();
    expected.vrchat_chatbox.enabled = true;
    expected.audio.output.player_audio.enabled = true;
    expected.audio.output.player_audio.max_visible_players = 8;
    let user = "usr_00000000-0000-4000-8000-000000000007";
    expected
        .audio
        .output
        .player_audio
        .selected_user_names
        .insert(user.into(), "Saved player".into());
    let mut raw = serde_json::to_value(&expected).unwrap();
    raw["schema_version"] = 41.into();
    raw["audio"]["output"]["player_audio"]["selected_tracks"] = serde_json::json!([user]);
    let original = serde_json::to_vec(&raw).unwrap();
    fs::write(&path, &original).unwrap();

    let mut migrated = load_config(&path).unwrap();

    assert_eq!(migrated, expected);
    assert_eq!(
        fs::read(path.with_extension("v41.backup.json")).unwrap(),
        original
    );
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["schema_version"], super::SCHEMA_VERSION);
    assert_eq!(saved["audio"]["output"]["device_id"], 10);
    assert_eq!(saved["audio"]["microphone"]["device_id"], 20);
    assert!(saved["audio"]["output"].get("device_key").is_none());
    assert!(saved["audio"]["microphone"].get("device_key").is_none());
    assert!(
        saved["audio"]["output"]["player_audio"]
            .get("selected_tracks")
            .is_none()
    );

    migrated.audio.output.device_key = Some("pipewire:output:saved-device".into());
    migrated.audio.microphone.device_key = Some("pipewire:input:saved-device".into());
    super::save_config(&path, &migrated).unwrap();
    assert_eq!(load_config(&path).unwrap(), migrated);
}

#[test]
fn v42_upgrade_preserves_stable_audio_devices_and_backs_up_retired_selection() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let user = "usr_00000000-0000-4000-8000-000000000007";
    let mut expected = AppConfig::default();
    expected.audio.output.device_id = Some(10);
    expected.audio.output.device_key = Some("pipewire:output:saved-device".into());
    expected.audio.microphone.mode = "device".into();
    expected.audio.microphone.device_id = Some(20);
    expected.audio.microphone.device_key = Some("pipewire:input:saved-device".into());
    expected.audio.output.player_audio.enabled = true;
    expected
        .audio
        .output
        .player_audio
        .selected_user_names
        .insert(user.into(), "Saved player".into());
    let mut raw = serde_json::to_value(&expected).unwrap();
    raw["schema_version"] = 42.into();
    let player_audio = raw["audio"]["output"]["player_audio"]
        .as_object_mut()
        .unwrap();
    player_audio.remove("source_mode");
    player_audio.remove("source_overrides");
    player_audio.remove("view_priority");
    player_audio.insert("selected_tracks".into(), serde_json::json!([]));
    let original = serde_json::to_vec(&raw).unwrap();
    fs::write(&path, &original).unwrap();

    let migrated = load_config(&path).unwrap();

    assert_eq!(migrated, expected);
    let backup = path.with_extension("v42.backup.json");
    assert_eq!(fs::read(&backup).unwrap(), original);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["schema_version"], super::SCHEMA_VERSION);
    assert_eq!(
        saved["audio"]["output"]["player_audio"]["source_mode"],
        "allowlist"
    );
    assert_eq!(
        saved["audio"]["output"]["player_audio"]["source_overrides"],
        serde_json::json!({})
    );
    assert!(
        saved["audio"]["output"]["player_audio"]
            .get("selected_tracks")
            .is_none()
    );
    assert_eq!(load_config(&path).unwrap(), migrated);
    assert_eq!(fs::read(backup).unwrap(), original);
    assert!(
        !path
            .with_extension(format!("v{}.backup.json", super::SCHEMA_VERSION))
            .exists()
    );
}

#[test]
fn vrchat_chatbox_upgrade_defaults_off_and_preserves_enabled_on_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    fs::write(&path, br#"{"schema_version":36}"#).unwrap();
    let config = load_config(&path).unwrap();
    let mut value = serde_json::to_value(&config).unwrap();
    assert_eq!(value["schema_version"], super::SCHEMA_VERSION);
    assert_eq!(value["vrchat_chatbox"]["enabled"], false);
    assert_eq!(value["audio"]["output"]["player_audio"]["enabled"], false);
    value["vrchat_chatbox"] = serde_json::json!({ "enabled": true });
    value["audio"]["output"]["player_audio"]["enabled"] = true.into();
    let enabled: AppConfig = serde_json::from_value(value).unwrap();
    super::save_config(&path, &enabled).unwrap();
    assert_eq!(
        serde_json::to_value(load_config(&path).unwrap()).unwrap()["vrchat_chatbox"]["enabled"],
        true
    );
    super::save_config(&path, &config).unwrap();
    assert_eq!(load_config(&path).unwrap(), config);
}

#[test]
fn saved_player_labels_survive_config_save_and_reload_and_stale_selections_are_dropped() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("config.json");
    let mut config = AppConfig::default();
    config.audio.output.player_audio.enabled = true;
    let user = "usr_00000000-0000-4000-8000-000000000007";
    config.audio.output.player_audio.max_visible_players = 8;
    config
        .audio
        .output
        .player_audio
        .selected_user_names
        .insert(user.into(), "Saved player".into());
    config.audio.output.player_audio.source_overrides.insert(
        user.into(),
        crate::config::PlayerSourceOverride {
            chatbox_disabled: true,
            voice_disabled: false,
        },
    );
    super::save_config(&path, &config).unwrap();
    assert_eq!(
        load_config(&path).unwrap().audio.output.player_audio,
        config.audio.output.player_audio
    );
    // The retired whitelist is stripped from raw JSON and rewritten cleanly on disk.
    for legacy_value in [
        serde_json::Value::Null,
        serde_json::json!([]),
        serde_json::json!([user]),
    ] {
        let mut raw = serde_json::to_value(&config).unwrap();
        raw["audio"]["output"]["player_audio"]["selected_tracks"] = legacy_value;
        fs::write(&path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();

        let loaded = load_config(&path).unwrap();
        assert_eq!(
            loaded.audio.output.player_audio,
            config.audio.output.player_audio
        );
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(
            saved["audio"]["output"]["player_audio"]
                .get("selected_tracks")
                .is_none()
        );
    }
}

#[test]
fn legacy_proximity_radius_is_clamped_to_ten_meters() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["audio"]["output"]["player_audio"]["proximity"]["radius_m"] = serde_json::json!(100.0);

    let config = super::migration::config_from_value(&raw).unwrap();

    assert_eq!(config.audio.output.player_audio.proximity.radius_m, 10.0);
}

#[test]
fn legacy_ocr_backend_is_removed_on_load_without_losing_preferences() {
    for backend in ["cloud", "local"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut expected = AppConfig::default();
        expected.ocr.enabled = true;
        expected.ocr.desktop_enabled = true;
        expected.ocr.device = super::OcrDevice::Directml;
        expected.ocr.timeout_seconds = 45;
        let mut raw = serde_json::to_value(&expected).unwrap();
        raw["ocr"]["backend"] = serde_json::json!(backend);
        fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();

        let config = load_config(&path).unwrap();
        assert_eq!(config, expected);
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(saved["ocr"].get("backend").is_none());
        assert_eq!(load_config(&path).unwrap(), config);
    }
}

#[test]
fn whisper_upgrade_is_backed_up_and_preserves_existing_model_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let models = dir.path().join("models/whisper");
    fs::create_dir_all(&models).unwrap();
    let sentinel = models.join("ggml-old.bin");
    fs::write(&sentinel, b"existing model").unwrap();
    let raw = serde_json::json!({
        "schema_version": 28,
        "storage": {"model_directory": models.to_str().unwrap()},
        "asr": {"backend": "local_whisper", "language": "ja",
            "local": {"device": "cpu"}, "cloud_failure_policy": "local"}
    });
    let original = serde_json::to_vec_pretty(&raw).unwrap();
    fs::write(&path, &original).unwrap();
    let config = load_config(&path).unwrap();
    assert_eq!(config.asr.backend, super::QWEN_MANAGED_BACKEND);
    assert_eq!(config.asr.speaker_languages, vec!["ja"]);
    assert_eq!(config.asr.microphone_languages, vec!["ja"]);
    assert_eq!(config.asr.managed_qwen.device, "cpu");
    assert_eq!(
        fs::read(path.with_extension("v28.backup.json")).unwrap(),
        original
    );
    assert_eq!(fs::read(sentinel).unwrap(), b"existing model");
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["schema_version"], super::SCHEMA_VERSION);
    assert!(saved["asr"].get("local").is_none());
    assert!(saved["asr"].get("cloud_failure_policy").is_none());
    assert_eq!(load_config(&path).unwrap(), config);
}

#[test]
fn whisper_upgrade_preserves_original_when_backup_path_is_unusable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let original = br#"{"schema_version":28,"asr":{"backend":"local_whisper"}}"#;
    fs::write(&path, original).unwrap();
    fs::create_dir(path.with_extension("v28.backup.json")).unwrap();
    assert!(load_config(&path).unwrap_err().contains("backup"));
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn default_config_round_trips() {
    let dir = std::env::temp_dir().join(format!("vrcs-config-{}", std::process::id()));
    let path = dir.join("config.json");
    let config = load_config(&path).unwrap();
    assert_eq!(config, AppConfig::default());
    let reloaded = load_config(&path).unwrap();
    assert_eq!(reloaded, config);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_vr_overlay_config_loads_with_backup_and_preserves_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(26);
    raw["vr_overlay"]["headset"]["content_mode"] = serde_json::json!("bilingual");
    raw["vr_overlay"]["wrist"]["content_mode"] = serde_json::json!("bilingual");
    raw["vr_overlay"]["headset"]["width_m"] = serde_json::json!(1.7);
    let original = serde_json::to_string_pretty(&raw).unwrap();
    fs::write(&path, &original).unwrap();

    let config = load_config(&path).unwrap();
    assert_eq!(config.vr_overlay.headset.width_m, 1.7);
    assert_eq!(config.vr_overlay.translation_display, "all_languages");
    assert_eq!(
        fs::read_to_string(path.with_extension("v26.backup.json")).unwrap(),
        original
    );
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(saved["vr_overlay"]["headset"].get("content_mode").is_none());
    assert!(saved["vr_overlay"]["wrist"].get("content_mode").is_none());
    assert_eq!(load_config(&path).unwrap(), config);
}

#[test]
fn legacy_ocr_wrist_position_is_copied_and_saved_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["ocr"].as_object_mut().unwrap().remove("wrist");
    raw["vr_overlay"]["wrist"]["hand"] = serde_json::json!("right");
    raw["vr_overlay"]["wrist"]["width_m"] = serde_json::json!(0.46);
    raw["vr_overlay"]["wrist"]["offset_x_m"] = serde_json::json!(0.12);
    raw["vr_overlay"]["wrist"]["font_size_px"] = serde_json::json!(60);
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();

    let config = load_config(&path).unwrap();
    let mut saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["ocr"]["wrist"]["hand"], "right");
    assert!((saved["ocr"]["wrist"]["width_m"].as_f64().unwrap() - 0.46).abs() < 1e-6);
    assert!((saved["ocr"]["wrist"]["offset_x_m"].as_f64().unwrap() - 0.12).abs() < 1e-6);
    assert_eq!(saved["ocr"]["wrist"]["font_size_px"], 32);

    saved["vr_overlay"]["wrist"]["width_m"] = serde_json::json!(0.7);
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let reloaded = load_config(&path).unwrap();
    let saved_wrist: super::VrOcrWristConfig =
        serde_json::from_value(saved["ocr"]["wrist"].clone()).unwrap();
    assert_eq!(reloaded.ocr.wrist.as_ref(), Some(&saved_wrist));
    assert_eq!(reloaded.ocr.wrist, config.ocr.wrist);
}

#[test]
fn v30_upgrade_backs_up_and_persists_independent_vision_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(30);
    raw.as_object_mut().unwrap().remove("vision");
    raw["features"]
        .as_object_mut()
        .unwrap()
        .remove("visual_question_answering");
    raw["ocr"]["wrist"]["offset_x_m"] = serde_json::json!(0.2);
    let original = serde_json::to_vec(&raw).unwrap();
    fs::write(&path, &original).unwrap();
    let config = load_config(&path).unwrap();
    assert_eq!(
        fs::read(path.with_extension("v30.backup.json")).unwrap(),
        original
    );
    assert_eq!(config.vision.wrist, config.ocr.wrist);
    assert!(!config.vision.enabled);
    assert!(!config.features.visual_question_answering);
    assert_eq!(load_config(&path).unwrap(), config);
}

#[test]
fn vision_wrist_is_initialized_and_persisted_only_once() {
    for missing in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
        if missing {
            raw["vision"].as_object_mut().unwrap().remove("wrist");
        } else {
            raw["vision"]["wrist"] = serde_json::Value::Null;
        }
        raw["ocr"]["wrist"]["offset_x_m"] = serde_json::json!(0.2);
        fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
        let config = load_config(&path).unwrap();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(config.vision.wrist, config.ocr.wrist);
        assert!(saved["vision"]["wrist"].is_object());
        saved["ocr"]["wrist"]["offset_x_m"] = serde_json::json!(0.3);
        fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(
            load_config(&path).unwrap().vision.wrist,
            config.vision.wrist
        );
    }
}

#[test]
fn null_ocr_wrist_config_is_initialized_on_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["ocr"]["wrist"] = serde_json::Value::Null;
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    load_config(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(saved["ocr"]["wrist"].is_object());
}

#[test]
fn v45_migrates_to_v46_with_vrchat_context_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(45);
    raw.as_object_mut().unwrap().remove("vrchat_context");
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let migrated = load_config(&path).unwrap();
    assert_eq!(migrated.schema_version, super::SCHEMA_VERSION);
    assert!(!migrated.vrchat_context.include_in_asr_context);
    assert!(!migrated.vrchat_context.include_in_translation_context);
    assert!(migrated.vrchat_context.include_world_name);
    assert!(!migrated.osc.inbound.enabled);
    assert_eq!(migrated.osc.inbound.port, 9002);
}

#[test]
fn retired_wrist_menu_fields_are_removed_on_load_and_persisted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["vr_overlay"]["wrist_menu"] = serde_json::json!({
        "enabled": true,
        "hand": "right",
        "wrap_angle_deg": 0.0,
        "axial_offset_m": 0.18,
        "radius_m": 0.06,
        "width_m": 0.25
    });
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();

    let config = load_config(&path).unwrap();
    assert!(config.vr_overlay.wrist_menu.enabled);
    assert_eq!(config.vr_overlay.wrist_menu.hand, "right");
    assert_eq!(config.vr_overlay.wrist_menu.width_m, 0.25);
    assert_eq!(config.vr_overlay.wrist_menu.offset_x_m, 0.0);
    assert_eq!(config.vr_overlay.wrist_menu.offset_y_m, 0.06);
    assert_eq!(config.vr_overlay.wrist_menu.offset_z_m, 0.18);
    assert_eq!(config.vr_overlay.wrist_menu.pitch_deg, -90.0);
    assert_eq!(config.vr_overlay.wrist_menu.yaw_deg, 0.0);
    assert_eq!(config.vr_overlay.wrist_menu.roll_deg, 0.0);

    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let wrist_menu = saved["vr_overlay"]["wrist_menu"].as_object().unwrap();
    for field in ["wrap_angle_deg", "axial_offset_m", "radius_m"] {
        assert!(!wrist_menu.contains_key(field), "{field}");
    }
    assert_eq!(wrist_menu["enabled"], true);
    assert_eq!(wrist_menu["hand"], "right");
    assert_eq!(wrist_menu["width_m"], 0.25);
    assert_eq!(load_config(&path).unwrap(), config);
}

#[test]
fn inline_local_glossary_entries_are_extracted_to_glossaries_dir_on_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["glossary"]["sources"] = serde_json::json!([{
        "id": "local-1",
        "type": "local",
        "name": "Local",
        "enabled": true,
        "entries": [{
            "source": "VRChat",
            "target": "VRChat",
            "category": "game",
            "case_sensitive": true
        }]
    }]);
    fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();

    let config = load_config(&path).unwrap();
    assert_eq!(config.glossary.sources.len(), 1);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(saved["glossary"]["sources"][0].get("entries").is_none());

    let extracted: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("glossaries/local-1.json")).unwrap())
            .unwrap();
    assert_eq!(extracted["version"], 1);
    assert_eq!(extracted["entries"][0]["source"], "VRChat");
}
