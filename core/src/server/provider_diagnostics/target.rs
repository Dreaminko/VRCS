use super::{
    ApiResult, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT,
    CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION, Json, ProviderServiceDefinition,
    ServiceAdapter, Value, diagnostic_invalid, providers,
};
use crate::config::{ApiProfile, AppConfig, TranslationConfig, TranslationTargetConfig};

pub(super) fn test_service(
    profile: &ApiProfile,
    capability: &str,
    requested: Option<&str>,
    recognition_backend: &str,
) -> ApiResult<&'static ProviderServiceDefinition> {
    // Even an explicit service must respect the profile's enabled capabilities.
    let resolved =
        providers::resolve_profile_capability(profile, capability).map_err(diagnostic_invalid)?;
    let find = |id: &str| {
        resolved
            .provider
            .services
            .iter()
            .find(|service| service.id == id && service.capabilities.contains(&capability))
    };
    match requested {
        Some(id) => find(id).ok_or_else(|| {
            diagnostic_invalid(format!(
                "Service {id} is unavailable for {capability} on this profile"
            ))
        }),
        None if capability == CAPABILITY_SPEECH_TO_TEXT => {
            Ok(find(recognition_backend).unwrap_or(resolved.service))
        }
        None => Ok(resolved.service),
    }
}

/// Only an unassigned capability may substitute a model from the catalog.
/// A provider may accept custom deployment names that it does not list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TestTarget<'a> {
    Requested(&'a str),
    Configured(&'a str),
    Automatic(Option<&'a str>),
    ServiceOnly,
}

impl<'a> TestTarget<'a> {
    pub(super) fn resolve(
        config: &'a AppConfig,
        profile: &str,
        service: &ProviderServiceDefinition,
        capability: &str,
        requested: Option<&'a str>,
    ) -> ApiResult<Self> {
        let requested = requested.map(str::trim);
        if requested == Some("") {
            return Err(diagnostic_invalid("A model name cannot be blank".into()));
        }
        if matches!(
            service.adapter,
            ServiceAdapter::MicrosoftTextTranslation
                | ServiceAdapter::DeepLTextTranslation
                | ServiceAdapter::VrcsLanTranscription
        ) {
            return if requested.is_some() {
                Err(diagnostic_invalid(
                    "This service does not accept a model name".into(),
                ))
            } else {
                Ok(Self::ServiceOnly)
            };
        }

        if capability == CAPABILITY_SPEECH_TO_TEXT {
            let settings = config.asr.service_settings.get(service.id).ok_or_else(|| {
                diagnostic_invalid(format!("Missing recognition settings for {}", service.id))
            })?;
            let model = requested.unwrap_or(&settings.model);
            if !providers::recognition_model_supported(service, model) {
                return Err(diagnostic_invalid("Invalid recognition model name".into()));
            }
            return Ok(requested
                .map(Self::Requested)
                .unwrap_or(Self::Configured(model)));
        }
        if let Some(model) = requested {
            return Ok(Self::Requested(model));
        }

        let bindings = match capability {
            CAPABILITY_TEXT_GENERATION => [
                (&config.learning_ai.profile_id, &config.learning_ai.model),
                (
                    &config.conversation_titles.profile_id,
                    &config.conversation_titles.model,
                ),
                (
                    &config.model_defaults.text.profile_id,
                    &config.model_defaults.text.model,
                ),
            ],
            CAPABILITY_TEXT_TRANSLATION => [
                (
                    &config.translation.model_selection.profile_id,
                    &config.translation.model_selection.model,
                ),
                (
                    &config.ocr.model_selection.profile_id,
                    &config.ocr.model_selection.model,
                ),
                (
                    &config.model_defaults.translation.profile_id,
                    &config.model_defaults.translation.model,
                ),
            ],
            CAPABILITY_IMAGE_UNDERSTANDING => [
                (&config.vision.profile_id, &config.vision.model),
                (
                    &config.ocr.vision_model.profile_id,
                    &config.ocr.vision_model.model,
                ),
                (
                    &config.model_defaults.vision.profile_id,
                    &config.model_defaults.vision.model,
                ),
            ],
            _ => {
                return Err(diagnostic_invalid(format!(
                    "Unsupported capability: {capability}"
                )));
            }
        };
        for (id, name) in bindings {
            if id.as_deref() == Some(profile) && !name.trim().is_empty() {
                return Ok(Self::Configured(name.trim()));
            }
        }
        if capability == CAPABILITY_TEXT_TRANSLATION {
            return Ok(translation_target(
                service,
                &config.translation,
                &config.ocr.targets,
                profile,
            ));
        }
        Ok(Self::Automatic(service.models.first().copied()))
    }

    pub(super) fn annotate(self, mut result: Json<Value>, model: &str) -> Json<Value> {
        let source = match self {
            Self::Requested(_) => "requested",
            Self::Configured(_) => "configured",
            Self::Automatic(_) => "automatic",
            Self::ServiceOnly => return result,
        };
        result["tested_model"] = Value::from(model);
        result["model_source"] = Value::from(source);
        result
    }
}

pub(super) fn translation_target<'a>(
    service: &ProviderServiceDefinition,
    translation: &'a TranslationConfig,
    ocr_targets: &'a [TranslationTargetConfig],
    profile: &str,
) -> TestTarget<'a> {
    let targets = translation
        .speaker_targets
        .iter()
        .chain(&translation.microphone_targets)
        .chain(ocr_targets);
    if let Some(model) = targets
        .clone()
        .filter(|target| target.profile_id.as_deref() == Some(profile))
        .map(|target| target.model.trim())
        .find(|model| !model.is_empty())
    {
        return TestTarget::Configured(model);
    }
    let remembered = targets
        .filter_map(|target| target.model_by_profile.get(profile))
        .map(|model| model.trim())
        .find(|model| !model.is_empty());
    TestTarget::Automatic(remembered.or_else(|| service.models.first().copied()))
}
