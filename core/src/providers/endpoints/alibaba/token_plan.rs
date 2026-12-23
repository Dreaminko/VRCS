use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::super::spec::{
    ConnectionFieldOption, ConnectionFieldSpec, EndpointSpec, RecognitionServiceSpec,
    SHARED_PURPOSES, connection, multimodal_service, recognition_service_definition,
};
use super::super::super::validation::ProfileValidationError;
use super::super::super::{
    ALIBABA_TOKEN_PLAN_PROVIDER, BaseUrlPolicy, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, RecognitionTransport,
    SERVICE_TOKEN_PLAN_REALTIME, ServiceAdapter, SupportLevel,
};
use super::ALIBABA_DIAGNOSTIC_MODELS;

const TOKEN_PLAN_REALTIME_MODELS: &[&str] = &["qwen-audio-3.0-realtime-plus"];

const REGION_OPTIONS: &[ConnectionFieldOption] = &[
    ConnectionFieldOption {
        value: "china_beijing",
        label: "China (Beijing)",
    },
    ConnectionFieldOption {
        value: "singapore",
        label: "Singapore",
    },
];

const FIELDS: &[ConnectionFieldSpec] = &[ConnectionFieldSpec {
    id: "region",
    label_key: "settings.apiManagement.connectionFields.region",
    field_type: "select",
    required: true,
    default: Some("china_beijing"),
    options: REGION_OPTIONS,
}];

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
    connection_fields: FIELDS,
    diagnostic_models: ALIBABA_DIAGNOSTIC_MODELS,
    normalize_profile: Some(normalize_profile),
    validate_profile: Some(validate_profile),
    resolve_base_url: Some(resolve_base_url),
    models_dev_provider: Some(models_dev_provider),
    llm: &super::chat::TOKEN_PLAN_HOOKS,
    ..EndpointSpec::base(
        ALIBABA_TOKEN_PLAN_PROVIDER,
        "Alibaba Cloud Token Plan",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Regional,
            &["VRCS_ALIBABA_TOKEN_PLAN_API_KEY"],
            &[],
            false,
        ),
        ALIBABA_TOKEN_PLAN_SERVICES,
        SHARED_PURPOSES,
    )
};

pub(crate) fn token_plan_host(profile: &ApiProfile) -> Result<&'static str, String> {
    match profile.region.as_deref().unwrap_or("china_beijing") {
        "china_beijing" => Ok("token-plan.cn-beijing.maas.aliyuncs.com"),
        "singapore" => Ok("token-plan.ap-southeast-1.maas.aliyuncs.com"),
        other => Err(format!(
            "Unsupported Alibaba Cloud Token Plan region: {other}"
        )),
    }
}

fn normalize_profile(profile: &mut ApiProfile) {
    if profile.region.is_none() {
        profile.region = Some("china_beijing".into());
    }
}

fn validate_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    token_plan_host(profile).map_err(|detail| ProfileValidationError::new("region", detail))?;
    if profile.workspace_id.is_some() || profile.base_url.is_some() {
        return Err(ProfileValidationError::new(
            if profile.workspace_id.is_some() {
                "workspace_id"
            } else {
                "base_url"
            },
            "Alibaba Cloud Token Plan profiles cannot contain a Workspace ID or Base URL",
        ));
    }
    if profile.auth_mode != ApiAuthMode::Bearer || profile.is_local {
        return Err(ProfileValidationError::new(
            if profile.auth_mode != ApiAuthMode::Bearer {
                "auth_mode"
            } else {
                "is_local"
            },
            "Alibaba Cloud Token Plan profile connection metadata is inconsistent",
        ));
    }
    Ok(())
}

fn resolve_base_url(profile: &ApiProfile) -> Result<String, String> {
    Ok(format!(
        "https://{}/compatible-mode/v1",
        token_plan_host(profile)?
    ))
}

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("alibaba-token-plan-cn")
}
