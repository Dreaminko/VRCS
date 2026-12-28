use std::sync::Arc;

use crate::app_ops::{AppOpError, AppOpErrorKind, AppOpResult};
use crate::config::AppConfig;
use crate::runtime::AppState;

mod capture;
mod external_api;
pub(crate) mod lan_display;
mod lan_server;
mod mcp;
mod model_directory;
mod model_switch;
mod osc_inbound;
mod persisted_config;
mod post_commit;
mod qwen_runtime;
mod validation;

use capture::CaptureChange;
use external_api::ExternalApiChange;
use lan_display::LanDisplayChange;
use lan_server::LanServerChange;
use mcp::McpChange;
use model_directory::ModelDirectoryChange;
use osc_inbound::OscInboundChange;
use persisted_config::PersistedConfigChange;
use post_commit::PostCommitUpdates;
use qwen_runtime::QwenRuntimeChange;

pub(crate) struct SettingsCommitResult {
    pub(crate) revision: u64,
    pub(crate) config: AppConfig,
}

pub(crate) struct SettingsChangePlan {
    current: AppConfig,
    effective_current: AppConfig,
    candidate: AppConfig,
    effective_candidate: AppConfig,
    capture: CaptureChange,
    model_directory: ModelDirectoryChange,
    asr_runtime: QwenRuntimeChange,
    persisted_config: PersistedConfigChange,
    external_api: ExternalApiChange,
    mcp: McpChange,
    lan_server: LanServerChange,
    lan_display: LanDisplayChange,
    osc_inbound: OscInboundChange,
    post_commit: PostCommitUpdates,
    previous_language_session: Option<crate::language_session::ActiveLanguageSession>,
    language_session_applied: bool,
    in_memory_config_applied: bool,
    credential: Option<(crate::config::ApiProfile, Option<String>)>,
}

impl SettingsChangePlan {
    pub(crate) async fn prepare_update(
        state: &Arc<AppState>,
        mut candidate: AppConfig,
        has_current_revision: bool,
    ) -> AppOpResult<Box<Self>> {
        let current = state.config.config.read().expect("config lock").clone();
        if candidate.asr.backend != crate::config::QWEN_MANAGED_BACKEND
            && crate::providers::recognition_service(&candidate.asr.backend).is_none()
        {
            return Err(AppOpError::new(
                AppOpErrorKind::UnprocessableEntity,
                "settings.invalid",
                format!("Unsupported recognition backend: {}", candidate.asr.backend),
            ));
        }
        // A versioned edit is an explicit selection. Do not let the compatibility
        // guard for old snapshots silently replace a rejected switch with the old model.
        if has_current_revision {
            model_switch::validate(&current, &candidate)?;
        }
        super::protect_profile_owned_settings(&mut candidate, &current, has_current_revision);
        validation::validate_candidate(state, &mut candidate, &current).await?;
        Box::pin(Self::build(state, candidate, current, None, true)).await
    }

    pub(crate) async fn prepare(
        state: &Arc<AppState>,
        candidate: AppConfig,
    ) -> AppOpResult<Box<Self>> {
        let current = state.config.config.read().expect("config lock").clone();
        Box::pin(Self::build(state, candidate, current, None, false)).await
    }

    pub(crate) async fn prepare_profile_update(
        state: &Arc<AppState>,
        candidate: AppConfig,
        profile: &crate::config::ApiProfile,
        api_key: &str,
    ) -> AppOpResult<Box<Self>> {
        let current = state.config.config.read().expect("config lock").clone();
        let credential_error = |detail: String| {
            AppOpError::new(
                AppOpErrorKind::Internal,
                crate::credentials::error_reason_code(&detail)
                    .unwrap_or("profile.credential_store_failed"),
                detail,
            )
        };
        let previous =
            crate::credentials::read_profile_stored_for_use_async(&profile.id, &profile.provider)
                .await
                .map_err(credential_error)?;
        crate::credentials::write_credential_async(&profile.id, &profile.provider, api_key)
            .await
            .map_err(credential_error)?;
        match Box::pin(Self::build(
            state,
            candidate,
            current,
            Some(&profile.id),
            false,
        ))
        .await
        {
            Ok(mut plan) => {
                plan.credential = Some((profile.clone(), previous));
                Ok(plan)
            }
            Err(error) => match restore_credential(profile, previous).await {
                Ok(()) => Err(error),
                Err(recovery) => Err(rollback_error(&error.detail, recovery)),
            },
        }
    }

