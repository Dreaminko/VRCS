use serde_json::{Value, json};

use super::super::model_catalog::{
    ModelDetails, ReasoningControl, ReasoningOptions, modalities, positive_limit,
};
use crate::providers::{ApiAuthMode, ApiProfile, ReasoningSetting};

use super::super::spec::{
    BudgetWireStyle, EffortWireStyle, EndpointSpec, LLM_PURPOSES, LlmHooks, ReasoningProtocol,
    ThinkingControl, connection, effort_reasoning_options, multimodal_service,
};
use super::super::{
    BaseUrlPolicy, DEEPSEEK_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, ServiceAdapter, SupportLevel,
};

const DEEPSEEK_DIAGNOSTIC_MODELS: &[&str] = &["deepseek-v4-flash", "deepseek-v4-pro"];

const DEEPSEEK_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "deepseek_chat_completions",
    "DeepSeek Chat Completions",
    ServiceAdapter::OpenAiChatCompletions {
        behavior: OpenAiProtocolBehavior::DeepSeek,
    },
    SupportLevel::Native,
)];

const LLM_HOOKS: LlmHooks = LlmHooks {
    uses_native_model_catalog: true,
    reasoning: ReasoningProtocol {
        supports_explicit_control: true,
        requires_provider_api_source: false,
        supports_dynamic_budget: false,
        effort_wire: EffortWireStyle::ReasoningEffortField,
        budget_wire: BudgetWireStyle::None,
        allowed_catalog_efforts: None,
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
    post_explicit_reasoning: Some(post_explicit_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: DEEPSEEK_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    llm: &LLM_HOOKS,
    ..EndpointSpec::base(
        DEEPSEEK_PROVIDER,
        "DeepSeek",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://api.deepseek.com/v1"),
            &["VRCS_DEEPSEEK_API_KEY", "DEEPSEEK_API_KEY"],
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            true,
        ),
        DEEPSEEK_SERVICES,
        LLM_PURPOSES,
    )
};

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("deepseek")
}

fn parse_native_model_details(entry: &Value) -> ModelDetails {
    let mut details = ModelDetails {
        context_tokens: positive_limit(entry.get("context_window")),
        max_output_tokens: positive_limit(entry.get("max_output_tokens")),
        input_modalities: modalities(entry.get("input_modalities")),
        output_modalities: modalities(entry.get("output_modalities")),
        ..Default::default()
    };
    let efforts = modalities(entry.pointer("/effort/supported_levels"));
    if !efforts.is_empty() {
        let default = entry
            .pointer("/effort/default_level")
            .and_then(Value::as_str)
            .filter(|level| efforts.iter().any(|effort| effort == level))
            .map(str::to_owned);
        details.reasoning = Some(ReasoningOptions {
            supported: Some(true),
            mandatory: Some(false),
            default_effort: default,
            controls: vec![
                ReasoningControl::Toggle,
                ReasoningControl::Effort {
                    values: efforts.clone(),
                },
            ],
            supported_efforts: Some(efforts),
            can_disable: Some(true),
            ..Default::default()
        });
    }
    details
}

fn builtin_reasoning_options(model: &str) -> Option<ReasoningOptions> {
    let efforts: &[&str] = match model {
        "deepseek-flash"
        | "deepseek-v4-flash"
        | "deepseek-v4-flash-vision-exp"
        | "deepseek-v4-pro" => &["low", "high", "max"],
        _ => return None,
    };
    Some(effort_reasoning_options(efforts, true))
}

fn thinking_control(_model: &str) -> ThinkingControl {
    ThinkingControl::DisableSupported
}

fn apply_chat_reasoning(body: &mut Value, _model: &str, enabled: bool, stream: bool) {
    body["thinking"] = json!({
        "type": if enabled { "enabled" } else { "disabled" }
    });
    if !enabled {
        body["temperature"] = json!(0);
    }
    if stream {
        body["stream_options"] = json!({ "include_usage": true });
    }
}

fn apply_catalog_reasoning(
    body: &mut Value,
    options: &ReasoningOptions,
    enabled: bool,
    effort: Option<&str>,
) {
    let has_toggle = options
        .controls
        .iter()
        .any(|control| matches!(control, ReasoningControl::Toggle));
    if options.mandatory == Some(true) {
        body["thinking"] = json!({"type": "enabled"});
        if let Some(effort) = effort {
            body["reasoning_effort"] = json!(effort);
        }
    } else if has_toggle {
        body["thinking"] = json!({"type": if enabled { "enabled" } else { "disabled" }});
        if enabled && let Some(effort) = effort {
            body["reasoning_effort"] = json!(effort);
        }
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
        fields.remove("temperature");
        fields.insert("thinking".into(), json!({"type": "enabled"}));
    }
}
