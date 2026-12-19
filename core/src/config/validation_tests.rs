use super::validation::validate_glossary;
use super::*;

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
fn mimo_recognition_only_accepts_documented_languages_when_selected() {
    let mut config = AppConfig::default();
    config.asr.backend = crate::providers::SERVICE_MIMO_TRANSCRIPTION.into();
    for languages in [
        vec![],
        vec!["zh".into()],
        vec!["en".into()],
        vec!["zh".into(), "ja".into()],
    ] {
        config.asr.speaker_languages = languages.clone();
        config.asr.microphone_languages = languages;
        config.validate_settings().unwrap();
    }
    config.asr.speaker_languages = vec!["ja".into()];
    assert!(config.validate_settings().unwrap_err().contains("language"));
    config.asr.speaker_languages.clear();
    config.asr.microphone_languages = vec!["ja".into()];
    assert!(config.validate_settings().unwrap_err().contains("language"));
    config.asr.backend = crate::providers::SERVICE_QWEN_REALTIME.into();
    config.validate_settings().unwrap();
}

#[test]
fn preferred_languages_enforce_bounds_uniqueness_and_supported_codes() {
    let mut config = AppConfig::default();
    config.asr.speaker_languages = ["zh", "ja", "en", "yue"].map(str::to_owned).to_vec();
    config.asr.microphone_languages = ["en", "ko"].map(str::to_owned).to_vec();
    config.validate_settings().unwrap();

    config.asr.speaker_languages = ["zh", "ja", "en", "ko", "fr"].map(str::to_owned).to_vec();
    assert!(config.validate_settings().is_err());

    config.asr.speaker_languages.clear();
    config.asr.microphone_languages = vec!["zh".into(), "zh".into()];
    assert!(config.validate_settings().is_err());

    config.asr.microphone_languages = vec!["auto".into()];
    assert!(config.validate_settings().is_err());
}

#[test]
fn conversation_titles_require_text_generation_only_when_automatic() {
    let mut config = AppConfig::default();
    config.conversation_titles.profile_id = Some("titles".into());
    config.conversation_titles.model = "title-model".into();
    assert!(config.validate_settings().is_ok());
    config.conversation_titles.auto_generate = true;
    assert!(config.validate_settings().is_err());
    config.asr.api_profiles.push(ApiProfile {
        id: "titles".into(),
        name: "Titles".into(),
        provider: "openai_compatible".into(),
        base_url: Some("http://127.0.0.1:1234/v1".into()),
        auth_mode: ApiAuthMode::None,
        enabled_capabilities: vec!["text_generation".into()],
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].enabled_capabilities = vec!["text_translation".into()];
    assert!(config.validate_settings().is_err());
    config.conversation_titles.auto_generate = false;
    config.conversation_titles.auto_generate_summary = true;
    assert!(config.validate_settings().is_err());
    config.conversation_titles.auto_generate_summary = false;
    for language in ["auto", "zh-CN", "zh-Hant", "en-US", "ja-JP"] {
        config.conversation_titles.output_language = language.into();
        assert!(config.validate_settings().is_ok());
    }
    config.conversation_titles.output_language = "unknown".into();
    assert!(config.validate_settings().is_err());
    config.conversation_titles.output_language = "auto".into();
    for model in ["x".repeat(257), "invalid\nmodel".into()] {
        config.conversation_titles.model = model;
        assert!(config.validate_settings().is_err());
    }
    assert!(
        serde_json::from_value::<ConversationTitleConfig>(serde_json::json!({"unknown": true}))
            .is_err()
    );
}

#[test]
fn conversation_titles_validation_reports_specific_error_codes() {
    let mut config = AppConfig::default();
    config.conversation_titles.auto_generate = true;
    config.conversation_titles.use_default_model = true;
    config.conversation_titles.profile_id = None;
    assert_eq!(
        config.validate_settings_detailed().unwrap_err().code,
        "settings.conversation_titles_default_model_missing"
    );

    config.conversation_titles.use_default_model = false;
    assert_eq!(
        config.validate_settings_detailed().unwrap_err().code,
        "settings.conversation_titles_profile_missing"
    );

    config.conversation_titles.profile_id = Some("missing".into());
    assert_eq!(
        config.validate_settings_detailed().unwrap_err().code,
        "settings.conversation_titles_profile_unavailable"
    );

    config.asr.api_profiles.push(ApiProfile {
        id: "titles".into(),
        name: "Titles".into(),
        provider: "openai_compatible".into(),
        base_url: Some("http://127.0.0.1:1234/v1".into()),
        auth_mode: ApiAuthMode::None,
        enabled_capabilities: vec!["text_translation".into()],
        ..ApiProfile::default()
    });
    config.conversation_titles.profile_id = Some("titles".into());
    assert_eq!(
        config.validate_settings_detailed().unwrap_err().code,
        "settings.conversation_titles_profile_unavailable"
    );

    config.asr.api_profiles[0].enabled_capabilities = vec!["text_generation".into()];
    config.conversation_titles.model = "   ".into();
    assert_eq!(
        config.validate_settings_detailed().unwrap_err().code,
        "settings.conversation_titles_model_required"
    );
}

#[test]
fn vision_defaults_and_limits_are_validated_even_when_disabled() {
    let mut config = AppConfig::default();
    assert!(config.validate_settings().is_ok());
    config.vision.image_max_bytes = 0;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("vision.image_max_bytes")
    );
    config.vision = super::ocr::VisionConfig::default();
    config.vision.display_seconds = f32::NAN;
    assert!(config.validate_settings().is_err());
    config.vision = super::ocr::VisionConfig::default();
    config.vision.wrist.as_mut().unwrap().offset_x_m = 0.6;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("vision.wrist")
    );
    config.vision = super::ocr::VisionConfig::default();
    config.vision.max_output_tokens = 0;
    assert!(config.validate_settings().is_ok());
    config.vision.max_output_tokens = 32_769;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("vision.max_output_tokens")
    );
    config.vision = super::ocr::VisionConfig::default();
    config.vision.enabled = true;
    assert!(config.validate_settings().is_ok());
}

