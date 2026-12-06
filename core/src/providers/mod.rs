use serde::Serialize;

use crate::config::{ApiAuthMode, ApiProfile};

mod validation;

pub(crate) use validation::{ProfileValidationError, validate_profile, validate_profile_fields};

pub const ALIBABA_PROVIDER: &str = "alibaba_cloud";
pub const QWEN_AI_PROVIDER: &str = "qwen_ai";
pub const QWEN_CLOUD_PROVIDER: &str = "qwen_cloud";

// Region IDs are QwenCloud API values, independent of Model Studio's settings.
pub(crate) const QWEN_CLOUD_REGIONS: &[(&str, &str, &str)] = &[
    (
        "ap-southeast-1",
        "Singapore",
        "ap-southeast-1.maas.qwencloudapi.com",
    ),
    (
        "cn-beijing",
        "China (Beijing)",
        "cn-beijing.maas.qwencloudapi.com",
    ),
    (
        "eu-central-1",
        "Germany (Frankfurt)",
        "eu-central-1.maas.qwencloudapi.com",
    ),
    (
        "cn-hongkong",
        "China (Hong Kong)",
        "cn-hongkong.maas.qwencloudapi.com",
    ),
    (
        "ap-northeast-1",
        "Japan (Tokyo)",
        "ap-northeast-1.maas.qwencloudapi.com",
    ),
    (
        "us-east-1",
        "US (Virginia)",
        "us-east-1.maas.qwencloudapi.com",
    ),
];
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
pub const LM_STUDIO_PROVIDER: &str = "lm_studio";
pub const OLLAMA_PROVIDER: &str = "ollama";
pub const QWEN_LOCAL_PROVIDER: &str = "qwen_local";
pub const LOCAL_LLAMA_PROVIDER: &str = "llama_local";
pub const MANAGED_LLAMA_PROFILE_ID: &str = "managed_llama_local";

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
pub const SERVICE_GEMINI_TRANSCRIBE: &str = "gemini_transcribe";
pub const SERVICE_GEMINI_LIVE_TRANSLATE: &str = "gemini_live_translate";
pub const SERVICE_QWEN_LOCAL_TRANSCRIPTION: &str = "qwen_local_transcription";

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
    const LANGUAGES: &str = "af ak sq am ar hy az eu be bn bg my ca zh-Hans zh-Hant hr cs da en et fil fi fr gl ka de el gu ha he hi hu is id it ja jv kn kk km ko lo lv lt lb mk ms ml mr mn ne no nb fa pl pt-BR pt-PT pa ro ru sr sd si sk sl es su sw sv ta te th tr uk ur uz vi zu";
    if LANGUAGES.split_whitespace().any(|code| code == language) {
        Ok(())
    } else {
        Err(format!(
            "Unsupported Gemini Live Translate target language: {language}"
        ))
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

pub fn qwen_translation_language(language: &str) -> Result<&str, String> {
    let wire = match language {
        "zh-Hans" | "zh-Hant" => "zh",
        "yue-Hant" => "yue",
        "pt-BR" | "pt-PT" => "pt",
        other => other,
    };
    const LANGUAGES: &str = "zh en ar de fr es pt id it ko ru th vi ja tr hi ms nl ur nb sv da he fi pl is cs fil fa yue el af ast be bg bn bs ca ceb et gl gu hr hu jv kk kn ky lv mk ml mr pa ro sk sl sw tg az uk";
    if LANGUAGES.split_whitespace().any(|code| code == wire) {
        Ok(wire)
    } else {
        Err(format!(
            "Unsupported Qwen Live Translate target language: {language}"
        ))
    }
}

pub const LLM_TRANSLATION_LANGUAGES: &[&str] = &[
    "zh-Hans", "zh-Hant", "yue-Hant", "en", "ja", "ko", "es", "fr", "de", "ru", "ar", "bg", "cs",
    "da", "el", "he", "hi", "id", "it", "ms", "nb", "nl", "pl", "pt-BR", "pt-PT", "ro", "sv", "th",
    "tr", "uk", "vi", "fil", "hu", "fi",
];

const DEEPL_TRANSLATION_LANGUAGES: &[&str] = &[
    "zh-Hans", "zh-Hant", "en", "ja", "ko", "es", "fr", "de", "ru", "ar", "bg", "cs", "da", "el",
    "he", "id", "it", "nb", "nl", "pl", "pt-BR", "pt-PT", "ro", "sv", "th", "tr", "uk", "vi", "hu",
    "fi",
];

const TEXT_CAPABILITIES: &[&str] = &[CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION];
const MULTIMODAL_CAPABILITIES: &[&str] = &[
    CAPABILITY_TEXT_GENERATION,
    CAPABILITY_TEXT_TRANSLATION,
    CAPABILITY_IMAGE_UNDERSTANDING,
];
const TRANSLATION_CAPABILITY: &[&str] = &[CAPABILITY_TEXT_TRANSLATION];
const SPEECH_CAPABILITY: &[&str] = &[CAPABILITY_SPEECH_TO_TEXT];
const LLM_PURPOSES: &[&str] = &[API_PURPOSE_LLM];
const ASR_PURPOSES: &[&str] = &[API_PURPOSE_ASR];
const SHARED_PURPOSES: &[&str] = &[API_PURPOSE_ASR, API_PURPOSE_LLM, API_PURPOSE_SHARED];
const OPENAI_MODELS: &[&str] = &[];
const QWEN_MODELS: &[&str] = &["qwen3-asr-flash-realtime"];
const FUN_ASR_MODELS: &[&str] = &["qwen-audio-3.0-asr-flash-streaming", "fun-asr-realtime"];
const TOKEN_PLAN_REALTIME_MODELS: &[&str] = &["qwen-audio-3.0-realtime-plus"];
const OPENAI_ASR_MODELS: &[&str] = &[
    "gpt-live-transcribe",
    "gpt-4o-mini-transcribe",
    "gpt-4o-transcribe",
];
const GROQ_ASR_MODELS: &[&str] = &["whisper-large-v3-turbo", "whisper-large-v3"];
pub const MIMO_CHAT_MODELS: &[&str] = &[
    "mimo-v2.6-flash",
    "mimo-v2.6-pro",
    "mimo-v2.6-pro-ultraspeed",
];
pub const MIMO_ASR_LANGUAGES: &[&str] = &["zh", "en"];
const OPENROUTER_ASR_MODELS: &[&str] = &[
    "openai/whisper-large-v3-turbo",
    "openai/whisper-large-v3",
    "openai/whisper-1",
];
const OPENAI_COMPATIBLE_ASR_MODELS: &[&str] =
    &["whisper-1", "gpt-4o-mini-transcribe", "gpt-4o-transcribe"];
const GEMINI_ASR_MODELS: &[&str] = &["gemini-3.5-transcribe-live"];
const QWEN_LOCAL_ASR_MODELS: &[&str] = &["Qwen/Qwen3-ASR-0.6B", "Qwen/Qwen3-ASR-1.7B"];
const OPENAI_DIAGNOSTIC_MODELS: &[&str] = &["gpt-4.1-mini", "gpt-4o-mini", "gpt-5-mini"];
const GROQ_DIAGNOSTIC_MODELS: &[&str] = &["openai/gpt-oss-20b", "openai/gpt-oss-120b"];
const DEEPSEEK_DIAGNOSTIC_MODELS: &[&str] = &["deepseek-v4-flash", "deepseek-v4-pro"];
const GEMINI_DIAGNOSTIC_MODELS: &[&str] =
    &["gemini-3.7-flash", "gemini-3.6-flash", "gemini-2.5-flash"];
const ALIBABA_DIAGNOSTIC_MODELS: &[&str] = &["qwen3.6-flash", "qwen3.7-plus", "qwen3.7-max"];
const OPENROUTER_DIAGNOSTIC_MODELS: &[&str] = &[
    "openai/gpt-4o-mini",
    "google/gemini-2.5-flash",
    "openai/gpt-5-mini",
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
    LlamaCpp,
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
}

#[derive(Debug, Clone, Copy)]
struct RecognitionServiceSpec {
    transport: RecognitionTransport,
    language_mode: RecognitionLanguageSupport,
    partial_results: bool,
    models: &'static [&'static str],
    context_max_chars: Option<usize>,
    support: SupportLevel,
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
    pub presets: &'static [ProviderPreset],
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub display_name: &'static str,
    pub base_url: &'static str,
    pub auth_mode: ApiAuthMode,
    pub is_local: bool,
}

