use super::migration::config_from_value;
use super::*;
use crate::providers::{
    self, CAPABILITY_SPEECH_TO_TEXT, CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION,
    DEEPSEEK_PROVIDER, GROQ_PROVIDER, LM_STUDIO_PROVIDER, OLLAMA_PROVIDER,
    OPENAI_COMPATIBLE_PROVIDER, OPENROUTER_PROVIDER, SERVICE_FUN_ASR_REALTIME,
    SERVICE_GROQ_TRANSCRIPTION, SERVICE_OPENAI_REALTIME, SERVICE_QWEN_REALTIME,
};

#[test]
fn v42_source_policy_upgrade_preserves_device_keys_and_saved_player_preferences() {
    let user = "usr_00000000-0000-4000-8000-000000000007";
    for selected_tracks in [serde_json::json!([]), serde_json::json!([user])] {
        let raw = serde_json::json!({
            "schema_version": 42,
            "audio": {
                "output": {
                    "mode": "system",
                    "device_id": 10,
                    "device_key": "pipewire:output:saved-device",
                    "player_audio": {
                        "enabled": true,
                        "selected_tracks": selected_tracks,
                        "selected_user_names": { (user): "Saved player" },
                        "max_visible_players": 8,
                        "proximity": { "enabled": true, "radius_m": 5.0 }
                    }
                },
                "microphone": {
                    "mode": "device",
                    "device_id": 20,
                    "device_key": "pipewire:input:saved-device"
                }
            }
        });

        let config = config_from_value(&raw).unwrap();

        assert_eq!(config.schema_version, SCHEMA_VERSION);
        assert_eq!(config.audio.output.device_id, Some(10));
        assert_eq!(
            config.audio.output.device_key.as_deref(),
            Some("pipewire:output:saved-device")
        );
        assert_eq!(config.audio.microphone.device_id, Some(20));
        assert_eq!(
            config.audio.microphone.device_key.as_deref(),
            Some("pipewire:input:saved-device")
        );
        let players = &config.audio.output.player_audio;
        assert!(players.enabled);
        assert_eq!(players.selected_user_names[user], "Saved player");
        assert_eq!(players.max_visible_players, 8);
        assert!(players.proximity.enabled);
        assert_eq!(players.proximity.radius_m, 5.0);
        assert_eq!(players.source_mode, "allowlist");
        assert!(players.source_overrides.is_empty());
        let saved = serde_json::to_value(&config).unwrap();
        assert!(
            saved["audio"]["output"]["player_audio"]
                .get("selected_tracks")
                .is_none()
        );
        assert_eq!(config_from_value(&saved).unwrap(), config);
    }
}

#[test]
fn retired_microphone_speaker_filter_keys_are_ignored_on_upgrade() {
    for version in [35_u32, 44] {
        let raw = serde_json::json!({
            "schema_version": version,
            "features": {
                "microphone_speaker_filter": true,
                "glossary": false
            },
            "audio": {
                "microphone": {
                    "speaker_filter_enabled": true,
                    "mode": "device",
                    "device_id": 3,
                    "trigger_threshold_dbfs": -42.0
                }
            }
        });
        let migrated = config_from_value(&raw).unwrap();
        assert_eq!(migrated.schema_version, SCHEMA_VERSION);
        assert!(!migrated.features.glossary);
        assert_eq!(migrated.audio.microphone.mode, "device");
        assert_eq!(migrated.audio.microphone.device_id, Some(3));
        assert_eq!(migrated.audio.microphone.trigger_threshold_dbfs, -42.0);
        let saved = serde_json::to_value(&migrated).unwrap();
        assert!(saved["features"].get("microphone_speaker_filter").is_none());
        assert!(
            saved["audio"]["microphone"]
                .get("speaker_filter_enabled")
                .is_none()
        );
        assert_eq!(config_from_value(&saved).unwrap(), migrated);
    }
}

#[test]
fn v39_translation_default_inherits_text_default_and_round_trips() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = 39.into();
    raw["model_defaults"]["text"] = serde_json::json!({
        "backend": "api",
        "profile_id": "shared",
        "model": "legacy-default"
    });
    raw["model_defaults"]
        .as_object_mut()
        .unwrap()
        .remove("translation");

    let migrated = config_from_value(&raw).unwrap();

    assert_eq!(
        migrated.model_defaults.translation,
        migrated.model_defaults.text
    );
    let saved = serde_json::to_value(&migrated).unwrap();
    assert_eq!(saved["schema_version"], SCHEMA_VERSION);
    assert_eq!(
        saved["model_defaults"]["translation"],
        saved["model_defaults"]["text"]
    );
    assert_eq!(config_from_value(&saved).unwrap(), migrated);
}

#[test]
fn legacy_osc_gate_disables_osc_output_and_drops_retired_keys() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = 35.into();
    raw["features"]["osc_chatbox"] = false.into();
    raw["features"]["microphone_speaker_filter"] = true.into();
    raw["osc"]["enabled"] = true.into();
    raw["audio"]["microphone"]["speaker_filter_enabled"] = true.into();
    let migrated = config_from_value(&raw).unwrap();
    let saved = serde_json::to_value(&migrated).unwrap();
    assert!(saved["features"].get("microphone_speaker_filter").is_none());
    assert!(saved["features"].get("osc_chatbox").is_none());
    assert!(
        saved["audio"]["microphone"]
            .get("speaker_filter_enabled")
            .is_none()
    );
    assert!(!migrated.osc.enabled);
    assert_eq!(config_from_value(&saved).unwrap(), migrated);
}

#[test]
fn mimo_recognition_defaults_are_backfilled_without_overwriting_saved_models() {
    let mut raw = serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "asr": {"service_settings": {}}
    });
    let config = config_from_value(&raw).unwrap();
    let service = crate::providers::SERVICE_MIMO_TRANSCRIPTION;
    assert_eq!(config.asr.service_settings[service].model, "mimo-v2.5-asr");
    raw["asr"]["service_settings"][service] = serde_json::json!({"model": "mimo-future-asr"});
    let config = config_from_value(&raw).unwrap();
    assert_eq!(
        config.asr.service_settings[service].model,
        "mimo-future-asr"
    );
}

