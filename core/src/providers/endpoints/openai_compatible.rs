use serde_json::{Value, json};

use crate::providers::ApiAuthMode;

use super::super::spec::{
    EndpointSpec, LlmHooks, MULTIMODAL_CAPABILITIES, RecognitionServiceSpec, SHARED_PURPOSES,
    ThinkingControl, connection, multimodal_service, recognition_service_definition,
};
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
            behavior: OpenAiProtocolBehavior::OpenAiCompatible,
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

const LLM_HOOKS: LlmHooks = LlmHooks {
    thinking_control: Some(thinking_control),
    apply_chat_reasoning: Some(apply_chat_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    default_enabled_capabilities: Some(MULTIMODAL_CAPABILITIES),
    allow_unverified_diagnostic_models: true,
    filter_service_model: Some(filter_service_model),
    llm: &LLM_HOOKS,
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

fn thinking_control(_model: &str) -> ThinkingControl {
    ThinkingControl::DisableSupported
}

fn apply_chat_reasoning(body: &mut Value, _model: &str, enabled: bool, _stream: bool) {
    if !enabled {
        body["reasoning_effort"] = json!("none");
    }
}

fn filter_service_model(service: &ProviderServiceDefinition, model: &str) -> bool {
    if service.id == SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION {
        super::super::recognition_model_supported(service, model)
    } else {
        true
    }
}
