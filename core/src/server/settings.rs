use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use serde_json::{Value, json};

use crate::config::AppConfig;
use crate::models::SettingsUpdate;
use crate::providers;

use super::{ApiResult, CONFIG_REVISION_HEADER, SettingsContext, api_error};

mod change_plan;

pub(super) async fn get_settings(State(state): State<SettingsContext>) -> (HeaderMap, Json<Value>) {
    let _config_control = state.config.config_control.lock().await;
    let mut config = state.config.config.read().expect("config lock").clone();
    config.resolve_model_assignments();
    let revision = state.config.config_revision.load(Ordering::SeqCst);
    (revision_headers(&state, revision), Json(json!(config)))
}

pub(super) async fn update_settings(
    State(state): State<SettingsContext>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<(HeaderMap, Json<Value>)> {
    let unprocessable =
        |detail: String| api_error(StatusCode::UNPROCESSABLE_ENTITY, "settings.invalid", detail);
    let update = parse_settings_update(&body).map_err(unprocessable)?;
    if update.schema_version != crate::config::SCHEMA_VERSION {
        return Err(unprocessable(format!(
            "Expected configuration schema v{}",
            crate::config::SCHEMA_VERSION
        )));
    }
    let candidate = config_from_update(update);

    let expected_revision = headers
        .get(CONFIG_REVISION_HEADER)
        .map(|value| {
            value
                .to_str()
                .map(str::to_owned)
                .map_err(|_| "The configuration revision header is invalid".to_string())
        })
        .transpose()
        .map_err(unprocessable)?;
    crate::credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        let current_revision = state.config.config_revision.load(Ordering::SeqCst);
        let current_revision_token = revision_token(&state, current_revision);
        if expected_revision
            .as_deref()
            .is_some_and(|revision| revision != current_revision_token)
        {
            return Err(api_error(
                StatusCode::CONFLICT,
                "settings.stale",
                "Settings changed since they were loaded; reload and try again",
            ));
        }
        let _capture_control = state.capture.capture_control.lock().await;
        let result = change_plan::SettingsChangePlan::prepare_update(
            &state,
            candidate,
            expected_revision.is_some(),
        )
        .await?
        .apply(&state)
        .await?;
        Ok((
            revision_headers(&state, result.revision),
            Json(json!(result.config)),
        ))
    })
    .await
    .map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "credentials.task_failed",
            error,
        )
    })?
}

fn config_from_update(update: SettingsUpdate) -> AppConfig {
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
    }
}

pub(super) async fn commit_candidate(
    state: &SettingsContext,
    candidate: AppConfig,
) -> ApiResult<u64> {
    let _capture_control = state.capture.capture_control.lock().await;
    let result = change_plan::SettingsChangePlan::prepare(state, candidate)
        .await?
        .apply(state)
        .await?;
    Ok(result.revision)
}

pub(super) async fn commit_profile_candidate(
    state: &SettingsContext,
    candidate: AppConfig,
    profile: &crate::config::ApiProfile,
    api_key: &str,
) -> ApiResult<()> {
    let _capture_control = state.capture.capture_control.lock().await;
    change_plan::SettingsChangePlan::prepare_profile_update(state, candidate, profile, api_key)
        .await?
        .apply(state)
        .await?;
    Ok(())
}

pub(super) async fn reload_external_api_runtime(
    state: &SettingsContext,
    config: &crate::config::ExternalApiConfig,
    token: Option<String>,
) -> Result<(), String> {
    change_plan::reload_external_api_runtime(state, config, token).await
}

pub(super) async fn reload_mcp_runtime(
    state: &SettingsContext,
    config: &crate::config::McpConfig,
    token: Option<String>,
) -> Result<(), String> {
    change_plan::reload_mcp_runtime(state, config, token).await
}

