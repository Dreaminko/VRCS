use crate::config::{
    ApiProfile, AppConfig, ModelBinding, TranslationBackend, VisionConfig, VrOcrConfig,
};
use crate::providers::OPENAI_PROVIDER;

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
    config.vision = VisionConfig::default();
    config.vision.display_seconds = f32::NAN;
    assert!(config.validate_settings().is_err());
    config.vision = VisionConfig::default();
    config.vision.wrist.as_mut().unwrap().offset_x_m = 0.6;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("vision.wrist")
    );
    config.vision = VisionConfig::default();
    config.vision.max_output_tokens = 0;
    assert!(config.validate_settings().is_ok());
    config.vision.max_output_tokens = 32_769;
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("vision.max_output_tokens")
    );
    config.vision = VisionConfig::default();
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
            tls_cert_sha256: (provider.id == crate::providers::VRCS_LAN_PROVIDER)
                .then(|| "a".repeat(64)),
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
    assert!(serde_json::from_value::<VisionConfig>(serde_json::json!({"unknown": true})).is_err());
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
    assert!(serde_json::from_value::<VisionConfig>(raw["vision"].clone()).is_err());
    let config = crate::config::migration::config_from_value(&raw).unwrap();
    config.validate_settings().unwrap();
    assert!(
        serde_json::to_value(&config.vision)
            .unwrap()
            .get("asr")
            .is_none()
    );
}

#[test]
fn ocr_config_defaults_disabled_and_rejects_unbounded_requests() {
    let default = serde_json::to_value(AppConfig::default()).unwrap();
    assert_eq!(default["ocr"]["enabled"], false);
    for patch in [
        serde_json::json!({"timeout_seconds":0}),
        serde_json::json!({"minimum_confidence":1.1}),
        serde_json::json!({"region_fraction":0.0}),
        serde_json::json!({"targets":[]}),
    ] {
        let mut config = default.clone();
        config["ocr"] = patch;
        let config: AppConfig = serde_json::from_value(config).unwrap();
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
    assert!(serde_json::from_value::<VrOcrConfig>(serde_json::json!({"backend":"cloud"})).is_err());
}

#[test]
fn ocr_device_preserves_cpu_defaults_and_round_trips_directml() {
    let legacy: VrOcrConfig = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(serde_json::to_value(legacy).unwrap()["device"], "cpu");
    let gpu: VrOcrConfig =
        serde_json::from_value(serde_json::json!({"device":"directml"})).unwrap();
    let serialized = serde_json::to_value(&gpu).unwrap();
    assert_eq!(serialized["device"], "directml");
    assert_eq!(
        serde_json::from_value::<VrOcrConfig>(serialized).unwrap(),
        gpu
    );
    assert!(
        serde_json::from_value::<VrOcrConfig>(serde_json::json!({"device":"invalid"})).is_err()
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
