use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_ops::language_session::switch_active_language_session;
use crate::app_ops::settings::apply_validated_candidate_update;
use crate::config::{ChatboxMessageFormat, JaRubyScript, LanguagePreset, TranslationTargetConfig};
use crate::conversation_catalog::{publish_conversation_delta, publish_latest_catalog};
use crate::db::db_call;
use crate::language_session::{
    ActiveLanguageSession, CaptureStartInput, LanguageOverrideInput, select_session,
};
use crate::models::SubtitleTranslation;
use crate::subtitle_output::TranslationFailure;
use crate::translation::TranslationError;

use super::bootstrap::{build_control_state, source_allowed};
use super::security::{ensure_authenticated, ensure_translation_control_permission};
use super::{LanDisplayError, LanDisplayResult, LanDisplayState, map_op_error};

const MAX_RUBY_BATCH_ITEMS: usize = 32;
const MAX_RUBY_ITEM_CHARS: usize = 2_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RubyItemInput {
    text: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    language_hint: Option<String>,
    #[serde(default)]
    script_override: Option<JaRubyScript>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RubyBatchInput {
    items: Vec<RubyItemInput>,
}

pub(super) async fn annotate_ruby(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(input): Json<RubyBatchInput>,
) -> LanDisplayResult<Json<Value>> {
    ensure_authenticated(&state, &headers)?;
    if input.items.len() > MAX_RUBY_BATCH_ITEMS {
        return Err(LanDisplayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ruby.batch_too_large",
            format!("Ruby annotation batch cannot exceed {MAX_RUBY_BATCH_ITEMS} items"),
        ));
    }
    for item in &input.items {
        if item.text.chars().count() > MAX_RUBY_ITEM_CHARS {
            return Err(LanDisplayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "ruby.item_too_long",
                format!("Ruby annotation item cannot exceed {MAX_RUBY_ITEM_CHARS} characters"),
            ));
        }
    }
    let svc = &state.app.config.ruby_service;
    if !svc.is_dictionary_ready() {
        return Ok(Json(json!({
            "dictionary_ready": false,
            "results": [],
        })));
    }
    let mut results = Vec::with_capacity(input.items.len());
    for item in &input.items {
        results.push(
            svc.annotate_item(
                &item.text,
                item.language.as_deref(),
                item.language_hint.as_deref(),
                item.script_override,
                true,
            )
            .await,
        );
    }
    Ok(Json(json!({
        "revision": svc.revision(),
        "dictionary_ready": true,
        "results": results,
    })))
}

