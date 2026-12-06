use std::collections::HashSet;

use crate::config::{ApiAuthMode, ApiProfile};

use super::{
    ALIBABA_PROVIDER, BaseUrlPolicy, MICROSOFT_PROVIDER, ProviderCategory, QWEN_CLOUD_PROVIDER,
    QWEN_LOCAL_PROVIDER, definition, provider_capability_ids, qwen_cloud_host,
};

pub(crate) fn validate_profile(profile: &ApiProfile) -> Result<(), String> {
    validate_profile_fields(profile).map_err(|error| error.detail)
}

#[derive(Debug)]
pub(crate) struct ProfileValidationError {
    pub(crate) field: &'static str,
    pub(crate) detail: String,
}

impl ProfileValidationError {
    pub(crate) fn new(field: &'static str, detail: impl Into<String>) -> Self {
        Self {
            field,
            detail: detail.into(),
        }
    }
}

pub(crate) fn validate_profile_fields(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    let provider = definition(&profile.provider).ok_or_else(|| {
        ProfileValidationError::new(
            "provider",
            format!("Unsupported API provider: {}", profile.provider),
        )
    })?;

    validate_capabilities(profile)
        .map_err(|detail| ProfileValidationError::new("enabled_capabilities", detail))?;
    match profile.provider.as_str() {
        ALIBABA_PROVIDER => validate_alibaba_profile(profile)?,
        QWEN_CLOUD_PROVIDER => validate_qwen_cloud_profile(profile)?,
        MICROSOFT_PROVIDER => validate_microsoft_profile(profile)?,
        _ => validate_connection_fields(profile)?,
    }

    if profile.timeout_ms < 1_000 || profile.timeout_ms > 120_000 {
        return Err(ProfileValidationError::new(
            "timeout_ms",
            "API profile timeout_ms must be between 1000 and 120000",
        ));
    }
    if !provider.connection.allow_custom_headers && !profile.headers.is_empty() {
        return Err(ProfileValidationError::new(
            "headers",
            format!(
                "API profile {} does not support custom HTTP headers",
                profile.provider
            ),
        ));
    }
    if provider.connection.allow_custom_headers {
        validate_custom_headers(profile)
            .map_err(|detail| ProfileValidationError::new("headers", detail))?;
    }
    Ok(())
}

