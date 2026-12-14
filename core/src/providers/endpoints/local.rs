use serde_json::{Value, json};

use crate::config::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    ASR_PURPOSES, EndpointSpec, LLM_PURPOSES, LlmHooks, RecognitionServiceSpec, ThinkingControl,
    connection, multimodal_service, recognition_service_definition,
};
use super::super::validation::{
    ProfileValidationError, is_loopback_url, validate_editable_base_url,
};
use super::super::{
    BaseUrlPolicy, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION, LM_STUDIO_PROVIDER, LOCAL_LLAMA_PROVIDER,
    MANAGED_LLAMA_PROFILE_ID, OLLAMA_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, QWEN_LOCAL_PROVIDER, RecognitionLanguageSupport,
    RecognitionTransport, SERVICE_QWEN_LOCAL_TRANSCRIPTION, ServiceAdapter, SupportLevel,
};

const QWEN_LOCAL_ASR_MODELS: &[&str] = &["Qwen/Qwen3-ASR-0.6B", "Qwen/Qwen3-ASR-1.7B"];

const LM_STUDIO_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "lm_studio_chat_completions",
    "LM Studio Chat Completions",
    ServiceAdapter::OpenAiChatCompletions {
        behavior: OpenAiProtocolBehavior::Standard,
    },
    SupportLevel::ProtocolCompatible,
)];

const OLLAMA_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "ollama_chat_completions",
    "Ollama Chat Completions",
    ServiceAdapter::OpenAiChatCompletions {
        behavior: OpenAiProtocolBehavior::Standard,
    },
    SupportLevel::ProtocolCompatible,
)];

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

pub(crate) const OLLAMA_ENDPOINT: EndpointSpec = EndpointSpec {
    allow_unverified_diagnostic_models: true,
    ..EndpointSpec::base(
        OLLAMA_PROVIDER,
        "Ollama",
        ProviderCategory::LocalService,
        connection(
            ApiAuthMode::None,
            BaseUrlPolicy::Editable("http://127.0.0.1:11434/v1"),
            &[],
            &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
            true,
        ),
        OLLAMA_SERVICES,
        LLM_PURPOSES,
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