pub const OPENAI_COMPATIBLE_PRESETS: &[ProviderPreset] = &[ProviderPreset {
    id: "custom",
    display_name: "Custom",
    base_url: "",
    auth_mode: ApiAuthMode::Bearer,
    is_local: false,
}];

const ALIBABA_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "alibaba_chat_completions",
        "Alibaba Chat Completions",
        ServiceAdapter::AlibabaChatCompletions,
        SupportLevel::ProtocolCompatible,
    ),
    recognition_service_definition(
        SERVICE_QWEN_REALTIME,
        "Qwen Realtime",
        ServiceAdapter::QwenRealtime,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::Single,
            partial_results: true,
            models: QWEN_MODELS,
            context_max_chars: Some(2_000),
            support: SupportLevel::Native,
        },
    ),
    recognition_service_definition(
        SERVICE_QWEN_LIVE_TRANSLATE,
        "Qwen Live Translate",
        ServiceAdapter::QwenLiveTranslate,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::AutoOnly,
            partial_results: true,
            models: &["qwen3.8-livetranslate-flash-realtime"],
            context_max_chars: None,
            support: SupportLevel::Native,
        },
    ),
    recognition_service_definition(
        SERVICE_FUN_ASR_REALTIME,
        "Qwen Audio / Fun-ASR Realtime",
        ServiceAdapter::FunAsrRealtime,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::PreferredList,
            partial_results: true,
            models: FUN_ASR_MODELS,
            context_max_chars: Some(400),
            support: SupportLevel::Native,
        },
    ),
];

