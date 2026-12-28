use std::sync::Arc;

use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes, WebSocket};
use axum::extract::{Query, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::domain_events::{SubtitleLifecycleEvent, UiStatusEvent};
use crate::models::LiveTranscription;

use super::{ALLOWED_ORIGINS, AppState, api_error, token_eq};

const WS_OUTBOUND_CAPACITY: usize = 256;
const WS_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const TOKEN_PROTOCOL_PREFIX: &str = "vrcs.token.";

#[derive(Serialize)]
struct AudioLevelFrame<'a> {
    r#type: &'static str,
    source: &'a str,
    rms_dbfs: f32,
    peak_dbfs: f32,
    speech: bool,
}

#[derive(Serialize)]
struct VrchatMuteStatusFrame<'a> {
    r#type: &'static str,
    status: &'a crate::vrchat_mute_sync::VrchatMuteStatus,
}

#[derive(Serialize)]
struct SettingsUpdatedFrame {
    r#type: &'static str,
    revision: String,
}

pub(super) async fn ws_handler(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let expected = &state.integrations.session_token;
    let bearer_ok = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|value| token_eq(value, expected));
    let matched_protocol = headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .find(|protocol| {
            protocol
                .strip_prefix(TOKEN_PROTOCOL_PREFIX)
                .is_some_and(|value| token_eq(value, expected))
        })
        .map(str::to_owned);
    let query_ok = params
        .get("token")
        .map(String::as_str)
        .is_some_and(|value| token_eq(value, expected));

    if !bearer_ok && matched_protocol.is_none() && !query_ok {
        return api_error(
            StatusCode::UNAUTHORIZED,
            "auth.unauthorized",
            "Unauthorized",
        )
        .into_response();
    }
    if headers.get(header::ORIGIN).is_some_and(|origin| {
        origin
            .to_str()
            .map_or(true, |origin| !ALLOWED_ORIGINS.contains(&origin))
    }) {
        return api_error(StatusCode::FORBIDDEN, "auth.origin_forbidden", "Forbidden")
            .into_response();
    }
    let ws = if let Some(protocol) = matched_protocol {
        ws.protocols([Cow::Owned(protocol)])
    } else {
        ws
    };
    ws.on_upgrade(move |socket| handle_socket(state, socket))
}

fn enqueue_text(
    outbound_tx: &mpsc::Sender<Message>,
    payload: impl Into<Utf8Bytes>,
    drop_if_full: bool,
) -> bool {
    match outbound_tx.try_send(Message::Text(payload.into())) {
        Ok(()) => true,
        Err(mpsc::error::TrySendError::Full(_)) => drop_if_full,
        Err(mpsc::error::TrySendError::Closed(_)) => false,
    }
}

