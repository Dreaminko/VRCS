use crate::providers::ApiAuthMode;

use super::super::super::spec::{EndpointSpec, SHARED_PURPOSES, connection, multimodal_service};
use super::super::super::{
    BaseUrlPolicy, ProviderCategory, ProviderServiceDefinition, QWEN_AI_PROVIDER, ServiceAdapter,
    SupportLevel,
};
use super::{ALIBABA_DIAGNOSTIC_MODELS, ALIBABA_SERVICES};

const QWEN_AI_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "qwen_ai_chat_completions",
        "Qwen AI Chat Completions",
        ServiceAdapter::AlibabaChatCompletions,
        SupportLevel::ProtocolCompatible,
    ),
    ALIBABA_SERVICES[1],
    ALIBABA_SERVICES[2],
    ALIBABA_SERVICES[3],
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: ALIBABA_DIAGNOSTIC_MODELS,
    llm: &super::chat::QWEN_PLATFORM_HOOKS,
    ..EndpointSpec::base(
        QWEN_AI_PROVIDER,
        "千问AI平台",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://maas.qianwenaiapi.com/compatible-mode/v1"),
            &["VRCS_QWEN_AI_API_KEY"],
            &[],
            false,
        ),
        QWEN_AI_SERVICES,
        SHARED_PURPOSES,
    )
};