const QWEN_AI_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "qwen_ai_chat_completions",
        "Qwen AI Chat Completions",
        ServiceAdapter::AlibabaChatCompletions,
        SupportLevel::ProtocolCompatible,
    ),
    ALIBABA_SERVICES[1],
    ALIBABA_SERVICES[2],
    ALIBABA_SERVICES[3],
];

const QWEN_CLOUD_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "qwen_cloud_chat_completions",
        "QwenCloud Chat Completions",
        ServiceAdapter::AlibabaChatCompletions,
        SupportLevel::ProtocolCompatible,
    ),
    ALIBABA_SERVICES[1],
    ALIBABA_SERVICES[2],
    ALIBABA_SERVICES[3],
];

const ALIBABA_TOKEN_PLAN_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "alibaba_token_plan_chat_completions",
        "Token Plan Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Alibaba,
        },
        SupportLevel::ProtocolCompatible,
    ),
    recognition_service_definition(
        SERVICE_TOKEN_PLAN_REALTIME,
        "Token Plan Realtime ASR",
        ServiceAdapter::AlibabaTokenPlanRealtime,
        RecognitionServiceSpec {
            transport: RecognitionTransport::RealtimeStream,
            language_mode: RecognitionLanguageSupport::AutoOnly,
            partial_results: true,
            models: TOKEN_PLAN_REALTIME_MODELS,
            context_max_chars: None,
            support: SupportLevel::Native,
        },
    ),
];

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
        },
    ),
];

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
        },
    ),
];

const CUSTOM_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "custom_openai_chat_completions",
        "OpenAI-compatible Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Standard,
        },
        SupportLevel::ProtocolCompatible,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        ..recognition_service_definition(
            SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION,
            "OpenAI-compatible Transcription",
            ServiceAdapter::OpenAiAudioTranscriptions,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: OPENAI_COMPATIBLE_ASR_MODELS,
                context_max_chars: Some(400),
                support: SupportLevel::ProtocolCompatible,
            },
        )
    },
];

const DEEPL_SERVICES: &[ProviderServiceDefinition] = &[translation_service(
    "deepl_text_translation",
    "DeepL Text Translation",
    ServiceAdapter::DeepLTextTranslation,
)];

const MICROSOFT_SERVICES: &[ProviderServiceDefinition] = &[translation_service(
    "microsoft_text_translation",
    "Microsoft Text Translation",
    ServiceAdapter::MicrosoftTextTranslation,
)];

const GROQ_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "groq_chat_completions",
        "Groq Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Groq,
        },
        SupportLevel::ProtocolCompatible,
    ),
    recognition_service_definition(
        SERVICE_GROQ_TRANSCRIPTION,
        "Groq Transcription",
        ServiceAdapter::OpenAiAudioTranscriptions,
        RecognitionServiceSpec {
            transport: RecognitionTransport::SegmentedUpload,
            language_mode: RecognitionLanguageSupport::Single,
            partial_results: false,
            models: GROQ_ASR_MODELS,
            context_max_chars: Some(400),
            support: SupportLevel::Native,
        },
    ),
];