    async fn build(
        state: &Arc<AppState>,
        mut candidate: AppConfig,
        current: AppConfig,
        credential_profile: Option<&str>,
        already_validated: bool,
    ) -> AppOpResult<Box<Self>> {
        if !already_validated {
            candidate.resolve_model_assignments();
            candidate.clear_changed_inherited_reasoning(&current);
        }
        let language_session = state
            .config
            .language_session
            .read()
            .expect("language session lock")
            .clone();
        let effective_current = language_session.apply_to(&current);
        let reset_language_session = translation_routing_changed(&current, &candidate)
            && !matches!(
                language_session,
                crate::language_session::ActiveLanguageSession::Global
            );
        let (previous_language_session, next_language_session) = if reset_language_session {
            (
                Some(language_session),
                crate::language_session::ActiveLanguageSession::Global,
            )
        } else {
            (None, language_session)
        };
        let effective_candidate =
            validate_effective_candidate(&next_language_session, &candidate, already_validated)?;
        let mut capture = CaptureChange::between(state, &effective_current, &effective_candidate);
        if credential_profile
            .is_some_and(|id| crate::app_ops::capture::uses_asr_profile(&effective_candidate, id))
        {
            capture.include_credential_change(state);
        }
        capture.prepare(state, &effective_candidate).await?;

        let model_directory = ModelDirectoryChange::between(state, &current, &candidate);
        let asr_runtime = QwenRuntimeChange::between(
            &current,
            &candidate,
            model_directory.changed,
            capture.reload && capture.resume,
        );
        let external_api = ExternalApiChange::between(&effective_current, &effective_candidate);
        let mcp = McpChange::between(&effective_current, &effective_candidate);
        let lan_server = LanServerChange::between(&effective_current, &effective_candidate);
        let lan_display = LanDisplayChange::between(&effective_current, &effective_candidate);
        let osc_inbound = OscInboundChange::between(&effective_current, &effective_candidate);
        let post_commit = PostCommitUpdates::between(&effective_current, &effective_candidate);

        Ok(Box::new(Self {
            current,
            effective_current,
            candidate,
            effective_candidate,
            capture,
            model_directory,
            asr_runtime,
            persisted_config: PersistedConfigChange::default(),
            external_api,
            mcp,
            lan_server,
            lan_display,
            osc_inbound,
            post_commit,
            previous_language_session,
            language_session_applied: false,
            in_memory_config_applied: false,
            credential: None,
        }))
    }

