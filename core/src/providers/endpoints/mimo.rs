use serde_json::{Value, json};

use super::super::model_catalog::{ModelDetails, ReasoningControl, ReasoningOptions};
use crate::providers::ApiAuthMode;

use super::super::spec::{
    EndpointSpec, LlmHooks, RecognitionServiceSpec, SHARED_PURPOSES, ThinkingControl, connection,
    multimodal_service, recognition_service_definition,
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

const LLM_HOOKS: LlmHooks = LlmHooks {
    max_tokens_field: "max_completion_tokens",
    output_limit_pointer: "/max_completion_tokens",
    uses_native_model_catalog: true,
    native_facts_source: "builtin",
    parse_native_model_details: Some(parse_native_model_details),
    builtin_reasoning_options: Some(builtin_reasoning_options),
    thinking_control: Some(thinking_control),
    apply_chat_reasoning: Some(apply_chat_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: MIMO_DIAGNOSTIC_MODELS,
    filter_service_model: Some(filter_service_model),
    llm: &LLM_HOOKS,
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

fn parse_native_model_details(entry: &Value) -> ModelDetails {
    let mut details = ModelDetails::default();
    // /models returns IDs only. Capabilities come from the native model guide.
    let model = entry.get("id").and_then(Value::as_str).unwrap_or_default();
    if MIMO_CHAT_MODELS.contains(&model) {
        details.input_modalities = vec!["text".into(), "image".into()];
        details.output_modalities = vec!["text".into()];
        details.context_tokens = Some(1_048_576);
        details.max_output_tokens = Some(131_072);
    } else if model == "mimo-v2.5-asr" {
        details.input_modalities = vec!["audio".into()];
        details.output_modalities = vec!["text".into()];
    }
    details
}

fn builtin_reasoning_options(model: &str) -> Option<ReasoningOptions> {
    if MIMO_CHAT_MODELS.contains(&model) {
        Some(ReasoningOptions {
            supported: Some(true),
            mandatory: Some(false),
            can_disable: Some(true),
            controls: vec![ReasoningControl::Toggle],
            ..Default::default()
        })
    } else {
        None
    }
}

fn thinking_control(model: &str) -> ThinkingControl {
    if MIMO_CHAT_MODELS.contains(&model) {
        ThinkingControl::DisableSupported
    } else {
        ThinkingControl::Unsupported
    }
}

fn apply_chat_reasoning(body: &mut Value, model: &str, enabled: bool, _stream: bool) {
    if thinking_control(model) == ThinkingControl::DisableSupported {
        body["thinking"] = json!({
            "type": if enabled { "enabled" } else { "disabled" }
        });
    }
}

fn filter_service_model(service: &ProviderServiceDefinition, model: &str) -> bool {
    if service.id == "mimo_chat_completions" {
        !model.contains("-asr")
            && !model.contains("-tts")
            && !matches!(model, "mimo-v2.5" | "mimo-v2.5-pro")
    } else {
        super::super::recognition_catalog_model_supported(service, model)
    }
}
