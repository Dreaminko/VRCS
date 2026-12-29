use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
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

struct FilteredSubtitlesPage {
    conversation_id: Option<String>,
    subtitles: Vec<Subtitle>,
    has_more: bool,
    next_before_id: Option<i64>,
}

fn load_filtered_subtitles_page(
    db: &crate::db::Database,
    filter_cfg: &LanDisplayConfig,
    limit: u32,
    before_id: Option<i64>,
) -> crate::error::AppResult<FilteredSubtitlesPage> {
    let catalog = db.conversation_catalog()?;
    let active_id = catalog
        .conversations
        .iter()
        .find(|c| c.active)
        .map(|c| c.id.clone());
    let clamped_limit = limit.clamp(10, 500);
    let batch_size = clamped_limit.clamp(10, 200).saturating_mul(2);
    let mut collected: Vec<Subtitle> = Vec::with_capacity(clamped_limit as usize + 1);
    let mut cursor = before_id;
    let mut exhausted = false;

    for _ in 0..8 {
        let raw_batch = if let Some(ref conv_id) = active_id {
            match db.conversation_subtitles(conv_id, batch_size, cursor)? {
                Some(page) => page.items,
                None => Vec::new(),
            }
        } else {
            match cursor {
                Some(bid) => db.subtitle_history_before(batch_size, bid)?,
                None => db.subtitle_history(batch_size)?,
            }
        };
        if raw_batch.is_empty() {
            exhausted = true;
            break;
        }
        let last_raw_id = raw_batch.last().and_then(|s| s.id);
        let reached_end = (raw_batch.len() as u32) < batch_size;
        for sub in raw_batch {
            if source_allowed(filter_cfg, &sub.source) {
                collected.push(sub);
                if collected.len() > clamped_limit as usize {
                    break;
                }
            }
        }
        if collected.len() > clamped_limit as usize {
            break;
        }
        if reached_end || last_raw_id.is_none() || last_raw_id == cursor {
            exhausted = true;
            break;
        }
        cursor = last_raw_id;
    }

    let has_more = if collected.len() > clamped_limit as usize {
        collected.truncate(clamped_limit as usize);
        true
    } else {
        !exhausted && cursor.is_some()
    };
    let next_before_id = if has_more {
        collected.last().and_then(|s| s.id).or(cursor)
    } else {
        None
    };
    collected.reverse();
    Ok(FilteredSubtitlesPage {
        conversation_id: active_id,
        subtitles: collected,
        has_more,
        next_before_id,
    })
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
    let page = match state
        .app
        .content
        .db_read_call(move |db| load_filtered_subtitles_page(db, &filter_cfg, limit, None))
        .await
    {
        Ok(page) => page,
        Err(error) => {
            return super::json_error(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "lan_display.db_read_failed",
                error.to_string(),
            );
        }
    };

    let subtitles_json: Vec<Value> = page.subtitles.into_iter().map(serialize_subtitle).collect();
    let control_state = build_control_state(&state.app);
    let capture_state = build_capture_state_json(&state.app);

    let mut response = Json(json!({
        "conversation_id": page.conversation_id,
        "subtitles": subtitles_json,
        "has_more": page.has_more,
        "next_before_id": page.next_before_id,
        "capture_state": capture_state,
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

#[derive(Deserialize, Default)]
pub(super) struct SubtitlesPageQuery {
    #[serde(default)]
    pub before_id: Option<i64>,
    #[serde(default)]
    pub limit: Option<u32>,
}

pub(super) async fn get_subtitles_page(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Query(query): Query<SubtitlesPageQuery>,
) -> Response {
    if let Err(err) = ensure_authenticated(&state, &headers) {
        return err.into_response();
    }
    let cfg = state.effective_lan_display_config();
    let default_limit = u32::from(cfg.history_limit.clamp(10, 500));
    let limit = query.limit.unwrap_or(default_limit).clamp(10, 200);
    let before_id = query.before_id;
    let filter_cfg = cfg.clone();
    let page = match state
        .app
        .content
        .db_read_call(move |db| load_filtered_subtitles_page(db, &filter_cfg, limit, before_id))
        .await
    {
        Ok(page) => page,
        Err(error) => {
            return super::json_error(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "lan_display.db_read_failed",
                error.to_string(),
            );
        }
    };
    let subtitles_json: Vec<Value> = page.subtitles.into_iter().map(serialize_subtitle).collect();
    let mut response = Json(json!({
        "conversation_id": page.conversation_id,
        "subtitles": subtitles_json,
        "has_more": page.has_more,
        "next_before_id": page.next_before_id,
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn build_capture_state_json(app: &Arc<AppState>) -> Value {
    let microphone_enabled = app
        .config
        .config
        .read()
        .expect("config lock")
        .audio
        .microphone
        .mode
        != "disabled";
    let speaker_running = app.capture.speaker_pipeline.running();
    let microphone_running = app.capture.microphone_pipeline.running();
    let capture_requested = app.capture.capture_requested.load(Ordering::SeqCst);
    let network_running = {
        let running = app.capture.network_session.running();
        let (_, _, text, _) = app.capture.network_session.health_snapshot();
        let receiving_text = text
            .as_ref()
            .is_some_and(|status| status.phase != "failed" && status.phase != "stopped");
        capture_requested && running && receiving_text
    };
    let vrchat_mute_sync = app.integrations.vrchat_mute_sync.status();
    let microphone_capture_state =
        if capture_requested && microphone_enabled && vrchat_mute_sync.muted == Some(true) {
            "paused_vrchat_muted"
        } else if microphone_running {
            "running"
        } else {
            "stopped"
        };
    json!({
        "capture_requested": capture_requested,
        "capture_running": speaker_running || microphone_running || network_running,
        "microphone_capture_state": microphone_capture_state,
    })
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

fn resolve_profile_default_model(
    global: &AppConfig,
    profile_id: &str,
    custom_local_models: &[Value],
) -> Option<String> {
    for binding in [
        &global.model_defaults.translation,
        &global.model_defaults.text,
    ] {
        if binding.profile_id.as_deref() == Some(profile_id) && !binding.model.trim().is_empty() {
            return Some(binding.model.clone());
        }
    }
    let all_targets = global
        .translation
        .speaker_targets
        .iter()
        .chain(global.translation.microphone_targets.iter())
        .chain(
            global
                .language_presets
                .iter()
                .flat_map(|p| p.speaker_targets.iter().chain(p.microphone_targets.iter())),
        );
    for target in all_targets {
        if target.profile_id.as_deref() == Some(profile_id) && !target.model.trim().is_empty() {
            return Some(target.model.clone());
        }
        if let Some(saved) = target.model_by_profile.get(profile_id)
            && !saved.trim().is_empty()
        {
            return Some(saved.clone());
        }
    }
    if profile_id == providers::managed_llama_profile().id {
        return custom_local_models
            .first()
            .and_then(|m| m["id"].as_str())
            .map(str::to_owned);
    }
    None
}

fn build_translation_state_json(
    app: &Arc<AppState>,
    global: &AppConfig,
    effective: &AppConfig,
    language_session: &crate::language_session::ActiveLanguageSession,
    revision: String,
) -> Value {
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
                "requires_model": providers::supports_llm_models(profile),
                "default_model": resolve_profile_default_model(global, &profile.id, &custom_local_models),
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
            "requires_model": providers::supports_llm_models(&built_in_index),
            "default_model": resolve_profile_default_model(global, &built_in_index.id, &custom_local_models),
            "supported_languages": supported_languages,
        }));
    }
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
                "requires_model": providers::supports_llm_models(&llama_prof),
                "default_model": resolve_profile_default_model(global, &llama_prof.id, &custom_local_models),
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
