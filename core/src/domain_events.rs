use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::models::{LiveTranslation, SpeakerIdentity, Subtitle, SubtitleTranslation, now_iso8601};

pub const API_VERSION: &str = "1.0";
pub const EVENT_TYPES: [&str; 12] = [
    "asr.speaker_updated",
    "asr.partial",
    "asr.final",
    "asr.cancelled",
    "asr.reset",
    "asr.failed",
    "translation.live_updated",
    "translation.started",
    "translation.partial",
    "translation.completed",
    "translation.failed",
    "chatbox.sent",
];

const EXTERNAL_CHANNEL_CAPACITY: usize = 256;
const UI_STATUS_CHANNEL_CAPACITY: usize = 64;

/// Single typed internal event stream for all subtitle, recognition, speaker,
/// room-marker, live-translation, and translation lifecycle updates.
#[derive(Debug, Clone)]
pub enum SubtitleLifecycleEvent {
    SpeakerUpdated {
        speaker: SpeakerIdentity,
    },
    LiveTranslationUpdated {
        source: String,
        snapshot: LiveTranslation,
    },
    RecognitionPartial {
        utterance_id: String,
        source: String,
        text: String,
        language: Option<String>,
        speaker: Option<SpeakerIdentity>,
    },
    RecognitionCancelled {
        utterance_id: String,
        source: String,
        reason: String,
    },
    RecognitionReset {
        source: String,
    },
    RecognitionFailed {
        utterance_id: Option<String>,
        source: String,
        code: String,
        detail: String,
    },
    Final {
        utterance_id: Option<String>,
        subtitle: Subtitle,
        from_asr: bool,
    },
    RoomMarker {
        subtitle: Subtitle,
    },
    TranslationStarted {
        message_id: String,
        source: String,
        subtitle_id: i64,
        target_language: String,
        preferred: bool,
    },
    TranslationPartial {
        message_id: String,
        source: String,
        subtitle_id: i64,
        text: String,
        target_language: String,
        preferred: bool,
    },
    TranslationCompleted {
        message_id: String,
        source: String,
        subtitle_id: i64,
        translation: SubtitleTranslation,
        preferred: bool,
    },
    TranslationsReplaced {
        message_id: String,
        source: String,
        subtitle_id: i64,
        translations: Vec<SubtitleTranslation>,
    },
    TranslationFailed {
        message_id: String,
        source: String,
        subtitle_id: i64,
        target_language: String,
        preferred: bool,
        code: String,
        detail: String,
    },
}

/// Typed UI-only status updates unrelated to subtitle lifecycle traffic.
#[derive(Debug, Clone, PartialEq)]
pub enum UiStatusEvent {
    GlossaryStatusUpdated { statuses: Value },
    LanPairingPinUpdated { status: Value, reason: String },
    LanActiveRequestsUpdated { active_requests: usize },
    LanDisplayClientsUpdated { connected_clients: usize },
    LanguageSessionUpdated { language_session: Value },
    AutomationExecuted { event: Value },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DomainEvent {
    pub api_version: &'static str,
    pub event_id: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub timestamp: String,
    pub message_id: String,
    pub source: String,
    pub payload: Value,
}

impl DomainEvent {
    pub fn control(event_type: &str, connection_id: &str, payload: Value) -> Self {
        Self::new(event_type, connection_id, "system", payload)
    }

    fn new(event_type: &str, message_id: &str, source: &str, payload: Value) -> Self {
        Self {
            api_version: API_VERSION,
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: event_type.into(),
            timestamp: now_iso8601(),
            message_id: message_id.into(),
            source: source.into(),
            payload,
        }
    }
}

#[derive(Clone)]
pub struct DomainEventHub {
    sender: broadcast::Sender<DomainEvent>,
    ui_status: broadcast::Sender<Arc<UiStatusEvent>>,
}

impl Default for DomainEventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl DomainEventHub {
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(EXTERNAL_CHANNEL_CAPACITY);
        let (ui_status, _) = broadcast::channel(UI_STATUS_CHANNEL_CAPACITY);
        Self { sender, ui_status }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DomainEvent> {
        self.sender.subscribe()
    }

