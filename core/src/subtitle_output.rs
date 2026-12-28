use std::sync::Arc;

use tokio::sync::broadcast;

use crate::chatbox::ChatboxMessage;
use crate::domain_events::DomainEventHub;
pub use crate::domain_events::SubtitleLifecycleEvent;
use crate::models::{Subtitle, SubtitleTranslation};
use crate::osc::OscChatboxDispatcher;

const LIFECYCLE_CHANNEL_CAPACITY: usize = 256;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PresentationEvent {
    SpeakerUpdated {
        speaker: crate::models::SpeakerIdentity,
    },
    LiveTranslationUpdated {
        source: String,
        snapshot: crate::models::LiveTranslation,
    },
    RecognitionPartial {
        utterance_id: String,
        source: String,
        text: String,
        language: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        speaker: Option<crate::models::SpeakerIdentity>,
    },
    RecognitionCancelled {
        utterance_id: String,
        source: String,
    },
    RecognitionReset {
        source: String,
    },
    Final {
        utterance_id: Option<String>,
        subtitle: Subtitle,
    },
    TranslationPartial {
        subtitle_id: i64,
        text: String,
        target_language: String,
        preferred: bool,
    },
    TranslationCompleted {
        subtitle_id: i64,
        translation: SubtitleTranslation,
        preferred: bool,
    },
    TranslationsReplaced {
        subtitle_id: i64,
        translations: Vec<SubtitleTranslation>,
    },
}

impl PresentationEvent {
    pub fn from_lifecycle(event: &SubtitleLifecycleEvent) -> Option<Self> {
        match event {
            SubtitleLifecycleEvent::SpeakerUpdated { speaker } => Some(Self::SpeakerUpdated {
                speaker: speaker.clone(),
            }),
            SubtitleLifecycleEvent::LiveTranslationUpdated { source, snapshot } => {
                Some(Self::LiveTranslationUpdated {
                    source: source.clone(),
                    snapshot: snapshot.clone(),
                })
            }
            SubtitleLifecycleEvent::RecognitionPartial {
                utterance_id,
                source,
                text,
                language,
                speaker,
            } => Some(Self::RecognitionPartial {
                utterance_id: utterance_id.clone(),
                source: source.clone(),
                text: text.clone(),
                language: language.clone(),
                speaker: speaker.clone(),
            }),
            SubtitleLifecycleEvent::RecognitionCancelled {
                utterance_id,
                source,
                ..
            } => Some(Self::RecognitionCancelled {
                utterance_id: utterance_id.clone(),
                source: source.clone(),
            }),
            SubtitleLifecycleEvent::RecognitionReset { source } => Some(Self::RecognitionReset {
                source: source.clone(),
            }),
            SubtitleLifecycleEvent::RecognitionFailed {
                utterance_id,
                source,
                ..
            } => match utterance_id {
                Some(utterance_id) => Some(Self::RecognitionCancelled {
                    utterance_id: utterance_id.clone(),
                    source: source.clone(),
                }),
                None => Some(Self::RecognitionReset {
                    source: source.clone(),
                }),
            },
            SubtitleLifecycleEvent::Final {
                utterance_id,
                subtitle,
                ..
            } => Some(Self::Final {
                utterance_id: utterance_id.clone(),
                subtitle: subtitle.clone(),
            }),
            SubtitleLifecycleEvent::TranslationPartial {
                subtitle_id,
                text,
                target_language,
                preferred,
                ..
            } => Some(Self::TranslationPartial {
                subtitle_id: *subtitle_id,
                text: text.clone(),
                target_language: target_language.clone(),
                preferred: *preferred,
            }),
            SubtitleLifecycleEvent::TranslationCompleted {
                subtitle_id,
                translation,
                preferred,
                ..
            } => Some(Self::TranslationCompleted {
                subtitle_id: *subtitle_id,
                translation: translation.clone(),
                preferred: *preferred,
            }),
            SubtitleLifecycleEvent::TranslationsReplaced {
                subtitle_id,
                translations,
                ..
            } => Some(Self::TranslationsReplaced {
                subtitle_id: *subtitle_id,
                translations: translations.clone(),
            }),
            SubtitleLifecycleEvent::RoomMarker { .. }
            | SubtitleLifecycleEvent::TranslationStarted { .. }
            | SubtitleLifecycleEvent::TranslationFailed { .. } => None,
        }
    }
}

