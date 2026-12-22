//! Legacy local PLaMo translation runtime lifecycle and execution.

use std::sync::Arc;

use crate::config::{AppConfig, TranslationBackend, TranslationTargetConfig};
use crate::providers;

use super::{
    LocalTranslationModels, MODEL_ID, PlamoRuntime, TranslationError, TranslationRequest,
    TranslationResult, TranslationService, error, plamo, plamo_supports_language,
};

#[derive(Clone)]
pub(crate) struct LocalTranslation {
    pub(crate) runtime: Arc<PlamoRuntime>,
    pub(crate) models: Arc<LocalTranslationModels>,
}

impl TranslationService {
    pub(crate) async fn prepare_capture_runtime(
        &self,
        config: &AppConfig,
    ) -> Result<(), TranslationError> {
        if !super::capture_requires_local_runtime(config) {
            return Ok(());
        }
        let (local, model_path, _lifecycle) = self.checked_local_model().await?;
        local.runtime.ensure_started(&model_path).await
    }

    pub(crate) async fn stop_capture_runtime(&self) -> Result<(), String> {
        match self.local.as_ref() {
            Some(local) => local.runtime.stop().await,
            None => Ok(()),
        }
    }

    pub(crate) async fn has_verified_local_model(&self) -> bool {
        self.checked_local_model().await.is_ok()
    }

    pub(super) async fn translate_local(
        &self,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        let target = &request.target_config.target_language;
        let (local, model_path, lifecycle) = self.checked_local_model().await?;
        if !plamo_supports_language(target) {
            return Err(error(
                "translation.invalid_target_language",
                format!("PLaMo does not support target language: {target}"),
                false,
            ));
        }
        local.runtime.ensure_started(&model_path).await?;
        let glossary = self.glossary_rules(request.source_language, target);
        let translated = local
            .runtime
            .translate(
                plamo::CompletionRequest {
                    text: request.text,
                    source: request.source_language,
                    target,
                    context: request.context,
                    glossary: &glossary,
                    max_chars: request.prompt.max_chars as usize,
                    room_context: request.room_context,
                },
                request.on_progress,
            )
            .await?;
        drop(lifecycle);
        Ok(TranslationResult::new(
            translated,
            request.source_language,
            target,
            "plamo_local",
            Some(MODEL_ID.into()),
        ))
    }

    async fn checked_local_model(
        &self,
    ) -> Result<
        (
            Arc<LocalTranslation>,
            std::path::PathBuf,
            tokio::sync::OwnedRwLockReadGuard<()>,
        ),
        TranslationError,
    > {
        crate::platform_capabilities::require_local_translation().map_err(|code| {
            error(
                code,
                "Local PLaMo translation is not implemented for this platform",
                false,
            )
        })?;
        let local = self.local.as_ref().cloned().ok_or_else(|| {
            error(
                "translation.local_runtime_unavailable",
                "Local PLaMo translation is not available in this process",
                false,
            )
        })?;
        let lifecycle = local.models.lock_shared().await;
        let models = Arc::clone(&local.models);
        let model_path = tokio::task::spawn_blocking(move || models.verified_model_path())
            .await
            .map_err(|join_error| {
                error(
                    "translation.local_model_missing",
                    format!("Local PLaMo verification task failed: {join_error}"),
                    true,
                )
            })?
            .map_err(|detail| error("translation.local_model_missing", detail, false))?;
        Ok((local, model_path, lifecycle))
    }
}

pub(crate) fn capture_requires_local_runtime(config: &AppConfig) -> bool {
    if config.translation.mode != "automatic" {
        return false;
    }
    let native_live_translation = providers::is_live_translation(&config.asr.backend);
    let uses_local = |targets: &[TranslationTargetConfig], skip_live_target: bool| {
        targets
            .iter()
            .skip(usize::from(native_live_translation && skip_live_target))
            .any(|target| target.backend == TranslationBackend::PlamoLocal)
    };
    let speaker_active = config.audio.output.mode != "disabled"
        && (config.audio.output.mode != "vrchat_players"
            || config.audio.output.player_audio.enabled);
    (speaker_active && uses_local(&config.translation.speaker_targets, true))
        || (config.audio.microphone.mode != "disabled"
            && uses_local(&config.translation.microphone_targets, true))
        || (config.vrchat_chatbox.enabled && uses_local(&config.translation.speaker_targets, false))
        || (config.vrchat_chatbox.enabled
            && !config.vrchat_player_id.trim().is_empty()
            && uses_local(&config.translation.microphone_targets, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_target() -> TranslationTargetConfig {
        let mut target = TranslationTargetConfig::new("ja");
        target.backend = TranslationBackend::PlamoLocal;
        target
    }

    #[test]
    fn automatic_capture_requires_local_runtime_for_active_audio() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.translation.speaker_targets = vec![local_target()];
        assert!(capture_requires_local_runtime(&config));

        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = false;
        assert!(!capture_requires_local_runtime(&config));

        config.audio.microphone.mode = "device".into();
        config.translation.microphone_targets = vec![local_target()];
        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn chatbox_uses_local_runtime_even_without_voice_sources() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.translation.speaker_targets = vec![local_target()];
        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = true;

        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn self_chatbox_uses_local_runtime_when_player_id_and_mic_local_target_configured() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = true;
        config.translation.speaker_targets = vec![TranslationTargetConfig::new("ja")];
        config.translation.microphone_targets = vec![local_target()];

        config.vrchat_player_id = "   ".into();
        assert!(!capture_requires_local_runtime(&config));

        config.vrchat_player_id = "Dreaminko".into();
        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn native_live_translation_skips_its_first_local_target() {
        let mut config = AppConfig::default();
        config.translation.mode = "automatic".into();
        config.asr.backend = providers::SERVICE_OPENAI_REALTIME_TRANSLATE.into();
        config.audio.output.mode = "system".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = false;
        config.translation.speaker_targets = vec![local_target()];

        assert!(!capture_requires_local_runtime(&config));

        config.translation.speaker_targets.push(local_target());
        assert!(capture_requires_local_runtime(&config));
    }

    #[test]
    fn manual_or_api_translation_does_not_preload_local_runtime() {
        let mut config = AppConfig::default();
        config.translation.mode = "manual".into();
        config.translation.speaker_targets = vec![local_target()];
        config.translation.microphone_targets = vec![local_target()];
        assert!(!capture_requires_local_runtime(&config));

        config.translation.mode = "automatic".into();
        config.translation.speaker_targets = vec![TranslationTargetConfig::new("ja")];
        config.translation.microphone_targets = vec![TranslationTargetConfig::new("ja")];
        assert!(!capture_requires_local_runtime(&config));
    }

    #[tokio::test]
    async fn capture_preparation_skips_api_only_configuration() {
        TranslationService::new()
            .unwrap()
            .prepare_capture_runtime(&AppConfig::default())
            .await
            .unwrap();
    }
}
