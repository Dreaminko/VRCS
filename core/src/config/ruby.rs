use serde::{Deserialize, Serialize};

pub const MIN_RUBY_FONT_SCALE: f32 = 0.40;
pub const MAX_RUBY_FONT_SCALE: f32 = 0.80;
pub const DEFAULT_RUBY_FONT_SCALE: f32 = 0.55;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RubyAnkiExportMode {
    Off,
    #[default]
    BackOnly,
    FrontAndBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JaRubyScript {
    #[default]
    Hiragana,
    Katakana,
    RomajiHepburn,
}

impl JaRubyScript {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hiragana => "hiragana",
            Self::Katakana => "katakana",
            Self::RomajiHepburn => "romaji_hepburn",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RubySurfacesConfig {
    pub desktop: bool,
    pub compact: bool,
    pub vr_headset: bool,
    pub vr_panel: bool,
    pub lan_display: bool,
    pub anki_export: RubyAnkiExportMode,
}

impl Default for RubySurfacesConfig {
    fn default() -> Self {
        Self {
            desktop: true,
            compact: true,
            vr_headset: true,
            vr_panel: true,
            lan_display: true,
            anki_export: RubyAnkiExportMode::BackOnly,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JaRubyLanguageConfig {
    pub enabled: bool,
    pub script: JaRubyScript,
}

impl Default for JaRubyLanguageConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            script: JaRubyScript::Hiragana,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RubyLanguagesConfig {
    pub ja: JaRubyLanguageConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RubyConfig {
    pub enabled: bool,
    pub font_scale: f32,
    pub surfaces: RubySurfacesConfig,
    pub languages: RubyLanguagesConfig,
}

impl Default for RubyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            font_scale: DEFAULT_RUBY_FONT_SCALE,
            surfaces: RubySurfacesConfig::default(),
            languages: RubyLanguagesConfig::default(),
        }
    }
}
