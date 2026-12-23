use crate::config::{AppConfig, SCHEMA_VERSION, VrOcrWristConfig, default_service_settings};
use crate::providers::{
    ALIBABA_TOKEN_PLAN_PROVIDER, CAPABILITY_SPEECH_TO_TEXT, SERVICE_FUN_ASR_REALTIME,
    SERVICE_GEMINI_LIVE_TRANSLATE, SERVICE_QWEN_REALTIME, SERVICE_TOKEN_PLAN_REALTIME,
};

/// Shared by v1/v2 migrations: avoids colliding the Core port with AnkiConnect's default port.
pub(super) fn fix_colliding_ports(config: &mut AppConfig) {
    if config.server.port == 8765 {
        config.server.port = 8766;
    }
    if config.anki.port == 8766 {
        config.anki.port = 8765;
    }
}

pub(in crate::config) fn finalize_migrated_config(
    version: u64,
    normalized: &serde_json::Value,
) -> Result<AppConfig, String> {
    let raw = normalized;
    let mut config = match version {
        version if version == SCHEMA_VERSION as u64 => {
            serde_json::from_value(raw.clone()).map_err(|error| error.to_string())?
        }
        1..=53 => {
            let mut config: AppConfig =
                serde_json::from_value(raw.clone()).map_err(|error| error.to_string())?;
            if matches!(version, 2) {
                fix_colliding_ports(&mut config);
            }
            config
        }
        other => return Err(format!("Unsupported configuration schema v{other}")),
    };
    config.schema_version = SCHEMA_VERSION;
    if version < 50 {
        if config.vision.max_output_tokens == 1024 {
            config.vision.max_output_tokens = 0;
        }
        config.vision.image_max_edge = 2048;
        config.vision.image_max_bytes = 4_194_304;
    }
    config.vision.legacy_asr = None;
    if config.ocr.wrist.is_none() {
        config.ocr.wrist = Some(VrOcrWristConfig::from(&config.vr_overlay.wrist));
    }
    if raw
        .get("vision")
        .and_then(|vision| vision.get("wrist"))
        .is_none_or(serde_json::Value::is_null)
    {
        config.vision.wrist = config.ocr.wrist.clone();
    }
    for (service_id, settings) in default_service_settings() {
        config
            .asr
            .service_settings
            .entry(service_id)
            .or_insert(settings);
    }
    if version < 51
        && let Some(gemini_live) = config
            .asr
            .service_settings
            .get_mut(SERVICE_GEMINI_LIVE_TRANSLATE)
    {
        let normalized = gemini_live.model.trim().trim_start_matches("models/");
        if normalized.is_empty() || normalized == "gemini-3.5-live-translate-preview" {
            gemini_live.model = "gemini-4-live-translate".into();
        }
    }
    normalize_token_plan_recognition(&mut config);
    normalize_proximity_radius(&mut config);
    // Per-player selection is retired in favor of the source allow list; drop stale lists
    // so an upgrade cannot silently restrict processing with no interface to change it.
    config.audio.output.player_audio.selected_tracks = None;
    config.resolve_model_assignments();
    config.validate_settings()?;
    Ok(config)
}

fn normalize_proximity_radius(config: &mut AppConfig) {
    let radius = &mut config.audio.output.player_audio.proximity.radius_m;
    if radius.is_finite() && *radius > 10.0 {
        *radius = 10.0;
    }
}

fn normalize_token_plan_recognition(config: &mut AppConfig) {
    let Some(active_profile) = config
        .asr
        .active_profile_id
        .as_deref()
        .and_then(|active_id| {
            config
                .asr
                .api_profiles
                .iter()
                .find(|profile| profile.id == active_id)
        })
    else {
        return;
    };
    if active_profile.provider == ALIBABA_TOKEN_PLAN_PROVIDER
        && active_profile
            .enabled_capabilities
            .iter()
            .any(|capability| capability == CAPABILITY_SPEECH_TO_TEXT)
        && matches!(
            config.asr.backend.as_str(),
            SERVICE_QWEN_REALTIME | SERVICE_FUN_ASR_REALTIME
        )
    {
        config.asr.backend = SERVICE_TOKEN_PLAN_REALTIME.into();
    }
}