#[test]
fn recent_text_preferences_default_on_and_preserve_saved_choices() {
    let defaults = AppConfig::default();
    assert!(defaults.translation.prompt.context_enabled);
    assert!(defaults.vr_overlay.headset.show_partials);
    assert!(defaults.vr_overlay.headset.show_translation_partials);
    assert!(defaults.vr_overlay.wrist.show_partials);
    assert!(defaults.vr_overlay.wrist.show_translation_partials);

    for version in [33, SCHEMA_VERSION] {
        for saved in [None, Some(false), Some(true)] {
            let mut raw = serde_json::json!({
                "schema_version": version,
                "translation": {"prompt": {}},
                "vr_overlay": {"headset": {}, "wrist": {}}
            });
            if let Some(enabled) = saved {
                raw["translation"]["prompt"]["context_enabled"] = enabled.into();
                for surface in ["headset", "wrist"] {
                    raw["vr_overlay"][surface]["show_partials"] = enabled.into();
                    raw["vr_overlay"][surface]["show_translation_partials"] = enabled.into();
                }
            }
            let config = config_from_value(&raw).unwrap();
            let expected = saved.unwrap_or(true);
            assert_eq!(config.translation.prompt.context_enabled, expected);
            assert_eq!(config.vr_overlay.headset.show_partials, expected);
            assert_eq!(
                config.vr_overlay.headset.show_translation_partials,
                expected
            );
            assert_eq!(config.vr_overlay.wrist.show_partials, expected);
            assert_eq!(config.vr_overlay.wrist.show_translation_partials, expected);
            let restored = config_from_value(&serde_json::to_value(&config).unwrap()).unwrap();
            assert_eq!(restored, config);
        }
    }
}

#[test]
fn retired_mute_toast_preference_is_ignored_without_changing_mute_sync() {
    for enabled in [false, true] {
        let config = config_from_value(&serde_json::json!({
            "schema_version": SCHEMA_VERSION,
            "osc": {
                "enabled": true, "port": 9001,
                "mute_status_toast_enabled": enabled,
                "mute_sync_enabled": enabled
            }
        }))
        .unwrap();
        assert!(config.osc.enabled);
        assert_eq!(config.osc.port, 9001);
        assert_eq!(config.osc.mute_sync_enabled, enabled);
        assert!(
            serde_json::to_value(config).unwrap()["osc"]
                .get("mute_status_toast_enabled")
                .is_none()
        );
    }
}

#[test]
fn v33_conversation_titles_default_off_without_changing_existing_settings() {
    let original = AppConfig::default();
    let mut raw = serde_json::to_value(&original).unwrap();
    raw["schema_version"] = serde_json::json!(33);
    raw.as_object_mut().unwrap().remove("conversation_titles");
    let migrated = config_from_value(&raw).unwrap();
    assert_eq!(migrated, original);
    assert!(!migrated.conversation_titles.auto_generate);
    assert_eq!(
        config_from_value(&serde_json::to_value(&migrated).unwrap()).unwrap(),
        migrated
    );
}

#[test]
fn feature_switches_default_on_when_upgrading_v29() {
    let raw = serde_json::json!({"schema_version": 29});
    let config = config_from_value(&raw).unwrap();
    let value = serde_json::to_value(config).unwrap();
    assert_eq!(value["schema_version"], SCHEMA_VERSION);
    assert_eq!(value["features"]["visual_question_answering"], false);
    assert!(value["features"].get("microphone_speaker_filter").is_none());
    assert_eq!(value["vision"]["enabled"], false);
    for key in [
        "glossary",
        "learning",
        "anki",
        "vrcx",
        "ocr",
        "vr_overlay",
        "external_api",
        "mcp",
    ] {
        assert_eq!(value["features"][key], true, "{key}");
    }
}

#[test]
fn v31_vision_modes_preserve_old_preferences_and_shared_settings() {
    for enabled in [false, true] {
        let mut original = AppConfig::default();
        original.vision.use_default_model = false;
        original.features.visual_question_answering = true;
        original.vision.enabled = enabled;
        original.vision.model = "image-model".into();
        original.vision.profile_id = Some("images".into());
        original.asr.api_profiles.push(ApiProfile {
            id: "images".into(),
            name: "Images".into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("http://127.0.0.1:1234/v1".into()),
            enabled_capabilities: vec![providers::CAPABILITY_IMAGE_UNDERSTANDING.into()],
            auth_mode: ApiAuthMode::None,
            ..Default::default()
        });
        original.vision.system_prompt = "Existing instructions".into();
        original.vision.wrist.as_mut().unwrap().offset_x_m = 0.2;
        let mut raw = serde_json::to_value(&original).unwrap();
        raw["schema_version"] = serde_json::json!(31);
        let vision = raw["vision"].as_object_mut().unwrap();
        for field in ["vr_enabled", "desktop_enabled", "desktop_shortcut"] {
            vision.remove(field);
        }
        let migrated = config_from_value(&raw).unwrap();
        assert_eq!(migrated, original);
        assert!(migrated.vision.vr_enabled);
        assert!(!migrated.vision.desktop_enabled);
        assert_eq!(migrated.vision.desktop_shortcut, "Ctrl+Alt+V");
        assert_eq!(apply_feature_gates(&migrated).vision.enabled, enabled);
        let saved = serde_json::to_value(&migrated).unwrap();
        assert_eq!(config_from_value(&saved).unwrap(), migrated);
    }
}

#[test]
fn v30_vision_migration_preserves_ocr_and_copies_its_wrist() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(30);
    raw.as_object_mut().unwrap().remove("vision");
    raw["features"]
        .as_object_mut()
        .unwrap()
        .remove("visual_question_answering");
    raw["ocr"]["enabled"] = serde_json::json!(true);
    raw["ocr"]["shortcut"] = serde_json::json!("Ctrl+Alt+P");
    raw["ocr"]["wrist"]["offset_x_m"] = serde_json::json!(0.2);
    let ocr: super::VrOcrConfig = serde_json::from_value(raw["ocr"].clone()).unwrap();
    let config = config_from_value(&raw).unwrap();
    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(!config.features.visual_question_answering);
    assert!(!config.vision.enabled);
    assert_eq!(config.vision.profile_id, None);
    assert!(config.vision.model.is_empty());
    assert_eq!(config.vision.wrist, config.ocr.wrist);
    assert_eq!(config.ocr, ocr);
    let round_trip = config_from_value(&serde_json::to_value(&config).unwrap()).unwrap();
    assert_eq!(round_trip, config);
}

