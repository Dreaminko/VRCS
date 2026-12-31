use serde_json::{Value, json};

use super::super::model_catalog::{ModelDetails, ReasoningOptions};
use crate::providers::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    BudgetWireStyle, EffortWireStyle, LlmHooks, ReasoningProtocol, RecognitionServiceSpec,
    SHARED_PURPOSES, connection, effort_reasoning_options, multimodal_service,
    recognition_service_definition,
};
use super::super::{
    BaseUrlPolicy, OPENAI_PROVIDER, ProviderCategory, ProviderServiceDefinition,
    RecognitionLanguageSupport, RecognitionTransport, SERVICE_OPENAI_REALTIME,
    SERVICE_OPENAI_REALTIME_TRANSLATE, ServiceAdapter, SupportLevel,
};

const OPENAI_ASR_MODELS: &[&str] = &[
    "gpt-live-transcribe",
    "gpt-4o-mini-transcribe",
    "gpt-4o-transcribe",
];
const OPENAI_DIAGNOSTIC_MODELS: &[&str] = &["gpt-4.1-mini", "gpt-4o-mini", "gpt-5-mini"];

const OPENAI_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "openai_responses",
        "OpenAI Responses",
        ServiceAdapter::OpenAiResponses,
        SupportLevel::Native,
    ),
    recognition_service_definition(
        SERVICE_OPENAI_REALTIME,
        "OpenAI Realtime",
        ServiceAdapter::OpenAiRealtime,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::Single,
            partial_results: true,
            models: OPENAI_ASR_MODELS,
            context_max_chars: None,
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
    recognition_service_definition(
        SERVICE_OPENAI_REALTIME_TRANSLATE,
        "OpenAI Realtime Translation",
        ServiceAdapter::OpenAiRealtimeTranslate,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::AutoOnly,
            partial_results: true,
            models: &["gpt-realtime-translate"],
            context_max_chars: None,
            support: SupportLevel::Native,
            min_silence_seconds: 0.1,
        },
    ),
];

const LLM_HOOKS: LlmHooks = LlmHooks {
    max_tokens_field: "max_output_tokens",
    output_limit_pointer: "/max_output_tokens",
    reasoning: ReasoningProtocol {
        supports_explicit_control: true,
        requires_provider_api_source: false,
        supports_dynamic_budget: false,
        effort_wire: EffortWireStyle::OpenAiReasoningObject,
        budget_wire: BudgetWireStyle::None,
        allowed_catalog_efforts: None,
        strip_when_unsupported: &["reasoning"],
    },
    parse_native_model_details: Some(parse_native_model_details),
    builtin_reasoning_options: Some(builtin_reasoning_options),
    apply_catalog_reasoning: Some(apply_catalog_reasoning),
    ..LlmHooks::DEFAULT
};

pub(crate) const ENDPOINT: super::super::spec::EndpointSpec = super::super::spec::EndpointSpec {
    diagnostic_models: OPENAI_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    llm: &LLM_HOOKS,
    ..super::super::spec::EndpointSpec::base(
        OPENAI_PROVIDER,
        "OpenAI",
        ProviderCategory::CloudProvider,
        connection(
            ApiAuthMode::Bearer,
            BaseUrlPolicy::Fixed("https://api.openai.com/v1"),
            &["VRCS_OPENAI_API_KEY", "OPENAI_API_KEY"],
            &[],
            false,
        ),
        OPENAI_SERVICES,
        SHARED_PURPOSES,
    )
};

fn models_dev_provider(_: &ApiProfile) -> Option<&'static str> {
    Some("openai")
}

fn parse_native_model_details(entry: &Value) -> ModelDetails {
    let mut details = ModelDetails::default();
    if entry
        .get("shutdown_date")
        .and_then(Value::as_str)
        .is_some_and(|date| !date.is_empty())
    {
        details.status = Some("deprecated".into());
    }
    details
}

