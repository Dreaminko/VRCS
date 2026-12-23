use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    ConnectionFieldSpec, EndpointSpec, LLM_PURPOSES, connection, translation_service,
};
use super::super::validation::ProfileValidationError;
use super::super::{
    BaseUrlPolicy, MICROSOFT_PROVIDER, ProviderCategory, ProviderServiceDefinition, ServiceAdapter,
};

const FIELDS: &[ConnectionFieldSpec] = &[ConnectionFieldSpec {
    id: "region",
    label_key: "settings.apiManagement.connectionFields.region",
    field_type: "text",
    required: true,
    default: None,
    options: &[],
}];

const MICROSOFT_SERVICES: &[ProviderServiceDefinition] = &[translation_service(
    "microsoft_text_translation",
    "Microsoft Text Translation",
    ServiceAdapter::MicrosoftTextTranslation,
)];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    connection_fields: FIELDS,
    supports_custom_translation_language: false,
    normalize_profile: Some(normalize_profile),
    validate_profile: Some(validate_profile),
    ..EndpointSpec::base(
        MICROSOFT_PROVIDER,
        "Microsoft Translator",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Regional,
            &["VRCS_MICROSOFT_TRANSLATOR_KEY"],
            &[],
            false,
        ),
        MICROSOFT_SERVICES,
        LLM_PURPOSES,
    )
};

fn normalize_profile(profile: &mut ApiProfile) {
    profile.workspace_id = None;
}

fn validate_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    let region = profile.region.as_deref().unwrap_or("").trim();
    if region.is_empty() || region.len() > 64 {
        return Err(ProfileValidationError::new(
            "region",
            "Microsoft Translator region must contain 1 to 64 characters",
        ));
    }
    if profile.workspace_id.is_some() || profile.base_url.is_some() {
        return Err(ProfileValidationError::new(
            if profile.workspace_id.is_some() {
                "workspace_id"
            } else {
                "base_url"
            },
            "Microsoft Translator profiles contain unsupported connection fields",
        ));
    }
    if profile.auth_mode != ApiAuthMode::Bearer || profile.is_local {
        return Err(ProfileValidationError::new(
            if profile.auth_mode != ApiAuthMode::Bearer {
                "auth_mode"
            } else {
                "is_local"
            },
            "Microsoft Translator profile connection metadata is inconsistent",
        ));
    }
    Ok(())
}
