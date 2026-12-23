use std::future::Future;

use crate::config::{AppConfig, TranslationBackend, TranslationTargetConfig};
use crate::credentials;
use crate::providers;

/// Resolves a ready translation target configuration for learning item retranslation.
///
/// Prefers `config.translation.model_selection` when configured; otherwise falls back to the
/// first configured target across `speaker_targets` and `microphone_targets`. Verifies that
/// the selected backend supports `target_language` and has its local model or API credential
/// ready before returning `Some`.
pub async fn resolve_ready_learning_translation_target<F>(
    config: &AppConfig,
    target_language: &str,
    has_verified_local_model: F,
) -> Option<TranslationTargetConfig>
where
    F: Future<Output = bool>,
{
    resolve_ready_learning_translation_target_with(
        config,
        target_language,
        has_verified_local_model,
        |profile_id, provider| async move {
            credentials::read_credential_async(&profile_id, &provider)
                .await
                .ok()
                .flatten()
                .is_some()
        },
    )
    .await
}

async fn resolve_ready_learning_translation_target_with<FLocal, FCred, FCredFut>(
    config: &AppConfig,
    target_language: &str,
    has_verified_local_model: FLocal,
    has_credential: FCred,
) -> Option<TranslationTargetConfig>
where
    FLocal: Future<Output = bool>,
    FCred: FnOnce(String, String) -> FCredFut,
    FCredFut: Future<Output = bool>,
{
    let selection = &config.translation.model_selection;
    let candidate = if selection.backend == TranslationBackend::PlamoLocal
        || selection
            .profile_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
    {
        TranslationTargetConfig {
            target_language: target_language.to_owned(),
            use_default_model: selection.use_default_model,
            backend: selection.backend,
            profile_id: selection.profile_id.clone(),
            model: selection.model.clone(),
            model_by_profile: Default::default(),
            thinking_enabled: false,
            reasoning_control: None,
        }
    } else {
        let fallback = config
            .translation
            .speaker_targets
            .iter()
            .chain(&config.translation.microphone_targets)
            .find(|target| {
                target.backend == TranslationBackend::PlamoLocal
                    || target
                        .profile_id
                        .as_deref()
                        .is_some_and(|id| !id.is_empty())
            })?;
        let mut target = fallback.clone();
        target.target_language = target_language.to_owned();
        target
    };

    match candidate.backend {
        TranslationBackend::PlamoLocal => {
            if crate::translation::plamo_supports_language(target_language)
                && has_verified_local_model.await
            {
                Some(candidate)
            } else {
                None
            }
        }
        TranslationBackend::Api => {
            let profile_id = candidate.profile_id.as_deref()?;
            let profile = providers::find_profile(&config.asr.api_profiles, profile_id)?;
            if !providers::supports_translation(profile.as_ref())
                || !providers::supports_translation_language(profile.as_ref(), target_language)
                || (providers::supports_llm_models(profile.as_ref())
                    && candidate.model.trim().is_empty())
            {
                return None;
            }
            if profile.requires_api_key()
                && !has_credential(profile.id.clone(), profile.provider.clone()).await
            {
                return None;
            }
            Some(candidate)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::config::{ApiAuthMode, ApiProfile, AppConfig, TranslationBackend};
    use crate::providers::{
        CAPABILITY_TEXT_GENERATION, CAPABILITY_TEXT_TRANSLATION, OPENAI_COMPATIBLE_PROVIDER,
        OPENAI_PROVIDER,
    };

    use super::{
        resolve_ready_learning_translation_target, resolve_ready_learning_translation_target_with,
    };

    fn translation_profile(id: &str, auth_mode: ApiAuthMode) -> ApiProfile {
        ApiProfile {
            id: id.into(),
            name: id.into(),
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("http://127.0.0.1:9000/v1".into()),
            auth_mode,
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn prefers_primary_model_selection_over_target_fallbacks() {
        let mut config = AppConfig::default();
        config.asr.api_profiles = vec![
            translation_profile("primary", ApiAuthMode::None),
            translation_profile("fallback", ApiAuthMode::None),
        ];
        config.translation.model_selection.backend = TranslationBackend::Api;
        config.translation.model_selection.profile_id = Some("primary".into());
        config.translation.model_selection.model = "primary-model".into();
        config.translation.speaker_targets[0].profile_id = Some("fallback".into());
        config.translation.speaker_targets[0].model = "fallback-model".into();

        let local_checked = Arc::new(AtomicBool::new(false));
        let local_checked_ref = Arc::clone(&local_checked);
        let resolved = resolve_ready_learning_translation_target(&config, "zh-Hans", async move {
            local_checked_ref.store(true, Ordering::SeqCst);
            true
        })
        .await
        .expect("primary API target should resolve");

        assert_eq!(resolved.backend, TranslationBackend::Api);
        assert_eq!(resolved.profile_id.as_deref(), Some("primary"));
        assert_eq!(resolved.model, "primary-model");
        assert_eq!(resolved.target_language, "zh-Hans");
        assert!(
            !local_checked.load(Ordering::SeqCst),
            "API backend must not probe local PLaMo model readiness"
        );
    }

    #[tokio::test]
    async fn falls_back_to_speaker_then_microphone_targets_when_primary_is_unset() {
        let mut config = AppConfig::default();
        config.asr.api_profiles = vec![
            translation_profile("speaker-tx", ApiAuthMode::None),
            translation_profile("mic-tx", ApiAuthMode::None),
        ];
        config.translation.model_selection.backend = TranslationBackend::Api;
        config.translation.model_selection.profile_id = None;
        config.translation.model_selection.model.clear();

        // Speaker target wins over microphone target.
        config.translation.speaker_targets[0].profile_id = Some("speaker-tx".into());
        config.translation.speaker_targets[0].model = "speaker-model".into();
        config.translation.microphone_targets[0].profile_id = Some("mic-tx".into());
        config.translation.microphone_targets[0].model = "mic-model".into();

        let resolved = resolve_ready_learning_translation_target(&config, "en", async { false })
            .await
            .expect("speaker fallback should resolve");
        assert_eq!(resolved.profile_id.as_deref(), Some("speaker-tx"));
        assert_eq!(resolved.model, "speaker-model");
        assert_eq!(resolved.target_language, "en");

        // When speaker target is cleared, falls back to microphone target.
        config.translation.speaker_targets[0].profile_id = None;
        config.translation.speaker_targets[0].model.clear();
        let mic_resolved =
            resolve_ready_learning_translation_target(&config, "ja", async { false })
                .await
                .expect("microphone fallback should resolve");
        assert_eq!(mic_resolved.profile_id.as_deref(), Some("mic-tx"));
        assert_eq!(mic_resolved.model, "mic-model");
        assert_eq!(mic_resolved.target_language, "ja");
    }

    #[tokio::test]
    async fn plamo_local_requires_supported_language_and_verified_local_model() {
        let mut config = AppConfig::default();
        config.translation.model_selection.backend = TranslationBackend::PlamoLocal;
        config.translation.model_selection.profile_id = None;

        // Verified local model + supported language succeeds.
        let ready = resolve_ready_learning_translation_target(&config, "ja", async { true })
            .await
            .expect("verified PLaMo local model should resolve for Japanese");
        assert_eq!(ready.backend, TranslationBackend::PlamoLocal);
        assert_eq!(ready.target_language, "ja");

        // Unverified local model returns None.
        assert!(
            resolve_ready_learning_translation_target(&config, "ja", async { false })
                .await
                .is_none()
        );

        // Unsupported language returns None without probing local model.
        let local_checked = Arc::new(AtomicBool::new(false));
        let local_checked_ref = Arc::clone(&local_checked);
        assert!(
            resolve_ready_learning_translation_target(&config, "zz-invalid", async move {
                local_checked_ref.store(true, Ordering::SeqCst);
                true
            })
            .await
            .is_none()
        );
        assert!(!local_checked.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn api_profile_readiness_checks_capability_model_and_credentials() {
        let mut config = AppConfig::default();
        config.asr.api_profiles = vec![
            ApiProfile {
                id: "gen-only".into(),
                name: "Gen Only".into(),
                provider: OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some("http://127.0.0.1:9000/v1".into()),
                auth_mode: ApiAuthMode::None,
                enabled_capabilities: vec![CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            },
            ApiProfile {
                id: "keyed-tx".into(),
                name: "Keyed".into(),
                provider: OPENAI_PROVIDER.into(),
                enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
                ..Default::default()
            },
        ];
        config.translation.model_selection.backend = TranslationBackend::Api;

        // Missing profile returns None.
        config.translation.model_selection.profile_id = Some("missing".into());
        config.translation.model_selection.model = "gpt-4o-mini".into();
        assert!(
            resolve_ready_learning_translation_target(&config, "en", async { false })
                .await
                .is_none()
        );

        // Profile without translation capability returns None.
        config.translation.model_selection.profile_id = Some("gen-only".into());
        assert!(
            resolve_ready_learning_translation_target(&config, "en", async { false })
                .await
                .is_none()
        );

        // LLM profile with blank model returns None.
        config.translation.model_selection.profile_id = Some("keyed-tx".into());
        config.translation.model_selection.model = "   ".into();
        assert!(
            resolve_ready_learning_translation_target_with(
                &config,
                "en",
                async { false },
                |_, _| async { true },
            )
            .await
            .is_none()
        );

        // Keyed profile without credential returns None.
        config.translation.model_selection.model = "gpt-4o-mini".into();
        assert!(
            resolve_ready_learning_translation_target_with(
                &config,
                "en",
                async { false },
                |_, _| async { false },
            )
            .await
            .is_none()
        );

        // Keyed profile with credential present resolves.
        let ready = resolve_ready_learning_translation_target_with(
            &config,
            "en",
            async { false },
            |id, provider| async move { id == "keyed-tx" && provider == OPENAI_PROVIDER },
        )
        .await
        .expect("keyed API profile with credential should resolve");
        assert_eq!(ready.profile_id.as_deref(), Some("keyed-tx"));
        assert_eq!(ready.model, "gpt-4o-mini");
    }
}
