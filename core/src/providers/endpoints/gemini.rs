use serde_json::{Value, json};

use super::super::model_catalog::{
    ModelDetails, ReasoningControl, ReasoningOptions, positive_limit,
};
use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    BudgetWireStyle, EffortWireStyle, EndpointSpec, LlmHooks, ReasoningProtocol,
    RecognitionServiceSpec, SHARED_PURPOSES, connection, effort_reasoning_options,
    multimodal_service, recognition_service_definition,
};
use super::super::{
    BaseUrlPolicy, GEMINI_PROVIDER, ProviderCategory, ProviderServiceDefinition,
    RecognitionLanguageSupport, RecognitionTransport, SERVICE_GEMINI_LIVE_TRANSLATE,
    SERVICE_GEMINI_TRANSCRIBE, ServiceAdapter, SupportLevel,
};

const GEMINI_ASR_MODELS: &[&str] = &["gemini-3.5-transcribe-live"];
const GEMINI_DIAGNOSTIC_MODELS: &[&str] =
    &["gemini-3.7-flash", "gemini-3.6-flash", "gemini-2.5-flash"];

const GEMINI_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "gemini_generate_content",
        "Gemini Generate Content",
        ServiceAdapter::GeminiGenerateContent,
        SupportLevel::Native,
    ),
    recognition_service_definition(
        SERVICE_GEMINI_TRANSCRIBE,
        "Gemini Transcribe",
        ServiceAdapter::GeminiTranscribe,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::PreferredList,
            partial_results: true,
            models: GEMINI_ASR_MODELS,
            context_max_chars: Some(4_000),
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
    recognition_service_definition(
        SERVICE_GEMINI_LIVE_TRANSLATE,
        "Gemini Live Translate",
        ServiceAdapter::GeminiLiveTranslate,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::AutoOnly,
            partial_results: true,
            models: &["gemini-4-live-translate"],
            context_max_chars: Some(2_000),
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
];

const LLM_HOOKS: LlmHooks = LlmHooks {
    output_limit_pointer: "/generationConfig/maxOutputTokens",
    reasoning: ReasoningProtocol {
        supports_explicit_control: true,
        requires_provider_api_source: false,
        supports_dynamic_budget: true,
        effort_wire: EffortWireStyle::GeminiThinkingLevel,
        budget_wire: BudgetWireStyle::GeminiThinkingBudget,
        allowed_catalog_efforts: Some(&["minimal", "low", "medium", "high"]),
        strip_when_unsupported: &["thinkingConfig"],
    },
    parse_native_model_details: Some(parse_native_model_details),
    builtin_reasoning_options: Some(builtin_reasoning_options),
    apply_catalog_reasoning: Some(apply_catalog_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: GEMINI_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    normalize_model_id: Some(normalize_model_id),
    llm: &LLM_HOOKS,
    ..EndpointSpec::base(
        GEMINI_PROVIDER,
        "Gemini",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://generativelanguage.googleapis.com/v1beta"),
            &["VRCS_GEMINI_API_KEY", "GEMINI_API_KEY"],
            &[],
            false,
        ),
        GEMINI_SERVICES,
        SHARED_PURPOSES,
    )
};

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("google")
}

fn normalize_model_id(model: &str) -> &str {
    model.trim_prefix("models/")
}

fn parse_native_model_details(entry: &Value) -> ModelDetails {
    ModelDetails {
        context_tokens: positive_limit(entry.get("inputTokenLimit")),
        max_output_tokens: positive_limit(entry.get("outputTokenLimit")),
        ..Default::default()
    }
}

fn builtin_reasoning_options(model: &str) -> Option<ReasoningOptions> {
    let budget = match model {
        "gemini-2.5-pro" => Some((128, 32768, false)),
        "gemini-2.5-flash" => Some((1, 24576, true)),
        "gemini-2.5-flash-lite" => Some((512, 24576, true)),
        _ => None,
    };
    if let Some((min, max, can_disable)) = budget {
        return Some(ReasoningOptions {
            supported: Some(true),
            mandatory: Some(!can_disable),
            can_disable: Some(can_disable),
            supports_dynamic_budget: Some(true),
            controls: vec![ReasoningControl::BudgetTokens {
                min: Some(min),
                max: Some(max),
            }],
            ..Default::default()
        });
    }
    let efforts: &[&str] = match model {
        "gemini-3-pro-preview" => &["low", "high"],
        "gemini-3.1-pro-preview" => &["low", "medium", "high"],
        "gemini-3-flash-preview" | "gemini-3.6-flash" | "gemini-3.5-flash-lite" => {
            &["minimal", "low", "medium", "high"]
        }
        "gemini-3.8-flash" => &["low", "medium", "high"],
        _ => return None,
    };
    Some(effort_reasoning_options(efforts, false))
}

fn apply_catalog_reasoning(
    body: &mut Value,
    _options: &ReasoningOptions,
    _enabled: bool,
    effort: Option<&str>,
) {
    if let Some(effort) = effort {
        body["generationConfig"]["thinkingConfig"] = json!({"thinkingLevel": effort});
    }
}

pub(crate) fn gemini_live_translation_language(language: &str) -> Result<(), String> {
    const LANGUAGES: &str = "af ak sq am ar hy az eu be bn bg my ca zh-Hans zh-Hant hr cs da en et fil fi fr gl ka de el gu ha he hi hu is id it ja jv kn kk km ko lo lv lt lb mk ms ml mr mn ne no nb fa pl pt-BR pt-PT pa ro ru sr sd si sk sl es su sw sv ta te th tr uk ur uz vi zu";
    if LANGUAGES.split_whitespace().any(|code| code == language) {
        Ok(())
    } else {
        Err(format!(
            "Unsupported Gemini Live Translate target language: {language}"
        ))
    }
}
