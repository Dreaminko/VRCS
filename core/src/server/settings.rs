use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use serde_json::{Value, json};

use crate::app_ops::settings as settings_ops;
use crate::config::AppConfig;
use crate::models::SettingsUpdate;

use super::{ApiResult, CONFIG_REVISION_HEADER, SettingsContext, api_error, map_app_op_error};

pub(super) async fn get_settings(State(state): State<SettingsContext>) -> (HeaderMap, Json<Value>) {
    let snapshot = state.config.committed_snapshot();
    (
        revision_headers(&state, snapshot.revision),
        Json(json!(snapshot.config.as_ref())),
    )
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
    let result = settings_ops::apply_settings_update(state.clone(), candidate, expected_revision)
        .await
        .map_err(map_app_op_error)?;
    Ok((
        revision_headers(&state, result.revision),
        Json(json!(result.config)),
    ))
}

#[cfg_attr(not(test), allow(dead_code))]
fn config_from_update(update: SettingsUpdate) -> AppConfig {
    settings_ops::config_from_update(update)
}

pub(super) async fn commit_candidate(
    state: &SettingsContext,
    candidate: AppConfig,
) -> ApiResult<u64> {
    settings_ops::commit_candidate(state, candidate)
        .await
        .map_err(map_app_op_error)
}

pub(super) async fn commit_profile_candidate(
    state: &SettingsContext,
    candidate: AppConfig,
    profile: &crate::config::ApiProfile,
    api_key: &str,
) -> ApiResult<()> {
    settings_ops::commit_profile_candidate(state, candidate, profile, api_key)
        .await
        .map_err(map_app_op_error)
}

pub(super) async fn reload_external_api_runtime(
    state: &SettingsContext,
    config: &crate::config::ExternalApiConfig,
    token: Option<String>,
) -> Result<(), String> {
    settings_ops::reload_external_api_runtime(state, config, token).await
}

pub(super) async fn reload_mcp_runtime(
    state: &SettingsContext,
    config: &crate::config::McpConfig,
    token: Option<String>,
) -> Result<(), String> {
    settings_ops::reload_mcp_runtime(state, config, token).await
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

#[cfg(test)]
fn protect_profile_owned_settings(
    candidate: &mut AppConfig,
    current: &AppConfig,
    has_current_revision: bool,
) {
    settings_ops::protect_profile_owned_settings(candidate, current, has_current_revision);
}

pub(super) fn parse_settings_update(body: &[u8]) -> Result<SettingsUpdate, String> {
    settings_ops::parse_settings_update(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApiProfile, GlossarySource, RecognitionServiceSettings};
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
