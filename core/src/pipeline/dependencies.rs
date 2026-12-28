use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use tokio::sync::broadcast;

use crate::asr::{ModelManager, QwenRuntime};
use crate::config::AppConfig;
use crate::conversation_catalog::CatalogBroadcast;
use crate::db::Database;
use crate::models::{LiveTranscription, Subtitle, SubtitleTranslation, now_iso8601};
use crate::subtitle_output::{SubtitleLifecyclePublisher, TranslationFailure};
use crate::translation::TranslationDispatcher;
use crate::vrchat_chatbox::TaskValidity;

use super::native_translation::NativeTranslationCoordinator;
use super::persistence::SubtitleStore;
use super::player_scope::PlayerScope;
use super::text_processing::{automatic_translation_targets, normalize_asr_output};

pub(super) struct RecognizedText {
    pub(super) text: String,
    pub(super) language: Option<String>,
    pub(super) speaker: Option<crate::models::SpeakerIdentity>,
}

#[derive(Clone)]
pub(crate) struct PipelineDependencies {
    store: SubtitleStore,
    live: broadcast::Sender<LiveTranscription>,
    translation: TranslationDispatcher,
    config: Arc<RwLock<AppConfig>>,
    language_session: Arc<RwLock<crate::language_session::ActiveLanguageSession>>,
    output: SubtitleLifecyclePublisher,
    native_translation: NativeTranslationCoordinator,
    managed_qwen: Option<(Arc<QwenRuntime>, Arc<ModelManager>)>,
    player_scope: PlayerScope,
    asr_context_source: Option<crate::asr::AsrContextSource>,
    prefer_traditional_chinese: Arc<AtomicBool>,
}

impl PipelineDependencies {
    pub(super) fn player_selected(&self, speaker: &crate::models::SpeakerIdentity) -> bool {
        self.player_scope.player_selected(&self.config, speaker)
    }

