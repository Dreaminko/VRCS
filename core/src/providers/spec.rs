use crate::providers::{ApiAuthMode, ApiProfile, ReasoningSetting};

use super::model_catalog::{ModelDetails, ReasoningControl, ReasoningOptions};
use super::validation::ProfileValidationError;
use super::{
    BaseUrlPolicy, CAPABILITY_IMAGE_UNDERSTANDING, CAPABILITY_SPEECH_TO_TEXT,
    CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION, ProviderCategory,
    ProviderConnectionDefinition, ProviderServiceDefinition, RecognitionLanguageSupport,
    RecognitionTransport, ServiceAdapter, SupportLevel,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThinkingControl {
    Unsupported,
    HideOnly,
    DisableSupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EffortWireStyle {
    ReasoningEffortField,
    OpenAiReasoningObject,
    OpenRouterReasoning,
    GeminiThinkingLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BudgetWireStyle {
    None,
    ThinkingBudgetField,
    OpenRouterMaxTokens,
    GeminiThinkingBudget,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ReasoningProtocol {
    pub supports_explicit_control: bool,
    pub requires_provider_api_source: bool,
    pub supports_dynamic_budget: bool,
    pub effort_wire: EffortWireStyle,
    pub budget_wire: BudgetWireStyle,
    pub allowed_catalog_efforts: Option<&'static [&'static str]>,
    pub strip_when_unsupported: &'static [&'static str],
}

impl ReasoningProtocol {
    pub(crate) const NONE: Self = Self {
        supports_explicit_control: false,
        requires_provider_api_source: false,
        supports_dynamic_budget: false,
        effort_wire: EffortWireStyle::ReasoningEffortField,
        budget_wire: BudgetWireStyle::None,
        allowed_catalog_efforts: None,
        strip_when_unsupported: &[],
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HttpErrorClassification {
    ProviderUnavailable,
}

pub(crate) type CatalogReasoningHook =
    fn(&mut serde_json::Value, &ReasoningOptions, bool, Option<&str>);
pub(crate) type RequestSizeCheckHook = fn(&str, &serde_json::Value) -> Result<(), String>;
pub(crate) type HttpErrorClassifierHook = fn(
    reqwest::StatusCode,
    &serde_json::Value,
    Option<std::time::Duration>,
) -> Option<HttpErrorClassification>;
pub(crate) type ExplicitReasoningHook =
    fn(&mut serde_json::Value, &ReasoningSetting, &ReasoningOptions, bool, bool);
pub(crate) type ValidateProfileHook = fn(&ApiProfile) -> Result<(), ProfileValidationError>;
pub(crate) type AsrReadyCheckHook = fn(&ApiProfile) -> Result<(), (&'static str, &'static str)>;
pub(crate) type BaseUrlResolverHook = fn(&ApiProfile) -> Result<String, String>;

#[derive(Clone, Copy)]
pub(crate) struct LlmHooks {
    pub max_tokens_field: &'static str,
    pub output_limit_pointer: &'static str,
    pub user_agent: Option<&'static str>,
    pub uses_native_model_catalog: bool,
    pub native_facts_source: &'static str,
    pub reasoning: ReasoningProtocol,
    pub parse_native_model_details: Option<fn(&serde_json::Value) -> ModelDetails>,
    pub builtin_reasoning_options: Option<fn(&str) -> Option<ReasoningOptions>>,
    pub thinking_control: Option<fn(&str) -> ThinkingControl>,
    pub apply_chat_reasoning: Option<fn(&mut serde_json::Value, &str, bool, bool)>,
    pub apply_catalog_reasoning: Option<CatalogReasoningHook>,
    pub should_filter_inline_reasoning: Option<fn(&str) -> bool>,
    pub check_request_size: Option<RequestSizeCheckHook>,
    pub classify_http_error: Option<HttpErrorClassifierHook>,
    pub post_explicit_reasoning: Option<ExplicitReasoningHook>,
}

impl LlmHooks {
    pub(crate) const DEFAULT: Self = Self {
        max_tokens_field: "max_tokens",
        output_limit_pointer: "/max_tokens",
        user_agent: None,
        uses_native_model_catalog: false,
        native_facts_source: "provider_api",
        reasoning: ReasoningProtocol::NONE,
        parse_native_model_details: None,
        builtin_reasoning_options: None,
        thinking_control: None,
        apply_chat_reasoning: None,
        apply_catalog_reasoning: None,
        should_filter_inline_reasoning: None,
        check_request_size: None,
        classify_http_error: None,
        post_explicit_reasoning: None,
    };
}

pub(crate) fn effort_reasoning_options(efforts: &[&str], can_disable: bool) -> ReasoningOptions {
    let values = efforts
        .iter()
        .map(|value| (*value).to_owned())
        .collect::<Vec<_>>();
    ReasoningOptions {
        supported: Some(true),
        mandatory: Some(!can_disable),
        can_disable: Some(can_disable),
        supported_efforts: Some(values.clone()),
        controls: vec![ReasoningControl::Effort { values }],
        ..Default::default()
    }
}

pub(crate) const TEXT_CAPABILITIES: &[&str] =
    &[CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION];
pub(crate) const MULTIMODAL_CAPABILITIES: &[&str] = &[
    CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION,
    CAPABILITY_IMAGE_UNDERSTANDING,
];
pub(crate) const TRANSLATION_CAPABILITY: &[&str] = &[CAPABILITY_TEXT_TRANSLATION];
pub(crate) const SPEECH_CAPABILITY: &[&str] = &[CAPABILITY_SPEECH_TO_TEXT];

pub(crate) const LLM_PURPOSES: &[&str] = &[super::API_PURPOSE_LLM];
pub(crate) const ASR_PURPOSES: &[&str] = &[super::API_PURPOSE_ASR];
pub(crate) const SHARED_PURPOSES: &[&str] = &[
    super::API_PURPOSE_ASR,
    super::API_PURPOSE_LLM,
    super::API_PURPOSE_SHARED,
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct ConnectionFieldOption {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ConnectionFieldSpec {
    pub id: &'static str,
    pub label_key: &'static str,
    pub field_type: &'static str,
    pub required: bool,
    pub default: Option<&'static str>,
    pub options: &'static [ConnectionFieldOption],
}

pub(crate) const THINKING_MODE_OPTIONS: &[ConnectionFieldOption] = &[
    ConnectionFieldOption {
        value: "default",
        label: "Endpoint default",
    },
    ConnectionFieldOption {
        value: "enabled",
        label: "Enabled",
    },
    ConnectionFieldOption {
        value: "disabled",
        label: "Disabled",
    },
];

pub(crate) const THINKING_MODE_CONNECTION_FIELDS: &[ConnectionFieldSpec] = &[ConnectionFieldSpec {
    id: "thinking_mode",
    label_key: "settings.apiManagement.connectionFields.thinking_mode",
    field_type: "select",
    required: false,
    default: Some("default"),
    options: THINKING_MODE_OPTIONS,
}];

pub(crate) fn normalize_thinking_mode(profile: &mut ApiProfile) {
    profile.thinking_mode = profile
        .thinking_mode
        .take()
        .map(|mode| mode.trim().to_ascii_lowercase())
        .filter(|mode| !mode.is_empty() && mode != "default");
}

pub(crate) fn validate_thinking_mode(profile: &ApiProfile) -> Result<(), ProfileValidationError> {
    if let Some(mode) = profile.thinking_mode.as_deref()
        && !matches!(mode, "default" | "enabled" | "disabled")
    {
        return Err(ProfileValidationError::new(
            "thinking_mode",
            format!("Unsupported thinking_mode for {}: {mode}", profile.provider),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RecognitionServiceSpec {
    pub transport: RecognitionTransport,
    pub language_mode: RecognitionLanguageSupport,
    pub partial_results: bool,
    pub models: &'static [&'static str],
    pub context_max_chars: Option<usize>,
    pub support: SupportLevel,
    pub min_silence_seconds: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct EndpointSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: ProviderCategory,
    pub in_catalog: bool,
    pub connection: ProviderConnectionDefinition,
    pub connection_fields: &'static [ConnectionFieldSpec],
    pub default_timeout_ms: u64,
    pub default_enabled_capabilities: Option<&'static [&'static str]>,
    pub services: &'static [ProviderServiceDefinition],
    pub diagnostic_models: &'static [&'static str],
    pub allow_unverified_diagnostic_models: bool,
    pub purposes: &'static [&'static str],
    pub supported_languages: &'static [&'static str],
    pub supports_custom_translation_language: bool,
    pub normalize_profile: Option<fn(&mut ApiProfile)>,
    pub validate_profile: Option<ValidateProfileHook>,
    pub ensure_asr_ready: Option<AsrReadyCheckHook>,
    pub resolve_base_url: Option<BaseUrlResolverHook>,
    pub filter_service_model: Option<fn(&ProviderServiceDefinition, &str) -> bool>,
    pub models_dev_provider: Option<fn(&ApiProfile) -> Option<&'static str>>,
    pub normalize_model_id: Option<fn(&str) -> &str>,
    pub resolve_chat_base_url: Option<BaseUrlResolverHook>,
    pub llm: &'static LlmHooks,
}

impl EndpointSpec {
    pub(crate) const fn base(
        id: &'static str,
        display_name: &'static str,
        category: ProviderCategory,
        connection: ProviderConnectionDefinition,
        services: &'static [ProviderServiceDefinition],
        purposes: &'static [&'static str],
    ) -> Self {
        Self {
            id,
            display_name,
            category,
            in_catalog: true,
            connection,
            connection_fields: &[],
            default_timeout_ms: crate::providers::DEFAULT_PROFILE_TIMEOUT_MS,
            default_enabled_capabilities: None,
            services,
            diagnostic_models: &[],
            allow_unverified_diagnostic_models: false,
            purposes,
            supported_languages: super::LLM_TRANSLATION_LANGUAGES,
            supports_custom_translation_language: true,
            normalize_profile: None,
            validate_profile: None,
            ensure_asr_ready: None,
            resolve_base_url: None,
            filter_service_model: None,
            models_dev_provider: None,
            normalize_model_id: None,
            resolve_chat_base_url: None,
            llm: &LlmHooks::DEFAULT,
        }
    }
    pub(crate) fn supports_thinking_mode(&self) -> bool {
        self.connection_fields
            .iter()
            .any(|field| field.id == "thinking_mode")
    }
}

pub(crate) fn check_max_serialized_body(
    body: &serde_json::Value,
    max_bytes: usize,
    limit_name: &str,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(body)
        .map_err(|error| format!("Could not serialize {limit_name}: {error}"))?;
    if bytes.len() > max_bytes {
        return Err(format!(
            "{limit_name} exceeds the serialized JSON body limit: {} bytes > {max_bytes} bytes. Reduce the image or prompt size; this request cannot be retried unchanged.",
            bytes.len()
        ));
    }
    Ok(())
}

pub(crate) const fn connection(
    auth_mode: ApiAuthMode,
    base_url: BaseUrlPolicy,
    environment_variables: &'static [&'static str],
    legacy_environment_variables: &'static [&'static str],
    allow_custom_headers: bool,
) -> ProviderConnectionDefinition {
    ProviderConnectionDefinition {
        auth_mode,
        base_url,
        environment_variables,
        legacy_environment_variables,
        allow_custom_headers,
    }
}

pub(crate) const fn multimodal_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    translation_support: SupportLevel,
) -> ProviderServiceDefinition {
    let mut service = text_service(id, display_name, adapter, translation_support);
    service.capabilities = MULTIMODAL_CAPABILITIES;
    service
}

pub(crate) const fn text_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    translation_support: SupportLevel,
) -> ProviderServiceDefinition {
    ProviderServiceDefinition {
        id,
        display_name,
        capabilities: TEXT_CAPABILITIES,
        adapter,
        recognition_transport: None,
        recognition_language_mode: RecognitionLanguageSupport::AutoOnly,
        recognition_languages: &[],
        partial_results: false,
        supports_streaming: true,
        supports_model_listing: true,
        supports_context: true,
        models: &[],
        context_max_chars: None,
        asr_support: None,
        translation_support: Some(translation_support),
        min_silence_seconds: 0.1,
    }
}

