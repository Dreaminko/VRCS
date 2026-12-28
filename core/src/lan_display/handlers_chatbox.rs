use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_ops::chatbox as chatbox_ops;
use crate::app_ops::osc as osc_ops;
use crate::app_ops::translation::translate_chatbox_text;
use crate::chatbox::{
    ChatboxComposeInput, ChatboxMessageFormat, ChatboxOutputTarget, ChatboxOverflowPolicy,
    ChatboxPreferences, ChatboxSendMode, ChatboxTranslationOrigin, compact_text,
    preview_chatbox_with_limit,
};
use crate::config::FeatureKey;

use super::security::ensure_chatbox_permission;
use super::{LanDisplayError, LanDisplayResult, LanDisplayState, map_op_error};

pub(super) async fn update_preferences(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(prefs): Json<ChatboxPreferences>,
) -> LanDisplayResult<Json<Value>> {
    ensure_chatbox_permission(&state, &headers)?;
    if prefs.target_language.chars().count() > crate::providers::MAX_TRANSLATION_LANGUAGE_LENGTH
        || prefs.target_language.chars().any(char::is_control)
    {
        return Err(LanDisplayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "chatbox.invalid_language",
            "Language code cannot contain control characters or exceed the maximum length",
        ));
    }
    *state
        .app
        .content
        .chatbox_preferences
        .write()
        .expect("chatbox preferences lock") = prefs.clone();
    Ok(Json(json!(prefs)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TranslateDraftInput {
    text: String,
    #[serde(default)]
    source_language: Option<String>,
    #[serde(default)]
    target_language: Option<String>,
}

pub(super) async fn translate_draft(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(input): Json<TranslateDraftInput>,
) -> LanDisplayResult<Json<Value>> {
    ensure_chatbox_permission(&state, &headers)?;
    let trimmed = compact_text(&input.text);
    if trimmed.is_empty() {
        return Err(LanDisplayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "chatbox.missing_original",
            "Enter text before translating",
        ));
    }
    let result = translate_chatbox_text(
        &state.app,
        &trimmed,
        input.source_language.as_deref(),
        input.target_language.as_deref(),
    )
    .await
    .map_err(|error| {
        let status = if error.code == "translation.context_load_failed" {
            StatusCode::INTERNAL_SERVER_ERROR
        } else if error.retryable {
            StatusCode::BAD_GATEWAY
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        LanDisplayError::new(status, error.code, error.detail)
    })?;
    Ok(Json(json!(result.into_record())))
}

pub(super) async fn preview_draft(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(input): Json<ChatboxComposeInput>,
) -> LanDisplayResult<Json<Value>> {
    ensure_chatbox_permission(&state, &headers)?;
    let (send_osc, send_unitext) = chatbox_ops::resolve_outputs(
        state.app.integrations.osc.is_enabled(),
        state.app.integrations.unitext.is_enabled(),
        input.output_target,
    );
    let enforce_osc_limit = send_osc || !send_unitext;
    let preview = preview_chatbox_with_limit(&input, enforce_osc_limit).map_err(|error| {
        LanDisplayError::new(StatusCode::UNPROCESSABLE_ENTITY, error.code, error.detail)
    })?;
    Ok(Json(json!(preview)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MobileChatboxSendInput {
    pub original: String,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub translation_origin: Option<ChatboxTranslationOrigin>,
    #[serde(default)]
    pub source_language: Option<String>,
    #[serde(default)]
    pub target_language: Option<String>,
    pub send_mode: ChatboxSendMode,
    #[serde(default)]
    pub output_target: ChatboxOutputTarget,
    #[serde(default)]
    pub message_format: Option<ChatboxMessageFormat>,
    #[serde(default)]
    pub custom_format: Option<String>,
    #[serde(default)]
    pub overflow_policy: Option<ChatboxOverflowPolicy>,
    #[serde(default)]
    pub auto_translate: bool,
}

struct TypingGuard {
    port: u16,
    active: bool,
}

impl TypingGuard {
    async fn start(port: u16) -> Self {
        let _ = crate::osc::send_typing(port, true).await;
        Self { port, active: true }
    }

    async fn clear_if_active(&mut self) {
        if self.active {
            self.active = false;
            let _ = crate::osc::send_typing(self.port, false).await;
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TypingGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = crate::osc::send_typing_sync(self.port, false);
        }
    }
}

pub(super) async fn send_message(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    Json(input): Json<MobileChatboxSendInput>,
) -> LanDisplayResult<Json<Value>> {
    ensure_chatbox_permission(&state, &headers)?;
    let osc_cfg = {
        let global = state.app.config.config.read().expect("config lock").clone();
        state
            .app
            .config
            .language_session
            .read()
            .expect("language session lock")
            .apply_to(&global)
            .osc
    };
    let (send_osc, send_unitext) = chatbox_ops::resolve_outputs(
        state.app.integrations.osc.is_enabled(),
        state.app.integrations.unitext.is_enabled(),
        input.output_target,
    );
    if !send_osc && !send_unitext {
        return Err(LanDisplayError::new(
            StatusCode::CONFLICT,
            "chatbox.output_disabled",
            "Enable OSC or UniText before sending",
        ));
    }

    let mut translation = input.translation;
    let mut translation_origin = input.translation_origin;
    let mut source_language = input.source_language;
    let mut target_language = input.target_language;
    let mut typing_guard = None;

    let needs_auto_translate = input.auto_translate
        && input.send_mode != ChatboxSendMode::Original
        && translation
            .as_deref()
            .is_none_or(|value| value.trim().is_empty());

    if needs_auto_translate {
        let text = compact_text(&input.original);
        if text.is_empty() {
            return Err(LanDisplayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "chatbox.missing_original",
                "Original text is required",
            ));
        }
        if send_osc && osc_cfg.port != osc_cfg.inbound.port {
            typing_guard = Some(TypingGuard::start(osc_cfg.port).await);
        }
        let translated = translate_chatbox_text(
            &state.app,
            &text,
            source_language.as_deref(),
            target_language.as_deref(),
        )
        .await
        .map_err(|error| {
            LanDisplayError::new(StatusCode::UNPROCESSABLE_ENTITY, error.code, error.detail)
        })?;
        translation = Some(translated.text);
        translation_origin = Some(ChatboxTranslationOrigin {
            provider: translated.provider,
            model: translated.model,
        });
        source_language = translated.source_language;
        target_language = Some(translated.target_language);
    }

    let message_format = input.message_format.unwrap_or(osc_cfg.message_format);
    let custom_format = match message_format {
        ChatboxMessageFormat::Custom => input.custom_format.or(osc_cfg.custom_format),
        _ => None,
    };
    let compose = ChatboxComposeInput {
        original: input.original,
        translation,
        translation_origin,
        source_language,
        target_language,
        send_mode: input.send_mode,
        output_target: input.output_target,
        message_format,
        custom_format,
        overflow_policy: input.overflow_policy.unwrap_or(osc_cfg.overflow_policy),
    };

    let res = chatbox_ops::send_input(&state.app, compose, "lan_display").await;
    if let Some(guard) = typing_guard.as_mut() {
        if res.is_ok() && send_osc {
            guard.disarm();
        } else {
            guard.clear_if_active().await;
        }
    }
    res.map(Json).map_err(map_op_error)
}

pub(super) async fn clear_unitext(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
) -> LanDisplayResult<Json<Value>> {
    ensure_chatbox_permission(&state, &headers)?;
    let features = state
        .app
        .config
        .config
        .read()
        .expect("config lock")
        .features
        .clone();
    if !FeatureKey::Unitext.enabled(&features) {
        return Err(LanDisplayError::new(
            StatusCode::CONFLICT,
            "feature.disabled",
            "UniText feature is disabled",
        ));
    }
    osc_ops::clear_unitext(&state.app)
        .map(|()| Json(json!({ "cleared": true })))
        .map_err(|err| LanDisplayError::new(StatusCode::CONFLICT, err.code, err.detail))
}
