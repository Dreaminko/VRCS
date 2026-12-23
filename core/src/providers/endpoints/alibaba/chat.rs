use serde_json::{Value, json};

use crate::providers::ReasoningSetting;

use super::super::super::model_catalog::{ReasoningControl, ReasoningOptions};

use super::super::super::spec::{
    BudgetWireStyle, EffortWireStyle, LlmHooks, ReasoningProtocol, ThinkingControl,
    check_max_serialized_body,
};

const ALIBABA_STRIP_FIELDS: &[&str] = &[
    "thinking",
    "enable_thinking",
    "reasoning_effort",
    "include_reasoning",
    "reasoning_format",
];

const EXPLICIT_PROTOCOL: ReasoningProtocol = ReasoningProtocol {
    supports_explicit_control: true,
    requires_provider_api_source: false,
    supports_dynamic_budget: false,
    effort_wire: EffortWireStyle::ReasoningEffortField,
    budget_wire: BudgetWireStyle::ThinkingBudgetField,
    allowed_catalog_efforts: None,
    strip_when_unsupported: ALIBABA_STRIP_FIELDS,
};

const TOGGLE_ONLY_PROTOCOL: ReasoningProtocol = ReasoningProtocol {
    supports_explicit_control: false,
    ..EXPLICIT_PROTOCOL
};

