use crate::config::ApiAuthMode;

use super::super::spec::{EndpointSpec, LLM_PURPOSES, TRANSLATION_CAPABILITY, connection};
use super::super::{
    BaseUrlPolicy, INDEX_TRANSLATE_PROVIDER, OpenAiProtocolBehavior, ProviderCategory,
    ProviderServiceDefinition, RecognitionLanguageSupport, ServiceAdapter, SupportLevel,
};

const INDEX_TRANSLATE_MODELS: &[&str] = &[
    "Index-Translate-35B-A3B",
    "Index-Translate-9B",
    "Index-Translate-2B",
];

const INDEX_TRANSLATE_SERVICES: &[ProviderServiceDefinition] = &[ProviderServiceDefinition {
    id: "index_translate_chat_completions",
    display_name: "Index-Translate Chat Completions",
    capabilities: TRANSLATION_CAPABILITY,
    adapter: ServiceAdapter::OpenAiChatCompletions {
        behavior: OpenAiProtocolBehavior::IndexTranslate,
    },
    recognition_transport: None,
    recognition_language_mode: RecognitionLanguageSupport::AutoOnly,
    recognition_languages: &[],
    partial_results: false,
    supports_streaming: true,
    supports_model_listing: true,
    supports_context: true,
    models: INDEX_TRANSLATE_MODELS,
    context_max_chars: None,
    asr_support: None,
    translation_support: Some(SupportLevel::Native),
    min_silence_seconds: 0.1,
}];

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    default_timeout_ms: 15_000,
    diagnostic_models: INDEX_TRANSLATE_MODELS,
    filter_service_model: Some(filter_service_model),
    ..EndpointSpec::base(
        INDEX_TRANSLATE_PROVIDER,
        "Index-Translate",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::None,
            BaseUrlPolicy::Fixed("https://index-translate.bilibili.com/v1"),
            &[],
            &[],
            false,
        ),
        INDEX_TRANSLATE_SERVICES,
        LLM_PURPOSES,
    )
};

fn filter_service_model(_service: &ProviderServiceDefinition, model: &str) -> bool {
    let normalized = model.to_ascii_lowercase();
    !normalized.starts_with("index-echo-") && !normalized.starts_with("index-homura-")
}
