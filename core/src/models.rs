//! Public API data models and JSON payloads.

use serde::{Deserialize, Serialize};

pub mod automation;
pub mod learning;
pub use learning::{
    CreateLearningItem, FillBlankCardData, LearningAnalysis, LearningCardDraft, LearningCardType,
    LearningItem, LearningItemSummary, LearningKind, LearningStatus, PatchLearningItem,
};

use crate::config::{
    AnkiConfig, AsrConfig, AudioConfig, DictionaryConfig, ExternalApiConfig, GlossaryConfig,
    McpConfig, OscConfig, ServerConfig, StorageConfig, TranslationConfig, UniTextConfig, VadConfig,
    VrOcrConfig, VrOverlayConfig, VrchatChatboxConfig,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subtitle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<SpeakerIdentity>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub started_at: Option<f64>,
    #[serde(default)]
    pub ended_at: Option<f64>,
    #[serde(default = "default_source")]
    pub source: String,
    pub created_at: String,
    #[serde(default)]
    pub translations: Vec<SubtitleTranslation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SubtitleTranslation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_group: Option<TranslationSourceGroup>,
    pub text: String,
    pub source_language: Option<String>,
    pub target_language: String,
    pub provider: String,
    #[serde(default)]
    pub model: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranslationSourceGroup {
    pub subtitle_ids: Vec<i64>,
    pub text: String,
}

fn default_source() -> String {
    "speaker".into()
}

/// Audio device metadata returned by `GET /api/audio/devices`.
#[derive(Debug, Clone, Serialize)]
pub struct AudioDevice {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_key: Option<String>,
    pub name: String,
    pub is_default: bool,
    pub is_loopback: bool,
    pub sample_rate: u32,
    pub channels: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DictionaryEntry {
    pub term: String,
    pub language: String,
    pub definition: String,
    #[serde(default)]
    pub reading: Option<String>,
    #[serde(default)]
    pub dictionary: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DictionarySource {
    pub id: i64,
    pub title: String,
    pub revision: String,
    pub source_language: String,
    pub target_language: Option<String>,
    pub entry_count: i64,
    pub imported_at: String,
}

/// Request payload for `PUT /api/settings`.
/// `schema_version`, `features`, `server`, `storage`, `audio`, and `asr` are required; other sections default when omitted.
#[derive(Debug, Deserialize)]
pub struct SettingsUpdate {
    pub schema_version: u32,
    #[serde(default)]
    pub model_defaults: crate::config::ModelDefaultsConfig,
    #[serde(default)]
    pub learning_ai: crate::config::LearningAiConfig,
    pub features: crate::config::FeatureConfig,
    pub server: ServerConfig,
    pub storage: StorageConfig,
    #[serde(default)]
    pub conversation_titles: crate::config::ConversationTitleConfig,
    pub audio: AudioConfig,
    #[serde(default)]
    pub vrchat_chatbox: VrchatChatboxConfig,
    #[serde(default)]
    pub vrchat_context: crate::config::VrchatContextConfig,
    #[serde(default)]
    pub vrchat_player_id: String,
    #[serde(default)]
    pub vad: VadConfig,
    pub asr: AsrConfig,
    #[serde(default)]
    pub dictionary: DictionaryConfig,
    #[serde(default)]
    pub glossary: GlossaryConfig,
    #[serde(default)]
    pub translation: TranslationConfig,
    #[serde(default)]
    pub local_inference: crate::config::LocalInferenceConfig,
    #[serde(default)]
    pub local_translation: crate::config::LocalTranslationConfig,
    #[serde(default)]
    pub language_presets: Vec<crate::config::LanguagePreset>,
    #[serde(default)]
    pub osc: OscConfig,
    #[serde(default)]
    pub unitext: UniTextConfig,
    #[serde(default)]
    pub anki: AnkiConfig,
    #[serde(default)]
    pub external_api: ExternalApiConfig,
    #[serde(default)]
    pub mcp: McpConfig,
    #[serde(default)]
    pub lan_server: crate::config::LanServerConfig,
    #[serde(default)]
    pub lan_display: crate::config::LanDisplayConfig,
    #[serde(default)]
    pub vrcx: crate::config::VrcxConfig,
    #[serde(default)]
    pub vr_overlay: VrOverlayConfig,
    #[serde(default)]
    pub ocr: VrOcrConfig,
    #[serde(default)]
    pub vision: crate::config::VisionConfig,
    #[serde(default)]
    pub ruby: crate::config::RubyConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardLabels {
    pub definition: String,
    pub context: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveTranscription {
    Partial {
        utterance_id: String,
        source: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    Failed {
        #[serde(skip_serializing_if = "Option::is_none")]
        utterance_id: Option<String>,
        source: String,
        code: String,
        detail: String,
    },
    AudioLevel {
        source: String,
        rms_dbfs: f32,
        peak_dbfs: f32,
        speech: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardRequest {
    #[serde(default)]
    pub card_type: Option<LearningCardType>,
    pub term: String,
    pub definition: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub reading: Option<String>,
    #[serde(default)]
    pub dictionary: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub labels: Option<CardLabels>,
    #[serde(default)]
    pub fill_blank: Option<FillBlankCardData>,
}

impl CardRequest {
    pub fn validate(&self) -> Result<(), String> {
        self.validate_fields(1)
    }

    pub(crate) fn validate_draft(&self) -> Result<(), String> {
        self.validate_fields(0)
    }

    fn validate_fields(&self, definition_minimum: usize) -> Result<(), String> {
        validate_text("term", &self.term, 1, 5_000)?;
        validate_text("definition", &self.definition, definition_minimum, 20_000)?;
        validate_text("context", &self.context, 0, 20_000)?;
        validate_optional_text("reading", self.reading.as_deref(), 500)?;
        validate_optional_text("dictionary", self.dictionary.as_deref(), 500)?;
        validate_optional_text("language", self.language.as_deref(), 35)?;
        if let Some(labels) = &self.labels {
            validate_text("definition label", &labels.definition, 1, 100)?;
            validate_text("context label", &labels.context, 1, 100)?;
        }
        Ok(())
    }
}

fn validate_text(label: &str, value: &str, minimum: usize, maximum: usize) -> Result<(), String> {
    let length = value.chars().count();
    if !(minimum..=maximum).contains(&length) {
        return Err(format!(
            "{label} length must be between {minimum} and {maximum} characters"
        ));
    }
    Ok(())
}

fn validate_optional_text(label: &str, value: Option<&str>, maximum: usize) -> Result<(), String> {
    if value.is_some_and(|value| value.chars().count() > maximum) {
        return Err(format!("{label} cannot exceed {maximum} characters"));
    }
    Ok(())
}

/// A track/session identity, with optional stable VRChat account metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpeakerIdentity {
    pub id: String,
    /// Zero-based display ordinal, stable within one recognition session.
    pub index: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
}

pub(crate) use crate::config::is_vrchat_user_id;

/// A display snapshot. It is not evidence of sentence alignment.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct LiveTranslation {
    pub utterance_id: String,
    /// Native item link to the original row, independent of the preview lifecycle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_utterance_id: Option<String>,
    /// Completed original for a linked preview, separate from either delta lane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_original: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_preview: Option<LiveTranslationPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<SpeakerIdentity>,
    pub text: String,
    pub language: Option<String>,
    pub translation: String,
    pub target_language: String,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct LiveTranslationPreview {
    pub text: String,
    pub translation: String,
}

fn format_iso8601(ts: jiff::Timestamp) -> String {
    jiff::fmt::temporal::DateTimePrinter::new()
        .precision(Some(6))
        .timestamp_to_string(&ts)
}

pub fn now_iso8601() -> String {
    format_iso8601(jiff::Timestamp::now())
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatboxMessage {
    pub id: i64,
    pub source: String,
    pub original: String,
    pub translation: Option<String>,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub send_mode: String,
    pub message_format: String,
    pub custom_format: Option<String>,
    pub rendered_text: String,
    pub char_count: usize,
    pub truncated: bool,
    pub status: String,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub resent_from_id: Option<i64>,
    pub created_at: String,
    pub sent_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewChatboxMessage {
    pub source: String,
    pub original: String,
    pub translation: Option<String>,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub send_mode: String,
    pub message_format: String,
    pub custom_format: Option<String>,
    pub rendered_text: String,
    pub char_count: usize,
    pub truncated: bool,
    pub status: String,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub resent_from_id: Option<i64>,
    pub created_at: String,
    pub sent_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationContextEntry {
    pub source: String,
    pub text: String,
    pub created_at: String,
    pub speaker: Option<SpeakerIdentity>,
}

const MAX_WORLD_NAME_CHARS: usize = 128;
const MAX_DISPLAY_NAME_CHARS: usize = 128;

pub(crate) fn sanitize_world_name(raw: &str) -> Option<String> {
    sanitize_label(raw, MAX_WORLD_NAME_CHARS)
}

pub(crate) fn sanitize_display_name(raw: &str) -> Option<String> {
    sanitize_label(raw, MAX_DISPLAY_NAME_CHARS)
}

fn sanitize_label(raw: &str, max_chars: usize) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(
                    c,
                    '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{FEFF}'
                )
            {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated: String = collapsed.chars().take(max_chars).collect();
    let trimmed = truncated.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> CardRequest {
        CardRequest {
            card_type: None,
            term: "学ぶ".into(),
            definition: "学习".into(),
            context: String::new(),
            reading: None,
            dictionary: None,
            language: None,
            labels: None,
            fill_blank: None,
        }
    }

    #[test]
    fn card_limits_count_unicode_characters() {
        let mut card = card();
        card.term = "学".repeat(5_000);
        assert!(card.validate().is_ok());
        card.term.push('ぶ');
        assert!(card.validate().is_err());
    }

    #[test]
    fn card_rejects_unknown_fields_and_oversized_content() {
        let unknown = serde_json::from_value::<CardRequest>(serde_json::json!({
            "term": "hello",
            "definition": "greeting",
            "typo": true
        }));
        assert!(unknown.is_err());

        let mut card = card();
        card.definition = "x".repeat(20_001);
        assert!(card.validate().is_err());
    }

    #[test]
    fn now_iso8601_preserves_six_digit_microseconds_and_trailing_z() {
        let formatted = now_iso8601();
        assert_eq!(formatted.len(), 27, "expected YYYY-MM-DDTHH:MM:SS.ffffffZ");
        assert!(formatted.ends_with('Z'));
        let (date_time, frac_z) = formatted.split_once('.').expect("fractional seconds");
        assert_eq!(date_time.len(), 19);
        let frac = frac_z.strip_suffix('Z').expect("trailing Z");
        assert_eq!(frac.len(), 6);
        assert!(frac.bytes().all(|b| b.is_ascii_digit()));
        assert!(formatted.parse::<jiff::Timestamp>().is_ok());

        let exact = jiff::Timestamp::new(1_735_689_600, 0).unwrap();
        let sub_micro = jiff::Timestamp::new(1_735_689_600, 12_345_678).unwrap();
        assert_eq!(format_iso8601(exact), "2025-01-01T00:00:00.000000Z");
        assert_eq!(format_iso8601(sub_micro), "2025-01-01T00:00:00.012345Z");
        assert!(format_iso8601(exact) < format_iso8601(sub_micro));
    }
}
