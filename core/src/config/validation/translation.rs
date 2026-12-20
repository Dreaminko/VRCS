use std::collections::HashSet;

use super::SettingsValidationError;
use crate::config::{
    ApiProfile, TranslationBackend, TranslationConfig, TranslationPromptConfig,
    TranslationTargetConfig,
};
use crate::providers;

pub(super) fn validate_translation(
    translation: &TranslationConfig,
    profiles: &[ApiProfile],
    live_service: &str,
) -> Result<(), SettingsValidationError> {
    validate_translation_prompt(&translation.prompt)?;
    if !["disabled", "manual", "automatic"].contains(&translation.mode.as_str()) {
        return Err(format!("Unsupported translation mode: {}", translation.mode).into());
    }
    let use_default_model = translation.model_selection.use_default_model;
    validate_translation_targets(
        "speaker",
        &translation.speaker_targets,
        profiles,
        translation.mode != "disabled",
        use_default_model,
        if translation.mode == "automatic" {
            live_service
        } else {
            ""
        },
    )?;
    validate_translation_targets(
        "microphone",
        &translation.microphone_targets,
        profiles,
        translation.mode != "disabled",
        use_default_model,
        if translation.mode == "automatic" {
            live_service
        } else {
            ""
        },
    )
}

pub(super) fn validate_translation_targets(
    source: &str,
    targets: &[TranslationTargetConfig],
    profiles: &[ApiProfile],
    require_profile: bool,
    use_default_model: bool,
    live_service: &str,
) -> Result<(), SettingsValidationError> {
    if !(1..=3).contains(&targets.len()) {
        return Err(
            format!("Translation {source} targets must contain between 1 and 3 entries").into(),
        );
    }
    let mut languages = HashSet::new();
    for (index, target) in targets.iter().enumerate() {
        if let Some(control) = &target.reasoning_control {
            control.validate()?;
        }
        if !languages.insert(target.target_language.to_ascii_lowercase()) {
            return Err(format!("Translation {source} target languages must be unique").into());
        }
        if providers::is_live_translation(live_service) && index == 0 {
            if !providers::is_valid_translation_language(&target.target_language) {
                return Err(format!(
                    "Invalid {source} translation target language: {}",
                    target.target_language
                )
                .into());
            }
            providers::validate_live_translation_language(live_service, &target.target_language)
                .map_err(|detail| {
                    SettingsValidationError::with_params(
                        "settings.translation_language_unsupported",
                        serde_json::json!({ "language": target.target_language }),
                        detail,
                    )
                })?;
            continue;
        }
        if target.use_default_model && !require_profile {
            // Optional followers retain unavailable bindings for diagnostics and provider repair.
            continue;
        }
        if target.backend == TranslationBackend::PlamoLocal {
            if target.profile_id.is_some() {
                return Err(format!(
                    "A local PLaMo translation binding cannot select an API profile for {}",
                    target.target_language
                )
                .into());
            }
            if target.model != crate::translation::MODEL_ID {
                return Err(format!(
                    "The local PLaMo translation model must be {}",
                    crate::translation::MODEL_ID
                )
                .into());
            }
            if target.thinking_enabled || target.reasoning_control.is_some() {
                return Err("Local PLaMo translation does not support reasoning controls".into());
            }
            if !crate::translation::plamo_supports_language(&target.target_language) {
                return Err(SettingsValidationError::with_params(
                    "settings.translation_language_unsupported",
                    serde_json::json!({ "language": target.target_language }),
                    format!(
                        "PLaMo does not support target language: {}",
                        target.target_language
                    ),
                ));
            }
            continue;
        }
        if !providers::is_valid_translation_language(&target.target_language) {
            return Err(format!(
                "Invalid {source} translation target language: {}",
                target.target_language
            )
            .into());
        }
        let Some(profile_id) = target.profile_id.as_deref() else {
            if require_profile {
                let code = if use_default_model {
                    "settings.translation_default_model_missing"
                } else {
                    "settings.translation_profile_missing"
                };
                return Err(SettingsValidationError::coded(
                    code,
                    format!(
                        "A translation API profile must be selected for {}",
                        target.target_language
                    ),
                ));
            }
            continue;
        };
        let profile = providers::find_profile(profiles, profile_id).ok_or_else(|| {
            SettingsValidationError::coded(
                "settings.translation_profile_unavailable",
                "The selected translation API profile does not exist",
            )
        })?;
        if !providers::supports_translation(profile.as_ref()) {
            return Err(SettingsValidationError::coded(
                "settings.translation_profile_unavailable",
                "The selected API profile does not support translation",
            ));
        }
        if !providers::supports_translation_language(profile.as_ref(), &target.target_language) {
            return Err(SettingsValidationError::with_params(
                "settings.translation_language_unsupported",
                serde_json::json!({ "language": target.target_language }),
                format!(
                    "The selected API profile does not support target language: {}",
                    target.target_language
                ),
            ));
        }
        if providers::supports_llm_models(profile.as_ref()) && target.model.trim().is_empty() {
            return Err(SettingsValidationError::coded(
                "settings.translation_model_required",
                "The LLM translation model cannot be empty",
            ));
        }
    }
    Ok(())
}

pub fn validate_translation_prompt(prompt: &TranslationPromptConfig) -> Result<(), String> {
    if prompt.system_prompt.chars().count() > 8_000 {
        return Err("Translation system prompt cannot exceed 8000 characters".into());
    }
    validate_prompt_variables(&prompt.system_prompt)?;
    if !(1..=50).contains(&prompt.max_messages) {
        return Err("Translation context max_messages must be between 1 and 50".into());
    }
    if !(200..=12_000).contains(&prompt.max_chars) {
        return Err("Translation context max_chars must be between 200 and 12000".into());
    }
    Ok(())
}

fn validate_prompt_variables(template: &str) -> Result<(), String> {
    let mut start = None;
    for (index, character) in template.char_indices() {
        match (character, start) {
            ('{', None) => start = Some(index + 1),
            ('{', Some(_)) => {
                return Err("Translation system prompt contains a nested variable".into());
            }
            ('}', Some(variable_start)) => {
                let variable = &template[variable_start..index];
                if !["source_language", "target_language", "glossary", "context"]
                    .contains(&variable)
                {
                    return Err(format!(
                        "Unsupported translation prompt variable: {{{variable}}}"
                    ));
                }
                start = None;
            }
            ('}', None) => {
                return Err("Translation system prompt contains an unmatched closing brace".into());
            }
            _ => {}
        }
    }
    if start.is_some() {
        return Err("Translation system prompt contains an unclosed variable".into());
    }
    Ok(())
}
