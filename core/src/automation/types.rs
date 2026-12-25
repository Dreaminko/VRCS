use serde::{Deserialize, Serialize};

use crate::config::{GlossaryConfig, VrOverlayConfig};
use crate::language_session::ActiveLanguageSession;

pub const AUTOMATION_FORMAT_VERSION: u32 = 1;
pub const MAX_BLOCKS: usize = 64;
pub const MAX_NESTING_DEPTH: usize = 5;
pub const MAX_REGEX_LEN: usize = 256;
pub const MAX_COOLDOWN_MS: u64 = 300_000;
pub const MAX_WAIT_SECONDS: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TriggerType {
    #[serde(rename = "vrchat.world_entered")]
    VrchatWorldEntered,
    #[serde(rename = "vrchat.world_left")]
    VrchatWorldLeft,
    #[serde(rename = "vrchat.mute_changed")]
    VrchatMuteChanged,
    #[serde(rename = "manual")]
    Manual,
}

impl TriggerType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VrchatWorldEntered => "vrchat.world_entered",
            Self::VrchatWorldLeft => "vrchat.world_left",
            Self::VrchatMuteChanged => "vrchat.mute_changed",
            Self::Manual => "manual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerConfig {
    #[serde(rename = "type")]
    pub trigger_type: TriggerType,
    #[serde(default = "default_cooldown_ms")]
    pub cooldown_ms: u64,
    #[serde(default)]
    pub stop_propagation_on_match: bool,
}

