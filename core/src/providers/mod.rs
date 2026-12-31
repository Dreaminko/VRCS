use serde::Serialize;

pub(crate) mod endpoints;
mod local_models;
pub mod model_catalog;
mod profile;
mod registry;
mod spec;
mod validation;

pub(crate) use local_models::{
    PLAMO_MODEL_ID, PLAMO_SUPPORTED_LANGUAGE_CODES, QWEN_ASR_PACKAGE_IDS,
    is_supported_qwen_package, plamo_canonical_language, plamo_supports_language,
};

pub use profile::{
    ApiAuthMode, ApiProfile, DEFAULT_PROFILE_TIMEOUT_MS, HttpHeaderConfig, ReasoningSetting,
};

#[cfg(test)]
pub(crate) use endpoints::alibaba::qwen_cloud::QWEN_CLOUD_REGIONS;
pub use endpoints::index_translate::managed_index_translate_profile;
pub use endpoints::local::managed_llama_profile;
pub use endpoints::mimo::MIMO_ASR_LANGUAGES;
#[cfg(test)]
pub(crate) use endpoints::mimo::MIMO_CHAT_MODELS;
pub use endpoints::openai::{openai_asr_wire_language, openai_translation_language};
#[cfg(test)]
pub(crate) use registry::ALL_ENDPOINTS;
pub(crate) use registry::endpoint;
pub use registry::{catalog, definition};
pub(crate) use spec::{
    BudgetWireStyle, EffortWireStyle, HttpErrorClassification, LlmHooks, ThinkingControl,
    check_max_serialized_body,
};
pub(crate) use validation::{
    ProfileValidationError, is_allowed_lan_ip, validate_profile, validate_profile_fields,
};

pub(crate) fn llm_hooks(provider: &str) -> &'static LlmHooks {
    endpoint(provider).map_or(&LlmHooks::DEFAULT, |spec| spec.llm)
}

pub(crate) fn llm_hooks_for_behavior(behavior: OpenAiProtocolBehavior) -> &'static LlmHooks {
    match behavior {
        OpenAiProtocolBehavior::Standard => &LlmHooks::DEFAULT,
        OpenAiProtocolBehavior::Alibaba => llm_hooks(ALIBABA_PROVIDER),
        OpenAiProtocolBehavior::DeepSeek => llm_hooks(DEEPSEEK_PROVIDER),
        OpenAiProtocolBehavior::Groq => llm_hooks(GROQ_PROVIDER),
        OpenAiProtocolBehavior::Mimo => llm_hooks(MIMO_PROVIDER),
        OpenAiProtocolBehavior::IndexTranslate => llm_hooks(INDEX_TRANSLATE_PROVIDER),
        OpenAiProtocolBehavior::LlamaCpp => llm_hooks(LOCAL_LLAMA_PROVIDER),
        OpenAiProtocolBehavior::Ollama => llm_hooks(OLLAMA_PROVIDER),
    }
}

pub(crate) fn models_dev_provider(profile: &ApiProfile) -> Option<&'static str> {
    endpoint(&profile.provider)
        .and_then(|spec| spec.models_dev_provider)
        .and_then(|resolve| resolve(profile))
}

pub(crate) fn normalize_model_id<'a>(provider: &str, model: &'a str) -> &'a str {
    let model = model.trim();
    endpoint(provider)
        .and_then(|spec| spec.normalize_model_id)
        .map_or(model, |normalize| normalize(model))
}

pub(crate) fn allow_unverified_diagnostic_models(provider: &str) -> bool {
    endpoint(provider).is_some_and(|spec| spec.allow_unverified_diagnostic_models)
}

pub const ALIBABA_PROVIDER: &str = "alibaba_cloud";
pub const QWEN_AI_PROVIDER: &str = "qwen_ai";
pub const QWEN_CLOUD_PROVIDER: &str = "qwen_cloud";
pub const ALIBABA_TOKEN_PLAN_PROVIDER: &str = "alibaba_token_plan";
pub const OPENAI_PROVIDER: &str = "openai";
pub const OPENAI_COMPATIBLE_PROVIDER: &str = "openai_compatible";
pub const GEMINI_PROVIDER: &str = "gemini";
pub const DEEPL_PROVIDER: &str = "deepl";
pub const MICROSOFT_PROVIDER: &str = "microsoft_translator";
pub const GROQ_PROVIDER: &str = "groq";
pub const OPENROUTER_PROVIDER: &str = "openrouter";
pub const DEEPSEEK_PROVIDER: &str = "deepseek";
pub const MIMO_PROVIDER: &str = "mimo";
pub const INDEX_TRANSLATE_PROVIDER: &str = "index_translate";
pub const LM_STUDIO_PROVIDER: &str = "lm_studio";
pub const OLLAMA_PROVIDER: &str = "ollama";
pub const QWEN_LOCAL_PROVIDER: &str = "qwen_local";
pub const LOCAL_LLAMA_PROVIDER: &str = "llama_local";
pub const VRCS_LAN_PROVIDER: &str = "vrcs_lan";
pub const VRCS_LAN_PLAMO_MODEL_ID: &str = "vrcs-local/plamo-3-translate-0.8b";
pub const MANAGED_LLAMA_PROFILE_ID: &str = "managed_llama_local";
pub const MANAGED_INDEX_TRANSLATE_PROFILE_ID: &str = "managed_index_translate";

pub fn is_managed_profile_id(id: &str) -> bool {
    matches!(
        id,
        MANAGED_LLAMA_PROFILE_ID | MANAGED_INDEX_TRANSLATE_PROFILE_ID
    )
}

pub const API_PURPOSE_ASR: &str = "asr";
pub const API_PURPOSE_LLM: &str = "llm";
pub const API_PURPOSE_SHARED: &str = "shared";

pub const CAPABILITY_SPEECH_TO_TEXT: &str = "speech_to_text";
pub const CAPABILITY_TEXT_GENERATION: &str = "text_generation";
pub const CAPABILITY_IMAGE_UNDERSTANDING: &str = "image_understanding";
pub const CAPABILITY_TEXT_TRANSLATION: &str = "text_translation";

