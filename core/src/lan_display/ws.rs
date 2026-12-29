use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes, WebSocket};
use axum::extract::{State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::config::LanDisplayConfig;
use crate::domain_events::{SubtitleLifecycleEvent, UiStatusEvent};

use super::bootstrap::{
    build_capture_state_json, build_control_state, build_host_config_json, serialize_subtitle,
    source_allowed,
};
use super::security::{ensure_authenticated, is_same_http_origin};
use super::{LanDisplayState, MAX_DISPLAY_CLIENTS, json_error};

const WS_OUTBOUND_CAPACITY: usize = 128;
const WS_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const WS_PING_INTERVAL: Duration = Duration::from_secs(20);

struct ClientCountGuard {
    state: Arc<LanDisplayState>,
}

impl ClientCountGuard {
    fn try_acquire(state: Arc<LanDisplayState>) -> Option<Self> {
        let mut current = state.connected_clients.load(Ordering::Relaxed);
        loop {
            if current >= MAX_DISPLAY_CLIENTS {
                return None;
            }
            match state.connected_clients.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    state
                        .app
                        .integrations
                        .domain_events
                        .lan_display_clients_updated(current + 1);
                    return Some(Self { state });
                }
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for ClientCountGuard {
    fn drop(&mut self) {
        let prev = self.state.connected_clients.fetch_sub(1, Ordering::AcqRel);
        let next = prev.saturating_sub(1);
        self.state
            .app
            .integrations
            .domain_events
            .lan_display_clients_updated(next);
    }
}

pub(super) async fn ws_handler(
    State(state): State<Arc<LanDisplayState>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if !is_same_http_origin(&headers) {
        return json_error(
            StatusCode::FORBIDDEN,
            "lan_display.origin_forbidden",
            "Cross-origin WebSocket connections are not allowed",
        );
    }
    if let Err(err) = ensure_authenticated(&state, &headers) {
        return err.into_response();
    }
    let was_authenticated = state.auth.is_authenticated(&headers);
    let Some(guard) = ClientCountGuard::try_acquire(Arc::clone(&state)) else {
        return json_error(
            StatusCode::TOO_MANY_REQUESTS,
            "lan_display.too_many_clients",
            "Maximum number of connected secondary screens reached",
        );
    };
    ws.on_upgrade(move |socket| handle_socket(state, socket, guard, was_authenticated))
}

fn enqueue_text(outbound_tx: &mpsc::Sender<Message>, payload: impl Into<Utf8Bytes>) -> bool {
    outbound_tx.try_send(Message::Text(payload.into())).is_ok()
}

async fn handle_socket(
    state: Arc<LanDisplayState>,
    socket: WebSocket,
    _guard: ClientCountGuard,
    mut session_cookie_authenticated: bool,
) {
    let mut lifecycle_rx = state.app.content.subtitle_output.subscribe();
    let mut catalog_rx = state.app.content.conversation_catalog_tx.subscribe();
    let mut mute_rx = state.app.integrations.vrchat_mute_sync.subscribe();
    let mut config_rx = state.app.config.subscribe_committed();
    let mut ui_status_rx = state.app.integrations.domain_events.subscribe_ui_status();
    let mut auth_epoch_rx = state.auth.subscribe_epoch();
    let _ = auth_epoch_rx.borrow_and_update();
    let mut stop_rx = state.stop_rx.clone();
    let mut core_shutdown = state.app.integrations.shutdown.clone();

    let (mut sender, mut incoming) = socket.split();
    let (outbound_tx, mut outbound_rx) = mpsc::channel::<Message>(WS_OUTBOUND_CAPACITY);
    let mut writer_stop = stop_rx.clone();
    let mut writer_shutdown = core_shutdown.clone();

    let writer_task = tokio::spawn(async move {
        let mut ping_ticker = tokio::time::interval(WS_PING_INTERVAL);
        ping_ticker.tick().await;
        loop {
            let message = tokio::select! {
                biased;
                _ = writer_stop.changed() => break,
                _ = writer_shutdown.changed() => break,
                item = outbound_rx.recv() => match item {
                    Some(msg) => msg,
                    None => break,
                },
                _ = ping_ticker.tick() => Message::Ping(Vec::new().into()),
            };
            match tokio::time::timeout(WS_WRITE_TIMEOUT, sender.send(message)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) | Err(_) => return,
            }
        }
        let _ = tokio::time::timeout(WS_WRITE_TIMEOUT, sender.send(Message::Close(None))).await;
    });

    let cfg = state.effective_lan_display_config();
    let mut last_capture_state = build_capture_state_json(&state.app);
    let connected_payload = json!({
        "type": "connected",
        "host_config": build_host_config_json(&cfg),
        "capture_state": last_capture_state,
    })
    .to_string();
    if !enqueue_text(&outbound_tx, connected_payload) {
        writer_task.abort();
        return;
    }

    let mut active_conv_id = state
        .app
        .content
        .db_read_call(|db| {
            Ok(db
                .conversation_catalog()?
                .conversations
                .into_iter()
                .find(|c| c.active)
                .map(|c| c.id))
        })
        .await
        .ok()
        .flatten();

    let mut capture_poll = tokio::time::interval(Duration::from_secs(2));
    capture_poll.tick().await;

    let mut kicked_slow_client = false;
    loop {
        tokio::select! {
            _ = stop_rx.changed() => break,
            _ = core_shutdown.changed() => break,
            _ = capture_poll.tick() => {
                let next_capture = build_capture_state_json(&state.app);
                if next_capture != last_capture_state {
                    last_capture_state = next_capture.clone();
                    let payload = json!({
                        "type": "capture_state_updated",
                        "capture_state": next_capture,
                    })
                    .to_string();
                    if !enqueue_text(&outbound_tx, payload) {
                        kicked_slow_client = true;
                        break;
                    }
                }
            }
            _ = auth_epoch_rx.changed() => {
                // Access code rotated: drop existing sessions so clients must re-authenticate.
                session_cookie_authenticated = false;
                if state.effective_lan_display_config().require_auth {
                    let _ = enqueue_text(&outbound_tx, r#"{"type":"auth_revoked"}"#);
                    break;
                }
            }
            _ = outbound_tx.closed() => break,
            msg = incoming.next() => {
                match msg {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            event = lifecycle_rx.recv() => {
                match event {
                    Ok(ev) => {
                        let current_cfg = state.effective_lan_display_config();
                        if let Some(frame) = filter_and_map_lifecycle(&ev, &current_cfg)
                            && !enqueue_text(&outbound_tx, frame.to_string())
                        {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        if !enqueue_text(&outbound_tx, r#"{"type":"resync_required"}"#) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            cat = catalog_rx.recv() => {
                match cat {
                    Ok(_) => {
                        let next_active = state
                            .app
                            .content
                            .db_read_call(|db| {
                                Ok(db
                                    .conversation_catalog()?
                                    .conversations
                                    .into_iter()
                                    .find(|c| c.active)
                                    .map(|c| c.id))
                            })
                            .await
                            .ok()
                            .flatten();
                        if next_active != active_conv_id {
                            active_conv_id = next_active.clone();
                            let payload = json!({
                                "type": "conversation_switched",
                                "conversation_id": next_active,
                            })
                            .to_string();
                            if !enqueue_text(&outbound_tx, payload) {
                                kicked_slow_client = true;
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        if !enqueue_text(&outbound_tx, r#"{"type":"resync_required"}"#) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            changed = mute_rx.changed() => {
                if changed.is_err() {
                    break;
                }
                let next_capture = build_capture_state_json(&state.app);
                last_capture_state = next_capture.clone();
                let payload = json!({
                    "type": "vrchat_mute_status",
                    "status": *mute_rx.borrow(),
                    "capture_state": next_capture,
                })
                .to_string();
                if !enqueue_text(&outbound_tx, payload) {
                    kicked_slow_client = true;
                    break;
                }
            }
            changed = config_rx.changed() => {
                if changed.is_err() {
                    break;
                }
                let _ = config_rx.borrow_and_update();
                let next_cfg = state.effective_lan_display_config();
                if !next_cfg.enabled {
                    break;
                }
                if next_cfg.require_auth && !session_cookie_authenticated {
                    let _ = enqueue_text(&outbound_tx, r#"{"type":"auth_revoked"}"#);
                    break;
                }
                let control = build_control_state(&state.app);
                let next_capture = build_capture_state_json(&state.app);
                last_capture_state = next_capture.clone();
                let payload = json!({
                    "type": "translation_state_updated",
                    "host_config": build_host_config_json(&next_cfg),
                    "capture_state": next_capture,
                    "ruby": control.ruby,
                    "chatbox_state": control.chatbox_state,
                    "translation_state": control.translation_state,
                })
                .to_string();
                if !enqueue_text(&outbound_tx, payload) {
                    kicked_slow_client = true;
                    break;
                }
            }
            ui_ev = ui_status_rx.recv() => {
                match ui_ev {
                    Ok(ev) => {
                        if matches!(*ev, UiStatusEvent::LanguageSessionUpdated { .. }) {
                            let next_cfg = state.effective_lan_display_config();
                            let control = build_control_state(&state.app);
                            let payload = json!({
                                "type": "translation_state_updated",
                                "host_config": build_host_config_json(&next_cfg),
                                "ruby": control.ruby,
                                "chatbox_state": control.chatbox_state,
                                "translation_state": control.translation_state,
                            })
                            .to_string();
                            if !enqueue_text(&outbound_tx, payload) {
                                kicked_slow_client = true;
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        if !enqueue_text(&outbound_tx, r#"{"type":"resync_required"}"#) {
                            kicked_slow_client = true;
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }

    drop(outbound_tx);
    if kicked_slow_client {
        writer_task.abort();
    } else {
        let _ = writer_task.await;
    }
}

fn filter_and_map_lifecycle(
    event: &SubtitleLifecycleEvent,
    cfg: &LanDisplayConfig,
) -> Option<Value> {
    match event {
        SubtitleLifecycleEvent::SpeakerUpdated { speaker } => cfg
            .include_speaker
            .then(|| json!({ "type": "speaker_updated", "speaker": speaker })),
        SubtitleLifecycleEvent::LiveTranslationUpdated { source, snapshot } => {
            if !cfg.show_partials || !source_allowed(cfg, source) {
                return None;
            }
            let mut payload = json!(snapshot);
            payload["type"] = json!("live_translation_updated");
            payload["source"] = json!(source);
            let sample = [
                snapshot
                    .conversation_preview
                    .as_ref()
                    .map(|p| p.text.as_str()),
                Some(snapshot.text.as_str()),
                snapshot.completed_original.as_deref(),
            ]
            .into_iter()
            .flatten()
            .find(|t| !t.trim().is_empty());
            if let Some(sample) = sample {
                crate::attach_detected_language_json(&mut payload, sample);
            }
            Some(payload)
        }
        SubtitleLifecycleEvent::RecognitionPartial {
            utterance_id,
            source,
            text,
            language,
            speaker,
        } => {
            if !cfg.show_partials || !source_allowed(cfg, source) {
                return None;
            }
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
            Some(payload)
        }
        SubtitleLifecycleEvent::RecognitionCancelled {
            utterance_id,
            source,
            reason,
        } => source_allowed(cfg, source).then(|| {
            json!({
                "type": "recognition_cancelled",
                "utterance_id": utterance_id,
                "source": source,
                "reason": reason,
            })
        }),
        SubtitleLifecycleEvent::RecognitionReset { source } => {
            source_allowed(cfg, source).then(|| {
                json!({
                    "type": "recognition_reset",
                    "source": source,
                })
            })
        }
        SubtitleLifecycleEvent::RecognitionFailed {
            utterance_id,
            source,
            code,
            ..
        } => source_allowed(cfg, source).then(|| {
            json!({
                "type": "failed",
                "utterance_id": utterance_id,
                "source": source,
                "code": code,
            })
        }),
        SubtitleLifecycleEvent::Final {
            utterance_id,
            subtitle,
            ..
        } => {
            if !source_allowed(cfg, &subtitle.source) {
                return None;
            }
            let mut payload = json!({
                "type": "subtitle",
                "subtitle": serialize_subtitle(subtitle.clone()),
            });
            if let Some(uid) = utterance_id {
                payload["utterance_id"] = json!(uid);
            }
            Some(payload)
        }
        SubtitleLifecycleEvent::RoomMarker { subtitle } => Some(json!({
            "type": "subtitle",
            "subtitle": subtitle,
        })),
        SubtitleLifecycleEvent::TranslationStarted {
            source,
            subtitle_id,
            target_language,
            preferred,
            ..
        } => source_allowed(cfg, source).then(|| {
            json!({
                "type": "translation_started",
                "subtitle_id": subtitle_id,
                "target_language": target_language,
                "preferred": preferred,
            })
        }),
        SubtitleLifecycleEvent::TranslationPartial {
            source,
            subtitle_id,
            text,
            target_language,
            preferred,
            ..
        } => {
            if !cfg.show_translation_partials || !source_allowed(cfg, source) {
                return None;
            }
            Some(json!({
                "type": "translation_partial",
                "subtitle_id": subtitle_id,
                "text": text,
                "target_language": target_language,
                "preferred": preferred,
            }))
        }
        SubtitleLifecycleEvent::TranslationCompleted {
            source,
            subtitle_id,
            translation,
            preferred,
            ..
        } => source_allowed(cfg, source).then(|| {
            json!({
                "type": "translation_completed",
                "subtitle_id": subtitle_id,
                "translation": translation,
                "preferred": preferred,
            })
        }),
        SubtitleLifecycleEvent::TranslationsReplaced {
            source,
            subtitle_id,
            translations,
            ..
        } => source_allowed(cfg, source).then(|| {
            json!({
                "type": "translations_replaced",
                "subtitle_id": subtitle_id,
                "translations": translations,
            })
        }),
        SubtitleLifecycleEvent::TranslationFailed {
            source,
            subtitle_id,
            target_language,
            preferred,
            code,
            ..
        } => source_allowed(cfg, source).then(|| {
            json!({
                "type": "translation_failed",
                "subtitle_id": subtitle_id,
                "target_language": target_language,
                "preferred": preferred,
                "code": code,
            })
        }),
    }
}