pub(crate) async fn apply_validated_candidate_update(
    state: &SettingsContext,
    candidate: AppConfig,
    expected_revision: Option<String>,
) -> ApiResult<(u64, AppConfig)> {
    let state = state.clone();
    crate::credentials::finish_mutation(async move {
        let state = &state;
        let _config_control = state.config.config_control.lock().await;
        let current_revision = state.config.config_revision.load(Ordering::SeqCst);
        let current_revision_token = revision_token(state, current_revision);
        if expected_revision
            .as_deref()
            .is_some_and(|revision| revision != current_revision_token)
        {
            return Err(api_error(
                StatusCode::CONFLICT,
                "settings.stale",
                "Settings changed since they were loaded; reload and try again",
            ));
        }
        let _capture_control = state.capture.capture_control.lock().await;
        let plan = Box::pin(change_plan::SettingsChangePlan::prepare_update(
            state, candidate, true,
        ))
        .await?;
        let result = Box::pin(plan.apply(state)).await?;
        Ok((result.revision, result.config))
    })
    .await
    .map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "credentials.task_failed",
            error,
        )
    })?
}

pub(crate) async fn dry_run_candidate_update(
    state: &SettingsContext,
    candidate: AppConfig,
    expected_revision: Option<String>,
) -> ApiResult<u64> {
    let _config_control = state.config.config_control.lock().await;
    let current_revision = state.config.config_revision.load(Ordering::SeqCst);
    let current_revision_token = revision_token(state, current_revision);
    if expected_revision
        .as_deref()
        .is_some_and(|revision| revision != current_revision_token)
    {
        return Err(api_error(
            StatusCode::CONFLICT,
            "settings.stale",
            "Settings changed since they were loaded; reload and try again",
        ));
    }
    let _capture_control = state.capture.capture_control.lock().await;
    Box::pin(change_plan::SettingsChangePlan::prepare_update(
        state, candidate, true,
    ))
    .await?;
    Ok(current_revision)
}

fn revision_token(state: &SettingsContext, revision: u64) -> String {
    super::revision_token_for(&state.config, revision)
}

fn revision_headers(state: &SettingsContext, revision: u64) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        CONFIG_REVISION_HEADER,
        HeaderValue::from_str(&revision_token(state, revision)).expect("revision header"),
    );
    headers
}

