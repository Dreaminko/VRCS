use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::super::spec::{
    EndpointSpec, RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
    recognition_service_definition,
};
use super::super::super::{
    ALIBABA_TOKEN_PLAN_PROVIDER, BaseUrlPolicy, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_TOKEN_PLAN_REALTIME, ServiceAdapter, SupportLevel,
};
use super::ALIBABA_DIAGNOSTIC_MODELS;

const TOKEN_PLAN_REALTIME_MODELS: &[&str] = &["qwen-audio-3.0-realtime-plus"];

const ALIBABA_TOKEN_PLAN_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "alibaba_token_plan_chat_completions",
        "Token Plan Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Alibaba,
        },
        SupportLevel::ProtocolCompatible,
    ),
    recognition_service_definition(
        SERVICE_TOKEN_PLAN_REALTIME,
        "Token Plan Realtime ASR",
        ServiceAdapter::AlibabaTokenPlanRealtime,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::AutoOnly,
            partial_results: true,
            models: TOKEN_PLAN_REALTIME_MODELS,
            context_max_chars: None,
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: ALIBABA_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    llm: &super::chat::TOKEN_PLAN_HOOKS,
    ..EndpointSpec::base(
        ALIBABA_TOKEN_PLAN_PROVIDER,
        "Alibaba Cloud Token Plan",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed(
                "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
            ),
            &["VRCS_ALIBABA_TOKEN_PLAN_API_KEY"],
            &[],
            false,
        ),
        ALIBABA_TOKEN_PLAN_SERVICES,
        SHARED_PURPOSES,
    )
};

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("alibaba-token-plan-cn")
}