#[test]
fn vision_can_be_enabled_before_connection_setup_is_complete() {
    let mut config = AppConfig::default();
    config.vision.enabled = true;
    assert!(config.validate_settings().is_ok());

    config.vision.model = "image-model".into();
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles.push(ApiProfile {
        id: "images".into(),
        name: "Images".into(),
        provider: "openai_compatible".into(),
        base_url: Some("https://example.com/v1".into()),
        enabled_capabilities: vec!["image_understanding".into()],
        ..ApiProfile::default()
    });
    config.vision.profile_id = Some("images".into());
    config.vision.model.clear();
    assert!(config.validate_settings().is_ok());
}

#[test]
fn vision_requires_image_capability_but_does_not_infer_it_from_model_names() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "images".into(),
        name: "Images".into(),
        provider: "openai_compatible".into(),
        base_url: Some("https://example.com/v1".into()),
        enabled_capabilities: vec!["image_understanding".into()],
        ..ApiProfile::default()
    });
    config.vision.profile_id = Some("images".into());
    config.vision.model = "user-selected-model".into();
    config.vision.enabled = true;
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].enabled_capabilities = vec!["text_generation".into()];
    config.vision.model = "vision-in-the-name".into();
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("image_understanding")
    );
}

#[test]
fn vision_accepts_all_registered_image_providers() {
    for provider in crate::providers::catalog() {
        if !provider.capabilities.supports_image_understanding {
            continue;
        }
        let mut config = AppConfig::default();
        config.asr.api_profiles.push(ApiProfile {
            id: "images".into(),
            name: "Images".into(),
            provider: provider.id.into(),
            enabled_capabilities: vec![crate::providers::CAPABILITY_IMAGE_UNDERSTANDING.into()],
            auth_mode: provider.connection.auth_mode,
            is_local: provider.category == crate::providers::ProviderCategory::LocalService,
            region: match provider.id {
                crate::providers::ALIBABA_PROVIDER => Some("singapore".into()),
                crate::providers::QWEN_CLOUD_PROVIDER => Some("ap-southeast-1".into()),
                _ => None,
            },
            base_url: (provider.id == crate::providers::OPENAI_COMPATIBLE_PROVIDER)
                .then(|| "https://example.com/v1".into()),
            ..ApiProfile::default()
        });
        config.vision.profile_id = Some("images".into());
        config.vision.model = "user-selected-model".into();
        config.vision.enabled = true;
        let result = config.validate_settings();
        assert!(result.is_ok(), "{}: {result:?}", provider.id);
    }
}

#[test]
fn vision_rejects_unknown_fields_and_missing_profiles() {
    assert!(
        serde_json::from_value::<super::ocr::VisionConfig>(serde_json::json!({"unknown": true}))
            .is_err()
    );
    let mut config = AppConfig::default();
    config.vision.use_default_model = false;
    config.vision.profile_id = Some("missing".into());
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("vision.profile_id")
    );
}

#[test]
fn legacy_question_asr_is_ignored_and_not_serialized() {
    let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
    raw["vision"]["asr"] = serde_json::json!({
        "backend": "not-a-service",
        "profile_id": "missing",
        "language": "invalid",
        "model": ""
    });
    let config = super::migration::config_from_value(&raw).unwrap();
    assert!(config.vision.legacy_asr.is_none());
    config.validate_settings().unwrap();
    assert!(
        serde_json::to_value(&config.vision)
            .unwrap()
            .get("asr")
            .is_none()
    );
}

#[test]
fn managed_qwen_gpu_device_is_accepted_and_persisted() {
    let mut config = AppConfig::default();
    config.asr.backend = QWEN_MANAGED_BACKEND.into();
    config.asr.managed_qwen.device = "gpu".into();
    assert!(config.validate_settings().is_ok());

    let restored: AppConfig =
        serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
    assert_eq!(restored.asr.managed_qwen.device, "gpu");
}

#[test]
fn managed_qwen_selection_has_no_api_profile_and_rejects_unknown_packages() {
    let mut config = AppConfig::default();
    config.asr.backend = "qwen_local_managed".into();
    config.asr.active_profile_id = None;
    assert!(config.validate_settings().is_ok());

    config.asr.managed_qwen.package_id = "unknown".into();
    assert!(config.validate_settings().is_err());
}
use crate::providers::{
    self, ALIBABA_PROVIDER, CAPABILITY_SPEECH_TO_TEXT, CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION, DEEPL_PROVIDER, GEMINI_PROVIDER, GROQ_PROVIDER, OLLAMA_PROVIDER,
    OPENAI_COMPATIBLE_PROVIDER, OPENAI_PROVIDER, SERVICE_FUN_ASR_REALTIME,
    SERVICE_GEMINI_TRANSCRIBE, SERVICE_GROQ_TRANSCRIPTION, SERVICE_OPENAI_REALTIME,
    SERVICE_QWEN_REALTIME,
};

#[test]
fn rejects_zero_osc_port() {
    let mut config = AppConfig::default();
    config.osc.port = 0;
    assert!(config.validate_settings().is_err());
}

#[test]
fn rejects_zero_vrcx_port() {
    let mut config = AppConfig::default();
    config.vrcx.port = 0;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "VRCX-0 Integration API port must be between 1 and 65535"
    );
}