    pub(crate) async fn apply(
        mut self: Box<Self>,
        state: &Arc<AppState>,
    ) -> AppOpResult<SettingsCommitResult> {
        self.capture.stop(state).await;

        if let Err(detail) = self.model_directory.apply(state).await {
            let error = AppOpError::new(
                AppOpErrorKind::Internal,
                "settings.model_directory_migration_failed",
                detail,
            );
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(detail) = self.asr_runtime.prepare(state, &self.candidate).await {
            let error = AppOpError::new(
                AppOpErrorKind::UnprocessableEntity,
                "settings.asr_preload_failed",
                detail,
            );
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(detail) = self.persisted_config.apply(state, &self.candidate).await {
            let error = AppOpError::new(
                AppOpErrorKind::UnprocessableEntity,
                "settings.invalid",
                detail,
            );
            return Err(self.rollback_or(state, error).await);
        }

        // Publish in-memory candidate before runtime components inspect `state.config.config`.
        *state.config.config.write().expect("config lock") = self.candidate.clone();
        self.in_memory_config_applied = true;
        if self.previous_language_session.is_some() {
            *state
                .config
                .language_session
                .write()
                .expect("language session lock") =
                crate::language_session::ActiveLanguageSession::Global;
            self.language_session_applied = true;
        }

        if let Err(error) = Box::pin(
            self.capture
                .start_candidate(state, &self.effective_candidate),
        )
        .await
        {
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(error) = self
            .external_api
            .apply(state, &self.effective_candidate)
            .await
        {
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(error) = self.mcp.apply(state, &self.effective_candidate).await {
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(error) = self
            .lan_server
            .apply(state, &self.effective_candidate)
            .await
        {
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(error) = self
            .lan_display
            .apply(state, &self.effective_candidate)
            .await
        {
            return Err(self.rollback_or(state, error).await);
        }

        if let Err(error) = self
            .osc_inbound
            .apply(state, &self.effective_candidate)
            .await
        {
            return Err(self.rollback_or(state, error).await);
        }

        // The durable and fallible runtime changes are complete. Updates below are
        // best-effort projections of the committed configuration and are not rolled back.
        let changed_profile_id = self
            .credential
            .as_ref()
            .map(|(profile, _)| profile.id.as_str());
        let revision = state
            .config
            .publish_committed(self.candidate.clone(), changed_profile_id);
        self.post_commit
            .apply(state, &self.candidate, &self.effective_candidate)
            .await;
        state.capture.room_context.notify_settings_changed();
        Ok(SettingsCommitResult {
            revision,
            config: self.candidate,
        })
    }

    async fn rollback_or(&mut self, state: &Arc<AppState>, error: AppOpError) -> AppOpError {
        let detail = error.detail.clone();
        match Box::pin(self.rollback(state)).await {
            Ok(()) => error,
            Err(recovery) => rollback_error(detail, recovery),
        }
    }

    async fn rollback(&mut self, state: &Arc<AppState>) -> Result<(), String> {
        let mut errors = Vec::new();
        self.capture.stop_for_rollback(state).await;
        if let Err(error) = self
            .osc_inbound
            .rollback(state, &self.effective_current)
            .await
        {
            errors.push(error);
        }
        if let Err(error) = self
            .lan_display
            .rollback(state, &self.effective_current)
            .await
        {
            errors.push(error);
        }
        if let Err(error) = self
            .lan_server
            .rollback(state, &self.effective_current)
            .await
        {
            errors.push(error);
        }
        if let Err(error) = self.mcp.rollback(state, &self.effective_current).await {
            errors.push(error);
        }
        if let Err(error) = self
            .external_api
            .rollback(state, &self.effective_current)
            .await
        {
            errors.push(error);
        }
        if let Some((profile, previous)) = self.credential.take()
            && let Err(error) = restore_credential(&profile, previous).await
        {
            errors.push(format!("credential rollback failed: {error}"));
        }
        if let Err(error) = self.model_directory.rollback(state).await {
            errors.push(error);
        }
        if let Err(error) = self.persisted_config.rollback(state, &self.current).await {
            errors.push(error);
        }
        if self.in_memory_config_applied {
            *state.config.config.write().expect("config lock") = self.current.clone();
            self.in_memory_config_applied = false;
        }
        if self.language_session_applied
            && let Some(previous) = self.previous_language_session.as_ref()
        {
            *state
                .config
                .language_session
                .write()
                .expect("language session lock") = previous.clone();
            self.language_session_applied = false;
        }
        if let Err(error) = self.asr_runtime.rollback(state).await {
            errors.push(error);
        }
        if let Err(error) = Box::pin(self.capture.restore(state, &self.current)).await {
            errors.push(error);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

pub(crate) async fn reload_external_api_runtime(
    state: &Arc<AppState>,
    config: &crate::config::ExternalApiConfig,
    token: Option<String>,
) -> Result<(), String> {
    external_api::reload_external_api_runtime(state, config, token).await
}

pub(crate) async fn reload_mcp_runtime(
    state: &Arc<AppState>,
    config: &crate::config::McpConfig,
    token: Option<String>,
) -> Result<(), String> {
    mcp::reload_mcp_runtime(state, config, token).await
}

pub(crate) async fn reload_lan_server_runtime(
    state: &Arc<AppState>,
    config: &crate::config::LanServerConfig,
    token: Option<String>,
) -> Result<(), String> {
    lan_server::reload_lan_server_runtime(state, config, token).await
}

async fn restore_credential(
    profile: &crate::config::ApiProfile,
    previous: Option<String>,
) -> Result<(), String> {
    match previous {
        Some(key) => {
            crate::credentials::write_credential_async(&profile.id, &profile.provider, &key).await
        }
        None => crate::credentials::delete_credential_async(&profile.id, &profile.provider).await,
    }
}

fn validation_op_error(error: crate::config::SettingsValidationError) -> AppOpError {
    match error.params {
        Some(params) => AppOpError::with_params(
            AppOpErrorKind::UnprocessableEntity,
            error.code,
            params,
            error.detail,
        ),
        None => AppOpError::new(
            AppOpErrorKind::UnprocessableEntity,
            error.code,
            error.detail,
        ),
    }
}

fn translation_routing_changed(current: &AppConfig, candidate: &AppConfig) -> bool {
    fn langs(targets: &[crate::config::TranslationTargetConfig]) -> impl Iterator<Item = &str> {
        targets.iter().map(|target| target.target_language.as_str())
    }
    current.translation.mode != candidate.translation.mode
        || !langs(&current.translation.speaker_targets)
            .eq(langs(&candidate.translation.speaker_targets))
        || !langs(&current.translation.microphone_targets)
            .eq(langs(&candidate.translation.microphone_targets))
}

fn validate_effective_candidate(
    language_session: &crate::language_session::ActiveLanguageSession,
    candidate: &AppConfig,
    already_validated: bool,
) -> AppOpResult<AppConfig> {
    let effective = language_session.apply_to(candidate);
    if !(already_validated
        && matches!(
            language_session,
            crate::language_session::ActiveLanguageSession::Global
        ))
    {
        effective
            .validate_settings_detailed()
            .map_err(validation_op_error)?;
    }
    Ok(effective)
}

fn rollback_error(error: impl std::fmt::Display, recovery: impl std::fmt::Display) -> AppOpError {
    AppOpError::new(
        AppOpErrorKind::Internal,
        "settings.rollback_failed",
        format!("{error}; rollback failed: {recovery}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ModelSelection, TranslationBackend};
    use crate::language_session::{ActiveLanguageSession, LanguageRuntimeConfig};
    use crate::translation::MODEL_ID;

    #[test]
    fn rejects_an_active_language_session_that_breaks_with_the_new_model() {
        let mut candidate = AppConfig::default();
        candidate.translation.mode = "automatic".into();
        candidate.translation.model_selection = ModelSelection {
            use_default_model: false,
            backend: TranslationBackend::PlamoLocal,
            profile_id: None,
            model: MODEL_ID.into(),
        };
        for target in candidate
            .translation
            .speaker_targets
            .iter_mut()
            .chain(&mut candidate.translation.microphone_targets)
        {
            target.use_default_model = false;
            target.backend = TranslationBackend::PlamoLocal;
            target.profile_id = None;
            target.model = MODEL_ID.into();
        }
        candidate.validate_settings().unwrap();

        let mut active_translation = candidate.translation.clone();
        active_translation.speaker_targets[0].target_language = "pt-BR".into();
        let session = ActiveLanguageSession::Override {
            snapshot: LanguageRuntimeConfig {
                speaker_recognition_languages: Vec::new(),
                microphone_recognition_languages: Vec::new(),
                translation: active_translation,
                osc_translation_strategy: "preferred_only".into(),
            },
        };

        let error = validate_effective_candidate(&session, &candidate, true).unwrap_err();
        assert_eq!(error.kind, AppOpErrorKind::UnprocessableEntity);
        assert!(
            error
                .detail
                .contains("PLaMo does not support target language: pt-BR")
        );
    }

    #[test]
    fn translation_routing_changed_tracks_mode_and_target_languages_only() {
        let current = AppConfig::default();
        assert!(!translation_routing_changed(&current, &current));

        let mut model_only = current.clone();
        model_only.translation.model_selection.model = "other-model".into();
        assert!(!translation_routing_changed(&current, &model_only));

        let mut mode_changed = current.clone();
        mode_changed.translation.mode = "automatic".into();
        assert!(translation_routing_changed(&current, &mode_changed));

        let mut speaker_changed = current.clone();
        speaker_changed.translation.speaker_targets[0].target_language = "ja".into();
        assert!(translation_routing_changed(&current, &speaker_changed));

        let mut mic_changed = current.clone();
        mic_changed.translation.microphone_targets[0].target_language = "ko".into();
        assert!(translation_routing_changed(&current, &mic_changed));
    }

    #[tokio::test]
    async fn routing_change_resets_active_language_session_and_rollback_restores_it() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("session-reset-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = Arc::clone(&handle.state);
        let original = state.config.config.read().unwrap().clone();
        let override_session = ActiveLanguageSession::Override {
            snapshot: LanguageRuntimeConfig {
                speaker_recognition_languages: vec!["ja".into()],
                microphone_recognition_languages: vec!["en".into()],
                translation: original.translation.clone(),
                osc_translation_strategy: "preferred_only".into(),
            },
        };
        *state.config.language_session.write().unwrap() = override_session.clone();

        let mut candidate = original.clone();
        candidate.server.port = handle.address().port();
        candidate.translation.speaker_targets[0].target_language = "ja".into();

        let plan = SettingsChangePlan::prepare(&state, candidate.clone())
            .await
            .unwrap();
        assert!(plan.previous_language_session.is_some());
        plan.apply(&state).await.unwrap();
        assert_eq!(
            *state.config.language_session.read().unwrap(),
            ActiveLanguageSession::Global
        );

        // Prepare another plan from a restored Override session and verify rollback restores it.
        *state.config.language_session.write().unwrap() = override_session.clone();
        let mut revert = candidate.clone();
        revert.translation.speaker_targets[0].target_language = "en".into();
        let mut rollback_plan = SettingsChangePlan::prepare(&state, revert).await.unwrap();
        *state.config.language_session.write().unwrap() = ActiveLanguageSession::Global;
        rollback_plan.language_session_applied = true;
        rollback_plan.rollback(&state).await.unwrap();
        assert_eq!(
            *state.config.language_session.read().unwrap(),
            override_session
        );

        handle.shutdown().await.unwrap();
    }
}