/// Lightweight projection receiver over the unified internal lifecycle bus for
/// presentation consumers (`UniTextDispatcher` and Tauri VR overlay).
#[derive(Debug)]
pub struct PresentationEventReceiver {
    inner: broadcast::Receiver<Arc<SubtitleLifecycleEvent>>,
}

impl PresentationEventReceiver {
    pub fn new(inner: broadcast::Receiver<Arc<SubtitleLifecycleEvent>>) -> Self {
        Self { inner }
    }

    pub async fn recv(&mut self) -> Result<PresentationEvent, broadcast::error::RecvError> {
        loop {
            let event = self.inner.recv().await?;
            if let Some(presentation) = PresentationEvent::from_lifecycle(&event) {
                return Ok(presentation);
            }
        }
    }

    pub fn try_recv(&mut self) -> Result<PresentationEvent, broadcast::error::TryRecvError> {
        loop {
            let event = self.inner.try_recv()?;
            if let Some(presentation) = PresentationEvent::from_lifecycle(&event) {
                return Ok(presentation);
            }
        }
    }
}

pub struct TranslationFailure<'a> {
    pub subtitle_id: i64,
    pub code: String,
    pub detail: String,
    pub target_language: &'a str,
    pub preferred: bool,
    pub message_id: &'a str,
    pub source: &'a str,
}

/// Owns the single typed internal broadcast stream for subtitle, recognition,
/// and translation lifecycle events, plus the optional VRChat OSC output and
/// on-demand external domain event projection.
#[derive(Clone)]
pub struct SubtitleLifecyclePublisher {
    lifecycle: broadcast::Sender<Arc<SubtitleLifecycleEvent>>,
    osc: OscChatboxDispatcher,
    events: DomainEventHub,
}

impl SubtitleLifecyclePublisher {
    #[cfg(test)]
    pub fn new(osc: OscChatboxDispatcher) -> Self {
        Self::with_domain_events(osc, DomainEventHub::new())
    }