pub const SERVICE_QWEN_LIVE_TRANSLATE: &str = "qwen_live_translate";
pub const SERVICE_QWEN_REALTIME: &str = "qwen_realtime";
pub const SERVICE_FUN_ASR_REALTIME: &str = "fun_asr_realtime";
pub const SERVICE_TOKEN_PLAN_REALTIME: &str = "token_plan_realtime";
pub const SERVICE_OPENAI_REALTIME: &str = "openai_realtime";
pub const SERVICE_OPENAI_REALTIME_TRANSLATE: &str = "openai_realtime_translate";
pub const SERVICE_GROQ_TRANSCRIPTION: &str = "groq_transcription";
pub const SERVICE_MIMO_TRANSCRIPTION: &str = "mimo_transcription";
pub const SERVICE_OPENROUTER_TRANSCRIPTION: &str = "openrouter_transcription";
pub const SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION: &str = "openai_compatible_transcription";
pub const SERVICE_OLLAMA_TRANSCRIPTION: &str = "ollama_transcription";
pub const SERVICE_GEMINI_TRANSCRIBE: &str = "gemini_transcribe";
pub const SERVICE_GEMINI_LIVE_TRANSLATE: &str = "gemini_live_translate";
pub const SERVICE_QWEN_LOCAL_TRANSCRIPTION: &str = "qwen_local_transcription";
pub const SERVICE_VRCS_LAN_ASR: &str = "vrcs_lan_transcription";
pub const SERVICE_VRCS_LAN_LLM: &str = "vrcs_lan_chat_completions";

pub use endpoints::alibaba::qwen_translation_language;