pub(super) async fn translate_subtitle(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Path(subtitle_id): Path<i64>,
) -> LanDisplayResult<Json<Value>> {
    ensure_translation_control_permission(&state, &headers)?;
    let display_cfg = state.effective_lan_display_config();
    let (subtitle, active_conv_id) = state
        .app
        .content
        .db_read_call(move |db| {
            let active_id = db
                .conversation_catalog()?
                .conversations
                .into_iter()
                .find(|c| c.active)
                .map(|c| c.id);
            let sub = db.subtitle(subtitle_id)?;
            Ok((sub, active_id))
        })
        .await
        .map_err(|error| {
            LanDisplayError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "translation.subtitle_load_failed",
                error.to_string(),
            )
        })?;

    let Some(subtitle) = subtitle else {
        return Err(LanDisplayError::new(
            StatusCode::NOT_FOUND,
            "translation.subtitle_not_found",
            "Subtitle not found",
        ));
    };

    if subtitle.conversation_id != active_conv_id
        || subtitle.source == "world"
        || !source_allowed(&display_cfg, &subtitle.source)
    {
        return Err(LanDisplayError::new(
            StatusCode::FORBIDDEN,
            "lan_display.subtitle_out_of_scope",
            "Only visible subtitles in the active conversation can be translated from the secondary screen",
        ));
    }

    let global = state.app.config.config.read().expect("config lock").clone();
    let config = state
        .app
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    if config.translation.mode == "disabled" {
        return Err(LanDisplayError::new(
            StatusCode::CONFLICT,
            "translation.disabled",
            "Translation is disabled",
        ));
    }
    let targets = if matches!(subtitle.source.as_str(), "microphone" | "chatbox") {
        &config.translation.microphone_targets
    } else {
        &config.translation.speaker_targets
    };
    if targets.is_empty() {
        return Err(LanDisplayError::new(
            StatusCode::CONFLICT,
            "translation.not_configured",
            "No translation target is configured",
        ));
    }

    let prompt_config = config.translation.prompt.clone();
    let mut context = state
        .app
        .content
        .db_read_call(move |db| db.recent_translation_context(&prompt_config, Some(subtitle_id)))
        .await
        .map_err(|error| {
            LanDisplayError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "translation.context_load_failed",
                error.to_string(),
            )
        })?;
    if config.features.vrcx
        && config.vrcx.enabled
        && config.vrcx.include_in_llm_context
        && let Some(entry) = state.app.integrations.vrcx.translation_context_entry()
    {
        context.push(entry);
    }

    let message_id = format!("translation-{}", uuid::Uuid::new_v4());
    let source = subtitle.source.clone();
    for (index, target) in targets.iter().enumerate() {
        state
            .app
            .content
            .subtitle_output
            .translation_started_with_message(
                subtitle_id,
                &target.target_language,
                index == 0,
                &message_id,
                &source,
            );
    }

    let app_ref = &state.app;
    let prompt = &config.translation.prompt;
    let api_profiles = &config.asr.api_profiles;
    let subtitle_text = subtitle.text.as_str();
    let context_slice = context.as_slice();
    let results = futures_util::future::join_all(targets.iter().map(|target| async move {
        app_ref
            .content
            .translation_service
            .translate_forced(
                target,
                prompt,
                api_profiles,
                subtitle_text,
                None,
                context_slice,
            )
            .await
    }))
    .await;

    let mut records: Vec<SubtitleTranslation> = Vec::with_capacity(targets.len());
    let mut last_error: Option<TranslationError> = None;
    for ((index, target), result) in targets.iter().enumerate().zip(results) {
        let preferred = index == 0;
        match result {
            Ok(res) => {
                let record = res.into_record();
                if let Some(existing) = records
                    .iter_mut()
                    .find(|item| item.target_language == record.target_language)
                {
                    *existing = record;
                } else {
                    records.push(record);
                }
            }
            Err(error) => {
                state
                    .app
                    .content
                    .subtitle_output
                    .translation_failed_with_message(TranslationFailure {
                        subtitle_id,
                        code: error.code.into(),
                        detail: error.detail.clone(),
                        target_language: &target.target_language,
                        preferred,
                        message_id: &message_id,
                        source: &source,
                    });
                last_error = Some(error);
            }
        }
    }

    if records.is_empty() {
        let err = last_error.unwrap_or_else(|| TranslationError {
            code: "translation.not_configured",
            detail: "No translation target is configured".into(),
            retryable: false,
            retry_after: None,
        });
        return Err(LanDisplayError::new(
            StatusCode::BAD_GATEWAY,
            err.code,
            err.detail,
        ));
    }

    let saved = records.clone();
    let catalog_tx = state.app.content.conversation_catalog_tx.clone();
    db_call(Arc::clone(&state.app.content.db), move |db| {
        if db.replace_translations(subtitle_id, &saved)? {
            if db.take_history_trimmed() {
                publish_latest_catalog(db, &catalog_tx);
            } else if let Ok(Some(conv_id)) = db.subtitle_conversation_id(subtitle_id) {
                publish_conversation_delta(db, &catalog_tx, &conv_id);
            } else {
                publish_latest_catalog(db, &catalog_tx);
            }
        }
        Ok(())
    })
    .await
    .map_err(|error| {
        LanDisplayError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "translation.save_failed",
            error.to_string(),
        )
    })?;

    state
        .app
        .content
        .subtitle_output
        .translations_replaced_with_message(subtitle_id, records.clone(), &message_id, &source);

    Ok(Json(json!({
        "subtitle_id": subtitle_id,
        "translations": records,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SwitchLanguageSessionInput {
    pub mode: String,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub speaker_recognition_languages: Vec<String>,
    #[serde(default)]
    pub microphone_recognition_languages: Vec<String>,
    #[serde(default)]
    pub translation_mode: Option<String>,
    #[serde(default)]
    pub speaker_targets: Option<Vec<TranslationTargetConfig>>,
    #[serde(default)]
    pub microphone_targets: Option<Vec<TranslationTargetConfig>>,
    #[serde(default)]
    pub osc_translation_strategy: Option<String>,
}

pub(super) async fn switch_language_session(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(input): Json<SwitchLanguageSessionInput>,
) -> LanDisplayResult<Json<Value>> {
    ensure_translation_control_permission(&state, &headers)?;
    let global = state.app.config.config.read().expect("config lock").clone();
    let next_session = match input.mode.as_str() {
        "global" => ActiveLanguageSession::Global,
        "preset" => {
            let preset_id = input.preset_id.ok_or_else(|| {
                LanDisplayError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "language_session.invalid",
                    "preset_id is required for preset mode",
                )
            })?;
            select_session(
                CaptureStartInput {
                    language_preset_id: Some(preset_id),
                    language_override: None,
                },
                &global,
            )
            .map_err(|detail| {
                LanDisplayError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "language_session.invalid",
                    detail,
                )
            })?
        }
        "override" => {
            let override_config = LanguageOverrideInput {
                speaker_recognition_languages: input.speaker_recognition_languages,
                microphone_recognition_languages: input.microphone_recognition_languages,
                translation_mode: input
                    .translation_mode
                    .unwrap_or_else(|| global.translation.mode.clone()),
                speaker_targets: input
                    .speaker_targets
                    .unwrap_or_else(|| global.translation.speaker_targets.clone()),
                microphone_targets: input
                    .microphone_targets
                    .unwrap_or_else(|| global.translation.microphone_targets.clone()),
                osc_translation_strategy: input
                    .osc_translation_strategy
                    .unwrap_or_else(|| global.osc.translation_strategy.clone()),
            };
            select_session(
                CaptureStartInput {
                    language_preset_id: None,
                    language_override: Some(override_config),
                },
                &global,
            )
            .map_err(|detail| {
                LanDisplayError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "language_session.invalid",
                    detail,
                )
            })?
        }
        other => {
            return Err(LanDisplayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "language_session.invalid",
                format!("Unsupported language session mode: {other}"),
            ));
        }
    };
    switch_active_language_session(&state.app, next_session)
        .await
        .map_err(map_op_error)?;
    let control = build_control_state(&state.app);
    Ok(Json(json!({
        "translation_state": control.translation_state,
        "chatbox_state": control.chatbox_state,
    })))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct OscQuickPatch {
    pub enabled: Option<bool>,
    pub preserve_original_text: Option<bool>,
    pub translation_strategy: Option<String>,
    pub message_format: Option<ChatboxMessageFormat>,
    pub unitext_enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TranslationSettingsPatchInput {
    #[serde(default)]
    pub expected_revision: Option<String>,
    #[serde(default)]
    pub translation_mode: Option<String>,
    #[serde(default)]
    pub speaker_targets: Option<Vec<TranslationTargetConfig>>,
    #[serde(default)]
    pub microphone_targets: Option<Vec<TranslationTargetConfig>>,
    #[serde(default)]
    pub speaker_recognition_languages: Option<Vec<String>>,
    #[serde(default)]
    pub microphone_recognition_languages: Option<Vec<String>>,
    #[serde(default)]
    pub apply_preset_id: Option<String>,
    #[serde(default)]
    pub save_as_preset_name: Option<String>,
    #[serde(default)]
    pub osc_quick: Option<OscQuickPatch>,
}

pub(super) async fn patch_translation_settings(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(input): Json<TranslationSettingsPatchInput>,
) -> LanDisplayResult<Json<Value>> {
    ensure_translation_control_permission(&state, &headers)?;
    let touches_language_or_translation = input.apply_preset_id.is_some()
        || input.translation_mode.is_some()
        || input.speaker_targets.is_some()
        || input.microphone_targets.is_some()
        || input.speaker_recognition_languages.is_some()
        || input.microphone_recognition_languages.is_some();

    let mut candidate = {
        let mut cfg = state.app.config.config.read().expect("config lock").clone();
        cfg.resolve_model_assignments();
        cfg
    };

    if let Some(preset_id) = input.apply_preset_id.as_deref() {
        let preset = candidate
            .language_presets
            .iter()
            .find(|p| p.id == preset_id)
            .cloned()
            .ok_or_else(|| {
                LanDisplayError::new(
                    StatusCode::NOT_FOUND,
                    "settings.preset_not_found",
                    "Language preset does not exist",
                )
            })?;
        candidate.asr.speaker_languages = preset.speaker_recognition_languages;
        candidate.asr.microphone_languages = preset.microphone_recognition_languages;
        candidate.translation.mode = preset.translation_mode;
        candidate.translation.speaker_targets = preset.speaker_targets;
        candidate.translation.microphone_targets = preset.microphone_targets;
        candidate.osc.translation_strategy = preset.osc_translation_strategy;
    }

    if let Some(mode) = input.translation_mode {
        candidate.translation.mode = mode;
    }
    if let Some(mut targets) = input.speaker_targets {
        hydrate_and_validate_target_profiles(&candidate, &mut targets)?;
        candidate.translation.speaker_targets = targets;
    }
    if let Some(mut targets) = input.microphone_targets {
        hydrate_and_validate_target_profiles(&candidate, &mut targets)?;
        candidate.translation.microphone_targets = targets;
    }
    if let Some(langs) = input.speaker_recognition_languages {
        candidate.asr.speaker_languages = langs;
    }
    if let Some(langs) = input.microphone_recognition_languages {
        candidate.asr.microphone_languages = langs;
    }
    if let Some(osc_quick) = input.osc_quick {
        if let Some(enabled) = osc_quick.enabled {
            candidate.osc.enabled = enabled;
        }
        if let Some(preserve) = osc_quick.preserve_original_text {
            candidate.osc.preserve_original_text = preserve;
        }
        if let Some(strategy) = osc_quick.translation_strategy {
            candidate.osc.translation_strategy = strategy;
        }
        if let Some(format) = osc_quick.message_format {
            if format == ChatboxMessageFormat::Custom && candidate.osc.custom_format.is_none() {
                candidate.osc.custom_format = Some("{original} / {translation}".into());
            }
            candidate.osc.message_format = format;
        }
        if let Some(unitext_enabled) = osc_quick.unitext_enabled
            && candidate.features.unitext
        {
            candidate.unitext.enabled = unitext_enabled;
        }
    }

    let mut saved_preset_id: Option<String> = None;
    if let Some(raw_name) = input.save_as_preset_name {
        let name = raw_name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Err(LanDisplayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "settings.invalid_preset_name",
                "Preset name must be 1 to 40 characters without control characters",
            ));
        }
        if let Some(existing) = candidate
            .language_presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(name))
        {
            existing.name = name.to_owned();
            existing.speaker_recognition_languages = candidate.asr.speaker_languages.clone();
            existing.microphone_recognition_languages = candidate.asr.microphone_languages.clone();
            existing.translation_mode = candidate.translation.mode.clone();
            existing.speaker_targets = candidate.translation.speaker_targets.clone();
            existing.microphone_targets = candidate.translation.microphone_targets.clone();
            existing.osc_translation_strategy = candidate.osc.translation_strategy.clone();
            saved_preset_id = Some(existing.id.clone());
        } else {
            if candidate.language_presets.len() >= 5 {
                return Err(LanDisplayError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "settings.preset_limit_reached",
                    "Language presets cannot exceed 5 entries",
                ));
            }
            let new_id = uuid::Uuid::new_v4().to_string();
            candidate.language_presets.push(LanguagePreset {
                id: new_id.clone(),
                name: name.to_owned(),
                speaker_recognition_languages: candidate.asr.speaker_languages.clone(),
                microphone_recognition_languages: candidate.asr.microphone_languages.clone(),
                translation_mode: candidate.translation.mode.clone(),
                speaker_targets: candidate.translation.speaker_targets.clone(),
                microphone_targets: candidate.translation.microphone_targets.clone(),
                osc_translation_strategy: candidate.osc.translation_strategy.clone(),
            });
            saved_preset_id = Some(new_id);
        }
    }

    candidate.resolve_model_assignments();
    apply_validated_candidate_update(&state.app, candidate, input.expected_revision)
        .await
        .map_err(map_op_error)?;

    if let Some(preset_id) = saved_preset_id {
        let latest_global = state.app.config.config.read().expect("config lock").clone();
        if let Ok(next_session) = select_session(
            CaptureStartInput {
                language_preset_id: Some(preset_id),
                language_override: None,
            },
            &latest_global,
        ) {
            switch_active_language_session(&state.app, next_session)
                .await
                .map_err(map_op_error)?;
        }
    } else if touches_language_or_translation {
        let active_is_non_global = !matches!(
            *state
                .app
                .config
                .language_session
                .read()
                .expect("language session lock"),
            ActiveLanguageSession::Global
        );
        if active_is_non_global {
            switch_active_language_session(&state.app, ActiveLanguageSession::Global)
                .await
                .map_err(map_op_error)?;
        }
    }

    let control = build_control_state(&state.app);
    Ok(Json(json!({
        "translation_state": control.translation_state,
        "chatbox_state": control.chatbox_state,
    })))
}