fn default_cooldown_ms() -> u64 {
    1500
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionCombinator {
    All,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionField {
    WorldName,
    PreviousWorldName,
    Muted,
    MemberCount,
    CaptureRunning,
    OscEnabled,
    ActivePresetId,
    CurrentHour,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionOperator {
    Contains,
    NotContains,
    ContainsAny,
    Equals,
    NotEquals,
    StartsWith,
    EndsWith,
    MatchesRegex,
    IsEmpty,
    Gt,
    Gte,
    Lt,
    Lte,
    IsTrue,
    IsFalse,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConditionValue {
    Bool(bool),
    Number(f64),
    List(Vec<String>),
    Text(String),
    #[default]
    Empty,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: ConditionField,
    pub operator: ConditionOperator,
    #[serde(default)]
    pub value: ConditionValue,
    #[serde(default)]
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyTone {
    #[default]
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitextAction {
    Enable,
    Disable,
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OscValueType {
    Bool,
    Int,
    Float,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VrOverlayTarget {
    Headset,
    Wrist,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    IfElse {
        id: String,
        #[serde(default)]
        disabled: bool,
        combinator: ConditionCombinator,
        #[serde(default)]
        conditions: Vec<Condition>,
        #[serde(default)]
        then_blocks: Vec<Block>,
        #[serde(default)]
        else_blocks: Vec<Block>,
    },
    Wait {
        id: String,
        #[serde(default)]
        disabled: bool,
        seconds: f64,
    },
    Stop {
        id: String,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        stop_matching: bool,
    },
    ApplyLanguagePreset {
        id: String,
        #[serde(default)]
        disabled: bool,
        preset_id: String,
    },
    SetLanguageOverride {
        id: String,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        speaker_recognition_languages: Option<Vec<String>>,
        #[serde(default)]
        microphone_recognition_languages: Option<Vec<String>>,
        #[serde(default)]
        translation_mode: Option<String>,
        #[serde(default)]
        speaker_target_language: Option<String>,
        #[serde(default)]
        microphone_target_language: Option<String>,
        #[serde(default)]
        osc_translation_strategy: Option<String>,
    },
    ResetLanguageGlobal {
        id: String,
        #[serde(default)]
        disabled: bool,
    },
    SetOscEnabled {
        id: String,
        #[serde(default)]
        disabled: bool,
        enabled: bool,
    },
    SendChatbox {
        id: String,
        #[serde(default)]
        disabled: bool,
        text: String,
    },
    SetCaptureRunning {
        id: String,
        #[serde(default)]
        disabled: bool,
        running: bool,
    },
    CreateConversation {
        id: String,
        #[serde(default)]
        disabled: bool,
        #[serde(default)]
        title_template: String,
    },
    SetUnitext {
        id: String,
        #[serde(default)]
        disabled: bool,
        action: UnitextAction,
    },
    SetGlossarySourceEnabled {
        id: String,
        #[serde(default)]
        disabled: bool,
        source_id: String,
        enabled: bool,
    },
    SendOscParameter {
        id: String,
        #[serde(default)]
        disabled: bool,
        parameter: String,
        value_type: OscValueType,
        value: String,
    },
    SetVrOverlayVisible {
        id: String,
        #[serde(default)]
        disabled: bool,
        target: VrOverlayTarget,
        visible: bool,
    },
    Notify {
        id: String,
        #[serde(default)]
        disabled: bool,
        message: String,
        #[serde(default)]
        tone: NotifyTone,
    },
}

impl Block {
    pub fn id(&self) -> &str {
        match self {
            Self::IfElse { id, .. }
            | Self::Wait { id, .. }
            | Self::Stop { id, .. }
            | Self::ApplyLanguagePreset { id, .. }
            | Self::SetLanguageOverride { id, .. }
            | Self::ResetLanguageGlobal { id, .. }
            | Self::SetOscEnabled { id, .. }
            | Self::SendChatbox { id, .. }
            | Self::SetCaptureRunning { id, .. }
            | Self::CreateConversation { id, .. }
            | Self::SetUnitext { id, .. }
            | Self::SetGlossarySourceEnabled { id, .. }
            | Self::SendOscParameter { id, .. }
            | Self::SetVrOverlayVisible { id, .. }
            | Self::Notify { id, .. } => id,
        }
    }

    pub fn block_type(&self) -> &'static str {
        match self {
            Self::IfElse { .. } => "if_else",
            Self::Wait { .. } => "wait",
            Self::Stop { .. } => "stop",
            Self::ApplyLanguagePreset { .. } => "apply_language_preset",
            Self::SetLanguageOverride { .. } => "set_language_override",
            Self::ResetLanguageGlobal { .. } => "reset_language_global",
            Self::SetOscEnabled { .. } => "set_osc_enabled",
            Self::SendChatbox { .. } => "send_chatbox",
            Self::SetCaptureRunning { .. } => "set_capture_running",
            Self::CreateConversation { .. } => "create_conversation",
            Self::SetUnitext { .. } => "set_unitext",
            Self::SetGlossarySourceEnabled { .. } => "set_glossary_source_enabled",
            Self::SendOscParameter { .. } => "send_osc_parameter",
            Self::SetVrOverlayVisible { .. } => "set_vr_overlay_visible",
            Self::Notify { .. } => "notify",
        }
    }

    pub fn disabled(&self) -> bool {
        match self {
            Self::IfElse { disabled, .. }
            | Self::Wait { disabled, .. }
            | Self::Stop { disabled, .. }
            | Self::ApplyLanguagePreset { disabled, .. }
            | Self::SetLanguageOverride { disabled, .. }
            | Self::ResetLanguageGlobal { disabled, .. }
            | Self::SetOscEnabled { disabled, .. }
            | Self::SendChatbox { disabled, .. }
            | Self::SetCaptureRunning { disabled, .. }
            | Self::CreateConversation { disabled, .. }
            | Self::SetUnitext { disabled, .. }
            | Self::SetGlossarySourceEnabled { disabled, .. }
            | Self::SendOscParameter { disabled, .. }
            | Self::SetVrOverlayVisible { disabled, .. }
            | Self::Notify { disabled, .. } => *disabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationDefinition {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    pub trigger: TriggerConfig,
    #[serde(default)]
    pub blocks: Vec<Block>,
}

fn default_format_version() -> u32 {
    AUTOMATION_FORMAT_VERSION
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationRule {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub enabled: bool,
    pub sort_order: i64,
    pub definition: AutomationDefinition,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationInput {
    pub name: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub definition: AutomationDefinition,
}

fn default_icon() -> String {
    "workflow".into()
}

fn default_color() -> String {
    "blue".into()
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationContext {
    pub trigger_type: TriggerType,
    pub world_name: Option<String>,
    pub previous_world_name: Option<String>,
    pub muted: Option<bool>,
    pub member_count: usize,
    pub capture_running: bool,
    pub osc_enabled: bool,
    pub active_preset_id: Option<String>,
    pub current_hour: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceStatus {
    Matched,
    Executed,
    Skipped,
    Disabled,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockTrace {
    pub block_id: String,
    pub block_type: String,
    pub status: TraceStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Succeeded,
    Skipped,
    Cancelled,
    Failed,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "succeeded" => Self::Succeeded,
            "skipped" => Self::Skipped,
            "cancelled" => Self::Cancelled,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationRunRecord {
    pub id: String,
    pub automation_id: String,
    pub trigger_type: TriggerType,
    pub status: RunStatus,
    pub dry_run: bool,
    pub context: AutomationContext,
    pub trace: Vec<BlockTrace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: String,
}

#[derive(Debug, Clone)]
pub struct AutomationUndoSnapshot {
    pub automation_name: String,
    pub previous_language_session: Option<ActiveLanguageSession>,
    pub previous_osc_enabled: Option<bool>,
    pub previous_unitext_enabled: Option<bool>,
    pub previous_capture_running: Option<bool>,
    pub previous_glossary_config: Option<GlossaryConfig>,
    pub previous_vr_overlay: Option<VrOverlayConfig>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutomationUndoInfo {
    pub automation_name: String,
    pub created_at: String,
}

pub fn validate_input(input: &AutomationInput) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("Automation name cannot be empty".into());
    }
    if name.chars().count() > 80 {
        return Err("Automation name cannot exceed 80 characters".into());
    }
    validate_definition(&input.definition)
}

pub fn validate_definition(definition: &AutomationDefinition) -> Result<(), String> {
    if definition.format_version != AUTOMATION_FORMAT_VERSION {
        return Err(format!(
            "Unsupported automation format version {}",
            definition.format_version
        ));
    }
    if definition.trigger.cooldown_ms > MAX_COOLDOWN_MS {
        return Err(format!("Cooldown cannot exceed {MAX_COOLDOWN_MS} ms"));
    }
    let mut total = 0usize;
    validate_blocks(&definition.blocks, 1, &mut total)
}

fn validate_blocks(blocks: &[Block], depth: usize, total: &mut usize) -> Result<(), String> {
    if depth > MAX_NESTING_DEPTH {
        return Err(format!(
            "Block nesting depth cannot exceed {MAX_NESTING_DEPTH}"
        ));
    }
    for block in blocks {
        *total += 1;
        if *total > MAX_BLOCKS {
            return Err(format!("Automation cannot contain more than {MAX_BLOCKS} blocks"));
        }
        if block.id().trim().is_empty() {
            return Err("Every block must have a non-empty id".into());
        }
        match block {
            Block::IfElse {
                conditions,
                then_blocks,
                else_blocks,
                ..
            } => {
                for cond in conditions {
                    if cond.operator == ConditionOperator::MatchesRegex {
                        let pattern = match &cond.value {
                            ConditionValue::Text(text) => text.as_str(),
                            _ => return Err("Regex condition requires a string pattern".into()),
                        };
                        if pattern.len() > MAX_REGEX_LEN {
                            return Err(format!(
                                "Regex pattern cannot exceed {MAX_REGEX_LEN} bytes"
                            ));
                        }
                        regex::Regex::new(pattern)
                            .map_err(|err| format!("Invalid regex pattern: {err}"))?;
                    }
                }
                validate_blocks(then_blocks, depth + 1, total)?;
                validate_blocks(else_blocks, depth + 1, total)?;
            }
            Block::Wait { seconds, .. } => {
                if !seconds.is_finite() || *seconds < 0.1 || *seconds > MAX_WAIT_SECONDS {
                    return Err(format!(
                        "Wait duration must be between 0.1 and {MAX_WAIT_SECONDS} seconds"
                    ));
                }
            }
            Block::Notify { message, .. } => {
                if message.chars().count() > 280 {
                    return Err("Notification message cannot exceed 280 characters".into());
                }
            }
            Block::SendChatbox { text, .. } => {
                if text.chars().count() > 280 {
                    return Err("Chatbox message cannot exceed 280 characters".into());
                }
            }
            Block::CreateConversation { title_template, .. } => {
                if title_template.chars().count() > 120 {
                    return Err("Conversation title template cannot exceed 120 characters".into());
                }
            }
            Block::SendOscParameter {
                parameter,
                value_type,
                value,
                ..
            } => {
                let param = parameter.trim();
                if param.is_empty() || param.len() > 128 || param.contains("..") {
                    return Err("OSC parameter name must be 1–128 characters without `..`".into());
                }
                if !param
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.'))
                {
                    return Err("OSC parameter name contains invalid characters".into());
                }
                parse_osc_value(*value_type, value)?;
            }
            Block::SetLanguageOverride {
                translation_mode,
                osc_translation_strategy,
                ..
            } => {
                if let Some(mode) = translation_mode
                    && !matches!(mode.as_str(), "disabled" | "manual" | "automatic")
                {
                    return Err(format!("Invalid translation_mode: {mode}"));
                }
                if let Some(strategy) = osc_translation_strategy
                    && !matches!(
                        strategy.as_str(),
                        "preferred_only" | "all_languages" | "round_robin"
                    )
                {
                    return Err(format!("Invalid osc_translation_strategy: {strategy}"));
                }
            }
            Block::Stop { .. }
            | Block::ApplyLanguagePreset { .. }
            | Block::ResetLanguageGlobal { .. }
            | Block::SetOscEnabled { .. }
            | Block::SetCaptureRunning { .. }
            | Block::SetUnitext { .. }
            | Block::SetGlossarySourceEnabled { .. }
            | Block::SetVrOverlayVisible { .. } => {}
        }
    }
    Ok(())
}

pub fn parse_osc_value(value_type: OscValueType, raw: &str) -> Result<rosc::OscType, String> {
    let trimmed = raw.trim();
    match value_type {
        OscValueType::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(rosc::OscType::Bool(true)),
            "false" | "0" => Ok(rosc::OscType::Bool(false)),
            _ => Err(format!("Invalid boolean OSC value `{raw}`")),
        },
        OscValueType::Int => trimmed
            .parse::<i32>()
            .map(rosc::OscType::Int)
            .map_err(|_| format!("Invalid integer OSC value `{raw}`")),
        OscValueType::Float => {
            let parsed = trimmed
                .parse::<f32>()
                .map_err(|_| format!("Invalid float OSC value `{raw}`"))?;
            if !parsed.is_finite() {
                return Err("OSC float value must be finite".into());
            }
            Ok(rosc::OscType::Float(parsed))
        }
    }
}