pub(crate) const MODEL_STUDIO_HOOKS: LlmHooks = LlmHooks {
    reasoning: EXPLICIT_PROTOCOL,
    thinking_control: Some(alibaba_thinking_control),
    apply_chat_reasoning: Some(apply_chat_reasoning),
    apply_catalog_reasoning: Some(apply_catalog_reasoning),
    check_request_size: Some(check_model_studio_request_size),
    post_explicit_reasoning: Some(post_explicit_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const TOKEN_PLAN_HOOKS: LlmHooks = MODEL_STUDIO_HOOKS;

pub(crate) const QWEN_PLATFORM_HOOKS: LlmHooks = LlmHooks {
    reasoning: TOGGLE_ONLY_PROTOCOL,
    thinking_control: Some(alibaba_thinking_control),
    apply_chat_reasoning: Some(apply_chat_reasoning),
    apply_catalog_reasoning: Some(apply_catalog_reasoning),
    check_request_size: Some(check_qwen_platform_request_size),
    ..LlmHooks::DEFAULT
};

pub(crate) fn alibaba_thinking_control(model: &str) -> ThinkingControl {
    let model = model.trim();
    if is_alibaba_thinking_only_model(model) {
        ThinkingControl::HideOnly
    } else if is_alibaba_hybrid_model(model) {
        ThinkingControl::DisableSupported
    } else {
        ThinkingControl::Unsupported
    }
}

fn is_alibaba_thinking_only_model(model: &str) -> bool {
    (model.starts_with("qwen3-vl-") && model.contains("-thinking"))
        || model == "qwq-plus"
        || model == "qwen3.7-max-preview"
        || model == "qwen3.7-max-2026-05-17"
        || model == "qwen3-next-80b-a3b-thinking"
        || model.starts_with("qwen3-235b-a22b-thinking-")
        || model.starts_with("qwen3-30b-a3b-thinking-")
        || model == "deepseek-r1"
        || model.starts_with("deepseek-r1-")
        || model.starts_with("siliconflow/deepseek-r1")
        || model.starts_with("vanchin/deepseek-r1")
        || model == "kimi-k2.7-code"
        || model == "kimi-k2-thinking"
        || model.starts_with("kimi/kimi-k2.7-code")
        || matches!(
            model,
            "MiniMax-M2.5" | "MiniMax-M2.1" | "minimax-m2.5" | "minimax-m2.1"
        )
}

fn is_alibaba_hybrid_model(model: &str) -> bool {
    model.starts_with("qwen3.8-max")
        || model.starts_with("qwen3.8-flash")
        || model.starts_with("qwen3-vl-plus")
        || model.starts_with("qwen3.7-max")
        || model.starts_with("qwen3.7-plus")
        || model == "qwen3.6-max-preview"
        || model == "qwen3.6-35b-a3b"
        || model.starts_with("qwen3.6-plus")
        || model.starts_with("qwen3.6-flash")
        || model.starts_with("qwen3.5-plus")
        || model.starts_with("qwen3.5-flash")
        || matches!(
            model,
            "qwen3.5-397b-a17b"
                | "qwen3.5-122b-a10b"
                | "qwen3.5-27b"
                | "qwen3.5-35b-a3b"
                | "qwen3-235b-a22b"
                | "qwen3-32b"
                | "qwen3-30b-a3b"
                | "qwen3-14b"
                | "qwen3-8b"
        )
        || model.starts_with("qwen3-max")
        || model.starts_with("qwen-plus")
        || model.starts_with("qwen-flash")
        || model.starts_with("qwen-turbo")
        || model.starts_with("deepseek-v4-")
        || model.starts_with("deepseek-v4.1-")
        || model.starts_with("vanchin/deepseek-v4-")
        || model.starts_with("vanchin/deepseek-v4.1-")
        || model.starts_with("deepseek-v3.2")
        || model.starts_with("deepseek-v3.1")
        || model.starts_with("siliconflow/deepseek-v3.")
        || model.starts_with("vanchin/deepseek-v3.")
        || matches!(
            model,
            "glm-5.2"
                | "glm-5.2-us"
                | "glm-5.2-fast-preview"
                | "glm-5.1"
                | "glm-5"
                | "glm-4.7"
                | "glm-4.6"
                | "glm-4.5"
                | "glm-4.5-air"
        )
        || matches!(
            model,
            "kimi-k2.6" | "kimi-k2.5" | "kimi/kimi-k2.6" | "kimi/kimi-k2.5"
        )
}

fn apply_chat_reasoning(body: &mut Value, model: &str, enabled: bool, _stream: bool) {
    if alibaba_thinking_control(model) == ThinkingControl::DisableSupported {
        body["enable_thinking"] = json!(enabled);
    }
}

fn apply_catalog_reasoning(
    body: &mut Value,
    options: &ReasoningOptions,
    enabled: bool,
    _effort: Option<&str>,
) {
    if options.mandatory == Some(true) {
        if let Some(fields) = body.as_object_mut() {
            fields.remove("enable_thinking");
        }
    } else if options
        .controls
        .iter()
        .any(|control| matches!(control, ReasoningControl::Toggle))
    {
        body["enable_thinking"] = json!(enabled);
    }
}

fn post_explicit_reasoning(
    body: &mut Value,
    setting: &ReasoningSetting,
    options: &ReasoningOptions,
    has_toggle: bool,
    can_disable: bool,
) {
    let Some(fields) = body.as_object_mut() else {
        return;
    };
    if options.mandatory == Some(true) {
        fields.remove("enable_thinking");
    } else if has_toggle || can_disable {
        fields.insert("enable_thinking".into(), json!(true));
    }
    match setting {
        ReasoningSetting::Effort(_) => {
            fields.remove("thinking_budget");
        }
        ReasoningSetting::BudgetTokens(_) => {
            fields.remove("reasoning_effort");
        }
    }
}

pub(crate) fn check_model_studio_request_size(endpoint: &str, body: &Value) -> Result<(), String> {
    let Ok(url) = reqwest::Url::parse(endpoint) else {
        return Ok(());
    };
    if url.path() != "/compatible-mode/v1/chat/completions" {
        return Ok(());
    }
    let host = url.host_str().unwrap_or_default();
    if host.ends_with(".maas.aliyuncs.com") {
        // The 20 MB JSON body cap also bounds every embedded Data URI to 20 MB.
        check_max_serialized_body(
            body,
            20_000_000,
            "Alibaba MaaS request and Data URI (20 MB)",
        )?;
    } else if matches!(
        host,
        "dashscope.aliyuncs.com" | "dashscope-intl.aliyuncs.com" | "dashscope-us.aliyuncs.com"
    ) {
        check_max_serialized_body(body, 16 * 1024 * 1024, "Alibaba DashScope request (16 MiB)")?;
    }
    Ok(())
}

pub(crate) fn check_qwen_platform_request_size(endpoint: &str, body: &Value) -> Result<(), String> {
    let Ok(url) = reqwest::Url::parse(endpoint) else {
        return Ok(());
    };
    if url.path() != "/compatible-mode/v1/chat/completions" {
        return Ok(());
    }
    let host = url.host_str().unwrap_or_default();
    if host == "maas.qianwenaiapi.com"
        || super::qwen_cloud::QWEN_CLOUD_REGIONS
            .iter()
            .any(|(_, _, expected)| host == *expected)
    {
        // Qwen AI and QwenCloud limit each Data URI to 20 MB and the body to 64 MB.
        for content in body["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|message| message["content"].as_array().into_iter().flatten())
        {
            if let Some(uri) = content.pointer("/image_url/url").and_then(Value::as_str)
                && uri.starts_with("data:")
                && uri.len() > 20_000_000
            {
                return Err(
                    "Qwen image Data URI exceeds the 20 MB limit. Reduce the image size.".into(),
                );
            }
        }
        check_max_serialized_body(body, 64_000_000, "Qwen request (64 MB)")?;
    }
    Ok(())
}
