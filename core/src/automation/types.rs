use serde::{Deserialize, Serialize};

use crate::config::GlossaryConfig;
use crate::language_session::ActiveLanguageSession;
use crate::runtime::VrOverlayVisibilityOverride;

pub use crate::models::automation::*;

#[derive(Debug, Clone)]
pub struct AutomationUndoSnapshot {
    pub automation_name: String,
    pub previous_language_session: Option<ActiveLanguageSession>,
    pub previous_osc_enabled: Option<bool>,
    pub previous_unitext_enabled: Option<bool>,
    pub previous_capture_running: Option<bool>,
    pub previous_glossary_config: Option<GlossaryConfig>,
    pub previous_vr_overlay: Option<VrOverlayVisibilityOverride>,
    pub created_at: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AutomationContextOverrides {
    pub trigger_type: Option<TriggerType>,
    pub all_flows: Option<bool>,
    pub world_name: Option<String>,
    pub previous_world_name: Option<String>,
    pub world_region: Option<String>,
    pub instance_access: Option<String>,
    pub member_names: Option<Vec<String>>,
    pub muted: Option<bool>,
    pub member_count: Option<usize>,
    pub active_member_count: Option<usize>,
    pub world_duration_seconds: Option<u64>,
    pub vrchat_running: Option<bool>,
    pub capture_running: Option<bool>,
    pub osc_enabled: Option<bool>,
    pub unitext_enabled: Option<bool>,
    pub vr_overlay_headset_visible: Option<bool>,
    pub vr_overlay_wrist_visible: Option<bool>,
    pub active_preset_id: Option<String>,
    pub language_session_kind: Option<String>,
    pub translation_mode: Option<String>,
    pub last_detected_language: Option<String>,
    pub current_hour: Option<u32>,
    pub day_of_week: Option<String>,
}

impl AutomationContextOverrides {
    pub(crate) fn apply_to(
        self,
        base: AutomationContext,
        effective_trigger: TriggerType,
    ) -> AutomationContext {
        AutomationContext {
            trigger_type: effective_trigger,
            world_name: self.world_name.or(base.world_name),
            previous_world_name: self.previous_world_name.or(base.previous_world_name),
            world_region: self.world_region.or(base.world_region),
            instance_access: self.instance_access.or(base.instance_access),
            member_names: self.member_names.unwrap_or(base.member_names),
            muted: self.muted.or(base.muted),
            member_count: self.member_count.unwrap_or(base.member_count),
            active_member_count: self.active_member_count.unwrap_or(base.active_member_count),
            world_duration_seconds: self
                .world_duration_seconds
                .unwrap_or(base.world_duration_seconds),
            vrchat_running: self.vrchat_running.unwrap_or(base.vrchat_running),
            capture_running: self.capture_running.unwrap_or(base.capture_running),
            osc_enabled: self.osc_enabled.unwrap_or(base.osc_enabled),
            unitext_enabled: self.unitext_enabled.unwrap_or(base.unitext_enabled),
            vr_overlay_headset_visible: self
                .vr_overlay_headset_visible
                .unwrap_or(base.vr_overlay_headset_visible),
            vr_overlay_wrist_visible: self
                .vr_overlay_wrist_visible
                .unwrap_or(base.vr_overlay_wrist_visible),
            active_preset_id: self.active_preset_id.or(base.active_preset_id),
            language_session_kind: self
                .language_session_kind
                .unwrap_or(base.language_session_kind),
            translation_mode: self.translation_mode.unwrap_or(base.translation_mode),
            last_detected_language: self.last_detected_language.or(base.last_detected_language),
            current_hour: self.current_hour.unwrap_or(base.current_hour),
            day_of_week: self.day_of_week.unwrap_or(base.day_of_week),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AutomationListSnapshot {
    pub automations: Vec<AutomationRule>,
    pub paused: bool,
    pub undo: Option<AutomationUndoInfo>,
    pub context: AutomationContext,
}
