use serde::{Deserialize, Serialize};

use super::{AppConfig, GlossarySource};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FeatureConfig {
    pub glossary: bool,
    pub learning: bool,
    pub automation: bool,
    pub anki: bool,
    pub vrcx: bool,
    pub ocr: bool,
    pub visual_question_answering: bool,
    pub vr_overlay: bool,
    pub osc_inbound: bool,
    pub unitext: bool,
    pub external_api: bool,
    pub mcp: bool,
    pub lan_server: bool,
    pub lan_display: bool,
}

impl Default for FeatureConfig {
    fn default() -> Self {
        Self {
            glossary: true,
            learning: true,
            automation: true,
            anki: true,
            vrcx: true,
            ocr: true,
            visual_question_answering: false,
            vr_overlay: true,
            osc_inbound: true,
            unitext: true,
            external_api: true,
            mcp: true,
            lan_server: true,
            lan_display: true,
        }
    }
}

#[derive(Clone, Copy)]
pub enum FeatureKey {
    Glossary,
    Learning,
    Automation,
    Anki,
    Vrcx,
    Ocr,
    VisualQuestionAnswering,
    VrOverlay,
    OscInbound,
    Unitext,
    ExternalApi,
    Mcp,
    LanServer,
    LanDisplay,
}

impl FeatureKey {
    pub fn name(self) -> &'static str {
        match self {
            Self::Glossary => "glossary",
            Self::Learning => "learning",
            Self::Automation => "automation",
            Self::Anki => "anki",
            Self::Vrcx => "vrcx",
            Self::Ocr => "ocr",
            Self::VisualQuestionAnswering => "visual_question_answering",
            Self::VrOverlay => "vr_overlay",
            Self::OscInbound => "osc_inbound",
            Self::Unitext => "unitext",
            Self::ExternalApi => "external_api",
            Self::Mcp => "mcp",
            Self::LanServer => "lan_server",
            Self::LanDisplay => "lan_display",
        }
    }

    pub fn enabled(self, features: &FeatureConfig) -> bool {
        match self {
            Self::Glossary => features.glossary,
            Self::Learning => features.learning,
            Self::Automation => features.automation,
            Self::Anki => features.anki,
            Self::Vrcx => features.vrcx,
            Self::Ocr => features.ocr,
            Self::VisualQuestionAnswering => features.visual_question_answering,
            Self::VrOverlay => features.vr_overlay,
            Self::OscInbound => features.osc_inbound,
            Self::Unitext => features.unitext,
            Self::ExternalApi => features.external_api,
            Self::Mcp => features.mcp,
            Self::LanServer => features.lan_server,
            Self::LanDisplay => features.lan_display,
        }
    }
}

