use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::asr::LiveTranslationResult;
use crate::config::{ApiProfile, TranslationConfig, TranslationTargetConfig};
use crate::models::{Subtitle, SubtitleTranslation, TranslationSourceGroup, now_iso8601};
use crate::subtitle_output::{SubtitleLifecyclePublisher, TranslationFailure};
use crate::translation::same_translation_language;

use super::dependencies::{PipelineDependencies, RecognizedText};
use super::text_processing::automatic_translation_targets;

#[derive(Clone)]
struct PendingNative {
    subtitle_id: i64,
    source: String,
    target_language: String,
    completed: Option<SubtitleTranslation>,
}

#[derive(Clone, Default)]
pub(super) struct NativeTranslationCoordinator {
    pending_native: Arc<Mutex<HashMap<String, PendingNative>>>,
}

impl NativeTranslationCoordinator {
    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn reset(&mut self) {
        self.pending_native = Arc::default();
    }

    pub(super) fn register_pending(
        &self,
        message_id: String,
        subtitle_id: i64,
        source: &str,
        target_language: String,
    ) {
        self.pending_native
            .lock()
            .expect("native translation lock")
            .insert(
                message_id,
                PendingNative {
                    subtitle_id,
                    source: source.into(),
                    target_language,
                    completed: None,
                },
            );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_stored_native(
        &self,
        saved: &Subtitle,
        native: &SubtitleTranslation,
        native_pending: bool,
        native_error: Option<String>,
        message_id: &str,
        source: &str,
        output: &SubtitleLifecyclePublisher,
    ) {
        let subtitle_id = saved.id.unwrap();
        if let Some(detail) = native_error {
            output.translation_failed_with_message(TranslationFailure {
                subtitle_id,
                code: "translation.storage_failed".into(),
                detail,
                target_language: &native.target_language,
                preferred: true,
                message_id,
                source,
            });
        } else if native_pending {
            self.register_pending(
                message_id.to_owned(),
                subtitle_id,
                source,
                native.target_language.clone(),
            );
            output.translation_started_with_message(
                subtitle_id,
                &native.target_language,
                true,
                message_id,
                source,
            );
        } else if !native.text.is_empty() {
            output.translation_completed_with_message(
                subtitle_id,
                native.clone(),
                true,
                message_id,
                source,
            );
        } else if !saved.language.as_deref().is_some_and(|language| {
            same_translation_language(language, &native.target_language)
                || (native.provider == crate::providers::GEMINI_PROVIDER
                    && crate::providers::same_live_translation_language(
                        language,
                        &native.target_language,
                    ))
        }) {
            output.translation_failed_with_message(TranslationFailure {
                subtitle_id,
                code: "translation.live_incomplete".into(),
                detail: "Live translation ended before the translated sentence arrived".into(),
                target_language: &native.target_language,
                preferred: true,
                message_id,
                source,
            });
        }
    }

    pub(super) fn fail_pending_native(&self, source: &str, output: &SubtitleLifecyclePublisher) {
        let mut pending = self.pending_native.lock().expect("native translation lock");
        pending.retain(|id, item| {
            if item.source != source {
                return true;
            }
            if item.completed.is_some() {
                return false;
            }
            output.translation_failed_with_message(TranslationFailure {
                subtitle_id: item.subtitle_id,
                code: "translation.live_incomplete".into(),
                detail: "Live translation ended before the translated text arrived".into(),
                target_language: &item.target_language,
                preferred: true,
                message_id: id,
                source,
            });
            false
        });
    }

    pub(super) async fn publish_native_translation(
        &self,
        dependencies: &PipelineDependencies,
        source: &'static str,
        result: LiveTranslationResult,
    ) -> Result<(), String> {
        let transcript = result.transcript;
        let translation = SubtitleTranslation {
            source_group: None,
            text: transcript.translation.trim().to_owned(),
            source_language: transcript.language.clone(),
            target_language: transcript.target_language,
            provider: result.provider,
            model: Some(result.model),
            created_at: now_iso8601(),
        };
        dependencies
            .publish_text_with_translation(
                RecognizedText {
                    text: transcript.text,
                    language: transcript.language,
                    speaker: if source == "microphone" {
                        None
                    } else {
                        transcript.speaker
                    },
                },
                source,
                transcript.utterance_id,
                Some(translation),
                result.pending,
            )
            .await
    }

    pub(super) async fn publish_native_translation_update(
        &self,
        dependencies: &PipelineDependencies,
        source: &'static str,
        result: LiveTranslationResult,
    ) -> Result<(), String> {
        if !dependencies.current_player_selected() {
            return Ok(());
        }
        if result.source_utterance_ids.len() > 1 {
            return self
                .publish_native_translation_group(dependencies, source, result)
                .await;
        }
        let transcript = result.transcript;
        let message_id = &transcript.utterance_id;
        let item = self
            .pending_native
            .lock()
            .expect("native translation lock")
            .get(message_id)
            .filter(|item| item.source == source)
            .cloned();
        let Some(item) = item else {
            return Ok(());
        };
        if result.pending {
            if item.completed.is_none() {
                if transcript.translation.trim().is_empty() {
                    dependencies.output().translation_started_with_message(
                        item.subtitle_id,
                        &item.target_language,
                        true,
                        message_id,
                        source,
                    );
                } else {
                    dependencies.output().translation_partial_with_message(
                        item.subtitle_id,
                        transcript.translation,
                        item.target_language,
                        true,
                        message_id,
                        source,
                    );
                }
            }
            return Ok(());
        }
        let translation = SubtitleTranslation {
            text: transcript.translation.trim().to_owned(),
            source_language: transcript.language,
            target_language: item.target_language.clone(),
            provider: result.provider,
            model: Some(result.model),
            created_at: now_iso8601(),
            source_group: None,
        };
        if item
            .completed
            .as_ref()
            .is_some_and(|previous| previous.text == translation.text)
        {
            return Ok(());
        }
        let storage_error = if translation.text.is_empty() {
            None
        } else {
            dependencies
                .store()
                .save_translation(
                    item.subtitle_id,
                    translation.clone(),
                    dependencies.player_validity(),
                )
                .await
                .err()
        };
        if !dependencies.current_player_selected() {
            return Ok(());
        }
        if translation.text.is_empty() || storage_error.is_some() {
            self.pending_native
                .lock()
                .expect("native translation lock")
                .remove(message_id);
            dependencies
                .output()
                .translation_failed_with_message(TranslationFailure {
                    subtitle_id: item.subtitle_id,
                    code: if storage_error.is_some() {
                        "translation.storage_failed"
                    } else {
                        "translation.live_incomplete"
                    }
                    .into(),
                    detail: storage_error.unwrap_or_else(|| {
                        "Live translation ended before this sentence was translated".into()
                    }),
                    target_language: &item.target_language,
                    preferred: true,
                    message_id,
                    source,
                });
        } else {
            let mut pending = self.pending_native.lock().expect("native translation lock");
            // Retain only the last completed sentence for a trailing target continuation.
            pending.retain(|id, item| {
                item.source != source || item.completed.is_none() || id == message_id
            });
            if let Some(item) = pending.get_mut(message_id) {
                item.completed = Some(translation.clone());
            }
            drop(pending);
            dependencies.output().translation_completed_with_message(
                item.subtitle_id,
                translation,
                true,
                message_id,
                source,
            );
        }
        Ok(())
    }

    async fn publish_native_translation_group(
        &self,
        dependencies: &PipelineDependencies,
        source: &'static str,
        result: LiveTranslationResult,
    ) -> Result<(), String> {
        let items = {
            let pending = self.pending_native.lock().expect("native translation lock");
            result
                .source_utterance_ids
                .iter()
                .map(|id| {
                    pending
                        .get(id)
                        .filter(|item| item.source == source)
                        .cloned()
                })
                .collect::<Option<Vec<_>>>()
        };
        let Some(items) = items else {
            return Ok(());
        };
        // OpenAI native results come only from Realtime Translation; preserve its text.
        let repair = if result.provider == crate::providers::OPENAI_PROVIDER {
            None
        } else {
            let config = dependencies.config().read().expect("config lock");
            let language = dependencies
                .language_session()
                .read()
                .expect("language session lock")
                .resolve(&config);
            native_repair_target(
                &language.translation,
                &config.asr.api_profiles,
                source,
                &result.transcript.target_language,
            )
            .map(|target| {
                (
                    target,
                    language.translation.prompt,
                    config.asr.api_profiles.clone(),
                    config.vrcx.enabled && config.vrcx.include_in_llm_context,
                )
            })
        };
        if let Some((target, prompt, profiles, include_vrcx_context)) = repair {
            let subtitle_ids = items
                .iter()
                .map(|item| item.subtitle_id)
                .collect::<Vec<_>>();
            let subtitles = dependencies.store().load_subtitles(subtitle_ids).await?;
            if let Some(subtitles) = subtitles {
                self.pending_native
                    .lock()
                    .expect("native translation lock")
                    .retain(|id, _| !result.source_utterance_ids.contains(id));
                for ((message_id, item), subtitle) in result
                    .source_utterance_ids
                    .iter()
                    .zip(&items)
                    .zip(subtitles)
                {
                    let enqueue = dependencies.enqueue_translation(
                        subtitle,
                        vec![target.clone()],
                        prompt.clone(),
                        profiles.clone(),
                        message_id.clone(),
                        include_vrcx_context,
                        true,
                    );
                    if let Err(detail) = enqueue {
                        dependencies
                            .output()
                            .translation_failed_with_message(TranslationFailure {
                                subtitle_id: item.subtitle_id,
                                code: "translation.queue_full".into(),
                                detail,
                                target_language: &target.target_language,
                                preferred: true,
                                message_id,
                                source,
                            });
                    }
                }
                return Ok(());
            }
        }
        let subtitle_ids = items
            .iter()
            .map(|item| item.subtitle_id)
            .collect::<Vec<_>>();
        let translation = SubtitleTranslation {
            source_group: Some(TranslationSourceGroup {
                subtitle_ids: subtitle_ids.clone(),
                text: result.transcript.text,
            }),
            text: result.transcript.translation.trim().to_owned(),
            source_language: result.transcript.language,
            target_language: result.transcript.target_language,
            provider: result.provider,
            model: Some(result.model),
            created_at: now_iso8601(),
        };
        let storage_error = dependencies
            .store()
            .save_translation_group(
                subtitle_ids,
                translation.clone(),
                dependencies.player_validity(),
            )
            .await
            .err();
        if !dependencies.current_player_selected() {
            return Ok(());
        }
        self.pending_native
            .lock()
            .expect("native translation lock")
            .retain(|id, _| !result.source_utterance_ids.contains(id));
        for (id, item) in result.source_utterance_ids.iter().zip(items) {
            if let Some(detail) = &storage_error {
                dependencies
                    .output()
                    .translation_failed_with_message(TranslationFailure {
                        subtitle_id: item.subtitle_id,
                        code: "translation.storage_failed".into(),
                        detail: detail.clone(),
                        target_language: &item.target_language,
                        preferred: true,
                        message_id: id,
                        source,
                    });
            } else {
                dependencies.output().translation_completed_with_message(
                    item.subtitle_id,
                    translation.clone(),
                    true,
                    id,
                    source,
                );
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn pending_len(&self) -> usize {
        self.pending_native
            .lock()
            .expect("native translation lock")
            .len()
    }
}

fn native_repair_target(
    config: &TranslationConfig,
    profiles: &[ApiProfile],
    source: &str,
    target_language: &str,
) -> Option<TranslationTargetConfig> {
    automatic_translation_targets(config, source, None)?
        .into_iter()
        .find(|target| {
            target.target_language == target_language
                && target.profile_id.as_ref().is_some_and(|profile_id| {
                    profiles.iter().any(|profile| {
                        profile.id == *profile_id
                            && crate::providers::supports_translation_language(
                                profile,
                                target_language,
                            )
                    })
                })
        })
}

#[cfg(test)]
mod tests {
    use super::native_repair_target;
    use crate::config::{ApiAuthMode, ApiProfile, TranslationConfig, TranslationTargetConfig};

    #[test]
    fn native_repair_requires_the_configured_text_translation_profile() {
        let mut target = TranslationTargetConfig::new("zh-Hans");
        target.profile_id = Some("local".into());
        let config = TranslationConfig {
            mode: "automatic".into(),
            microphone_targets: vec![target.clone()],
            ..TranslationConfig::default()
        };
        let profile = ApiProfile {
            id: "local".into(),
            provider: crate::providers::OLLAMA_PROVIDER.into(),
            enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };

        assert_eq!(
            native_repair_target(&config, &[profile], "microphone", "zh-Hans"),
            Some(target)
        );
        assert!(native_repair_target(&config, &[], "microphone", "zh-Hans").is_none());
        assert!(native_repair_target(&config, &[], "microphone", "ja").is_none());
    }
}