const OPENROUTER_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "openrouter_chat_completions",
        "OpenRouter Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Standard,
        },
        SupportLevel::ProtocolCompatible,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        ..recognition_service_definition(
            SERVICE_OPENROUTER_TRANSCRIPTION,
            "OpenRouter Transcription",
            ServiceAdapter::OpenAiAudioTranscriptions,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: OPENROUTER_ASR_MODELS,
                context_max_chars: None,
                support: SupportLevel::Native,
            },
        )
    },
];

const DEEPSEEK_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "deepseek_chat_completions",
    "DeepSeek Chat Completions",
    ServiceAdapter::OpenAiChatCompletions {
        behavior: OpenAiProtocolBehavior::DeepSeek,
    },
    SupportLevel::Native,
)];

const MIMO_SERVICES: &[ProviderServiceDefinition] = &[
    multimodal_service(
        "mimo_chat_completions",
        "MiMo Chat Completions",
        ServiceAdapter::OpenAiChatCompletions {
            behavior: OpenAiProtocolBehavior::Mimo,
        },
        SupportLevel::Native,
    ),
    ProviderServiceDefinition {
        supports_model_listing: true,
        recognition_languages: MIMO_ASR_LANGUAGES,
        ..recognition_service_definition(
            SERVICE_MIMO_TRANSCRIPTION,
            "MiMo Transcription",
            ServiceAdapter::MimoTranscription,
            RecognitionServiceSpec {
                transport: RecognitionTransport::SegmentedUpload,
                language_mode: RecognitionLanguageSupport::Single,
                partial_results: false,
                models: &["mimo-v2.5-asr"],
                context_max_chars: None,
                support: SupportLevel::Native,
            },
        )
    },
];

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
    },
)];

const LOCAL_LLAMA_SERVICES: &[ProviderServiceDefinition] = &[multimodal_service(
    "llama_local_chat_completions",
    "Local llama.cpp",
    ServiceAdapter::ManagedLlamaChatCompletions,
    SupportLevel::ProtocolCompatible,
)];

const fn multimodal_service(
    id: &'static str,
    display_name: &'static str,
    adapter: ServiceAdapter,
    translation_support: SupportLevel,
) -> ProviderServiceDefinition {
    let mut service = text_service(id, display_name, adapter, translation_support);
    service.capabilities = MULTIMODAL_CAPABILITIES;
    service
}

const fn text_service(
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
        models: OPENAI_MODELS,
        context_max_chars: None,
        asr_support: None,
        translation_support: Some(translation_support),
    }
}

const fn translation_service(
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
    }
}

const fn recognition_service_definition(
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
        ),
        supports_context: spec.context_max_chars.is_some(),
        models: spec.models,
        context_max_chars: spec.context_max_chars,
        asr_support: Some(spec.support),
        translation_support: None,
    }
}

pub fn catalog() -> Vec<ProviderDefinition> {
    [
        ALIBABA_PROVIDER,
        QWEN_AI_PROVIDER,
        QWEN_CLOUD_PROVIDER,
        ALIBABA_TOKEN_PLAN_PROVIDER,
        OPENAI_PROVIDER,
        GROQ_PROVIDER,
        OPENROUTER_PROVIDER,
        DEEPSEEK_PROVIDER,
        MIMO_PROVIDER,
        GEMINI_PROVIDER,
        DEEPL_PROVIDER,
        MICROSOFT_PROVIDER,
        LM_STUDIO_PROVIDER,
        OLLAMA_PROVIDER,
        QWEN_LOCAL_PROVIDER,
        OPENAI_COMPATIBLE_PROVIDER,
    ]
    .into_iter()
    .filter_map(definition)
    .collect()
}