#[test]
fn qwen_is_the_default_backend() {
    let config = AppConfig::default();
    assert_eq!(config.asr.backend, "qwen_realtime");
    assert!(config.asr.api_profiles.is_empty());
    assert!(config.validate_settings().is_ok());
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

fn text_capabilities() -> Vec<String> {
    vec![
        CAPABILITY_TEXT_GENERATION.into(),
        CAPABILITY_TEXT_TRANSLATION.into(),
    ]
}

fn set_translation_profile(config: &mut AppConfig, profile_id: Option<&str>) {
    for target in config
        .translation
        .speaker_targets
        .iter_mut()
        .chain(&mut config.translation.microphone_targets)
    {
        target.profile_id = profile_id.map(str::to_owned);
        target.use_default_model = false;
        if target.model.is_empty() {
            target.model = "gpt-5-mini".into();
        }
    }
}

#[test]
fn translation_accepts_direct_and_llm_profiles() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "deepl-one".into(),
        name: "DeepL".into(),
        provider: DEEPL_PROVIDER.into(),
        region: None,
        workspace_id: None,
        base_url: None,
        enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
        ..ApiProfile::default()
    });
    config.translation.mode = "manual".into();
    set_translation_profile(&mut config, Some("deepl-one"));
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles.push(ApiProfile {
        id: "openai-one".into(),
        name: "OpenAI".into(),
        provider: OPENAI_PROVIDER.into(),
        region: None,
        workspace_id: None,
        base_url: None,
        enabled_capabilities: text_capabilities(),
        ..ApiProfile::default()
    });
    set_translation_profile(&mut config, Some("openai-one"));
    config.translation.speaker_targets[0].model.clear();
    assert!(config.validate_settings().is_err());
}

#[test]
fn translation_languages_follow_the_selected_provider() {
    let mut config = AppConfig::default();
    config.asr.api_profiles = vec![
        ApiProfile {
            id: "deepl-one".into(),
            name: "DeepL".into(),
            provider: DEEPL_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            ..ApiProfile::default()
        },
        ApiProfile {
            id: "openai-one".into(),
            name: "OpenAI".into(),
            provider: OPENAI_PROVIDER.into(),
            enabled_capabilities: text_capabilities(),
            ..ApiProfile::default()
        },
    ];
    config.translation.mode = "manual".into();
    config.translation.speaker_targets[0].target_language = "hi".into();
    set_translation_profile(&mut config, Some("deepl-one"));
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The selected API profile does not support target language: hi"
    );

    config.translation.speaker_targets[0].target_language = "ja".into();
    config.translation.microphone_targets[0].target_language = "hi".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The selected API profile does not support target language: hi"
    );

    config.translation.mode = "manual".into();
    set_translation_profile(&mut config, Some("openai-one"));
    config.translation.speaker_targets[0].target_language = "tlh-Latn".into();
    assert!(config.validate_settings().is_ok());

    config.translation.speaker_targets[0].target_language = "not a language".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Invalid speaker translation target language: not a language"
    );
}

#[test]
fn gemini_profiles_support_asr_and_still_require_an_llm_model() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "gemini-one".into(),
        name: "Gemini".into(),
        provider: GEMINI_PROVIDER.into(),
        region: None,
        workspace_id: None,
        base_url: None,
        enabled_capabilities: text_capabilities(),
        ..ApiProfile::default()
    });
    config.translation.mode = "manual".into();
    set_translation_profile(&mut config, Some("gemini-one"));
    config.translation.speaker_targets[0].model = "gemini-2.5-flash".into();
    config.translation.microphone_targets[0].model = "gemini-2.5-flash".into();
    assert!(config.validate_settings().is_ok());

    config.translation.speaker_targets[0].model.clear();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The LLM translation model cannot be empty"
    );
    config.translation.speaker_targets[0].model = "gemini-2.5-flash".into();
    config.asr.api_profiles[0]
        .enabled_capabilities
        .push(CAPABILITY_SPEECH_TO_TEXT.into());
    config.asr.backend = SERVICE_GEMINI_TRANSCRIBE.into();
    config.asr.active_profile_id = Some("gemini-one".into());
    assert!(config.validate_settings().is_ok());
}

#[test]
fn api_profile_capabilities_separate_asr_and_translation() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "openai-asr".into(),
        name: "OpenAI ASR".into(),
        provider: OPENAI_PROVIDER.into(),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    });
    config.asr.backend = SERVICE_OPENAI_REALTIME.into();
    config.asr.active_profile_id = Some("openai-asr".into());
    assert!(config.validate_settings().is_ok());

    config.translation.mode = "manual".into();
    set_translation_profile(&mut config, Some("openai-asr"));
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The selected API profile does not support translation"
    );

    config.translation.mode = "disabled".into();
    set_translation_profile(&mut config, None);
    config.asr.api_profiles[0].enabled_capabilities = text_capabilities();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The active API profile has not enabled speech recognition"
    );
}

#[test]
fn effective_purpose_is_derived_from_capabilities() {
    let mut profile = ApiProfile {
        provider: OPENAI_PROVIDER.into(),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    };
    assert_eq!(providers::effective_purpose(&profile), "asr");
    profile.enabled_capabilities = text_capabilities();
    assert_eq!(providers::effective_purpose(&profile), "llm");
    profile
        .enabled_capabilities
        .push(CAPABILITY_SPEECH_TO_TEXT.into());
    assert_eq!(providers::effective_purpose(&profile), "shared");
}

#[test]
fn automatic_translation_requires_a_profile() {
    let mut config = AppConfig::default();
    config.translation.mode = "automatic".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "A translation API profile must be selected for zh-Hans"
    );
}

