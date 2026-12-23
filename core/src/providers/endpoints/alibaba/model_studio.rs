use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::super::spec::{
    ConnectionFieldOption, ConnectionFieldSpec, EndpointSpec, SHARED_PURPOSES, connection,
};
use super::super::super::validation::ProfileValidationError;
use super::super::super::{ALIBABA_PROVIDER, BaseUrlPolicy, ProviderCategory};
use super::{ALIBABA_DIAGNOSTIC_MODELS, ALIBABA_SERVICES};

const REGION_OPTIONS: &[ConnectionFieldOption] = &[
    ConnectionFieldOption {
        value: "singapore",
        label: "Singapore",
    },
    ConnectionFieldOption {
        value: "china_beijing",
        label: "China (Beijing)",
    },
    ConnectionFieldOption {
        value: "germany_frankfurt",
        label: "Germany (Frankfurt)",
    },
];

const FIELDS: &[ConnectionFieldSpec] = &[
    ConnectionFieldSpec {
        id: "region",
        label_key: "settings.apiManagement.connectionFields.region",
        field_type: "select",
        required: true,
        default: Some("singapore"),
        options: REGION_OPTIONS,
    },
    ConnectionFieldSpec {
        id: "workspace_id",
        label_key: "settings.apiManagement.connectionFields.workspace_id",
        field_type: "text",
        required: false,
        default: None,
        options: &[],
    },
];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    connection_fields: FIELDS,
    diagnostic_models: ALIBABA_DIAGNOSTIC_MODELS,
    normalize_profile: Some(normalize_profile),
    validate_profile: Some(validate_profile),
    ensure_asr_ready: Some(ensure_asr_ready),
    resolve_chat_base_url: Some(super::resolve_http_base_url),
    models_dev_provider: Some(models_dev_provider),
    llm: &super::chat::MODEL_STUDIO_HOOKS,
    ..EndpointSpec::base(
        ALIBABA_PROVIDER,
        "Alibaba Cloud Model Studio",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Regional,
            &["VRCS_QWEN_API_KEY", "DASHSCOPE_API_KEY"],
            &[],
            false,
        ),
        ALIBABA_SERVICES,
        SHARED_PURPOSES,
    )
};

fn normalize_profile(profile: &mut ApiProfile) {
    if profile.region.is_none() {
        profile.region = Some("singapore".into());
    }
}

fn validate_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    if profile.base_url.is_some() {
        return Err(ProfileValidationError::new(
            "base_url",
            "Alibaba Cloud profiles cannot contain a Base URL",
        ));
    }
    let region = profile.region.as_deref().unwrap_or("");
    if !["singapore", "china_beijing", "germany_frankfurt"].contains(&region) {
        return Err(ProfileValidationError::new(
            "region",
            format!("Unsupported Alibaba Cloud region: {region}"),
        ));
    }
    let workspace = profile.workspace_id.as_deref().unwrap_or("").trim();
    if region == "germany_frankfurt" && workspace.is_empty() {
        return Err(ProfileValidationError::new(
            "workspace_id",
            "Alibaba Cloud Germany (Frankfurt) requires a Workspace ID",
        ));
    }
    let valid_workspace = workspace
        .bytes()
        .all(|value| value.is_ascii_alphanumeric() || value == b'-');
    if !workspace.is_empty() && (workspace.len() > 128 || !valid_workspace) {
        return Err(ProfileValidationError::new(
            "workspace_id",
            "The Alibaba Cloud Workspace ID is invalid",
        ));
    }
    if profile.auth_mode != ApiAuthMode::Bearer || profile.is_local {
        return Err(ProfileValidationError::new(
            if profile.auth_mode != ApiAuthMode::Bearer {
                "auth_mode"
            } else {
                "is_local"
            },
            "Alibaba Cloud profile connection metadata is inconsistent",
        ));
    }
    Ok(())
}

fn ensure_asr_ready(profile: &ApiProfile) -> Result<(), (&'static str, &'static str)> {
    if profile
        .workspace_id
        .as_deref()
        .is_none_or(|workspace| workspace.trim().is_empty())
    {
        return Err((
            "asr.alibaba_workspace_missing",
            "Configure an Alibaba Cloud Workspace ID before using speech recognition",
        ));
    }
    Ok(())
}

fn models_dev_provider(profile: &ApiProfile) -> Option<&'static str> {
    match profile.region.as_deref() {
        Some("singapore") | Some("germany_frankfurt") => Some("alibaba"),
        Some("china_beijing") => Some("alibaba-cn"),
        _ => None,
    }
}
