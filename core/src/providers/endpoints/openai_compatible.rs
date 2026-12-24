use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    ConnectionFieldOption, ConnectionFieldSpec, EndpointSpec, MULTIMODAL_CAPABILITIES,
    RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
    recognition_service_definition,
};
use super::super::validation::{ProfileValidationError, validate_connection_fields};
use super::super::{
    BaseUrlPolicy, OPENAI_COMPATIBLE_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION, ServiceAdapter, SupportLevel,
};

const OPENAI_COMPATIBLE_ASR_MODELS: &[&str] =
    &["whisper-1", "gpt-4o-mini-transcribe", "gpt-4o-transcribe"];

const THINKING_MODE_OPTIONS: &[ConnectionFieldOption] = &[
    ConnectionFieldOption {
        value: "default",
        label: "Endpoint default",
    },
    ConnectionFieldOption {
        value: "enabled",
        label: "Enabled",
    },
    ConnectionFieldOption {
        value: "disabled",
        label: "Disabled",
    },
];

const CONNECTION_FIELDS: &[ConnectionFieldSpec] = &[ConnectionFieldSpec {
    id: "thinking_mode",
    label_key: "settings.apiManagement.connectionFields.thinking_mode",
    field_type: "select",
    required: false,
    default: Some("default"),
    options: THINKING_MODE_OPTIONS,
}];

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
    connection_fields: CONNECTION_FIELDS,
    default_enabled_capabilities: Some(MULTIMODAL_CAPABILITIES),
    allow_unverified_diagnostic_models: true,
    normalize_profile: Some(normalize_profile),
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

fn normalize_profile(profile: &mut ApiProfile) {
    profile.thinking_mode = profile
        .thinking_mode
        .take()
        .map(|mode| mode.trim().to_ascii_lowercase())
        .filter(|mode| !mode.is_empty() && mode != "default");
}

fn validate_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    validate_connection_fields(profile)?;
    if let Some(mode) = profile.thinking_mode.as_deref()
        && !matches!(mode, "default" | "enabled" | "disabled")
    {
        return Err(ProfileValidationError::new(
            "thinking_mode",
            format!("Unsupported thinking_mode for openai_compatible: {mode}"),
        ));
    }
    Ok(())
}

fn filter_service_model(service: &ProviderServiceDefinition, model: &str) -> bool {
    if service.id == SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION {
        super::super::recognition_model_supported(service, model)
    } else {
        true
    }
}