#[test]
fn local_translation_requires_no_api_profile_and_rejects_unsupported_languages() {
    let mut config = AppConfig::default();
    config.translation.mode = "automatic".into();
    config.translation.model_selection.use_default_model = false;
    config.translation.model_selection.backend = crate::config::TranslationBackend::PlamoLocal;
    config.translation.model_selection.profile_id = None;
    config.translation.model_selection.model = crate::translation::MODEL_ID.into();
    for targets in [
        &mut config.translation.speaker_targets,
        &mut config.translation.microphone_targets,
    ] {
        for target in targets {
            target.use_default_model = false;
            target.backend = crate::config::TranslationBackend::PlamoLocal;
            target.profile_id = None;
            target.model = crate::translation::MODEL_ID.into();
        }
    }
    assert!(config.validate_settings().is_ok());

    config.translation.speaker_targets[0].target_language = "pt-BR".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "PLaMo does not support target language: pt-BR"
    );
}

#[test]
fn plamo_local_is_not_a_general_generation_model() {
    let mut config = AppConfig::default();
    config.model_defaults.text.backend = crate::config::TranslationBackend::PlamoLocal;
    config.model_defaults.text.model = crate::translation::MODEL_ID.into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "model_defaults.text does not support the local PLaMo backend"
    );
}

#[test]
fn translation_routes_are_bounded_and_unique_per_source() {
    let mut config = AppConfig::default();
    config
        .translation
        .speaker_targets
        .push(crate::config::TranslationTargetConfig::new("zh-Hans"));
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Translation speaker target languages must be unique"
    );

    config.translation.speaker_targets = vec![
        crate::config::TranslationTargetConfig::new("en"),
        crate::config::TranslationTargetConfig::new("ja"),
        crate::config::TranslationTargetConfig::new("fr"),
        crate::config::TranslationTargetConfig::new("de"),
    ];
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Translation speaker targets must contain between 1 and 3 entries"
    );
}

#[test]
fn validates_openai_compatible_profiles_and_keeps_them_out_of_realtime_asr() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        provider: OPENAI_COMPATIBLE_PROVIDER.into(),
        region: None,
        workspace_id: None,
        base_url: Some("https://example.com/v1".into()),
        enabled_capabilities: text_capabilities(),
        ..ApiProfile::default()
    });
    config.translation.mode = "manual".into();
    set_translation_profile(&mut config, Some("deepseek"));
    config.translation.speaker_targets[0].model = "deepseek-chat".into();
    config.translation.microphone_targets[0].model = "deepseek-chat".into();
    assert!(config.validate_settings().is_ok());

    config.asr.backend = SERVICE_OPENAI_REALTIME.into();
    config.asr.active_profile_id = Some("deepseek".into());
    assert!(config.validate_settings().is_err());

    config.asr.active_profile_id = None;
    config.asr.api_profiles[0].base_url = Some("https://example.com/v1?token=secret".into());
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The API profile Base URL cannot contain credentials, a query, or a fragment"
    );
}

#[test]
fn validates_compatible_timeout_and_safe_headers() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "local".into(),
        name: "Local".into(),
        provider: OLLAMA_PROVIDER.into(),
        base_url: None,
        enabled_capabilities: text_capabilities(),
        preset_id: Some("ollama".into()),
        auth_mode: ApiAuthMode::None,
        is_local: true,
        headers: vec![HttpHeaderConfig {
            name: "X-Client-Name".into(),
            value: "VRCS".into(),
        }],
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles[0].headers[0].name = "Authorization".into();
    assert!(config.validate_settings().is_err());
    config.asr.api_profiles[0].headers.clear();
    config.asr.api_profiles[0].timeout_ms = 999;
    assert!(config.validate_settings().is_err());
}

#[test]
fn bearer_credentials_require_https_outside_loopback() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "remote-http".into(),
        name: "Remote HTTP".into(),
        provider: OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some("http://192.0.2.1/v1".into()),
        enabled_capabilities: text_capabilities(),
        auth_mode: ApiAuthMode::Bearer,
        ..ApiProfile::default()
    });

    assert_eq!(
        config.validate_settings().unwrap_err(),
        "API profiles cannot send Bearer credentials over remote HTTP"
    );
    config.asr.api_profiles[0].base_url = Some("http://localhost:1234/v1".into());
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].base_url = Some("http://192.0.2.1/v1".into());
    config.asr.api_profiles[0].auth_mode = ApiAuthMode::None;
    assert!(config.validate_settings().is_ok());
}

#[test]
fn external_api_requires_token_authentication_outside_loopback() {
    let mut config = AppConfig::default();
    config.external_api.host = "0.0.0.0".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "External API token authentication is required outside loopback"
    );
    config.external_api.require_token = true;
    assert!(config.validate_settings().is_ok());
}

#[test]
fn validates_translation_prompt_variables_and_limits() {
    let mut prompt = TranslationPromptConfig::default();
    assert!(validate_translation_prompt(&prompt).is_ok());

    prompt.system_prompt = "Translate {unknown}".into();
    assert_eq!(
        validate_translation_prompt(&prompt).unwrap_err(),
        "Unsupported translation prompt variable: {unknown}"
    );
    prompt.system_prompt = DEFAULT_TRANSLATION_SYSTEM_PROMPT.into();
    prompt.max_messages = 51;
    assert_eq!(
        validate_translation_prompt(&prompt).unwrap_err(),
        "Translation context max_messages must be between 1 and 50"
    );
    prompt.max_messages = 5;
    prompt.max_chars = 199;
    assert_eq!(
        validate_translation_prompt(&prompt).unwrap_err(),
        "Translation context max_chars must be between 200 and 12000"
    );
}