/// Apply module availability without changing the user's stored preferences.
pub fn apply_feature_gates(config: &AppConfig) -> AppConfig {
    let mut effective = config.clone();
    effective.resolve_model_assignments();
    let features = &config.features;
    if !features.glossary {
        effective.glossary.asr_enabled = false;
        effective.glossary.llm_enabled = false;
        for source in &mut effective.glossary.sources {
            match source {
                GlossarySource::Local { enabled, .. }
                | GlossarySource::Subscription { enabled, .. } => *enabled = false,
            }
        }
    }
    effective.dictionary.selection_lookup_enabled &= features.learning;
    effective.anki.enabled &= features.anki;
    effective.vrchat_chatbox.enabled &= config.audio.output.player_audio.enabled;
    if !config.audio.output.player_audio.enabled && effective.audio.output.mode == "vrchat_players"
    {
        effective.audio.output.mode = "disabled".into();
    }
    effective.osc.mute_sync_enabled &= effective.osc.enabled;
    effective.osc.inbound.enabled &= features.osc_inbound;
    effective.unitext.enabled &= features.unitext;
    effective.unitext.mute_sync_enabled &= effective.unitext.enabled;
    effective.vrcx.enabled &= features.vrcx;
    effective.external_api.enabled &= features.external_api;
    effective.mcp.enabled &= features.mcp;
    effective.lan_server.enabled &= features.lan_server;
    effective.lan_display.enabled &= features.lan_display;
    if !effective.lan_display.require_auth {
        effective.lan_display.permissions.allow_chatbox_send = false;
        effective.lan_display.permissions.allow_translation_control = false;
    }
    effective.vr_overlay.enabled &= features.vr_overlay;
    effective.ocr.enabled &= features.ocr && features.vr_overlay && config.ocr.master_enabled;
    effective.ocr.desktop_enabled &= features.ocr && config.ocr.master_enabled;
    effective.vision.enabled &= features.visual_question_answering;
    effective.vision.vr_enabled &= features.vr_overlay;
    effective
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_capture_master_gates_both_consumers_without_changing_preferences() {
        let mut config = AppConfig::default();
        config.audio.output.mode = "vrchat_players".into();
        config.audio.output.player_audio.pagefile_drive = "D:".into();
        config.audio.output.player_audio.max_players = 3;
        config.vrchat_chatbox.enabled = true;
        let stored = config.clone();

        let effective = apply_feature_gates(&config);
        assert!(!effective.vrchat_chatbox.enabled);
        let mut expected_audio = config.audio.clone();
        expected_audio.output.mode = "disabled".into();
        assert_eq!(effective.audio, expected_audio);
        assert_eq!(config, stored);

        config.audio.output.player_audio.enabled = true;
        let effective = apply_feature_gates(&config);
        assert!(effective.vrchat_chatbox.enabled);
        assert_eq!(effective.audio, config.audio);
    }

    #[test]
    fn network_capture_master_preserves_loopback_and_microphone_settings() {
        for mode in ["system", "vrchat", "disabled"] {
            let mut config = AppConfig::default();
            config.audio.output.mode = mode.into();
            config.audio.microphone.mode = "device".into();
            config.audio.microphone.device_id = Some(7);
            config.vrchat_chatbox.enabled = true;
            let effective = apply_feature_gates(&config);
            assert!(!effective.vrchat_chatbox.enabled);
            assert_eq!(effective.audio, config.audio);
        }
    }

    #[test]
    fn osc_master_switch_gates_mute_sync_without_changing_preferences() {
        let mut config = AppConfig::default();
        for enabled in [false, true] {
            for mute_sync in [false, true] {
                config.osc.enabled = enabled;
                config.osc.mute_sync_enabled = mute_sync;
                let effective = apply_feature_gates(&config);
                assert_eq!(effective.osc.enabled, enabled);
                assert_eq!(effective.osc.mute_sync_enabled, enabled && mute_sync);
                assert_eq!(config.osc.enabled, enabled);
                assert_eq!(config.osc.mute_sync_enabled, mute_sync);
            }
        }
    }

    #[test]
    fn ocr_master_switch_gates_both_modes_without_changing_preferences() {
        let mut config = AppConfig::default();
        config.ocr.enabled = true;
        config.ocr.desktop_enabled = true;
        config.features.visual_question_answering = true;
        config.vision.enabled = true;
        config.ocr.master_enabled = false;

        let effective = apply_feature_gates(&config);
        assert!(!effective.ocr.enabled);
        assert!(!effective.ocr.desktop_enabled);
        assert!(effective.vision.enabled);
        assert!(config.ocr.enabled);
        assert!(config.ocr.desktop_enabled);

        config.ocr.master_enabled = true;
        config.ocr.enabled = false;
        let effective = apply_feature_gates(&config);
        assert!(!effective.ocr.enabled);
        assert!(effective.ocr.desktop_enabled);

        config.ocr.enabled = true;
        config.ocr.desktop_enabled = false;
        let effective = apply_feature_gates(&config);
        assert!(effective.ocr.enabled);
        assert!(!effective.ocr.desktop_enabled);

        config.features.ocr = false;
        assert!(!apply_feature_gates(&config).ocr.enabled);
        config.features.ocr = true;
        config.features.vr_overlay = false;
        config.ocr.desktop_enabled = true;
        let effective = apply_feature_gates(&config);
        assert!(!effective.ocr.enabled);
        assert!(effective.ocr.desktop_enabled);
    }

    #[test]
    fn vision_common_master_and_mode_preferences_are_independent() {
        let mut config = AppConfig::default();
        config.features.visual_question_answering = true;
        config.vision.enabled = true;
        config.vision.desktop_enabled = true;
        config.vision.vr_enabled = false;
        let effective = apply_feature_gates(&config);
        assert!(effective.vision.enabled);
        assert!(effective.vision.desktop_enabled);
        assert!(!effective.vision.vr_enabled);
        config.features.vr_overlay = false;
        config.vision.vr_enabled = true;
        let effective = apply_feature_gates(&config);
        assert!(effective.vision.enabled);
        assert!(effective.vision.desktop_enabled);
        assert!(!effective.vision.vr_enabled);
        assert!(config.vision.vr_enabled);
        config.vision.enabled = false;
        assert!(!apply_feature_gates(&config).vision.enabled);
        assert!(config.vision.desktop_enabled);
        assert!(config.vision.vr_enabled);
    }

    #[test]
    fn vision_gate_is_independent_of_ocr_and_preserves_preferences() {
        let mut config = AppConfig::default();
        config.vision.enabled = true;
        assert!(!apply_feature_gates(&config).vision.enabled);
        config.features.visual_question_answering = true;
        config.features.ocr = false;
        config.vr_overlay.enabled = false;
        assert!(apply_feature_gates(&config).vision.enabled);
        config.features.vr_overlay = false;
        let effective = apply_feature_gates(&config);
        assert!(effective.vision.enabled);
        assert!(!effective.vision.vr_enabled);
        assert!(config.vision.vr_enabled);
        assert!(config.vision.enabled);
        assert_eq!(
            FeatureKey::VisualQuestionAnswering.name(),
            "visual_question_answering"
        );
        assert!(FeatureKey::VisualQuestionAnswering.enabled(&config.features));
    }

    #[test]
    fn osc_inbound_and_unitext_feature_gates_preserve_preferences() {
        let mut config = AppConfig::default();
        config.osc.inbound.enabled = true;
        config.unitext.enabled = true;
        config.unitext.mute_sync_enabled = true;

        assert!(FeatureKey::OscInbound.enabled(&config.features));
        assert!(FeatureKey::Unitext.enabled(&config.features));
        assert_eq!(FeatureKey::OscInbound.name(), "osc_inbound");
        assert_eq!(FeatureKey::Unitext.name(), "unitext");

        let effective = apply_feature_gates(&config);
        assert!(effective.osc.inbound.enabled);
        assert!(effective.unitext.enabled);
        assert!(effective.unitext.mute_sync_enabled);

        config.features.osc_inbound = false;
        config.features.unitext = false;
        let effective = apply_feature_gates(&config);
        assert!(!effective.osc.inbound.enabled);
        assert!(!effective.unitext.enabled);
        assert!(!effective.unitext.mute_sync_enabled);
        assert!(config.osc.inbound.enabled);
        assert!(config.unitext.enabled);
        assert!(config.unitext.mute_sync_enabled);
    }

    #[test]
    fn lan_display_gate_and_unauthenticated_read_only_projection_preserve_preferences() {
        let mut config = AppConfig::default();
        config.lan_display.enabled = true;
        config.lan_display.require_auth = false;
        assert!(FeatureKey::LanDisplay.enabled(&config.features));
        assert_eq!(FeatureKey::LanDisplay.name(), "lan_display");

        let effective = apply_feature_gates(&config);
        assert!(effective.lan_display.enabled);
        assert!(!effective.lan_display.permissions.allow_chatbox_send);
        assert!(!effective.lan_display.permissions.allow_translation_control);
        assert!(config.lan_display.permissions.allow_chatbox_send);
        assert!(config.lan_display.permissions.allow_translation_control);

        config.features.lan_display = false;
        config.lan_display.require_auth = true;
        let effective = apply_feature_gates(&config);
        assert!(!effective.lan_display.enabled);
        assert!(effective.lan_display.permissions.allow_chatbox_send);
        assert!(config.lan_display.enabled);
    }
}
