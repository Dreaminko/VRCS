use serde::{Deserialize, Serialize};

pub(crate) const MAX_CUSTOM_FORMAT_LENGTH: usize = 200;

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatboxMessageFormat {
    #[default]
    OriginalNewlineTranslation,
    TranslationNewlineOriginal,
    SlashSeparated,
    Custom,
}

impl ChatboxMessageFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OriginalNewlineTranslation => "original_newline_translation",
            Self::TranslationNewlineOriginal => "translation_newline_original",
            Self::SlashSeparated => "slash_separated",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatboxOverflowPolicy {
    Block,
    SmartTruncate,
    #[default]
    Split,
}

pub(crate) fn validate_custom_format(value: &str) -> Result<String, String> {
    let length = value.chars().count();
    let original_count = value.matches("{original}").count();
    let translation_count = value.matches("{translation}").count();
    if length == 0
        || length > MAX_CUSTOM_FORMAT_LENGTH
        || original_count != 1
        || translation_count != 1
    {
        return Err("Custom format must contain {original} and {translation} exactly once".into());
    }
    let remainder = value.replace("{original}", "").replace("{translation}", "");
    if remainder.contains('{') || remainder.contains('}') || remainder.chars().any(char::is_control)
    {
        return Err("Custom format contains unsupported placeholders or control characters".into());
    }
    Ok(value.into())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnkiConfig {
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_anki_port")]
    pub port: u16,
    #[serde(default = "default_anki_deck")]
    pub deck: String,
    #[serde(default = "default_anki_model")]
    pub model: String,
    #[serde(default = "default_front_field")]
    pub front_field: String,
    #[serde(default = "default_back_field")]
    pub back_field: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictionaryConfig {
    #[serde(default = "default_enabled")]
    pub selection_lookup_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OscInboundConfig {
    pub enabled: bool,
    pub port: u16,
    pub intercept_chatbox_input: bool,
    pub forward_unmatched: bool,
}

impl Default for OscInboundConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_osc_inbound_port(),
            intercept_chatbox_input: default_enabled(),
            forward_unmatched: default_enabled(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OscConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_osc_port")]
    pub port: u16,
    #[serde(default = "default_enabled")]
    pub mute_sync_enabled: bool,
    #[serde(default = "default_enabled")]
    pub preserve_original_text: bool,
    #[serde(default = "super::language::default_translation_strategy")]
    pub translation_strategy: String,
    #[serde(default)]
    pub message_format: ChatboxMessageFormat,
    #[serde(default)]
    pub custom_format: Option<String>,
    #[serde(default = "default_osc_overflow_policy")]
    pub overflow_policy: ChatboxOverflowPolicy,
    #[serde(default = "default_chunk_interval_seconds")]
    pub chunk_interval_seconds: u8,
    #[serde(default)]
    pub inbound: OscInboundConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UniTextConfig {
    pub enabled: bool,
    pub port: u16,
    pub tier: String,
    pub interval_ms: u16,
    pub include_microphone: bool,
    pub include_speaker: bool,
    pub preserve_original_text: bool,
    pub show_player_id: bool,
    pub mute_sync_enabled: bool,
    pub clear_after_seconds: u16,
}

impl Default for UniTextConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_osc_port(),
            tier: "auto".into(),
            interval_ms: 150,
            include_microphone: true,
            include_speaker: true,
            preserve_original_text: true,
            show_player_id: true,
            mute_sync_enabled: true,
            clear_after_seconds: 30,
        }
    }
}

fn default_enabled() -> bool {
    true
}

fn default_osc_port() -> u16 {
    9000
}

fn default_osc_inbound_port() -> u16 {
    9002
}

fn default_anki_port() -> u16 {
    8765
}

fn default_anki_deck() -> String {
    "VRCS".into()
}

fn default_anki_model() -> String {
    "Basic".into()
}

fn default_front_field() -> String {
    "Front".into()
}

fn default_back_field() -> String {
    "Back".into()
}

impl Default for AnkiConfig {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            port: default_anki_port(),
            deck: default_anki_deck(),
            model: default_anki_model(),
            front_field: default_front_field(),
            back_field: default_back_field(),
        }
    }
}

impl Default for DictionaryConfig {
    fn default() -> Self {
        Self {
            selection_lookup_enabled: default_enabled(),
        }
    }
}

fn default_osc_overflow_policy() -> ChatboxOverflowPolicy {
    ChatboxOverflowPolicy::Split
}

fn default_chunk_interval_seconds() -> u8 {
    8
}

impl Default for OscConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_osc_port(),
            mute_sync_enabled: default_enabled(),
            preserve_original_text: default_enabled(),
            translation_strategy: super::language::default_translation_strategy(),
            message_format: ChatboxMessageFormat::default(),
            custom_format: None,
            overflow_policy: default_osc_overflow_policy(),
            chunk_interval_seconds: default_chunk_interval_seconds(),
            inbound: OscInboundConfig::default(),
        }
    }
}
