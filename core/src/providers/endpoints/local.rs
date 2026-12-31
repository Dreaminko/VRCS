use serde_json::{Value, json};

use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    ConnectionFieldSpec, EndpointSpec, LLM_PURPOSES, LlmHooks, RecognitionServiceSpec,
    SHARED_PURPOSES, THINKING_MODE_CONNECTION_FIELDS, ThinkingControl, connection,
    multimodal_service, normalize_thinking_mode, recognition_service_definition,
    validate_thinking_mode,
};
use super::super::validation::{
    ProfileValidationError, is_loopback_url, validate_connection_fields, validate_editable_base_url,
};
use super::super::{
    BaseUrlPolicy, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION, LM_STUDIO_PROVIDER, LOCAL_LLAMA_PROVIDER,
    MANAGED_LLAMA_PROFILE_ID, OLLAMA_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, QWEN_LOCAL_PROVIDER, RecognitionLanguageSupport,
    RecognitionTransport, SERVICE_OLLAMA_TRANSCRIPTION, SERVICE_QWEN_LOCAL_TRANSCRIPTION,
    SERVICE_VRCS_LAN_ASR, SERVICE_VRCS_LAN_LLM, ServiceAdapter, SupportLevel, VRCS_LAN_PROVIDER,
};

const OLLAMA_DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434/v1";

const QWEN_LOCAL_ASR_MODELS: &[&str] = &["Qwen/Qwen3-ASR-0.6B", "Qwen/Qwen3-ASR-1.7B"];

const LM_STUDIO_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "lm_studio_chat_completions",
    "LM Studio Chat Completions",
    ServiceAdapter::OpenAiChatCompletions {
        behavior: OpenAiProtocolBehavior::Standard,
    },
    SupportLevel::ProtocolCompatible,
)];

const OLLAMA_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "ollama_chat_completions",
        "Ollama Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Ollama,
        },
        SupportLevel::ProtocolCompatible,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        ..recognition_service_definition(
            SERVICE_OLLAMA_TRANSCRIPTION,
            "Ollama Transcription",
            ServiceAdapter::OpenAiAudioTranscriptions,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: &[],
                context_max_chars: Some(400),
                support: SupportLevel::ProtocolCompatible,
                min_silence_seconds: 0.1,
            },
        )
    },
];

const QWEN_LOCAL_SERVICES: &[ProviderServiceDefinition] = &[recognition_service_definition(
    SERVICE_QWEN_LOCAL_TRANSCRIPTION,
    "Local Qwen ASR",
    ServiceAdapter::OpenAiAudioTranscriptions,
    RecognitionServiceSpec {
        transport: RecognitionTransport::SegmentedUpload,
        language_mode: RecognitionLanguageSupport::Single,
        partial_results: false,
        models: QWEN_LOCAL_ASR_MODELS,
        context_max_chars: None,
        support: SupportLevel::ProtocolCompatible,
        min_silence_seconds: 0.1,
    },
)];

const LOCAL_LLAMA_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "llama_local_chat_completions",
    "Local llama.cpp",
    ServiceAdapter::ManagedLlamaChatCompletions,
    SupportLevel::ProtocolCompatible,
)];

pub(crate) const LM_STUDIO_ENDPOINT: EndpointSpec = EndpointSpec {
    allow_unverified_diagnostic_models: true,
    ..EndpointSpec::base(
        LM_STUDIO_PROVIDER,
        "LM Studio",
        ProviderCategory::LocalService,
        connection(
            ApiAuthMode::None,
            BaseUrlPolicy::Editable("http://127.0.0.1:1234/v1"),
            &[],
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            true,
        ),
        LM_STUDIO_SERVICES,
        LLM_PURPOSES,
    )
};

