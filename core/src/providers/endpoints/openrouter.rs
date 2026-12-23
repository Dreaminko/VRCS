use reqwest::StatusCode;
use serde_json::Value;

use crate::providers::{ApiAuthMode, ApiProfile, ReasoningSetting};

use super::super::model_catalog::ReasoningOptions;
use super::super::spec::{
    BudgetWireStyle, EffortWireStyle, EndpointSpec, HttpErrorClassification, LlmHooks,
    ReasoningProtocol, RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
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

const LLM_HOOKS: LlmHooks = LlmHooks {
    reasoning: ReasoningProtocol {
        supports_explicit_control: true,
        requires_provider_api_source: true,
        supports_dynamic_budget: false,
        effort_wire: EffortWireStyle::OpenRouterReasoning,
        budget_wire: BudgetWireStyle::OpenRouterMaxTokens,
        allowed_catalog_efforts: None,
        strip_when_unsupported: &[],
    },
    classify_http_error: Some(classify_http_error),
    post_explicit_reasoning: Some(post_explicit_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: OPENROUTER_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    llm: &LLM_HOOKS,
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

pub(crate) fn classify_http_error(
    status: StatusCode,
    value: &Value,
    retry_after: Option<std::time::Duration>,
) -> Option<HttpErrorClassification> {
    if status == StatusCode::PAYMENT_REQUIRED
        && retry_after.is_some()
        && value
            .pointer("/error/metadata/limit_source")
            .and_then(Value::as_str)
            == Some("openrouter_in_flight_budget")
    {
        Some(HttpErrorClassification::ProviderUnavailable)
    } else {
        None
    }
}

fn post_explicit_reasoning(
    body: &mut Value,
    _setting: &ReasoningSetting,
    _options: &ReasoningOptions,
    _has_toggle: bool,
    _can_disable: bool,
) {
    if let Some(fields) = body.as_object_mut() {
        fields.remove("reasoning_effort");
    }
}