    pub fn subscribe_ui_status(&self) -> broadcast::Receiver<Arc<UiStatusEvent>> {
        self.ui_status.subscribe()
    }

    /// Single external-facing adapter converting typed internal lifecycle events
    /// into versioned v1.0 `DomainEvent` JSON only when external or MCP
    /// subscribers are active.
    pub fn publish_lifecycle(&self, event: &SubtitleLifecycleEvent) {
        if self.sender.receiver_count() == 0 {
            return;
        }
        match event {
            SubtitleLifecycleEvent::SpeakerUpdated { speaker } => {
                let _ = self.sender.send(DomainEvent::new(
                    "asr.speaker_updated",
                    &speaker.id,
                    "speaker",
                    json!({ "speaker": speaker }),
                ));
            }
            SubtitleLifecycleEvent::LiveTranslationUpdated { source, snapshot } => {
                let _ = self.sender.send(DomainEvent::new(
                    "translation.live_updated",
                    &snapshot.utterance_id,
                    source,
                    json!(snapshot),
                ));
            }
            SubtitleLifecycleEvent::RecognitionPartial {
                utterance_id,
                source,
                text,
                language,
                speaker,
            } => {
                let payload = match speaker {
                    Some(speaker) => json!({
                        "text": text,
                        "language": language,
                        "speaker": speaker,
                    }),
                    None => json!({
                        "text": text,
                        "language": language,
                    }),
                };
                let _ = self.sender.send(DomainEvent::new(
                    "asr.partial",
                    utterance_id,
                    source,
                    payload,
                ));
            }
            SubtitleLifecycleEvent::RecognitionCancelled {
                utterance_id,
                source,
                reason,
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "asr.cancelled",
                    utterance_id,
                    source,
                    json!({ "reason": reason }),
                ));
            }
            SubtitleLifecycleEvent::RecognitionReset { source } => {
                let _ =
                    self.sender
                        .send(DomainEvent::new("asr.reset", "session", source, json!({})));
            }
            SubtitleLifecycleEvent::RecognitionFailed {
                utterance_id,
                source,
                code,
                detail,
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "asr.failed",
                    utterance_id.as_deref().unwrap_or("session"),
                    source,
                    json!({
                        "utterance_id": utterance_id,
                        "code": code,
                        "detail": detail,
                    }),
                ));
            }
            SubtitleLifecycleEvent::Final {
                utterance_id: Some(message_id),
                subtitle,
                from_asr: true,
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "asr.final",
                    message_id,
                    &subtitle.source,
                    json!({
                        "subtitle_id": subtitle.id,
                        "text": subtitle.text,
                        "language": subtitle.language,
                        "subtitle": subtitle,
                    }),
                ));
            }
            SubtitleLifecycleEvent::Final { .. } | SubtitleLifecycleEvent::RoomMarker { .. } => {}
            SubtitleLifecycleEvent::TranslationStarted {
                message_id,
                source,
                subtitle_id,
                target_language,
                ..
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "translation.started",
                    message_id,
                    source,
                    json!({
                        "subtitle_id": subtitle_id,
                        "target_language": target_language,
                    }),
                ));
            }
            SubtitleLifecycleEvent::TranslationPartial {
                message_id,
                source,
                subtitle_id,
                text,
                target_language,
                ..
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "translation.partial",
                    message_id,
                    source,
                    json!({
                        "subtitle_id": subtitle_id,
                        "text": text,
                        "target_language": target_language,
                    }),
                ));
            }
            SubtitleLifecycleEvent::TranslationCompleted {
                message_id,
                source,
                subtitle_id,
                translation,
                ..
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "translation.completed",
                    message_id,
                    source,
                    json!({
                        "subtitle_id": subtitle_id,
                        "translation": translation,
                    }),
                ));
            }
            SubtitleLifecycleEvent::TranslationsReplaced {
                message_id,
                source,
                subtitle_id,
                translations,
            } => {
                for translation in translations {
                    let _ = self.sender.send(DomainEvent::new(
                        "translation.completed",
                        message_id,
                        source,
                        json!({
                            "subtitle_id": subtitle_id,
                            "translation": translation,
                        }),
                    ));
                }
            }
            SubtitleLifecycleEvent::TranslationFailed {
                message_id,
                source,
                subtitle_id,
                target_language,
                code,
                detail,
                ..
            } => {
                let _ = self.sender.send(DomainEvent::new(
                    "translation.failed",
                    message_id,
                    source,
                    json!({
                        "subtitle_id": subtitle_id,
                        "target_language": target_language,
                        "code": code,
                        "detail": detail,
                    }),
                ));
            }
        }
    }

    pub fn chatbox_sent(&self, message_id: &str, message: &impl Serialize) {
        self.publish_external(|| {
            DomainEvent::new(
                "chatbox.sent",
                message_id,
                "chatbox",
                json!({ "message": message }),
            )
        });
    }

    pub fn glossary_statuses_updated(&self, statuses: &[impl Serialize]) {
        self.publish_ui_status(|| UiStatusEvent::GlossaryStatusUpdated {
            statuses: json!(statuses),
        });
    }

    pub fn lan_pairing_pin_updated(&self, status: Value, reason: &str) {
        self.publish_ui_status(|| UiStatusEvent::LanPairingPinUpdated {
            status,
            reason: reason.into(),
        });
    }

    pub fn lan_active_requests_updated(&self, active_requests: usize) {
        self.publish_ui_status(|| UiStatusEvent::LanActiveRequestsUpdated { active_requests });
    }

    pub fn lan_display_clients_updated(&self, connected_clients: usize) {
        self.publish_ui_status(|| UiStatusEvent::LanDisplayClientsUpdated { connected_clients });
    }

    pub fn language_session_updated(&self, session: &impl Serialize) {
        self.publish_ui_status(|| UiStatusEvent::LanguageSessionUpdated {
            language_session: json!(session),
        });
    }

    pub fn automation_executed(&self, payload: Value) {
        self.publish_ui_status(|| UiStatusEvent::AutomationExecuted { event: payload });
    }

    fn publish_external(&self, build: impl FnOnce() -> DomainEvent) {
        if self.sender.receiver_count() > 0 {
            let _ = self.sender.send(build());
        }
    }

    fn publish_ui_status(&self, build: impl FnOnce() -> UiStatusEvent) {
        if self.ui_status.receiver_count() > 0 {
            let _ = self.ui_status.send(Arc::new(build()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelopes_have_stable_version_unique_ids_and_utc_timestamps() {
        let first = DomainEvent::new("asr.partial", "utterance-1", "speaker", json!({}));
        let second = DomainEvent::new("asr.partial", "utterance-1", "speaker", json!({}));

        assert_eq!(first.api_version, "1.0");
        assert_ne!(first.event_id, second.event_id);
        assert!(first.timestamp.ends_with('Z'));
        assert_eq!(first.message_id, second.message_id);
    }

    #[test]
    fn lifecycle_adapter_projects_only_when_external_subscribers_exist() {
        let hub = DomainEventHub::new();
        // No subscribers: publishing is a no-op and does not error.
        hub.publish_lifecycle(&SubtitleLifecycleEvent::RecognitionReset {
            source: "speaker".into(),
        });

        let mut external_rx = hub.subscribe();
        hub.publish_lifecycle(&SubtitleLifecycleEvent::RecognitionReset {
            source: "speaker".into(),
        });
        let event = external_rx.try_recv().unwrap();
        assert_eq!(event.event_type, "asr.reset");
        assert_eq!(event.message_id, "session");
        assert_eq!(event.source, "speaker");
        assert_eq!(event.payload, json!({}));
    }
}
