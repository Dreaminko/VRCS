use serde::{Deserialize, Serialize};

use super::{
    AnkiConfig, AsrConfig, AudioConfig, DictionaryConfig, ExternalApiConfig, FeatureConfig,
    GlossaryConfig, LanDisplayConfig, LanServerConfig, LanguagePreset, LocalInferenceConfig,
    McpConfig, OscConfig, RubyConfig, ServerConfig, StorageConfig, TranslationConfig,
    UniTextConfig, VadConfig, VrOcrConfig, VrOverlayConfig, VrchatChatboxConfig,
    VrchatContextConfig, VrcxConfig,
};

pub const SCHEMA_VERSION: u32 = 57;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub features: FeatureConfig,
    #[serde(default)]
    pub model_defaults: super::ModelDefaultsConfig,
    #[serde(default)]
    pub learning_ai: super::LearningAiConfig,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub storage: StorageConfig,
    #[serde(default)]
    pub conversation_titles: super::ConversationTitleConfig,
    #[serde(default)]
    pub audio: AudioConfig,
    #[serde(default)]
    pub vrchat_chatbox: VrchatChatboxConfig,
    #[serde(default)]
    pub vrchat_context: VrchatContextConfig,
    #[serde(default)]
    pub vrchat_player_id: String,
    #[serde(default)]
    pub vad: VadConfig,
    #[serde(default)]
    pub asr: AsrConfig,
    #[serde(default)]
    pub dictionary: DictionaryConfig,
    #[serde(default)]
    pub glossary: GlossaryConfig,
    #[serde(default)]
    pub translation: TranslationConfig,
    #[serde(default)]
    pub local_inference: LocalInferenceConfig,
    #[serde(default)]
    pub local_translation: super::LocalTranslationConfig,
    #[serde(default)]
    pub mcp: McpConfig,
    #[serde(default)]
    pub lan_server: LanServerConfig,
    #[serde(default)]
    pub lan_display: LanDisplayConfig,
    #[serde(default)]
    pub language_presets: Vec<LanguagePreset>,
    #[serde(default)]
    pub osc: OscConfig,
    #[serde(default)]
    pub unitext: UniTextConfig,
    #[serde(default)]
    pub anki: AnkiConfig,
    #[serde(default)]
    pub external_api: ExternalApiConfig,
    #[serde(default)]
    pub vrcx: VrcxConfig,
    #[serde(default)]
    pub vr_overlay: VrOverlayConfig,
    #[serde(default)]
    pub ocr: VrOcrConfig,
    #[serde(default)]
    pub vision: super::ocr::VisionConfig,
    #[serde(default)]
    pub ruby: RubyConfig,
}

