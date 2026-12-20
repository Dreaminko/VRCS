use std::collections::VecDeque;
use std::time::Instant;

use crate::asr::{CloudEvent, SegmentationMode};

use super::audio_signal::{
    buffer_pre_roll, confirm_trigger, should_publish_audio_level, should_publish_partial,
};
use super::recognition_lifecycle::RecognitionLifecycle;

pub(super) struct PipelineState {
    pre_roll: VecDeque<(Vec<f32>, bool)>,
    pre_roll_samples: usize,
    pre_roll_limit: usize,
    pub(super) streaming: bool,
    trigger_chunks: usize,
    last_audio_level_published_at: Option<Instant>,
    last_partial_published_at: Option<Instant>,
    pub(super) lifecycle: RecognitionLifecycle,
}

impl PipelineState {
    pub(super) fn new(sample_rate: u32) -> Self {
        Self {
            pre_roll: VecDeque::new(),
            pre_roll_samples: 0,
            pre_roll_limit: (sample_rate as f64 * 0.2) as usize,
            streaming: false,
            trigger_chunks: 0,
            last_audio_level_published_at: None,
            last_partial_published_at: None,
            lifecycle: RecognitionLifecycle::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum PartialPublication {
    Throttled(Instant),
    Immediate,
}

pub(super) enum PipelineEvent {
    Cloud {
        event: CloudEvent,
        partial_publication: PartialPublication,
    },
    AudioAnalyzed {
        chunk: Vec<f32>,
        rms_dbfs: f32,
        peak_dbfs: f32,
        vad_speech: bool,
        trigger_speech: bool,
        publish_audio_level: bool,
        now: Instant,
    },
    SegmentEnded {
        has_segment: bool,
        segmentation_mode: SegmentationMode,
    },
    CloudCommitted(Option<String>),
}

pub(super) enum PipelineEffect {
    PublishNativeTranslation(crate::asr::LiveTranslationResult),
    PublishNativeTranslationUpdate(crate::asr::LiveTranslationResult),
    PublishLiveTranslation(crate::models::LiveTranslation),
    CancelLiveTranslation(String),
    PublishPartial {
        utterance_id: String,
        text: String,
        language: Option<String>,
    },
    PublishFinal {
        utterance_id: String,
        text: String,
        language: Option<String>,
    },
    CancelEcho(String),
    PublishFailed {
        utterance_id: Option<String>,
        code: String,
        detail: String,
    },
    PublishAudioLevel {
        rms_dbfs: f32,
        peak_dbfs: f32,
        speech: bool,
    },
    FlushPreRoll(Vec<(Vec<f32>, bool)>),
    ProcessAudio {
        chunk: Vec<f32>,
        speech: bool,
    },
    CommitCloud {
        has_segment: bool,
    },
}

struct AudioAnalysis {
    rms_dbfs: f32,
    peak_dbfs: f32,
    vad_speech: bool,
    trigger_speech: bool,
    publish_audio_level: bool,
    now: Instant,
}

pub(super) fn reduce_pipeline_event(
    state: &mut PipelineState,
    event: PipelineEvent,
) -> Vec<PipelineEffect> {
    match event {
        PipelineEvent::Cloud {
            event,
            partial_publication,
        } => reduce_cloud_event(state, event, partial_publication),
        PipelineEvent::AudioAnalyzed {
            chunk,
            rms_dbfs,
            peak_dbfs,
            vad_speech,
            trigger_speech,
            publish_audio_level,
            now,
        } => reduce_audio_event(
            state,
            chunk,
            AudioAnalysis {
                rms_dbfs,
                peak_dbfs,
                vad_speech,
                trigger_speech,
                publish_audio_level,
                now,
            },
        ),
        PipelineEvent::SegmentEnded {
            has_segment,
            segmentation_mode,
        } => {
            state.streaming = segmentation_mode == SegmentationMode::Continuous;
            match segmentation_mode {
                SegmentationMode::LocalCommit => {
                    vec![PipelineEffect::CommitCloud { has_segment }]
                }
                SegmentationMode::ServerVad | SegmentationMode::Continuous => Vec::new(),
            }
        }
        PipelineEvent::CloudCommitted(Some(utterance_id)) => {
            state.lifecycle.begin(&utterance_id);
            Vec::new()
        }
        PipelineEvent::CloudCommitted(None) => Vec::new(),
    }
}

fn reduce_cloud_event(
    state: &mut PipelineState,
    event: CloudEvent,
    partial_publication: PartialPublication,
) -> Vec<PipelineEffect> {
    match event {
        CloudEvent::LiveTranslation {
            service,
            snapshot,
            completed,
            translations,
            finished_preview_ids,
        } => {
            let mut effects = Vec::new();
            let immediate = crate::providers::is_live_translation(&service)
                && translations.iter().all(|result| result.pending);
            for result in completed {
                if state
                    .lifecycle
                    .accept_final(&result.transcript.utterance_id)
                {
                    effects.push(PipelineEffect::PublishNativeTranslation(result));
                }
            }
            effects.extend(
                translations
                    .into_iter()
                    .map(PipelineEffect::PublishNativeTranslationUpdate),
            );
            for utterance_id in finished_preview_ids {
                if state.lifecycle.accept_final(&utterance_id) {
                    effects.push(PipelineEffect::CancelLiveTranslation(utterance_id));
                }
            }
            if snapshot.text.is_empty() && snapshot.translation.is_empty() {
                if snapshot.source_utterance_id.is_some() {
                    // A native original can finish before either delta lane has
                    // text. Keep its preview lifecycle open for later deltas.
                    return effects;
                }
                if state.lifecycle.accept_final(&snapshot.utterance_id) {
                    effects.push(PipelineEffect::CancelLiveTranslation(snapshot.utterance_id));
                }
                return effects;
            }
            if !state.lifecycle.accept_partial(&snapshot.utterance_id) {
                return effects;
            }
            if immediate {
                // A delta must reach the display before any original-row database work.
                effects.insert(0, PipelineEffect::PublishLiveTranslation(*snapshot));
            } else {
                effects.push(PipelineEffect::PublishLiveTranslation(*snapshot));
            }
            effects
        }
        CloudEvent::Partial {
            utterance_id,
            text,
            language,
        } => {
            let publication_ready = match partial_publication {
                PartialPublication::Throttled(now) => {
                    should_publish_partial(&mut state.last_partial_published_at, now)
                }
                PartialPublication::Immediate => true,
            };
            if !publication_ready || !state.lifecycle.accept_partial(&utterance_id) {
                return Vec::new();
            }
            vec![PipelineEffect::PublishPartial {
                utterance_id,
                text,
                language,
            }]
        }
        CloudEvent::Final {
            utterance_id,
            text,
            language,
        } => state
            .lifecycle
            .accept_final(&utterance_id)
            .then_some(PipelineEffect::PublishFinal {
                utterance_id,
                text,
                language,
            })
            .into_iter()
            .collect(),
        CloudEvent::EchoFiltered { utterance_id } => state
            .lifecycle
            .accept_final(&utterance_id)
            .then_some(PipelineEffect::CancelEcho(utterance_id))
            .into_iter()
            .collect(),
        CloudEvent::Failed {
            utterance_id,
            reset_session,
            code,
            detail,
        } => {
            let utterance_id = if reset_session {
                state.lifecycle.reset();
                None
            } else {
                let utterance_id = state.lifecycle.failure_id(utterance_id.as_deref());
                if let Some(utterance_id) = &utterance_id {
                    state.lifecycle.terminate(utterance_id);
                }
                utterance_id
            };
            vec![PipelineEffect::PublishFailed {
                utterance_id,
                code,
                detail,
            }]
        }
    }
}

fn reduce_audio_event(
    state: &mut PipelineState,
    chunk: Vec<f32>,
    analysis: AudioAnalysis,
) -> Vec<PipelineEffect> {
    let mut effects = Vec::new();
    if analysis.publish_audio_level
        && should_publish_audio_level(&mut state.last_audio_level_published_at, analysis.now)
    {
        effects.push(PipelineEffect::PublishAudioLevel {
            rms_dbfs: analysis.rms_dbfs,
            peak_dbfs: analysis.peak_dbfs,
            speech: analysis.trigger_speech,
        });
    }
    if !state.streaming {
        if !confirm_trigger(&mut state.trigger_chunks, analysis.trigger_speech) {
            buffer_pre_roll(
                &mut state.pre_roll,
                &mut state.pre_roll_samples,
                state.pre_roll_limit,
                chunk,
                analysis.vad_speech,
            );
            return effects;
        }
        state.streaming = true;
        state.trigger_chunks = 0;
        state.pre_roll_samples = 0;
        let pre_roll = std::mem::take(&mut state.pre_roll);
        if !pre_roll.is_empty() {
            effects.push(PipelineEffect::FlushPreRoll(pre_roll.into()));
        }
    }
    effects.push(PipelineEffect::ProcessAudio {
        chunk,
        speech: analysis.vad_speech,
    });
    effects
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::pipeline::audio_signal::PARTIAL_PUBLISH_INTERVAL;

    #[test]
    fn continuous_audio_does_not_commit_at_local_sentence_boundaries() {
        let mut state = PipelineState::new(16_000);
        state.streaming = true;
        let effects = reduce_audio_event(
            &mut state,
            vec![0.0; 512],
            AudioAnalysis {
                rms_dbfs: -80.0,
                peak_dbfs: -80.0,
                trigger_speech: false,
                vad_speech: false,
                publish_audio_level: false,
                now: Instant::now(),
            },
        );
        assert!(matches!(
            effects.as_slice(),
            [PipelineEffect::ProcessAudio { speech: false, .. }]
        ));
        let effects = reduce_pipeline_event(
            &mut state,
            PipelineEvent::SegmentEnded {
                has_segment: true,
                segmentation_mode: SegmentationMode::Continuous,
            },
        );
        assert!(effects.is_empty());
        assert!(state.streaming);
    }

    #[test]
    fn audio_waits_for_speech_and_keeps_the_onset_in_pre_roll() {
        let mut state = PipelineState::new(16_000);
        let mut push = |samples: Vec<f32>, speech: bool| {
            reduce_audio_event(
                &mut state,
                samples,
                AudioAnalysis {
                    rms_dbfs: if speech { -20.0 } else { -80.0 },
                    peak_dbfs: -20.0,
                    vad_speech: speech,
                    trigger_speech: speech,
                    publish_audio_level: false,
                    now: Instant::now(),
                },
            )
        };
        for _ in 0..100 {
            assert!(push(vec![0.0; 512], false).is_empty());
        }
        assert!(push(vec![0.1; 512], true).is_empty());
        let effects = push(vec![0.2; 512], true);
        let [
            PipelineEffect::FlushPreRoll(buffered),
            PipelineEffect::ProcessAudio { chunk, speech },
        ] = effects.as_slice()
        else {
            panic!("speech onset must flush the pre-roll before uploading the trigger chunk")
        };
        assert_eq!(buffered.last().unwrap().0, vec![0.1; 512]);
        assert_eq!(chunk, &vec![0.2; 512]);
        assert!(*speech);
        assert!(state.streaming);
    }

    #[test]
    fn live_translation_deltas_publish_before_original_database_work() {
        for (service, provider) in [
            (
                crate::providers::SERVICE_OPENAI_REALTIME_TRANSLATE,
                "openai",
            ),
            (crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE, "gemini"),
            (crate::providers::SERVICE_QWEN_LIVE_TRANSLATE, "qwen_ai"),
        ] {
            let mut state = PipelineState::new(16_000);
            let snapshot = crate::models::LiveTranslation {
                source_utterance_id: None,
                completed_original: None,
                conversation_preview: None,
                speaker: None,
                utterance_id: "preview".into(),
                text: String::new(),
                language: None,
                translation: "立即显示".into(),
                target_language: "zh-Hans".into(),
            };
            let mut source = snapshot.clone();
            source.utterance_id = "source".into();
            source.text = "Original.".into();
            source.translation.clear();
            let result = crate::asr::LiveTranslationResult {
                pending: true,
                source_utterance_ids: vec!["source".into()],
                provider: provider.into(),
                transcript: source,
                model: "live-translate".into(),
            };
            let mut preview = result.clone();
            preview.transcript.translation = "立即显示".into();
            let event = PipelineEvent::Cloud {
                event: CloudEvent::LiveTranslation {
                    service: service.into(),
                    snapshot: Box::new(snapshot),
                    completed: vec![result],
                    translations: vec![preview],
                    finished_preview_ids: vec![],
                },
                partial_publication: PartialPublication::Throttled(Instant::now()),
            };
            let effects = reduce_pipeline_event(&mut state, event);
            assert!(
                matches!(effects.as_slice(),[PipelineEffect::PublishLiveTranslation(s), PipelineEffect::PublishNativeTranslation(_), PipelineEffect::PublishNativeTranslationUpdate(r)]
                    if s.translation == "立即显示" && s.text.is_empty() && r.pending)
            );
        }
    }

    #[test]
    fn original_completion_without_deltas_keeps_native_preview_open() {
        let mut state = PipelineState::new(16_000);
        let mut snapshot = crate::models::LiveTranslation {
            utterance_id: "preview".into(),
            source_utterance_id: Some("source".into()),
            completed_original: None,
            conversation_preview: None,
            speaker: None,
            text: String::new(),
            language: Some("en".into()),
            translation: String::new(),
            target_language: "zh-Hans".into(),
        };
        let mut original = snapshot.clone();
        original.utterance_id = "source".into();
        original.text = "final original".into();
        let event =
            |snapshot: crate::models::LiveTranslation, completed| CloudEvent::LiveTranslation {
                service: crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into(),
                snapshot: Box::new(snapshot),
                completed,
                translations: vec![],
                finished_preview_ids: vec![],
            };
        let effects = reduce_cloud_event(
            &mut state,
            event(
                snapshot.clone(),
                vec![crate::asr::LiveTranslationResult {
                    pending: true,
                    source_utterance_ids: vec!["source".into()],
                    transcript: original,
                    provider: "qwen_ai".into(),
                    model: "qwen3.8-livetranslate-flash-realtime".into(),
                }],
            ),
            PartialPublication::Immediate,
        );
        assert!(matches!(
            effects.as_slice(),
            [PipelineEffect::PublishNativeTranslation(_)]
        ));
        snapshot.translation = "late delta".into();
        let effects = reduce_cloud_event(
            &mut state,
            event(snapshot, vec![]),
            PartialPublication::Immediate,
        );
        assert!(
            matches!(effects.as_slice(), [PipelineEffect::PublishLiveTranslation(s)] if s.translation == "late delta")
        );
    }

    #[test]
    fn overlapping_translation_completions_retire_only_the_finished_preview() {
        let mut state = PipelineState::new(16_000);
        let snapshot = |index| crate::models::LiveTranslation {
            utterance_id: format!("qwen-preview-{index}"),
            source_utterance_id: Some(format!("qwen-source-{index}")),
            completed_original: None,
            conversation_preview: None,
            speaker: None,
            text: format!("Original {index}"),
            language: Some("en".into()),
            translation: String::new(),
            target_language: "zh-Hans".into(),
        };
        assert!(state.lifecycle.accept_partial(&snapshot(0).utterance_id));
        for index in 0..500 {
            let previous = snapshot(index);
            let next = snapshot(index + 1);
            let mut final_text = previous.clone();
            final_text.utterance_id = format!("qwen-source-{index}");
            final_text.translation = "最终译文".into();
            let effects = reduce_cloud_event(
                &mut state,
                CloudEvent::LiveTranslation {
                    service: crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into(),
                    snapshot: Box::new(next.clone()),
                    completed: vec![],
                    translations: vec![crate::asr::LiveTranslationResult {
                        pending: false,
                        source_utterance_ids: vec![final_text.utterance_id.clone()],
                        transcript: final_text,
                        provider: "qwen_ai".into(),
                        model: "qwen3.8-livetranslate-flash-realtime".into(),
                    }],
                    finished_preview_ids: vec![previous.utterance_id.clone()],
                },
                PartialPublication::Immediate,
            );
            assert!(matches!(effects.as_slice(), [
                PipelineEffect::PublishNativeTranslationUpdate(result),
                PipelineEffect::CancelLiveTranslation(id),
                PipelineEffect::PublishLiveTranslation(current),
            ] if !result.pending && id == &previous.utterance_id && *current == next));
            assert!(!state.lifecycle.accept_partial(&previous.utterance_id));
            assert_eq!(state.lifecycle.failure_id(None), Some(next.utterance_id));
        }
        let mut last = snapshot(500);
        last.source_utterance_id = None;
        last.text.clear();
        let effects = reduce_cloud_event(
            &mut state,
            CloudEvent::LiveTranslation {
                service: crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into(),
                snapshot: Box::new(last.clone()),
                completed: vec![],
                translations: vec![],
                finished_preview_ids: vec![last.utterance_id.clone()],
            },
            PartialPublication::Immediate,
        );
        assert!(
            matches!(effects.as_slice(), [PipelineEffect::CancelLiveTranslation(id)] if id == &last.utterance_id)
        );
        assert!(state.lifecycle.terminate_all().is_empty());
    }

    #[test]
    fn cloud_reducer_throttles_partials() {
        let start = Instant::now();
        let mut state = PipelineState::new(16_000);
        let partial = |utterance_id: &str, text: &str, now| PipelineEvent::Cloud {
            event: CloudEvent::Partial {
                utterance_id: utterance_id.into(),
                text: text.into(),
                language: Some("en".into()),
            },
            partial_publication: PartialPublication::Throttled(now),
        };

        let effects = reduce_pipeline_event(&mut state, partial("one", "hello", start));
        assert_eq!(effects.len(), 1);
        let effects = reduce_pipeline_event(
            &mut state,
            partial(
                "two",
                "too soon",
                start + PARTIAL_PUBLISH_INTERVAL - Duration::from_millis(1),
            ),
        );
        assert!(effects.is_empty());
        let effects = reduce_pipeline_event(
            &mut state,
            partial("two", "ready", start + PARTIAL_PUBLISH_INTERVAL),
        );
        assert_eq!(effects.len(), 1);
    }

    #[test]
    fn cloud_reducer_rejects_duplicate_finals_and_resets_failures() {
        let mut state = PipelineState::new(16_000);
        let final_event = || PipelineEvent::Cloud {
            event: CloudEvent::Final {
                utterance_id: "utterance-final".into(),
                text: "done".into(),
                language: None,
            },
            partial_publication: PartialPublication::Immediate,
        };

        assert_eq!(reduce_pipeline_event(&mut state, final_event()).len(), 1);
        assert!(reduce_pipeline_event(&mut state, final_event()).is_empty());
        assert!(state.lifecycle.accept_partial("utterance-active"));
        let effects = reduce_pipeline_event(
            &mut state,
            PipelineEvent::Cloud {
                event: CloudEvent::Failed {
                    utterance_id: Some("utterance-active".into()),
                    reset_session: true,
                    code: "asr.reset".into(),
                    detail: "reset".into(),
                },
                partial_publication: PartialPublication::Immediate,
            },
        );
        assert!(matches!(
            effects.as_slice(),
            [PipelineEffect::PublishFailed {
                utterance_id: None,
                ..
            }]
        ));
        assert_eq!(state.lifecycle.failure_id(None), None);
    }

    #[test]
    fn audio_reducer_flushes_pre_roll_after_confirmed_trigger() {
        let mut state = PipelineState::new(100);
        let audio = |chunk, trigger_speech| PipelineEvent::AudioAnalyzed {
            chunk,
            rms_dbfs: -20.0,
            peak_dbfs: -10.0,
            vad_speech: true,
            trigger_speech,
            publish_audio_level: false,
            now: Instant::now(),
        };

        assert!(reduce_pipeline_event(&mut state, audio(vec![1.0; 10], true)).is_empty());
        let effects = reduce_pipeline_event(&mut state, audio(vec![2.0; 10], true));
        assert!(state.streaming);
        assert_eq!(state.pre_roll_samples, 0);
        assert!(matches!(
            effects.as_slice(),
            [PipelineEffect::FlushPreRoll(chunks), PipelineEffect::ProcessAudio { .. }]
                if chunks.len() == 1 && chunks[0].0 == vec![1.0; 10]
        ));
    }
}