fn validate_capabilities(profile: &ApiProfile) -> Result<(), String> {
    if profile.enabled_capabilities.is_empty() {
        return Err("An API profile must enable at least one capability".into());
    }
    let supported = provider_capability_ids(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    let mut enabled = HashSet::new();
    for capability in &profile.enabled_capabilities {
        if capability.trim().is_empty() || !supported.contains(&capability.as_str()) {
            return Err(format!(
                "Unsupported capability for provider {}: {capability}",
                profile.provider
            ));
        }
        if !enabled.insert(capability.as_str()) {
            return Err(format!(
                "API profile capability is duplicated: {capability}"
            ));
        }
    }
    Ok(())
}

fn validate_connection_fields(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    let provider = definition(&profile.provider).expect("provider validated before connection");
    if profile.region.is_some() || profile.workspace_id.is_some() {
        return Err(ProfileValidationError::new(
            if profile.region.is_some() {
                "region"
            } else {
                "workspace_id"
            },
            format!(
                "API profile {} contains unsupported connection fields",
                profile.provider
            ),
        ));
    }
    match provider.connection.base_url {
        BaseUrlPolicy::Fixed(_) => {
            if profile.base_url.is_some() {
                return Err(ProfileValidationError::new(
                    "base_url",
                    format!(
                        "API profile {} cannot override its Base URL",
                        profile.provider
                    ),
                ));
            }
        }
        BaseUrlPolicy::Regional => {
            return Err(ProfileValidationError::new(
                "region",
                format!(
                    "API profile {} requires provider-specific regional validation",
                    profile.provider
                ),
            ));
        }
        BaseUrlPolicy::Editable(default) => {
            let base_url = profile.base_url.as_deref().unwrap_or(default);
            validate_editable_base_url(base_url, profile.requires_api_key())
                .map_err(|detail| ProfileValidationError::new("base_url", detail))?;
            if profile.provider == QWEN_LOCAL_PROVIDER {
                let url = reqwest::Url::parse(base_url).map_err(|_| {
                    ProfileValidationError::new(
                        "base_url",
                        "The local Qwen ASR Base URL is invalid",
                    )
                })?;
                if !is_loopback_url(&url) {
                    return Err(ProfileValidationError::new(
                        "base_url",
                        "Local Qwen ASR requires a loopback Base URL",
                    ));
                }
            }
        }
    }

    let expected_local = provider.category == ProviderCategory::LocalService;
    let auth_is_valid = if provider.category == ProviderCategory::CustomProtocol {
        matches!(profile.auth_mode, ApiAuthMode::Bearer | ApiAuthMode::None)
    } else {
        profile.auth_mode == provider.connection.auth_mode
    };
    let local_is_valid =
        provider.category == ProviderCategory::CustomProtocol || profile.is_local == expected_local;
    if !auth_is_valid || !local_is_valid {
        return Err(ProfileValidationError::new(
            if !auth_is_valid {
                "auth_mode"
            } else {
                "is_local"
            },
            format!(
                "API profile {} connection metadata is inconsistent",
                profile.provider
            ),
        ));
    }
    Ok(())
}

fn validate_qwen_cloud_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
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

fn validate_alibaba_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    if profile.base_url.is_some() {
        return Err(ProfileValidationError::new(
            "base_url",
            "Alibaba Cloud profiles cannot contain a Base URL",
        ));
    }
    let region = profile.region.as_deref().unwrap_or("");
    if !["singapore", "china_beijing"].contains(&region) {
        return Err(ProfileValidationError::new(
            "region",
            format!("Unsupported Alibaba Cloud region: {region}"),
        ));
    }
    let workspace = profile.workspace_id.as_deref().unwrap_or("").trim();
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

fn validate_microsoft_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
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

fn validate_editable_base_url(base_url: &str, sends_bearer_token: bool) -> Result<(), String> {
    let base_url = base_url.trim();
    if base_url.is_empty() || base_url.len() > 2048 {
        return Err("The API profile Base URL must contain 1 to 2048 characters".into());
    }
    let url = reqwest::Url::parse(base_url)
        .map_err(|_| "The API profile Base URL is invalid".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("The API profile Base URL must use HTTP or HTTPS".into());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "The API profile Base URL cannot contain credentials, a query, or a fragment".into(),
        );
    }
    if sends_bearer_token && url.scheme() == "http" && !is_loopback_url(&url) {
        return Err("API profiles cannot send Bearer credentials over remote HTTP".into());
    }
    Ok(())
}

fn is_loopback_url(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    })
}

fn validate_custom_headers(profile: &ApiProfile) -> Result<(), String> {
    if profile.headers.len() > 16 {
        return Err("API profiles can contain at most 16 custom headers".into());
    }
    const BLOCKED_HEADERS: [&str; 11] = [
        "authorization",
        "proxy-authorization",
        "cookie",
        "set-cookie",
        "x-api-key",
        "x-goog-api-key",
        "content-type",
        "accept",
        "user-agent",
        "host",
        "content-length",
    ];
    let mut names = HashSet::new();
    for header in &profile.headers {
        let name = header.name.trim();
        if name.is_empty()
            || name.len() > 128
            || !name.bytes().all(is_http_token_byte)
            || BLOCKED_HEADERS.contains(&name.to_ascii_lowercase().as_str())
        {
            return Err(format!("Custom HTTP header name is not allowed: {name}"));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("Custom HTTP header is duplicated: {name}"));
        }
        if header.value.len() > 2048
            || header.value.contains('\r')
            || header.value.contains('\n')
            || reqwest::header::HeaderValue::from_str(&header.value).is_err()
        {
            return Err(format!("Custom HTTP header value is invalid: {name}"));
        }
    }
    Ok(())
}

