use crate::config::{GlossaryConfig, VrOverlayConfig};
use crate::language_session::ActiveLanguageSession;

pub use crate::models::automation::*;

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
