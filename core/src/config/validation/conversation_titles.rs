use super::SettingsValidationError;
use super::shared::contains_control;
use crate::config::{AppConfig, TITLE_OUTPUT_LANGUAGES};
use crate::providers;

pub(super) fn validate_conversation_titles(
    config: &AppConfig,
) -> Result<(), SettingsValidationError> {
    let titles = &config.conversation_titles;
    if titles.model.len() > 256 || contains_control(&titles.model) {
        return Err(
            "conversation_titles.model must not exceed 256 bytes or contain control characters"
                .into(),
        );
    }
    if titles.output_language != "auto"
        && !TITLE_OUTPUT_LANGUAGES
            .iter()
            .any(|(code, _)| *code == titles.output_language)
    {
        return Err("Unsupported conversation_titles.output_language".into());
    }
    if let Some(id) = &titles.profile_id
        && (id.is_empty() || id.len() > 64 || contains_control(id))
    {
        return Err("Invalid conversation_titles.profile_id".into());
    }
    if titles.auto_generate || titles.auto_generate_summary {
        let Some(profile_id) = titles.profile_id.as_deref() else {
            let code = if titles.use_default_model {
                "settings.conversation_titles_default_model_missing"
            } else {
                "settings.conversation_titles_profile_missing"
            };
            return Err(SettingsValidationError::coded(
                code,
                "Select a text generation profile for conversation titles",
            ));
        };
        let profile =
            providers::find_profile(&config.asr.api_profiles, profile_id).ok_or_else(|| {
                SettingsValidationError::coded(
                    "settings.conversation_titles_profile_unavailable",
                    "Select a text generation profile for conversation titles",
                )
            })?;
        providers::resolve_profile_capability(
            profile.as_ref(),
            providers::CAPABILITY_TEXT_GENERATION,
        )
        .map_err(|detail| {
            SettingsValidationError::coded(
                "settings.conversation_titles_profile_unavailable",
                detail,
            )
        })?;
        if titles.model.trim().is_empty() {
            return Err(SettingsValidationError::coded(
                "settings.conversation_titles_model_required",
                "Select a model for conversation titles",
            ));
        }
    }
    Ok(())
}
