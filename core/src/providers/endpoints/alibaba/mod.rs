pub mod chat;
pub mod model_studio;
pub mod qwen_ai;
pub mod qwen_cloud;
pub mod token_plan;

use crate::providers::ApiProfile;

use super::super::spec::{
    RecognitionServiceSpec, multimodal_service, recognition_service_definition,
};
use super::super::{
    ALIBABA_PROVIDER, ProviderServiceDefinition, QWEN_AI_PROVIDER, QWEN_CLOUD_PROVIDER,
    RecognitionLanguageSupport, RecognitionTransport, SERVICE_FUN_ASR_REALTIME,
    SERVICE_QWEN_LIVE_TRANSLATE, SERVICE_QWEN_REALTIME, ServiceAdapter, SupportLevel,
};

pub(crate) const QWEN_MODELS: &[&str] = &["qwen3-asr-flash-realtime"];
pub(crate) const FUN_ASR_MODELS: &[&str] = &[
    "qwen-audio-3.1-asr-flash-streaming",
    "qwen-audio-3.1-asr-flash-message",
    "qwen-audio-3.0-asr-flash-streaming",
    "fun-asr-realtime",
];
pub(crate) const ALIBABA_DIAGNOSTIC_MODELS: &[&str] =
    &["qwen3.6-flash", "qwen3.7-plus", "qwen3.7-max"];

pub(crate) const ALIBABA_SERVICES: &[ProviderServiceDefinition] = &[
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
            min_silence_seconds: 0.1,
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
            min_silence_seconds: 0.1,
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
            min_silence_seconds: 0.2,
        },
    ),
];

pub(crate) fn versioned_model(model: &str, base: &str) -> bool {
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

pub(crate) fn is_legacy_qwen_live_translate_model(model: &str) -> bool {
    let normalized = model.trim().to_ascii_lowercase();
    normalized.starts_with("qwen3.5-livetranslate") || normalized.starts_with("qwen3-livetranslate")
}

pub(crate) fn legacy_qwen_live_translate_error(model: &str) -> String {
    format!(
        "Legacy Qwen Live Translate model {model} is not supported; upgrade to qwen3.8-livetranslate-flash-realtime"
    )
}

pub(crate) fn is_qwen_audio_31_streaming(model: &str) -> bool {
    versioned_model(model.trim(), "qwen-audio-3.1-asr-flash-streaming")
}

pub(crate) fn is_qwen_audio_31_message(model: &str) -> bool {
    versioned_model(model.trim(), "qwen-audio-3.1-asr-flash-message")
}

pub(crate) fn is_qwen_audio_31(model: &str) -> bool {
    is_qwen_audio_31_streaming(model) || is_qwen_audio_31_message(model)
}

pub(crate) fn is_qwen_audio_3x(model: &str) -> bool {
    is_qwen_audio_31(model) || versioned_model(model.trim(), "qwen-audio-3.0-asr-flash-streaming")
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

pub(crate) fn resolve_ws_host(profile: &ApiProfile) -> Result<String, String> {
    match profile.provider.as_str() {
        QWEN_AI_PROVIDER => Ok("maas.qianwenaiapi.com".into()),
        QWEN_CLOUD_PROVIDER => qwen_cloud::qwen_cloud_host(profile).map(str::to_owned),
        ALIBABA_PROVIDER => {
            let workspace = profile.workspace_id.as_deref().unwrap_or("").trim();
            if workspace.is_empty() {
                return Err("Alibaba Cloud Workspace ID is not configured".into());
            }
            let region = match profile.region.as_deref().unwrap_or("") {
                "singapore" => "ap-southeast-1",
                "china_beijing" => "cn-beijing",
                "germany_frankfurt" => "eu-central-1",
                other => return Err(format!("Unsupported Alibaba Cloud region: {other}")),
            };
            Ok(format!("{workspace}.{region}.maas.aliyuncs.com"))
        }
        other => Err(format!("Unsupported Alibaba WebSocket provider: {other}")),
    }
}

pub(crate) fn resolve_http_base_url(profile: &ApiProfile) -> Result<String, String> {
    if matches!(
        profile.provider.as_str(),
        QWEN_AI_PROVIDER | QWEN_CLOUD_PROVIDER
    ) {
        return super::super::effective_base_url(profile);
    }
    let workspace = profile.workspace_id.as_deref().unwrap_or("").trim();
    match (profile.region.as_deref(), workspace.is_empty()) {
        (Some("china_beijing"), false) => Ok(format!(
            "https://{workspace}.cn-beijing.maas.aliyuncs.com/compatible-mode/v1"
        )),
        (Some("singapore"), false) => Ok(format!(
            "https://{workspace}.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1"
        )),
        (Some("germany_frankfurt"), false) => Ok(format!(
            "https://{workspace}.eu-central-1.maas.aliyuncs.com/compatible-mode/v1"
        )),
        (Some("germany_frankfurt"), true) => {
            Err("Alibaba Cloud Germany (Frankfurt) requires a Workspace ID".into())
        }
        (Some("china_beijing"), true) => {
            Ok("https://dashscope.aliyuncs.com/compatible-mode/v1".into())
        }
        (Some("singapore"), true) => {
            Ok("https://dashscope-intl.aliyuncs.com/compatible-mode/v1".into())
        }
        _ => Err("Alibaba Cloud region is invalid".into()),
    }
}
