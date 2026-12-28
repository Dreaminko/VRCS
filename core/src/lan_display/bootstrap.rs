use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::config::{AppConfig, LanDisplayConfig, QWEN_MANAGED_BACKEND};
use crate::models::Subtitle;
use crate::providers;
use crate::runtime::{AppState, revision_token_for};
use crate::translation::SUPPORTED_LANGUAGE_CODES;

use super::LanDisplayState;
use super::security::ensure_authenticated;

pub(super) fn source_allowed(config: &LanDisplayConfig, source: &str) -> bool {
    match source {
        "speaker" => config.include_speaker,
        "microphone" => config.include_microphone,
        "chatbox" | "vrchat_chatbox" => config.include_chatbox,
        "world" => true,
        _ => config.include_speaker,
    }
}

pub(super) async fn get_bootstrap(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(err) = ensure_authenticated(&state, &headers) {
        return err.into_response();
    }
    let cfg = state.effective_lan_display_config();
    let limit = u32::from(cfg.history_limit.clamp(10, 500));
    let filter_cfg = cfg.clone();
    let (conversation_id, subtitles) = match state
        .app
        .content
        .db_read_call(move |db| {
            let catalog = db.conversation_catalog()?;
            let active_id = catalog
                .conversations
                .iter()
                .find(|c| c.active)
                .map(|c| c.id.clone());
            let mut items = if let Some(ref conv_id) = active_id {
                db.conversation_subtitles(conv_id, limit.saturating_mul(2), None)?
                    .map(|page| page.items)
                    .unwrap_or_default()
            } else {
                db.subtitle_history(limit.saturating_mul(2))?
            };
            items.retain(|sub| source_allowed(&filter_cfg, &sub.source));
            if items.len() > limit as usize {
                items.truncate(limit as usize);
            }
            items.reverse();
            Ok((active_id, items))
        })
        .await
    {
        Ok(pair) => pair,
        Err(error) => {
            return super::json_error(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "lan_display.db_read_failed",
                error.to_string(),
            );
        }
    };

    let subtitles_json: Vec<Value> = subtitles.into_iter().map(serialize_subtitle).collect();
    let control_state = build_control_state(&state.app);

    let mut response = Json(json!({
        "conversation_id": conversation_id,
        "subtitles": subtitles_json,
        "host_config": build_host_config_json(&cfg),
        "ruby": control_state.ruby,
        "chatbox_state": control_state.chatbox_state,
        "translation_state": control_state.translation_state,
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn serialize_subtitle(subtitle: Subtitle) -> Value {
    let source = subtitle.source.clone();
    let text = subtitle.text.clone();
    let mut val = json!(subtitle);
    if source != "world" {
        crate::attach_detected_language_json(&mut val, &text);
    }
    val
}

pub(super) fn build_host_config_json(cfg: &LanDisplayConfig) -> Value {
    json!({
        "show_partials": cfg.show_partials,
        "show_translation_partials": cfg.show_translation_partials,
        "include_speaker": cfg.include_speaker,
        "include_microphone": cfg.include_microphone,
        "include_chatbox": cfg.include_chatbox,
        "effective_permissions": {
            "allow_chatbox_send": cfg.permissions.allow_chatbox_send,
            "allow_translation_control": cfg.permissions.allow_translation_control,
        }
    })
}

pub(super) struct ControlStateSnapshot {
    pub(super) ruby: Value,
    pub(super) chatbox_state: Value,
    pub(super) translation_state: Value,
}

pub(super) fn build_control_state(app: &Arc<AppState>) -> ControlStateSnapshot {
    let snapshot = app.config.committed_snapshot();
    let revision = revision_token_for(&app.config, snapshot.revision);
    let global = (*snapshot.config).clone();
    let language_session = app
        .config
        .language_session
        .read()
        .expect("language session lock")
        .clone();
    let effective = language_session.apply_to(&global);

    let ruby = json!({
        "enabled": effective.ruby.enabled,
        "surface_enabled": effective.ruby.surfaces.lan_display,
        "dictionary_ready": app.config.ruby_service.is_dictionary_ready(),
        "font_scale": effective.ruby.font_scale,
        "script": effective.ruby.languages.ja.script,
    });

    let chatbox_prefs = app
        .content
        .chatbox_preferences
        .read()
        .expect("chatbox preferences lock")
        .clone();
    let mute_status = app.integrations.vrchat_mute_sync.status();
    let chatbox_state = json!({
        "osc_enabled": app.integrations.osc.is_enabled(),
        "unitext_enabled": app.integrations.unitext.is_enabled(),
        "unitext_feature_enabled": effective.features.unitext,
        "message_format": effective.osc.message_format,
        "custom_format": effective.osc.custom_format,
        "osc_overflow_policy": effective.osc.overflow_policy,
        "preserve_original_text": effective.osc.preserve_original_text,
        "preferences": chatbox_prefs,
        "vrchat_mute_status": mute_status,
        "player_name": (!effective.vrchat_player_id.trim().is_empty())
            .then(|| effective.vrchat_player_id.trim().to_owned()),
    });

    let translation_state =
        build_translation_state_json(app, &global, &effective, &language_session, revision);

    ControlStateSnapshot {
        ruby,
        chatbox_state,
        translation_state,
    }
}

fn build_translation_state_json(
    app: &Arc<AppState>,
    global: &AppConfig,
    effective: &AppConfig,
    language_session: &crate::language_session::ActiveLanguageSession,
    revision: String,
) -> Value {
    let built_in_index = providers::managed_index_translate_profile();
    let mut translation_profiles: Vec<Value> = global
        .asr
        .api_profiles
        .iter()
        .filter(|profile| {
            profile
                .enabled_capabilities
                .iter()
                .any(|cap| cap == providers::CAPABILITY_TEXT_TRANSLATION)
        })
        .map(|profile| {
            let supported_languages = providers::definition(&profile.provider)
                .map(|def| def.capabilities.supported_languages)
                .unwrap_or(&[]);
            json!({
                "id": profile.id,
                "name": profile.name,
                "provider": profile.provider,
                "is_local": profile.is_local,
                "managed": false,
                "supported_languages": supported_languages,
            })
        })
        .collect();
    if !translation_profiles
        .iter()
        .any(|item| item["id"].as_str() == Some(built_in_index.id.as_str()))
    {
        let supported_languages = providers::definition(&built_in_index.provider)
            .map(|def| def.capabilities.supported_languages)
            .unwrap_or(&[]);
        translation_profiles.push(json!({
            "id": built_in_index.id,
            "name": built_in_index.name,
            "provider": built_in_index.provider,
            "is_local": built_in_index.is_local,
            "managed": true,
            "supported_languages": supported_languages,
        }));
    }

    let plamo_ready = app.content.local_translation_models.status().status == "ready";
    let custom_local_models: Vec<Value> = app
        .content
        .local_llama_models
        .list()
        .into_iter()
        .filter(|m| {
            m.record
                .capabilities
                .iter()
                .any(|c| c == providers::CAPABILITY_TEXT_TRANSLATION)
        })
        .map(|m| {
            json!({
                "id": m.record.id,
                "name": m.record.name,
            })
        })
        .collect();
    if !custom_local_models.is_empty() {
        let llama_prof = providers::managed_llama_profile();
        if !translation_profiles
            .iter()
            .any(|item| item["id"].as_str() == Some(llama_prof.id.as_str()))
        {
            translation_profiles.push(json!({
                "id": llama_prof.id,
                "name": llama_prof.name,
                "provider": llama_prof.provider,
                "is_local": true,
                "managed": true,
                "supported_languages": [],
            }));
        }
    }

    let (recognition_mode, recognition_languages) = resolve_recognition_constraints(effective);

    json!({
        "revision": revision,
        "language_session": language_session,
        "language_presets": global.language_presets,
        "translation_mode": effective.translation.mode,
        "default_model_selection": effective.model_defaults.translation,
        "speaker_targets": effective.translation.speaker_targets,
        "microphone_targets": effective.translation.microphone_targets,
        "speaker_recognition_languages": effective.asr.speaker_languages,
        "microphone_recognition_languages": effective.asr.microphone_languages,
        "recognition_mode": recognition_mode,
        "supported_recognition_languages": recognition_languages,
        "supported_translation_languages": &SUPPORTED_LANGUAGE_CODES[..],
        "plamo_supported_languages": &providers::PLAMO_SUPPORTED_LANGUAGE_CODES[..],
        "plamo_model_id": providers::PLAMO_MODEL_ID,
        "plamo_ready": plamo_ready,
        "translation_profiles": translation_profiles,
        "custom_local_models": custom_local_models,
        "osc": {
            "enabled": effective.osc.enabled,
            "preserve_original_text": effective.osc.preserve_original_text,
            "translation_strategy": effective.osc.translation_strategy,
            "message_format": effective.osc.message_format,
            "port": effective.osc.port,
            "inbound_enabled": effective.osc.inbound.enabled,
            "inbound_port": effective.osc.inbound.port,
        },
        "unitext": {
            "feature_enabled": effective.features.unitext,
            "enabled": effective.unitext.enabled,
            "port": effective.unitext.port,
        }
    })
}

fn resolve_recognition_constraints(
    effective: &AppConfig,
) -> (providers::RecognitionLanguageSupport, Vec<&'static str>) {
    if effective.asr.backend == QWEN_MANAGED_BACKEND {
        return (
            providers::RecognitionLanguageSupport::Single,
            crate::config::ASR_LANGUAGES.to_vec(),
        );
    }
    if let Some((_, service)) = providers::recognition_service(&effective.asr.backend) {
        let mode = service.recognition_language_mode;
        let codes = if mode == providers::RecognitionLanguageSupport::AutoOnly {
            Vec::new()
        } else if !service.recognition_languages.is_empty() {
            service.recognition_languages.to_vec()
        } else {
            crate::config::ASR_LANGUAGES.to_vec()
        };
        return (mode, codes);
    }
    (
        providers::RecognitionLanguageSupport::Single,
        crate::config::ASR_LANGUAGES.to_vec(),
    )
}