fn hydrate_and_validate_target_profiles(
    current: &crate::config::AppConfig,
    targets: &mut [TranslationTargetConfig],
) -> LanDisplayResult<()> {
    for target in targets {
        if !target.use_default_model
            && target.backend == crate::config::TranslationBackend::Api
            && let Some(profile_id) = target.profile_id.as_deref()
        {
            if crate::providers::find_profile(&current.asr.api_profiles, profile_id).is_none() {
                return Err(LanDisplayError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "settings.unknown_profile",
                    format!("Unknown translation API profile: {profile_id}"),
                ));
            }
            if target.model.trim().is_empty() {
                let fallback = target
                    .model_by_profile
                    .get(profile_id)
                    .cloned()
                    .filter(|m| !m.trim().is_empty())
                    .or_else(|| {
                        (current.model_defaults.translation.profile_id.as_deref()
                            == Some(profile_id)
                            && !current.model_defaults.translation.model.trim().is_empty())
                        .then(|| current.model_defaults.translation.model.clone())
                    })
                    .or_else(|| {
                        (current.model_defaults.text.profile_id.as_deref() == Some(profile_id)
                            && !current.model_defaults.text.model.trim().is_empty())
                        .then(|| current.model_defaults.text.model.clone())
                    });
                if let Some(model) = fallback {
                    target.model = model;
                }
            }
        }
    }
    Ok(())
}
