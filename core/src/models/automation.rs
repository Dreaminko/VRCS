use serde::{Deserialize, Serialize};

pub const AUTOMATION_FORMAT_VERSION: u32 = 1;
pub const MAX_FLOWS: usize = 16;
pub const MAX_BLOCKS: usize = 128;
pub const MAX_NESTING_DEPTH: usize = 5;
pub const MAX_REGEX_LEN: usize = 256;
pub const MAX_COOLDOWN_MS: u64 = 300_000;
pub const MAX_WAIT_SECONDS: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TriggerType {
    #[serde(rename = "condition.matched")]
    ConditionMatched,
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
            Self::ConditionMatched => "condition.matched",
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
    #[serde(default = "default_trigger_combinator")]
    pub combinator: ConditionCombinator,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
}

fn default_cooldown_ms() -> u64 {
    1500
}

fn default_trigger_combinator() -> ConditionCombinator {
    ConditionCombinator::All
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
    WorldRegion,
    InstanceAccess,
    MemberNames,
    MemberCount,
    ActiveMemberCount,
    WorldDurationSeconds,
    Muted,
    VrchatRunning,
    CaptureRunning,
    OscEnabled,
    UnitextEnabled,
    VrOverlayHeadsetVisible,
    VrOverlayWristVisible,
    ActivePresetId,
    LanguageSessionKind,
    TranslationMode,
    LastDetectedLanguage,
    CurrentHour,
    DayOfWeek,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionOperator {
    Contains,
    NotContains,
    ContainsAny,
    NotContainsAny,
    Equals,
    NotEquals,
    StartsWith,
    EndsWith,
    MatchesRegex,
    IsEmpty,
    IsNotEmpty,
    InList,
    NotInList,
    Gt,
    Gte,
    Lt,
    Lte,
    Between,
    IsTrue,
    IsFalse,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConditionValue {
    Bool(bool),
    Number(f64),
    Range([f64; 2]),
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyChannel {
    #[default]
    InApp,
    System,
    Both,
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
        #[serde(default)]
        title: String,
        message: String,
        #[serde(default)]
        tone: NotifyTone,
        #[serde(default)]
        channel: NotifyChannel,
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
pub struct AutomationFlow {
    pub id: String,
    pub trigger: TriggerConfig,
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomationDefinition {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    pub trigger: TriggerConfig,
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flows: Option<Vec<AutomationFlow>>,
    #[serde(default)]
    pub notify_on_success: bool,
}

impl AutomationDefinition {
    pub fn effective_flows(&self) -> Vec<AutomationFlow> {
        if let Some(flows) = &self.flows {
            return flows.clone();
        }
        vec![AutomationFlow {
            id: "main".into(),
            trigger: self.trigger.clone(),
            blocks: self.blocks.clone(),
            x: 48.0,
            y: 48.0,
            disabled: false,
        }]
    }

    pub fn has_enabled_trigger(&self, trigger_type: TriggerType) -> bool {
        self.effective_flows()
            .into_iter()
            .any(|flow| !flow.disabled && flow.trigger.trigger_type == trigger_type)
    }

    pub fn primary_trigger_type(&self) -> TriggerType {
        self.flows
            .as_deref()
            .and_then(|flows| flows.first())
            .map(|flow| flow.trigger.trigger_type)
            .unwrap_or(self.trigger.trigger_type)
    }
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

impl AutomationRule {
    pub fn from_draft(id: String, draft: AutomationInput) -> Self {
        Self {
            id,
            name: draft.name,
            icon: draft.icon,
            color: draft.color,
            enabled: draft.enabled,
            sort_order: 0,
            definition: draft.definition,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub world_region: Option<String>,
    #[serde(default)]
    pub instance_access: Option<String>,
    #[serde(default)]
    pub member_names: Vec<String>,
    pub muted: Option<bool>,
    pub member_count: usize,
    #[serde(default)]
    pub active_member_count: usize,
    #[serde(default)]
    pub world_duration_seconds: u64,
    #[serde(default)]
    pub vrchat_running: bool,
    pub capture_running: bool,
    pub osc_enabled: bool,
    #[serde(default)]
    pub unitext_enabled: bool,
    #[serde(default)]
    pub vr_overlay_headset_visible: bool,
    #[serde(default)]
    pub vr_overlay_wrist_visible: bool,
    pub active_preset_id: Option<String>,
    #[serde(default = "default_session_kind")]
    pub language_session_kind: String,
    #[serde(default = "default_translation_mode")]
    pub translation_mode: String,
    #[serde(default)]
    pub last_detected_language: Option<String>,
    pub current_hour: u32,
    #[serde(default = "default_day_of_week")]
    pub day_of_week: String,
}

fn default_session_kind() -> String {
    "global".into()
}

fn default_translation_mode() -> String {
    "disabled".into()
}

fn default_day_of_week() -> String {
    "mon".into()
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
    let flows = definition.effective_flows();
    if flows.len() > MAX_FLOWS {
        return Err(format!(
            "Automation cannot contain more than {MAX_FLOWS} flows"
        ));
    }
    let mut seen_flow_ids = std::collections::HashSet::new();
    let mut total = 0usize;
    for flow in &flows {
        let fid = flow.id.trim();
        if fid.is_empty() {
            return Err("Every flow must have a non-empty id".into());
        }
        if !seen_flow_ids.insert(fid.to_owned()) {
            return Err(format!("Duplicate flow id `{fid}`"));
        }
        if !flow.x.is_finite() || !flow.y.is_finite() {
            return Err("Flow coordinates must be finite numbers".into());
        }
        if flow.trigger.cooldown_ms > MAX_COOLDOWN_MS {
            return Err(format!("Cooldown cannot exceed {MAX_COOLDOWN_MS} ms"));
        }
        validate_conditions(&flow.trigger.conditions)?;
        validate_blocks(&flow.blocks, 1, &mut total)?;
    }
    Ok(())
}

fn validate_conditions(conditions: &[Condition]) -> Result<(), String> {
    for cond in conditions {
        if cond.operator == ConditionOperator::MatchesRegex {
            let pattern = match &cond.value {
                ConditionValue::Text(text) => text.as_str(),
                _ => return Err("Regex condition requires a string pattern".into()),
            };
            if pattern.len() > MAX_REGEX_LEN {
                return Err(format!("Regex pattern cannot exceed {MAX_REGEX_LEN} bytes"));
            }
            regex::Regex::new(pattern).map_err(|err| format!("Invalid regex pattern: {err}"))?;
        } else if cond.operator == ConditionOperator::Between
            && let ConditionValue::Range([a, b]) = cond.value
            && (!a.is_finite() || !b.is_finite())
        {
            return Err("Between condition bounds must be finite numbers".into());
        }
    }
    Ok(())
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
            return Err(format!(
                "Automation cannot contain more than {MAX_BLOCKS} blocks"
            ));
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
                validate_conditions(conditions)?;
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
            Block::Notify { title, message, .. } => {
                if title.chars().count() > 120 {
                    return Err("Notification title cannot exceed 120 characters".into());
                }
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