    pub(super) fn current_player_selected(&self) -> bool {
        self.player_scope.current_player_selected(&self.config)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        database: Arc<Mutex<Database>>,
        live: broadcast::Sender<LiveTranscription>,
        conversation_catalog: broadcast::Sender<CatalogBroadcast>,
        translation: TranslationDispatcher,
        config: Arc<RwLock<AppConfig>>,
        language_session: Arc<RwLock<crate::language_session::ActiveLanguageSession>>,
        output: SubtitleLifecyclePublisher,
    ) -> Self {
        Self {
            store: SubtitleStore::new(database, conversation_catalog),
            live,
            translation,
            config,
            language_session,
            output,
            native_translation: NativeTranslationCoordinator::default(),
            managed_qwen: None,
            player_scope: PlayerScope::default(),
            asr_context_source: None,
            prefer_traditional_chinese: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn with_catalog_db(mut self, db_read: Arc<Mutex<Database>>) -> Self {
        self.store.with_catalog_db(db_read);
        self
    }

    pub(crate) fn with_asr_context_source(mut self, source: crate::asr::AsrContextSource) -> Self {
        self.asr_context_source = Some(source);
        self
    }

    pub(super) fn asr_context_source(
        &self,
        speaker: Option<&crate::models::SpeakerIdentity>,
    ) -> Option<crate::asr::AsrContextSource> {
        let source = self.asr_context_source.as_ref()?;
        Some(match speaker {
            Some(speaker) => source.for_player(speaker.clone()),
            None => source.clone(),
        })
    }

    pub(crate) fn with_room_context(
        mut self,
        room_context: crate::room_context::RoomContextReader,
    ) -> Self {
        self.store.with_room_context(room_context);
        self
    }

    pub(crate) fn with_managed_qwen(
        mut self,
        runtime: Arc<QwenRuntime>,
        manager: Arc<ModelManager>,
    ) -> Self {
        self.managed_qwen = Some((runtime, manager));
        self
    }

    pub(crate) fn with_prefer_traditional_chinese(mut self, prefer: Arc<AtomicBool>) -> Self {
        self.prefer_traditional_chinese = prefer;
        self
    }

    pub(crate) fn managed_qwen(&self) -> Option<(Arc<QwenRuntime>, Arc<ModelManager>)> {
        self.managed_qwen.clone()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn with_player(mut self, speaker: crate::models::SpeakerIdentity) -> Self {
        self.player_scope.with_player(speaker);
        self.native_translation.reset();
        self
    }

    pub(super) fn player_validity(&self) -> Option<TaskValidity> {
        self.player_scope.validity()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn invalidate_player(&self) {
        self.player_scope.invalidate();
    }

    pub(super) fn player_identity(&self) -> Option<crate::models::SpeakerIdentity> {
        self.player_scope.identity()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn update_player(&self, speaker: &crate::models::SpeakerIdentity) -> bool {
        self.player_scope.update_player(speaker)
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) async fn publish_speaker(&self, speaker: crate::models::SpeakerIdentity) {
        self.player_scope.sync_shared_identity(&speaker);
        self.store.update_speaker_identity(speaker.clone()).await;
        self.output.speaker_updated(&speaker);
    }

    pub(super) fn scope_id(&self, id: &str) -> String {
        self.player_scope.scope_id(id)
    }

    pub(super) fn scope_event(&self, event: crate::asr::CloudEvent) -> crate::asr::CloudEvent {
        self.player_scope.scope_event(event)
    }

    pub(super) fn store(&self) -> &SubtitleStore {
        &self.store
    }

    pub(super) fn config(&self) -> &Arc<RwLock<AppConfig>> {
        &self.config
    }

    pub(super) fn language_session(
        &self,
    ) -> &Arc<RwLock<crate::language_session::ActiveLanguageSession>> {
        &self.language_session
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn enqueue_translation(
        &self,
        subtitle: Subtitle,
        targets: Vec<crate::config::TranslationTargetConfig>,
        prompt: crate::config::TranslationPromptConfig,
        profiles: Vec<crate::config::ApiProfile>,
        message_id: String,
        include_vrcx_context: bool,
        preferred_first: bool,
    ) -> Result<(), String> {
        match self.player_validity() {
            Some(validity) => self.translation.enqueue_guarded(
                subtitle,
                targets,
                prompt,
                profiles,
                message_id,
                include_vrcx_context,
                preferred_first,
                validity,
            ),
            None => self.translation.enqueue(
                subtitle,
                targets,
                prompt,
                profiles,
                message_id,
                include_vrcx_context,
                preferred_first,
            ),
        }
    }

    pub(super) fn output(&self) -> &SubtitleLifecyclePublisher {
        &self.output
    }

    pub(crate) fn publish_live_translation(
        &self,
        source: &str,
        mut snapshot: crate::models::LiveTranslation,
    ) {
        if !self.current_player_selected() {
            return;
        }
        let source_language = snapshot.language.clone();
        let (text, next_language) = normalize_asr_output(
            &self.prefer_traditional_chinese,
            snapshot.text,
            source_language.clone(),
        );
        snapshot.text = text;
        snapshot.language = next_language;
        if let Some(completed) = snapshot.completed_original.take() {
            let (completed, completed_language) =
                normalize_asr_output(&self.prefer_traditional_chinese, completed, source_language);
            snapshot.completed_original = Some(completed);
            if snapshot.language.is_none() || completed_language.as_deref() == Some("zh-Hant") {
                snapshot.language = completed_language;
            }
        }
        if source == "microphone" {
            snapshot.speaker = None;
        }
        self.player_scope
            .track_preview(snapshot.utterance_id.clone());
        self.output.live_translation(source, snapshot);
    }

    pub(crate) fn publish_live(&self, mut event: LiveTranscription) {
        if !self.current_player_selected() {
            return;
        }
        if let LiveTranscription::Partial { text, language, .. } = &mut event {
            let (normalized_text, normalized_language) = normalize_asr_output(
                &self.prefer_traditional_chinese,
                std::mem::take(text),
                language.take(),
            );
            *text = normalized_text;
            *language = normalized_language;
        }
        match &event {
            LiveTranscription::Partial {
                utterance_id,
                source,
                text,
                language,
            } => {
                if let Some(speaker) = self.player_identity() {
                    self.player_scope.track_preview(utterance_id.clone());
                    self.output.asr_player_partial(
                        utterance_id,
                        source,
                        text,
                        language.as_deref(),
                        &speaker,
                    );
                } else {
                    self.output
                        .asr_partial(utterance_id, source, text, language.as_deref());
                }
            }
            LiveTranscription::Failed {
                utterance_id,
                source,
                code,
                detail,
            } => {
                if self.player_scope.is_player_scoped() {
                    if let Some(id) = utterance_id {
                        self.player_scope.remove_preview(id);
                    } else {
                        self.reset_recognition(source);
                    }
                }
                let scoped = self.player_scope.session_failure_id();
                self.output.asr_failed(
                    utterance_id.as_deref().or(scoped.as_deref()),
                    source,
                    code,
                    detail,
                );
            }
            LiveTranscription::AudioLevel { .. } => {}
        }
        if let LiveTranscription::Failed { source, .. } = &event {
            self.native_translation
                .fail_pending_native(source, &self.output);
        }
        let _ = self.live.send(event);
    }

    pub(crate) fn cancel_recognition(&self, utterance_id: &str, source: &str, reason: &str) {
        self.player_scope.remove_preview(utterance_id);
        self.output.asr_cancelled(utterance_id, source, reason);
    }

    pub(crate) fn reset_recognition(&self, source: &str) {
        self.native_translation
            .fail_pending_native(source, &self.output);
        if !self.player_scope.is_player_scoped() {
            self.output.asr_reset(source);
        } else {
            for id in self.player_scope.drain_previews() {
                self.output
                    .asr_cancelled(&id, source, "player_session_ended");
            }
        }
    }

    pub(crate) async fn publish_text(
        &self,
        text: String,
        language: Option<String>,
        source: &'static str,
        message_id: String,
    ) -> Result<(), String> {
        self.publish_text_with_translation(
            RecognizedText {
                text,
                language,
                speaker: self.player_identity(),
            },
            source,
            message_id,
            None,
            false,
        )
        .await
    }

    pub(crate) async fn publish_native_translation(
        &self,
        source: &'static str,
        result: crate::asr::LiveTranslationResult,
    ) -> Result<(), String> {
        self.native_translation
            .publish_native_translation(self, source, result)
            .await
    }

    pub(crate) async fn publish_native_translation_update(
        &self,
        source: &'static str,
        result: crate::asr::LiveTranslationResult,
    ) -> Result<(), String> {
        self.native_translation
            .publish_native_translation_update(self, source, result)
            .await
    }

    pub(super) async fn publish_text_with_translation(
        &self,
        transcript: RecognizedText,
        source: &'static str,
        message_id: String,
        native: Option<SubtitleTranslation>,
        native_pending: bool,
    ) -> Result<(), String> {
        if !self.current_player_selected() {
            self.output
                .asr_cancelled(&message_id, source, "track_unselected");
            return Ok(());
        }
        let RecognizedText {
            text,
            language,
            speaker,
        } = transcript;
        self.player_scope.remove_preview(&message_id);
        let text = text.trim().to_string();
        if text.is_empty() {
            self.output.asr_cancelled(&message_id, source, "empty");
            return Ok(());
        }
        let original_language = language.clone();
        let (text, language) =
            normalize_asr_output(&self.prefer_traditional_chinese, text, language);
        let subtitle = Subtitle {
            speaker,
            id: None,
            conversation_id: None,
            text,
            language,
            started_at: None,
            ended_at: None,
            source: source.into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        };
        let native_record = native
            .clone()
            .filter(|translation| !translation.text.is_empty());
        let (saved, native_error) = match self
            .store
            .store_subtitle(
                subtitle,
                self.player_scope.player_identity_handle(),
                native_record,
                self.player_validity(),
            )
            .await
        {
            Ok(Some(saved)) => saved,
            Ok(None) => return Ok(()),
            Err(detail) => {
                self.output
                    .asr_failed(Some(&message_id), source, "asr.storage_failed", &detail);
                return Err(detail);
            }
        };
        if !self.current_player_selected() {
            return Ok(());
        }
        let (mut translation_targets, translation_prompt, api_profiles, include_vrcx_context) = {
            let config = self.config.read().expect("config lock");
            let language = self
                .language_session
                .read()
                .expect("language session lock")
                .resolve(&config);
            let effective_source_language = original_language
                .as_deref()
                .filter(|lang| crate::language_detect::has_explicit_language(Some(lang)))
                .or_else(|| crate::language_detect::detect_language(&saved.text));
            (
                automatic_translation_targets(
                    &language.translation,
                    source,
                    effective_source_language,
                ),
                language.translation.prompt,
                config.asr.api_profiles.clone(),
                config.vrcx.enabled && config.vrcx.include_in_llm_context,
            )
        };
        if let (Some(targets), Some(native)) = (&mut translation_targets, &native) {
            targets.retain(|target| target.target_language != native.target_language);
        }
        let mut output_targets = translation_targets
            .as_ref()
            .map(|targets| {
                targets
                    .iter()
                    .map(|target| target.target_language.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Some(native) = &native
            && (native_pending || !native.text.is_empty())
        {
            output_targets.insert(0, native.target_language.clone());
        }
        self.output.subtitle_stored_with_message(
            saved.clone(),
            !output_targets.is_empty(),
            output_targets,
            &message_id,
        );
        if let Some(native) = &native {
            self.native_translation.handle_stored_native(
                &saved,
                native,
                native_pending,
                native_error,
                &message_id,
                source,
                &self.output,
            );
        }
        if let Some(targets) = translation_targets {
            if targets.is_empty() {
                return Ok(());
            }
            let failed_targets = targets.clone();
            let enqueue = self.enqueue_translation(
                saved.clone(),
                targets,
                translation_prompt,
                api_profiles,
                message_id.clone(),
                include_vrcx_context,
                native.is_none(),
            );
            if let Err(detail) = enqueue {
                if let Some(subtitle_id) = saved.id {
                    for (index, target) in failed_targets.iter().enumerate() {
                        self.output
                            .translation_failed_with_message(TranslationFailure {
                                subtitle_id,
                                code: "translation.queue_full".into(),
                                detail: detail.clone(),
                                target_language: &target.target_language,
                                preferred: native.is_none() && index == 0,
                                message_id: &message_id,
                                source,
                            });
                    }
                }
                tracing::warn!(%detail, "automatic translation was not queued");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{ApiAuthMode, ApiProfile, TranslationTargetConfig};

    #[tokio::test]
    async fn deselected_track_discards_late_previews_and_results_without_affecting_selected_track()
    {
        use crate::models::{LiveTranscription, SpeakerIdentity};
        let hub = crate::domain_events::DomainEventHub::new();
        let mut events = hub.subscribe();
        let base = super::super::tests::test_dependencies(hub);
        let first = base.clone().with_player(SpeakerIdentity {
            id: "track-a".into(),
            index: 0,
            display_name: None,
            user_id: Some("usr_00000000-0000-4000-8000-000000000001".into()),
        });
        let second = base.clone().with_player(SpeakerIdentity {
            id: "track-b".into(),
            index: 1,
            display_name: None,
            user_id: Some("usr_00000000-0000-4000-8000-000000000002".into()),
        });
        {
            let mut config = base.config.write().unwrap();
            config.audio.output.player_audio.source_mode = "allowlist".into();
            config.audio.output.player_audio.source_overrides.insert(
                "usr_00000000-0000-4000-8000-000000000001".into(),
                Default::default(),
            );
        }
        second.publish_live(LiveTranscription::Partial {
            utterance_id: "late-b".into(),
            source: "speaker".into(),
            text: "must not display".into(),
            language: None,
        });
        second.publish_live_translation("speaker", native_result().transcript);
        assert!(events.try_recv().is_err());
        second
            .publish_text("must not save".into(), None, "speaker", "late-b".into())
            .await
            .unwrap();
        first
            .publish_text("selected track".into(), None, "speaker", "a".into())
            .await
            .unwrap();
        let history = base
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(20)
            .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].speaker.as_ref().unwrap().id, "track-a");
        // Returning to everyone mode accepts new tracks again.
        {
            let mut config = base.config.write().unwrap();
            config.audio.output.player_audio.source_mode = "everyone".into();
            config.audio.output.player_audio.source_overrides.clear();
        }
        second
            .publish_text("enabled again".into(), None, "speaker", "new-b".into())
            .await
            .unwrap();
        assert_eq!(
            base.store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(20)
                .unwrap()
                .len(),
            2
        );
        second.invalidate_player();
        second
            .publish_text(
                "must not save after exclusion".into(),
                None,
                "speaker",
                "late-b-again".into(),
            )
            .await
            .unwrap();
        assert_eq!(
            base.store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(20)
                .unwrap()
                .len(),
            2
        );
    }

    fn native_result() -> crate::asr::LiveTranslationResult {
        crate::asr::LiveTranslationResult {
            pending: false,
            source_utterance_ids: vec!["native-1".into()],
            provider: crate::providers::GEMINI_PROVIDER.into(),
            transcript: crate::models::LiveTranslation {
                source_utterance_id: None,
                completed_original: None,
                conversation_preview: None,
                speaker: None,
                utterance_id: "native-1".into(),
                text: "Hello.".into(),
                language: Some("en".into()),
                translation: "你好。".into(),
                target_language: "zh-Hans".into(),
            },
            model: "gemini-4-live-translate".into(),
        }
    }

    #[tokio::test]
    async fn revoked_voice_source_suppresses_late_results_from_a_retired_task() {
        use crate::config::PlayerSourceOverride;
        use crate::models::SpeakerIdentity;
        let base =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let user = "usr_00000000-0000-4000-8000-000000000008";
        let speaker = SpeakerIdentity {
            id: "retired-track".into(),
            index: 0,
            display_name: None,
            user_id: Some(user.into()),
        };
        {
            let mut config = base.config.write().unwrap();
            config.audio.output.player_audio.source_mode = "allowlist".into();
            config.audio.output.player_audio.source_overrides.insert(
                user.into(),
                PlayerSourceOverride {
                    chatbox_disabled: true,
                    voice_disabled: false,
                },
            );
        }
        let task = base.clone().with_player(speaker);
        task.publish_text("kept".into(), None, "speaker", "before-revocation".into())
            .await
            .unwrap();
        base.config
            .write()
            .unwrap()
            .audio
            .output
            .player_audio
            .source_overrides
            .get_mut(user)
            .unwrap()
            .voice_disabled = true;
        // This task never leaves the active map, so only the source policy can stop it.
        task.publish_text("revoked".into(), None, "speaker", "after-revocation".into())
            .await
            .unwrap();
        let rows = base
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "kept");
    }

    #[tokio::test]
    async fn late_player_name_updates_saved_and_inflight_results_without_crossing_players() {
        use crate::models::SpeakerIdentity;
        let hub = crate::domain_events::DomainEventHub::new();
        let base = super::super::tests::test_dependencies(hub);
        let mut speaker = SpeakerIdentity {
            id: "vrc-actor".into(),
            index: 0,
            display_name: None,
            user_id: None,
        };
        let first = base.clone().with_player(speaker.clone());
        first
            .publish_text(
                "Before name".into(),
                None,
                "speaker",
                first.scope_id("before"),
            )
            .await
            .unwrap();
        // A retiring session and a new ASR task share late identity metadata.
        let replacement = base.clone().with_player(speaker.clone());
        let other = base.clone().with_player(SpeakerIdentity {
            id: "other-actor".into(),
            index: 1,
            display_name: None,
            user_id: None,
        });
        speaker.display_name = Some("VRC 玩家".into());
        base.publish_speaker(speaker.clone()).await;
        assert_eq!(first.player_identity(), Some(speaker.clone()));
        assert_eq!(replacement.player_identity(), Some(speaker.clone()));
        assert_eq!(other.player_identity().unwrap().display_name, None);
        first
            .publish_text(
                "Finishing retired task".into(),
                None,
                "speaker",
                first.scope_id("after"),
            )
            .await
            .unwrap();
        let mut native = native_result();
        native.transcript.speaker = Some(SpeakerIdentity {
            display_name: None,
            user_id: None,
            ..speaker.clone()
        });
        first
            .publish_native_translation("speaker", native)
            .await
            .unwrap();
        let database = base.store.database().lock().unwrap();
        let rows = database.subtitle_history(10).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter()
                .all(|row| row.speaker.as_ref() == Some(&speaker))
        );
    }

    #[tokio::test]
    async fn player_sessions_scope_native_and_plain_results_and_reset_only_their_previews() {
        use crate::asr::CloudEvent;
        use crate::models::{LiveTranscription, SpeakerIdentity};
        let hub = crate::domain_events::DomainEventHub::new();
        let mut events = hub.subscribe();
        let base = super::super::tests::test_dependencies(hub);
        let first = base.clone().with_player(SpeakerIdentity {
            id: "actor-1".into(),
            index: 0,
            display_name: None,
            user_id: None,
        });
        let second = base.clone().with_player(SpeakerIdentity {
            id: "actor-2".into(),
            index: 1,
            display_name: None,
            user_id: None,
        });
        assert_ne!(first.scope_id("sentence-1"), second.scope_id("sentence-1"));
        for player in [&first, &second] {
            while events.try_recv().is_ok() {}
            player.publish_live(LiveTranscription::Partial {
                utterance_id: player.scope_id("sentence-1"),
                source: "speaker".into(),
                text: "hello".into(),
                language: Some("en".into()),
            });
            let event = events.try_recv().unwrap();
            assert_eq!(
                event.payload["speaker"]["id"],
                player.player_identity().unwrap().id
            );
            player
                .publish_text(
                    "hello".into(),
                    Some("en".into()),
                    "speaker",
                    player.scope_id("sentence-1"),
                )
                .await
                .unwrap();
        }
        for service in [
            "qwen_live_translate",
            "openai_live_translate",
            "gemini_live_translate",
        ] {
            for player in [&first, &second] {
                let mut result = native_result();
                result.transcript.speaker = Some(SpeakerIdentity {
                    id: "provider-diarized-speaker".into(),
                    index: 99,
                    display_name: None,
                    user_id: None,
                });
                let event = player.scope_event(CloudEvent::LiveTranslation {
                    service: service.into(),
                    snapshot: Box::new(result.transcript.clone()),
                    completed: vec![result],
                    translations: vec![],
                    finished_preview_ids: vec!["old-preview".into()],
                });
                let CloudEvent::LiveTranslation {
                    snapshot,
                    completed,
                    finished_preview_ids,
                    ..
                } = event
                else {
                    unreachable!()
                };
                assert_eq!(snapshot.utterance_id, player.scope_id("native-1"));
                assert_eq!(
                    completed[0].source_utterance_ids,
                    [player.scope_id("native-1")]
                );
                assert_eq!(finished_preview_ids, [player.scope_id("old-preview")]);
                assert_eq!(
                    snapshot.speaker.as_ref().unwrap().id,
                    player.player_identity().unwrap().id
                );
                player.publish_live_translation("speaker", *snapshot);
                player
                    .publish_native_translation("speaker", completed[0].clone())
                    .await
                    .unwrap();
            }
        }
        let rows = base
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(20)
            .unwrap();
        assert_eq!(rows.len(), 8);
        for id in ["actor-1", "actor-2"] {
            let own: Vec<_> = rows
                .iter()
                .filter(|r| r.speaker.as_ref().unwrap().id == id)
                .collect();
            assert_eq!(own.len(), 4);
            assert_eq!(own.iter().filter(|s| !s.translations.is_empty()).count(), 3);
        }
        // A failed continuous session must not clear the other player's preview.
        while events.try_recv().is_ok() {}
        for player in [&first, &second] {
            let mut preview = native_result().transcript;
            preview.utterance_id = player.scope_id("preview-2");
            player.publish_live_translation("speaker", preview);
        }
        while events.try_recv().is_ok() {}
        first.reset_recognition("speaker");
        assert!(second.player_scope.has_previews());
        while let Ok(event) = events.try_recv() {
            assert_ne!(event.event_type, "asr.reset");
            assert_eq!(event.message_id, first.scope_id("preview-2"));
        }
    }

    #[tokio::test]
    async fn twelve_player_pcm_streams_reach_independent_asr_and_translation_requests() {
        use super::super::{PipelineRunContext, run};
        use crate::config::{ApiAuthMode, ApiProfile, AsrConfig};
        use crate::models::SpeakerIdentity;
        use axum::{Json, Router, body::Bytes, routing::post};
        use serde_json::{Value, json};
        use std::sync::{Arc, atomic::AtomicBool};
        use std::time::Duration;
        use tokio::sync::{mpsc, watch};
        let router = Router::new()
            .route(
                "/v1/audio/transcriptions",
                post(|body: Bytes| async move {
                    let at = body.windows(4).position(|v| v == b"RIFF").unwrap();
                    let length =
                        u32::from_le_bytes(body[at + 4..at + 8].try_into().unwrap()) as usize + 8;
                    let mut wav =
                        hound::WavReader::new(std::io::Cursor::new(&body[at..at + length]))
                            .unwrap();
                    assert_eq!(wav.spec().sample_rate, 16_000);
                    assert_eq!(wav.spec().channels, 1);
                    let samples: Vec<_> = wav.samples::<i16>().map(Result::unwrap).collect();
                    let positive = samples.iter().any(|s| *s > 1000);
                    let negative = samples.iter().any(|s| *s < -1000);
                    assert_ne!(positive, negative, "player PCM must never mix");
                    Json(json!({"text": if positive { "alpha" } else { "beta" }, "language": "en"}))
                }),
            )
            .route(
                "/v1/chat/completions",
                post(|Json(body): Json<Value>| async move {
                    let text = body["messages"].as_array().unwrap().last().unwrap()["content"]
                        .as_str()
                        .unwrap();
                    assert!(text.contains("alpha") ^ text.contains("beta"));
                    let translation = if text.contains("alpha") { "甲" } else { "乙" };
                    let delta = json!({"choices":[{"delta":{"content":translation}}]});
                    (
                        [("content-type", "text/event-stream")],
                        format!("data: {delta}\n\ndata: [DONE]\n\n"),
                    )
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let hub = crate::domain_events::DomainEventHub::new();
        let mut events = hub.subscribe();
        let base = super::super::tests::test_dependencies(hub);
        let recognizer = ApiProfile {
            id: "recognizer".into(),
            provider: crate::providers::QWEN_LOCAL_PROVIDER.into(),
            base_url: Some(url.clone()),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            enabled_capabilities: vec![crate::providers::CAPABILITY_SPEECH_TO_TEXT.into()],
            ..Default::default()
        };
        let translator = ApiProfile {
            id: "translator".into(),
            provider: crate::providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(url),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
            ..Default::default()
        };
        let asr = AsrConfig {
            backend: crate::providers::SERVICE_QWEN_LOCAL_TRANSCRIPTION.into(),
            active_profile_id: Some(recognizer.id.clone()),
            api_profiles: vec![recognizer, translator],
            ..Default::default()
        };
        {
            let mut config = base.config.write().unwrap();
            config.asr = asr.clone();
            config.translation.mode = "automatic".into();
            let mut target = TranslationTargetConfig::new("zh-Hans");
            target.use_default_model = false;
            target.profile_id = Some("translator".into());
            target.model = "test-translator".into();
            config.translation.speaker_targets = vec![target];
        }
        let (shutdown, _) = watch::channel(false);
        let (stop, _) = watch::channel(false);
        let mut tasks = Vec::new();
        let mut audio_senders = Vec::new();
        for index in 0..12 {
            let amplitude = if index % 2 == 0 { 0.1f32 } else { -0.2 };
            let dependencies = base.clone().with_player(SpeakerIdentity {
                id: format!("actor-{index}"),
                index: index as u64,
                display_name: None,
                user_id: None,
            });
            let session = crate::asr::spawn_cloud_recognition_session(asr.clone(), 0.2)
                .await
                .unwrap();
            let (sender, receiver) = mpsc::channel(64);
            for frame in 0..36 {
                sender
                    .send(vec![
                        if (4..24).contains(&frame) {
                            amplitude
                        } else {
                            0.0
                        };
                        512
                    ])
                    .await
                    .unwrap();
            }
            audio_senders.push(sender);
            let mut shutdown_rx = shutdown.subscribe();
            let stop_rx = stop.subscribe();
            tasks.push(tokio::spawn(async move {
                let mut capture =
                    crate::audio::AudioCapture::from_stream(receiver, Default::default());
                run(
                    &mut capture,
                    crate::pipeline::PipelineDetector::Energy(crate::vad::VoiceDetector::default()),
                    crate::pipeline::SegmentController::Local(crate::vad::SpeechSegmenter::new(
                        16_000, 0.2, 6.0,
                    )),
                    PipelineRunContext {
                        dependencies,
                        source: "speaker",
                        cloud: session,
                        sample_rate: 16_000,
                        trigger_threshold_dbfs: Some(-45.0),
                        publish_audio_level: false,
                        discard_on_stop: Arc::new(AtomicBool::new(false)),
                        smart_turn: None,
                    },
                    &mut shutdown_rx,
                    stop_rx,
                )
                .await
                .unwrap();
            }));
        }
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut translated = 0;
            while translated < 12 {
                let event = events.recv().await.unwrap();
                assert_ne!(event.event_type, "asr.failed");
                assert_ne!(event.event_type, "translation.failed");
                if event.event_type == "translation.completed" {
                    translated += 1;
                }
            }
            stop.send(true).unwrap();
            for task in tasks {
                task.await.unwrap();
            }
        })
        .await
        .unwrap();
        drop(audio_senders);
        let rows = base
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(20)
            .unwrap();
        assert_eq!(rows.len(), 12);
        for row in rows {
            let first = row.speaker.as_ref().unwrap().index % 2 == 0;
            assert_eq!(row.text, if first { "alpha" } else { "beta" });
            assert_eq!(row.translations[0].text, if first { "甲" } else { "乙" });
        }
        server.abort();
    }

    fn is_translation_event(event: &crate::subtitle_output::SubtitleLifecycleEvent) -> bool {
        matches!(
            event,
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationStarted { .. }
                | crate::subtitle_output::SubtitleLifecycleEvent::TranslationPartial { .. }
                | crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted { .. }
                | crate::subtitle_output::SubtitleLifecycleEvent::TranslationsReplaced { .. }
                | crate::subtitle_output::SubtitleLifecycleEvent::TranslationFailed { .. }
        )
    }

    fn try_recv_translation(
        events: &mut tokio::sync::broadcast::Receiver<
            std::sync::Arc<crate::subtitle_output::SubtitleLifecycleEvent>,
        >,
    ) -> Result<
        std::sync::Arc<crate::subtitle_output::SubtitleLifecycleEvent>,
        tokio::sync::broadcast::error::TryRecvError,
    > {
        loop {
            let event = events.try_recv()?;
            if is_translation_event(&event) {
                return Ok(event);
            }
        }
    }

    async fn recv_translation(
        events: &mut tokio::sync::broadcast::Receiver<
            std::sync::Arc<crate::subtitle_output::SubtitleLifecycleEvent>,
        >,
    ) -> Result<
        std::sync::Arc<crate::subtitle_output::SubtitleLifecycleEvent>,
        tokio::sync::broadcast::error::RecvError,
    > {
        loop {
            let event = events.recv().await?;
            if is_translation_event(&event) {
                return Ok(event);
            }
        }
    }

    #[tokio::test]
    async fn native_sentences_stream_and_complete_on_their_original_rows_without_llm_jobs() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut events = dependencies.output.subscribe();
        {
            let mut config = dependencies.config.write().unwrap();
            config.translation.mode = "automatic".into();
            config.translation.microphone_targets = vec![TranslationTargetConfig::new("zh-Hans")];
        }
        for (id, text) in [("first", "Hello."), ("second", "How are you?")] {
            let mut result = native_result();
            result.pending = true;
            result.transcript.utterance_id = id.into();
            result.transcript.text = text.into();
            result.transcript.translation.clear();
            dependencies
                .publish_native_translation("microphone", result)
                .await
                .unwrap();
            assert!(matches!(
                try_recv_translation(&mut events).unwrap().as_ref(),
                crate::subtitle_output::SubtitleLifecycleEvent::TranslationStarted { .. }
            ));
        }
        let before = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        let mut partial = native_result();
        partial.pending = true;
        partial.transcript.utterance_id = "first".into();
        partial.transcript.translation = "你".into();
        dependencies
            .publish_native_translation_update("microphone", partial.clone())
            .await
            .unwrap();
        assert!(
            matches!(try_recv_translation(&mut events).unwrap().as_ref(), crate::subtitle_output::SubtitleLifecycleEvent::TranslationPartial { text, .. } if text == "你")
        );
        partial.transcript.translation.clear();
        dependencies
            .publish_native_translation_update("microphone", partial)
            .await
            .unwrap();
        assert!(matches!(
            try_recv_translation(&mut events).unwrap().as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationStarted { .. }
        ));
        assert!(
            dependencies
                .store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(10)
                .unwrap()
                .iter()
                .all(|subtitle| subtitle.translations.is_empty())
        );
        for (id, text) in [("first", "你好。"), ("second", "最近怎么样？")] {
            let mut result = native_result();
            result.transcript.utterance_id = id.into();
            result.transcript.translation = text.into();
            dependencies
                .publish_native_translation_update("microphone", result.clone())
                .await
                .unwrap();
            assert!(
                matches!(try_recv_translation(&mut events).unwrap().as_ref(), crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted { translation, .. } if translation.text == text && translation.source_group.is_none())
            );
            dependencies
                .publish_native_translation_update("microphone", result)
                .await
                .unwrap();
            assert!(try_recv_translation(&mut events).is_err());
        }
        let after = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(
            after.iter().map(|subtitle| subtitle.id).collect::<Vec<_>>(),
            before
                .iter()
                .map(|subtitle| subtitle.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            after
                .iter()
                .find(|subtitle| subtitle.text == "Hello.")
                .unwrap()
                .translations[0]
                .text,
            "你好。"
        );
        assert_eq!(
            after
                .iter()
                .find(|subtitle| subtitle.text == "How are you?")
                .unwrap()
                .translations[0]
                .text,
            "最近怎么样？"
        );
        assert_eq!(dependencies.native_translation.pending_len(), 1);
        let mut continuation = native_result();
        continuation.transcript.utterance_id = "second".into();
        continuation.transcript.translation = "最近怎么样？ 还好吗？".into();
        dependencies
            .publish_native_translation_update("microphone", continuation)
            .await
            .unwrap();
        assert!(matches!(
            try_recv_translation(&mut events).unwrap().as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted { .. }
        ));
        let continued = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(continued.len(), 2);
        assert_eq!(
            continued
                .iter()
                .find(|subtitle| subtitle.text == "How are you?")
                .unwrap()
                .translations[0]
                .text,
            "最近怎么样？ 还好吗？"
        );
        dependencies.reset_recognition("microphone");
        assert_eq!(dependencies.native_translation.pending_len(), 0);
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(50),
                recv_translation(&mut events)
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn native_group_is_saved_and_completed_for_every_source_row() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut events = dependencies.output.subscribe();
        for (id, text) in [("first", "First."), ("second", "Second.")] {
            let mut result = native_result();
            result.pending = true;
            result.source_utterance_ids = vec![id.into()];
            result.transcript.utterance_id = id.into();
            result.transcript.text = text.into();
            result.transcript.translation.clear();
            dependencies
                .publish_native_translation("microphone", result)
                .await
                .unwrap();
            try_recv_translation(&mut events).unwrap();
        }

        let mut result = native_result();
        result.source_utterance_ids = vec!["first".into(), "second".into()];
        result.transcript.text = "First. Second.".into();
        result.transcript.translation = "第一句。 第二句。".into();
        dependencies
            .publish_native_translation_update("microphone", result)
            .await
            .unwrap();

        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        let expected_ids = ["First.", "Second."]
            .iter()
            .map(|text| {
                history
                    .iter()
                    .find(|row| row.text == *text)
                    .unwrap()
                    .id
                    .unwrap()
            })
            .collect::<Vec<_>>();
        for expected_id in &expected_ids {
            let event = try_recv_translation(&mut events).unwrap();
            let crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted {
                subtitle_id,
                translation,
                ..
            } = event.as_ref()
            else {
                panic!()
            };
            assert_eq!(*subtitle_id, *expected_id);
            assert_eq!(translation.text, "第一句。 第二句。");
            assert_eq!(
                translation.source_group.as_ref().unwrap().subtitle_ids,
                expected_ids
            );
        }
        assert_eq!(dependencies.native_translation.pending_len(), 0);
        assert!(history.iter().all(|row| {
            row.translations.len() == 1
                && row.translations[0]
                    .source_group
                    .as_ref()
                    .is_some_and(|group| group.subtitle_ids == expected_ids)
        }));
    }

    #[tokio::test]
    async fn native_group_uses_individual_translation_jobs_when_a_profile_is_available() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut events = dependencies.output.subscribe();
        {
            let mut config = dependencies.config.write().unwrap();
            let mut target = TranslationTargetConfig::new("zh-Hans");
            target.use_default_model = false;
            target.profile_id = Some("repair".into());
            config.translation.mode = "automatic".into();
            config.translation.microphone_targets = vec![target];
            config.asr.api_profiles.push(ApiProfile {
                id: "repair".into(),
                provider: crate::providers::OLLAMA_PROVIDER.into(),
                base_url: Some("http://127.0.0.1:9/v1".into()),
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
                auth_mode: ApiAuthMode::None,
                is_local: true,
                timeout_ms: 100,
                ..ApiProfile::default()
            });
        }
        for (id, text) in [("first", "First."), ("second", "Second.")] {
            let mut result = native_result();
            result.pending = true;
            result.source_utterance_ids = vec![id.into()];
            result.transcript.utterance_id = id.into();
            result.transcript.text = text.into();
            result.transcript.translation.clear();
            dependencies
                .publish_native_translation("microphone", result)
                .await
                .unwrap();
            try_recv_translation(&mut events).unwrap();
        }

        let mut result = native_result();
        result.source_utterance_ids = vec!["first".into(), "second".into()];
        result.transcript.text = "First. Second.".into();
        result.transcript.translation = "第一句和第二句。".into();
        dependencies
            .publish_native_translation_update("microphone", result)
            .await
            .unwrap();

        let mut started = 0;
        while started < 2 {
            let event = tokio::time::timeout(
                std::time::Duration::from_secs(1),
                recv_translation(&mut events),
            )
            .await
            .unwrap()
            .unwrap();
            if matches!(
                event.as_ref(),
                crate::subtitle_output::SubtitleLifecycleEvent::TranslationStarted { .. }
            ) {
                started += 1;
            }
        }
        assert_eq!(dependencies.native_translation.pending_len(), 0);
        assert!(
            dependencies
                .store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(10)
                .unwrap()
                .iter()
                .all(|subtitle| subtitle.translations.is_empty())
        );
    }

    #[tokio::test]
    async fn native_group_preserves_translation_when_a_text_profile_is_available() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut events = dependencies.output.subscribe();
        {
            let mut config = dependencies.config.write().unwrap();
            let mut target = TranslationTargetConfig::new("zh-Hans");
            target.profile_id = Some("repair".into());
            config.translation.mode = "automatic".into();
            config.translation.microphone_targets = vec![target];
            config.asr.api_profiles.push(ApiProfile {
                id: "repair".into(),
                provider: crate::providers::OLLAMA_PROVIDER.into(),
                base_url: Some("http://127.0.0.1:9/v1".into()),
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
                auth_mode: ApiAuthMode::None,
                is_local: true,
                timeout_ms: 100,
                ..ApiProfile::default()
            });
        }
        for (id, text) in [("first", "First."), ("second", "Second.")] {
            let mut result = native_result();
            result.provider = crate::providers::OPENAI_PROVIDER.into();
            result.pending = true;
            result.source_utterance_ids = vec![id.into()];
            result.transcript.utterance_id = id.into();
            result.transcript.text = text.into();
            result.transcript.translation.clear();
            dependencies
                .publish_native_translation("microphone", result)
                .await
                .unwrap();
            try_recv_translation(&mut events).unwrap();
        }

        let mut result = native_result();
        result.provider = crate::providers::OPENAI_PROVIDER.into();
        result.source_utterance_ids = vec!["first".into(), "second".into()];
        result.transcript.text = "First. Second.".into();
        result.transcript.translation = "第一句和第二句。".into();
        dependencies
            .publish_native_translation_update("microphone", result)
            .await
            .unwrap();

        for _ in 0..2 {
            assert!(matches!(
                try_recv_translation(&mut events).unwrap().as_ref(),
                crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted { .. }
            ));
        }
        assert!(try_recv_translation(&mut events).is_err());
        assert_eq!(dependencies.native_translation.pending_len(), 0);
        assert!(
            dependencies
                .store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(10)
                .unwrap()
                .iter()
                .all(|row| row.translations.len() == 1
                    && row.translations[0].text == "第一句和第二句。")
        );
    }

    #[tokio::test]
    async fn reset_fails_only_its_pending_sources_and_rejects_late_updates() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut events = dependencies.output.subscribe();
        for source in ["microphone", "speaker"] {
            let mut result = native_result();
            result.pending = true;
            result.transcript.translation.clear();
            result.transcript.utterance_id = source.into();
            dependencies
                .publish_native_translation(source, result)
                .await
                .unwrap();
            try_recv_translation(&mut events).unwrap();
        }
        dependencies.reset_recognition("microphone");
        assert!(matches!(
            try_recv_translation(&mut events).unwrap().as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationFailed { .. }
        ));
        assert_eq!(dependencies.native_translation.pending_len(), 1);
        dependencies
            .publish_native_translation_update(
                "microphone",
                crate::asr::LiveTranslationResult {
                    transcript: crate::models::LiveTranslation {
                        source_utterance_id: None,
                        completed_original: None,
                        conversation_preview: None,
                        speaker: None,
                        utterance_id: "microphone".into(),
                        ..native_result().transcript
                    },
                    ..native_result()
                },
            )
            .await
            .unwrap();
        assert!(try_recv_translation(&mut events).is_err());
        assert!(
            dependencies
                .store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(10)
                .unwrap()
                .iter()
                .all(|subtitle| subtitle.translations.is_empty())
        );
    }

    #[tokio::test]
    async fn native_translation_is_stored_and_extra_targets_are_not_preferred() {
        for (provider, model) in [
            ("gemini", "gemini-4-live-translate"),
            ("openai", "gpt-realtime-translate"),
        ] {
            let events = crate::domain_events::DomainEventHub::new();
            let dependencies = super::super::tests::test_dependencies(events);
            let mut presentation = dependencies.output.subscribe_presentation_events();
            let mut translation_events = dependencies.output.subscribe();
            {
                let mut config = dependencies.config.write().unwrap();
                config.translation.mode = "automatic".into();
                config.translation.speaker_targets = vec![
                    TranslationTargetConfig::new("zh-Hans"),
                    TranslationTargetConfig::new("ja"),
                ];
            }
            let mut result = native_result();
            result.transcript.text = "Hello. How are you?".into();
            result.transcript.translation = "你好，最近怎么样？很高兴见到你。".into();
            result.provider = provider.into();
            result.model = model.into();
            dependencies
                .publish_native_translation("speaker", result)
                .await
                .unwrap();
            let history = dependencies
                .store
                .database()
                .lock()
                .unwrap()
                .subtitle_history(10)
                .unwrap();
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].text, "Hello. How are you?");
            assert_eq!(history[0].translations.len(), 1);
            assert_eq!(
                history[0].translations[0].text,
                "你好，最近怎么样？很高兴见到你。"
            );
            assert_eq!(history[0].translations[0].provider, provider);
            assert_eq!(history[0].translations[0].model.as_deref(), Some(model));
            assert!(matches!(presentation.try_recv().unwrap(),
            crate::subtitle_output::PresentationEvent::Final { subtitle, .. }
                if subtitle.translations.len() == 1));
            assert!(matches!(
                recv_translation(&mut translation_events)
                    .await
                    .unwrap()
                    .as_ref(),
                crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted {
                    preferred: true,
                    ..
                }
            ));
            let event = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                recv_translation(&mut translation_events),
            )
            .await
            .unwrap()
            .unwrap();
            assert!(matches!(event.as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationStarted { target_language, preferred: false, .. }
                if target_language == "ja"));
        }
    }

    #[tokio::test]
    async fn failed_native_translation_storage_preserves_source_without_success_event() {
        let events = crate::domain_events::DomainEventHub::new();
        let dependencies = super::super::tests::test_dependencies(events);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("storage-failure.db");
        *dependencies.store.database().lock().unwrap() = crate::db::Database::open(&path).unwrap();
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TRIGGER fail_translation BEFORE INSERT ON subtitle_translations BEGIN SELECT RAISE(FAIL, 'test storage failure'); END;").unwrap();
        let mut translations = dependencies.output.subscribe();
        dependencies
            .publish_native_translation("speaker", native_result())
            .await
            .unwrap();
        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(history[0].text, "Hello.");
        assert!(history[0].translations.is_empty());
        assert!(
            matches!(try_recv_translation(&mut translations).unwrap().as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationFailed { code, .. }
                if code == "translation.storage_failed")
        );
        assert!(try_recv_translation(&mut translations).is_err());
    }

    #[tokio::test]
    async fn native_only_does_not_enqueue_llm_and_missing_translation_keeps_source() {
        let events = crate::domain_events::DomainEventHub::new();
        let dependencies = super::super::tests::test_dependencies(events);
        let mut translations = dependencies.output.subscribe();
        {
            let mut config = dependencies.config.write().unwrap();
            config.translation.mode = "automatic".into();
            config.translation.microphone_targets = vec![TranslationTargetConfig::new("zh-Hans")];
        }
        dependencies
            .publish_native_translation("microphone", native_result())
            .await
            .unwrap();
        assert!(matches!(
            try_recv_translation(&mut translations).unwrap().as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationCompleted { .. }
        ));
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(50),
                recv_translation(&mut translations)
            )
            .await
            .is_err()
        );
        let mut missing = native_result();
        missing.transcript.utterance_id = "native-2".into();
        missing.transcript.translation.clear();
        dependencies
            .publish_native_translation("microphone", missing)
            .await
            .unwrap();
        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].source, "microphone");
        assert_eq!(history[0].text, "Hello.");
        assert!(history[0].translations.is_empty());
        assert!(
            matches!(try_recv_translation(&mut translations).unwrap().as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationFailed { code, .. }
                if code == "translation.live_incomplete")
        );
    }

    #[tokio::test]
    async fn same_language_native_source_is_stored_and_published_without_translation_waiting() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut presentations = dependencies.output.subscribe_presentation_events();
        let mut translations = dependencies.output.subscribe();
        let mut result = native_result();
        result.transcript.language = Some("zh".into());
        result.transcript.target_language = "zh-Hant".into();
        result.transcript.text = "你好。".into();
        result.transcript.translation.clear();
        dependencies
            .publish_native_translation("microphone", result)
            .await
            .unwrap();
        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(history[0].text, "你好。");
        assert!(history[0].translations.is_empty());
        assert!(
            matches!(presentations.try_recv().unwrap(),crate::subtitle_output::PresentationEvent::Final{subtitle,..} if subtitle.text=="你好。")
        );
        assert!(try_recv_translation(&mut translations).is_err());
    }

    #[tokio::test]
    async fn native_speaker_metadata_is_saved_with_source_and_translation() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut result = native_result();
        let speaker = crate::models::SpeakerIdentity {
            id: "qwen-session-0".into(),
            index: 0,
            display_name: None,
            user_id: None,
        };
        result.transcript.speaker = Some(speaker.clone());
        dependencies
            .publish_native_translation("speaker", result)
            .await
            .unwrap();
        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(history[0].speaker.as_ref(), Some(&speaker));
        assert_eq!(history[0].translations[0].text, "你好。");
    }

    #[tokio::test]
    async fn microphone_native_translation_strips_synthetic_speaker_metadata() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new());
        let mut result = native_result();
        result.transcript.speaker = Some(crate::models::SpeakerIdentity {
            id: "qwen-session-3".into(),
            index: 3,
            display_name: None,
            user_id: None,
        });
        dependencies
            .publish_native_translation("microphone", result)
            .await
            .unwrap();
        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(history[0].source, "microphone");
        assert!(history[0].speaker.is_none());
    }

    #[tokio::test]
    async fn traditional_ui_converts_chinese_asr_and_unknown_language_skips_same_target() {
        let dependencies =
            super::super::tests::test_dependencies(crate::domain_events::DomainEventHub::new())
                .with_prefer_traditional_chinese(std::sync::Arc::new(
                    std::sync::atomic::AtomicBool::new(true),
                ));
        {
            let mut config = dependencies.config.write().unwrap();
            config.translation.mode = "automatic".into();
            config.translation.speaker_targets = vec![TranslationTargetConfig::new("zh-Hans")];
        }
        let mut translations = dependencies.output.subscribe();

        dependencies
            .publish_text(
                "今天我们测试中文过滤功能".into(),
                None,
                "speaker",
                "utt-zh-none".into(),
            )
            .await
            .unwrap();
        dependencies
            .publish_text(
                "漢字テスト".into(),
                Some("ja".into()),
                "speaker",
                "utt-ja".into(),
            )
            .await
            .unwrap();

        let history = dependencies
            .store
            .database()
            .lock()
            .unwrap()
            .subtitle_history(10)
            .unwrap();
        assert_eq!(history[1].text, "今天我們測試中文過濾功能");
        assert_eq!(history[1].language.as_deref(), Some("zh-Hant"));
        assert_eq!(history[0].text, "漢字テスト");
        assert_eq!(history[0].language.as_deref(), Some("ja"));

        let event = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            recv_translation(&mut translations),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(matches!(
            event.as_ref(),
            crate::subtitle_output::SubtitleLifecycleEvent::TranslationStarted { subtitle_id, .. }
                if *subtitle_id == history[0].id.unwrap()
        ));
    }
}
