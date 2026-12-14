use crate::config::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    EndpointSpec, RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
    recognition_service_definition,
};
use super::super::{
    BaseUrlPolicy, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT,
    CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION, GROQ_PROVIDER, OpenAiProtocolBehavior,
    ProviderCategory, ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_GROQ_TRANSCRIPTION, ServiceAdapter, SupportLevel,
};

const GROQ_ASR_MODELS: &[&str] = &["whisper-large-v3-turbo", "whisper-large-v3"];
const GROQ_DIAGNOSTIC_MODELS: &[&str] = &["openai/gpt-oss-20b", "openai/gpt-oss-120b"];
const DEFAULT_CAPABILITIES: &[&str] = &[
    CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION,
    CAPABILITY_IMAGE_UNDERSTANDING,
    CAPABILITY_SPEECH_TO_TEXT,
];

const GROQ_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "groq_chat_completions",
        "Groq Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Groq,
        },
        SupportLevel::ProtocolCompatible,
    ),
    recognition_service_definition(
        SERVICE_GROQ_TRANSCRIPTION,
        "Groq Transcription",
        ServiceAdapter::OpenAiAudioTranscriptions,
        RecognitionServiceSpec {
            transport: RecognitionTransport::SegmentedUpload,
            language_mode: RecognitionLanguageSupport::Single,
            partial_results: false,
            models: GROQ_ASR_MODELS,
            context_max_chars: Some(400),
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    default_enabled_capabilities: Some(DEFAULT_CAPABILITIES),
    diagnostic_models: GROQ_DIAGNOSTIC_MODELS,
    allow_unverified_diagnostic_models: true,
    models_dev_provider: Some(models_dev_provider),
    ..EndpointSpec::base(
        GROQ_PROVIDER,
        "Groq",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://api.groq.com/openai/v1"),
            &["VRCS_GROQ_API_KEY", "GROQ_API_KEY"],
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            true,
        ),
        GROQ_SERVICES,
        SHARED_PURPOSES,
    )
};

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("groq")
}
