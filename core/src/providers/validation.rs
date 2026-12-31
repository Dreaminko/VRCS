use std::collections::HashSet;

use crate::providers::{ApiAuthMode, ApiProfile};

use super::{BaseUrlPolicy, ProviderCategory, definition, provider_capability_ids};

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
    let endpoint = super::endpoint(&profile.provider).ok_or_else(|| {
        ProfileValidationError::new(
            "provider",
            format!("Unsupported API provider: {}", profile.provider),
        )
    })?;
    let provider = definition(&profile.provider).expect("registered endpoint has definition");

    validate_capabilities(profile)
        .map_err(|detail| ProfileValidationError::new("enabled_capabilities", detail))?;

    if !endpoint.supports_thinking_mode() && profile.thinking_mode.is_some() {
        return Err(ProfileValidationError::new(
            "thinking_mode",
            format!(
                "API profile {} contains unsupported connection fields",
                profile.provider
            ),
        ));
    }

    if let Some(validate) = endpoint.validate_profile {
        validate(profile)?;
    } else {
        validate_connection_fields(profile)?;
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

pub(super) fn validate_connection_fields(
    profile: &ApiProfile,
) -> Result<(), ProfileValidationError> {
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

pub(crate) fn validate_editable_base_url(
    base_url: &str,
    sends_bearer_token: bool,
) -> Result<(), String> {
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
    if sends_bearer_token && url.scheme() == "http" && !is_local_or_lan_url(&url) {
        return Err("API profiles cannot send Bearer credentials over remote HTTP".into());
    }
    Ok(())
}

pub(crate) fn is_loopback_url(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    })
}

/// Allows loopback, RFC 1918 private ranges, link-local, IPv6 ULA, and
/// CGNAT `100.64.0.0/10` (Tailscale / ZeroTier virtual LANs).
pub(crate) fn is_allowed_lan_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_allowed_lan_ipv4(v4),
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_allowed_lan_ipv4(mapped);
            }
            if v6.is_loopback() {
                return true;
            }
            let first = v6.segments()[0];
            // ULA fc00::/7 or link-local fe80::/10
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

fn is_allowed_lan_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        // 100.64.0.0/10 (RFC 6598 CGNAT — Tailscale / ZeroTier)
        || (o[0] == 100 && (64..=127).contains(&o[1]))
}

pub(crate) fn is_local_or_lan_url(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let bare = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        return is_allowed_lan_ip(ip);
    }
    is_local_or_lan_domain(bare)
}

