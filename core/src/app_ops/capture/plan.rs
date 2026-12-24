use crate::config::{AppConfig, AsrConfig, QWEN_MANAGED_BACKEND};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CaptureReloadPlan {
    pub(crate) speaker: bool,
    pub(crate) microphone: bool,
    pub(crate) chatbox: bool,
    pub(crate) network_restart: bool,
}

impl CaptureReloadPlan {
    pub(crate) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        // Track selection is applied live before decoding and before ASR.
        // It must not tear down every other player's session or the capture.
        let mut current_output = current.audio.output.clone();
        let mut candidate_output = candidate.audio.output.clone();
        // Effective output mode and Chatbox state account for the network master switch.
        current_output.player_audio.enabled = false;
        candidate_output.player_audio.enabled = false;
        current_output.player_audio.max_visible_players = 0;
        candidate_output.player_audio.max_visible_players = 0;
        current_output.player_audio.selected_user_names.clear();
        candidate_output.player_audio.selected_user_names.clear();
        current_output.player_audio.proximity = Default::default();
        candidate_output.player_audio.proximity = Default::default();
        current_output.player_audio.view_priority = Default::default();
        candidate_output.player_audio.view_priority = Default::default();
        // Source rules apply per packet; changing them must not restart capture.
        current_output.player_audio.source_overrides.clear();
        candidate_output.player_audio.source_overrides.clear();
        current_output.player_audio.source_mode.clear();
        candidate_output.player_audio.source_mode.clear();
        let network_restart = current_output.player_audio.pagefile_drive
            != candidate_output.player_audio.pagefile_drive
            || current_output.player_audio.enhanced_capture_mode
                != candidate_output.player_audio.enhanced_capture_mode;
        current_output.player_audio.pagefile_drive.clear();
        candidate_output.player_audio.pagefile_drive.clear();
        current_output.player_audio.enhanced_capture_mode = false;
        candidate_output.player_audio.enhanced_capture_mode = false;
        let shared = vad_runtime_changed(current, candidate)
            || (current.vrcx.enabled && current.vrcx.include_in_asr_context)
                != (candidate.vrcx.enabled && candidate.vrcx.include_in_asr_context)
            || asr_runtime_changed(current, candidate)
            || current.storage.model_directory != candidate.storage.model_directory;
        let live = crate::providers::is_live_translation(&current.asr.backend)
            || crate::providers::is_live_translation(&candidate.asr.backend);
        let live_mode_changed = live && current.translation.mode != candidate.translation.mode;
        let target = |targets: &[crate::config::TranslationTargetConfig]| {
            targets.first().map(|t| t.target_language.clone())
        };
        let sample_rate_changed = current.audio.sample_rate != candidate.audio.sample_rate;
        Self {
            speaker: shared
                || live_mode_changed
                || current.asr.speaker_languages != candidate.asr.speaker_languages
                || (live
                    && target(&current.translation.speaker_targets)
                        != target(&candidate.translation.speaker_targets))
                || sample_rate_changed
                || (network_restart
                    && (current_output.mode == "vrchat_players"
                        || candidate_output.mode == "vrchat_players"))
                || current_output != candidate_output,
            microphone: shared
                || live_mode_changed
                || current.asr.microphone_languages != candidate.asr.microphone_languages
                || (live
                    && target(&current.translation.microphone_targets)
                        != target(&candidate.translation.microphone_targets))
                || sample_rate_changed
                || current.audio.microphone != candidate.audio.microphone,
            chatbox: current.vrchat_chatbox.enabled != candidate.vrchat_chatbox.enabled,
            network_restart,
        }
    }

    pub(crate) fn all() -> Self {
        Self {
            speaker: true,
            microphone: true,
            chatbox: true,
            network_restart: true,
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        !self.speaker && !self.microphone && !self.chatbox && !self.network_restart
    }

    pub(crate) fn audio_changed(self) -> bool {
        self.speaker || self.microphone
    }

    #[cfg(test)]
    pub(crate) fn audio() -> Self {
        Self {
            speaker: true,
            microphone: true,
            ..Self::default()
        }
    }
}

pub(crate) fn has_audio_sources(config: &AppConfig) -> bool {
    config.audio.output.mode != "disabled" || config.audio.microphone.mode != "disabled"
}

pub(crate) fn asr_runtime_changed(current: &AppConfig, candidate: &AppConfig) -> bool {
    asr_config_runtime_changed(&current.asr, &candidate.asr)
}

fn vad_runtime_changed(current: &AppConfig, candidate: &AppConfig) -> bool {
    use crate::providers::{RecognitionSegmentation, recognition_segmentation};
    match recognition_segmentation(&candidate.asr.backend) {
        RecognitionSegmentation::Continuous => false,
        RecognitionSegmentation::ServerVad => {
            current.vad.silence_seconds != candidate.vad.silence_seconds
        }
        RecognitionSegmentation::LocalVad => current.vad != candidate.vad,
    }
}

fn asr_config_runtime_changed(current: &AsrConfig, candidate: &AsrConfig) -> bool {
    if current.backend != candidate.backend {
        return true;
    }

    if (current.backend == QWEN_MANAGED_BACKEND || candidate.backend == QWEN_MANAGED_BACKEND)
        && !current
            .managed_qwen
            .same_model_selection(&candidate.managed_qwen)
    {
        return true;
    }

    let backend_config_changed = current.backend != QWEN_MANAGED_BACKEND
        && current.service_settings.get(&current.backend)
            != candidate.service_settings.get(&current.backend);
    backend_config_changed
        || active_asr_profile(current).map(asr_profile_runtime_config)
            != active_asr_profile(candidate).map(asr_profile_runtime_config)
}

fn asr_profile_runtime_config(profile: &crate::config::ApiProfile) -> crate::config::ApiProfile {
    let mut profile = profile.clone();
    profile.name.clear();
    profile
}

pub(super) fn active_asr_profile(config: &AsrConfig) -> Option<&crate::config::ApiProfile> {
    if config.backend == QWEN_MANAGED_BACKEND {
        return None;
    }
    let profile_id = config.active_profile_id.as_deref()?;
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == profile_id)?;
    crate::providers::resolve_profile_service(profile, &config.backend)
        .ok()
        .map(|_| profile)
}

pub(crate) fn uses_asr_profile(config: &AppConfig, profile_id: &str) -> bool {
    config.asr.backend != QWEN_MANAGED_BACKEND
        && config.asr.active_profile_id.as_deref() == Some(profile_id)
}

pub(crate) fn effective_asr_config(config: &AppConfig, source: &str) -> AsrConfig {
    let mut asr = config.asr.for_source(source);
    if source == "microphone" {
        asr.single_speaker = true;
    }
    if crate::providers::is_live_translation(&asr.backend) {
        let targets = if source == "microphone" {
            &config.translation.microphone_targets
        } else {
            &config.translation.speaker_targets
        };
        asr.live_translation_target = targets.first().map(|target| target.target_language.clone());
    }
    asr
}
