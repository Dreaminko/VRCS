use std::sync::{Arc, Mutex};

use crate::chatbox::{ChatboxMessageFormat, NewChatboxMessage};
use crate::db::Database;
use crate::domain_events::DomainEventHub;
use crate::models::now_iso8601;

use super::message::{selected_original, selected_target_language, selected_translation_text};
use super::reducer::PendingMessage;

pub(super) struct AutomaticMessageRecord<'a> {
    pub(super) db: Option<&'a Arc<Mutex<Database>>>,
    pub(super) events: &'a DomainEventHub,
    pub(super) message: &'a PendingMessage,
    pub(super) rendered_text: &'a str,
    pub(super) outcome: AutomaticMessageOutcome<'a>,
    pub(super) formatting: AutomaticMessageFormatting<'a>,
}

pub(super) struct AutomaticMessageOutcome<'a> {
    pub(super) status: &'a str,
    pub(super) error_detail: Option<&'a str>,
    pub(super) sent_at: Option<String>,
}

pub(super) struct AutomaticMessageFormatting<'a> {
    pub(super) preserve_original_text: bool,
    pub(super) message_format: ChatboxMessageFormat,
    pub(super) custom_format: Option<&'a str>,
    pub(super) truncated: bool,
    pub(super) translation_strategy: &'a str,
}

pub(super) async fn record_automatic_message(record: AutomaticMessageRecord<'_>) {
    let AutomaticMessageRecord {
        db,
        events,
        message,
        rendered_text,
        outcome,
        formatting,
    } = record;
    if message.subtitle_id.is_none() || message.rendered_chunks.is_some() {
        return;
    }
    let Some(db) = db else { return };
    let original =
        crate::chatbox::compact_text(selected_original(message, formatting.translation_strategy));
    let translation = selected_translation_text(message, formatting.translation_strategy);
    let effective_translation = translation
        .as_deref()
        .filter(|value| !value.is_empty() && *value != original.as_str());
    let send_mode = match (effective_translation, formatting.preserve_original_text) {
        (Some(_), true) => "bilingual",
        (Some(_), false) => "translation",
        (None, _) => "original",
    };
    let custom_format = (formatting.message_format == ChatboxMessageFormat::Custom)
        .then(|| formatting.custom_format.map(str::to_owned))
        .flatten();
    let status_is_sent = outcome.status == "sent";
    let record = NewChatboxMessage {
        source: "microphone".into(),
        original: selected_original(message, formatting.translation_strategy).into(),
        translation,
        source_language: None,
        target_language: selected_target_language(message, formatting.translation_strategy),
        send_mode: send_mode.into(),
        message_format: formatting.message_format.as_str().into(),
        custom_format,
        rendered_text: rendered_text.into(),
        char_count: rendered_text.chars().count(),
        truncated: formatting.truncated,
        status: outcome.status.into(),
        error_code: outcome.error_detail.map(|_| "osc.send_failed".into()),
        error_detail: outcome.error_detail.map(str::to_owned),
        resent_from_id: None,
        created_at: now_iso8601(),
        sent_at: outcome.sent_at,
    };
    let message_id = message.message_id.clone();
    let db = Arc::clone(db);
    let result = tokio::task::spawn_blocking(move || {
        let database = db
            .lock()
            .map_err(|_| "database lock poisoned".to_string())?;
        database
            .add_chatbox_message(&record)
            .map_err(|error| error.to_string())
    })
    .await;
    match result {
        Ok(Ok(saved)) if status_is_sent => events.chatbox_sent(&message_id, &saved),
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::warn!("Failed to store automatic Chatbox history: {error}"),
        Err(error) => tracing::warn!("Automatic Chatbox persistence task failed: {error}"),
    }
}