#[test]
fn vision_wrist_defaults_when_old_ocr_has_no_layout() {
    let config = config_from_value(&serde_json::json!({"schema_version": 30})).unwrap();
    assert_eq!(config.vision.wrist, Some(VrOcrWristConfig::default()));
}

#[test]
fn feature_switches_preserve_explicit_off_and_default_missing_fields() {
    let raw =
        serde_json::json!({"schema_version": 29, "features": {"learning": false, "ocr": false}});
    let config = config_from_value(&raw).unwrap();
    let value = serde_json::to_value(&config).unwrap();
    assert_eq!(value["features"]["learning"], false);
    assert_eq!(value["features"]["ocr"], false);
    assert_eq!(value["features"]["vr_overlay"], true);
    assert_eq!(config_from_value(&value).unwrap(), config);
}

#[test]
fn removed_whisper_migrates_to_qwen_without_changing_storage_or_language() {
    for device in ["cpu", "auto", "cuda", "vulkan"] {
        let raw = serde_json::json!({
            "schema_version": 28,
            "storage": {"model_directory": "custom/models"},
            "asr": {
                "backend": "local_whisper", "language": "ja",
                "active_profile_id": "old-profile",
                "local": {"model": "small", "device": device, "compute_type": "int8"},
                "cloud_failure_policy": "local"
            }
        });
        let migrated = config_from_value(&raw).unwrap();
        assert_eq!(migrated.asr.backend, QWEN_MANAGED_BACKEND);
        assert_eq!(migrated.asr.active_profile_id, None);
        assert_eq!(migrated.asr.speaker_languages, vec!["ja"]);
        assert_eq!(migrated.asr.microphone_languages, vec!["ja"]);
        assert_eq!(migrated.storage.model_directory, "custom/models");
        assert_eq!(
            migrated.asr.managed_qwen.device,
            if device == "cpu" { "cpu" } else { "auto" }
        );
        let saved = serde_json::to_value(&migrated).unwrap();
        assert!(saved["asr"].get("local").is_none());
        assert!(saved["asr"].get("cloud_failure_policy").is_none());
        assert_eq!(config_from_value(&saved).unwrap(), migrated);
    }
}

#[test]
fn removed_whisper_migration_preserves_existing_qwen_and_legacy_default_directory() {
    let raw = serde_json::json!({
        "schema_version": 28,
        "asr": {"backend": "local_whisper", "local": {"device": "cpu"},
                "managed_qwen": {"package_id": "qwen3-asr-0.6b-q8_0", "device": "gpu"}}
    });
    let migrated = config_from_value(&raw).unwrap();
    assert_eq!(migrated.asr.managed_qwen.device, "gpu");
    assert_eq!(migrated.storage.model_directory, "models/whisper");
    assert_eq!(AppConfig::default().storage.model_directory, "models/asr");
}

#[test]
fn removed_whisper_backend_is_rejected_in_current_settings() {
    let mut config = AppConfig::default();
    config.asr.backend = "local_whisper".into();
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("Unsupported recognition backend")
    );
}

#[test]
fn ocr_master_switch_preserves_existing_config_and_round_trips() {
    let raw = serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "ocr": {"enabled": true, "desktop_enabled": true}
    });
    let mut config = config_from_value(&raw).unwrap();
    assert!(config.ocr.master_enabled);
    assert!(config.ocr.enabled);
    assert!(config.ocr.desktop_enabled);

    config.ocr.master_enabled = false;
    let saved = serde_json::to_value(&config).unwrap();
    assert_eq!(saved["ocr"]["master_enabled"], false);
    assert_eq!(config_from_value(&saved).unwrap(), config);
}

#[test]
fn legacy_ocr_moves_to_root_without_losing_vr_settings() {
    let raw = serde_json::json!({
        "schema_version": 27,
        "vr_overlay": {"ocr": {
            "enabled": true, "backend": "local", "display_mode": "stereo",
            "timeout_seconds": 45, "region_fraction": 0.8,
            "targets": [{"target_language": "ja", "profile_id": null, "model": "", "thinking_enabled": false}]
        }}
    });
    let migrated = config_from_value(&raw).unwrap();
    let saved = serde_json::to_value(&migrated).unwrap();
    assert_eq!(saved["schema_version"], SCHEMA_VERSION);
    assert_eq!(saved["ocr"]["master_enabled"], true);
    assert_eq!(saved["ocr"]["enabled"], true);
    assert_eq!(saved["ocr"]["desktop_enabled"], false);
    assert_eq!(saved["ocr"]["shortcut"], "Ctrl+Alt+O");
    assert!(saved["ocr"].get("backend").is_none());
    assert_eq!(saved["ocr"]["display_mode"], "stereo");
    assert_eq!(saved["ocr"]["timeout_seconds"], 45);
    assert_eq!(saved["ocr"]["targets"][0]["target_language"], "ja");
    assert!(saved["vr_overlay"].get("ocr").is_none());
}

#[test]
fn existing_config_gets_translation_settings_without_changing_recognition() {
    let mut before = AppConfig::default();
    before.asr.backend = SERVICE_OPENAI_REALTIME.into();
    before
        .asr
        .service_settings
        .remove(providers::SERVICE_OPENAI_REALTIME_TRANSLATE);
    let after = config_from_value(&serde_json::to_value(&before).unwrap()).unwrap();
    assert_eq!(after.asr.backend, before.asr.backend);
    assert_eq!(after.asr.active_profile_id, before.asr.active_profile_id);
    assert_eq!(after.translation, before.translation);
    assert_eq!(
        after.asr.service_settings[SERVICE_OPENAI_REALTIME],
        before.asr.service_settings[SERVICE_OPENAI_REALTIME]
    );
    assert_eq!(
        after.asr.service_settings[providers::SERVICE_OPENAI_REALTIME_TRANSLATE].model,
        "gpt-realtime-translate"
    );
}

