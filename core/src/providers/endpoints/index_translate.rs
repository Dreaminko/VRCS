use serde_json::{Value, json};

use super::super::model_catalog::{ModelDetails, modalities, positive_limit};
use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    EndpointSpec, LLM_PURPOSES, LlmHooks, TRANSLATION_CAPABILITY, connection,
};
use super::super::{
    BaseUrlPolicy, CAPABILITY_TEXT_TRANSLATION, INDEX_TRANSLATE_PROVIDER,
    MANAGED_INDEX_TRANSLATE_PROFILE_ID, OpenAiProtocolBehavior, ProviderCategory,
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
    supports_context: false,
    models: INDEX_TRANSLATE_MODELS,
    context_max_chars: None,
    asr_support: None,
    translation_support: Some(SupportLevel::Native),
    min_silence_seconds: 0.1,
}];

const LLM_HOOKS: LlmHooks = LlmHooks {
    user_agent: Some("Index-Translate-Client/1.0"),
    uses_native_model_catalog: true,
    parse_native_model_details: Some(parse_native_model_details),
    apply_chat_reasoning: Some(apply_chat_reasoning),
    should_filter_inline_reasoning: Some(should_filter_inline_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    in_catalog: false,
    default_timeout_ms: 15_000,
    diagnostic_models: INDEX_TRANSLATE_MODELS,
    filter_service_model: Some(filter_service_model),
    llm: &LLM_HOOKS,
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

fn parse_native_model_details(entry: &Value) -> ModelDetails {
    ModelDetails {
        input_modalities: modalities(
            entry
                .get("input_modalities")
                .or_else(|| entry.pointer("/architecture/input_modalities")),
        ),
        output_modalities: modalities(
            entry
                .get("output_modalities")
                .or_else(|| entry.pointer("/architecture/output_modalities")),
        ),
        context_tokens: positive_limit(
            entry
                .get("context_length")
                .or_else(|| entry.get("max_context_length")),
        ),
        max_output_tokens: positive_limit(
            entry
                .get("max_output_tokens")
                .or_else(|| entry.get("max_tokens")),
        ),
        ..Default::default()
    }
}

fn apply_chat_reasoning(body: &mut Value, _model: &str, _enabled: bool, _stream: bool) {
    body["chat_template_kwargs"] = json!({ "enable_thinking": false });
    body["temperature"] = json!(0.0);
}

fn should_filter_inline_reasoning(_model: &str) -> bool {
    true
}

fn filter_service_model(_service: &ProviderServiceDefinition, model: &str) -> bool {
    let normalized = model.to_ascii_lowercase();
    !normalized.starts_with("index-echo-")
        && !normalized.starts_with("index-homura-")
        && !normalized.starts_with("index-nailong-")
}

pub fn managed_index_translate_profile() -> ApiProfile {
    ApiProfile {
        id: MANAGED_INDEX_TRANSLATE_PROFILE_ID.into(),
        name: "Index-Translate".into(),
        provider: INDEX_TRANSLATE_PROVIDER.into(),
        enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
        auth_mode: ApiAuthMode::None,
        is_local: false,
        timeout_ms: ENDPOINT.default_timeout_ms,
        ..ApiProfile::default()
    }
}
