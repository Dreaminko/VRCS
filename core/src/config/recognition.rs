use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::providers::{
    SERVICE_FUN_ASR_REALTIME, SERVICE_GEMINI_TRANSCRIBE, SERVICE_GROQ_TRANSCRIPTION,
    SERVICE_MIMO_TRANSCRIPTION, SERVICE_OLLAMA_TRANSCRIPTION,
    SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION, SERVICE_OPENAI_REALTIME,
    SERVICE_OPENROUTER_TRANSCRIPTION, SERVICE_QWEN_LOCAL_TRANSCRIPTION, SERVICE_QWEN_REALTIME,
    SERVICE_TOKEN_PLAN_REALTIME, SERVICE_VRCS_LAN_ASR,
};

use super::ApiProfile;

pub const QWEN_MANAGED_BACKEND: &str = "qwen_local_managed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsrConfig {
    #[serde(default = "default_asr_backend")]
    pub backend: String,
    #[serde(default)]
    pub speaker_languages: Vec<String>,
    #[serde(default)]
    pub microphone_languages: Vec<String>,
    #[serde(default)]
    pub managed_qwen: ManagedQwenConfig,
    #[serde(default)]
    pub api_profiles: Vec<ApiProfile>,
    #[serde(default)]
    pub active_profile_id: Option<String>,
    #[serde(default = "default_service_settings")]
    pub service_settings: BTreeMap<String, RecognitionServiceSettings>,
    /// Resolved per audio source; never persisted.
    #[serde(skip)]
    pub preferred_languages: Vec<String>,
    /// Resolved per audio source; never persisted.
    #[serde(skip)]
    pub live_translation_target: Option<String>,
    /// Native translation glossary resolved from enabled sources; never persisted.
    #[serde(skip)]
    pub live_translation_phrases: BTreeMap<String, String>,
    /// Instant ASR hotwords with weights resolved from enabled sources; never persisted.
    #[serde(skip)]
    pub asr_hotwords: BTreeMap<String, u8>,
    /// A separated audio track already has an authoritative identity.
    #[serde(skip)]
    pub single_speaker: bool,
    /// Collect source transcript events for an isolated question session.
    #[serde(skip)]
    pub question_source: bool,
    /// Runtime UI locale preference for Traditional Chinese ASR output; never persisted.
    #[serde(skip)]
    pub prefer_traditional_chinese: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManagedQwenConfig {
    #[serde(default = "default_managed_qwen_package")]
    pub package_id: String,
    #[serde(default = "default_device")]
    pub device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_device: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_loaded: bool,
}