fn builtin_reasoning_options(model: &str) -> Option<ReasoningOptions> {
    let matches = |families: &[&str]| {
        families.iter().any(|family| {
            model == *family
                || model
                    .strip_prefix(*family)
                    .and_then(|suffix| suffix.strip_prefix('-'))
                    .is_some_and(|date| {
                        date.len() == 10 && jiff::civil::Date::strptime("%Y-%m-%d", date).is_ok()
                    })
        })
    };
    let efforts: &[&str] = if matches(&["gpt-5", "gpt-5-mini", "gpt-5-nano"]) {
        &["minimal", "low", "medium", "high"]
    } else if matches(&["gpt-5.1"]) {
        &["none", "low", "medium", "high"]
    } else if matches(&[
        "gpt-5.2",
        "gpt-5.4",
        "gpt-5.4-mini",
        "gpt-5.4-nano",
        "gpt-5.5",
    ]) {
        &["none", "low", "medium", "high", "xhigh"]
    } else if matches(&["gpt-5.6", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna"]) {
        &["none", "low", "medium", "high", "xhigh", "max"]
    } else if matches(&["gpt-5.2-pro", "gpt-5.4-pro", "gpt-5.5-pro"]) {
        &["medium", "high", "xhigh"]
    } else {
        return None;
    };
    Some(effort_reasoning_options(efforts, efforts.contains(&"none")))
}

fn apply_catalog_reasoning(
    body: &mut Value,
    _options: &ReasoningOptions,
    _enabled: bool,
    effort: Option<&str>,
) {
    if let Some(effort) = effort {
        body["reasoning"] = json!({"effort": effort});
    }
}

pub fn openai_translation_language(language: &str) -> Result<&str, String> {
    // The translation API accepts base languages, not these application tags.
    let wire = match language {
        "zh-Hans" | "zh-Hant" => "zh",
        "pt-BR" | "pt-PT" => "pt",
        "fil" => "tl",
        "nb" => "no",
        other => other,
    };
    const LANGUAGES: &str = "af ar az be bg bs ca cs cy da de el en es et fa fi fr gl he hi hr hu hy id is it iw ja kk kn ko lt lv mi mk mr ms ne nl no pl pt ro ru sk sl sr sv sw ta th tl tr uk ur vi zh";
    if LANGUAGES.split_whitespace().any(|code| code == wire) {
        Ok(wire)
    } else {
        Err(format!(
            "Unsupported OpenAI Realtime Translation target language: {language}"
        ))
    }
}

pub fn openai_asr_wire_language(language: &str) -> &str {
    match language {
        "yue" | "yue-Hant" | "zh-Hans" | "zh-Hant" => "zh",
        "pt-BR" | "pt-PT" => "pt",
        "fil" => "tl",
        "nb" => "no",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_reasoning_options_validates_yyyy_mm_dd_model_suffixes() {
        assert!(builtin_reasoning_options("gpt-5").is_some());
        assert!(builtin_reasoning_options("gpt-5-2025-08-07").is_some());
        assert!(builtin_reasoning_options("gpt-5.2-2024-02-29").is_some());
        assert!(builtin_reasoning_options("gpt-5.2-2025-02-29").is_none());
        assert!(builtin_reasoning_options("gpt-5-2025-13-01").is_none());
        assert!(builtin_reasoning_options("gpt-5-2025-8-07").is_none());
        assert!(builtin_reasoning_options("gpt-5-latest").is_none());
    }

    #[test]
    fn openai_asr_wire_language_normalizes_bcp47_and_dialect_tags() {
        for (input, expected) in [
            ("zh", "zh"),
            ("zh-Hans", "zh"),
            ("zh-Hant", "zh"),
            ("yue", "zh"),
            ("yue-Hant", "zh"),
            ("pt-BR", "pt"),
            ("pt-PT", "pt"),
            ("fil", "tl"),
            ("nb", "no"),
            ("en", "en"),
            ("ja", "ja"),
            ("ko", "ko"),
        ] {
            assert_eq!(openai_asr_wire_language(input), expected, "{input}");
        }
    }
}
