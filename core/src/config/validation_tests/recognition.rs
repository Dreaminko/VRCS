use super::{set_translation_profile, text_capabilities};
use crate::config::{ApiAuthMode, ApiProfile, AppConfig, HttpHeaderConfig, QWEN_MANAGED_BACKEND};
use crate::providers::{
    self, ALIBABA_PROVIDER, CAPABILITY_SPEECH_TO_TEXT, GEMINI_PROVIDER, GROQ_PROVIDER,
    OLLAMA_PROVIDER, OPENAI_COMPATIBLE_PROVIDER, OPENAI_PROVIDER, SERVICE_FUN_ASR_REALTIME,
    SERVICE_GEMINI_TRANSCRIBE, SERVICE_GROQ_TRANSCRIPTION, SERVICE_OPENAI_REALTIME,
    SERVICE_QWEN_REALTIME,
};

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
    config.asr.backend = SERVICE_QWEN_REALTIME.into();
    config.validate_settings().unwrap();
}

#[test]
fn mimo_recognition_language_rejection_returns_structured_error_code_and_params() {
    let mut config = AppConfig::default();
    config.asr.backend = crate::providers::SERVICE_MIMO_TRANSCRIPTION.into();
    config.asr.speaker_languages = vec!["ru".into()];

    let speaker_error = config.validate_settings_detailed().unwrap_err();
    assert_eq!(
        speaker_error.code,
        "settings.recognition_language_unsupported"
    );
    assert_eq!(
        speaker_error.params,
        Some(serde_json::json!({
            "channel": "speaker",
            "service_id": crate::providers::SERVICE_MIMO_TRANSCRIPTION,
            "language": "ru",
            "supported": ["zh", "en"],
        }))
    );
    assert_eq!(
        speaker_error.detail,
        "Unsupported recognition language for mimo_transcription: ru. Use zh, en."
    );
    assert_eq!(
        config.validate_settings().unwrap_err(),
        speaker_error.detail
    );

    config.asr.speaker_languages.clear();
    config.asr.microphone_languages = vec!["ru".into()];

    let mic_error = config.validate_settings_detailed().unwrap_err();
    assert_eq!(mic_error.code, "settings.recognition_language_unsupported");
    assert_eq!(
        mic_error.params,
        Some(serde_json::json!({
            "channel": "microphone",
            "service_id": crate::providers::SERVICE_MIMO_TRANSCRIPTION,
            "language": "ru",
            "supported": ["zh", "en"],
        }))
    );
    assert_eq!(
        mic_error.detail,
        "Unsupported recognition language for mimo_transcription: ru. Use zh, en."
    );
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

#[test]
fn qwen_is_the_default_backend() {
    let config = AppConfig::default();
    assert_eq!(config.asr.backend, "qwen_realtime");
    assert!(config.asr.api_profiles.is_empty());
    assert!(config.validate_settings().is_ok());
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
    config.asr.api_profiles[0].base_url = Some("http://192.168.1.10:8080/v1".into());
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].base_url = Some("http://strata.local:8080/v1".into());
    assert!(config.validate_settings().is_ok());
    config.asr.api_profiles[0].base_url = Some("http://192.0.2.1/v1".into());
    config.asr.api_profiles[0].auth_mode = ApiAuthMode::None;
    assert!(config.validate_settings().is_ok());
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
    config.asr.api_profiles[0].auth_mode = ApiAuthMode::None;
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
        auth_mode: ApiAuthMode::None,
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
fn qwen_live_translate_rejects_legacy_35_and_30_models_with_upgrade_message() {
    for legacy in [
        "qwen3.5-livetranslate-flash-realtime",
        "qwen3.5-livetranslate-flash-realtime-2026-03-01",
        "qwen3-livetranslate-flash-realtime",
    ] {
        let mut config = AppConfig::default();
        config
            .asr
            .service_settings
            .get_mut(providers::SERVICE_QWEN_LIVE_TRANSLATE)
            .unwrap()
            .model = legacy.into();
        let error = config.validate_settings().unwrap_err();
        assert!(
            error.contains("qwen3.8-livetranslate-flash-realtime"),
            "expected upgrade guidance for {legacy}, got: {error}"
        );
    }

    let mut config = AppConfig::default();
    config
        .asr
        .service_settings
        .get_mut(providers::SERVICE_QWEN_LIVE_TRANSLATE)
        .unwrap()
        .model = "qwen3.8-livetranslate-flash-realtime".into();
    assert!(config.validate_settings().is_ok());
}

#[test]
fn alibaba_frankfurt_and_token_plan_regions_validate_as_documented() {
    let mut config = AppConfig::default();
    config.asr.api_profiles.push(ApiProfile {
        id: "alibaba-eu".into(),
        name: "Alibaba EU".into(),
        provider: ALIBABA_PROVIDER.into(),
        region: Some("germany_frankfurt".into()),
        workspace_id: None,
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    });
    assert!(
        config
            .validate_settings()
            .unwrap_err()
            .contains("Workspace ID")
    );
    config.asr.api_profiles[0].workspace_id = Some("ws-eu".into());
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles.push(ApiProfile {
        id: "token-plan-sg".into(),
        name: "Token Plan SG".into(),
        provider: providers::ALIBABA_TOKEN_PLAN_PROVIDER.into(),
        region: Some("singapore".into()),
        enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
        ..ApiProfile::default()
    });
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles[1].region = None;
    assert!(config.validate_settings().is_ok());

    config.asr.api_profiles[1].region = Some("invalid_region".into());
    assert!(config.validate_settings().is_err());
}