const OLLAMA_HOOKS: LlmHooks = LlmHooks {
    should_filter_inline_reasoning: Some(ollama_should_filter_inline_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const OLLAMA_ENDPOINT: EndpointSpec = EndpointSpec {
    connection_fields: THINKING_MODE_CONNECTION_FIELDS,
    default_timeout_ms: 30_000,
    allow_unverified_diagnostic_models: true,
    normalize_profile: Some(normalize_ollama_profile),
    validate_profile: Some(validate_ollama_profile),
    resolve_base_url: Some(resolve_ollama_base_url),
    filter_service_model: Some(filter_ollama_service_model),
    llm: &OLLAMA_HOOKS,
    ..EndpointSpec::base(
        OLLAMA_PROVIDER,
        "Ollama",
        ProviderCategory::LocalService,
        connection(
            ApiAuthMode::None,
            BaseUrlPolicy::Editable(OLLAMA_DEFAULT_BASE_URL),
            &[],
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            true,
        ),
        OLLAMA_SERVICES,
        SHARED_PURPOSES,
    )
};

pub(crate) const QWEN_LOCAL_ENDPOINT: EndpointSpec = EndpointSpec {
    default_timeout_ms: 30_000,
    supported_languages: &[],
    supports_custom_translation_language: false,
    validate_profile: Some(validate_qwen_local_profile),
    ..EndpointSpec::base(
        QWEN_LOCAL_PROVIDER,
        "Local Qwen ASR",
        ProviderCategory::LocalService,
        connection(
            ApiAuthMode::None,
            BaseUrlPolicy::Editable("http://127.0.0.1:8000/v1"),
            &[],
            &[],
            false,
        ),
        QWEN_LOCAL_SERVICES,
        ASR_PURPOSES,
    )
};

const LOCAL_LLAMA_HOOKS: LlmHooks = LlmHooks {
    thinking_control: Some(llama_thinking_control),
    apply_chat_reasoning: Some(llama_apply_chat_reasoning),
    should_filter_inline_reasoning: Some(llama_should_filter_inline_reasoning),
    ..LlmHooks::DEFAULT
};

use super::super::spec::ASR_PURPOSES;

const VRCS_LAN_CONNECTION_FIELDS: &[ConnectionFieldSpec] = &[ConnectionFieldSpec {
    id: "tls_cert_sha256",
    label_key: "settings.apiManagement.tlsCertFingerprint",
    field_type: "text",
    required: true,
    default: None,
    options: &[],
}];

const VRCS_LAN_SERVICES: &[ProviderServiceDefinition] = &[
    recognition_service_definition(
        SERVICE_VRCS_LAN_ASR,
        "LAN Qwen3 ASR",
        ServiceAdapter::VrcsLanTranscription,
        RecognitionServiceSpec {
            transport: RecognitionTransport::SegmentedUpload,
            language_mode: RecognitionLanguageSupport::Single,
            partial_results: false,
            models: &["qwen3-asr-0.6b-q8_0", "qwen3-asr-1.7b-q8_0"],
            context_max_chars: None,
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
    multimodal_service(
        SERVICE_VRCS_LAN_LLM,
        "LAN Models",
        ServiceAdapter::VrcsLanChatCompletions,
        SupportLevel::Native,
    ),
];

pub(crate) const VRCS_LAN_ENDPOINT: EndpointSpec = EndpointSpec {
    connection_fields: VRCS_LAN_CONNECTION_FIELDS,
    default_timeout_ms: 60_000,
    validate_profile: Some(validate_vrcs_lan_profile),
    llm: &LOCAL_LLAMA_HOOKS,
    ..EndpointSpec::base(
        VRCS_LAN_PROVIDER,
        "LAN Server",
        ProviderCategory::LocalService,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Editable("https://192.168.1.10:8769"),
            &[],
            &[],
            false,
        ),
        VRCS_LAN_SERVICES,
        SHARED_PURPOSES,
    )
};

pub(crate) const LOCAL_LLAMA_ENDPOINT: EndpointSpec = EndpointSpec {
    in_catalog: false,
    llm: &LOCAL_LLAMA_HOOKS,
    ..EndpointSpec::base(
        LOCAL_LLAMA_PROVIDER,
        "Local Models (llama.cpp)",
        ProviderCategory::LocalService,
        connection(
            ApiAuthMode::None,
            BaseUrlPolicy::Fixed("http://127.0.0.1"),
            &[],
            &[],
            false,
        ),
        LOCAL_LLAMA_SERVICES,
        LLM_PURPOSES,
    )
};

fn ollama_should_filter_inline_reasoning(_model: &str) -> bool {
    true
}

fn normalize_ollama_base_url(base_url: &str) -> String {
    let trimmed = base_url.trim();
    let Ok(mut url) = reqwest::Url::parse(trimmed) else {
        return trimmed.to_owned();
    };
    if matches!(url.path(), "" | "/") {
        url.set_path("/v1");
        return url.into();
    }
    trimmed.to_owned()
}

fn normalize_ollama_profile(profile: &mut ApiProfile) {
    normalize_thinking_mode(profile);
    if let Some(base_url) = profile.base_url.as_deref() {
        profile.base_url = Some(normalize_ollama_base_url(base_url));
    }
}

fn validate_ollama_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    validate_connection_fields(profile)?;
    validate_thinking_mode(profile)
}

fn resolve_ollama_base_url(profile: &ApiProfile) -> Result<String, String> {
    let base_url = profile
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(OLLAMA_DEFAULT_BASE_URL);
    Ok(normalize_ollama_base_url(base_url))
}

fn filter_ollama_service_model(service: &ProviderServiceDefinition, model: &str) -> bool {
    if service.id == SERVICE_OLLAMA_TRANSCRIPTION {
        super::super::recognition_model_supported(service, model)
    } else {
        true
    }
}

fn llama_thinking_control(_model: &str) -> ThinkingControl {
    ThinkingControl::DisableSupported
}

fn llama_apply_chat_reasoning(body: &mut Value, _model: &str, enabled: bool, _stream: bool) {
    body["chat_template_kwargs"] = json!({ "enable_thinking": enabled });
    if !enabled {
        body["reasoning_effort"] = json!("none");
    }
}

fn llama_should_filter_inline_reasoning(_model: &str) -> bool {
    true
}

fn validate_qwen_local_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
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
    let base_url = profile
        .base_url
        .as_deref()
        .unwrap_or("http://127.0.0.1:8000/v1");
    validate_editable_base_url(base_url, profile.requires_api_key())
        .map_err(|detail| ProfileValidationError::new("base_url", detail))?;
    let url = reqwest::Url::parse(base_url).map_err(|_| {
        ProfileValidationError::new("base_url", "The local Qwen ASR Base URL is invalid")
    })?;
    if !is_loopback_url(&url) {
        return Err(ProfileValidationError::new(
            "base_url",
            "Local Qwen ASR requires a loopback Base URL",
        ));
    }
    if profile.auth_mode != ApiAuthMode::None || !profile.is_local {
        return Err(ProfileValidationError::new(
            if profile.auth_mode != ApiAuthMode::None {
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

fn validate_vrcs_lan_profile(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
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
    let base_url = profile
        .base_url
        .as_deref()
        .unwrap_or("https://192.168.1.10:8769");
    validate_editable_base_url(base_url, true)
        .map_err(|detail| ProfileValidationError::new("base_url", detail))?;
    let url = reqwest::Url::parse(base_url).map_err(|_| {
        ProfileValidationError::new("base_url", "The LAN server Base URL is invalid")
    })?;
    if url.scheme() != "https" {
        return Err(ProfileValidationError::new(
            "base_url",
            "LAN Server requires an HTTPS Base URL with pinned certificate fingerprint",
        ));
    }
    let fp = profile.tls_cert_sha256.as_deref().unwrap_or("");
    let normalized: String = fp
        .chars()
        .filter(|c| !matches!(c, ':' | ' ' | '\t' | '\n' | '\r' | '-'))
        .collect();
    if normalized.len() != 64 || !normalized.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ProfileValidationError::new(
            "tls_cert_sha256",
            "TLS certificate SHA-256 fingerprint must be 64 hex characters",
        ));
    }
    if profile.auth_mode != ApiAuthMode::Bearer || !profile.is_local {
        return Err(ProfileValidationError::new(
            if profile.auth_mode != ApiAuthMode::Bearer {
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

pub fn managed_llama_profile() -> ApiProfile {
    ApiProfile {
        id: MANAGED_LLAMA_PROFILE_ID.into(),
        name: "Local Models (llama.cpp)".into(),
        provider: LOCAL_LLAMA_PROVIDER.into(),
        enabled_capabilities: vec![
            CAPABILITY_TEXT_GENERATION.into(),
            CAPABILITY_TEXT_TRANSLATION.into(),
            CAPABILITY_IMAGE_UNDERSTANDING.into(),
        ],
        auth_mode: ApiAuthMode::None,
        is_local: true,
        timeout_ms: 60_000,
        ..ApiProfile::default()
    }
}
