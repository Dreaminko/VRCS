use crate::config::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    EndpointSpec, RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
    recognition_service_definition,
};
use super::super::{
    BaseUrlPolicy, OPENROUTER_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_OPENROUTER_TRANSCRIPTION, ServiceAdapter, SupportLevel,
};

const OPENROUTER_ASR_MODELS: &[&str] = &[
    "openai/whisper-large-v3-turbo",
    "openai/whisper-large-v3",
    "openai/whisper-1",
];
const OPENROUTER_DIAGNOSTIC_MODELS: &[&str] = &[
    "openai/gpt-4o-mini",
    "google/gemini-2.5-flash",
    "openai/gpt-5-mini",
];

const OPENROUTER_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "openrouter_chat_completions",
        "OpenRouter Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Standard,
        },
        SupportLevel::ProtocolCompatible,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        ..recognition_service_definition(
            SERVICE_OPENROUTER_TRANSCRIPTION,
            "OpenRouter Transcription",
            ServiceAdapter::OpenAiAudioTranscriptions,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: OPENROUTER_ASR_MODELS,
                context_max_chars: None,
                support: SupportLevel::Native,
                min_silence_seconds: 0.1,
            },
        )
    },
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: OPENROUTER_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    ..EndpointSpec::base(
        OPENROUTER_PROVIDER,
        "OpenRouter",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://openrouter.ai/api/v1"),
            &["VRCS_OPENROUTER_API_KEY", "OPENROUTER_API_KEY"],
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            true,
        ),
        OPENROUTER_SERVICES,
        SHARED_PURPOSES,
    )
};

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("openrouter")
}