#[test]
fn validates_glossary_sources_and_subscription_urls() {
    let entry = |source: &str, case_sensitive| GlossaryEntry {
        source: source.into(),
        target: None,
        category: GlossaryCategory::Custom,
        case_sensitive,
        ..Default::default()
    };
    let mut glossary = GlossaryConfig {
        sources: vec![
            GlossarySource::Local {
                id: "local".into(),
                name: "Local glossary".into(),
                enabled: true,
            },
            GlossarySource::Subscription {
                id: "remote".into(),
                url: "https://example.com/glossary.json".into(),
                display_name: None,
                enabled: true,
            },
        ],
        ..Default::default()
    };
    assert!(validate_glossary(&glossary).is_ok());

    if let GlossarySource::Subscription { url, .. } = &mut glossary.sources[1] {
        *url = "http://127.0.0.1:8080/glossary.json".into();
    }
    assert!(validate_glossary(&glossary).is_ok());
    if let GlossarySource::Subscription { url, .. } = &mut glossary.sources[1] {
        *url = "http://example.com/glossary.json".into();
    }
    assert_eq!(
        validate_glossary(&glossary).unwrap_err(),
        "Glossary source URL must use HTTPS, except for loopback HTTP addresses"
    );
    if let GlossarySource::Subscription { url, .. } = &mut glossary.sources[1] {
        *url = "https://192.168.1.50/glossary.json".into();
    }
    assert_eq!(
        validate_glossary(&glossary).unwrap_err(),
        "Glossary source URL cannot target private or internal IP addresses"
    );

    if let GlossarySource::Subscription { id, url, .. } = &mut glossary.sources[1] {
        *id = " local ".into();
        *url = "https://example.com/glossary.json".into();
    }
    assert_eq!(
        validate_glossary(&glossary).unwrap_err(),
        "Glossary source id must be unique: local"
    );

    let mut entries = vec![entry("VRChat", false), entry("vrchat", false)];
    assert_eq!(
        validate_glossary_entries(&entries, "Local glossary").unwrap_err(),
        "Local glossary contains a duplicate source term: vrchat"
    );
    entries[1].case_sensitive = true;
    assert!(validate_glossary_entries(&entries, "Local glossary").is_ok());
    entries[1].source = "line\nbreak".into();
    assert_eq!(
        validate_glossary_entries(&entries, "Local glossary").unwrap_err(),
        "Local glossary source must contain 1 to 200 single-line characters"
    );
}

#[test]
fn glossary_loopback_and_target_url_validation_enforces_trust_zones() {
    for loopback in [
        "http://localhost/glossary.json",
        "http://LOCALHOST:8080/glossary.json",
        "http://localhost./glossary.json",
        "http://sub.localhost/glossary.json",
        "http://127.0.0.1:8080/glossary.json",
        "http://127.0.0.2/glossary.json",
        "http://[::1]:8080/glossary.json",
        "https://[::1]/glossary.json",
        "http://[::ffff:127.0.0.1]:8080/glossary.json",
        "https://[::ffff:127.0.0.2]/glossary.json",
    ] {
        let parsed = reqwest::Url::parse(loopback).unwrap();
        assert!(
            is_glossary_loopback_url(&parsed),
            "expected loopback URL: {loopback}"
        );
        assert!(
            validate_glossary_source_url(loopback).is_ok(),
            "expected explicit loopback URL to be allowed: {loopback}"
        );
        assert!(
            validate_glossary_target_url(&parsed, false).is_err(),
            "expected remote trust zone to reject loopback URL: {loopback}"
        );
        assert!(
            validate_glossary_target_url(&parsed, true).is_ok(),
            "expected loopback trust zone to allow loopback URL: {loopback}"
        );
    }

    for remote_https in [
        "https://example.com/glossary.json",
        "https://8.8.8.8/glossary.json",
        "https://[::ffff:8.8.8.8]/glossary.json",
    ] {
        let parsed = reqwest::Url::parse(remote_https).unwrap();
        assert!(
            !is_glossary_loopback_url(&parsed),
            "expected non-loopback URL: {remote_https}"
        );
        assert!(validate_glossary_target_url(&parsed, false).is_ok());
        assert!(validate_glossary_target_url(&parsed, true).is_err());
    }

    let http_downgrade = reqwest::Url::parse("http://example.com/glossary.json").unwrap();
    assert!(!is_glossary_loopback_url(&http_downgrade));
    assert!(validate_glossary_target_url(&http_downgrade, false).is_err());

    let mapped_private = reqwest::Url::parse("https://[::ffff:10.0.0.1]/glossary.json").unwrap();
    assert!(!is_glossary_loopback_url(&mapped_private));
    assert!(validate_glossary_source_url(mapped_private.as_str()).is_err());
    assert!(validate_glossary_target_url(&mapped_private, false).is_err());
    assert!(validate_glossary_target_url(&mapped_private, true).is_err());
}

#[test]
fn api_profiles_require_unique_names_and_matching_active_provider() {
    let mut config = AppConfig::default();
    config.asr.api_profiles = vec![
        ApiProfile {
            id: "alibaba-one".into(),
            name: "Personal".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("china_beijing".into()),
            workspace_id: Some("workspace-one".into()),
            base_url: None,
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..ApiProfile::default()
        },
        ApiProfile {
            id: "alibaba-two".into(),
            name: "personal".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("singapore".into()),
            workspace_id: Some("workspace-two".into()),
            base_url: None,
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..ApiProfile::default()
        },
    ];
    assert!(config.validate_settings().is_err());

    config.asr.api_profiles[1].name = "Work".into();
    config.asr.backend = SERVICE_OPENAI_REALTIME.into();
    config.asr.active_profile_id = Some("alibaba-two".into());
    assert!(config.validate_settings().is_err());

    config.asr.backend = "qwen_realtime".into();
    assert!(config.validate_settings().is_ok());
}

