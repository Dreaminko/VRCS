use crate::config::ApiAuthMode;

use super::super::spec::{
    EndpointSpec, RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
    recognition_service_definition,
};
use super::super::{
    BaseUrlPolicy, MIMO_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_MIMO_TRANSCRIPTION, ServiceAdapter, SupportLevel,
};

pub const MIMO_CHAT_MODELS: &[&str] = &[
    "mimo-v2.6-flash",
    "mimo-v2.6-pro",
    "mimo-v2.6-pro-ultraspeed",
];
const MIMO_DIAGNOSTIC_MODELS: &[&str] = &["mimo-v2.6-flash", "mimo-v2.6-pro"];
pub const MIMO_ASR_LANGUAGES: &[&str] = &["zh", "en"];

const MIMO_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "mimo_chat_completions",
        "MiMo Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Mimo,
        },
        SupportLevel::Native,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        recognition_languages: MIMO_ASR_LANGUAGES,
        ..recognition_service_definition(
            SERVICE_MIMO_TRANSCRIPTION,
            "MiMo Transcription",
            ServiceAdapter::MimoTranscription,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: &["mimo-v2.5-asr"],
                context_max_chars: None,
                support: SupportLevel::Native,
                min_silence_seconds: 0.1,
            },
        )
    },
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: MIMO_DIAGNOSTIC_MODELS,
    filter_service_model: Some(filter_service_model),
    ..EndpointSpec::base(
        MIMO_PROVIDER,
        "Xiaomi MiMo",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://api.xiaomimimo.com/v1"),
            &["VRCS_MIMO_API_KEY", "MIMO_API_KEY"],
            &[],
            false,
        ),
        MIMO_SERVICES,
        SHARED_PURPOSES,
    )
};

fn filter_service_model(service: &ProviderServiceDefinition, model: &str) -> bool {
    if service.id == "mimo_chat_completions" {
        !model.contains("-asr")
            && !model.contains("-tts")
            && !matches!(model, "mimo-v2.5" | "mimo-v2.5-pro")
    } else {
        super::super::recognition_catalog_model_supported(service, model)
    }
}