#[test]
fn schema_v3_without_model_directory_uses_the_default() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 3
    }))
    .unwrap();

    assert_eq!(config.storage.model_directory, "models/whisper");
    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.asr.backend, QWEN_MANAGED_BACKEND);
}

#[test]
fn schema_v26_migrates_whisper_to_managed_qwen() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(26);
    raw["asr"].as_object_mut().unwrap().remove("managed_qwen");
    raw["asr"]["backend"] = serde_json::json!("local_whisper");
    raw["asr"]["local"]["model"] = serde_json::json!("tiny");

    let config = config_from_value(&raw).unwrap();
    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.asr.backend, QWEN_MANAGED_BACKEND);
    assert_eq!(config.asr.managed_qwen.package_id, "qwen3-asr-0.6b-q8_0");
    assert_eq!(config.asr.managed_qwen.device, "auto");
}

#[test]
fn legacy_vr_overlay_content_modes_do_not_block_config_loading() {
    for version in 23..=SCHEMA_VERSION {
        for display in [None, Some("preferred_only"), Some("all_languages")] {
            let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
            raw["schema_version"] = serde_json::json!(version);
            raw.as_object_mut().unwrap().remove("ocr");
            raw["vr_overlay"]["headset"]["content_mode"] = serde_json::json!("bilingual");
            raw["vr_overlay"]["wrist"]["content_mode"] = serde_json::json!("translation");
            raw["vr_overlay"]["headset"]["width_m"] = serde_json::json!(1.7);
            raw["vr_overlay"]["ocr"]["enabled"] = serde_json::json!(true);
            if let Some(display) = display {
                raw["vr_overlay"]["translation_display"] = serde_json::json!(display);
            } else {
                raw["vr_overlay"]
                    .as_object_mut()
                    .unwrap()
                    .remove("translation_display");
            }

            let config = config_from_value(&raw).unwrap();
            assert_eq!(config.schema_version, SCHEMA_VERSION);
            assert_eq!(
                config.vr_overlay.translation_display,
                display.unwrap_or("all_languages")
            );
            assert_eq!(config.vr_overlay.headset.width_m, 1.7);
            assert!(config.ocr.enabled);
            let saved = serde_json::to_value(&config).unwrap();
            assert!(saved["vr_overlay"]["headset"].get("content_mode").is_none());
            assert!(saved["vr_overlay"]["wrist"].get("content_mode").is_none());
            assert_eq!(config_from_value(&saved).unwrap(), config);
        }
    }
}

#[test]
fn legacy_vr_overlay_cleanup_keeps_unknown_field_validation() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["vr_overlay"]["headset"]["content_mode"] = serde_json::json!("bilingual");
    raw["vr_overlay"]["headset"]["unrecognized_setting"] = serde_json::json!(true);
    let error = config_from_value(&raw).unwrap_err();
    assert!(error.contains("unrecognized_setting"), "{error}");
}

#[test]
fn schema_v4_without_feature_switches_keeps_existing_features_enabled() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 4
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(config.anki.enabled);
    assert!(config.dictionary.selection_lookup_enabled);
}

#[test]
fn migrates_v1_layout() {
    let raw = serde_json::json!({
        "host": "127.0.0.1",
        "port": 9000,
        "database_path": "data/custom.db",
        "subtitle_history_limit": 100,
        "audio_device_id": 3,
        "microphone_device_id": 7,
        "vrchat_only": false,
        "asr": {"model": "tiny", "language": "ja"}
    });
    let config = config_from_value(&raw).unwrap();
    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.server.port, 9000);
    assert_eq!(config.storage.database_path, "data/custom.db");
    assert_eq!(config.storage.model_directory, "models/whisper");
    assert_eq!(config.storage.subtitle_history_max_bytes, 512 * 1024 * 1024);
    assert_eq!(config.audio.output.device_id, Some(3));
    assert_eq!(config.audio.microphone.mode, "device");
    assert_eq!(config.audio.microphone.device_id, Some(7));
    assert_eq!(config.asr.managed_qwen.package_id, "qwen3-asr-0.6b-q8_0");
    assert_eq!(config.asr.speaker_languages, vec!["ja"]);
    assert_eq!(config.asr.microphone_languages, vec!["ja"]);
    assert_eq!(config.asr.managed_qwen.device, "auto");
}

#[test]
fn v47_recognition_language_and_presets_migrate_to_preferred_languages() {
    let raw = serde_json::json!({
        "schema_version": 47,
        "asr": {"language": "zh"},
        "language_presets": [
            {
                "id": "c7c4556a-dd7a-47d1-85f8-d4ce9bda3a96",
                "name": "Auto",
                "recognition_language": "auto",
                "translation_mode": "disabled",
                "speaker_targets": [{"target_language": "en"}],
                "microphone_targets": [{"target_language": "ja"}],
                "osc_translation_strategy": "preferred_only"
            },
            {
                "id": "d7c4556a-dd7a-47d1-85f8-d4ce9bda3a97",
                "name": "Japanese",
                "recognition_language": "ja",
                "translation_mode": "disabled",
                "speaker_targets": [{"target_language": "en"}],
                "microphone_targets": [{"target_language": "ja"}],
                "osc_translation_strategy": "preferred_only"
            }
        ]
    });
    let migrated = config_from_value(&raw).unwrap();
    assert_eq!(migrated.schema_version, SCHEMA_VERSION);
    assert_eq!(migrated.asr.speaker_languages, vec!["zh"]);
    assert_eq!(migrated.asr.microphone_languages, vec!["zh"]);
    assert!(
        migrated.language_presets[0]
            .speaker_recognition_languages
            .is_empty()
    );
    assert!(
        migrated.language_presets[0]
            .microphone_recognition_languages
            .is_empty()
    );
    assert_eq!(
        migrated.language_presets[1].speaker_recognition_languages,
        vec!["ja"]
    );
    assert_eq!(
        migrated.language_presets[1].microphone_recognition_languages,
        vec!["ja"]
    );

    let v48_raw = serde_json::json!({
        "schema_version": 48,
        "asr": {"preferred_languages": ["zh", "ja"]},
        "language_presets": [{
            "id": "e7c4556a-dd7a-47d1-85f8-d4ce9bda3a98",
            "name": "Bilingual",
            "recognition_languages": ["en", "ko"],
            "translation_mode": "disabled",
            "speaker_targets": [{"target_language": "en"}],
            "microphone_targets": [{"target_language": "ja"}],
            "osc_translation_strategy": "preferred_only"
        }]
    });
    let migrated_v48 = config_from_value(&v48_raw).unwrap();
    assert_eq!(migrated_v48.schema_version, SCHEMA_VERSION);
    assert_eq!(migrated_v48.asr.speaker_languages, vec!["zh", "ja"]);
    assert_eq!(migrated_v48.asr.microphone_languages, vec!["zh", "ja"]);
    assert_eq!(
        migrated_v48.language_presets[0].speaker_recognition_languages,
        vec!["en", "ko"]
    );
    assert_eq!(
        migrated_v48.language_presets[0].microphone_recognition_languages,
        vec!["en", "ko"]
    );
}