#[test]
fn groq_transcription_requires_a_speech_enabled_groq_profile() {
    let mut config = AppConfig::default();
    config.asr.backend = SERVICE_GROQ_TRANSCRIPTION.into();
    config.asr.active_profile_id = Some("groq".into());
    config.asr.api_profiles.push(ApiProfile {
        id: "groq".into(),
        name: "Groq".into(),
        provider: GROQ_PROVIDER.into(),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles[0].enabled_capabilities = text_capabilities();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "The active API profile has not enabled speech recognition"
    );
}

#[test]
fn openrouter_transcription_validates_defaults_and_speech_capability() {
    let mut config = AppConfig::default();
    config.asr.backend = "openrouter_transcription".into();
    config.asr.active_profile_id = Some("openrouter".into());
    config.asr.api_profiles.push(ApiProfile {
        id: "openrouter".into(),
        name: "OpenRouter".into(),
        provider: crate::providers::OPENROUTER_PROVIDER.into(),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_ok());
    assert_eq!(
        config.asr.service_settings["openrouter_transcription"].model,
        "openai/whisper-large-v3-turbo"
    );
    config
        .asr
        .service_settings
        .get_mut("openrouter_transcription")
        .unwrap()
        .model = "new-provider/new-asr".into();
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].enabled_capabilities = text_capabilities();
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("has not enabled speech recognition")
    );
}

#[test]
fn openai_compatible_transcription_validates_defaults_and_speech_capability() {
    let service = providers::SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION;
    let mut config = AppConfig::default();
    config.asr.backend = service.into();
    config.asr.active_profile_id = Some("custom-asr".into());
    config.asr.api_profiles.push(ApiProfile {
        id: "custom-asr".into(),
        name: "Custom ASR".into(),
        provider: OPENAI_COMPATIBLE_PROVIDER.into(),
        base_url: Some("https://example.com/v1".into()),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    });
    assert_eq!(config.asr.service_settings[service].model, "whisper-1");
    assert!(config.validate_settings().is_ok());

    let settings = config.asr.service_settings.get_mut(service).unwrap();
    settings.model = "faster-whisper-large-v3".into();
    settings.context = "a".repeat(400);
    assert!(config.validate_settings().is_ok());

    config
        .asr
        .service_settings
        .get_mut(service)
        .unwrap()
        .context
        .push('a');
    assert!(config.validate_settings().is_err());

    config
        .asr
        .service_settings
        .get_mut(service)
        .unwrap()
        .context
        .pop();
    config.asr.api_profiles[0].auth_mode = crate::config::ApiAuthMode::None;
    config.asr.api_profiles[0].base_url = Some("http://192.0.2.1:8080/v1".into());
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles[0].enabled_capabilities = text_capabilities();
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("has not enabled speech recognition")
    );
}

#[test]
fn local_qwen_transcription_uses_its_own_profile_and_default_model() {
    let mut config = AppConfig::default();
    config.asr.backend = crate::providers::SERVICE_QWEN_LOCAL_TRANSCRIPTION.into();
    config.asr.active_profile_id = Some("local-qwen".into());
    config.asr.api_profiles.push(ApiProfile {
        id: "local-qwen".into(),
        name: "Local Qwen".into(),
        provider: crate::providers::QWEN_LOCAL_PROVIDER.into(),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        base_url: Some("http://127.0.0.1:8000/v1".into()),
        auth_mode: crate::config::ApiAuthMode::None,
        is_local: true,
        ..ApiProfile::default()
    });
    assert_eq!(
        config.asr.service_settings[crate::providers::SERVICE_QWEN_LOCAL_TRANSCRIPTION].model,
        "Qwen/Qwen3-ASR-0.6B"
    );
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].base_url = Some("http://192.0.2.1:8000/v1".into());
    assert!(config.validate_settings().is_err());
}

#[test]
fn validates_fun_asr_specific_limits() {
    let mut config = AppConfig::default();
    config.asr.backend = SERVICE_FUN_ASR_REALTIME.into();
    config
        .asr
        .service_settings
        .get_mut(SERVICE_FUN_ASR_REALTIME)
        .unwrap()
        .context = "字".repeat(400);
    assert!(config.validate_settings().is_ok());

    config
        .asr
        .service_settings
        .get_mut(SERVICE_FUN_ASR_REALTIME)
        .unwrap()
        .context
        .push('字');
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Recognition service fun_asr_realtime context cannot exceed 400 characters"
    );
}

#[test]
fn accepts_custom_recognition_model_names() {
    let mut config = AppConfig::default();
    config
        .asr
        .service_settings
        .get_mut(SERVICE_QWEN_REALTIME)
        .unwrap()
        .model = "qwen3-asr-flash-realtime-2026-02-10".into();
    assert!(config.validate_settings().is_ok());

    config
        .asr
        .service_settings
        .get_mut(SERVICE_QWEN_REALTIME)
        .unwrap()
        .model = "custom-asr-model".into();
    assert!(config.validate_settings().is_ok());

    config
        .asr
        .service_settings
        .get_mut(SERVICE_QWEN_REALTIME)
        .unwrap()
        .model = "custom-asr-model ".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Unsupported model for recognition service qwen_realtime: custom-asr-model "
    );
}

#[test]
fn anki_name_limits_count_unicode_characters() {
    let mut config = AppConfig::default();
    config.anki.deck = "学".repeat(100);
    assert!(config.validate_settings().is_ok());
    config.anki.deck.push('ぶ');
    assert!(config.validate_settings().is_err());
}

#[test]
fn live_translation_does_not_require_a_text_profile_for_the_first_target() {
    for service in [
        crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE,
        crate::providers::SERVICE_OPENAI_REALTIME_TRANSLATE,
        crate::providers::SERVICE_QWEN_LIVE_TRANSLATE,
    ] {
        let mut config = AppConfig::default();
        config.asr.backend = service.into();
        config.translation.mode = "automatic".into();
        assert!(config.validate_settings().is_ok());
        config
            .translation
            .speaker_targets
            .push(TranslationTargetConfig::new("ja"));
        assert!(config.validate_settings().is_err());
        config.translation.speaker_targets.pop();
        config.translation.speaker_targets[0].target_language = "invalid language".into();
        assert!(config.validate_settings().is_err());
    }
}

