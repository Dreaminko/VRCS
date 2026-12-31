use serde_json::{Value, json};

use crate::config::{ApiProfile, AppConfig, LanguagePreset, TranslationTargetConfig};
use crate::providers::{
    self, BaseUrlPolicy, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT,
    CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION, ProviderCategory,
};

pub(super) fn profile_usages(config: &AppConfig, profile_id: &str) -> Vec<Value> {
    let mut config = config.clone();
    config.resolve_model_assignments();
    profile_usages_resolved(&config, profile_id)
}

pub(super) fn profile_usages_resolved(config: &AppConfig, profile_id: &str) -> Vec<Value> {
    let mut usages = Vec::new();
    if config.asr.active_profile_id.as_deref() == Some(profile_id) {
        usages.push(json!({ "kind": "transcription", "capability": CAPABILITY_SPEECH_TO_TEXT }));
    }
    for (binding, kind, capability) in [
        (
            &config.model_defaults.text,
            "model_default_text",
            CAPABILITY_TEXT_GENERATION,
        ),
        (
            &config.model_defaults.vision,
            "model_default_vision",
            CAPABILITY_IMAGE_UNDERSTANDING,
        ),
        (
            &config.model_defaults.translation,
            "model_default_translation",
            CAPABILITY_TEXT_TRANSLATION,
        ),
    ] {
        if binding.profile_id.as_deref() == Some(profile_id) {
            usages.push(json!({ "kind": kind, "capability": capability }));
        }
    }
    for (selection, kind) in [
        (&config.translation.model_selection, "translation"),
        (&config.ocr.model_selection, "ocr_translation"),
    ] {
        if selection.profile_id.as_deref() == Some(profile_id) {
            usages.push(json!({
                "kind": kind, "capability": CAPABILITY_TEXT_TRANSLATION,
                "scope": "model_selection",
            }));
        }
    }
    for (scope, targets) in [
        ("speaker", &config.translation.speaker_targets),
        ("microphone", &config.translation.microphone_targets),
    ] {
        append_target_usages(
            &mut usages,
            targets,
            profile_id,
            "translation",
            Some(scope),
            None,
        );
    }
    append_target_usages(
        &mut usages,
        &config.ocr.targets,
        profile_id,
        "ocr_translation",
        None,
        None,
    );
    for preset in &config.language_presets {
        for (scope, targets) in [
            ("speaker", &preset.speaker_targets),
            ("microphone", &preset.microphone_targets),
        ] {
            append_target_usages(
                &mut usages,
                targets,
                profile_id,
                "language_preset",
                Some(scope),
                Some(preset),
            );
        }
    }
    for (used, kind, capability) in [
        (
            config.vision.profile_id.as_deref() == Some(profile_id),
            "vision",
            CAPABILITY_IMAGE_UNDERSTANDING,
        ),
        (
            config.conversation_titles.profile_id.as_deref() == Some(profile_id),
            "conversation_titles",
            CAPABILITY_TEXT_GENERATION,
        ),
        (
            config.learning_ai.profile_id.as_deref() == Some(profile_id),
            "learning_ai",
            CAPABILITY_TEXT_GENERATION,
        ),
    ] {
        if used {
            usages.push(json!({ "kind": kind, "capability": capability }));
        }
    }
    usages
}

fn append_target_usages(
    usages: &mut Vec<Value>,
    targets: &[TranslationTargetConfig],
    profile_id: &str,
    kind: &str,
    scope: Option<&str>,
    preset: Option<&LanguagePreset>,
) {
    for (index, target) in targets.iter().enumerate() {
        if target.profile_id.as_deref() != Some(profile_id) {
            continue;
        }
        let mut usage = json!({
            "kind": kind, "capability": CAPABILITY_TEXT_TRANSLATION,
            "index": index, "target_language": target.target_language,
        });
        if let Some(scope) = scope {
            usage["scope"] = json!(scope);
        }
        if let Some(preset) = preset {
            usage["preset_id"] = json!(preset.id);
            usage["preset_name"] = json!(preset.name);
        }
        usages.push(usage);
    }
}

pub(super) fn profile_side_effects(
    current: &AppConfig,
    candidate: &AppConfig,
    profile_id: &str,
) -> Vec<Value> {
    let remaining = profile_usages(candidate, profile_id);
    profile_usages(current, profile_id)
        .into_iter()
        .filter(|usage| {
            !remaining.contains(usage)
                || usage["capability"].as_str().is_some_and(|capability| {
                    candidate
                        .asr
                        .api_profiles
                        .iter()
                        .find(|profile| profile.id == profile_id)
                        .is_none_or(|profile| {
                            providers::resolve_profile_capability(profile, capability).is_err()
                        })
                })
        })
        .collect()
}

