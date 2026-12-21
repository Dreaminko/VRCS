use std::sync::Arc;

use serde_json::{Value, json};

use crate::chatbox::{
    CHATBOX_LIMIT, ChatboxComposeInput, ChatboxMessage, ChatboxMessageFormat, ChatboxOutputTarget,
    ChatboxSendMode, ChatboxTranslationOrigin, NewChatboxMessage, compact_text,
    preview_chatbox_with_limit,
};
use crate::conversation_catalog::{publish_conversation_delta, publish_latest_catalog};
use crate::db::db_call;
use crate::models::{Subtitle, SubtitleTranslation, now_iso8601};
use crate::osc::ManualSendError;
use crate::runtime::{OutputContext, ServiceContext};

use super::{AppOpError, AppOpErrorKind, AppOpResult};

pub(crate) fn resolve_outputs(
    osc_enabled: bool,
    unitext_enabled: bool,
    target: ChatboxOutputTarget,
) -> (bool, bool) {
    match (osc_enabled, unitext_enabled) {
        (true, true) => match target {
            ChatboxOutputTarget::Osc => (true, false),
            ChatboxOutputTarget::Unitext => (false, true),
            ChatboxOutputTarget::Both => (true, true),
        },
        other => other,
    }
}

pub(crate) fn osc_inbound_callback(state: ServiceContext) -> crate::osc::InboundChatboxCallback {
    Arc::new(move |text| {
        let state = state.clone();
        Box::pin(async move { process_osc_inbound_chatbox(&state, text).await })
    })
}

struct TypingIndicatorGuard {
    port: u16,
    active: bool,
}

impl TypingIndicatorGuard {
    fn new(port: u16) -> Self {
        Self { port, active: true }
    }

    fn disarm(&mut self) {
        self.active = false;
    }

    async fn clear(&mut self) {
        if self.active {
            self.active = false;
            let _ = crate::osc::send_typing(self.port, false).await;
        }
    }
}

impl Drop for TypingIndicatorGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = crate::osc::send_typing_sync(self.port, false);
        }
    }
}

