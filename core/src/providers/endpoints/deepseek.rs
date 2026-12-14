use crate::config::{ApiAuthMode, ApiProfile};

use super::super::spec::{EndpointSpec, LLM_PURPOSES, connection, multimodal_service};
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

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: DEEPSEEK_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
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