#[test]
fn migration_resolves_port_collision() {
    let raw = serde_json::json!({"port": 8765});
    let config = config_from_value(&raw).unwrap();
    assert_eq!(config.server.port, 8766);
}

#[test]
fn rejects_invalid_vad_during_migration() {
    let raw = serde_json::json!({
        "schema_version": 4,
        "vad": {"silence_seconds": 5.0}
    });
    assert!(config_from_value(&raw).is_err());
}

#[test]
fn migrates_v11_profile_transport_defaults() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(11);
    raw["asr"]["api_profiles"] = serde_json::json!([{
        "id": "compatible",
        "name": "Compatible",
        "provider": "openai_compatible",
        "base_url": "https://example.com/v1",
        "purpose": "llm"
    }]);
    let config = config_from_value(&raw).unwrap();
    let profile = &config.asr.api_profiles[0];
    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(profile.auth_mode, ApiAuthMode::Bearer);
    assert!(!profile.is_local);
    assert_eq!(profile.timeout_ms, 8_000);
    assert!(profile.headers.is_empty());
}

#[test]
fn migrates_v15_compatible_profiles_to_independent_brands() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(15);
    raw["asr"]["api_profiles"] = serde_json::json!([
        {
            "id": "deepseek",
            "name": "DeepSeek",
            "provider": "openai_compatible",
            "base_url": "https://api.deepseek.com/v1/",
            "purpose": "llm"
        },
        {
            "id": "groq",
            "name": "Groq",
            "provider": "openai_compatible",
            "preset_id": "groq",
            "base_url": "https://example.com/v1",
            "purpose": "llm"
        },
        {
            "id": "openrouter",
            "name": "OpenRouter",
            "provider": "openai_compatible",
            "base_url": "https://openrouter.ai/api/v1",
            "purpose": "llm"
        },
        {
            "id": "custom",
            "name": "Custom",
            "provider": "openai_compatible",
            "base_url": "https://example.com/v1",
            "purpose": "llm"
        },
        {
            "id": "lm-studio",
            "name": "LM Studio",
            "provider": "openai_compatible",
            "base_url": "http://localhost:1234/v1/",
            "purpose": "llm"
        },
        {
            "id": "ollama",
            "name": "Ollama",
            "provider": "openai_compatible",
            "base_url": "http://127.0.0.1:11434/v1",
            "purpose": "llm"
        }
    ]);

    let config = config_from_value(&raw).unwrap();

    assert_eq!(config.asr.api_profiles[0].provider, DEEPSEEK_PROVIDER);
    assert_eq!(config.asr.api_profiles[1].provider, GROQ_PROVIDER);
    assert_eq!(config.asr.api_profiles[2].provider, OPENROUTER_PROVIDER);
    assert_eq!(
        config.asr.api_profiles[3].provider,
        OPENAI_COMPATIBLE_PROVIDER
    );
    for (profile, provider) in config.asr.api_profiles[4..]
        .iter()
        .zip([LM_STUDIO_PROVIDER, OLLAMA_PROVIDER])
    {
        assert_eq!(profile.provider, provider);
        assert_eq!(profile.auth_mode, ApiAuthMode::None);
        assert!(profile.is_local);
    }
    let groq = &config.asr.api_profiles[1];
    assert_eq!(groq.id, "groq");
    assert_eq!(
        groq.enabled_capabilities,
        [CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION]
    );
    assert!(
        !groq
            .enabled_capabilities
            .iter()
            .any(|capability| capability == CAPABILITY_SPEECH_TO_TEXT)
    );
}

#[test]
fn current_schema_profile_ignores_stale_preset_id_field() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(SCHEMA_VERSION);
    raw["asr"]["api_profiles"] = serde_json::json!([
        {
            "id": "custom-legacy",
            "name": "Custom Legacy",
            "provider": OPENAI_COMPATIBLE_PROVIDER,
            "base_url": "https://example.com/v1",
            "enabled_capabilities": [CAPABILITY_TEXT_GENERATION],
            "preset_id": "custom"
        }
    ]);

    let config = config_from_value(&raw).unwrap();
    assert_eq!(config.asr.api_profiles.len(), 1);
    assert_eq!(config.asr.api_profiles[0].id, "custom-legacy");
    assert_eq!(
        config.asr.api_profiles[0].provider,
        OPENAI_COMPATIBLE_PROVIDER
    );
    let serialized = serde_json::to_value(&config.asr.api_profiles[0]).unwrap();
    assert!(serialized.get("preset_id").is_none());
}

#[test]
fn migrates_v21_with_complete_vr_overlay_defaults() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(21);
    raw.as_object_mut().unwrap().remove("vr_overlay");

    let config = config_from_value(&raw).unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.vr_overlay, VrOverlayConfig::default());
    assert!(config.vr_overlay.headset.enabled);
    assert!(config.vr_overlay.wrist.enabled);
}

#[test]
fn migrates_v20_without_independent_microphone_translation_switch() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(20);
    raw["translation"]["mode"] = serde_json::json!("disabled");
    raw["translation"]["translate_microphone"] = serde_json::json!(true);

    let config = config_from_value(&raw).unwrap();
    let migrated = serde_json::to_value(config).unwrap();

    assert_eq!(
        migrated["schema_version"],
        serde_json::json!(SCHEMA_VERSION)
    );
    assert_eq!(
        migrated["translation"]["mode"],
        serde_json::json!("disabled")
    );
    assert!(
        migrated["translation"]
            .get("translate_microphone")
            .is_none()
    );
}