pub(super) async fn handle_socket(state: Arc<AppState>, socket: WebSocket) {
    let mut lifecycle_receiver = state.content.subtitle_output.subscribe();
    let mut ui_status_receiver = state.integrations.domain_events.subscribe_ui_status();
    let mut live_receiver = state.capture.live_tx.subscribe();
    let mut catalog_receiver = state.content.conversation_catalog_tx.subscribe();
    let mut mute_receiver = state.integrations.vrchat_mute_sync.subscribe();
    let mut config_receiver = state.config.subscribe_committed();
    let mut shutdown = state.integrations.shutdown.clone();
    let (mut sender, mut incoming) = socket.split();
    let (outbound_tx, mut outbound_rx) = mpsc::channel::<Message>(WS_OUTBOUND_CAPACITY);
    let mut writer_shutdown = shutdown.clone();
    let writer_task = tokio::spawn(async move {
        loop {
            let message = tokio::select! {
                biased;
                _ = writer_shutdown.changed() => return,
                item = outbound_rx.recv() => match item {
                    Some(message) => message,
                    None => break,
                }
            };
            match tokio::time::timeout(WS_WRITE_TIMEOUT, sender.send(message)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::debug!(%error, "WebSocket send failed");
                    return;
                }
                Err(_) => {
                    tracing::warn!("WebSocket write timed out; closing client");
                    return;
                }
            }
        }
        let _ = tokio::time::timeout(WS_WRITE_TIMEOUT, sender.send(Message::Close(None))).await;
    });

    if !enqueue_text(&outbound_tx, r#"{"type":"connected"}"#, false) {
        writer_task.abort();
        return;
    }
    match state
        .content
        .db_read_call(|db| db.conversation_catalog())
        .await
    {
        Ok(catalog) => {
            let frame = crate::conversation_catalog::CatalogBroadcast::snapshot(&catalog);
            if !enqueue_text(&outbound_tx, frame.payload, false) {
                writer_task.abort();
                return;
            }
        }
        Err(error) => tracing::warn!(%error, "initial conversation catalog could not be sent"),
    }
    let mut kicked_slow_client = false;
    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                let _ = changed;
                break;
            }
            _ = outbound_tx.closed() => break,
            message = incoming.next() => {
                match message {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            event = lifecycle_receiver.recv() => {
                match event {
                    Ok(event) => {
                        let payload = lifecycle_payload(&event).to_string();
                        if !enqueue_text(&outbound_tx, payload, false) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(dropped)) => {
                        tracing::warn!(dropped, "subtitle lifecycle stream lagged; resetting and requesting client resync");
                        if !enqueue_text(&outbound_tx, r#"{"type":"recognition_reset"}"#, false)
                            || !enqueue_text(&outbound_tx, r#"{"type":"resync_required"}"#, false)
                        {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            event = ui_status_receiver.recv() => {
                match event {
                    Ok(event) => {
                        let payload = ui_status_payload(&event).to_string();
                        if !enqueue_text(&outbound_tx, payload, false) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(dropped)) => {
                        tracing::warn!(dropped, "ui status stream lagged; requesting client resync");
                        if !enqueue_text(&outbound_tx, r#"{"type":"resync_required"}"#, false) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            event = live_receiver.recv() => {
                match event {
                    Ok(LiveTranscription::AudioLevel { source, rms_dbfs, peak_dbfs, speech }) => {
                        let payload = serde_json::to_string(&AudioLevelFrame {
                            r#type: "audio_level",
                            source: &source,
                            rms_dbfs,
                            peak_dbfs,
                            speech,
                        })
                        .expect("audio level serialization");
                        if !enqueue_text(&outbound_tx, payload, true) {
                            break;
                        }
                    }
                    Ok(LiveTranscription::Partial { .. } | LiveTranscription::Failed { .. }) => continue,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            catalog = catalog_receiver.recv() => {
                match catalog {
                    Ok(frame) => {
                        if !enqueue_text(&outbound_tx, frame.payload, false) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(dropped)) => {
                        tracing::warn!(dropped, "conversation catalog stream lagged; requesting client resync");
                        if !enqueue_text(&outbound_tx, r#"{"type":"resync_required"}"#, false) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            changed = mute_receiver.changed() => {
                if changed.is_err() {
                    break;
                }
                let payload = serde_json::to_string(&VrchatMuteStatusFrame {
                    r#type: "vrchat_mute_status",
                    status: &mute_receiver.borrow(),
                })
                .expect("vrchat mute status serialization");
                if !enqueue_text(&outbound_tx, payload, false) {
                    kicked_slow_client = true;
                    break;
                }
            }
            changed = config_receiver.changed() => {
                if changed.is_err() {
                    break;
                }
                let revision = config_receiver.borrow_and_update().revision;
                let payload = serde_json::to_string(&SettingsUpdatedFrame {
                    r#type: "settings_updated",
                    revision: super::revision_token_for(&state.config, revision),
                })
                .expect("settings updated serialization");
                if !enqueue_text(&outbound_tx, payload, false) {
                    kicked_slow_client = true;
                    break;
                }
            }
        }
    }
    drop(outbound_tx);
    if kicked_slow_client {
        tracing::warn!("Disconnecting slow WebSocket client");
        writer_task.abort();
    } else {
        let _ = writer_task.await;
    }
}

fn lifecycle_payload(event: &SubtitleLifecycleEvent) -> Value {
    match event {
        SubtitleLifecycleEvent::SpeakerUpdated { speaker } => {
            json!({ "type": "speaker_updated", "speaker": speaker })
        }
        SubtitleLifecycleEvent::LiveTranslationUpdated { source, snapshot } => {
            let mut payload = json!(snapshot);
            payload["type"] = json!("live_translation_updated");
            payload["source"] = json!(source);
            let sample = [
                snapshot
                    .conversation_preview
                    .as_ref()
                    .map(|preview| preview.text.as_str()),
                Some(snapshot.text.as_str()),
                snapshot.completed_original.as_deref(),
            ]
            .into_iter()
            .flatten()
            .find(|text| !text.trim().is_empty());
            if let Some(sample) = sample {
                crate::attach_detected_language_json(&mut payload, sample);
            }
            payload
        }
        SubtitleLifecycleEvent::RecognitionPartial {
            utterance_id,
            source,
            text,
            language,
            speaker,
        } => {
            let mut payload = json!({
                "type": "partial",
                "utterance_id": utterance_id,
                "source": source,
                "text": text,
                "language": language,
            });
            if let Some(speaker) = speaker {
                payload["speaker"] = json!(speaker);
            }
            crate::attach_detected_language_json(&mut payload, text);
            payload
        }
        SubtitleLifecycleEvent::Final {
            utterance_id,
            subtitle,
            ..
        } => {
            let mut subtitle_json = json!(subtitle);
            if subtitle.source != "world" {
                crate::attach_detected_language_json(&mut subtitle_json, &subtitle.text);
            }
            let mut payload = json!({
                "type": "subtitle",
                "subtitle": subtitle_json,
            });
            if let Some(utterance_id) = utterance_id {
                payload["utterance_id"] = json!(utterance_id);
            }
            payload
        }
        SubtitleLifecycleEvent::RoomMarker { subtitle } => {
            json!({
                "type": "subtitle",
                "subtitle": subtitle,
            })
        }
        SubtitleLifecycleEvent::RecognitionCancelled {
            utterance_id,
            source,
            reason,
        } => json!({
            "type": "recognition_cancelled",
            "utterance_id": utterance_id,
            "source": source,
            "reason": reason,
        }),
        SubtitleLifecycleEvent::RecognitionReset { source } => json!({
            "type": "recognition_reset",
            "source": source,
        }),
        SubtitleLifecycleEvent::RecognitionFailed {
            utterance_id,
            source,
            code,
            detail,
        } => json!({
            "type": "failed",
            "utterance_id": utterance_id,
            "source": source,
            "code": code,
            "detail": detail,
        }),
        SubtitleLifecycleEvent::TranslationStarted {
            subtitle_id,
            target_language,
            preferred,
            ..
        } => json!({
            "type": "translation_started",
            "subtitle_id": subtitle_id,
            "target_language": target_language,
            "preferred": preferred,
        }),
        SubtitleLifecycleEvent::TranslationPartial {
            subtitle_id,
            text,
            target_language,
            preferred,
            ..
        } => json!({
            "type": "translation_partial",
            "subtitle_id": subtitle_id,
            "text": text,
            "target_language": target_language,
            "preferred": preferred,
        }),
        SubtitleLifecycleEvent::TranslationCompleted {
            subtitle_id,
            translation,
            preferred,
            ..
        } => json!({
            "type": "translation_completed",
            "subtitle_id": subtitle_id,
            "translation": translation,
            "preferred": preferred,
        }),
        SubtitleLifecycleEvent::TranslationsReplaced {
            subtitle_id,
            translations,
            ..
        } => json!({
            "type": "translations_replaced",
            "subtitle_id": subtitle_id,
            "translations": translations,
        }),
        SubtitleLifecycleEvent::TranslationFailed {
            subtitle_id,
            target_language,
            preferred,
            code,
            detail,
            ..
        } => json!({
            "type": "translation_failed",
            "subtitle_id": subtitle_id,
            "target_language": target_language,
            "preferred": preferred,
            "code": code,
            "detail": detail,
        }),
    }
}

fn ui_status_payload(event: &UiStatusEvent) -> Value {
    match event {
        UiStatusEvent::GlossaryStatusUpdated { statuses } => json!({
            "type": "glossary_status_updated",
            "statuses": statuses,
        }),
        UiStatusEvent::LanPairingPinUpdated { status, reason } => json!({
            "type": "lan_pairing_pin_updated",
            "status": status,
            "reason": reason,
        }),
        UiStatusEvent::LanActiveRequestsUpdated { active_requests } => json!({
            "type": "lan_active_requests_updated",
            "active_requests": active_requests,
        }),
        UiStatusEvent::LanDisplayClientsUpdated { connected_clients } => json!({
            "type": "lan_display_clients_updated",
            "connected_clients": connected_clients,
        }),
        UiStatusEvent::LanguageSessionUpdated { language_session } => json!({
            "type": "language_session_updated",
            "language_session": language_session,
        }),
        UiStatusEvent::AutomationExecuted { event } => json!({
            "type": "automation_executed",
            "event": event,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OscConfig;
    use crate::domain_events::DomainEventHub;
    use crate::models::{Subtitle, now_iso8601};
    use crate::osc::OscChatboxDispatcher;
    use crate::subtitle_output::SubtitleLifecyclePublisher;

    fn test_publisher() -> SubtitleLifecyclePublisher {
        SubtitleLifecyclePublisher::new(OscChatboxDispatcher::new(OscConfig::default()))
    }

    #[tokio::test]
    async fn player_partial_keeps_identity_over_the_ui_websocket() {
        let output = test_publisher();
        let mut receiver = output.subscribe();
        let speaker = crate::models::SpeakerIdentity {
            id: "session:flow:actor".into(),
            index: 2,
            display_name: None,
            user_id: None,
        };
        output.asr_player_partial("player-scoped:1", "speaker", "hello", Some("en"), &speaker);
        let payload = lifecycle_payload(&receiver.recv().await.unwrap());
        assert_eq!(payload["speaker"], serde_json::json!(speaker));
        assert_eq!(payload["utterance_id"], "player-scoped:1");
    }

    fn subtitle(source: &str) -> Subtitle {
        Subtitle {
            speaker: None,
            id: Some(7),
            conversation_id: Some("conversation-test".into()),
            text: "hello world".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: source.into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        }
    }

    #[tokio::test]
    async fn live_translation_is_a_display_event_without_a_subtitle_id() {
        let output = test_publisher();
        let mut receiver = output.subscribe();
        output.live_translation(
            "speaker",
            crate::models::LiveTranslation {
                source_utterance_id: Some("source-1".into()),
                completed_original: Some("complete original".into()),
                conversation_preview: Some(crate::models::LiveTranslationPreview {
                    text: "original".into(),
                    translation: "full translation".into(),
                }),
                speaker: None,
                utterance_id: "live-1".into(),
                text: String::new(),
                language: None,
                translation: "hello".into(),
                target_language: "en".into(),
            },
        );
        let payload = lifecycle_payload(&receiver.recv().await.unwrap());
        assert_eq!(payload["type"], "live_translation_updated");
        assert_eq!(payload["translation"], "hello");
        assert_eq!(payload["source"], "speaker");
        assert_eq!(payload["source_utterance_id"], "source-1");
        assert_eq!(payload["completed_original"], "complete original");
        assert_eq!(
            payload["conversation_preview"]["translation"],
            "full translation"
        );
        assert!(payload.get("subtitle_id").is_none());
    }

    #[tokio::test]
    async fn cancelled_and_failed_events_preserve_utterance_identity() {
        let output = test_publisher();
        let mut receiver = output.subscribe();
        output.asr_cancelled("utterance-7", "speaker", "filtered");
        output.asr_failed(
            Some("utterance-8"),
            "microphone",
            "asr.cloud_error",
            "failed",
        );

        let cancelled = lifecycle_payload(&receiver.recv().await.unwrap());
        let failed = lifecycle_payload(&receiver.recv().await.unwrap());

        assert_eq!(cancelled["type"], "recognition_cancelled");
        assert_eq!(cancelled["utterance_id"], "utterance-7");
        assert_eq!(cancelled["reason"], "filtered");
        assert_eq!(failed["type"], "failed");
        assert_eq!(failed["utterance_id"], "utterance-8");
        assert_eq!(failed["source"], "microphone");
    }

    #[tokio::test]
    async fn recognition_resets_are_scoped_to_their_source() {
        let output = test_publisher();
        let mut receiver = output.subscribe();
        output.asr_reset("speaker");

        let reset = lifecycle_payload(&receiver.recv().await.unwrap());
        assert_eq!(reset["type"], "recognition_reset");
        assert_eq!(reset["source"], "speaker");
    }

    #[tokio::test]
    async fn session_failures_have_no_utterance_identity() {
        let output = test_publisher();
        let mut receiver = output.subscribe();
        output.asr_failed(None, "speaker", "asr.cloud_disconnected", "closed");

        let failed = lifecycle_payload(&receiver.recv().await.unwrap());
        assert_eq!(failed["type"], "failed");
        assert!(failed["utterance_id"].is_null());
    }

    #[tokio::test]
    async fn recognition_events_preserve_utterance_order_and_identity() {
        let output = test_publisher();
        let mut receiver = output.subscribe();
        output.asr_partial("utterance-7", "speaker", "hello", Some("en"));
        output.subtitle_stored_with_message(subtitle("speaker"), false, Vec::new(), "utterance-7");

        let partial = lifecycle_payload(&receiver.recv().await.unwrap());
        let final_event = lifecycle_payload(&receiver.recv().await.unwrap());

        assert_eq!(partial["type"], "partial");
        assert_eq!(partial["utterance_id"], "utterance-7");
        assert_eq!(partial["text"], "hello");
        assert_eq!(final_event["type"], "subtitle");
        assert_eq!(final_event["utterance_id"], "utterance-7");
        assert_eq!(final_event["subtitle"]["id"], 7);
    }

    #[tokio::test]
    async fn every_subtitle_source_arrives_once_on_the_unified_lifecycle_stream() {
        let output = test_publisher();
        let mut receiver = output.subscribe();

        output.subtitle_stored_with_message(subtitle("speaker"), false, Vec::new(), "u-speaker");
        output.subtitle_stored_with_message(subtitle("microphone"), false, Vec::new(), "u-mic");
        output.subtitle_recorded(subtitle("chatbox"));
        output.remote_subtitle_recorded(subtitle("vrchat_chatbox"), "u-remote");
        output.room_marker_recorded(subtitle("world"));

        let mut sources = Vec::new();
        for _ in 0..5 {
            let frame = lifecycle_payload(&receiver.recv().await.unwrap());
            assert_eq!(frame["type"], "subtitle");
            sources.push(frame["subtitle"]["source"].as_str().unwrap().to_owned());
        }
        assert_eq!(
            sources,
            vec![
                "speaker",
                "microphone",
                "chatbox",
                "vrchat_chatbox",
                "world"
            ]
        );
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn lan_pairing_pin_events_are_ui_only_and_mapped_for_websocket() {
        let events = DomainEventHub::new();
        let mut ui_rx = events.subscribe_ui_status();
        let mut external_rx = events.subscribe();
        let status = json!({
            "active": true,
            "pin": "123456",
            "expires_in_seconds": 120,
            "source": "remote",
            "requester_name": "VR Rig",
            "requester_addr": "192.168.1.25",
        });

        events.lan_pairing_pin_updated(status.clone(), "requested");

        let ui_event = ui_rx.recv().await.unwrap();
        let payload = ui_status_payload(&ui_event);
        assert_eq!(payload["type"], "lan_pairing_pin_updated");
        assert_eq!(payload["status"], status);
        assert_eq!(payload["reason"], "requested");
        assert!(external_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn lan_active_requests_events_are_ui_only_and_mapped_for_websocket() {
        let events = DomainEventHub::new();
        let mut ui_rx = events.subscribe_ui_status();
        let mut external_rx = events.subscribe();

        events.lan_active_requests_updated(3);

        let ui_event = ui_rx.recv().await.unwrap();
        let payload = ui_status_payload(&ui_event);
        assert_eq!(payload["type"], "lan_active_requests_updated");
        assert_eq!(payload["active_requests"], 3);
        assert!(external_rx.try_recv().is_err());
    }
}