fn is_http_token_byte(value: u8) -> bool {
    value.is_ascii_alphanumeric()
        || matches!(
            value,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{
        CAPABILITY_TEXT_GENERATION, DEEPSEEK_PROVIDER, OLLAMA_PROVIDER, OPENAI_COMPATIBLE_PROVIDER,
    };

    fn profile(provider: &str) -> ApiProfile {
        ApiProfile {
            id: "profile".into(),
            name: "Profile".into(),
            provider: provider.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
            ..ApiProfile::default()
        }
    }

    #[test]
    fn image_capability_is_explicit_and_uses_existing_profile_validation() {
        use crate::providers::{
            ALIBABA_TOKEN_PLAN_PROVIDER, CAPABILITY_IMAGE_UNDERSTANDING, GEMINI_PROVIDER,
            GROQ_PROVIDER, LM_STUDIO_PROVIDER, MIMO_PROVIDER, OPENAI_PROVIDER, OPENROUTER_PROVIDER,
            QWEN_AI_PROVIDER, catalog, profile_capabilities, supports_llm_models,
        };
        let supported = [
            ALIBABA_PROVIDER,
            ALIBABA_TOKEN_PLAN_PROVIDER,
            DEEPSEEK_PROVIDER,
            GEMINI_PROVIDER,
            GROQ_PROVIDER,
            OPENAI_PROVIDER,
            OPENAI_COMPATIBLE_PROVIDER,
            OPENROUTER_PROVIDER,
            LM_STUDIO_PROVIDER,
            MIMO_PROVIDER,
            OLLAMA_PROVIDER,
            QWEN_AI_PROVIDER,
            QWEN_CLOUD_PROVIDER,
        ];
        for provider in catalog() {
            let expected = supported.contains(&provider.id);
            assert_eq!(
                provider.capabilities.supports_image_understanding, expected,
                "{}",
                provider.id
            );
            assert_eq!(
                serde_json::to_value(provider.capabilities).unwrap()["supports_image_understanding"],
                expected
            );
            let mut profile = profile(provider.id);
            profile.enabled_capabilities = vec![CAPABILITY_IMAGE_UNDERSTANDING.into()];
            profile.auth_mode = provider.connection.auth_mode;
            profile.is_local = provider.category == super::super::ProviderCategory::LocalService;
            if provider.id == OPENAI_COMPATIBLE_PROVIDER {
                profile.base_url = Some("https://example.com/v1".into());
            }
            if provider.id == ALIBABA_PROVIDER {
                profile.region = Some("singapore".into());
            } else if provider.id == QWEN_CLOUD_PROVIDER {
                profile.region = Some("ap-southeast-1".into());
            }
            assert_eq!(
                validate_capabilities(&profile).is_ok(),
                expected,
                "{}",
                provider.id
            );
            if expected {
                assert!(validate_profile(&profile).is_ok());
                let capabilities = profile_capabilities(&profile).unwrap();
                assert!(capabilities.supports_image_understanding);
                assert!(!capabilities.supports_text_generation);
                assert!(!capabilities.supports_translation);
                assert!(supports_llm_models(&profile));
                profile.enabled_capabilities = vec![CAPABILITY_TEXT_GENERATION.into()];
                assert!(
                    !profile_capabilities(&profile)
                        .unwrap()
                        .supports_image_understanding
                );
                profile.enabled_capabilities = vec![CAPABILITY_IMAGE_UNDERSTANDING.into(); 2];
                assert!(validate_capabilities(&profile).is_err());
            }
        }
    }

    #[test]
    fn legacy_preset_does_not_control_brand_validation() {
        let mut profile = profile(DEEPSEEK_PROVIDER);
        profile.preset_id = Some("custom-legacy-value".into());
        assert!(validate_profile(&profile).is_ok());
    }

    #[test]
    fn editable_profiles_apply_transport_safety_rules() {
        let mut custom = profile(OPENAI_COMPATIBLE_PROVIDER);
        custom.base_url = Some("http://192.0.2.1/v1".into());
        assert!(validate_profile(&custom).is_err());
        custom.auth_mode = ApiAuthMode::None;
        assert!(validate_profile(&custom).is_ok());

        let mut ollama = profile(OLLAMA_PROVIDER);
        ollama.auth_mode = ApiAuthMode::None;
        ollama.is_local = true;
        assert!(validate_profile(&ollama).is_ok());
    }

    #[test]
    fn local_qwen_asr_requires_loopback_without_credentials() {
        let mut local = profile(super::super::QWEN_LOCAL_PROVIDER);
        local.enabled_capabilities = vec![super::super::CAPABILITY_SPEECH_TO_TEXT.into()];
        local.auth_mode = ApiAuthMode::None;
        local.is_local = true;
        local.base_url = Some("http://127.0.0.1:8000/v1".into());
        assert!(validate_profile(&local).is_ok());

        local.base_url = Some("http://192.0.2.1:8000/v1".into());
        assert!(validate_profile(&local).is_err());
        local.base_url = Some("https://example.com/v1".into());
        assert!(validate_profile(&local).is_err());
        local.base_url = Some("http://[::1]:8000/v1".into());
        assert!(validate_profile(&local).is_ok());
        local.auth_mode = ApiAuthMode::Bearer;
        assert!(validate_profile(&local).is_err());
    }
}