pub(crate) const fn translation_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
) -> ProviderServiceDefinition {
    ProviderServiceDefinition {
        id,
        display_name,
        capabilities: TRANSLATION_CAPABILITY,
        adapter,
        recognition_transport: None,
        recognition_language_mode: RecognitionLanguageSupport::AutoOnly,
        recognition_languages: &[],
        partial_results: false,
        supports_streaming: false,
        supports_model_listing: false,
        supports_context: false,
        models: &[],
        context_max_chars: None,
        asr_support: None,
        translation_support: Some(SupportLevel::Native),
        min_silence_seconds: 0.1,
    }
}

pub(crate) const fn recognition_service_definition(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    spec: RecognitionServiceSpec,
) -> ProviderServiceDefinition {
    ProviderServiceDefinition {
        id,
        display_name,
        capabilities: SPEECH_CAPABILITY,
        adapter,
        recognition_transport: Some(spec.transport),
        recognition_language_mode: spec.language_mode,
        recognition_languages: &[],
        partial_results: spec.partial_results,
        supports_streaming: matches!(spec.transport, RecognitionTransport::RealtimeStream),
        supports_model_listing: matches!(
            adapter,
            ServiceAdapter::QwenRealtime
                | ServiceAdapter::QwenLiveTranslate
                | ServiceAdapter::AlibabaTokenPlanRealtime
                | ServiceAdapter::FunAsrRealtime
                | ServiceAdapter::VrcsLanTranscription
        ),
        supports_context: spec.context_max_chars.is_some(),
        models: spec.models,
        context_max_chars: spec.context_max_chars,
        asr_support: Some(spec.support),
        translation_support: None,
        min_silence_seconds: spec.min_silence_seconds,
    }
}
