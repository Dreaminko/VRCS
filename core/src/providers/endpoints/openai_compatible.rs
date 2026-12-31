use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    EndpointSpec, MULTIMODAL_CAPABILITIES, RecognitionServiceSpec, SHARED_PURPOSES,
    THINKING_MODE_CONNECTION_FIELDS, connection, multimodal_service, normalize_thinking_mode,
    recognition_service_definition, validate_thinking_mode,
};
use super::super::validation::{ProfileValidationError, validate_connection_fields};
use super::super::{
    BaseUrlPolicy, OPENAI_COMPATIBLE_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION, ServiceAdapter, SupportLevel,
};

const OPENAI_COMPATIBLE_ASR_MODELS: &[&str] =
    &["whisper-1", "gpt-4o-mini-transcribe", "gpt-4o-transcribe"];

const CUSTOM_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "custom_openai_chat_completions",
        "OpenAI-compatible Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Standard,
        },
        SupportLevel::ProtocolCompatible,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        ..recognition_service_definition(
            SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION,
            "OpenAI-compatible Transcription",
            ServiceAdapter::OpenAiAudioTranscriptions,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: OPENAI_COMPATIBLE_ASR_MODELS,
                context_max_chars: Some(400),
                support: SupportLevel::ProtocolCompatible,
                min_silence_seconds: 0.1,
            },
        )
    },
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    connection_fields: THINKING_MODE_CONNECTION_FIELDS,
    default_enabled_capabilities: Some(MULTIMODAL_CAPABILITIES),
    allow_unverified_diagnostic_models: true,
    normalize_profile: Some(normalize_thinking_mode),
    validate_profile: Some(validate_profile),
    filter_service_model: Some(filter_service_model),
    ..EndpointSpec::base(
        OPENAI_COMPATIBLE_PROVIDER,
        "Custom OpenAI Compatible",
        ProviderCategory::CustomProtocol,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Editable(""),
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            &[],
            true,
        ),
        CUSTOM_SERVICES,
        SHARED_PURPOSES,
    )
};

fn validate_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    validate_connection_fields(profile)?;
    validate_thinking_mode(profile)
}

fn filter_service_model(service: &ProviderServiceDefinition, model: &str) -> bool {
    if service.id == SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION {
        super::super::recognition_model_supported(service, model)
    } else {
        true
    }
}
