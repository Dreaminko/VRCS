use std::collections::HashSet;

use super::SettingsValidationError;
use super::shared::validate_gpu_preference;
use crate::config::{AsrConfig, QWEN_MANAGED_BACKEND, VadConfig};
use crate::providers::{self, CAPABILITY_SPEECH_TO_TEXT, SERVICE_FUN_ASR_REALTIME};

pub const ASR_LANGUAGES: [&str; 14] = [
    "zh", "en", "ja", "ko", "yue", "es", "fr", "de", "ru", "pt", "it", "th", "vi", "id",
];
pub const MAX_ASR_PREFERRED_LANGUAGES: usize = 4;

pub(super) fn validate_asr_language_list(languages: &[String], label: &str) -> Result<(), String> {
    if languages.len() > MAX_ASR_PREFERRED_LANGUAGES {
        return Err(format!(
            "{label} cannot exceed {MAX_ASR_PREFERRED_LANGUAGES} languages"
        ));
    }
    let mut seen = HashSet::new();
    for language in languages {
        if !ASR_LANGUAGES.contains(&language.as_str()) {
            return Err(format!("Unsupported {label}: {language}"));
        }
        if !seen.insert(language.as_str()) {
            return Err(format!("Duplicate {label}: {language}"));
        }
    }
    Ok(())
}

pub(super) fn validate_recognition_options(asr: &AsrConfig) -> Result<(), SettingsValidationError> {
    if asr.backend != QWEN_MANAGED_BACKEND && providers::recognition_service(&asr.backend).is_none()
    {
        return Err(format!("Unsupported recognition backend: {}", asr.backend).into());
    }
    validate_asr_language_list(&asr.speaker_languages, "speaker recognition language")?;
    validate_asr_language_list(&asr.microphone_languages, "microphone recognition language")?;
    if let Some((_, service)) = providers::recognition_service(&asr.backend) {
        for (channel, languages) in [
            ("speaker", &asr.speaker_languages),
            ("microphone", &asr.microphone_languages),
        ] {
            providers::validate_recognition_languages_detailed(service, languages).map_err(
                |error| {
                    SettingsValidationError::with_params(
                        "settings.recognition_language_unsupported",
                        serde_json::json!({
                            "channel": channel,
                            "service_id": error.service_id,
                            "language": error.language,
                            "supported": error.supported,
                        }),
                        error.detail,
                    )
                },
            )?;
        }
    }
    if !asr.managed_qwen.package_id.is_empty()
        && !providers::is_supported_qwen_package(&asr.managed_qwen.package_id)
    {
        return Err(format!(
            "Unsupported managed Qwen ASR package: {}",
            asr.managed_qwen.package_id
        )
        .into());
    }
    if !["auto", "cpu", "gpu"].contains(&asr.managed_qwen.device.as_str()) {
        return Err(format!(
            "Unsupported managed Qwen ASR device: {}",
            asr.managed_qwen.device
        )
        .into());
    }
    if let Some(gpu_device) = &asr.managed_qwen.gpu_device {
        validate_gpu_preference(gpu_device)?;
    }
    if asr.backend != QWEN_MANAGED_BACKEND && !asr.service_settings.contains_key(&asr.backend) {
        return Err(format!(
            "Recognition service settings are missing for backend: {}",
            asr.backend
        )
        .into());
    }
    Ok(())
}

pub(super) fn validate_recognition_models(asr: &AsrConfig, vad: &VadConfig) -> Result<(), String> {
    for (service_id, settings) in &asr.service_settings {
        let (_, service) = providers::recognition_service(service_id)
            .ok_or_else(|| format!("Unsupported recognition service settings: {service_id}"))?;
        if !providers::recognition_model_supported(service, &settings.model) {
            return Err(format!(
                "Unsupported model for recognition service {service_id}: {}",
                settings.model
            ));
        }
        if service_id == providers::SERVICE_QWEN_LIVE_TRANSLATE
            && providers::endpoints::alibaba::is_legacy_qwen_live_translate_model(&settings.model)
        {
            return Err(
                providers::endpoints::alibaba::legacy_qwen_live_translate_error(&settings.model),
            );
        }
        if let Some(max_chars) = service.context_max_chars {
            if settings.context.chars().count() > max_chars {
                return Err(format!(
                    "Recognition service {service_id} context cannot exceed {max_chars} characters"
                ));
            }
        } else if !settings.context.is_empty() {
            return Err(format!(
                "Recognition service {service_id} does not support context"
            ));
        }
    }
    if asr.backend == SERVICE_FUN_ASR_REALTIME && vad.silence_seconds < 0.2 {
        return Err("Fun-ASR realtime recognition requires at least 0.2 seconds of silence".into());
    }
    Ok(())
}

pub(super) fn validate_api_profiles(asr: &AsrConfig) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for profile in &asr.api_profiles {
        if profile.id == providers::MANAGED_LLAMA_PROFILE_ID
            || profile.provider == providers::LOCAL_LLAMA_PROVIDER
        {
            return Err(
                "Managed local llama.cpp profiles cannot be stored as user API profiles".into(),
            );
        }
        if profile.id == providers::MANAGED_INDEX_TRANSLATE_PROFILE_ID {
            return Err(
                "Built-in Index-Translate profile cannot be stored as a user API profile".into(),
            );
        }
        let valid_id = !profile.id.is_empty()
            && profile.id.len() <= 64
            && profile
                .id
                .bytes()
                .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'-' | b'_'));
        if !valid_id || !ids.insert(profile.id.as_str()) {
            return Err("An API profile ID is invalid or duplicated".into());
        }
        let name = profile.name.trim();
        if name.is_empty() || name.chars().count() > 50 {
            return Err("An API profile name must contain 1 to 50 characters".into());
        }
        if !names.insert((profile.provider.as_str(), name.to_lowercase())) {
            return Err(format!(
                "API profile names must be unique per provider: {name}"
            ));
        }
        providers::validate_profile(profile)?;
    }

    if asr.backend == QWEN_MANAGED_BACKEND {
        return Ok(());
    }
    let Some(active_id) = asr.active_profile_id.as_deref() else {
        return Ok(());
    };
    let active_profile = asr
        .api_profiles
        .iter()
        .find(|profile| profile.id == active_id)
        .ok_or_else(|| "The active recognition API profile does not exist".to_string())?;
    if !active_profile
        .enabled_capabilities
        .iter()
        .any(|capability| capability == CAPABILITY_SPEECH_TO_TEXT)
    {
        return Err("The active API profile has not enabled speech recognition".into());
    }
    providers::resolve_profile_service(active_profile, &asr.backend).map_err(|error| {
        format!("The active API profile does not match the recognition service: {error}")
    })?;
    Ok(())
}
