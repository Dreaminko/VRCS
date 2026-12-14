use crate::config::{ApiAuthMode, ApiProfile};

use super::validation::ProfileValidationError;
use super::{
    BaseUrlPolicy, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT,
    CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION, ProviderCategory,
    ProviderConnectionDefinition, ProviderPreset, ProviderServiceDefinition,
    RecognitionLanguageSupport, RecognitionTransport, ServiceAdapter, SupportLevel,
};

pub(crate) const TEXT_CAPABILITIES: &[&str] =
    &[CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION];
pub(crate) const MULTIMODAL_CAPABILITIES: &[&str] = &[
    CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION,
    CAPABILITY_IMAGE_UNDERSTANDING,
];
pub(crate) const TRANSLATION_CAPABILITY: &[&str] = &[CAPABILITY_TEXT_TRANSLATION];
pub(crate) const SPEECH_CAPABILITY: &[&str] = &[CAPABILITY_SPEECH_TO_TEXT];

pub(crate) const LLM_PURPOSES: &[&str] = &[super::API_PURPOSE_LLM];
pub(crate) const ASR_PURPOSES: &[&str] = &[super::API_PURPOSE_ASR];
pub(crate) const SHARED_PURPOSES: &[&str] = &[
    super::API_PURPOSE_ASR,
    super::API_PURPOSE_LLM,
    super::API_PURPOSE_SHARED,
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct ConnectionFieldOption {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ConnectionFieldSpec {
    pub id: &'static str,
    pub label_key: &'static str,
    pub field_type: &'static str,
    pub required: bool,
    pub default: Option<&'static str>,
    pub options: &'static [ConnectionFieldOption],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RecognitionServiceSpec {
    pub transport: RecognitionTransport,
    pub language_mode: RecognitionLanguageSupport,
    pub partial_results: bool,
    pub models: &'static [&'static str],
    pub context_max_chars: Option<usize>,
    pub support: SupportLevel,
    pub min_silence_seconds: f64,
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct EndpointSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: ProviderCategory,
    pub in_catalog: bool,
    pub connection: ProviderConnectionDefinition,
    pub connection_fields: &'static [ConnectionFieldSpec],
    pub default_timeout_ms: u64,
    pub default_enabled_capabilities: Option<&'static [&'static str]>,
    pub services: &'static [ProviderServiceDefinition],
    pub diagnostic_models: &'static [&'static str],
    pub allow_unverified_diagnostic_models: bool,
    pub purposes: &'static [&'static str],
    pub supported_languages: &'static [&'static str],
    pub supports_custom_translation_language: bool,
    pub presets: &'static [ProviderPreset],
    pub normalize_profile: Option<fn(&mut ApiProfile)>,
    pub validate_profile: Option<fn(&ApiProfile) -> Result<(), ProfileValidationError>>,
    pub ensure_asr_ready: Option<fn(&ApiProfile) -> Result<(), (&'static str, &'static str)>>,
    pub resolve_base_url: Option<fn(&ApiProfile) -> Result<String, String>>,
    pub filter_service_model: Option<fn(&ProviderServiceDefinition, &str) -> bool>,
    pub models_dev_provider: Option<fn(&ApiProfile) -> Option<&'static str>>,
    pub normalize_model_id: Option<fn(&str) -> &str>,
}

impl EndpointSpec {
    pub(crate) const fn base(
        id: &'static str,
        display_name: &'static str,
        category: ProviderCategory,
        connection: ProviderConnectionDefinition,
        services: &'static [ProviderServiceDefinition],
        purposes: &'static [&'static str],
    ) -> Self {
        Self {
            id,
            display_name,
            category,
            in_catalog: true,
            connection,
            connection_fields: &[],
            default_timeout_ms: crate::config::DEFAULT_PROFILE_TIMEOUT_MS,
            default_enabled_capabilities: None,
            services,
            diagnostic_models: &[],
            allow_unverified_diagnostic_models: false,
            purposes,
            supported_languages: super::LLM_TRANSLATION_LANGUAGES,
            supports_custom_translation_language: true,
            presets: &[],
            normalize_profile: None,
            validate_profile: None,
            ensure_asr_ready: None,
            resolve_base_url: None,
            filter_service_model: None,
            models_dev_provider: None,
            normalize_model_id: None,
        }
    }
}

pub(crate) const fn connection(
    auth_mode: ApiAuthMode,
    base_url: BaseUrlPolicy,
    environment_variables: &'static [&'static str],
    legacy_environment_variables: &'static [&'static str],
    allow_custom_headers: bool,
) -> ProviderConnectionDefinition {
    ProviderConnectionDefinition {
        auth_mode,
        base_url,
        environment_variables,
        legacy_environment_variables,
        allow_custom_headers,
    }
}

pub(crate) const fn multimodal_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    translation_support: SupportLevel,
) -> ProviderServiceDefinition {
    let mut service = text_service(id, display_name, adapter, translation_support);
    service.capabilities = MULTIMODAL_CAPABILITIES;
    service
}

pub(crate) const fn text_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    translation_support: SupportLevel,
) -> ProviderServiceDefinition {
    ProviderServiceDefinition {
        id,
        display_name,
        capabilities: TEXT_CAPABILITIES,
        adapter,
        recognition_transport: None,
        recognition_language_mode: RecognitionLanguageSupport::AutoOnly,
        recognition_languages: &[],
        partial_results: false,
        supports_streaming: true,
        supports_model_listing: true,
        supports_context: true,
        models: &[],
        context_max_chars: None,
        asr_support: None,
        translation_support: Some(translation_support),
        min_silence_seconds: 0.1,
    }
}

pub(crate) const fn translation_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
) -> ProviderServiceDefinition {
    ProviderServiceDefinition {
        id,
        display_name,
        capabilities: TRANSLATION_CAPABILITY,
        adapter,
        recognition_transport: None,
        recognition_language_mode: RecognitionLanguageSupport::AutoOnly,
        recognition_languages: &[],
        partial_results: false,
        supports_streaming: false,
        supports_model_listing: false,
        supports_context: false,
        models: &[],
        context_max_chars: None,
        asr_support: None,
        translation_support: Some(SupportLevel::Native),
        min_silence_seconds: 0.1,
    }
}

pub(crate) const fn recognition_service_definition(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    spec: RecognitionServiceSpec,
) -> ProviderServiceDefinition {
    ProviderServiceDefinition {
        id,
        display_name,
        capabilities: SPEECH_CAPABILITY,
        adapter,
        recognition_transport: Some(spec.transport),
        recognition_language_mode: spec.language_mode,
        recognition_languages: &[],
        partial_results: spec.partial_results,
        supports_streaming: matches!(spec.transport, RecognitionTransport::RealtimeStream),
        supports_model_listing: matches!(
            adapter,
            ServiceAdapter::QwenRealtime
                | ServiceAdapter::QwenLiveTranslate
                | ServiceAdapter::AlibabaTokenPlanRealtime
                | ServiceAdapter::FunAsrRealtime
        ),
        supports_context: spec.context_max_chars.is_some(),
        models: spec.models,
        context_max_chars: spec.context_max_chars,
        asr_support: Some(spec.support),
        translation_support: None,
        min_silence_seconds: spec.min_silence_seconds,
    }
}
