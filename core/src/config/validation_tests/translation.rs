use super::{set_translation_profile, text_capabilities};
use crate::config::{
    ApiAuthMode, ApiProfile, AppConfig, DEFAULT_TRANSLATION_SYSTEM_PROMPT, ModelBinding,
    QWEN_MANAGED_BACKEND, TranslationBackend, TranslationPromptConfig, TranslationTargetConfig,
    validate_translation_prompt,
};
use crate::providers::{
    self, CAPABILITY_TEXT_TRANSLATION, DEEPL_PROVIDER, OLLAMA_PROVIDER, OPENAI_PROVIDER,
};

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
    config.translation.model_selection.backend = TranslationBackend::PlamoLocal;
    config.translation.model_selection.profile_id = None;
    config.translation.model_selection.model = crate::translation::MODEL_ID.into();
    for targets in [
        &mut config.translation.speaker_targets,
        &mut config.translation.microphone_targets,
    ] {
        for target in targets {
            target.use_default_model = false;
            target.backend = TranslationBackend::PlamoLocal;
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
    config.model_defaults.text.backend = TranslationBackend::PlamoLocal;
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
        .push(TranslationTargetConfig::new("zh-Hans"));
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Translation speaker target languages must be unique"
    );

    config.translation.speaker_targets = vec![
        TranslationTargetConfig::new("en"),
        TranslationTargetConfig::new("ja"),
        TranslationTargetConfig::new("fr"),
        TranslationTargetConfig::new("de"),
    ];
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "Translation speaker targets must contain between 1 and 3 entries"
    );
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
        enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
        auth_mode: ApiAuthMode::None,
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_err());
}