#[test]
fn migrates_v18_history_count_to_storage_quota() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(18);
    raw["storage"]
        .as_object_mut()
        .unwrap()
        .remove("subtitle_history_max_bytes");
    raw["storage"]["subtitle_history_limit"] = serde_json::json!(500);

    let config = config_from_value(&raw).unwrap();
    let migrated = serde_json::to_value(config).unwrap();

    assert_eq!(
        migrated["schema_version"],
        serde_json::json!(SCHEMA_VERSION)
    );
    assert_eq!(
        migrated["storage"]["subtitle_history_max_bytes"],
        serde_json::json!(512_u64 * 1024 * 1024)
    );
    assert!(migrated["storage"].get("subtitle_history_limit").is_none());
}

#[test]
fn migrates_v17_glossary_fields_to_ordered_sources() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(17);
    raw["translation"]["prompt"]["glossary"] = serde_json::json!([{
        "source": "VRChat",
        "target": "VRChat",
        "category": "game",
        "case_sensitive": false
    }]);
    raw["translation"]["prompt"]["glossary_source_url"] =
        serde_json::json!("https://example.com/glossary.json");

    let config = config_from_value(&raw).unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.glossary.sources.len(), 2);
    assert!(matches!(
        &config.glossary.sources[0],
        GlossarySource::Local { id, name, enabled: true }
            if id == "legacy-local" && name == "Local glossary"
    ));
    assert!(matches!(
        &config.glossary.sources[1],
        GlossarySource::Subscription {
            id,
            url,
            display_name: None,
            enabled: true
        } if id == "legacy-subscription" && url == "https://example.com/glossary.json"
    ));
    let migrated = serde_json::to_value(config).unwrap();
    let prompt = &migrated["translation"]["prompt"];
    assert!(prompt.get("glossary").is_none());
    assert!(prompt.get("glossary_source_url").is_none());
    assert!(prompt.get("glossary_sources").is_none());
    assert_eq!(migrated["glossary"]["sources"].as_array().unwrap().len(), 2);
}

#[test]
fn older_migrations_apply_the_glossary_source_backfill() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 12,
        "translation": {
            "prompt": {
                "glossary": [{"source": "Udon"}],
                "glossary_source_url": "https://example.com/remote.json"
            }
        }
    }))
    .unwrap();

    assert_eq!(config.glossary.sources.len(), 2);
    assert!(matches!(
        &config.glossary.sources[0],
        GlossarySource::Local { id, .. } if id == "legacy-local"
    ));
    assert!(matches!(
        &config.glossary.sources[1],
        GlossarySource::Subscription { id, .. } if id == "legacy-subscription"
    ));
}

#[test]
fn migrates_v10_openai_base_urls_to_llm_only_branded_profiles() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 10,
        "asr": {
            "api_profiles": [{
                "id": "deepseek",
                "name": "DeepSeek",
                "provider": "openai",
                "base_url": "https://api.deepseek.com/v1",
                "purpose": "shared"
            }]
        }
    }))
    .unwrap();

    let profile = &config.asr.api_profiles[0];
    assert_eq!(profile.provider, DEEPSEEK_PROVIDER);
    assert_eq!(providers::effective_purpose(profile), "llm");
    assert!(!providers::supports_realtime_asr(profile));
    assert!(providers::supports_translation(profile));
}

#[test]
fn migrates_v5_provider_slots_to_named_profiles() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 5,
        "asr": {
            "qwen": {
                "region": "singapore",
                "workspace_id": "ws-example"
            }
        }
    }))
    .unwrap();

    assert_eq!(config.asr.api_profiles.len(), 2);
    let alibaba = &config.asr.api_profiles[0];
    assert_eq!(alibaba.id, "legacy-alibaba-cloud");
    assert_eq!(alibaba.region.as_deref(), Some("singapore"));
    assert_eq!(alibaba.workspace_id.as_deref(), Some("ws-example"));
    assert_eq!(
        config.asr.active_profile_id.as_deref(),
        Some("legacy-alibaba-cloud")
    );
}

#[test]
fn migrates_v6_with_translation_disabled_by_default() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 6
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.translation.mode, "disabled");
    assert_eq!(
        config.translation.speaker_targets[0].target_language,
        "zh-Hans"
    );
    assert!(!config.translation.speaker_targets[0].thinking_enabled);
    assert_eq!(
        config.translation.microphone_targets[0].target_language,
        "zh-Hans"
    );
}

#[test]
fn migrates_v7_with_osc_disabled_by_default() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 7
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(!config.osc.enabled);
    assert_eq!(config.osc.port, 9000);
    assert!(config.osc.mute_sync_enabled);
    assert!(config.osc.preserve_original_text);
}

#[test]
fn migrates_v9_with_mute_sync_enabled_by_default() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 9,
        "osc": {
            "enabled": true,
            "port": 9001
        }
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(config.osc.enabled);
    assert_eq!(config.osc.port, 9001);
    assert!(config.osc.mute_sync_enabled);
    assert!(config.osc.preserve_original_text);
}

#[test]
fn migrates_v8_automatic_translation_target_for_microphone() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 8,
        "asr": {
            "api_profiles": [{
                "id": "deepl-one",
                "name": "DeepL",
                "provider": "deepl"
            }]
        },
        "translation": {
            "mode": "automatic",
            "target_language": "ja",
            "profile_id": "deepl-one"
        }
    }))
    .unwrap();

    assert_eq!(config.translation.mode, "automatic");
    assert_eq!(
        config.translation.microphone_targets[0].target_language,
        "ja"
    );
}

#[test]
fn migrates_v12_with_translation_context_enabled() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 12,
        "translation": {
            "mode": "disabled",
            "target_language": "ja",
            "microphone_target_language": "en"
        }
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(config.translation.prompt.context_enabled);
    assert!(config.translation.prompt.include_speaker);
    assert!(config.translation.prompt.include_microphone);
    assert!(config.translation.prompt.include_chatbox);
    assert_eq!(config.translation.prompt.max_messages, 5);
    assert_eq!(config.translation.prompt.max_chars, 4_000);
    assert!(config.glossary.sources.is_empty());
}

