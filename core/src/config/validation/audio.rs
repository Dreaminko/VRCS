use std::collections::HashSet;

use super::shared::is_vrchat_user_id;
use crate::config::{AudioConfig, VadConfig};

impl VadConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !["silence", "smart_turn"].contains(&self.endpointing.as_str()) {
            return Err(format!(
                "Unsupported VAD endpointing mode: {}",
                self.endpointing
            ));
        }
        if !(0.1..=2.0).contains(&self.silence_seconds) {
            return Err("VAD silence_seconds must be between 0.1 and 2.0".into());
        }
        if !(1.0..=30.0).contains(&self.max_speech_seconds) {
            return Err("VAD max_speech_seconds must be between 1.0 and 30.0".into());
        }
        Ok(())
    }
}

pub(in crate::config) fn validate_audio(
    audio: &AudioConfig,
    vad: &VadConfig,
) -> Result<(), String> {
    if !(8_000..=96_000).contains(&audio.sample_rate) {
        return Err("Sample rate must be between 8000 and 96000".into());
    }
    match audio.output.mode.as_str() {
        "system" => {}
        "vrchat" | "vrchat_players" | "disabled"
            if audio.output.device_id.is_some() || audio.output.device_key.is_some() =>
        {
            return Err(
                "VRChat or disabled output mode cannot specify a system output device".into(),
            );
        }
        "vrchat" | "vrchat_players" | "disabled" => {}
        other => return Err(format!("Unsupported output mode: {other}")),
    }
    let players = &audio.output.player_audio;
    if players.max_visible_players > 64 {
        return Err("Visible player limit must be between 0 and 64".into());
    }
    #[cfg(windows)]
    {
        let drive = players.pagefile_drive.as_bytes();
        if drive.len() != 2 || !drive[0].is_ascii_alphabetic() || drive[1] != b':' {
            return Err("Player audio pagefile drive must be a drive letter such as C:".into());
        }
    }
    if players.max_players > 8 {
        return Err("Player audio max_players must be 0 (unlimited) or between 1 and 8".into());
    }
    if !players.proximity.radius_m.is_finite()
        || !(0.0..=10.0).contains(&players.proximity.radius_m)
    {
        return Err("Player audio proximity.radius_m must be between 0 and 10".into());
    }
    if !players.view_priority.horizontal_fov_deg.is_finite()
        || !(30.0..=180.0).contains(&players.view_priority.horizontal_fov_deg)
    {
        return Err(
            "Player audio view_priority.horizontal_fov_deg must be between 30 and 180".into(),
        );
    }
    if let Some(ids) = &players.selected_tracks {
        let mut seen = HashSet::new();
        if ids.len() > 512
            || ids.iter().any(|id| {
                id.is_empty()
                    || id.len() > 256
                    || id.chars().any(char::is_control)
                    || !seen.insert(id)
            })
        {
            return Err("Player audio selection must contain at most 512 unique user IDs".into());
        }
    }
    if players.selected_user_names.len() > 512
        || players.selected_user_names.iter().any(|(id, name)| {
            !is_vrchat_user_id(id)
                || name.is_empty()
                || name.chars().count() > 128
                || name.chars().any(char::is_control)
        })
    {
        return Err(
            "Saved player labels must contain valid user IDs and names of at most 128 characters"
                .into(),
        );
    }
    if players.source_overrides.len() > 512
        || players
            .source_overrides
            .keys()
            .any(|id| !is_vrchat_user_id(id))
    {
        return Err(
            "Player source overrides must use valid user IDs for at most 512 players".into(),
        );
    }
    if !matches!(players.source_mode.as_str(), "everyone" | "allowlist") {
        return Err("Player audio source_mode must be everyone or allowlist".into());
    }
    if players.opus_library_path.len() > 4096 {
        return Err("Player audio Opus library path is too long".into());
    }
    if !(-80.0..=-10.0).contains(&audio.output.trigger_threshold_dbfs) {
        return Err("Output trigger_threshold_dbfs must be between -80 and -10".into());
    }
    match audio.microphone.mode.as_str() {
        "device"
            if audio.microphone.device_id.is_none() && audio.microphone.device_key.is_none() =>
        {
            return Err("A device must be selected in microphone device mode".into());
        }
        "device" => {}
        "default" | "disabled"
            if audio.microphone.device_id.is_some() || audio.microphone.device_key.is_some() =>
        {
            return Err("Default or disabled microphone mode cannot specify a device".into());
        }
        "default" | "disabled" => {}
        other => return Err(format!("Unsupported microphone mode: {other}")),
    }
    if !(-80.0..=-10.0).contains(&audio.microphone.trigger_threshold_dbfs) {
        return Err("Microphone trigger_threshold_dbfs must be between -80 and -10".into());
    }
    vad.validate()
}