fn schema_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut config = Self {
            schema_version: SCHEMA_VERSION,
            features: FeatureConfig::default(),
            model_defaults: super::ModelDefaultsConfig::default(),
            learning_ai: super::LearningAiConfig::default(),
            server: ServerConfig::default(),
            storage: StorageConfig::default(),
            conversation_titles: super::ConversationTitleConfig::default(),
            audio: AudioConfig::default(),
            vrchat_chatbox: VrchatChatboxConfig::default(),
            vrchat_context: VrchatContextConfig::default(),
            vrchat_player_id: String::new(),
            vad: VadConfig::default(),
            asr: AsrConfig::default(),
            dictionary: DictionaryConfig::default(),
            glossary: GlossaryConfig::default(),
            translation: TranslationConfig::default(),
            local_inference: LocalInferenceConfig::default(),
            local_translation: super::LocalTranslationConfig::default(),
            mcp: McpConfig::default(),
            lan_server: LanServerConfig::default(),
            lan_display: LanDisplayConfig::default(),
            language_presets: Vec::new(),
            osc: OscConfig::default(),
            unitext: UniTextConfig::default(),
            anki: AnkiConfig::default(),
            external_api: ExternalApiConfig::default(),
            vrcx: VrcxConfig::default(),
            vr_overlay: VrOverlayConfig::default(),
            vision: super::ocr::VisionConfig::default(),
            ruby: RubyConfig::default(),
            ocr: VrOcrConfig {
                wrist: Some(super::VrOcrWristConfig::default()),
                ..Default::default()
            },
        };
        config.resolve_model_assignments();
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GlossarySource;

    #[test]
    fn missing_model_download_source_defaults_to_auto() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value["storage"]
            .as_object_mut()
            .unwrap()
            .remove("model_download_source");
        let config: AppConfig = serde_json::from_value(value).unwrap();
        let saved = serde_json::to_value(config).unwrap();
        assert_eq!(saved["storage"]["model_download_source"], "auto");
    }

    #[test]
    fn model_download_source_round_trips_and_rejects_unknown_sources() {
        for source in ["auto", "official", "mirror"] {
            let mut value = serde_json::to_value(AppConfig::default()).unwrap();
            value["storage"]["model_download_source"] = source.into();
            let config: AppConfig = serde_json::from_value(value).unwrap();
            assert_eq!(
                serde_json::to_value(config).unwrap()["storage"]["model_download_source"],
                source
            );
        }
        let mut legacy = serde_json::to_value(AppConfig::default()).unwrap();
        legacy["storage"]["model_download_source"] = "modelscope".into();
        let config: AppConfig = serde_json::from_value(legacy).unwrap();
        assert_eq!(
            serde_json::to_value(config).unwrap()["storage"]["model_download_source"],
            "mirror"
        );
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value["storage"]["model_download_source"] = "unknown".into();
        assert!(serde_json::from_value::<AppConfig>(value).is_err());
    }

    #[test]
    fn default_config_json_contract_is_stable() {
        let value = serde_json::to_value(AppConfig::default()).unwrap();
        assert_keys(
            &value,
            [
                "anki",
                "asr",
                "audio",
                "conversation_titles",
                "dictionary",
                "external_api",
                "features",
                "glossary",
                "lan_display",
                "lan_server",
                "language_presets",
                "learning_ai",
                "local_inference",
                "local_translation",
                "mcp",
                "model_defaults",
                "ocr",
                "osc",
                "ruby",
                "schema_version",
                "server",
                "storage",
                "translation",
                "unitext",
                "vad",
                "vision",
                "vr_overlay",
                "vrchat_chatbox",
                "vrchat_context",
                "vrchat_player_id",
                "vrcx",
            ],
        );
        assert_keys(&value["server"], ["host", "port"]);
        assert_keys(&value["vrchat_chatbox"], ["enabled"]);
        assert_keys(
            &value["vrchat_context"],
            [
                "include_in_asr_context",
                "include_in_translation_context",
                "include_world_name",
            ],
        );
        assert_keys(
            &value["storage"],
            [
                "database_path",
                "model_directory",
                "model_download_source",
                "subtitle_history_max_bytes",
            ],
        );
        assert_keys(&value["audio"], ["microphone", "output", "sample_rate"]);
        assert_keys(
            &value["audio"]["output"],
            [
                "device_id",
                "mode",
                "player_audio",
                "trigger_threshold_dbfs",
            ],
        );
        assert_keys(
            &value["audio"]["output"]["player_audio"],
            [
                "enabled",
                "enhanced_capture_mode",
                "max_players",
                "max_visible_players",
                "opus_library_path",
                "pagefile_drive",
                "proximity",
                "selected_user_names",
                "source_mode",
                "source_overrides",
                "view_priority",
            ],
        );
        assert_keys(
            &value["audio"]["output"]["player_audio"]["proximity"],
            ["enabled", "radius_m"],
        );
        assert_keys(
            &value["audio"]["output"]["player_audio"]["view_priority"],
            ["enabled", "horizontal_fov_deg"],
        );
        assert_keys(
            &value["audio"]["microphone"],
            ["device_id", "mode", "trigger_threshold_dbfs"],
        );
        assert_keys(
            &value["vad"],
            ["endpointing", "max_speech_seconds", "silence_seconds"],
        );
        assert_keys(
            &value["asr"],
            [
                "active_profile_id",
                "api_profiles",
                "backend",
                "managed_qwen",
                "microphone_languages",
                "service_settings",
                "speaker_languages",
            ],
        );
        assert_keys(&value["asr"]["managed_qwen"], ["device", "package_id"]);
        assert_keys(
            &value["asr"]["service_settings"]["qwen_realtime"],
            ["context", "model"],
        );
        assert_keys(
            &value["asr"]["service_settings"]["fun_asr_realtime"],
            ["context", "model"],
        );
        assert_keys(
            &value["asr"]["service_settings"]["openai_realtime"],
            ["context", "model"],
        );
        assert_keys(
            &value["asr"]["service_settings"]["groq_transcription"],
            ["context", "model"],
        );
        assert_keys(&value["dictionary"], ["selection_lookup_enabled"]);
        assert_keys(
            &value["glossary"],
            ["asr_enabled", "llm_enabled", "sources"],
        );
        assert_keys(
            &value["translation"],
            [
                "microphone_targets",
                "mode",
                "model_selection",
                "prompt",
                "speaker_targets",
            ],
        );
        assert_keys(&value["local_inference"], ["gpu_preference"]);
        assert_keys(&value["local_translation"], ["device"]);
        assert_keys(
            &value["translation"]["speaker_targets"][0],
            [
                "backend",
                "model",
                "profile_id",
                "target_language",
                "thinking_enabled",
                "use_default_model",
            ],
        );
        assert_keys(
            &value["translation"]["prompt"],
            [
                "cache_optimization_enabled",
                "context_enabled",
                "include_chatbox",
                "include_microphone",
                "include_speaker",
                "max_chars",
                "max_messages",
                "system_prompt",
            ],
        );
        assert_keys(
            &value["osc"],
            [
                "chunk_interval_seconds",
                "custom_format",
                "enabled",
                "inbound",
                "message_format",
                "mute_sync_enabled",
                "overflow_policy",
                "port",
                "preserve_original_text",
                "translation_strategy",
            ],
        );
        assert_keys(
            &value["osc"]["inbound"],
            [
                "enabled",
                "forward_unmatched",
                "intercept_chatbox_input",
                "port",
            ],
        );
        assert_keys(
            &value["unitext"],
            [
                "clear_after_seconds",
                "enabled",
                "include_microphone",
                "include_speaker",
                "interval_ms",
                "mute_sync_enabled",
                "port",
                "preserve_original_text",
                "show_player_id",
                "tier",
            ],
        );
        assert_keys(
            &value["anki"],
            [
                "back_field",
                "deck",
                "enabled",
                "front_field",
                "model",
                "port",
            ],
        );
        assert_keys(
            &value["external_api"],
            ["enabled", "host", "port", "require_token"],
        );
        assert_keys(
            &value["mcp"],
            ["enabled", "host", "permissions", "port", "require_token"],
        );
        assert_keys(
            &value["lan_server"],
            [
                "allow_private_networks_only",
                "enabled",
                "exports",
                "host",
                "mdns_enabled",
                "node_name",
                "port",
            ],
        );
        assert_keys(
            &value["lan_server"]["exports"],
            ["asr_qwen", "llm_llama", "translation_plamo"],
        );
        assert_keys(
            &value["lan_display"],
            [
                "allow_private_networks_only",
                "enabled",
                "history_limit",
                "host",
                "include_chatbox",
                "include_microphone",
                "include_speaker",
                "permissions",
                "port",
                "require_auth",
                "show_partials",
                "show_translation_partials",
            ],
        );
        assert_keys(
            &value["lan_display"]["permissions"],
            ["allow_chatbox_send", "allow_translation_control"],
        );
        assert_keys(
            &value["mcp"]["permissions"],
            [
                "allow_automation_write",
                "allow_chatbox_send",
                "allow_learning_write",
                "allow_read",
                "allow_runtime_control",
                "allow_settings_write",
            ],
        );
        assert_keys(
            &value["vr_overlay"],
            [
                "backend",
                "enabled",
                "headset",
                "translation_display",
                "wrist",
                "wrist_menu",
            ],
        );
        assert_keys(
            &value["vr_overlay"]["headset"],
            [
                "background_opacity",
                "display_seconds",
                "distance_m",
                "enabled",
                "fade_seconds",
                "font_size_px",
                "include_chatbox",
                "include_microphone",
                "include_speaker",
                "lines_per_language",
                "offset_x_m",
                "offset_y_m",
                "opacity",
                "pitch_deg",
                "roll_deg",
                "show_partials",
                "show_translation_partials",
                "vr_drag_edit_enabled",
                "width_m",
                "yaw_deg",
            ],
        );
        assert_keys(
            &value["vr_overlay"]["wrist"],
            [
                "anchor_mode",
                "background_opacity",
                "dominant_hand",
                "enabled",
                "follow_view",
                "font_size_px",
                "hand",
                "idle_hide_seconds",
                "include_chatbox",
                "include_microphone",
                "include_speaker",
                "max_entries",
                "offset_x_m",
                "offset_y_m",
                "offset_z_m",
                "opacity",
                "pitch_deg",
                "roll_deg",
                "show_partials",
                "show_translation_partials",
                "width_m",
                "yaw_deg",
            ],
        );
        assert_keys(
            &value["vr_overlay"]["wrist_menu"],
            [
                "enabled",
                "hand",
                "items",
                "offset_x_m",
                "offset_y_m",
                "offset_z_m",
                "opacity",
                "pitch_deg",
                "roll_deg",
                "width_m",
                "yaw_deg",
            ],
        );
        assert_keys(
            &value["vrcx"],
            [
                "enabled",
                "include_in_asr_context",
                "include_in_llm_context",
                "port",
            ],
        );
        assert_keys(
            &value["vision"],
            [
                "answer_language",
                "asr_finalize_timeout_ms",
                "desktop_enabled",
                "desktop_shortcut",
                "display_mode",
                "display_seconds",
                "enabled",
                "image_max_bytes",
                "image_max_edge",
                "max_capture_seconds",
                "max_output_tokens",
                "model",
                "profile_id",
                "request_timeout_seconds",
                "system_prompt",
                "thinking_enabled",
                "use_default_model",
                "vr_enabled",
                "wrist",
            ],
        );
        assert_eq!(value["vision"]["display_mode"], "world");
        assert_eq!(value["vision"]["answer_language"], "zh-Hans");
        assert_eq!(value["vision"]["vr_enabled"], true);
        assert_eq!(value["vision"]["desktop_enabled"], false);
        assert_eq!(value["vision"]["desktop_shortcut"], "Ctrl+Alt+V");
        assert_eq!(value["vision"]["image_max_edge"], 2048);
        assert_eq!(value["vision"]["image_max_bytes"], 4_194_304);
        assert_eq!(value["vision"]["wrist"], value["ocr"]["wrist"]);
        assert_keys(
            &value["ruby"],
            ["enabled", "font_scale", "languages", "surfaces"],
        );
        assert_keys(
            &value["ruby"]["surfaces"],
            [
                "anki_export",
                "compact",
                "desktop",
                "lan_display",
                "vr_headset",
                "vr_panel",
            ],
        );
        assert_keys(&value["ruby"]["languages"], ["ja"]);
        assert_keys(&value["ruby"]["languages"]["ja"], ["enabled", "script"]);
        assert_eq!(value["ruby"]["enabled"], false);
        assert_eq!(value["ruby"]["languages"]["ja"]["script"], "hiragana");
        assert_eq!(value["ruby"]["surfaces"]["anki_export"], "back_only");
        assert_eq!(value["schema_version"], SCHEMA_VERSION);

        let round_trip: AppConfig = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip, AppConfig::default());
    }

    #[test]
    fn vr_overlay_nested_defaults_are_complete_and_unknown_fields_are_rejected() {
        let config: VrOverlayConfig = serde_json::from_value(serde_json::json!({
            "enabled": true,
            "headset": {"enabled": false},
            "wrist": {"hand": "right"}
        }))
        .unwrap();

        assert!(config.enabled);
        assert_eq!(config.translation_display, "all_languages");
        assert!(!config.headset.enabled);
        assert_eq!(config.headset.distance_m, 1.2);
        assert_eq!(config.wrist.hand, "right");
        assert_eq!(config.wrist.max_entries, 5);

        assert!(
            serde_json::from_value::<VrOverlayConfig>(serde_json::json!({
                "headset": {"unknown": true}
            }))
            .is_err()
        );
    }

    #[test]
    fn glossary_consumer_switches_default_to_enabled_when_omitted() {
        let glossary: GlossaryConfig = serde_json::from_value(serde_json::json!({
            "sources": []
        }))
        .unwrap();

        assert!(glossary.llm_enabled);
        assert!(glossary.asr_enabled);
    }

    #[test]
    fn glossary_sources_use_the_tagged_json_contract() {
        let glossary = GlossaryConfig {
            sources: vec![
                GlossarySource::Local {
                    id: "local-one".into(),
                    name: "Names".into(),
                    enabled: true,
                },
                GlossarySource::Subscription {
                    id: "remote-one".into(),
                    url: "https://example.com/glossary.json".into(),
                    display_name: None,
                    enabled: false,
                },
            ],
            ..Default::default()
        };

        let value = serde_json::to_value(&glossary).unwrap();

        assert_eq!(
            value["sources"],
            serde_json::json!([
                {
                    "id": "local-one",
                    "type": "local",
                    "name": "Names",
                    "enabled": true
                },
                {
                    "id": "remote-one",
                    "type": "subscription",
                    "url": "https://example.com/glossary.json",
                    "display_name": null,
                    "enabled": false
                }
            ])
        );
        assert_eq!(
            serde_json::from_value::<GlossaryConfig>(value).unwrap(),
            glossary
        );
    }

    #[test]
    fn unitext_show_player_id_defaults_true_and_round_trips_false() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value["unitext"]
            .as_object_mut()
            .unwrap()
            .remove("show_player_id");
        let config: AppConfig = serde_json::from_value(value).unwrap();
        assert!(config.unitext.show_player_id);

        let mut updated = serde_json::to_value(config).unwrap();
        updated["unitext"]["show_player_id"] = false.into();
        let round_trip: AppConfig = serde_json::from_value(updated).unwrap();
        assert!(!round_trip.unitext.show_player_id);
        assert_eq!(
            serde_json::to_value(round_trip).unwrap()["unitext"]["show_player_id"],
            false
        );
    }

    #[test]
    fn translation_prompt_cache_optimization_defaults_true_and_round_trips_false() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value["translation"]["prompt"]
            .as_object_mut()
            .unwrap()
            .remove("cache_optimization_enabled");
        let config: AppConfig = serde_json::from_value(value).unwrap();
        assert!(config.translation.prompt.cache_optimization_enabled);

        let mut updated = serde_json::to_value(config).unwrap();
        updated["translation"]["prompt"]["cache_optimization_enabled"] = false.into();
        let round_trip: AppConfig = serde_json::from_value(updated).unwrap();
        assert!(!round_trip.translation.prompt.cache_optimization_enabled);
        assert_eq!(
            serde_json::to_value(round_trip).unwrap()["translation"]["prompt"]["cache_optimization_enabled"],
            false
        );
    }

    fn assert_keys<const N: usize>(value: &serde_json::Value, expected: [&str; N]) {
        let keys = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(keys, expected);
    }
}