fn is_local_or_lan_domain(domain: &str) -> bool {
    let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() || normalized.starts_with('.') || normalized.contains("..") {
        return false;
    }
    normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || !normalized.contains('.')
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
        ALIBABA_PROVIDER, CAPABILITY_TEXT_GENERATION, DEEPSEEK_PROVIDER, OLLAMA_PROVIDER,
        OPENAI_COMPATIBLE_PROVIDER, QWEN_CLOUD_PROVIDER, QWEN_LOCAL_PROVIDER,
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
            super::super::VRCS_LAN_PROVIDER,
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
            } else if provider.id == super::super::VRCS_LAN_PROVIDER {
                profile.base_url = Some("https://192.168.1.10:8769".into());
                profile.tls_cert_sha256 = Some("a".repeat(64));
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
    fn bearer_http_allows_loopback_and_lan_hosts_but_rejects_public_hosts() {
        let allowed_urls = [
            "http://localhost:8080/v1",
            "http://localhost.:8080/v1",
            "http://api.localhost:8080/v1",
            "http://127.0.0.1:8080/v1",
            "http://127.0.1.1:8080/v1",
            "http://10.0.0.5:8080/v1",
            "http://172.16.0.1:8080/v1",
            "http://172.31.255.254:8080/v1",
            "http://192.168.1.10:8080/v1",
            "http://169.254.1.2:8080/v1",
            "http://100.64.0.1:8080/v1",
            "http://100.127.255.254:8080/v1",
            "http://[::1]:8080/v1",
            "http://[fc00::1]:8080/v1",
            "http://[fd12:3456::1]:8080/v1",
            "http://[fe80::1]:8080/v1",
            "http://[::ffff:127.0.0.1]:8080/v1",
            "http://[::ffff:192.168.1.10]:8080/v1",
            "http://[::ffff:10.0.0.5]:8080/v1",
            "http://[::ffff:100.100.100.2]:8080/v1",
            "http://strata.local:8080/v1",
            "http://strata.local.:8080/v1",
            "http://strata:8080/v1",
            "http://workstation:8080/v1",
        ];
        for url in allowed_urls {
            let mut custom = profile(OPENAI_COMPATIBLE_PROVIDER);
            custom.auth_mode = ApiAuthMode::Bearer;
            custom.base_url = Some(url.into());
            assert!(
                validate_profile(&custom).is_ok(),
                "expected allowed LAN/local HTTP URL: {url}"
            );
        }

        let rejected_urls = [
            "http://example.com/v1",
            "http://api.example.com/v1",
            "http://192.0.2.1/v1",
            "http://8.8.8.8/v1",
            "http://1.1.1.1/v1",
            "http://0.0.0.0:8080/v1",
            "http://100.63.255.255/v1",
            "http://100.128.0.1/v1",
            "http://172.15.255.255/v1",
            "http://172.32.0.1/v1",
            "http://134744072/v1",
            "http://[2001:4860:4860::8888]/v1",
            "http://[::]:8080/v1",
            "http://[::ffff:8.8.8.8]/v1",
            "http://[::ffff:192.0.2.1]/v1",
            "http://[::ffff:0.0.0.0]/v1",
        ];
        for url in rejected_urls {
            let mut custom = profile(OPENAI_COMPATIBLE_PROVIDER);
            custom.auth_mode = ApiAuthMode::Bearer;
            custom.base_url = Some(url.into());
            assert_eq!(
                validate_profile(&custom).unwrap_err(),
                "API profiles cannot send Bearer credentials over remote HTTP",
                "expected rejected public HTTP URL: {url}"
            );
        }

        // VRCS LAN Server still requires HTTPS even on a private LAN IP.
        let mut lan = profile(super::super::VRCS_LAN_PROVIDER);
        lan.auth_mode = ApiAuthMode::Bearer;
        lan.is_local = true;
        lan.base_url = Some("http://192.168.1.10:8769".into());
        lan.tls_cert_sha256 = Some("a".repeat(64));
        assert!(validate_profile(&lan).is_err());
    }

    #[test]
    fn thinking_mode_is_only_supported_with_valid_values_on_openai_compatible() {
        let mut custom = profile(OPENAI_COMPATIBLE_PROVIDER);
        custom.base_url = Some("https://example.com/v1".into());
        assert!(validate_profile(&custom).is_ok());
        for mode in ["default", "enabled", "disabled"] {
            custom.thinking_mode = Some(mode.into());
            assert!(validate_profile(&custom).is_ok(), "{mode}");
        }
        custom.thinking_mode = Some("invalid".into());
        let err = validate_profile_fields(&custom).unwrap_err();
        assert_eq!(err.field, "thinking_mode");

        let mut ollama = profile(OLLAMA_PROVIDER);
        ollama.auth_mode = ApiAuthMode::None;
        ollama.is_local = true;
        for mode in ["default", "enabled", "disabled"] {
            ollama.thinking_mode = Some(mode.into());
            assert!(validate_profile(&ollama).is_ok(), "ollama {mode}");
        }
        ollama.thinking_mode = Some("invalid".into());
        let err = validate_profile_fields(&ollama).unwrap_err();
        assert_eq!(err.field, "thinking_mode");

        let mut openai = profile(super::super::OPENAI_PROVIDER);
        openai.thinking_mode = Some("disabled".into());
        let err = validate_profile_fields(&openai).unwrap_err();
        assert_eq!(err.field, "thinking_mode");
    }

    #[test]
    fn local_qwen_asr_requires_loopback_without_credentials() {
        let mut local = profile(QWEN_LOCAL_PROVIDER);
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