#[test]
fn openai_translation_does_not_inherit_gemini_language_restrictions() {
    let mut config = AppConfig::default();
    config.asr.backend = crate::providers::SERVICE_OPENAI_REALTIME_TRANSLATE.into();
    config.translation.mode = "automatic".into();
    config.translation.speaker_targets[0].target_language = "nl".into();
    assert!(config.validate_settings().is_ok());
    config.asr.backend = crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE.into();
    assert!(config.validate_settings().is_err());
}

#[test]
fn local_alignment_ignores_legacy_disabled_and_remote_settings() {
    for service in [
        providers::SERVICE_OPENAI_REALTIME_TRANSLATE,
        providers::SERVICE_GEMINI_LIVE_TRANSLATE,
        providers::SERVICE_QWEN_LIVE_TRANSLATE,
    ] {
        let mut config = AppConfig::default();
        config.asr.backend = service.into();
        config.translation.mode = "automatic".into();
        let mut value = serde_json::to_value(&config).unwrap();
        value["translation"]["live_alignment"] = serde_json::json!({
            "enabled": false, "model": "", "profile_id": "missing"
        });
        let config: AppConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate_settings().is_ok());
    }
}

#[test]
fn legacy_alignment_settings_do_not_affect_other_services_or_translation_modes() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "text".into(),
        name: "Text translation".into(),
        provider: OLLAMA_PROVIDER.into(),
        base_url: Some("http://127.0.0.1:11434/v1".into()),
        enabled_capabilities: text_capabilities(),
        auth_mode: ApiAuthMode::None,
        is_local: true,
        ..ApiProfile::default()
    });
    set_translation_profile(&mut config, Some("text"));
    let mut value = serde_json::to_value(&config).unwrap();
    value["translation"]["live_alignment"] = serde_json::json!({
        "enabled": false, "model": "", "profile_id": "missing"
    });
    let mut config: AppConfig = serde_json::from_value(value).unwrap();
    for service in [
        QWEN_MANAGED_BACKEND,
        providers::SERVICE_OPENAI_REALTIME,
        providers::SERVICE_QWEN_REALTIME,
        providers::SERVICE_FUN_ASR_REALTIME,
    ] {
        config.asr.backend = service.into();
        for mode in ["disabled", "manual", "automatic"] {
            config.translation.mode = mode.into();
            assert!(
                config.validate_settings().is_ok(),
                "{service}/{mode}: {:?}",
                config.validate_settings()
            );
        }
    }
    for service in [
        providers::SERVICE_OPENAI_REALTIME_TRANSLATE,
        providers::SERVICE_GEMINI_LIVE_TRANSLATE,
    ] {
        config.asr.backend = service.into();
        for mode in ["disabled", "manual"] {
            config.translation.mode = mode.into();
            assert!(config.validate_settings().is_ok());
        }
        config.translation.mode = "automatic".into();
        assert!(config.validate_settings().is_ok());
    }
}

#[test]
fn ocr_config_defaults_disabled_and_rejects_unbounded_requests() {
    let default = serde_json::to_value(crate::config::AppConfig::default()).unwrap();
    assert_eq!(default["ocr"]["enabled"], false);
    for patch in [
        serde_json::json!({"timeout_seconds":0}),
        serde_json::json!({"minimum_confidence":1.1}),
        serde_json::json!({"region_fraction":0.0}),
        serde_json::json!({"targets":[]}),
    ] {
        let mut config = default.clone();
        config["ocr"] = patch;
        let config: crate::config::AppConfig = serde_json::from_value(config).unwrap();
        assert!(config.validate_settings().is_err());
    }
}

#[test]
fn ocr_source_view_can_be_enabled_without_a_translation_profile() {
    let mut config = AppConfig::default();
    config.ocr.enabled = true;
    assert!(config.validate_settings().is_ok());
    config.ocr.targets[0].profile_id = Some("missing".into());
    config.ocr.targets[0].use_default_model = false;
    assert!(config.validate_settings().is_err());
}

#[test]
fn ocr_settings_reject_backend_selection() {
    assert!(
        serde_json::from_value::<crate::config::VrOcrConfig>(
            serde_json::json!({"backend":"cloud"})
        )
        .is_err()
    );
}

#[test]
fn ocr_device_preserves_cpu_defaults_and_round_trips_directml() {
    let legacy: crate::config::VrOcrConfig = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(serde_json::to_value(legacy).unwrap()["device"], "cpu");
    let gpu: crate::config::VrOcrConfig =
        serde_json::from_value(serde_json::json!({"device":"directml"})).unwrap();
    let serialized = serde_json::to_value(&gpu).unwrap();
    assert_eq!(serialized["device"], "directml");
    assert_eq!(
        serde_json::from_value::<crate::config::VrOcrConfig>(serialized).unwrap(),
        gpu
    );
    assert!(
        serde_json::from_value::<crate::config::VrOcrConfig>(
            serde_json::json!({"device":"invalid"})
        )
        .is_err()
    );
}