pub(super) fn connection_origin_changed(previous: &ApiProfile, updated: &ApiProfile) -> bool {
    let origin = |profile: &ApiProfile| {
        profile
            .base_url
            .as_deref()
            .and_then(|url| reqwest::Url::parse(url).ok())
            .map(|url| url.origin())
    };
    origin(previous) != origin(updated)
}

pub(super) fn credential_reconfirmation_required(
    previous: &ApiProfile,
    updated: &ApiProfile,
    api_key_supplied: bool,
    credential_configured: bool,
) -> bool {
    updated.requires_api_key()
        && !api_key_supplied
        && credential_configured
        && (connection_origin_changed(previous, updated) || !previous.requires_api_key())
}

pub(super) fn config_uses_managed_llama(config: &AppConfig) -> bool {
    let id = Some(providers::MANAGED_LLAMA_PROFILE_ID);
    config.model_defaults.text.profile_id.as_deref() == id
        || config.model_defaults.translation.profile_id.as_deref() == id
        || config.model_defaults.vision.profile_id.as_deref() == id
        || config.translation.model_selection.profile_id.as_deref() == id
        || config.ocr.model_selection.profile_id.as_deref() == id
        || config.ocr.vision_model.profile_id.as_deref() == id
        || config.vision.profile_id.as_deref() == id
        || config.conversation_titles.profile_id.as_deref() == id
        || config.learning_ai.profile_id.as_deref() == id
        || config
            .translation
            .speaker_targets
            .iter()
            .any(|t| t.profile_id.as_deref() == id)
        || config
            .translation
            .microphone_targets
            .iter()
            .any(|t| t.profile_id.as_deref() == id)
        || config
            .ocr
            .targets
            .iter()
            .any(|t| t.profile_id.as_deref() == id)
}

pub(super) fn normalize_profile_fields(
    profile: &mut ApiProfile,
) -> Result<(), providers::ProfileValidationError> {
    let provider = providers::definition(&profile.provider).ok_or_else(|| {
        providers::ProfileValidationError::new(
            "provider",
            format!("Unsupported API provider: {}", profile.provider),
        )
    })?;
    profile.name = profile.name.trim().to_string();
    if profile.name.is_empty() {
        profile.name = provider.display_name.to_string();
    }
    if profile.name.chars().count() > 50 {
        return Err(providers::ProfileValidationError::new(
            "name",
            "An API profile name must contain 1 to 50 characters",
        ));
    }
    profile.region = trimmed_option(profile.region.take());
    profile.workspace_id = trimmed_option(profile.workspace_id.take());
    profile.base_url = trimmed_option(profile.base_url.take());
    profile.tls_cert_sha256 = trimmed_option(profile.tls_cert_sha256.take()).map(|fp| {
        crate::lan_server::tls::normalize_fingerprint(&fp)
            .unwrap_or_else(|_| fp.to_ascii_lowercase())
    });
    profile.thinking_mode = trimmed_option(profile.thinking_mode.take());
    if !providers::endpoint(&profile.provider).is_some_and(|spec| spec.supports_thinking_mode()) {
        profile.thinking_mode = None;
    }
    for capability in &mut profile.enabled_capabilities {
        *capability = capability.trim().to_string();
    }

    match provider.connection.base_url {
        BaseUrlPolicy::Fixed(_) => {
            profile.region = None;
            profile.workspace_id = None;
            profile.base_url = None;
        }
        BaseUrlPolicy::Regional => {
            profile.base_url = None;
            if let Some(normalize) =
                providers::endpoint(&profile.provider).and_then(|spec| spec.normalize_profile)
            {
                normalize(profile);
            } else if providers::endpoint(&profile.provider)
                .is_some_and(|spec| spec.connection_fields.is_empty())
            {
                profile.region = None;
                profile.workspace_id = None;
            }
        }
        BaseUrlPolicy::Editable(default) => {
            profile.region = None;
            profile.workspace_id = None;
            if profile.base_url.is_none() && !default.is_empty() {
                profile.base_url = Some(default.into());
            }
            if let Some(normalize) =
                providers::endpoint(&profile.provider).and_then(|spec| spec.normalize_profile)
            {
                normalize(profile);
            }
        }
    }

    match provider.category {
        ProviderCategory::CloudProvider => {
            profile.auth_mode = provider.connection.auth_mode;
            profile.is_local = false;
        }
        ProviderCategory::LocalService => {
            profile.auth_mode = provider.connection.auth_mode;
            profile.is_local = true;
        }
        ProviderCategory::CustomProtocol => {}
    }
    if provider.connection.allow_custom_headers {
        for header in &mut profile.headers {
            header.name = header.name.trim().to_string();
        }
        profile.headers.retain(|header| !header.name.is_empty());
    } else {
        profile.headers.clear();
    }
    providers::validate_profile_fields(profile)
}

