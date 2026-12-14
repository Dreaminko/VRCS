use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlossaryConfig {
    #[serde(default = "default_enabled")]
    pub llm_enabled: bool,
    #[serde(default = "default_enabled")]
    pub asr_enabled: bool,
    #[serde(default)]
    pub sources: Vec<GlossarySource>,
}

impl Default for GlossaryConfig {
    fn default() -> Self {
        Self {
            llm_enabled: true,
            asr_enabled: true,
            sources: Vec::new(),
        }
    }
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GlossarySource {
    Local {
        id: String,
        name: String,
        enabled: bool,
    },
    Subscription {
        id: String,
        url: String,
        display_name: Option<String>,
        enabled: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_lang: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_original: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bidirectional: bool,
    #[serde(default)]
    pub category: GlossaryCategory,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub fn normalize_v1_glossary_entry(entry: &mut GlossaryEntry) {
    if entry.targets.is_empty() {
        let trimmed = entry.target.as_deref().map(str::trim).unwrap_or("");
        if trimmed.is_empty() {
            entry.keep_original = true;
            entry.target = None;
        } else {
            entry.target = Some(trimmed.to_owned());
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlossaryCategory {
    Person,
    World,
    Game,
    #[default]
    Custom,
}
