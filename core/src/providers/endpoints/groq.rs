use serde_json::{Value, json};

use super::super::model_catalog::{ModelDetails, ReasoningOptions, positive_limit};
use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    BudgetWireStyle, EffortWireStyle, EndpointSpec, LlmHooks, ReasoningProtocol,
    RecognitionServiceSpec, SHARED_PURPOSES, ThinkingControl, connection, effort_reasoning_options,
    multimodal_service, recognition_service_definition,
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

const LLM_HOOKS: LlmHooks = LlmHooks {
    uses_native_model_catalog: true,
    reasoning: ReasoningProtocol {
        supports_explicit_control: true,
        requires_provider_api_source: false,
        supports_dynamic_budget: false,
        effort_wire: EffortWireStyle::ReasoningEffortField,
        budget_wire: BudgetWireStyle::None,
        allowed_catalog_efforts: Some(&["none", "default", "low", "medium", "high"]),
        strip_when_unsupported: &[
            "thinking",
            "enable_thinking",
            "reasoning_effort",
            "include_reasoning",
            "reasoning_format",
        ],
    },
    parse_native_model_details: Some(parse_native_model_details),
    builtin_reasoning_options: Some(builtin_reasoning_options),
    thinking_control: Some(thinking_control),
    apply_chat_reasoning: Some(apply_chat_reasoning),
    apply_catalog_reasoning: Some(apply_catalog_reasoning),
    should_filter_inline_reasoning: Some(should_filter_inline_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    default_enabled_capabilities: Some(DEFAULT_CAPABILITIES),
    diagnostic_models: GROQ_DIAGNOSTIC_MODELS,
    allow_unverified_diagnostic_models: true,
    models_dev_provider: Some(models_dev_provider),
    llm: &LLM_HOOKS,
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

fn parse_native_model_details(entry: &Value) -> ModelDetails {
    ModelDetails {
        context_tokens: positive_limit(entry.get("context_window")),
        max_output_tokens: positive_limit(entry.get("max_completion_tokens")),
        ..Default::default()
    }
}

fn builtin_reasoning_options(model: &str) -> Option<ReasoningOptions> {
    let efforts: &[&str] = match model {
        "openai/gpt-oss-20b" | "openai/gpt-oss-120b" => &["low", "medium", "high"],
        "qwen/qwen3.6-27b" => &["none", "default"],
        "qwen/qwen3.8-27b" => &["none", "default", "low", "medium", "high"],
        _ => return None,
    };
    Some(effort_reasoning_options(efforts, efforts.contains(&"none")))
}

fn thinking_control(model: &str) -> ThinkingControl {
    match model.trim() {
        "qwen/qwen3.6-27b" | "qwen/qwen3.8-27b" => ThinkingControl::DisableSupported,
        "openai/gpt-oss-20b"
        | "openai/gpt-oss-120b"
        | "openai/gpt-oss-safeguard-20b"
        | "minimaxai/minimax-m2.7" => ThinkingControl::HideOnly,
        _ => ThinkingControl::Unsupported,
    }
}

fn apply_chat_reasoning(body: &mut Value, model: &str, enabled: bool, _stream: bool) {
    match model.trim() {
        "openai/gpt-oss-20b" | "openai/gpt-oss-120b" | "openai/gpt-oss-safeguard-20b" => {
            body["include_reasoning"] = json!(false);
        }
        "qwen/qwen3.6-27b" => {
            body["reasoning_format"] = json!("hidden");
            body["reasoning_effort"] = json!(if enabled { "default" } else { "none" });
        }
        "qwen/qwen3.8-27b" => {
            body["reasoning_format"] = json!("hidden");
            body["reasoning_effort"] = json!(if enabled { "medium" } else { "none" });
        }
        "minimaxai/minimax-m2.7" => {
            body["reasoning_format"] = json!("hidden");
        }
        _ => {}
    }
}

fn apply_catalog_reasoning(
    body: &mut Value,
    _options: &ReasoningOptions,
    _enabled: bool,
    effort: Option<&str>,
) {
    if let Some(effort) = effort {
        body["reasoning_effort"] = json!(effort);
    }
}

fn should_filter_inline_reasoning(model: &str) -> bool {
    matches!(
        model.trim(),
        "qwen/qwen3.6-27b" | "qwen/qwen3.8-27b" | "minimaxai/minimax-m2.7"
    )
}
