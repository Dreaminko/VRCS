use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::super::spec::{
    ConnectionFieldOption, ConnectionFieldSpec, EndpointSpec, SHARED_PURPOSES, connection,
    multimodal_service,
};
use super::super::super::validation::ProfileValidationError;
use super::super::super::{
    BaseUrlPolicy, ProviderCategory, ProviderServiceDefinition, QWEN_CLOUD_PROVIDER,
    ServiceAdapter, SupportLevel,
};
use super::{ALIBABA_DIAGNOSTIC_MODELS, ALIBABA_SERVICES};

// Region IDs are QwenCloud API values, independent of Model Studio's settings.
pub(crate) const QWEN_CLOUD_REGIONS: &[(&str, &str, &str)] = &[
    (
        "ap-southeast-1",
        "Singapore",
        "ap-southeast-1.maas.qwencloudapi.com",
    ),
    (
        "cn-beijing",
        "China (Beijing)",
        "cn-beijing.maas.qwencloudapi.com",
    ),
    (
        "eu-central-1",
        "Germany (Frankfurt)",
        "eu-central-1.maas.qwencloudapi.com",
    ),
    (
        "cn-hongkong",
        "China (Hong Kong)",
        "cn-hongkong.maas.qwencloudapi.com",
    ),
    (
        "ap-northeast-1",
        "Japan (Tokyo)",
        "ap-northeast-1.maas.qwencloudapi.com",
    ),
    (
        "us-east-1",
        "US (Virginia)",
        "us-east-1.maas.qwencloudapi.com",
    ),
];

const REGION_OPTIONS: &[ConnectionFieldOption] = &[
    ConnectionFieldOption {
        value: "ap-southeast-1",
        label: "Singapore",
    },
    ConnectionFieldOption {
        value: "cn-beijing",
        label: "China (Beijing)",
    },
    ConnectionFieldOption {
        value: "eu-central-1",
        label: "Germany (Frankfurt)",
    },
    ConnectionFieldOption {
        value: "cn-hongkong",
        label: "China (Hong Kong)",
    },
    ConnectionFieldOption {
        value: "ap-northeast-1",
        label: "Japan (Tokyo)",
    },
    ConnectionFieldOption {
        value: "us-east-1",
        label: "US (Virginia)",
    },
];

const FIELDS: &[ConnectionFieldSpec] = &[ConnectionFieldSpec {
    id: "region",
    label_key: "settings.apiManagement.connectionFields.region",
    field_type: "select",
    required: true,
    default: Some("ap-southeast-1"),
    options: REGION_OPTIONS,
}];

const QWEN_CLOUD_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "qwen_cloud_chat_completions",
        "QwenCloud Chat Completions",
        ServiceAdapter::AlibabaChatCompletions,
        SupportLevel::ProtocolCompatible,
    ),
    ALIBABA_SERVICES[1],
    ALIBABA_SERVICES[2],
    ALIBABA_SERVICES[3],
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    connection_fields: FIELDS,
    diagnostic_models: ALIBABA_DIAGNOSTIC_MODELS,
    validate_profile: Some(validate_profile),
    resolve_base_url: Some(resolve_base_url),
    llm: &super::chat::QWEN_PLATFORM_HOOKS,
    ..EndpointSpec::base(
        QWEN_CLOUD_PROVIDER,
        "QwenCloud",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Regional,
            &["VRCS_QWEN_CLOUD_API_KEY"],
            &[],
            false,
        ),
        QWEN_CLOUD_SERVICES,
        SHARED_PURPOSES,
    )
};

pub(crate) fn qwen_cloud_host(profile: &ApiProfile) -> Result<&'static str, String> {
    QWEN_CLOUD_REGIONS
        .iter()
        .find(|(region, _, _)| Some(*region) == profile.region.as_deref())
        .map(|(_, _, host)| *host)
        .ok_or_else(|| {
            format!(
                "Unsupported QwenCloud region: {}",
                profile.region.as_deref().unwrap_or_default()
            )
        })
}

fn resolve_base_url(profile: &ApiProfile) -> Result<String, String> {
    Ok(format!(
        "https://{}/compatible-mode/v1",
        qwen_cloud_host(profile)?
    ))
}

fn validate_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    qwen_cloud_host(profile).map_err(|detail| ProfileValidationError::new("region", detail))?;
    if profile.workspace_id.is_some() || profile.base_url.is_some() {
        return Err(ProfileValidationError::new(
            if profile.workspace_id.is_some() {
                "workspace_id"
            } else {
                "base_url"
            },
            "QwenCloud profiles cannot contain a Workspace ID or Base URL",
        ));
    }
    if profile.auth_mode != ApiAuthMode::Bearer || profile.is_local {
        return Err(ProfileValidationError::new(
            if profile.auth_mode != ApiAuthMode::Bearer {
                "auth_mode"
            } else {
                "is_local"
            },
            "QwenCloud profile connection metadata is inconsistent",
        ));
    }
    Ok(())
}