fn protect_profile_owned_settings(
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

pub(super) fn parse_settings_update(body: &[u8]) -> Result<SettingsUpdate, String> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        ApiProfile, GlossaryCategory, GlossaryEntry, GlossarySource, RecognitionServiceSettings,
    };
    use crate::providers::{CAPABILITY_SPEECH_TO_TEXT, GROQ_PROVIDER, SERVICE_GROQ_TRANSCRIPTION};

    fn groq_profile() -> ApiProfile {
        ApiProfile {
            id: "groq-profile".into(),
            name: "Groq".into(),
            provider: GROQ_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..ApiProfile::default()
        }
    }

    #[test]
    fn settings_payload_preserves_chatbox_in_candidate_and_defaults_missing_to_off() {
        let mut config = AppConfig::default();
        config.audio.output.player_audio.enabled = true;
        config.model_defaults.text.model = "text-model".into();
        config.model_defaults.vision.model = "image-model".into();
        config.learning_ai.use_default_model = false;
        config.learning_ai.model = "learning-model".into();
        config.learning_ai.thinking_enabled = true;
        config.learning_ai.reasoning_control =
            Some(crate::config::ReasoningSetting::Effort("high".into()));
        config.translation.model_selection.use_default_model = false;
        config.translation.model_selection.model = "translation-model".into();
        config.ocr.model_selection.use_default_model = false;
        config.ocr.model_selection.model = "ocr-model".into();
        config.vrchat_chatbox.enabled = true;
        let mut raw = serde_json::to_value(&config).unwrap();
        let update = parse_settings_update(&serde_json::to_vec(&raw).unwrap()).unwrap();
        assert_eq!(config_from_update(update), config);

        raw.as_object_mut().unwrap().remove("vrchat_chatbox");
        let update = parse_settings_update(&serde_json::to_vec(&raw).unwrap()).unwrap();
        assert!(!config_from_update(update).vrchat_chatbox.enabled);

        raw["vrchat_chatbox"] = serde_json::json!({ "enabled": "true" });
        assert!(parse_settings_update(&serde_json::to_vec(&raw).unwrap()).is_err());
    }

    #[test]
    fn feature_switches_reject_partial_settings_payloads() {
        let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
        raw["features"] = serde_json::json!({ "ocr": false });
        assert!(
            parse_settings_update(&serde_json::to_vec(&raw).unwrap())
                .unwrap_err()
                .contains("features.glossary")
        );
        raw.as_object_mut().unwrap().remove("features");
        assert!(parse_settings_update(&serde_json::to_vec(&raw).unwrap()).is_err());
    }

    #[test]
    fn settings_payload_round_trips_vision_and_requires_its_feature_switch() {
        let mut config = AppConfig::default();
        config.vision.model = "image-model".into();
        config.vision.wrist.as_mut().unwrap().offset_x_m = 0.2;
        let mut raw = serde_json::to_value(&config).unwrap();
        let update = parse_settings_update(&serde_json::to_vec(&raw).unwrap()).unwrap();
        assert_eq!(update.vision, config.vision);
        raw["features"]
            .as_object_mut()
            .unwrap()
            .remove("visual_question_answering");
        assert!(
            parse_settings_update(&serde_json::to_vec(&raw).unwrap())
                .unwrap_err()
                .contains("features.visual_question_answering")
        );
    }

    #[test]
    fn settings_payload_initializes_missing_vision_wrist_from_ocr() {
        let mut raw = serde_json::to_value(AppConfig::default()).unwrap();
        raw["ocr"]["wrist"]["offset_x_m"] = serde_json::json!(0.2);
        raw.as_object_mut().unwrap().remove("vision");
        let update = parse_settings_update(&serde_json::to_vec(&raw).unwrap()).unwrap();
        assert_eq!(update.vision.wrist, update.ocr.wrist);
    }

    #[test]
    fn settings_payload_reads_glossary_from_the_top_level() {
        let mut config = AppConfig::default();
        config.glossary.sources.push(GlossarySource::Local {
            id: "local".into(),
            name: "Local".into(),
            enabled: true,
            entries: vec![GlossaryEntry {
                source: "VRChat".into(),
                target: None,
                category: GlossaryCategory::Game,
                case_sensitive: false,
            }],
        });

        let update = parse_settings_update(&serde_json::to_vec(&config).unwrap()).unwrap();

        assert_eq!(update.glossary, config.glossary);
    }

    #[test]
    fn settings_payload_rejects_the_legacy_nested_glossary_sources() {
        let mut value = serde_json::to_value(AppConfig::default()).unwrap();
        value["translation"]["prompt"]["glossary_sources"] = serde_json::json!([]);

        let error = parse_settings_update(&serde_json::to_vec(&value).unwrap()).unwrap_err();

        assert!(error.contains("translation.prompt.glossary_sources"));
    }

    #[test]
    fn unversioned_payload_cannot_restore_deleted_active_profile_or_service_settings() {
        let mut current = AppConfig::default();
        current.asr.backend = crate::config::QWEN_MANAGED_BACKEND.into();
        current.asr.active_profile_id = None;
        current.asr.service_settings.insert(
            SERVICE_GROQ_TRANSCRIPTION.into(),
            RecognitionServiceSettings {
                model: "whisper-large-v3".into(),
                context: "current".into(),
            },
        );
        let mut candidate = current.clone();
        candidate.asr.api_profiles.push(groq_profile());
        candidate.asr.backend = SERVICE_GROQ_TRANSCRIPTION.into();
        candidate.asr.active_profile_id = Some("groq-profile".into());
        candidate
            .asr
            .service_settings
            .get_mut(SERVICE_GROQ_TRANSCRIPTION)
            .unwrap()
            .context = "stale".into();

        protect_profile_owned_settings(&mut candidate, &current, false);

        assert!(candidate.asr.api_profiles.is_empty());
        assert_eq!(candidate.asr.backend, crate::config::QWEN_MANAGED_BACKEND);
        assert_eq!(candidate.asr.active_profile_id, None);
        assert_eq!(
            candidate.asr.service_settings[SERVICE_GROQ_TRANSCRIPTION].context,
            "current"
        );
    }

    #[test]
    fn versioned_payload_preserves_managed_qwen_without_an_api_profile() {
        let mut current = AppConfig::default();
        current.asr.backend = crate::config::QWEN_MANAGED_BACKEND.into();
        let mut candidate = current.clone();
        candidate.asr.backend = crate::config::QWEN_MANAGED_BACKEND.into();
        candidate.asr.active_profile_id = None;

        protect_profile_owned_settings(&mut candidate, &current, true);

        assert_eq!(candidate.asr.backend, crate::config::QWEN_MANAGED_BACKEND);
        assert_eq!(candidate.asr.active_profile_id, None);
    }

    #[test]
    fn versioned_payload_can_update_service_settings_but_keeps_missing_entries() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate
            .asr
            .service_settings
            .remove(SERVICE_GROQ_TRANSCRIPTION);
        candidate
            .asr
            .service_settings
            .get_mut(crate::providers::SERVICE_QWEN_REALTIME)
            .unwrap()
            .context = "updated".into();

        protect_profile_owned_settings(&mut candidate, &current, true);

        assert_eq!(
            candidate.asr.service_settings[crate::providers::SERVICE_QWEN_REALTIME].context,
            "updated"
        );
        assert!(
            candidate
                .asr
                .service_settings
                .contains_key(SERVICE_GROQ_TRANSCRIPTION)
        );
    }

    #[test]
    fn protect_profile_owned_settings_preserves_managed_llama_profile() {
        let mut current = AppConfig::default();
        current.model_defaults.text.profile_id = Some("previous-cloud".into());
        current.model_defaults.text.model = "gpt-4o-mini".into();
        let mut candidate = current.clone();
        let managed = Some(crate::providers::MANAGED_LLAMA_PROFILE_ID.to_owned());

        candidate.model_defaults.text = crate::config::ModelBinding {
            backend: crate::config::TranslationBackend::Api,
            profile_id: managed.clone(),
            model: "local-qwen".into(),
        };
        candidate.model_defaults.translation = crate::config::ModelBinding {
            backend: crate::config::TranslationBackend::Api,
            profile_id: managed.clone(),
            model: "local-translate".into(),
        };
        candidate.model_defaults.vision = crate::config::ModelBinding {
            backend: crate::config::TranslationBackend::Api,
            profile_id: managed.clone(),
            model: "local-vl".into(),
        };
        candidate.learning_ai.use_default_model = false;
        candidate.learning_ai.profile_id = managed.clone();
        candidate.learning_ai.model = "local-qwen".into();
        candidate.vision.use_default_model = false;
        candidate.vision.profile_id = managed.clone();
        candidate.vision.model = "local-vl".into();
        candidate.conversation_titles.use_default_model = false;
        candidate.conversation_titles.profile_id = managed.clone();
        candidate.conversation_titles.model = "local-qwen".into();
        candidate.translation.model_selection.use_default_model = false;
        candidate.translation.model_selection.backend = crate::config::TranslationBackend::Api;
        candidate.translation.model_selection.profile_id = managed.clone();
        candidate.translation.model_selection.model = "local-translate".into();
        candidate.ocr.vision_model.use_default_model = false;
        candidate.ocr.vision_model.profile_id = managed.clone();
        candidate.ocr.vision_model.model = "local-vl".into();

        protect_profile_owned_settings(&mut candidate, &current, true);

        assert_eq!(candidate.model_defaults.text.profile_id, managed);
        assert_eq!(candidate.model_defaults.translation.profile_id, managed);
        assert_eq!(candidate.model_defaults.vision.profile_id, managed);
        assert_eq!(candidate.learning_ai.profile_id, managed);
        assert_eq!(candidate.vision.profile_id, managed);
        assert_eq!(candidate.conversation_titles.profile_id, managed);
        assert_eq!(candidate.translation.model_selection.profile_id, managed);
        assert_eq!(candidate.ocr.vision_model.profile_id, managed);

        // Truly unknown profile IDs must still revert to current.
        candidate.model_defaults.text.profile_id = Some("missing-profile".into());
        protect_profile_owned_settings(&mut candidate, &current, true);
        assert_eq!(
            candidate.model_defaults.text.profile_id.as_deref(),
            Some("previous-cloud")
        );
    }
}