#[test]
fn rejects_invalid_ocr_wrist_settings() {
    let default = serde_json::to_value(AppConfig::default()).unwrap();
    for (field, value) in [
        ("hand", serde_json::json!("either")),
        ("dominant_hand", serde_json::json!("dominant")),
        ("offset_x_m", serde_json::json!(0.51)),
        ("offset_y_m", serde_json::json!(-0.51)),
        ("offset_z_m", serde_json::json!(0.51)),
        ("pitch_deg", serde_json::json!(181)),
        ("yaw_deg", serde_json::json!(-181)),
        ("roll_deg", serde_json::json!(181)),
        ("width_m", serde_json::json!(0.09)),
        ("opacity", serde_json::json!(1.01)),
        ("font_size_px", serde_json::json!(17)),
    ] {
        let mut raw = default.clone();
        raw["ocr"]["wrist"][field] = value;
        let config: AppConfig = serde_json::from_value(raw).unwrap();
        assert!(
            config.validate_settings().is_err(),
            "accepted OCR wrist {field}"
        );
    }
    let mut config = AppConfig::default();
    config.ocr.wrist.as_mut().unwrap().offset_x_m = f32::NAN;
    assert!(config.validate_settings().is_err());
}

#[test]
fn validates_osc_custom_message_format() {
    let mut config = AppConfig::default();
    config.osc.message_format = crate::chatbox::ChatboxMessageFormat::SlashSeparated;
    assert!(config.validate_settings().is_ok());
    config.osc.message_format = crate::chatbox::ChatboxMessageFormat::Custom;
    assert!(config.validate_settings().is_err());
    config.osc.custom_format = Some("{original}".into());
    assert!(config.validate_settings().is_err());
    config.osc.custom_format = Some("{translation} / {original}".into());
    assert!(config.validate_settings().is_ok());
}

#[test]
fn translation_validation_returns_specific_error_codes() {
    let mut config = AppConfig::default();
    config.translation.mode = "manual".into();
    config.resolve_model_assignments();
    let missing_default = config.validate_settings_detailed().unwrap_err();
    assert_eq!(
        missing_default.code,
        "settings.translation_default_model_missing"
    );

    config.translation.model_selection.use_default_model = false;
    config.resolve_model_assignments();
    let missing_profile = config.validate_settings_detailed().unwrap_err();
    assert_eq!(missing_profile.code, "settings.translation_profile_missing");

    config.translation.model_selection.profile_id = Some("missing-profile".into());
    config.resolve_model_assignments();
    let unavailable_profile = config.validate_settings_detailed().unwrap_err();
    assert_eq!(
        unavailable_profile.code,
        "settings.translation_profile_unavailable"
    );

    config.asr.api_profiles.push(ApiProfile {
        id: "openai-profile".into(),
        name: "OpenAI".into(),
        provider: "openai".into(),
        enabled_capabilities: vec!["text_translation".into()],
        ..ApiProfile::default()
    });
    config.translation.model_selection.profile_id = Some("openai-profile".into());
    config.translation.model_selection.model.clear();
    config.resolve_model_assignments();
    let missing_model = config.validate_settings_detailed().unwrap_err();
    assert_eq!(missing_model.code, "settings.translation_model_required");

    config.asr.api_profiles.push(ApiProfile {
        id: "deepl-profile".into(),
        name: "DeepL".into(),
        provider: "deepl".into(),
        enabled_capabilities: vec!["text_translation".into()],
        ..ApiProfile::default()
    });
    config.translation.model_selection.profile_id = Some("deepl-profile".into());
    config.translation.speaker_targets[0].target_language = "tlh-Latn".into();
    config.resolve_model_assignments();
    let unsupported_language = config.validate_settings_detailed().unwrap_err();
    assert_eq!(
        unsupported_language.code,
        "settings.translation_language_unsupported"
    );
    assert_eq!(
        unsupported_language.params,
        Some(serde_json::json!({ "language": "tlh-Latn" }))
    );
}

#[test]
fn ocr_vision_mode_inherits_defaults_and_validates_cleanly() {
    let mut config = AppConfig::default();
    assert!(!config.ocr.use_vision_model);

    config.asr.api_profiles.push(ApiProfile {
        id: "vision-one".into(),
        name: "Vision".into(),
        provider: OPENAI_PROVIDER.into(),
        enabled_capabilities: vec![crate::providers::CAPABILITY_IMAGE_UNDERSTANDING.into()],
        ..ApiProfile::default()
    });
    config.model_defaults.vision = ModelBinding {
        backend: TranslationBackend::Api,
        profile_id: Some("vision-one".into()),
        model: "gpt-4o".into(),
    };
    config.ocr.use_vision_model = true;
    config.ocr.desktop_enabled = true;
    config.ocr.targets.clear(); // source-only OCR is valid in vision mode
    config.resolve_model_assignments();

    assert_eq!(
        config.ocr.vision_model.profile_id.as_deref(),
        Some("vision-one")
    );
    assert_eq!(config.ocr.vision_model.model, "gpt-4o");
    assert!(config.validate_settings().is_ok());

    config.ocr.vision_model.use_default_model = false;
    config.ocr.vision_model.model.clear();
    assert!(config.validate_settings().is_err());

    let legacy: Result<AppConfig, _> = serde_json::from_str(r#"{"ocr":{"backend":"vision"}}"#);
    assert!(legacy.is_err());
}

#[test]
fn managed_index_translate_profile_validates_without_saved_profile() {
    let mut config = AppConfig::default();
    config.model_defaults.translation = ModelBinding {
        backend: TranslationBackend::Api,
        profile_id: Some(crate::providers::MANAGED_INDEX_TRANSLATE_PROFILE_ID.into()),
        model: "Index-Translate-35B-A3B".into(),
    };
    config.translation.mode = "manual".into();
    config.resolve_model_assignments();
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles.push(ApiProfile {
        id: crate::providers::MANAGED_INDEX_TRANSLATE_PROFILE_ID.into(),
        name: "Index-Translate".into(),
        provider: crate::providers::INDEX_TRANSLATE_PROVIDER.into(),
        enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
        auth_mode: crate::config::ApiAuthMode::None,
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_err());
}
