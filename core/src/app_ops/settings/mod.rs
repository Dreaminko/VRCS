use std::sync::Arc;

use serde_json::Value;

use crate::config::AppConfig;
use crate::models::SettingsUpdate;
use crate::providers;
use crate::runtime::{AppState, revision_token_for};

use super::{AppOpError, AppOpErrorKind, AppOpResult};

mod change_plan;

pub(crate) use change_plan::lan_display::{
    generate_random_secret as generate_lan_display_secret, resolve_lan_display_secret,
};
pub(crate) use change_plan::{
    SettingsChangePlan, SettingsCommitResult, reload_external_api_runtime,
    reload_lan_server_runtime, reload_mcp_runtime,
};

pub(crate) fn config_from_update(update: SettingsUpdate) -> AppConfig {
    AppConfig {
        schema_version: update.schema_version,
        model_defaults: update.model_defaults,
        learning_ai: update.learning_ai,
        features: update.features,
        server: update.server,
        storage: update.storage,
        conversation_titles: update.conversation_titles,
        audio: update.audio,
        vrchat_chatbox: update.vrchat_chatbox,
        vrchat_context: update.vrchat_context,
        vrchat_player_id: update.vrchat_player_id,
        vad: update.vad,
        asr: update.asr,
        glossary: update.glossary,
        translation: update.translation,
        local_inference: update.local_inference,
        local_translation: update.local_translation,
        mcp: update.mcp,
        lan_server: update.lan_server,
        lan_display: update.lan_display,
        language_presets: update.language_presets,
        osc: update.osc,
        unitext: update.unitext,
        dictionary: update.dictionary,
        anki: update.anki,
        external_api: update.external_api,
        vrcx: update.vrcx,
        vr_overlay: update.vr_overlay,
        ocr: update.ocr,
        vision: update.vision,
        ruby: update.ruby,
    }
}

pub(crate) async fn commit_candidate(
    state: &Arc<AppState>,
    candidate: AppConfig,
) -> AppOpResult<u64> {
    let _capture_control = state.capture.capture_control.lock().await;
    let plan = Box::pin(SettingsChangePlan::prepare(state, candidate)).await?;
    let result = Box::pin(plan.apply(state)).await?;
    Ok(result.revision)
}

pub(crate) async fn commit_profile_candidate(
    state: &Arc<AppState>,
    candidate: AppConfig,
    profile: &crate::config::ApiProfile,
    api_key: &str,
) -> AppOpResult<()> {
    let _capture_control = state.capture.capture_control.lock().await;
    let plan = Box::pin(SettingsChangePlan::prepare_profile_update(
        state, candidate, profile, api_key,
    ))
    .await?;
    Box::pin(plan.apply(state)).await?;
    Ok(())
}

pub(crate) async fn apply_settings_update(
    state: Arc<AppState>,
    candidate: AppConfig,
    expected_revision: Option<String>,
) -> AppOpResult<SettingsCommitResult> {
    crate::credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        let current_revision = state.config.committed_revision();
        let current_revision_token = revision_token_for(&state.config, current_revision);
        if expected_revision
            .as_deref()
            .is_some_and(|revision| revision != current_revision_token)
        {
            return Err(AppOpError::new(
                AppOpErrorKind::Conflict,
                "settings.stale",
                "Settings changed since they were loaded; reload and try again",
            ));
        }
        let _capture_control = state.capture.capture_control.lock().await;
        let plan = Box::pin(SettingsChangePlan::prepare_update(
            &state,
            candidate,
            expected_revision.is_some(),
        ))
        .await?;
        Box::pin(plan.apply(&state)).await
    })
    .await
    .map_err(|error| AppOpError::new(AppOpErrorKind::Internal, "credentials.task_failed", error))?
}

pub(crate) async fn apply_validated_candidate_update(
    state: &Arc<AppState>,
    candidate: AppConfig,
    expected_revision: Option<String>,
) -> AppOpResult<(u64, AppConfig)> {
    let state = Arc::clone(state);
    crate::credentials::finish_mutation(async move {
        let state = &state;
        let _config_control = state.config.config_control.lock().await;
        let current_revision = state.config.committed_revision();
        let current_revision_token = revision_token_for(&state.config, current_revision);
        if expected_revision
            .as_deref()
            .is_some_and(|revision| revision != current_revision_token)
        {
            return Err(AppOpError::new(
                AppOpErrorKind::Conflict,
                "settings.stale",
                "Settings changed since they were loaded; reload and try again",
            ));
        }
        let _capture_control = state.capture.capture_control.lock().await;
        let plan = Box::pin(SettingsChangePlan::prepare_update(state, candidate, true)).await?;
        let result = Box::pin(plan.apply(state)).await?;
        Ok((result.revision, result.config))
    })
    .await
    .map_err(|error| AppOpError::new(AppOpErrorKind::Internal, "credentials.task_failed", error))?
}

pub(crate) async fn dry_run_candidate_update(
    state: &Arc<AppState>,
    candidate: AppConfig,
    expected_revision: Option<String>,
) -> AppOpResult<u64> {
    let _config_control = state.config.config_control.lock().await;
    let current_revision = state.config.committed_revision();
    let current_revision_token = revision_token_for(&state.config, current_revision);
    if expected_revision
        .as_deref()
        .is_some_and(|revision| revision != current_revision_token)
    {
        return Err(AppOpError::new(
            AppOpErrorKind::Conflict,
            "settings.stale",
            "Settings changed since they were loaded; reload and try again",
        ));
    }
    let _capture_control = state.capture.capture_control.lock().await;
    Box::pin(SettingsChangePlan::prepare_update(state, candidate, true)).await?;
    Ok(current_revision)
}