pub(crate) async fn process_osc_inbound_chatbox(
    state: &ServiceContext,
    text: String,
) -> Result<(), String> {
    let text = compact_text(&text);
    let compact_len = text.chars().count();
    if compact_len == 0 {
        return Err("Enter text before sending".into());
    }
    if compact_len > crate::chatbox::MAX_TEXT_LENGTH {
        return Err(format!(
            "Chatbox text must be at most {} characters",
            crate::chatbox::MAX_TEXT_LENGTH
        ));
    }

    let prefs = state
        .content
        .chatbox_preferences
        .read()
        .expect("chatbox preferences lock")
        .clone();
    let (osc_config, effective_target_language) = {
        let global = state.config.config.read().expect("config lock").clone();
        let effective = state
            .config
            .language_session
            .read()
            .expect("language session lock")
            .apply_to(&global);
        let target = if prefs.follow_translation_settings {
            effective
                .translation
                .microphone_targets
                .first()
                .map(|t| t.target_language.clone())
        } else {
            let trimmed = prefs.target_language.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        (effective.osc, target)
    };

    let (send_osc, send_unitext) = resolve_outputs(
        state.integrations.osc.is_enabled(),
        state.integrations.unitext.is_enabled(),
        prefs.output_target,
    );
    if !send_osc && !send_unitext {
        return Err("Enable OSC or UniText in Settings before sending".into());
    }

    let mut typing_guard = None;
    let mut send_mode = prefs.send_mode;
    let mut translation = None;
    let mut translation_origin = None;
    let mut source_language = None;
    let mut target_language = effective_target_language.clone();

    if send_mode != ChatboxSendMode::Original {
        if send_osc && osc_config.port != osc_config.inbound.port {
            let _ = crate::osc::send_typing(osc_config.port, true).await;
            typing_guard = Some(TypingIndicatorGuard::new(osc_config.port));
        }
        match super::translation::translate_chatbox_text(
            state,
            &text,
            None,
            effective_target_language.as_deref(),
        )
        .await
        {
            Ok(result) => {
                translation = Some(result.text);
                translation_origin = Some(ChatboxTranslationOrigin {
                    provider: result.provider,
                    model: result.model,
                });
                source_language = result.source_language;
                target_language = Some(result.target_language);
            }
            Err(error) => {
                tracing::warn!(
                    code = error.code,
                    detail = %error.detail,
                    "OSC inbound Chatbox translation failed; falling back to original text"
                );
                send_mode = ChatboxSendMode::Original;
            }
        }
    }

    let input = ChatboxComposeInput {
        original: text,
        translation,
        translation_origin,
        source_language,
        target_language,
        send_mode,
        output_target: prefs.output_target,
        message_format: osc_config.message_format,
        custom_format: (osc_config.message_format == ChatboxMessageFormat::Custom)
            .then_some(osc_config.custom_format)
            .flatten(),
        overflow_policy: osc_config.overflow_policy,
    };
    let output_ctx = OutputContext {
        content: Arc::clone(&state.content),
        integrations: Arc::clone(&state.integrations),
    };
    let (result, osc_sent) = send_input_with_outcome(&output_ctx, input, "osc_inbound").await;
    if let Some(guard) = typing_guard.as_mut() {
        if osc_sent {
            guard.disarm();
        } else {
            guard.clear().await;
        }
    }
    result.map(|_| ()).map_err(|error| error.detail)
}

pub(crate) async fn send_input(
    state: &OutputContext,
    input: ChatboxComposeInput,
    source: &str,
) -> AppOpResult<Value> {
    send_input_with_outcome(state, input, source).await.0
}

async fn send_input_with_outcome(
    state: &OutputContext,
    input: ChatboxComposeInput,
    source: &str,
) -> (AppOpResult<Value>, bool) {
    let (send_osc, send_unitext) = resolve_outputs(
        state.integrations.osc.is_enabled(),
        state.integrations.unitext.is_enabled(),
        input.output_target,
    );
    let enforce_osc_limit = send_osc || !send_unitext;
    let preview = match preview_chatbox_with_limit(&input, enforce_osc_limit) {
        Ok(preview) => preview,
        Err(error) => return (Err(validation_error(error)), false),
    };
    if !preview.sendable {
        return (
            Err(AppOpError::with_params(
                AppOpErrorKind::UnprocessableEntity,
                "chatbox.over_limit",
                json!({
                    "count": preview.char_count,
                    "limit": preview.limit.unwrap_or(CHATBOX_LIMIT)
                }),
                "Chatbox message exceeds the character limit",
            )),
            false,
        );
    }
    let message_id = format!("chatbox-{}", uuid::Uuid::new_v4());
    let unitext_payload = if send_unitext {
        let compact_original = compact_text(&input.original);
        let compact_translation = input.translation.as_deref().map(compact_text);
        match input.send_mode {
            ChatboxSendMode::Original => (compact_original, None, None),
            ChatboxSendMode::Translation => (String::new(), compact_translation, Some(false)),
            ChatboxSendMode::Bilingual => (compact_original, compact_translation, Some(true)),
        }
    } else {
        (String::new(), None, None)
    };
    let mut osc_sent = false;
    let mut partial_error: Option<ManualSendError> = None;
    let osc_chunks = if preview.chunks.is_empty() {
        vec![preview.text.clone()]
    } else {
        preview.chunks.clone()
    };
    let sent = match (send_osc, send_unitext) {
        (false, false) => Err(ManualSendError {
            code: "chatbox.output_disabled",
            detail: "Enable OSC or UniText in Settings before sending".into(),
        }),
        (true, false) => {
            let res = state.integrations.osc.send_manual(osc_chunks).await;
            osc_sent = res.is_ok();
            res
        }
        (false, true) => {
            state
                .integrations
                .unitext
                .send_manual(
                    message_id.clone(),
                    unitext_payload.0,
                    unitext_payload.1,
                    unitext_payload.2,
                )
                .await
        }
        (true, true) => {
            let (osc_res, unitext_res) = tokio::join!(
                state.integrations.osc.send_manual(osc_chunks),
                state.integrations.unitext.send_manual(
                    message_id.clone(),
                    unitext_payload.0,
                    unitext_payload.1,
                    unitext_payload.2,
                ),
            );
            osc_sent = osc_res.is_ok();
            match (osc_res, unitext_res) {
                (Ok(sent_at), Ok(_)) => Ok(sent_at),
                (Ok(sent_at), Err(error)) => {
                    tracing::warn!(
                        code = error.code,
                        detail = %error.detail,
                        "UniText manual Chatbox send failed while OSC succeeded"
                    );
                    partial_error = Some(error);
                    Ok(sent_at)
                }
                (Err(error), Ok(sent_at)) => {
                    tracing::warn!(
                        code = error.code,
                        detail = %error.detail,
                        "OSC manual Chatbox send failed while UniText succeeded"
                    );
                    partial_error = Some(error);
                    Ok(sent_at)
                }
                (Err(osc_err), Err(_)) => Err(osc_err),
            }
        }
    };
    let translation_origin = input.translation_origin.clone();
    let recorded_error = sent.as_ref().err().or(partial_error.as_ref());
    let record = NewChatboxMessage {
        source: source.into(),
        original: input.original,
        translation: input.translation,
        source_language: input.source_language,
        target_language: input.target_language,
        send_mode: input.send_mode.as_str().into(),
        message_format: input.message_format.as_str().into(),
        custom_format: input.custom_format,
        rendered_text: preview.text,
        char_count: preview.char_count,
        truncated: preview.truncated,
        status: if sent.is_ok() { "sent" } else { "failed" }.into(),
        error_code: recorded_error.map(|error| error.code.into()),
        error_detail: recorded_error.map(|error| error.detail.clone()),
        resent_from_id: None,
        created_at: now_iso8601(),
        sent_at: sent.as_ref().ok().cloned(),
    };
    let saved = record_delivery(state, record).await;
    let result = match sent {
        Ok(_) => finish_delivery(state, saved, &message_id, translation_origin).await,
        Err(error) => {
            let _ = saved;
            Err(send_error(error))
        }
    };
    (result, osc_sent)
}

async fn record_delivery(
    state: &OutputContext,
    message: NewChatboxMessage,
) -> crate::error::AppResult<ChatboxMessage> {
    let context_scope_id = state.content.room_context.snapshot().scope_id;
    db_call(Arc::clone(&state.content.db), move |db| {
        db.add_chatbox_message_in_scope(&message, context_scope_id.as_deref(), None)
    })
    .await
}

async fn finish_delivery(
    state: &OutputContext,
    saved: crate::error::AppResult<ChatboxMessage>,
    message_id: &str,
    translation_origin: Option<ChatboxTranslationOrigin>,
) -> AppOpResult<Value> {
    let message =
        saved.map_err(|error| AppOpError::from_domain(error, "chatbox.history_store_failed"))?;
    let subtitle = record_conversation_message(state, &message, translation_origin.as_ref())
        .await
        .map_err(|error| AppOpError::from_domain(error, "chatbox.conversation_store_failed"))?;
    state.content.subtitle_output.subtitle_recorded(subtitle);
    state
        .content
        .subtitle_output
        .chatbox_sent(message_id, &message);
    Ok(json!(message))
}

async fn record_conversation_message(
    state: &OutputContext,
    message: &ChatboxMessage,
    translation_origin: Option<&ChatboxTranslationOrigin>,
) -> crate::error::AppResult<Subtitle> {
    let subtitle = conversation_subtitle(message, translation_origin);
    let context_scope_id = state.content.room_context.snapshot().scope_id;
    let conversation_catalog = state.content.conversation_catalog_tx.clone();
    db_call(Arc::clone(&state.content.db), move |db| {
        let translations = subtitle.translations.clone();
        let mut saved = db.add_subtitle_in_scope(&subtitle, context_scope_id.as_deref(), None)?;
        if let Some(subtitle_id) = saved.id {
            for translation in translations {
                db.save_translation(subtitle_id, &translation)?;
                saved.translations.push(translation);
            }
        }
        if db.take_history_trimmed() {
            publish_latest_catalog(db, &conversation_catalog);
        } else if let Some(conversation_id) = saved.conversation_id.as_deref() {
            publish_conversation_delta(db, &conversation_catalog, conversation_id);
        } else {
            publish_latest_catalog(db, &conversation_catalog);
        }
        Ok(saved)
    })
    .await
}

pub(crate) fn conversation_subtitle(
    message: &ChatboxMessage,
    translation_origin: Option<&ChatboxTranslationOrigin>,
) -> Subtitle {
    let mut translations = Vec::new();

    if matches!(message.send_mode.as_str(), "translation" | "bilingual")
        && let Some(translation) = message.translation.as_deref()
    {
        translations.push(SubtitleTranslation {
            source_group: None,
            text: translation.trim().to_owned(),
            source_language: message.source_language.clone(),
            target_language: message
                .target_language
                .clone()
                .unwrap_or_else(|| "und".into()),
            provider: translation_origin
                .map(|origin| origin.provider.clone())
                .unwrap_or_else(|| "local".into()),
            model: translation_origin.and_then(|origin| origin.model.clone()),
            created_at: message.created_at.clone(),
        });
    }

    Subtitle {
        speaker: None,
        id: None,
        conversation_id: None,
        text: message.original.trim().to_owned(),
        language: message.source_language.clone(),
        started_at: None,
        ended_at: None,
        source: "chatbox".into(),
        created_at: message.created_at.clone(),
        translations,
    }
}

fn validation_error(error: crate::chatbox::ChatboxValidationError) -> AppOpError {
    AppOpError::new(
        AppOpErrorKind::UnprocessableEntity,
        error.code,
        error.detail,
    )
}

fn send_error(error: ManualSendError) -> AppOpError {
    let kind = match error.code {
        "chatbox.output_disabled"
        | "osc.disabled"
        | "osc.blocked_vrchat_muted"
        | "osc.blocked_mute_unknown"
        | "unitext.disabled"
        | "unitext.not_detected" => AppOpErrorKind::Conflict,
        "osc.send_timeout" => AppOpErrorKind::GatewayTimeout,
        _ => AppOpErrorKind::ServiceUnavailable,
    };
    AppOpError::new(kind, error.code, error.detail)
}