pub fn definition(provider: &str) -> Option<ProviderDefinition> {
    let (display_name, category, connection, services, purposes, languages, custom_languages) =
        match provider {
            ALIBABA_PROVIDER => (
                "Alibaba Cloud Model Studio",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Regional,
                    &["VRCS_QWEN_API_KEY", "DASHSCOPE_API_KEY"],
                    &[],
                    false,
                ),
                ALIBABA_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            QWEN_AI_PROVIDER => (
                "千问AI平台",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed("https://maas.qianwenaiapi.com/compatible-mode/v1"),
                    &["VRCS_QWEN_AI_API_KEY"],
                    &[],
                    false,
                ),
                QWEN_AI_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            QWEN_CLOUD_PROVIDER => (
                "QwenCloud",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Regional,
                    &["VRCS_QWEN_CLOUD_API_KEY"],
                    &[],
                    false,
                ),
                QWEN_CLOUD_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            ALIBABA_TOKEN_PLAN_PROVIDER => (
                "Alibaba Cloud Token Plan",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed(
                        "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
                    ),
                    &["VRCS_ALIBABA_TOKEN_PLAN_API_KEY"],
                    &[],
                    false,
                ),
                ALIBABA_TOKEN_PLAN_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            OPENAI_PROVIDER => (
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
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            GROQ_PROVIDER => (
                "Groq",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed("https://api.groq.com/openai/v1"),
                    &["VRCS_GROQ_API_KEY", "GROQ_API_KEY"],
                    &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
                    true,
                ),
                GROQ_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            OPENROUTER_PROVIDER => (
                "OpenRouter",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed("https://openrouter.ai/api/v1"),
                    &["VRCS_OPENROUTER_API_KEY", "OPENROUTER_API_KEY"],
                    &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
                    true,
                ),
                OPENROUTER_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            DEEPSEEK_PROVIDER => (
                "DeepSeek",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed("https://api.deepseek.com/v1"),
                    &["VRCS_DEEPSEEK_API_KEY", "DEEPSEEK_API_KEY"],
                    &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
                    true,
                ),
                DEEPSEEK_SERVICES,
                LLM_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            MIMO_PROVIDER => (
                "Xiaomi MiMo",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed("https://api.xiaomimimo.com/v1"),
                    &["VRCS_MIMO_API_KEY", "MIMO_API_KEY"],
                    &[],
                    false,
                ),
                MIMO_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            GEMINI_PROVIDER => (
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
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            DEEPL_PROVIDER => (
                "DeepL",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Fixed("https://api.deepl.com/v2"),
                    &["VRCS_DEEPL_API_KEY", "DEEPL_API_KEY"],
                    &[],
                    false,
                ),
                DEEPL_SERVICES,
                LLM_PURPOSES,
                DEEPL_TRANSLATION_LANGUAGES,
                false,
            ),
            MICROSOFT_PROVIDER => (
                "Microsoft Translator",
                ProviderCategory::CloudProvider,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Regional,
                    &["VRCS_MICROSOFT_TRANSLATOR_KEY"],
                    &[],
                    false,
                ),
                MICROSOFT_SERVICES,
                LLM_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                false,
            ),
            LM_STUDIO_PROVIDER => (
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
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            OLLAMA_PROVIDER => (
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
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            QWEN_LOCAL_PROVIDER => (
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
                OPENAI_MODELS,
                false,
            ),
            LOCAL_LLAMA_PROVIDER => (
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
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            OPENAI_COMPATIBLE_PROVIDER => (
                "Custom OpenAI Compatible",
                ProviderCategory::CustomProtocol,
                connection(
                    ApiAuthMode::Bearer,
                    BaseUrlPolicy::Editable(""),
                    &["VRCS_OPENAI_COMPATIBLE_API_KEY"],
                    &[],
                    true,
                ),
                CUSTOM_SERVICES,
                SHARED_PURPOSES,
                LLM_TRANSLATION_LANGUAGES,
                true,
            ),
            _ => return None,
        };
    let support_levels = service_support_levels(services);
    let capabilities = capabilities_from_services(
        services,
        connection.auth_mode == ApiAuthMode::Bearer,
        category == ProviderCategory::LocalService,
        languages,
        custom_languages,
    );
    Some(ProviderDefinition {
        id: provider_id(provider),
        display_name,
        category,
        connection,
        services,
        diagnostic_models: match provider {
            OPENAI_PROVIDER => OPENAI_DIAGNOSTIC_MODELS,
            GROQ_PROVIDER => GROQ_DIAGNOSTIC_MODELS,
            DEEPSEEK_PROVIDER => DEEPSEEK_DIAGNOSTIC_MODELS,
            MIMO_PROVIDER => &MIMO_CHAT_MODELS[..2],
            GEMINI_PROVIDER => GEMINI_DIAGNOSTIC_MODELS,
            ALIBABA_PROVIDER
            | ALIBABA_TOKEN_PLAN_PROVIDER
            | QWEN_AI_PROVIDER
            | QWEN_CLOUD_PROVIDER => ALIBABA_DIAGNOSTIC_MODELS,
            OPENROUTER_PROVIDER => OPENROUTER_DIAGNOSTIC_MODELS,
            _ => &[],
        },
        purposes,
        support_levels,
        capabilities,
        presets: if provider == OPENAI_COMPATIBLE_PROVIDER {
            OPENAI_COMPATIBLE_PRESETS
        } else {
            &[]
        },
    })
}

const fn connection(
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

fn provider_id(provider: &str) -> &'static str {
    match provider {
        ALIBABA_PROVIDER => ALIBABA_PROVIDER,
        QWEN_AI_PROVIDER => QWEN_AI_PROVIDER,
        QWEN_CLOUD_PROVIDER => QWEN_CLOUD_PROVIDER,
        ALIBABA_TOKEN_PLAN_PROVIDER => ALIBABA_TOKEN_PLAN_PROVIDER,
        OPENAI_PROVIDER => OPENAI_PROVIDER,
        OPENAI_COMPATIBLE_PROVIDER => OPENAI_COMPATIBLE_PROVIDER,
        GEMINI_PROVIDER => GEMINI_PROVIDER,
        DEEPL_PROVIDER => DEEPL_PROVIDER,
        MICROSOFT_PROVIDER => MICROSOFT_PROVIDER,
        GROQ_PROVIDER => GROQ_PROVIDER,
        OPENROUTER_PROVIDER => OPENROUTER_PROVIDER,
        DEEPSEEK_PROVIDER => DEEPSEEK_PROVIDER,
        MIMO_PROVIDER => MIMO_PROVIDER,
        LM_STUDIO_PROVIDER => LM_STUDIO_PROVIDER,
        OLLAMA_PROVIDER => OLLAMA_PROVIDER,
        QWEN_LOCAL_PROVIDER => QWEN_LOCAL_PROVIDER,
        LOCAL_LLAMA_PROVIDER => LOCAL_LLAMA_PROVIDER,
        _ => unreachable!("provider was matched before conversion"),
    }
}

fn service_support_levels(services: &[ProviderServiceDefinition]) -> CapabilitySupportLevels {
    CapabilitySupportLevels {
        asr: best_support(services.iter().filter_map(|service| service.asr_support)),
        translation: best_support(
            services
                .iter()
                .filter_map(|service| service.translation_support),
        ),
    }
}

fn best_support(levels: impl Iterator<Item = SupportLevel>) -> Option<SupportLevel> {
    levels.reduce(|current, next| {
        if current == SupportLevel::Native || next == SupportLevel::Native {
            SupportLevel::Native
        } else {
            SupportLevel::ProtocolCompatible
        }
    })
}

fn capabilities_from_services(
    services: &[ProviderServiceDefinition],
    requires_api_key: bool,
    is_local: bool,
    supported_languages: &'static [&'static str],
    supports_custom_translation_language: bool,
) -> ProviderCapabilities {
    ProviderCapabilities {
        supports_streaming: services.iter().any(|service| service.supports_streaming),
        supports_model_listing: services
            .iter()
            .any(|service| service.supports_model_listing),
        requires_api_key,
        is_local,
        supports_context: services.iter().any(|service| service.supports_context),
        supports_text_generation: services
            .iter()
            .any(|service| service.capabilities.contains(&CAPABILITY_TEXT_GENERATION)),
        supports_image_understanding: services.iter().any(|service| {
            service
                .capabilities
                .contains(&CAPABILITY_IMAGE_UNDERSTANDING)
        }),
        supports_translation: services
            .iter()
            .any(|service| service.capabilities.contains(&CAPABILITY_TEXT_TRANSLATION)),
        supports_asr: services
            .iter()
            .any(|service| service.capabilities.contains(&CAPABILITY_SPEECH_TO_TEXT)),
        supports_custom_translation_language,
        supported_languages,
    }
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

pub fn find_profile<'a>(
    profiles: &'a [ApiProfile],
    id: &str,
) -> Option<std::borrow::Cow<'a, ApiProfile>> {
    if id == MANAGED_LLAMA_PROFILE_ID {
        return Some(std::borrow::Cow::Owned(managed_llama_profile()));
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

pub fn validate_recognition_languages(
    service: &ProviderServiceDefinition,
    languages: &[String],
) -> Result<(), String> {
    if service.recognition_languages.is_empty() {
        return Ok(());
    }
    let Some(primary) = languages.first().map(String::as_str) else {
        return Ok(());
    };
    if service.recognition_languages.contains(&primary) {
        Ok(())
    } else {
        Err(format!(
            "Unsupported recognition language for {}: {primary}. Use {}.",
            service.id,
            service.recognition_languages.join(", ")
        ))
    }
}

pub fn openai_asr_wire_language(language: &str) -> &str {
    match language {
        "yue" => "zh",
        other => other,
    }
}

fn recognition_catalog_model_supported(service: &ProviderServiceDefinition, model: &str) -> bool {
    if !recognition_model_supported(service, model) {
        return false;
    }
    if service.id == SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION {
        return true;
    }
    match service.adapter {
        ServiceAdapter::QwenRealtime => versioned_model(model, "qwen3-asr-flash-realtime"),
        ServiceAdapter::QwenLiveTranslate => {
            versioned_model(model, "qwen3.8-livetranslate-flash-realtime")
        }
        ServiceAdapter::AlibabaTokenPlanRealtime => service.models.contains(&model),
        ServiceAdapter::FunAsrRealtime => {
            versioned_model(model, "qwen-audio-3.0-asr-flash-streaming")
                || versioned_model(model, "fun-asr-realtime")
        }
        _ => service.models.contains(&model),
    }
}

pub fn compatible_service_models(
    service: &ProviderServiceDefinition,
    models: Vec<String>,
) -> Vec<String> {
    models
        .into_iter()
        .filter(|model| {
            if service.id == "mimo_chat_completions" {
                !model.contains("-asr")
                    && !model.contains("-tts")
                    && !matches!(model.as_str(), "mimo-v2.5" | "mimo-v2.5-pro")
            } else if service.recognition_transport.is_some() {
                recognition_catalog_model_supported(service, model)
            } else {
                true
            }
        })
        .collect()
}

fn versioned_model(model: &str, base: &str) -> bool {
    if model == base {
        return true;
    }
    let Some(version) = model
        .strip_prefix(base)
        .and_then(|suffix| suffix.strip_prefix('-'))
    else {
        return false;
    };
    let bytes = version.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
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

pub(crate) fn qwen_cloud_host(profile: &ApiProfile) -> Result<&'static str, String> {
    QWEN_CLOUD_REGIONS
        .iter()
        .find(|(region, _, _)| Some(*region) == profile.region.as_deref())
        .map(|(_, _, host)| *host)
        .ok_or_else(|| {
            format!(
                "Unsupported QwenCloud region: {}",
                profile.region.as_deref().unwrap_or_default()
            )
        })
}

pub fn effective_base_url(profile: &ApiProfile) -> Result<String, String> {
    let provider = definition(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    match provider.connection.base_url {
        BaseUrlPolicy::Fixed(value) => Ok(value.into()),
        BaseUrlPolicy::Regional if profile.provider == QWEN_CLOUD_PROVIDER => Ok(format!(
            "https://{}/compatible-mode/v1",
            qwen_cloud_host(profile)?
        )),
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
    let mut capabilities = capabilities_from_services(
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
    let mut levels = service_support_levels(&services);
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
        "nb" => "Norwegian Bokm姘搇",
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
        assert_eq!(transcription.models, GROQ_ASR_MODELS);

        let custom = definition(OPENAI_COMPATIBLE_PROVIDER).unwrap();
        assert_eq!(custom.category, ProviderCategory::CustomProtocol);
        assert_eq!(custom.presets.len(), 1);
        assert_eq!(custom.presets[0].id, "custom");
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
        assert_eq!(transcription.models, GEMINI_ASR_MODELS);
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
                    "qwen-audio-3.0-asr-flash-streaming".into(),
                    "qwen3-asr-flash".into(),
                ],
            ),
            ["qwen-audio-3.0-asr-flash-streaming"]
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
        assert_eq!(
            provider.connection.base_url,
            BaseUrlPolicy::Fixed(
                "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1"
            )
        );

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
    fn resolves_adapters_without_using_legacy_presets() {
        let mut deepseek = profile(
            DEEPSEEK_PROVIDER,
            &[CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION],
        );
        deepseek.preset_id = Some("ignored-legacy-value".into());
        let resolved = resolve_profile_capability(&deepseek, CAPABILITY_TEXT_GENERATION).unwrap();
        assert_eq!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiChatCompletions {
                behavior: OpenAiProtocolBehavior::DeepSeek
            }
        );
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
}
