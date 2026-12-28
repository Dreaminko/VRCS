use crate::app_ops::{AppOpError, AppOpResult};
use crate::config::{AppConfig, QWEN_MANAGED_BACKEND};
use crate::providers::{self, CAPABILITY_SPEECH_TO_TEXT, CAPABILITY_TEXT_TRANSLATION};

/// Check only new selections, against the server's profile catalog. Old, unavailable
/// bindings must not prevent the user from repairing a different setting.
pub(super) fn validate(current: &AppConfig, next: &AppConfig) -> AppOpResult<()> {
    let asr = &next.asr;
    let profiles = &current.asr.api_profiles;
    if asr.backend != QWEN_MANAGED_BACKEND
        && (asr.backend != current.asr.backend
            || asr.active_profile_id != current.asr.active_profile_id
            || asr.service_settings.get(&asr.backend).map(|s| &s.model)
                != current
                    .asr
                    .service_settings
                    .get(&asr.backend)
                    .map(|s| &s.model))
        && !asr.active_profile_id.as_deref().is_some_and(|id| {
            profiles.iter().any(|profile| {
                profile.id == id
                    && providers::resolve_profile_capability(profile, CAPABILITY_SPEECH_TO_TEXT)
                        .is_ok()
                    && providers::resolve_profile_service(profile, &asr.backend).is_ok()
            })
        })
    {
        return Err(AppOpError::unprocessable(
            "settings.recognition_profile_unavailable",
            "The selected recognition profile is missing or does not support this service",
        ));
    }

    let validate_translation = |profile_id: Option<&str>, model: &str| {
        let Some(id) = profile_id else {
            // Local PLaMo and unconfigured defaults have no API profile.
            return Ok(());
        };
        let service = providers::find_profile(profiles, id)
            .and_then(|profile| {
                providers::resolve_profile_capability(&profile, CAPABILITY_TEXT_TRANSLATION).ok()
            })
            .ok_or_else(|| {
                AppOpError::unprocessable(
                    "settings.translation_profile_unavailable",
                    "The selected API profile is missing or does not support translation",
                )
            })?;
        if service.service.supports_model_listing && model.trim().is_empty() {
            return Err(AppOpError::unprocessable(
                "settings.translation_model_required",
                "The translation model cannot be empty",
            ));
        }
        Ok(())
    };
    let default = &next.model_defaults.translation;
    if default != &current.model_defaults.translation {
        validate_translation(default.profile_id.as_deref(), &default.model)?;
    }
    for (old, selection) in [
        (
            &current.translation.model_selection,
            &next.translation.model_selection,
        ),
        (&current.ocr.model_selection, &next.ocr.model_selection),
    ] {
        if selection == old {
            continue;
        }
        if selection.use_default_model {
            validate_translation(default.profile_id.as_deref(), &default.model)?;
        } else {
            validate_translation(selection.profile_id.as_deref(), &selection.model)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ApiProfile;
    use crate::providers::{GROQ_PROVIDER, SERVICE_GROQ_TRANSCRIPTION, SERVICE_QWEN_REALTIME};

    fn configured() -> AppConfig {
        let mut config = AppConfig::default();
        config.asr.api_profiles.push(ApiProfile {
            id: "voice".into(),
            name: "Voice".into(),
            provider: GROQ_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..Default::default()
        });
        config
    }

    #[test]
    fn recognition_switch_checks_the_actual_profile_and_service() {
        let current = configured();
        let mut next = current.clone();
        next.asr.backend = SERVICE_GROQ_TRANSCRIPTION.into();
        next.asr.active_profile_id = Some("voice".into());
        validate(&current, &next).unwrap();

        next.asr.backend = SERVICE_QWEN_REALTIME.into();
        assert_eq!(
            validate(&current, &next).unwrap_err().code,
            "settings.recognition_profile_unavailable"
        );

        next.asr.backend = SERVICE_GROQ_TRANSCRIPTION.into();
        next.asr.active_profile_id = Some("deleted".into());
        next.asr.api_profiles[0].id = "deleted".into();
        assert_eq!(
            validate(&current, &next).unwrap_err().code,
            "settings.recognition_profile_unavailable"
        );
        next.asr.backend = QWEN_MANAGED_BACKEND.into();
        next.asr.active_profile_id = None;
        validate(&current, &next).unwrap();
    }

    #[test]
    fn translation_rejects_deleted_and_voice_only_profiles_even_when_idle() {
        let current = configured();
        for id in ["voice", "deleted"] {
            let mut next = current.clone();
            next.model_defaults.translation.profile_id = Some(id.into());
            assert_eq!(
                validate(&current, &next).unwrap_err().code,
                "settings.translation_profile_unavailable"
            );
            let mut next = current.clone();
            next.ocr.model_selection.use_default_model = false;
            next.ocr.model_selection.profile_id = Some(id.into());
            assert_eq!(
                validate(&current, &next).unwrap_err().code,
                "settings.translation_profile_unavailable"
            );
            next.translation.model_selection = next.ocr.model_selection.clone();
            next.ocr = current.ocr.clone();
            assert_eq!(
                validate(&current, &next).unwrap_err().code,
                "settings.translation_profile_unavailable"
            );
        }
    }

    #[test]
    fn supports_managed_profiles_and_does_not_block_unrelated_repairs() {
        let mut current = configured();
        current.model_defaults.translation.profile_id = Some("deleted".into());
        let mut next = current.clone();
        next.vad.silence_seconds = 1.0;
        validate(&current, &next).unwrap();
        next.model_defaults.translation.profile_id =
            Some(providers::MANAGED_LLAMA_PROFILE_ID.into());
        next.model_defaults.translation.model.clear();
        assert_eq!(
            validate(&current, &next).unwrap_err().code,
            "settings.translation_model_required"
        );
        next.model_defaults.translation.model = "local-model".into();
        validate(&current, &next).unwrap();
    }
}