#[test]
fn legacy_translation_migration_preserves_only_saved_models() {
    for model in [None, Some("gpt-5-mini"), Some("qwen3:8b")] {
        let mut raw = serde_json::json!({
            "schema_version": 25,
            "translation": {"target_language": "ja"}
        });
        if let Some(model) = model {
            raw["translation"]["model"] = model.into();
        }
        let config = config_from_value(&raw).unwrap();
        for target in config
            .translation
            .speaker_targets
            .iter()
            .chain(&config.translation.microphone_targets)
        {
            assert_eq!(target.model, model.unwrap_or(""));
        }
    }
}

#[test]
fn migrates_v25_translation_fields_into_ordered_routes() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 25,
        "translation": {
            "mode": "disabled",
            "target_language": "ja",
            "microphone_target_language": "en",
            "profile_id": null,
            "model": "legacy-model",
            "thinking_enabled": true
        }
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.translation.speaker_targets.len(), 1);
    assert_eq!(config.translation.speaker_targets[0].target_language, "ja");
    assert_eq!(config.translation.speaker_targets[0].model, "legacy-model");
    assert!(config.translation.speaker_targets[0].thinking_enabled);
    assert_eq!(
        config.translation.microphone_targets[0].target_language,
        "en"
    );
}

#[test]
fn migrates_v26_token_plan_asr_profiles_to_realtime_api() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 26,
        "asr": {
            "backend": "fun_asr_realtime",
            "active_profile_id": "token-plan",
            "api_profiles": [{
                "id": "token-plan",
                "name": "Token Plan",
                "provider": "alibaba_token_plan",
                "enabled_capabilities": ["speech_to_text"],
                "auth_mode": "bearer",
                "is_local": false
            }]
        }
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.asr.backend, "token_plan_realtime");
    assert_eq!(config.asr.active_profile_id.as_deref(), Some("token-plan"));
    assert_eq!(
        config.asr.api_profiles[0].enabled_capabilities,
        [CAPABILITY_SPEECH_TO_TEXT]
    );
    assert_eq!(
        config.asr.service_settings["token_plan_realtime"].model,
        "qwen-audio-3.0-realtime-plus"
    );
}

#[test]
fn current_schema_backfills_new_recognition_service_settings() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["asr"]["service_settings"]
        .as_object_mut()
        .unwrap()
        .remove("token_plan_realtime");

    let config = config_from_value(&raw).unwrap();

    assert_eq!(
        config.asr.service_settings["token_plan_realtime"].model,
        "qwen-audio-3.0-realtime-plus"
    );
}

#[test]
fn migrates_v13_with_external_api_disabled_on_loopback() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 13
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(!config.external_api.enabled);
    assert_eq!(config.external_api.host, "127.0.0.1");
    assert_eq!(config.external_api.port, 8767);
    assert!(!config.external_api.require_token);
}

#[test]
fn migrates_v19_with_vrcx_disabled() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 19
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(!config.vrcx.enabled);
    assert_eq!(config.vrcx.port, 8799);
    assert!(!config.vrcx.include_in_llm_context);
    assert!(!config.vrcx.include_in_asr_context);
}

#[test]
fn migrates_v22_with_the_default_output_trigger_threshold() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 22
    }))
    .unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(config.audio.output.trigger_threshold_dbfs, -45.0);
}

#[test]
fn migrates_v24_glossary_sources_to_top_level_without_data_loss() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(24);
    raw["translation"]["prompt"]["glossary_sources"] = serde_json::json!([
        {
            "id": "local",
            "type": "local",
            "name": "Local names",
            "enabled": false,
            "entries": [{
                "source": "VRChat",
                "target": "VRChat",
                "category": "game",
                "case_sensitive": true
            }]
        },
        {
            "id": "remote",
            "type": "subscription",
            "url": "https://example.com/glossary.json",
            "display_name": "Community",
            "enabled": true
        }
    ]);

    let config = config_from_value(&raw).unwrap();

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert!(config.glossary.llm_enabled);
    assert!(config.glossary.asr_enabled);
    assert_eq!(config.glossary.sources.len(), 2);
    assert!(matches!(
        &config.glossary.sources[0],
        GlossarySource::Local { id, name, enabled: false }
            if id == "local" && name == "Local names"
    ));
    assert!(matches!(
        &config.glossary.sources[1],
        GlossarySource::Subscription {
            id,
            url,
            display_name: Some(display_name),
            enabled: true
        } if id == "remote"
            && url == "https://example.com/glossary.json"
            && display_name == "Community"
    ));
    let migrated = serde_json::to_value(config).unwrap();
    assert!(
        migrated["translation"]["prompt"]
            .get("glossary_sources")
            .is_none()
    );
}

#[test]
fn migrates_v24_glossary_sources_without_overwriting_existing_top_level_sources() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(24);
    raw["glossary"]["sources"] = serde_json::json!([{
        "id": "top-level",
        "type": "local",
        "name": "Top level",
        "enabled": true,
        "entries": [{"source": "Udon"}]
    }]);
    raw["translation"]["prompt"]["glossary_sources"] = serde_json::json!([{
        "id": "nested",
        "type": "subscription",
        "url": "https://example.com/glossary.json",
        "display_name": null,
        "enabled": true
    }]);

    let config = config_from_value(&raw).unwrap();

    assert!(config.glossary.llm_enabled);
    assert!(config.glossary.asr_enabled);
    assert_eq!(config.glossary.sources.len(), 2);
    assert!(matches!(
        &config.glossary.sources[0],
        GlossarySource::Local { id, .. } if id == "top-level"
    ));
    assert!(matches!(
        &config.glossary.sources[1],
        GlossarySource::Subscription { id, .. } if id == "nested"
    ));
}

