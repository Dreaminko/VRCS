use crate::config::{ApiAuthMode, ApiProfile};

use super::super::spec::{
    EndpointSpec, RecognitionServiceSpec, SHARED_PURPOSES, connection, multimodal_service,
    recognition_service_definition,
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

pub(crate) const ENDPOINT: EndpointSpec = EndpointSpec {
    diagnostic_models: GEMINI_DIAGNOSTIC_MODELS,
    models_dev_provider: Some(models_dev_provider),
    normalize_model_id: Some(normalize_model_id),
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