pub(crate) fn protect_profile_owned_settings(
    candidate: &mut AppConfig,
    current: &AppConfig,
    has_current_revision: bool,
) {
    candidate.asr.api_profiles = current.asr.api_profiles.clone();

    if !has_current_revision {
        candidate.asr.backend = current.asr.backend.clone();
        candidate.asr.active_profile_id = current.asr.active_profile_id.clone();
        candidate.asr.service_settings = current.asr.service_settings.clone();
    } else {
        for (service_id, settings) in &current.asr.service_settings {
            candidate
                .asr
                .service_settings
                .entry(service_id.clone())
                .or_insert_with(|| settings.clone());
        }
        if candidate.asr.backend == crate::config::QWEN_MANAGED_BACKEND {
            candidate.asr.active_profile_id = None;
        } else if !valid_active_selection(&candidate.asr) {
            candidate.asr.backend = current.asr.backend.clone();
            candidate.asr.active_profile_id = current.asr.active_profile_id.clone();
        }
    }

    let profile_exists =
        |profile_id: &str| providers::find_profile(&current.asr.api_profiles, profile_id).is_some();
    let unknown_profile =
        |profile_id: Option<&str>| profile_id.is_some_and(|id| !profile_exists(id));
    let any_target_unknown = |targets: &[crate::config::TranslationTargetConfig]| {
        targets.iter().any(|target| {
            !target.use_default_model && unknown_profile(target.profile_id.as_deref())
        })
    };

    if unknown_profile(candidate.model_defaults.text.profile_id.as_deref()) {
        candidate.model_defaults.text = current.model_defaults.text.clone();
    }
    if unknown_profile(candidate.model_defaults.translation.profile_id.as_deref()) {
        candidate.model_defaults.translation = current.model_defaults.translation.clone();
    }
    if unknown_profile(candidate.model_defaults.vision.profile_id.as_deref()) {
        candidate.model_defaults.vision = current.model_defaults.vision.clone();
    }
    if !candidate.learning_ai.use_default_model
        && unknown_profile(candidate.learning_ai.profile_id.as_deref())
    {
        candidate.learning_ai = current.learning_ai.clone();
    }
    if !candidate.vision.use_default_model
        && unknown_profile(candidate.vision.profile_id.as_deref())
    {
        candidate.vision = current.vision.clone();
    }
    if !candidate.conversation_titles.use_default_model
        && unknown_profile(candidate.conversation_titles.profile_id.as_deref())
    {
        candidate.conversation_titles = current.conversation_titles.clone();
    }
    if (!candidate.translation.model_selection.use_default_model
        && unknown_profile(candidate.translation.model_selection.profile_id.as_deref()))
        || any_target_unknown(&candidate.translation.speaker_targets)
        || any_target_unknown(&candidate.translation.microphone_targets)
    {
        candidate.translation = current.translation.clone();
    }
    if (!candidate.ocr.model_selection.use_default_model
        && unknown_profile(candidate.ocr.model_selection.profile_id.as_deref()))
        || (!candidate.ocr.vision_model.use_default_model
            && unknown_profile(candidate.ocr.vision_model.profile_id.as_deref()))
        || any_target_unknown(&candidate.ocr.targets)
    {
        candidate.ocr = current.ocr.clone();
    }
    for preset in &mut candidate.language_presets {
        if any_target_unknown(&preset.speaker_targets)
            || any_target_unknown(&preset.microphone_targets)
        {
            if let Some(prev) = current.language_presets.iter().find(|p| p.id == preset.id) {
                *preset = prev.clone();
            } else {
                preset.translation_mode = "disabled".into();
                for target in preset
                    .speaker_targets
                    .iter_mut()
                    .chain(&mut preset.microphone_targets)
                {
                    if unknown_profile(target.profile_id.as_deref()) {
                        target.profile_id = None;
                    }
                }
            }
        }
    }
}

fn valid_active_selection(asr: &crate::config::AsrConfig) -> bool {
    let Some(profile_id) = asr.active_profile_id.as_deref() else {
        return false;
    };
    asr.api_profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .is_some_and(|profile| providers::resolve_profile_service(profile, &asr.backend).is_ok())
}

pub(crate) fn parse_settings_update(body: &[u8]) -> Result<SettingsUpdate, String> {
    let raw: Value = serde_json::from_slice(body)
        .map_err(|error| format!("Invalid settings payload: {error}"))?;
    let features = raw
        .get("features")
        .and_then(Value::as_object)
        .ok_or("Settings payload must contain all feature switches")?;
    for key in [
        "glossary",
        "learning",
        "anki",
        "vrcx",
        "ocr",
        "visual_question_answering",
        "vr_overlay",
        "external_api",
        "mcp",
    ] {
        if !features.contains_key(key) {
            return Err(format!("Settings payload is missing features.{key}"));
        }
    }
    let mut ignored = Vec::new();
    let mut deserializer = serde_json::Deserializer::from_slice(body);
    let mut update: SettingsUpdate = serde_ignored::deserialize(&mut deserializer, |path| {
        ignored.push(path.to_string());
    })
    .map_err(|error| format!("Invalid settings payload: {error}"))?;
    if let Some(path) = ignored.first() {
        return Err(format!(
            "Settings payload contains an unknown field: {path}"
        ));
    }
    if raw
        .get("vision")
        .and_then(|vision| vision.get("wrist"))
        .is_none_or(Value::is_null)
    {
        update.vision.wrist = Some(update.ocr.wrist.clone().unwrap_or_default());
    }
    Ok(update)
}