#[test]
fn migrates_v23_profiles_and_recognition_settings_through_v24_normalize() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(23);
    raw["asr"] = serde_json::json!({
        "backend": "fun_asr_realtime",
        "language": "ja",
        "local": {"model": "small", "device": "auto", "compute_type": "int8"},
        "qwen": {"model": "qwen3-asr-flash-realtime", "context": "qwen context"},
        "fun_asr": {"model": "fun-asr-realtime", "context": "fun context"},
        "openai": {"model": "gpt-4o-transcribe"},
        "api_profiles": [{
            "id": "alibaba-profile",
            "name": "Alibaba",
            "provider": "alibaba_cloud",
            "region": "singapore",
            "workspace_id": "workspace",
            "purpose": "shared"
        }],
        "active_api_profiles": {
            "alibaba_cloud": "alibaba-profile",
            "openai": null
        },
        "cloud_failure_policy": "reconnect"
    });

    let config = config_from_value(&raw).unwrap();
    let profile = &config.asr.api_profiles[0];

    assert_eq!(config.schema_version, SCHEMA_VERSION);
    assert_eq!(
        config.asr.active_profile_id.as_deref(),
        Some("alibaba-profile")
    );
    assert_eq!(
        profile.enabled_capabilities,
        [
            CAPABILITY_TEXT_GENERATION,
            CAPABILITY_TEXT_TRANSLATION,
            CAPABILITY_SPEECH_TO_TEXT,
        ]
    );
    assert_eq!(
        config.asr.service_settings[SERVICE_QWEN_REALTIME].context,
        "qwen context"
    );
    assert_eq!(
        config.asr.service_settings[SERVICE_FUN_ASR_REALTIME].context,
        "fun context"
    );
    assert_eq!(
        config.asr.service_settings[SERVICE_OPENAI_REALTIME].model,
        "gpt-4o-transcribe"
    );
    assert_eq!(
        config.asr.service_settings[SERVICE_GROQ_TRANSCRIPTION].model,
        "whisper-large-v3-turbo"
    );
}

#[test]
fn strict_brand_detection_leaves_unofficial_urls_custom() {
    let config = config_from_value(&serde_json::json!({
        "schema_version": 23,
        "asr": {
            "backend": "local_whisper",
            "api_profiles": [{
                "id": "custom",
                "name": "Custom",
                "provider": "openai_compatible",
                "base_url": "https://api.deepseek.com.evil.example/v1",
                "purpose": "llm"
            }]
        }
    }))
    .unwrap();

    assert_eq!(
        config.asr.api_profiles[0].provider,
        OPENAI_COMPATIBLE_PROVIDER
    );
}

#[test]
fn rejects_non_object_and_invalid_schema_version() {
    assert!(config_from_value(&serde_json::json!([])).is_err());
    assert!(config_from_value(&serde_json::json!({"schema_version": "3"})).is_err());
}

#[test]
fn retired_wrist_menu_fields_are_stripped_while_preserving_unknown_field_checks() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["vr_overlay"]["wrist_menu"] = serde_json::json!({
        "enabled": true,
        "hand": "right",
        "wrap_angle_deg": 0.0,
        "axial_offset_m": 0.18,
        "radius_m": 0.06,
        "width_m": 0.25
    });

    let config = config_from_value(&raw).unwrap();
    assert!(config.vr_overlay.wrist_menu.enabled);
    assert_eq!(config.vr_overlay.wrist_menu.hand, "right");
    assert_eq!(config.vr_overlay.wrist_menu.width_m, 0.25);
    assert_eq!(config.vr_overlay.wrist_menu.offset_x_m, 0.0);
    assert_eq!(config.vr_overlay.wrist_menu.offset_y_m, 0.06);
    assert_eq!(config.vr_overlay.wrist_menu.offset_z_m, 0.18);
    assert_eq!(config.vr_overlay.wrist_menu.pitch_deg, -90.0);
    assert_eq!(config.vr_overlay.wrist_menu.yaw_deg, 0.0);
    assert_eq!(config.vr_overlay.wrist_menu.roll_deg, 0.0);

    let saved = serde_json::to_value(&config).unwrap();
    let wrist_menu = saved["vr_overlay"]["wrist_menu"].as_object().unwrap();
    for field in ["wrap_angle_deg", "axial_offset_m", "radius_m"] {
        assert!(!wrist_menu.contains_key(field), "{field}");
    }
    assert_eq!(config_from_value(&saved).unwrap(), config);

    raw["vr_overlay"]["wrist_menu"]["unrecognized_setting"] = serde_json::json!(true);
    let error = config_from_value(&raw).unwrap_err();
    assert!(error.contains("unrecognized_setting"), "{error}");
}

#[test]
fn migrates_v49_default_vision_max_output_tokens_to_unlimited_while_preserving_custom_limits() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(49);
    raw["vision"]["max_output_tokens"] = serde_json::json!(1024);
    raw["vision"]["image_max_edge"] = serde_json::json!(512);
    raw["vision"]["image_max_bytes"] = serde_json::json!(102_400);

    let migrated_default = config_from_value(&raw).unwrap();
    assert_eq!(migrated_default.schema_version, SCHEMA_VERSION);
    assert_eq!(migrated_default.vision.max_output_tokens, 0);
    assert_eq!(migrated_default.vision.image_max_edge, 2048);
    assert_eq!(migrated_default.vision.image_max_bytes, 4_194_304);

    raw["vision"]["max_output_tokens"] = serde_json::json!(2048);
    let migrated_custom = config_from_value(&raw).unwrap();
    assert_eq!(migrated_custom.vision.max_output_tokens, 2048);
    assert_eq!(migrated_custom.vision.image_max_edge, 2048);
    assert_eq!(migrated_custom.vision.image_max_bytes, 4_194_304);
}

#[test]
fn migrates_v50_gemini_live_translate_preview_to_v4_while_preserving_custom_model() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["schema_version"] = serde_json::json!(50);
    raw["asr"]["service_settings"]["gemini_live_translate"]["model"] =
        serde_json::json!("gemini-3.5-live-translate-preview");

    let migrated = config_from_value(&raw).unwrap();
    assert_eq!(migrated.schema_version, SCHEMA_VERSION);
    assert_eq!(
        migrated.asr.service_settings["gemini_live_translate"].model,
        "gemini-4-live-translate"
    );

    raw["asr"]["service_settings"]["gemini_live_translate"]["model"] =
        serde_json::json!("gemini-custom-live");
    let custom = config_from_value(&raw).unwrap();
    assert_eq!(
        custom.asr.service_settings["gemini_live_translate"].model,
        "gemini-custom-live"
    );
}
