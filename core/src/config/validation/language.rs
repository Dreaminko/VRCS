use std::collections::HashSet;

use super::SettingsValidationError;
use super::recognition::validate_asr_language_list;
use super::translation::validate_translation_targets;
use crate::config::{ApiProfile, LanguagePreset};

pub(super) fn validate_language_presets(
    presets: &[LanguagePreset],
    profiles: &[ApiProfile],
    live_service: &str,
    use_default_model: bool,
) -> Result<(), SettingsValidationError> {
    if presets.len() > 5 {
        return Err("Language presets cannot exceed 5 entries".into());
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for preset in presets {
        if uuid::Uuid::parse_str(&preset.id).is_err() || !ids.insert(preset.id.as_str()) {
            return Err("Language preset IDs must be unique UUIDs".into());
        }
        let name = preset.name.trim();
        if name.is_empty() || name.chars().count() > 40 || !names.insert(name.to_ascii_lowercase())
        {
            return Err(
                "Language preset names must be unique and contain 1 to 40 characters".into(),
            );
        }
        validate_asr_language_list(
            &preset.speaker_recognition_languages,
            "preset speaker recognition language",
        )?;
        validate_asr_language_list(
            &preset.microphone_recognition_languages,
            "preset microphone recognition language",
        )?;
        if !["disabled", "manual", "automatic"].contains(&preset.translation_mode.as_str()) {
            return Err(format!(
                "Unsupported preset translation mode: {}",
                preset.translation_mode
            )
            .into());
        }
        validate_translation_targets(
            "preset speaker",
            &preset.speaker_targets,
            profiles,
            preset.translation_mode != "disabled",
            use_default_model,
            if preset.translation_mode == "automatic" {
                live_service
            } else {
                ""
            },
        )?;
        validate_translation_targets(
            "preset microphone",
            &preset.microphone_targets,
            profiles,
            preset.translation_mode != "disabled",
            use_default_model,
            if preset.translation_mode == "automatic" {
                live_service
            } else {
                ""
            },
        )?;
        if !["preferred_only", "round_robin", "all_languages"]
            .contains(&preset.osc_translation_strategy.as_str())
        {
            return Err(format!(
                "Unsupported preset OSC translation strategy: {}",
                preset.osc_translation_strategy
            )
            .into());
        }
    }
    Ok(())
}