pub fn is_live_translation(service: &str) -> bool {
    matches!(
        service,
        SERVICE_GEMINI_LIVE_TRANSLATE
            | SERVICE_OPENAI_REALTIME_TRANSLATE
            | SERVICE_QWEN_LIVE_TRANSLATE
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognitionSegmentation {
    LocalVad,
    ServerVad,
    Continuous,
}

pub fn recognition_segmentation(backend: &str) -> RecognitionSegmentation {
    if backend == SERVICE_FUN_ASR_REALTIME {
        RecognitionSegmentation::ServerVad
    } else if is_live_translation(backend) {
        RecognitionSegmentation::Continuous
    } else {
        RecognitionSegmentation::LocalVad
    }
}

pub fn requires_local_vad(backend: &str) -> bool {
    recognition_segmentation(backend) == RecognitionSegmentation::LocalVad
}

/// Spoken language identity. Script/region variants do not require an audio
/// translation, even though they can require a separate text conversion.
pub fn same_live_translation_language(source: &str, target: &str) -> bool {
    fn base(language: &str) -> String {
        language
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    }
    let source = base(source);
    !source.is_empty() && source == base(target)
}

pub fn validate_live_translation_language(service: &str, language: &str) -> Result<(), String> {
    if service == SERVICE_OPENAI_REALTIME_TRANSLATE {
        return openai_translation_language(language).map(|_| ());
    }
    if service == SERVICE_QWEN_LIVE_TRANSLATE {
        return qwen_translation_language(language).map(|_| ());
    }
    endpoints::gemini::gemini_live_translation_language(language)
}

pub const LLM_TRANSLATION_LANGUAGES: &[&str] = &[
    "zh-Hans", "zh-Hant", "yue-Hant", "en", "ja", "ko", "es", "fr", "de", "ru", "ar", "bg", "cs",
    "da", "el", "he", "hi", "id", "it", "ms", "nb", "nl", "pl", "pt-BR", "pt-PT", "ro", "sv", "th",
    "tr", "uk", "vi", "fil", "hu", "fi",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportLevel {
    Native,
    ProtocolCompatible,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CapabilitySupportLevels {
    pub asr: Option<SupportLevel>,
    pub translation: Option<SupportLevel>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProviderCapabilities {
    pub supports_streaming: bool,
    pub supports_model_listing: bool,
    pub requires_api_key: bool,
    pub is_local: bool,
    pub supports_context: bool,
    pub supports_text_generation: bool,
    pub supports_image_understanding: bool,
    pub supports_translation: bool,
    pub supports_asr: bool,
    pub supports_custom_translation_language: bool,
    pub supported_languages: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderCategory {
    CloudProvider,
    LocalService,
    CustomProtocol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum BaseUrlPolicy {
    Fixed(&'static str),
    Regional,
    Editable(&'static str),
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProviderConnectionDefinition {
    pub auth_mode: ApiAuthMode,
    pub base_url: BaseUrlPolicy,
    pub environment_variables: &'static [&'static str],
    pub legacy_environment_variables: &'static [&'static str],
    pub allow_custom_headers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenAiProtocolBehavior {
    Standard,
    Alibaba,
    DeepSeek,
    Groq,
    Mimo,
    IndexTranslate,
    LlamaCpp,
    Ollama,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServiceAdapter {
    AlibabaChatCompletions,
    OpenAiResponses,
    OpenAiChatCompletions { behavior: OpenAiProtocolBehavior },
    ManagedLlamaChatCompletions,
    GeminiGenerateContent,
    DeepLTextTranslation,
    MicrosoftTextTranslation,
    QwenRealtime,
    QwenLiveTranslate,
    AlibabaTokenPlanRealtime,
    FunAsrRealtime,
    OpenAiRealtime,
    OpenAiRealtimeTranslate,
    GeminiTranscribe,
    GeminiLiveTranslate,
    OpenAiAudioTranscriptions,
    MimoTranscription,
    VrcsLanChatCompletions,
    VrcsLanTranscription,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognitionTransport {
    RealtimeStream,
    SegmentedUpload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognitionLanguageSupport {
    AutoOnly,
    Single,
    PreferredList,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProviderServiceDefinition {
    pub id: &'static str,
    pub display_name: &'static str,
    pub capabilities: &'static [&'static str],
    pub adapter: ServiceAdapter,
    pub recognition_transport: Option<RecognitionTransport>,
    pub recognition_language_mode: RecognitionLanguageSupport,
    pub recognition_languages: &'static [&'static str],
    pub partial_results: bool,
    pub supports_streaming: bool,
    pub supports_model_listing: bool,
    pub supports_context: bool,
    pub models: &'static [&'static str],
    pub context_max_chars: Option<usize>,
    pub asr_support: Option<SupportLevel>,
    pub translation_support: Option<SupportLevel>,
    #[serde(skip)]
    pub min_silence_seconds: f64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProviderDefinition {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: ProviderCategory,
    pub connection: ProviderConnectionDefinition,
    pub services: &'static [ProviderServiceDefinition],
    pub diagnostic_models: &'static [&'static str],
    pub purposes: &'static [&'static str],
    pub support_levels: CapabilitySupportLevels,
    pub capabilities: ProviderCapabilities,
}

pub fn find_profile<'a>(
    profiles: &'a [ApiProfile],
    id: &str,
) -> Option<std::borrow::Cow<'a, ApiProfile>> {
    if id == MANAGED_LLAMA_PROFILE_ID {
        return Some(std::borrow::Cow::Owned(managed_llama_profile()));
    }
    if id == MANAGED_INDEX_TRANSLATE_PROFILE_ID {
        return Some(std::borrow::Cow::Owned(managed_index_translate_profile()));
    }
    profiles
        .iter()
        .find(|profile| profile.id == id)
        .map(std::borrow::Cow::Borrowed)
}

#[cfg(test)]
fn service(provider: &str, service_id: &str) -> Option<&'static ProviderServiceDefinition> {
    definition(provider)?
        .services
        .iter()
        .find(|service| service.id == service_id)
}

pub fn recognition_service(
    service_id: &str,
) -> Option<(&'static str, &'static ProviderServiceDefinition)> {
    catalog().into_iter().find_map(|provider| {
        provider
            .services
            .iter()
            .find(|service| {
                service.id == service_id
                    && service.capabilities.contains(&CAPABILITY_SPEECH_TO_TEXT)
            })
            .map(|service| (provider.id, service))
    })
}

/// Validates a user-configured recognition model name.
///
/// Provider model lists are suggestions for the UI, not an allowlist. The upstream service
/// remains responsible for deciding whether a well-formed model name exists and is usable.
pub fn recognition_model_supported(_service: &ProviderServiceDefinition, model: &str) -> bool {
    let trimmed = model.trim();
    model == trimmed && !model.is_empty() && model.chars().count() <= 200
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedRecognitionLanguage {
    pub service_id: &'static str,
    pub language: String,
    pub supported: &'static [&'static str],
    pub detail: String,
}

pub fn validate_recognition_languages_detailed(
    service: &ProviderServiceDefinition,
    languages: &[String],
) -> Result<(), UnsupportedRecognitionLanguage> {
    if service.recognition_languages.is_empty() {
        return Ok(());
    }
    let Some(primary) = languages.first().map(String::as_str) else {
        return Ok(());
    };
    if service.recognition_languages.contains(&primary) {
        Ok(())
    } else {
        Err(UnsupportedRecognitionLanguage {
            service_id: service.id,
            language: primary.to_string(),
            supported: service.recognition_languages,
            detail: format!(
                "Unsupported recognition language for {}: {primary}. Use {}.",
                service.id,
                service.recognition_languages.join(", ")
            ),
        })
    }
}

pub fn validate_recognition_languages(
    service: &ProviderServiceDefinition,
    languages: &[String],
) -> Result<(), String> {
    validate_recognition_languages_detailed(service, languages).map_err(|error| error.detail)
}

fn recognition_catalog_model_supported(service: &ProviderServiceDefinition, model: &str) -> bool {
    if !recognition_model_supported(service, model) {
        return false;
    }
    match service.adapter {
        ServiceAdapter::QwenRealtime => {
            endpoints::alibaba::versioned_model(model, "qwen3-asr-flash-realtime")
        }
        ServiceAdapter::QwenLiveTranslate => {
            endpoints::alibaba::versioned_model(model, "qwen3.8-livetranslate-flash-realtime")
        }
        ServiceAdapter::AlibabaTokenPlanRealtime => service.models.contains(&model),
        ServiceAdapter::FunAsrRealtime => {
            endpoints::alibaba::versioned_model(model, "qwen-audio-3.1-asr-flash-streaming")
                || endpoints::alibaba::versioned_model(model, "qwen-audio-3.1-asr-flash-message")
                || endpoints::alibaba::versioned_model(model, "qwen-audio-3.0-asr-flash-streaming")
                || endpoints::alibaba::versioned_model(model, "fun-asr-realtime")
        }
        _ => service.models.contains(&model),
    }
}

pub fn compatible_service_models(
    service: &ProviderServiceDefinition,
    models: Vec<String>,
) -> Vec<String> {
    let custom_filter = registry::ALL_ENDPOINTS.iter().find_map(|spec| {
        spec.services
            .iter()
            .any(|candidate| candidate.id == service.id)
            .then_some(spec.filter_service_model)
            .flatten()
    });
    models
        .into_iter()
        .filter(|model| {
            if let Some(filter) = custom_filter {
                filter(service, model)
            } else if service.recognition_transport.is_some() {
                recognition_catalog_model_supported(service, model)
            } else {
                true
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedService {
    pub provider: ProviderDefinition,
    pub service: &'static ProviderServiceDefinition,
}

pub fn resolve_profile_service(
    profile: &ApiProfile,
    service_id: &str,
) -> Result<ResolvedService, String> {
    let provider = definition(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    let service = provider
        .services
        .iter()
        .find(|service| service.id == service_id)
        .ok_or_else(|| {
            format!(
                "Service {service_id} does not belong to provider {}",
                profile.provider
            )
        })?;
    if !service.capabilities.iter().any(|capability| {
        profile
            .enabled_capabilities
            .iter()
            .any(|enabled| enabled == capability)
    }) {
        return Err(format!(
            "API profile {} has not enabled service {service_id}",
            profile.id
        ));
    }
    Ok(ResolvedService { provider, service })
}

pub fn resolve_profile_capability(
    profile: &ApiProfile,
    capability: &str,
) -> Result<ResolvedService, String> {
    if !profile
        .enabled_capabilities
        .iter()
        .any(|enabled| enabled == capability)
    {
        return Err(format!(
            "API profile {} has not enabled capability {capability}",
            profile.id
        ));
    }
    let provider = definition(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    let service = provider
        .services
        .iter()
        .find(|service| service.capabilities.contains(&capability))
        .ok_or_else(|| {
            format!(
                "Provider {} does not support capability {capability}",
                profile.provider
            )
        })?;
    Ok(ResolvedService { provider, service })
}

pub fn effective_base_url(profile: &ApiProfile) -> Result<String, String> {
    let spec = endpoint(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    if let Some(resolve) = spec.resolve_base_url {
        return resolve(profile);
    }
    match spec.connection.base_url {
        BaseUrlPolicy::Fixed(value) => Ok(value.into()),
        BaseUrlPolicy::Regional => Err(format!(
            "Provider {} uses a region-specific endpoint",
            profile.provider
        )),
        BaseUrlPolicy::Editable(default) => profile
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or((!default.is_empty()).then_some(default))
            .map(str::to_owned)
            .ok_or_else(|| format!("Provider {} requires a Base URL", profile.provider)),
    }
}

pub fn provider_capability_ids(provider: &str) -> Option<Vec<&'static str>> {
    let provider = definition(provider)?;
    let mut capabilities = Vec::new();
    for service in provider.services {
        for capability in service.capabilities {
            if !capabilities.contains(capability) {
                capabilities.push(*capability);
            }
        }
    }
    Some(capabilities)
}

pub fn profile_capabilities(profile: &ApiProfile) -> Option<ProviderCapabilities> {
    let provider = definition(&profile.provider)?;
    let enabled_services = provider.services.iter().filter(|service| {
        service.capabilities.iter().any(|capability| {
            profile
                .enabled_capabilities
                .iter()
                .any(|enabled| enabled == capability)
        })
    });
    let enabled_services = enabled_services.copied().collect::<Vec<_>>();
    let mut capabilities = registry::capabilities_from_services(
        &enabled_services,
        profile.requires_api_key(),
        profile.is_local || provider.category == ProviderCategory::LocalService,
        provider.capabilities.supported_languages,
        provider.capabilities.supports_custom_translation_language,
    );
    capabilities.supports_text_generation &= profile
        .enabled_capabilities
        .iter()
        .any(|value| value == CAPABILITY_TEXT_GENERATION);
    capabilities.supports_image_understanding &= profile
        .enabled_capabilities
        .iter()
        .any(|value| value == CAPABILITY_IMAGE_UNDERSTANDING);
    capabilities.supports_translation &= profile
        .enabled_capabilities
        .iter()
        .any(|value| value == CAPABILITY_TEXT_TRANSLATION);
    capabilities.supports_asr &= profile
        .enabled_capabilities
        .iter()
        .any(|value| value == CAPABILITY_SPEECH_TO_TEXT);
    Some(capabilities)
}

pub fn profile_support_levels(profile: &ApiProfile) -> Option<CapabilitySupportLevels> {
    let provider = definition(&profile.provider)?;
    let services = provider.services.iter().filter(|service| {
        service.capabilities.iter().any(|capability| {
            profile
                .enabled_capabilities
                .iter()
                .any(|enabled| enabled == capability)
        })
    });
    let services = services.copied().collect::<Vec<_>>();
    let mut levels = registry::service_support_levels(&services);
    if !profile
        .enabled_capabilities
        .iter()
        .any(|capability| capability == CAPABILITY_SPEECH_TO_TEXT)
    {
        levels.asr = None;
    }
    if !profile
        .enabled_capabilities
        .iter()
        .any(|capability| capability == CAPABILITY_TEXT_TRANSLATION)
    {
        levels.translation = None;
    }
    Some(levels)
}

#[cfg(test)]
pub fn effective_purpose(profile: &ApiProfile) -> &'static str {
    let asr = profile
        .enabled_capabilities
        .iter()
        .any(|value| value == CAPABILITY_SPEECH_TO_TEXT);
    let text = profile.enabled_capabilities.iter().any(|value| {
        matches!(
            value.as_str(),
            CAPABILITY_TEXT_GENERATION
                | CAPABILITY_TEXT_TRANSLATION
                | CAPABILITY_IMAGE_UNDERSTANDING
        )
    });
    match (asr, text) {
        (true, true) => API_PURPOSE_SHARED,
        (true, false) => API_PURPOSE_ASR,
        _ => API_PURPOSE_LLM,
    }
}

#[cfg(test)]
pub fn supports_realtime_asr(profile: &ApiProfile) -> bool {
    profile_capabilities(profile).is_some_and(|value| value.supports_asr)
}

pub fn supports_translation(profile: &ApiProfile) -> bool {
    profile_capabilities(profile).is_some_and(|value| value.supports_translation)
}

pub fn supports_text_generation(profile: &ApiProfile) -> bool {
    profile_capabilities(profile).is_some_and(|value| value.supports_text_generation)
}

pub fn supports_llm_models(profile: &ApiProfile) -> bool {
    [
        CAPABILITY_TEXT_GENERATION,
        CAPABILITY_TEXT_TRANSLATION,
        CAPABILITY_IMAGE_UNDERSTANDING,
    ]
    .into_iter()
    .find_map(|capability| resolve_profile_capability(profile, capability).ok())
    .is_some_and(|resolved| resolved.service.supports_model_listing)
}

pub fn supports_translation_language(profile: &ApiProfile, language: &str) -> bool {
    profile_capabilities(profile).is_some_and(|capabilities| {
        capabilities.supports_translation
            && (capabilities.supports_custom_translation_language
                || capabilities.supported_languages.contains(&language))
    })
}

pub(crate) const MAX_TRANSLATION_LANGUAGE_LENGTH: usize = 35;

pub fn is_valid_translation_language(language: &str) -> bool {
    if !(2..=MAX_TRANSLATION_LANGUAGE_LENGTH).contains(&language.len()) {
        return false;
    }
    let mut subtags = language.split('-');
    let Some(primary) = subtags.next() else {
        return false;
    };
    primary.len() >= 2
        && primary.len() <= 8
        && primary.bytes().all(|value| value.is_ascii_alphabetic())
        && subtags.all(|subtag| {
            (2..=8).contains(&subtag.len())
                && subtag.bytes().all(|value| value.is_ascii_alphanumeric())
        })
}

pub fn translation_language_name(language: &str) -> Option<&'static str> {
    Some(match language {
        "zh-Hans" => "Chinese (Simplified)",
        "zh-Hant" => "Chinese (Traditional)",
        "yue-Hant" => "Cantonese (Traditional)",
        "en" => "English",
        "ja" => "Japanese",
        "ko" => "Korean",
        "es" => "Spanish",
        "fr" => "French",
        "de" => "German",
        "ru" => "Russian",
        "ar" => "Arabic",
        "bg" => "Bulgarian",
        "cs" => "Czech",
        "da" => "Danish",
        "el" => "Greek",
        "he" => "Hebrew",
        "hi" => "Hindi",
        "id" => "Indonesian",
        "it" => "Italian",
        "ms" => "Malay",
        "nb" => "Norwegian Bokmål",
        "nl" => "Dutch",
        "pl" => "Polish",
        "pt-BR" => "Portuguese (Brazil)",
        "pt-PT" => "Portuguese (Portugal)",
        "ro" => "Romanian",
        "sv" => "Swedish",
        "th" => "Thai",
        "tr" => "Turkish",
        "uk" => "Ukrainian",
        "vi" => "Vietnamese",
        "fil" => "Filipino",
        "hu" => "Hungarian",
        "fi" => "Finnish",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::spec::{MULTIMODAL_CAPABILITIES, SHARED_PURPOSES, TEXT_CAPABILITIES};
    use super::*;

    #[test]
    fn diagnostic_metadata_preserves_recommended_model_order() {
        let recommendations: &[(&str, &[&str])] = &[
            (
                OPENAI_PROVIDER,
                &["gpt-4.1-mini", "gpt-4o-mini", "gpt-5-mini"],
            ),
            (
                GROQ_PROVIDER,
                &["openai/gpt-oss-20b", "openai/gpt-oss-120b"],
            ),
            (DEEPSEEK_PROVIDER, &["deepseek-v4-flash", "deepseek-v4-pro"]),
            (MIMO_PROVIDER, &["mimo-v2.6-flash", "mimo-v2.6-pro"]),
            (
                INDEX_TRANSLATE_PROVIDER,
                &[
                    "Index-Translate-35B-A3B",
                    "Index-Translate-9B",
                    "Index-Translate-2B",
                ],
            ),
            (
                GEMINI_PROVIDER,
                &["gemini-3.7-flash", "gemini-3.6-flash", "gemini-2.5-flash"],
            ),
            (
                OPENROUTER_PROVIDER,
                &[
                    "openai/gpt-4o-mini",
                    "google/gemini-2.5-flash",
                    "openai/gpt-5-mini",
                ],
            ),
        ];
        for &(provider, expected) in recommendations {
            assert_eq!(definition(provider).unwrap().diagnostic_models, expected);
        }
        for provider in [
            ALIBABA_PROVIDER,
            ALIBABA_TOKEN_PLAN_PROVIDER,
            QWEN_AI_PROVIDER,
            QWEN_CLOUD_PROVIDER,
        ] {
            assert_eq!(
                definition(provider).unwrap().diagnostic_models,
                &["qwen3.6-flash", "qwen3.7-plus", "qwen3.7-max"]
            );
        }
        for provider in [
            DEEPL_PROVIDER,
            MICROSOFT_PROVIDER,
            OPENAI_COMPATIBLE_PROVIDER,
            LM_STUDIO_PROVIDER,
            OLLAMA_PROVIDER,
            QWEN_LOCAL_PROVIDER,
        ] {
            assert!(definition(provider).unwrap().diagnostic_models.is_empty());
        }
    }

    #[test]
    fn mimo_exposes_native_chat_vision_and_segmented_asr() {
        let profile = profile(
            "mimo",
            &[
                CAPABILITY_TEXT_GENERATION,
                CAPABILITY_TEXT_TRANSLATION,
                CAPABILITY_IMAGE_UNDERSTANDING,
                CAPABILITY_SPEECH_TO_TEXT,
            ],
        );
        validation::validate_profile(&profile).unwrap();
        assert_eq!(
            effective_base_url(&profile).unwrap(),
            "https://api.xiaomimimo.com/v1"
        );
        let provider = definition("mimo").unwrap();
        assert!(catalog().iter().any(|item| item.id == "mimo"));
        assert_eq!(provider.category, ProviderCategory::CloudProvider);
        assert_eq!(
            provider.connection.environment_variables,
            &["VRCS_MIMO_API_KEY", "MIMO_API_KEY"]
        );
        let chat = resolve_profile_capability(&profile, CAPABILITY_IMAGE_UNDERSTANDING).unwrap();
        assert_eq!(chat.service.id, "mimo_chat_completions");
        assert_eq!(
            compatible_service_models(
                chat.service,
                [
                    "mimo-v2.6-flash",
                    "mimo-v2.6-pro-ultraspeed",
                    "mimo-future",
                    "mimo-v2.5-asr",
                    "mimo-v2.5-tts",
                    "mimo-v2.5",
                    "mimo-v2.5-pro"
                ]
                .map(str::to_owned)
                .to_vec()
            ),
            ["mimo-v2.6-flash", "mimo-v2.6-pro-ultraspeed", "mimo-future"]
        );
        let asr = resolve_profile_service(&profile, "mimo_transcription").unwrap();
        assert_eq!(
            asr.service.recognition_transport,
            Some(RecognitionTransport::SegmentedUpload)
        );
        assert_eq!(asr.service.models, &["mimo-v2.5-asr"]);
        assert_eq!(asr.service.recognition_languages, &["zh", "en"]);
        assert!(!asr.service.partial_results);
        assert!(!asr.service.supports_context);
        assert_eq!(
            compatible_service_models(
                asr.service,
                vec![
                    "mimo-v2.6-flash".into(),
                    "mimo-v2.5-asr".into(),
                    "mimo-v2.5-tts".into()
                ]
            ),
            vec!["mimo-v2.5-asr"]
        );
    }

    #[test]
    fn openrouter_transcription_exposes_segmented_asr_and_dynamic_models() {
        let speech_profile = profile(OPENROUTER_PROVIDER, &[CAPABILITY_SPEECH_TO_TEXT]);
        validation::validate_profile(&speech_profile).unwrap();
        let resolved =
            resolve_profile_service(&speech_profile, "openrouter_transcription").unwrap();
        assert_eq!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiAudioTranscriptions
        );
        assert_eq!(
            resolved.service.recognition_transport,
            Some(RecognitionTransport::SegmentedUpload)
        );
        assert!(resolved.service.supports_model_listing);
        assert!(!resolved.service.partial_results);
        assert!(!resolved.service.supports_context);
        assert_eq!(resolved.provider.purposes, SHARED_PURPOSES);
        assert!(recognition_model_supported(
            resolved.service,
            "new-provider/new-asr"
        ));
        assert!(
            resolve_profile_service(
                &profile(OPENROUTER_PROVIDER, TEXT_CAPABILITIES),
                "openrouter_transcription"
            )
            .is_err()
        );
    }

    #[test]
    fn openai_compatible_transcription_exposes_segmented_asr_and_dynamic_models() {
        let speech_profile = profile(OPENAI_COMPATIBLE_PROVIDER, &[CAPABILITY_SPEECH_TO_TEXT]);
        let resolved =
            resolve_profile_service(&speech_profile, SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION)
                .unwrap();
        assert_eq!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiAudioTranscriptions
        );
        assert_eq!(
            resolved.service.recognition_transport,
            Some(RecognitionTransport::SegmentedUpload)
        );
        assert!(resolved.service.supports_model_listing);
        assert!(!resolved.service.partial_results);
        assert_eq!(resolved.service.context_max_chars, Some(400));
        assert_eq!(
            resolved.service.asr_support,
            Some(SupportLevel::ProtocolCompatible)
        );
        assert_eq!(resolved.provider.purposes, SHARED_PURPOSES);
        assert_eq!(
            compatible_service_models(
                resolved.service,
                vec!["whisper-1".into(), "custom/faster-whisper-large-v3".into()],
            ),
            vec!["whisper-1", "custom/faster-whisper-large-v3"]
        );
        assert!(
            resolve_profile_service(
                &profile(OPENAI_COMPATIBLE_PROVIDER, TEXT_CAPABILITIES),
                SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION,
            )
            .is_err()
        );
    }

    fn profile(provider: &str, capabilities: &[&str]) -> ApiProfile {
        ApiProfile {
            id: "profile".into(),
            name: "Profile".into(),
            provider: provider.into(),
            enabled_capabilities: capabilities.iter().map(|value| (*value).into()).collect(),
            ..ApiProfile::default()
        }
    }

    #[test]
    fn qwen_cloud_profiles_route_all_regions_without_model_studio_metadata() {
        for (region, host) in [
            ("ap-southeast-1", "ap-southeast-1.maas.qwencloudapi.com"),
            ("cn-beijing", "cn-beijing.maas.qwencloudapi.com"),
            ("eu-central-1", "eu-central-1.maas.qwencloudapi.com"),
            ("cn-hongkong", "cn-hongkong.maas.qwencloudapi.com"),
            ("ap-northeast-1", "ap-northeast-1.maas.qwencloudapi.com"),
            ("us-east-1", "us-east-1.maas.qwencloudapi.com"),
        ] {
            let mut profile = profile("qwen_cloud", MULTIMODAL_CAPABILITIES);
            profile
                .enabled_capabilities
                .push(CAPABILITY_SPEECH_TO_TEXT.into());
            profile.region = Some(region.into());
            validation::validate_profile(&profile).unwrap();
            assert_eq!(
                effective_base_url(&profile).unwrap(),
                format!("https://{host}/compatible-mode/v1")
            );
            assert_eq!(
                resolve_profile_capability(&profile, CAPABILITY_IMAGE_UNDERSTANDING)
                    .unwrap()
                    .service
                    .adapter,
                ServiceAdapter::AlibabaChatCompletions
            );
            for service in [
                SERVICE_QWEN_REALTIME,
                SERVICE_QWEN_LIVE_TRANSLATE,
                SERVICE_FUN_ASR_REALTIME,
            ] {
                assert!(resolve_profile_service(&profile, service).is_ok());
            }
            assert!(resolve_profile_service(&profile, SERVICE_TOKEN_PLAN_REALTIME).is_err());
        }
        let provider = definition("qwen_cloud").unwrap();
        assert_eq!(
            provider.connection.environment_variables,
            &["VRCS_QWEN_CLOUD_API_KEY"]
        );
        assert!(provider.connection.legacy_environment_variables.is_empty());
    }

    #[test]
    fn qwen_cloud_rejects_missing_regions_and_connection_overrides() {
        let mut profile = profile("qwen_cloud", TEXT_CAPABILITIES);
        for region in [None, Some("singapore"), Some("unknown")] {
            profile.region = region.map(str::to_owned);
            assert!(validation::validate_profile(&profile).is_err());
            assert!(effective_base_url(&profile).is_err());
        }
        profile.region = Some("cn-hongkong".into());
        profile.workspace_id = Some("workspace".into());
        assert!(validation::validate_profile(&profile).is_err());
        profile.workspace_id = None;
        profile.base_url = Some("https://example.com/v1".into());
        assert!(validation::validate_profile(&profile).is_err());
    }

    #[test]
    fn qwen_ai_profile_has_native_live_translation_and_no_regional_fields() {
        let profile = profile(QWEN_AI_PROVIDER, &[CAPABILITY_SPEECH_TO_TEXT]);
        validation::validate_profile(&profile).unwrap();
        let resolved = resolve_profile_service(&profile, SERVICE_QWEN_LIVE_TRANSLATE).unwrap();
        assert_eq!(resolved.service.adapter, ServiceAdapter::QwenLiveTranslate);
        assert_eq!(resolved.provider.id, QWEN_AI_PROVIDER);
        assert_eq!(
            effective_base_url(&profile).unwrap(),
            "https://maas.qianwenaiapi.com/compatible-mode/v1"
        );
        assert!(resolve_profile_service(&profile, SERVICE_TOKEN_PLAN_REALTIME).is_err());
    }

    #[test]
    fn qwen_ai_image_profiles_resolve_without_changing_existing_services() {
        let profile = profile(QWEN_AI_PROVIDER, &[CAPABILITY_IMAGE_UNDERSTANDING]);
        validation::validate_profile(&profile).unwrap();
        let resolved =
            resolve_profile_capability(&profile, CAPABILITY_IMAGE_UNDERSTANDING).unwrap();
        assert_eq!(
            resolved.service.adapter,
            ServiceAdapter::AlibabaChatCompletions
        );
        assert_eq!(resolved.service.id, "qwen_ai_chat_completions");
        assert!(resolved.provider.capabilities.supports_image_understanding);
        assert!(service(QWEN_AI_PROVIDER, SERVICE_QWEN_REALTIME).is_some());
        assert!(service(QWEN_AI_PROVIDER, SERVICE_QWEN_LIVE_TRANSLATE).is_some());
        assert!(service(QWEN_AI_PROVIDER, SERVICE_FUN_ASR_REALTIME).is_some());
    }

    #[test]
    fn catalog_separates_brands_protocols_and_services() {
        let groq = definition(GROQ_PROVIDER).unwrap();
        assert_eq!(groq.category, ProviderCategory::CloudProvider);
        let transcription = service(GROQ_PROVIDER, SERVICE_GROQ_TRANSCRIPTION).unwrap();
        assert_eq!(
            transcription.recognition_transport,
            Some(RecognitionTransport::SegmentedUpload)
        );
        assert!(!transcription.partial_results);
        assert_eq!(
            transcription.models,
            ["whisper-large-v3-turbo", "whisper-large-v3"]
        );

        let custom = definition(OPENAI_COMPATIBLE_PROVIDER).unwrap();
        assert_eq!(custom.category, ProviderCategory::CustomProtocol);
    }

    #[test]
    fn local_qwen_asr_is_a_separate_loopback_transcription_service() {
        let provider = definition(QWEN_LOCAL_PROVIDER).unwrap();
        assert_eq!(provider.category, ProviderCategory::LocalService);
        assert_eq!(provider.purposes, &[API_PURPOSE_ASR]);
        assert_eq!(provider.connection.auth_mode, ApiAuthMode::None);
        assert!(provider.capabilities.supports_asr);
        assert!(!provider.capabilities.supports_text_generation);
        assert!(!provider.capabilities.supports_translation);
        let service = service(QWEN_LOCAL_PROVIDER, SERVICE_QWEN_LOCAL_TRANSCRIPTION).unwrap();
        assert!(matches!(
            service.adapter,
            ServiceAdapter::OpenAiAudioTranscriptions
        ));
        assert_eq!(
            service.recognition_transport,
            Some(RecognitionTransport::SegmentedUpload)
        );
        assert!(!service.partial_results);
        assert!(!service.supports_context);
        assert!(catalog().iter().any(|item| item.id == QWEN_LOCAL_PROVIDER));
    }

    #[test]
    fn gemini_catalog_exposes_transcription_under_the_existing_provider() {
        let gemini = definition(GEMINI_PROVIDER).unwrap();
        assert_eq!(gemini.display_name, "Gemini");
        assert_eq!(gemini.services.len(), 3);
        assert_eq!(gemini.purposes, SHARED_PURPOSES);

        let transcription = service(GEMINI_PROVIDER, SERVICE_GEMINI_TRANSCRIBE).unwrap();
        assert_eq!(transcription.display_name, "Gemini Transcribe");
        assert_eq!(
            transcription.recognition_transport,
            Some(RecognitionTransport::RealtimeStream)
        );
        assert_eq!(transcription.models, ["gemini-3.5-transcribe-live"]);
        assert!(transcription.partial_results);
    }

    #[test]
    fn enabled_capabilities_limit_derived_compatibility_fields() {
        let capabilities =
            profile_capabilities(&profile(ALIBABA_PROVIDER, &[CAPABILITY_SPEECH_TO_TEXT])).unwrap();
        assert!(capabilities.supports_asr);
        assert!(!capabilities.supports_translation);
        assert!(!capabilities.supports_text_generation);
        assert!(capabilities.supports_model_listing);
    }

    #[test]
    fn alibaba_recognition_catalog_accepts_supported_realtime_families() {
        let qwen = service(ALIBABA_PROVIDER, SERVICE_QWEN_REALTIME).unwrap();
        let fun_asr = service(ALIBABA_PROVIDER, SERVICE_FUN_ASR_REALTIME).unwrap();

        assert!(qwen.supports_model_listing);
        assert!(recognition_catalog_model_supported(
            qwen,
            "qwen3-asr-flash-realtime-2026-02-10"
        ));
        assert!(recognition_catalog_model_supported(
            fun_asr,
            "fun-asr-realtime-2025-11-07"
        ));
        assert!(recognition_catalog_model_supported(
            fun_asr,
            "qwen-audio-3.0-asr-flash-streaming"
        ));
        assert!(!recognition_catalog_model_supported(
            qwen,
            "qwen3-asr-flash"
        ));
        assert!(!recognition_catalog_model_supported(
            qwen,
            "qwen-audio-3.0-asr-flash-streaming"
        ));

        assert_eq!(
            compatible_service_models(
                qwen,
                vec![
                    "qwen3-asr-flash".into(),
                    "qwen3-asr-flash-realtime-2026-02-10".into(),
                ],
            ),
            ["qwen3-asr-flash-realtime-2026-02-10"]
        );
        assert_eq!(
            compatible_service_models(
                fun_asr,
                vec![
                    "qwen-audio-3.1-asr-flash-streaming".into(),
                    "qwen-audio-3.1-asr-flash-message-2026-10-01".into(),
                    "qwen-audio-3.0-asr-flash-streaming".into(),
                    "qwen3-asr-flash".into(),
                ],
            ),
            [
                "qwen-audio-3.1-asr-flash-streaming",
                "qwen-audio-3.1-asr-flash-message-2026-10-01",
                "qwen-audio-3.0-asr-flash-streaming",
            ]
        );
    }

    #[test]
    fn recognition_model_validation_accepts_custom_names() {
        let openai = service(OPENAI_PROVIDER, SERVICE_OPENAI_REALTIME).unwrap();

        assert!(recognition_model_supported(openai, "custom-transcribe-v1"));
        assert!(!recognition_model_supported(openai, ""));
        assert!(!recognition_model_supported(
            openai,
            " custom-transcribe-v1"
        ));
        assert!(!recognition_model_supported(openai, &"m".repeat(201)));
    }

    #[test]
    fn token_plan_catalog_exposes_text_and_realtime_asr_services() {
        let provider = definition("alibaba_token_plan").unwrap();
        assert_eq!(provider.category, ProviderCategory::CloudProvider);
        assert_eq!(provider.connection.base_url, BaseUrlPolicy::Regional);
        let endpoint = registry::endpoint("alibaba_token_plan").unwrap();
        assert_eq!(endpoint.connection_fields.len(), 1);
        assert_eq!(endpoint.connection_fields[0].id, "region");
        assert_eq!(endpoint.connection_fields[0].default, Some("china_beijing"));

        let default_profile = profile(ALIBABA_TOKEN_PLAN_PROVIDER, &[CAPABILITY_TEXT_GENERATION]);
        assert_eq!(
            effective_base_url(&default_profile).unwrap(),
            "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1"
        );
        let mut sg_profile = default_profile.clone();
        sg_profile.region = Some("singapore".into());
        assert_eq!(
            effective_base_url(&sg_profile).unwrap(),
            "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1"
        );
        let mut invalid_profile = default_profile.clone();
        invalid_profile.region = Some("germany_frankfurt".into());
        assert!(effective_base_url(&invalid_profile).is_err());

        assert_eq!(provider.services.len(), 2);
        assert!(provider.capabilities.supports_image_understanding);
        assert!(
            provider.services[0]
                .capabilities
                .contains(&CAPABILITY_TEXT_GENERATION)
        );
        assert!(
            provider.services[0]
                .capabilities
                .contains(&CAPABILITY_IMAGE_UNDERSTANDING)
        );
        let image_profile = profile(
            ALIBABA_TOKEN_PLAN_PROVIDER,
            &[CAPABILITY_IMAGE_UNDERSTANDING],
        );
        let resolved_image =
            resolve_profile_capability(&image_profile, CAPABILITY_IMAGE_UNDERSTANDING).unwrap();
        assert_eq!(
            resolved_image.service.id,
            "alibaba_token_plan_chat_completions"
        );
        let realtime = provider
            .services
            .iter()
            .find(|service| service.id == SERVICE_TOKEN_PLAN_REALTIME)
            .unwrap();
        assert_eq!(
            realtime.recognition_transport,
            Some(RecognitionTransport::RealtimeStream)
        );
        assert_eq!(realtime.models, ["qwen-audio-3.0-realtime-plus"]);
        assert_eq!(
            compatible_service_models(
                realtime,
                vec![
                    "qwen-audio-3.0-asr-flash".into(),
                    "qwen-audio-3.0-realtime-plus".into(),
                ],
            ),
            ["qwen-audio-3.0-realtime-plus"]
        );
    }

    #[test]
    fn alibaba_model_studio_frankfurt_requires_workspace_and_resolves_eu_endpoints() {
        let mut eu_profile = profile(
            ALIBABA_PROVIDER,
            &[CAPABILITY_TEXT_GENERATION, CAPABILITY_SPEECH_TO_TEXT],
        );
        eu_profile.region = Some("germany_frankfurt".into());
        assert!(validation::validate_profile(&eu_profile).is_err());
        assert!(endpoints::alibaba::resolve_http_base_url(&eu_profile).is_err());
        assert!(endpoints::alibaba::resolve_ws_host(&eu_profile).is_err());

        eu_profile.workspace_id = Some("ws-eu".into());
        validation::validate_profile(&eu_profile).unwrap();
        assert_eq!(
            endpoints::alibaba::resolve_http_base_url(&eu_profile).unwrap(),
            "https://ws-eu.eu-central-1.maas.aliyuncs.com/compatible-mode/v1"
        );
        assert_eq!(
            endpoints::alibaba::resolve_ws_host(&eu_profile).unwrap(),
            "ws-eu.eu-central-1.maas.aliyuncs.com"
        );
        assert_eq!(models_dev_provider(&eu_profile), Some("alibaba"));
    }

    #[test]
    fn translation_language_capabilities_are_provider_specific() {
        let llm = profile(
            OPENAI_PROVIDER,
            &[CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION],
        );
        let deepl = profile(DEEPL_PROVIDER, &[CAPABILITY_TEXT_TRANSLATION]);

        assert!(supports_text_generation(&llm));
        assert!(!supports_text_generation(&deepl));
        assert!(supports_translation_language(&llm, "tlh-Latn"));
        assert!(supports_translation_language(&deepl, "pt-BR"));
        assert!(!supports_translation_language(&deepl, "hi"));
        assert!(is_valid_translation_language("yue-Hant"));
        assert!(!is_valid_translation_language("en-u-ca-gregory"));
        assert!(!is_valid_translation_language("not a language"));
    }

    #[test]
    fn index_translate_exposes_keyless_cloud_translation_and_filters_non_chat_models() {
        let mut profile = profile(INDEX_TRANSLATE_PROVIDER, &[CAPABILITY_TEXT_TRANSLATION]);
        profile.auth_mode = ApiAuthMode::None;
        validation::validate_profile(&profile).unwrap();
        assert_eq!(
            effective_base_url(&profile).unwrap(),
            "https://index-translate.bilibili.com/v1"
        );
        let provider = definition(INDEX_TRANSLATE_PROVIDER).unwrap();
        assert_eq!(provider.category, ProviderCategory::CloudProvider);
        assert_eq!(provider.connection.auth_mode, ApiAuthMode::None);
        assert!(provider.connection.environment_variables.is_empty());
        assert!(provider.capabilities.supports_translation);
        assert!(!provider.capabilities.requires_api_key);
        assert!(!provider.capabilities.is_local);
        assert!(!provider.capabilities.supports_text_generation);
        assert!(!provider.capabilities.supports_image_understanding);
        assert!(!provider.capabilities.supports_asr);
        assert!(provider.capabilities.supports_streaming);
        assert!(provider.capabilities.supports_model_listing);
        assert!(!provider.capabilities.supports_context);

        let resolved = resolve_profile_capability(&profile, CAPABILITY_TEXT_TRANSLATION).unwrap();
        assert_eq!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiChatCompletions {
                behavior: OpenAiProtocolBehavior::IndexTranslate
            }
        );
        assert_eq!(
            compatible_service_models(
                resolved.service,
                [
                    "Index-Translate-35B-A3B",
                    "Index-Translate-9B",
                    "Index-Translate-2B",
                    "Index-Nailong-9B",
                    "Index-Nailong-2B",
                    "Index-Homura-9B",
                    "Index-Echo-S2TT-2B",
                    "Index-Echo-S2ST-9B",
                ]
                .map(str::to_owned)
                .to_vec()
            ),
            [
                "Index-Translate-35B-A3B",
                "Index-Translate-9B",
                "Index-Translate-2B",
            ]
        );

        let mut bearer = profile.clone();
        bearer.auth_mode = ApiAuthMode::Bearer;
        assert!(validation::validate_profile(&bearer).is_err());

        let mut override_url = profile;
        override_url.base_url = Some("https://example.com/v1".into());
        assert!(validation::validate_profile(&override_url).is_err());

        assert!(
            !catalog()
                .iter()
                .any(|entry| entry.id == INDEX_TRANSLATE_PROVIDER)
        );
        let built_in = find_profile(&[], MANAGED_INDEX_TRANSLATE_PROFILE_ID).unwrap();
        assert_eq!(built_in.id, MANAGED_INDEX_TRANSLATE_PROFILE_ID);
        assert_eq!(built_in.provider, INDEX_TRANSLATE_PROVIDER);
        assert_eq!(built_in.enabled_capabilities, [CAPABILITY_TEXT_TRANSLATION]);
        assert_eq!(built_in.auth_mode, ApiAuthMode::None);
        assert!(!built_in.is_local);
        assert_eq!(built_in.timeout_ms, 15_000);
    }

    #[test]
    fn ollama_exposes_shared_llm_vision_and_segmented_asr() {
        let provider = definition(OLLAMA_PROVIDER).unwrap();
        assert_eq!(provider.category, ProviderCategory::LocalService);
        assert_eq!(provider.purposes, SHARED_PURPOSES);
        assert_eq!(provider.connection.auth_mode, ApiAuthMode::None);
        assert!(provider.capabilities.is_local);
        assert!(!provider.capabilities.requires_api_key);
        assert!(provider.capabilities.supports_asr);
        assert!(provider.capabilities.supports_text_generation);
        assert!(provider.capabilities.supports_translation);
        assert!(provider.capabilities.supports_image_understanding);
        assert!(provider.capabilities.supports_model_listing);
        assert_eq!(
            endpoint(OLLAMA_PROVIDER).unwrap().default_timeout_ms,
            30_000
        );
        assert!(endpoint(OLLAMA_PROVIDER).unwrap().supports_thinking_mode());

        let mut shared = profile(
            OLLAMA_PROVIDER,
            &[
                CAPABILITY_TEXT_GENERATION,
                CAPABILITY_TEXT_TRANSLATION,
                CAPABILITY_IMAGE_UNDERSTANDING,
                CAPABILITY_SPEECH_TO_TEXT,
            ],
        );
        shared.auth_mode = ApiAuthMode::None;
        shared.is_local = true;
        validation::validate_profile(&shared).unwrap();
        assert_eq!(
            effective_base_url(&shared).unwrap(),
            "http://127.0.0.1:11434/v1"
        );

        let chat = resolve_profile_capability(&shared, CAPABILITY_TEXT_GENERATION).unwrap();
        assert_eq!(
            chat.service.adapter,
            ServiceAdapter::OpenAiChatCompletions {
                behavior: OpenAiProtocolBehavior::Ollama
            }
        );

        let asr = resolve_profile_service(&shared, SERVICE_OLLAMA_TRANSCRIPTION).unwrap();
        assert_eq!(
            asr.service.adapter,
            ServiceAdapter::OpenAiAudioTranscriptions
        );
        assert_eq!(
            asr.service.recognition_transport,
            Some(RecognitionTransport::SegmentedUpload)
        );
        assert_eq!(
            asr.service.recognition_language_mode,
            RecognitionLanguageSupport::Single
        );
        assert!(asr.service.supports_model_listing);
        assert_eq!(asr.service.context_max_chars, Some(400));
        assert!(asr.service.models.is_empty());

        // Any valid installed Ollama model name is accepted for ASR model listing.
        assert_eq!(
            compatible_service_models(
                asr.service,
                vec![
                    "whisper:latest".into(),
                    "qwen3-asr:0.6b".into(),
                    "custom/audio-model:q8_0".into(),
                    " ".into(),
                ]
            ),
            vec![
                "whisper:latest",
                "qwen3-asr:0.6b",
                "custom/audio-model:q8_0"
            ]
        );

        // Root Ollama URLs normalize to /v1 while preserving explicit subpaths.
        for (input, expected) in [
            ("http://127.0.0.1:11434", "http://127.0.0.1:11434/v1"),
            ("http://127.0.0.1:11434/", "http://127.0.0.1:11434/v1"),
            ("http://127.0.0.1:11434/v1", "http://127.0.0.1:11434/v1"),
            (
                "https://ollama.example.com/ollama/v1",
                "https://ollama.example.com/ollama/v1",
            ),
        ] {
            let mut p = shared.clone();
            p.base_url = Some(input.into());
            assert_eq!(effective_base_url(&p).unwrap(), expected, "{input}");
        }
    }
}