fn trimmed_option(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(super) fn apply_profile_compatibility_fallbacks(config: &mut AppConfig, profile: &ApiProfile) {
    config.resolve_model_assignments();
    if config.asr.active_profile_id.as_deref() == Some(profile.id.as_str())
        && providers::resolve_profile_service(profile, &config.asr.backend).is_err()
    {
        disable_cloud_recognition(config);
    }
    if uses_translation_profile(config, &profile.id) && !providers::supports_translation(profile) {
        disable_translation_profile(config, &profile.id);
    }
    if providers::resolve_profile_capability(profile, CAPABILITY_IMAGE_UNDERSTANDING).is_err() {
        disable_vision_profile(config, &profile.id);
    }
    if providers::resolve_profile_capability(profile, CAPABILITY_TEXT_GENERATION).is_err() {
        disable_title_profile(config, &profile.id);
    }
    config.resolve_model_assignments();
}

pub(super) fn clear_model_bindings(config: &mut AppConfig, profile_id: &str) {
    for binding in [
        &mut config.model_defaults.text,
        &mut config.model_defaults.translation,
        &mut config.model_defaults.vision,
    ] {
        if binding.profile_id.as_deref() == Some(profile_id) {
            binding.profile_id = None;
        }
    }
    for selection in [
        &mut config.translation.model_selection,
        &mut config.ocr.model_selection,
    ] {
        if selection.profile_id.as_deref() == Some(profile_id) {
            selection.profile_id = None;
        }
    }
    if config.learning_ai.profile_id.as_deref() == Some(profile_id) {
        config.learning_ai.profile_id = None;
    }
    if config.ocr.vision_model.profile_id.as_deref() == Some(profile_id) {
        config.ocr.vision_model.profile_id = None;
        config.ocr.vision_model.model.clear();
        config.ocr.vision_model.reasoning_control = None;
    }
}

pub(super) fn disable_vision_profile(config: &mut AppConfig, profile_id: &str) {
    if config.vision.profile_id.as_deref() == Some(profile_id) {
        config.vision.enabled = false;
        config.vision.profile_id = None;
    }
    if config.ocr.vision_model.profile_id.as_deref() == Some(profile_id) {
        config.ocr.vision_model.profile_id = None;
        config.ocr.vision_model.model.clear();
        config.ocr.vision_model.reasoning_control = None;
        if config.ocr.use_vision_model {
            config.ocr.enabled = false;
            config.ocr.desktop_enabled = false;
        }
    }
}

pub(super) fn disable_title_profile(config: &mut AppConfig, profile_id: &str) {
    let titles = &mut config.conversation_titles;
    if titles.profile_id.as_deref() == Some(profile_id) {
        titles.auto_generate = false;
        titles.profile_id = None;
    }
}

pub(super) fn disable_cloud_recognition(config: &mut AppConfig) {
    config.asr.backend = crate::config::QWEN_MANAGED_BACKEND.into();
    config.asr.active_profile_id = None;
}

pub(super) fn disable_translation_profile(config: &mut AppConfig, profile_id: &str) {
    for target in &mut config.ocr.targets {
        if target.profile_id.as_deref() == Some(profile_id) {
            target.profile_id = None;
            config.ocr.enabled = false;
            config.ocr.desktop_enabled = false;
        }
    }
    let global_uses_profile = config
        .translation
        .speaker_targets
        .iter()
        .chain(&config.translation.microphone_targets)
        .any(|target| target.profile_id.as_deref() == Some(profile_id));
    if global_uses_profile {
        config.translation.mode = "disabled".into();
    }
    for target in config
        .translation
        .speaker_targets
        .iter_mut()
        .chain(&mut config.translation.microphone_targets)
    {
        if target.profile_id.as_deref() == Some(profile_id) {
            target.profile_id = None;
        }
    }
    for preset in &mut config.language_presets {
        let uses_profile = preset
            .speaker_targets
            .iter()
            .chain(&preset.microphone_targets)
            .any(|target| target.profile_id.as_deref() == Some(profile_id));
        if uses_profile {
            preset.translation_mode = "disabled".into();
        }
        for target in preset
            .speaker_targets
            .iter_mut()
            .chain(&mut preset.microphone_targets)
        {
            if target.profile_id.as_deref() == Some(profile_id) {
                target.profile_id = None;
            }
        }
    }
}

pub(super) fn uses_translation_profile(config: &AppConfig, profile_id: &str) -> bool {
    uses_global_translation_profile(config, profile_id)
        || config
            .ocr
            .targets
            .iter()
            .any(|target| target.profile_id.as_deref() == Some(profile_id))
        || config.language_presets.iter().any(|preset| {
            preset
                .speaker_targets
                .iter()
                .chain(&preset.microphone_targets)
                .any(|target| target.profile_id.as_deref() == Some(profile_id))
        })
}

pub(super) fn uses_global_translation_profile(config: &AppConfig, profile_id: &str) -> bool {
    config
        .translation
        .speaker_targets
        .iter()
        .chain(&config.translation.microphone_targets)
        .any(|target| target.profile_id.as_deref() == Some(profile_id))
}