    pub fn with_domain_events(osc: OscChatboxDispatcher, events: DomainEventHub) -> Self {
        let (lifecycle, _) = broadcast::channel(LIFECYCLE_CHANNEL_CAPACITY);
        Self {
            lifecycle,
            osc,
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<SubtitleLifecycleEvent>> {
        self.lifecycle.subscribe()
    }

    pub fn subscribe_presentation_events(&self) -> PresentationEventReceiver {
        PresentationEventReceiver::new(self.lifecycle.subscribe())
    }

    fn publish(&self, event: SubtitleLifecycleEvent) {
        self.events.publish_lifecycle(&event);
        if self.lifecycle.receiver_count() > 0 {
            let _ = self.lifecycle.send(Arc::new(event));
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn speaker_updated(&self, speaker: &crate::models::SpeakerIdentity) {
        self.publish(SubtitleLifecycleEvent::SpeakerUpdated {
            speaker: speaker.clone(),
        });
    }

    pub fn live_translation(&self, source: &str, snapshot: crate::models::LiveTranslation) {
        self.publish(SubtitleLifecycleEvent::LiveTranslationUpdated {
            source: source.into(),
            snapshot,
        });
    }

    pub fn subtitle_stored_with_message(
        &self,
        subtitle: Subtitle,
        wait_for_translation: bool,
        translation_targets: Vec<String>,
        message_id: &str,
    ) {
        self.publish(SubtitleLifecycleEvent::Final {
            utterance_id: Some(message_id.into()),
            subtitle: subtitle.clone(),
            from_asr: true,
        });
        self.osc.publish_subtitle_with_targets(
            subtitle,
            wait_for_translation,
            translation_targets,
            message_id.into(),
        );
    }

    pub fn subtitle_recorded(&self, subtitle: Subtitle) {
        self.publish(SubtitleLifecycleEvent::Final {
            utterance_id: None,
            subtitle,
            from_asr: false,
        });
    }

    /// Publish a conversation marker to desktop history without treating it as
    /// speech for VR, translation, or OSC output.
    pub fn room_marker_recorded(&self, subtitle: Subtitle) {
        self.publish(SubtitleLifecycleEvent::RoomMarker { subtitle });
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn remote_subtitle_recorded(&self, subtitle: Subtitle, message_id: &str) {
        debug_assert!(matches!(
            subtitle.source.as_str(),
            "vrchat_chatbox" | "chatbox"
        ));
        self.publish(SubtitleLifecycleEvent::Final {
            utterance_id: Some(message_id.into()),
            subtitle,
            from_asr: false,
        });
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn consume_recent_osc_echo(&self, text: &str) -> bool {
        self.osc.consume_recent_sent(text)
    }

    pub fn asr_partial(&self, message_id: &str, source: &str, text: &str, language: Option<&str>) {
        self.publish(SubtitleLifecycleEvent::RecognitionPartial {
            utterance_id: message_id.into(),
            source: source.into(),
            text: text.into(),
            language: language.map(str::to_owned),
            speaker: None,
        });
    }

    pub fn asr_player_partial(
        &self,
        message_id: &str,
        source: &str,
        text: &str,
        language: Option<&str>,
        speaker: &crate::models::SpeakerIdentity,
    ) {
        self.publish(SubtitleLifecycleEvent::RecognitionPartial {
            utterance_id: message_id.into(),
            source: source.into(),
            text: text.into(),
            language: language.map(str::to_owned),
            speaker: Some(speaker.clone()),
        });
    }

    pub fn asr_cancelled(&self, message_id: &str, source: &str, reason: &str) {
        self.publish(SubtitleLifecycleEvent::RecognitionCancelled {
            utterance_id: message_id.into(),
            source: source.into(),
            reason: reason.into(),
        });
    }

    pub fn asr_reset(&self, source: &str) {
        self.publish(SubtitleLifecycleEvent::RecognitionReset {
            source: source.into(),
        });
    }

    pub fn asr_failed(&self, message_id: Option<&str>, source: &str, code: &str, detail: &str) {
        self.publish(SubtitleLifecycleEvent::RecognitionFailed {
            utterance_id: message_id.map(str::to_owned),
            source: source.into(),
            code: code.into(),
            detail: detail.into(),
        });
    }

    pub fn translation_started_with_message(
        &self,
        subtitle_id: i64,
        target_language: &str,
        preferred: bool,
        message_id: &str,
        source: &str,
    ) {
        self.publish(SubtitleLifecycleEvent::TranslationStarted {
            message_id: message_id.into(),
            source: source.into(),
            subtitle_id,
            target_language: target_language.into(),
            preferred,
        });
    }

    pub fn translation_partial_with_message(
        &self,
        subtitle_id: i64,
        text: String,
        target_language: String,
        preferred: bool,
        message_id: &str,
        source: &str,
    ) {
        self.publish(SubtitleLifecycleEvent::TranslationPartial {
            message_id: message_id.into(),
            source: source.into(),
            subtitle_id,
            text,
            target_language,
            preferred,
        });
    }

    pub fn translation_completed_with_message(
        &self,
        subtitle_id: i64,
        translation: SubtitleTranslation,
        preferred: bool,
        message_id: &str,
        source: &str,
    ) {
        if !matches!(source, "vrchat_chatbox" | "chatbox") {
            self.osc
                .translation_completed(subtitle_id, translation.clone(), preferred);
        }
        self.publish(SubtitleLifecycleEvent::TranslationCompleted {
            message_id: message_id.into(),
            source: source.into(),
            subtitle_id,
            translation,
            preferred,
        });
    }

    pub fn translations_replaced_with_message(
        &self,
        subtitle_id: i64,
        translations: Vec<SubtitleTranslation>,
        message_id: &str,
        source: &str,
    ) {
        if !matches!(source, "vrchat_chatbox" | "chatbox") {
            for (index, translation) in translations.iter().enumerate() {
                self.osc
                    .translation_completed(subtitle_id, translation.clone(), index == 0);
            }
        }
        self.publish(SubtitleLifecycleEvent::TranslationsReplaced {
            message_id: message_id.into(),
            source: source.into(),
            subtitle_id,
            translations,
        });
    }

    pub fn translation_failed_with_message(&self, failure: TranslationFailure<'_>) {
        if !matches!(failure.source, "vrchat_chatbox" | "chatbox") {
            self.osc.translation_failed(
                failure.subtitle_id,
                failure.target_language,
                failure.preferred,
            );
        }
        self.publish(SubtitleLifecycleEvent::TranslationFailed {
            message_id: failure.message_id.into(),
            source: failure.source.into(),
            subtitle_id: failure.subtitle_id,
            target_language: failure.target_language.into(),
            preferred: failure.preferred,
            code: failure.code,
            detail: failure.detail,
        });
    }

    pub fn chatbox_sent(&self, message_id: &str, message: &ChatboxMessage) {
        self.events.chatbox_sent(message_id, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OscConfig;
    use crate::models::now_iso8601;

    #[tokio::test]
    async fn remote_chatbox_original_success_and_failure_never_send_osc() {
        let receiver = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let config = OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: false,
            preserve_original_text: true,
            ..Default::default()
        };
        let osc = OscChatboxDispatcher::new(config);
        // A wrongly forwarded remote result would release this local pending send.
        let mut local = subtitle(91);
        local.source = "microphone".into();
        osc.publish_subtitle_with_targets(local, true, vec!["ja".into()], "local-91".into());
        let output = SubtitleLifecyclePublisher::new(osc);
        let mut events = output.subscribe_presentation_events();
        let mut remote = subtitle(91);
        remote.source = "vrchat_chatbox".into();
        output.remote_subtitle_recorded(remote, "remote-91");
        let translation = SubtitleTranslation {
            source_group: None,
            text: "Translated remote text".into(),
            source_language: None,
            target_language: "ja".into(),
            provider: "test".into(),
            model: None,
            created_at: now_iso8601(),
        };
        output.translation_completed_with_message(
            91,
            translation,
            true,
            "remote-91",
            "vrchat_chatbox",
        );
        output.translation_failed_with_message(TranslationFailure {
            subtitle_id: 91,
            code: "translation.not_configured".into(),
            detail: "test".into(),
            target_language: "ja",
            preferred: false,
            message_id: "remote-91",
            source: "vrchat_chatbox",
        });
        assert!(
            matches!(events.recv().await.unwrap(), PresentationEvent::Final { utterance_id, subtitle }
            if utterance_id.as_deref() == Some("remote-91") && subtitle.source == "vrchat_chatbox")
        );
        assert!(matches!(
            events.recv().await.unwrap(),
            PresentationEvent::TranslationCompleted {
                subtitle_id: 91,
                ..
            }
        ));
        let mut own_chatbox = subtitle(92);
        own_chatbox.source = "chatbox".into();
        output.remote_subtitle_recorded(own_chatbox, "self-92");
        let own_translation = SubtitleTranslation {
            source_group: None,
            text: "Translated self text".into(),
            source_language: None,
            target_language: "ja".into(),
            provider: "test".into(),
            model: None,
            created_at: now_iso8601(),
        };
        output.translation_completed_with_message(92, own_translation, true, "self-92", "chatbox");
        output.translation_failed_with_message(TranslationFailure {
            subtitle_id: 92,
            code: "translation.not_configured".into(),
            detail: "test".into(),
            target_language: "ja",
            preferred: false,
            message_id: "self-92",
            source: "chatbox",
        });
        assert!(
            matches!(events.recv().await.unwrap(), PresentationEvent::Final { utterance_id, subtitle }
            if utterance_id.as_deref() == Some("self-92") && subtitle.source == "chatbox")
        );
        assert!(matches!(
            events.recv().await.unwrap(),
            PresentationEvent::TranslationCompleted {
                subtitle_id: 92,
                ..
            }
        ));
        let mut bytes = [0; 1024];
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(150),
                receiver.recv(&mut bytes)
            )
            .await
            .is_err()
        );
    }

    fn subtitle(id: i64) -> Subtitle {
        Subtitle {
            speaker: None,
            id: Some(id),
            conversation_id: Some("conversation-test".into()),
            text: "hello".into(),
            language: Some("en".into()),
            started_at: None,
            ended_at: None,
            source: "speaker".into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        }
    }

    #[tokio::test]
    async fn room_markers_reach_desktop_history_without_presentation_events() {
        let output =
            SubtitleLifecyclePublisher::new(OscChatboxDispatcher::new(OscConfig::default()));
        let mut history = output.subscribe();
        let mut presentation = output.subscribe_presentation_events();
        let mut marker = subtitle(9);
        marker.source = "world".into();
        marker.text = "Cozy Cafe".into();
        output.room_marker_recorded(marker);
        let published = history.recv().await.unwrap();
        assert!(matches!(
            published.as_ref(),
            SubtitleLifecycleEvent::RoomMarker { subtitle }
                if subtitle.source == "world" && subtitle.text == "Cozy Cafe"
        ));
        assert!(presentation.try_recv().is_err());
    }

    #[tokio::test]
    async fn recognition_and_automatic_translation_share_the_message_id() {
        let events = DomainEventHub::new();
        let mut receiver = events.subscribe();
        let output = SubtitleLifecyclePublisher::with_domain_events(
            OscChatboxDispatcher::new(OscConfig::default()),
            events,
        );
        output.subtitle_stored_with_message(
            subtitle(7),
            true,
            vec!["zh-Hans".into()],
            "utterance-7",
        );
        output.translation_started_with_message(7, "zh-Hans", true, "utterance-7", "speaker");

        let final_event = receiver.recv().await.unwrap();
        let translation_event = receiver.recv().await.unwrap();
        assert_eq!(final_event.event_type, "asr.final");
        assert_eq!(final_event.payload["subtitle"]["id"], 7);
        assert_eq!(translation_event.event_type, "translation.started");
        assert_eq!(final_event.message_id, "utterance-7");
        assert_eq!(translation_event.message_id, final_event.message_id);
    }

    #[tokio::test]
    async fn presentation_final_and_translation_updates_are_published() {
        let events = DomainEventHub::new();
        let mut domain_receiver = events.subscribe();
        let output = SubtitleLifecyclePublisher::with_domain_events(
            OscChatboxDispatcher::new(OscConfig::default()),
            events,
        );
        let mut receiver = output.subscribe_presentation_events();

        output.asr_partial("utterance-7", "speaker", "hel", Some("en"));
        let partial = domain_receiver.recv().await.unwrap();
        assert_eq!(partial.event_type, "asr.partial");
        assert_eq!(partial.message_id, "utterance-7");
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::RecognitionPartial {
                utterance_id,
                source,
                text,
                language,
                ..
            } if utterance_id == "utterance-7"
                && source == "speaker"
                && text == "hel"
                && language.as_deref() == Some("en")
        ));

        output.subtitle_stored_with_message(
            subtitle(7),
            true,
            vec!["zh-Hans".into()],
            "utterance-7",
        );
        output.translation_partial_with_message(
            7,
            "你".into(),
            "zh-Hans".into(),
            true,
            "utterance-7",
            "speaker",
        );
        let translation = SubtitleTranslation {
            source_group: None,
            text: "你好".into(),
            source_language: Some("en".into()),
            target_language: "zh-Hans".into(),
            provider: "test".into(),
            model: None,
            created_at: now_iso8601(),
        };
        output.translation_completed_with_message(7, translation, true, "utterance-7", "speaker");

        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::Final { utterance_id, subtitle }
                if utterance_id.as_deref() == Some("utterance-7") && subtitle.id == Some(7)
        ));
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::TranslationPartial {
                subtitle_id: 7,
                target_language,
                preferred: true,
                ..
            } if target_language == "zh-Hans"
        ));
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::TranslationCompleted {
                subtitle_id: 7,
                preferred: true,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn non_preferred_translations_are_published_for_overlay_display() {
        let output =
            SubtitleLifecyclePublisher::new(OscChatboxDispatcher::new(OscConfig::default()));
        let mut receiver = output.subscribe_presentation_events();

        output.translation_partial_with_message(
            7,
            "こ".into(),
            "ja".into(),
            false,
            "utterance-7",
            "speaker",
        );
        let translation = SubtitleTranslation {
            source_group: None,
            text: "こんにちは".into(),
            source_language: Some("en".into()),
            target_language: "ja".into(),
            provider: "test".into(),
            model: None,
            created_at: now_iso8601(),
        };
        output.translation_completed_with_message(7, translation, false, "utterance-7", "speaker");

        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::TranslationPartial {
                target_language,
                preferred: false,
                ..
            } if target_language == "ja"
        ));
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::TranslationCompleted {
                preferred: false,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn recognition_termination_is_published_for_overlay_cleanup() {
        let output =
            SubtitleLifecyclePublisher::new(OscChatboxDispatcher::new(OscConfig::default()));
        let mut receiver = output.subscribe_presentation_events();

        output.asr_cancelled("utterance-7", "speaker", "filtered");
        output.asr_failed(Some("utterance-8"), "speaker", "asr.failed", "failed");
        output.asr_reset("microphone");
        output.asr_failed(None, "speaker", "asr.disconnected", "disconnected");

        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::RecognitionCancelled { utterance_id, source }
                if utterance_id == "utterance-7" && source == "speaker"
        ));
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::RecognitionCancelled { utterance_id, source }
                if utterance_id == "utterance-8" && source == "speaker"
        ));
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::RecognitionReset { source } if source == "microphone"
        ));
        assert!(matches!(
            receiver.recv().await.unwrap(),
            PresentationEvent::RecognitionReset { source } if source == "speaker"
        ));
    }

    #[tokio::test]
    async fn lagged_presentation_receivers_do_not_block_publishers() {
        let output =
            SubtitleLifecyclePublisher::new(OscChatboxDispatcher::new(OscConfig::default()));
        let mut receiver = output.subscribe_presentation_events();

        for index in 0..300 {
            output.subtitle_recorded(subtitle(index));
        }

        assert!(matches!(
            receiver.recv().await,
            Err(broadcast::error::RecvError::Lagged(_))
        ));
    }

    #[tokio::test]
    async fn translations_replaced_broadcasts_presentation_and_lifecycle_events() {
        let output =
            SubtitleLifecyclePublisher::new(OscChatboxDispatcher::new(OscConfig::default()));
        let mut presentation_rx = output.subscribe_presentation_events();
        let mut lifecycle_rx = output.subscribe();

        let replacement = SubtitleTranslation {
            source_group: None,
            text: "新的译文".into(),
            source_language: Some("en".into()),
            target_language: "zh-Hans".into(),
            provider: "test".into(),
            model: Some("model-1".into()),
            created_at: now_iso8601(),
        };
        output.translations_replaced_with_message(
            42,
            vec![replacement.clone()],
            "retranslate-42",
            "speaker",
        );

        assert!(matches!(
            presentation_rx.recv().await.unwrap(),
            PresentationEvent::TranslationsReplaced { subtitle_id: 42, translations }
                if translations == vec![replacement.clone()]
        ));
        assert!(matches!(
            lifecycle_rx.recv().await.unwrap().as_ref(),
            SubtitleLifecycleEvent::TranslationsReplaced { subtitle_id: 42, translations, .. }
                if translations == &vec![replacement]
        ));
    }
}