impl ManagedQwenConfig {
    pub(crate) fn same_model_selection(&self, other: &Self) -> bool {
        self.package_id == other.package_id
            && self.device == other.device
            && self.gpu_device == other.gpu_device
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecognitionServiceSettings {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub context: String,
}

fn default_managed_qwen_package() -> String {
    "qwen3-asr-0.6b-q8_0".into()
}

fn default_asr_backend() -> String {
    SERVICE_QWEN_REALTIME.into()
}

pub(super) fn default_language() -> String {
    "auto".into()
}

impl AsrConfig {
    pub fn languages_for_source(&self, source: &str) -> &[String] {
        if source == "microphone" {
            &self.microphone_languages
        } else {
            &self.speaker_languages
        }
    }

    pub fn for_source(&self, source: &str) -> Self {
        let mut scoped = self.clone();
        scoped.preferred_languages = self.languages_for_source(source).to_vec();
        scoped
    }

    pub fn resolved_test_languages(&self) -> &[String] {
        if !self.preferred_languages.is_empty() {
            &self.preferred_languages
        } else if !self.speaker_languages.is_empty() {
            &self.speaker_languages
        } else {
            &self.microphone_languages
        }
    }

    pub fn primary_language(&self) -> Option<&str> {
        self.preferred_languages.first().map(String::as_str)
    }

    pub fn single_fallback_language(&self) -> Option<&str> {
        if self.backend == QWEN_MANAGED_BACKEND {
            return self.primary_language();
        }
        let (_, service) = crate::providers::recognition_service(&self.backend)?;
        match service.recognition_language_mode {
            crate::providers::RecognitionLanguageSupport::AutoOnly => None,
            crate::providers::RecognitionLanguageSupport::Single => self.primary_language(),
            crate::providers::RecognitionLanguageSupport::PreferredList => {
                (self.preferred_languages.len() == 1).then(|| self.preferred_languages[0].as_str())
            }
        }
    }
}

pub(super) fn default_device() -> String {
    "auto".into()
}

pub fn default_service_settings() -> BTreeMap<String, RecognitionServiceSettings> {
    [
        (
            crate::providers::SERVICE_QWEN_LIVE_TRANSLATE,
            RecognitionServiceSettings {
                model: "qwen3.8-livetranslate-flash-realtime".into(),
                context: String::new(),
            },
        ),
        (
            crate::providers::SERVICE_OPENAI_REALTIME_TRANSLATE,
            RecognitionServiceSettings {
                model: "gpt-realtime-translate".into(),
                context: String::new(),
            },
        ),
        (
            crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE,
            RecognitionServiceSettings {
                model: "gemini-4-live-translate".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_QWEN_REALTIME,
            RecognitionServiceSettings {
                model: "qwen3-asr-flash-realtime".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_FUN_ASR_REALTIME,
            RecognitionServiceSettings {
                model: "qwen-audio-3.1-asr-flash-streaming".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_TOKEN_PLAN_REALTIME,
            RecognitionServiceSettings {
                model: "qwen-audio-3.0-realtime-plus".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_OPENAI_REALTIME,
            RecognitionServiceSettings {
                model: "gpt-4o-mini-transcribe".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_GROQ_TRANSCRIPTION,
            RecognitionServiceSettings {
                model: "whisper-large-v3-turbo".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_MIMO_TRANSCRIPTION,
            RecognitionServiceSettings {
                model: "mimo-v2.5-asr".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_OPENROUTER_TRANSCRIPTION,
            RecognitionServiceSettings {
                model: "openai/whisper-large-v3-turbo".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_OPENAI_COMPATIBLE_TRANSCRIPTION,
            RecognitionServiceSettings {
                model: "whisper-1".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_OLLAMA_TRANSCRIPTION,
            RecognitionServiceSettings {
                model: "whisper".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_QWEN_LOCAL_TRANSCRIPTION,
            RecognitionServiceSettings {
                model: "Qwen/Qwen3-ASR-0.6B".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_VRCS_LAN_ASR,
            RecognitionServiceSettings {
                model: "qwen3-asr-0.6b-q8_0".into(),
                context: String::new(),
            },
        ),
        (
            SERVICE_GEMINI_TRANSCRIBE,
            RecognitionServiceSettings {
                model: "gemini-3.5-transcribe-live".into(),
                context: String::new(),
            },
        ),
    ]
    .into_iter()
    .map(|(service, settings)| (service.to_string(), settings))
    .collect()
}

impl Default for AsrConfig {
    fn default() -> Self {
        Self {
            backend: default_asr_backend(),
            speaker_languages: Vec::new(),
            microphone_languages: Vec::new(),
            managed_qwen: ManagedQwenConfig::default(),
            api_profiles: Vec::new(),
            active_profile_id: None,
            service_settings: default_service_settings(),
            preferred_languages: Vec::new(),
            live_translation_target: None,
            live_translation_phrases: BTreeMap::new(),
            asr_hotwords: BTreeMap::new(),
            single_speaker: false,
            question_source: false,
            prefer_traditional_chinese: false,
        }
    }
}

impl Default for ManagedQwenConfig {
    fn default() -> Self {
        Self {
            package_id: default_managed_qwen_package(),
            device: default_device(),
            gpu_device: None,
            keep_loaded: false,
        }
    }
}
