use tokio::sync::broadcast;

use crate::chatbox::ChatboxMessage;
use crate::domain_events::DomainEventHub;
use crate::models::{Subtitle, SubtitleTranslation};
use crate::osc::OscChatboxDispatcher;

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

#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TranslationEvent {
    TranslationStarted {
        subtitle_id: i64,
        target_language: String,
        preferred: bool,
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
    TranslationFailed {
        subtitle_id: i64,
        target_language: String,
        preferred: bool,
        code: String,
        detail: String,
    },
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

/// Owns the fan-out from subtitle lifecycle events to UI broadcasts and the
/// optional VRChat OSC output. Recognition and translation workflows report
/// domain outcomes here instead of depending on a concrete output protocol.
#[derive(Clone)]
pub struct SubtitleLifecyclePublisher {
    subtitles: broadcast::Sender<Subtitle>,
    translations: broadcast::Sender<TranslationEvent>,
    presentation: broadcast::Sender<PresentationEvent>,
    osc: OscChatboxDispatcher,
    events: DomainEventHub,
}

impl SubtitleLifecyclePublisher {
    #[cfg(test)]
    pub fn new(
        subtitles: broadcast::Sender<Subtitle>,
        translations: broadcast::Sender<TranslationEvent>,
        osc: OscChatboxDispatcher,
    ) -> Self {
        Self::with_domain_events(subtitles, translations, osc, DomainEventHub::new())
    }

    pub fn with_domain_events(
        subtitles: broadcast::Sender<Subtitle>,
        translations: broadcast::Sender<TranslationEvent>,
        osc: OscChatboxDispatcher,
        events: DomainEventHub,
    ) -> Self {
        let (presentation, _) = broadcast::channel(256);
        Self {
            subtitles,
            translations,
            presentation,
            osc,
            events,
        }
    }

    pub fn subscribe_subtitles(&self) -> broadcast::Receiver<Subtitle> {
        self.subtitles.subscribe()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn speaker_updated(&self, speaker: &crate::models::SpeakerIdentity) {
        self.events.speaker_updated(speaker);
        let _ = self.presentation.send(PresentationEvent::SpeakerUpdated {
            speaker: speaker.clone(),
        });
    }

    pub fn live_translation(&self, source: &str, snapshot: crate::models::LiveTranslation) {
        self.events.live_translation(source, &snapshot);
        let _ = self
            .presentation
            .send(PresentationEvent::LiveTranslationUpdated {
                source: source.into(),
                snapshot,
            });
    }

    pub fn subscribe_translations(&self) -> broadcast::Receiver<TranslationEvent> {
        self.translations.subscribe()
    }

    pub fn subscribe_presentation_events(&self) -> broadcast::Receiver<PresentationEvent> {
        self.presentation.subscribe()
    }

    pub fn subtitle_stored_with_message(
        &self,
        subtitle: Subtitle,
        wait_for_translation: bool,
        translation_targets: Vec<String>,
        message_id: &str,
    ) {
        self.events.asr_final(message_id, &subtitle);
        self.publish_subtitle(subtitle.clone(), Some(message_id));
        self.osc.publish_subtitle_with_targets(
            subtitle,
            wait_for_translation,
            translation_targets,
            message_id.into(),
        );
    }

    pub fn subtitle_recorded(&self, subtitle: Subtitle) {
        self.publish_subtitle(subtitle, None);
    }

    /// Publish a conversation marker to desktop history without treating it as
    /// speech for VR, translation, or OSC output.
    pub fn room_marker_recorded(&self, subtitle: Subtitle) {
        let _ = self.subtitles.send(subtitle);
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn remote_subtitle_recorded(&self, subtitle: Subtitle, message_id: &str) {
        debug_assert!(matches!(
            subtitle.source.as_str(),
            "vrchat_chatbox" | "chatbox"
        ));
        self.publish_subtitle(subtitle, Some(message_id));
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn consume_recent_osc_echo(&self, text: &str) -> bool {
        self.osc.consume_recent_sent(text)
    }

    fn publish_subtitle(&self, subtitle: Subtitle, utterance_id: Option<&str>) {
        let _ = self.subtitles.send(subtitle.clone());
        let _ = self.presentation.send(PresentationEvent::Final {
            utterance_id: utterance_id.map(str::to_owned),
            subtitle,
        });
    }

    pub fn asr_partial(&self, message_id: &str, source: &str, text: &str, language: Option<&str>) {
        self.events.asr_partial(message_id, source, text, language);
        let _ = self
            .presentation
            .send(PresentationEvent::RecognitionPartial {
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
        self.events
            .asr_player_partial(message_id, source, text, language, speaker);
        let _ = self
            .presentation
            .send(PresentationEvent::RecognitionPartial {
                utterance_id: message_id.into(),
                source: source.into(),
                text: text.into(),
                language: language.map(str::to_owned),
                speaker: Some(speaker.clone()),
            });
    }

    pub fn asr_cancelled(&self, message_id: &str, source: &str, reason: &str) {
        self.events.asr_cancelled(message_id, source, reason);
        let _ = self
            .presentation
            .send(PresentationEvent::RecognitionCancelled {
                utterance_id: message_id.into(),
                source: source.into(),
            });
    }

    pub fn asr_reset(&self, source: &str) {
        self.events.asr_reset(source);
        let _ = self.presentation.send(PresentationEvent::RecognitionReset {
            source: source.into(),
        });
    }

    pub fn asr_failed(&self, message_id: Option<&str>, source: &str, code: &str, detail: &str) {
        self.events.asr_failed(message_id, source, code, detail);
        let event = match message_id {
            Some(utterance_id) => PresentationEvent::RecognitionCancelled {
                utterance_id: utterance_id.into(),
                source: source.into(),
            },
            None => PresentationEvent::RecognitionReset {
                source: source.into(),
            },
        };
        let _ = self.presentation.send(event);
    }

    pub fn translation_started_with_message(
        &self,
        subtitle_id: i64,
        target_language: &str,
        preferred: bool,
        message_id: &str,
        source: &str,
    ) {
        self.events
            .translation_started(message_id, source, subtitle_id, target_language);
        let _ = self
            .translations
            .send(TranslationEvent::TranslationStarted {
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
        self.events
            .translation_partial(message_id, source, subtitle_id, &text, &target_language);
        let _ = self
            .presentation
            .send(PresentationEvent::TranslationPartial {
                subtitle_id,
                text: text.clone(),
                target_language: target_language.clone(),
                preferred,
            });
        let _ = self
            .translations
            .send(TranslationEvent::TranslationPartial {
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
        self.events
            .translation_completed(message_id, source, subtitle_id, &translation);
        if !matches!(source, "vrchat_chatbox" | "chatbox") {
            self.osc
                .translation_completed(subtitle_id, translation.clone(), preferred);
        }
        let _ = self
            .presentation
            .send(PresentationEvent::TranslationCompleted {
                subtitle_id,
                translation: translation.clone(),
                preferred,
            });
        let _ = self
            .translations
            .send(TranslationEvent::TranslationCompleted {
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
        for (index, translation) in translations.iter().enumerate() {
            self.events
                .translation_completed(message_id, source, subtitle_id, translation);
            if !matches!(source, "vrchat_chatbox" | "chatbox") {
                self.osc
                    .translation_completed(subtitle_id, translation.clone(), index == 0);
            }
        }
        let _ = self
            .presentation
            .send(PresentationEvent::TranslationsReplaced {
                subtitle_id,
                translations: translations.clone(),
            });
        let _ = self
            .translations
            .send(TranslationEvent::TranslationsReplaced {
                subtitle_id,
                translations,
            });
    }

    pub fn translation_failed_with_message(&self, failure: TranslationFailure<'_>) {
        self.events.translation_failed(
            failure.message_id,
            failure.source,
            failure.subtitle_id,
            failure.target_language,
            &failure.code,
            &failure.detail,
        );
        if !matches!(failure.source, "vrchat_chatbox" | "chatbox") {
            self.osc.translation_failed(
                failure.subtitle_id,
                failure.target_language,
                failure.preferred,
            );
        }
        let _ = self.translations.send(TranslationEvent::TranslationFailed {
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
        let (subtitles, _) = broadcast::channel(8);
        let (translations, _) = broadcast::channel(8);
        let osc = OscChatboxDispatcher::new(config);
        // A wrongly forwarded remote result would release this local pending send.
        let mut local = subtitle(91);
        local.source = "microphone".into();
        osc.publish_subtitle_with_targets(local, true, vec!["ja".into()], "local-91".into());
        let output = SubtitleLifecyclePublisher::new(subtitles, translations, osc);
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
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let output = SubtitleLifecyclePublisher::new(
            subtitles,
            translations,
            OscChatboxDispatcher::new(OscConfig::default()),
        );
        let mut history = output.subscribe_subtitles();
        let mut presentation = output.subscribe_presentation_events();
        let mut marker = subtitle(9);
        marker.source = "world".into();
        marker.text = "Cozy Cafe".into();
        output.room_marker_recorded(marker);
        let published = history.recv().await.unwrap();
        assert_eq!(published.source, "world");
        assert_eq!(published.text, "Cozy Cafe");
        assert!(presentation.try_recv().is_err());
    }

    #[tokio::test]
    async fn recognition_and_automatic_translation_share_the_message_id() {
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let events = DomainEventHub::new();
        let mut receiver = events.subscribe();
        let output = SubtitleLifecyclePublisher::with_domain_events(
            subtitles,
            translations,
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
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let events = DomainEventHub::new();
        let mut domain_receiver = events.subscribe();
        let output = SubtitleLifecyclePublisher::with_domain_events(
            subtitles,
            translations,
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
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let output = SubtitleLifecyclePublisher::new(
            subtitles,
            translations,
            OscChatboxDispatcher::new(OscConfig::default()),
        );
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
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let output = SubtitleLifecyclePublisher::new(
            subtitles,
            translations,
            OscChatboxDispatcher::new(OscConfig::default()),
        );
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
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let output = SubtitleLifecyclePublisher::new(
            subtitles,
            translations,
            OscChatboxDispatcher::new(OscConfig::default()),
        );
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
    async fn translations_replaced_broadcasts_presentation_and_translation_events() {
        let (subtitles, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let output = SubtitleLifecyclePublisher::new(
            subtitles,
            translations,
            OscChatboxDispatcher::new(OscConfig::default()),
        );
        let mut presentation_rx = output.subscribe_presentation_events();
        let mut translation_rx = output.subscribe_translations();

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
            translation_rx.recv().await.unwrap(),
            TranslationEvent::TranslationsReplaced { subtitle_id: 42, translations }
                if translations == vec![replacement]
        ));
    }
}
