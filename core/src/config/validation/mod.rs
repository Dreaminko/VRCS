mod audio;
mod conversation_titles;
mod glossary;
mod glossary_url;
mod integrations;
mod language;
mod model_assignment;
mod ocr;
mod recognition;
mod ruby;
mod runtime;
mod shared;
mod translation;
mod vr_overlay;

#[cfg(test)]
pub(super) use audio::validate_audio;
#[cfg(test)]
pub(super) use glossary::validate_glossary;
pub use glossary::{
    MAX_EFFECTIVE_GLOSSARY_ENTRIES, MAX_STORED_GLOSSARY_ENTRIES, canonical_glossary_language_tag,
    contains_glossary_control_marker, is_safe_glossary_id, validate_glossary_entries,
};
pub use glossary_url::{
    is_glossary_loopback_url, is_safe_glossary_ip, validate_glossary_source_url,
    validate_glossary_target_url,
};
pub use recognition::ASR_LANGUAGES;
pub(crate) use shared::is_vrchat_user_id;
pub use shared::validate_gpu_preference;
pub use translation::validate_translation_prompt;

use super::AppConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsValidationError {
    pub code: &'static str,
    pub detail: String,
    pub params: Option<serde_json::Value>,
}

impl SettingsValidationError {
    pub(super) fn invalid(detail: impl Into<String>) -> Self {
        Self {
            code: "settings.invalid",
            detail: detail.into(),
            params: None,
        }
    }

    pub(super) fn coded(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            params: None,
        }
    }

    pub(super) fn with_params(
        code: &'static str,
        params: serde_json::Value,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code,
            detail: detail.into(),
            params: Some(params),
        }
    }
}

impl From<String> for SettingsValidationError {
    fn from(detail: String) -> Self {
        Self::invalid(detail)
    }
}

impl From<&str> for SettingsValidationError {
    fn from(detail: &str) -> Self {
        Self::invalid(detail)
    }
}

impl AppConfig {
    /// Full structural validation shared by config file loading and `PUT /api/settings`.
    pub fn validate_settings(&self) -> Result<(), String> {
        self.validate_settings_detailed()
            .map_err(|error| error.detail)
    }

    pub fn validate_settings_detailed(&self) -> Result<(), SettingsValidationError> {
        runtime::validate_runtime(
            &self.server,
            &self.storage,
            &self.external_api,
            &self.mcp,
            &self.lan_server,
            &self.lan_display,
            &self.vrcx,
        )?;
        audio::validate_audio(&self.audio, &self.vad)?;
        recognition::validate_recognition_options(&self.asr)?;
        recognition::validate_api_profiles(&self.asr)?;
        model_assignment::validate_model_assignments(self)?;
        glossary::validate_glossary(&self.glossary)?;
        translation::validate_translation(
            &self.translation,
            &self.asr.api_profiles,
            &self.asr.backend,
        )?;
        language::validate_language_presets(
            &self.language_presets,
            &self.asr.api_profiles,
            &self.asr.backend,
            self.translation.model_selection.use_default_model,
        )?;
        integrations::validate_osc(&self.osc, &self.unitext, &self.features)?;
        integrations::validate_unitext(&self.unitext)?;
        recognition::validate_recognition_models(&self.asr, &self.vad)?;
        integrations::validate_anki(&self.anki)?;
        vr_overlay::validate_vr_overlay(&self.vr_overlay)?;
        ocr::validate_vision(self)?;
        conversation_titles::validate_conversation_titles(self)?;
        runtime::validate_vrchat_player_id(&self.vrchat_player_id)?;
        ocr::validate_ocr(self)?;
        ruby::validate_ruby(&self.ruby)?;
        Ok(())
    }
}
