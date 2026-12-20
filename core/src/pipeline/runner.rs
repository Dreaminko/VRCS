use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, watch};

use crate::asr::{CloudEvent, CloudRecognitionSession, SegmentationMode, share_audio};
use crate::audio::AudioCapture;
use crate::models::LiveTranscription;
use crate::smart_turn::{COMPLETION_THRESHOLD, SmartTurnRuntime};

use super::audio_signal::{MIN_AUDIO_LEVEL_DBFS, audio_level_dbfs, thresholded_speech};
use super::dependencies::PipelineDependencies;
use super::recognition_lifecycle::RecognitionLifecycle;
use super::reducer::{
    PartialPublication, PipelineEffect, PipelineEvent, PipelineState, reduce_pipeline_event,
};
use super::segmentation::{PipelineDetector, SegmentController};

const SMART_TURN_TIMEOUT: Duration = Duration::from_secs(1);

pub(super) struct PipelineRunContext {
    pub(super) dependencies: PipelineDependencies,
    pub(super) source: &'static str,
    pub(super) cloud: CloudRecognitionSession,
    pub(super) sample_rate: u32,
    pub(super) trigger_threshold_dbfs: Option<f32>,
    pub(super) publish_audio_level: bool,
    pub(super) discard_on_stop: Arc<AtomicBool>,
    pub(super) smart_turn: Option<SmartTurnRuntime>,
}

struct PipelineEffectRunner<'a> {
    dependencies: &'a PipelineDependencies,
    source: &'static str,
    cloud: Option<&'a mut CloudRecognitionSession>,
    segmenter: &'a mut SegmentController,
    smart_turn: Option<&'a SmartTurnRuntime>,
    smart_turn_tx: &'a mpsc::UnboundedSender<SmartTurnResult>,
}

struct SmartTurnResult {
    generation: u64,
    result: Result<f32, String>,
    elapsed: Duration,
}

fn smart_turn_should_complete(result: &Result<f32, String>) -> bool {
    matches!(result, Ok(probability) if *probability > COMPLETION_THRESHOLD)
}

impl PipelineEffectRunner<'_> {
    async fn execute(
        &mut self,
        state: &mut PipelineState,
        effects: Vec<PipelineEffect>,
    ) -> Result<(), String> {
        let mut effects = VecDeque::from(effects);
        while let Some(effect) = effects.pop_front() {
            let follow_up = self.execute_one(effect).await?;
            if let Some(event) = follow_up {
                effects.extend(reduce_pipeline_event(state, event));
            }
        }
        Ok(())
    }

    async fn execute_one(
        &mut self,
        effect: PipelineEffect,
    ) -> Result<Option<PipelineEvent>, String> {
        match effect {
            PipelineEffect::PublishNativeTranslation(result) => {
                self.dependencies
                    .publish_native_translation(self.source, result)
                    .await?;
            }
            PipelineEffect::PublishNativeTranslationUpdate(update) => {
                self.dependencies
                    .publish_native_translation_update(self.source, update)
                    .await?;
            }
            PipelineEffect::CancelLiveTranslation(id) => {
                self.dependencies
                    .cancel_recognition(&id, self.source, "completed")
            }
            PipelineEffect::PublishLiveTranslation(snapshot) => self
                .dependencies
                .publish_live_translation(self.source, snapshot),
            PipelineEffect::PublishPartial {
                utterance_id,
                text,
                language,
            } => self.dependencies.publish_live(LiveTranscription::Partial {
                utterance_id,
                source: self.source.into(),
                text,
                language,
            }),
            PipelineEffect::PublishFinal {
                utterance_id,
                text,
                language,
            } => {
                self.dependencies
                    .publish_text(text, language, self.source, utterance_id)
                    .await?;
            }
            PipelineEffect::CancelEcho(utterance_id) => {
                self.dependencies
                    .cancel_recognition(&utterance_id, self.source, "filtered");
            }
            PipelineEffect::PublishFailed {
                utterance_id,
                code,
                detail,
            } => {
                let terminal = code == crate::asr::alibaba_quota::ERROR_CODE;
                // The player supervisor reports a shared quota failure once.
                if terminal && self.dependencies.player_identity().is_some() {
                    return Err(detail);
                }
                let terminal_error = terminal.then(|| detail.clone());
                self.dependencies.publish_live(LiveTranscription::Failed {
                    utterance_id,
                    source: self.source.into(),
                    code,
                    detail,
                });
                if let Some(error) = terminal_error {
                    return Err(error);
                }
            }
            PipelineEffect::PublishAudioLevel {
                rms_dbfs,
                peak_dbfs,
                speech,
            } => self
                .dependencies
                .publish_live(LiveTranscription::AudioLevel {
                    source: self.source.into(),
                    rms_dbfs,
                    peak_dbfs,
                    speech,
                }),
            PipelineEffect::FlushPreRoll(chunks) => {
                for (chunk, speech) in chunks {
                    if let Some(session) = self.cloud.as_deref() {
                        let chunk = share_audio(chunk);
                        session
                            .send_with_activity(Arc::clone(&chunk), speech)
                            .await?;
                        self.segmenter.push(chunk.as_slice(), speech);
                    } else {
                        self.segmenter.push(&chunk, speech);
                    }
                }
            }
            PipelineEffect::ProcessAudio { chunk, speech } => {
                let was_active = self.segmenter.is_active();
                let segment = if let Some(session) = self.cloud.as_deref() {
                    let chunk = share_audio(chunk);
                    session
                        .send_with_activity(Arc::clone(&chunk), speech)
                        .await?;
                    self.segmenter.push(chunk.as_slice(), speech)
                } else {
                    self.segmenter.push(&chunk, speech)
                };
                if was_active && !self.segmenter.is_active() {
                    let segmentation_mode = self
                        .cloud
                        .as_deref()
                        .map_or(SegmentationMode::LocalCommit, |session| {
                            session.segmentation_mode()
                        });
                    return Ok(Some(PipelineEvent::SegmentEnded {
                        has_segment: segment.is_some(),
                        segmentation_mode,
                    }));
                }
                if let Some((generation, audio)) = self.segmenter.take_candidate() {
                    let runtime = self
                        .smart_turn
                        .expect("smart endpointing requires a Smart Turn runtime")
                        .clone();
                    let tx = self.smart_turn_tx.clone();
                    tokio::spawn(async move {
                        let started = Instant::now();
                        let result =
                            tokio::time::timeout(SMART_TURN_TIMEOUT, runtime.predict(audio))
                                .await
                                .map_err(|_| "Smart Turn inference timed out".to_string())
                                .and_then(|result| result);
                        let _ = tx.send(SmartTurnResult {
                            generation,
                            result,
                            elapsed: started.elapsed(),
                        });
                    });
                }
            }
            PipelineEffect::CommitCloud { has_segment } => {
                let commit = match self.cloud.as_deref() {
                    Some(session) => session.commit(has_segment).await,
                    None => Ok(None),
                };
                // A lost segment is recoverable; a closed session fails the next send.
                return Ok(Some(match commit {
                    Ok(utterance_id) => PipelineEvent::CloudCommitted(
                        utterance_id.map(|id| self.dependencies.scope_id(&id)),
                    ),
                    Err(detail) => PipelineEvent::Cloud {
                        event: CloudEvent::Failed {
                            utterance_id: None,
                            reset_session: false,
                            code: "asr.cloud_transcription_failed".into(),
                            detail,
                        },
                        partial_publication: PartialPublication::Immediate,
                    },
                }));
            }
        }
        Ok(None)
    }
}

enum PipelineInput {
    Audio(Vec<f32>),
    Cloud(CloudEvent),
    SmartTurn(SmartTurnResult),
}

pub(super) async fn run(
    capture: &mut AudioCapture,
    mut detector: PipelineDetector,
    mut segmenter: SegmentController,
    context: PipelineRunContext,
    shutdown: &mut watch::Receiver<bool>,
    mut stop: watch::Receiver<bool>,
) -> Result<(), String> {
    let PipelineRunContext {
        dependencies,
        source,
        mut cloud,
        sample_rate,
        trigger_threshold_dbfs,
        publish_audio_level,
        discard_on_stop,
        smart_turn,
    } = context;
    let mut state = PipelineState::new(sample_rate);
    let mut silero_needs_reset = false;
    let (smart_turn_tx, mut smart_turn_rx) = mpsc::unbounded_channel();
    let mut result = loop {
        if *shutdown.borrow() || *stop.borrow() || discard_on_stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        let input = tokio::select! {
            changed = shutdown.changed() => {
                let _ = changed;
                break Ok(());
            }
            changed = stop.changed() => {
                let _ = changed;
                break Ok(());
            }
            event = cloud.recv() => {
                match event {
                    Some(event) => PipelineInput::Cloud(dependencies.scope_event(event)),
                    None => break Err("Cloud recognition session is closed".into()),
                }
            }
            chunk = capture.read() => match chunk {
                Ok(chunk) => PipelineInput::Audio(chunk),
                Err(error) => break Err(error.to_string()),
            },
            result = smart_turn_rx.recv(), if smart_turn.is_some() => match result {
                Some(result) => PipelineInput::SmartTurn(result),
                None => continue,
            },
        };
        if discard_on_stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        let event = match input {
            PipelineInput::Cloud(event) => {
                if matches!(&event, CloudEvent::Partial { text, .. } if !text.is_empty())
                    && let SegmentController::ServerHangover {
                        silence_samples_seen,
                        active: true,
                        ..
                    } = &mut segmenter
                {
                    *silence_samples_seen = 0;
                }
                PipelineEvent::Cloud {
                    event,
                    partial_publication: PartialPublication::Throttled(Instant::now()),
                }
            }
            PipelineInput::Audio(chunk) => {
                let (rms_dbfs, peak_dbfs) = audio_level_dbfs(&chunk);
                let (chunk, vad_speech) = match &mut detector {
                    PipelineDetector::Silero(silero) => {
                        let skip_vad = peak_dbfs <= MIN_AUDIO_LEVEL_DBFS
                            || (!state.streaming
                                && trigger_threshold_dbfs
                                    .is_some_and(|threshold| rms_dbfs < threshold - 6.0));
                        if skip_vad {
                            if std::mem::take(&mut silero_needs_reset)
                                && let Ok(mut guard) = silero.lock()
                            {
                                guard.reset_state();
                            }
                            (chunk, false)
                        } else {
                            silero_needs_reset = true;
                            crate::vad::infer_silero(Arc::clone(silero), chunk).await?
                        }
                    }
                    PipelineDetector::Energy(energy) => {
                        let speech = energy.is_speech(&chunk);
                        (chunk, speech)
                    }
                    PipelineDetector::ThresholdGate(gate) => {
                        let speech = gate.is_speech(rms_dbfs, trigger_threshold_dbfs);
                        (chunk, speech)
                    }
                };
                PipelineEvent::AudioAnalyzed {
                    chunk,
                    rms_dbfs,
                    peak_dbfs,
                    vad_speech,
                    trigger_speech: thresholded_speech(
                        vad_speech,
                        rms_dbfs,
                        trigger_threshold_dbfs,
                    ),
                    publish_audio_level,
                    now: Instant::now(),
                }
            }
            PipelineInput::SmartTurn(result) => {
                let inference_ms = result.elapsed.as_millis();
                let complete = smart_turn_should_complete(&result.result);
                match result.result {
                    Ok(probability) if complete => {
                        tracing::debug!(
                            probability,
                            inference_ms,
                            decision = "complete",
                            "Smart Turn endpoint prediction"
                        );
                    }
                    Ok(probability) => {
                        tracing::debug!(
                            probability,
                            inference_ms,
                            decision = "incomplete_wait",
                            "Smart Turn endpoint prediction"
                        );
                    }
                    Err(error) => {
                        tracing::warn!(
                            %error,
                            inference_ms,
                            decision = "unknown_wait",
                            "Smart Turn failed; waiting for continuation or hard silence"
                        );
                    }
                }
                if !complete {
                    continue;
                }
                let Some(segment) = segmenter.complete_candidate(result.generation) else {
                    continue;
                };
                PipelineEvent::SegmentEnded {
                    has_segment: segment.is_some(),
                    segmentation_mode: cloud.segmentation_mode(),
                }
            }
        };
        let effects = reduce_pipeline_event(&mut state, event);
        let mut runner = PipelineEffectRunner {
            dependencies: &dependencies,
            source,
            cloud: Some(&mut cloud),
            segmenter: &mut segmenter,
            smart_turn: smart_turn.as_ref(),
            smart_turn_tx: &smart_turn_tx,
        };
        if let Err(error) = runner.execute(&mut state, effects).await {
            break Err(error);
        }
    };
    if discard_on_stop.load(Ordering::SeqCst) {
        cloud.stop().await;
    } else {
        for event in cloud.stop_and_drain().await {
            let effects = reduce_pipeline_event(
                &mut state,
                PipelineEvent::Cloud {
                    event: dependencies.scope_event(event),
                    partial_publication: PartialPublication::Immediate,
                },
            );
            let mut runner = PipelineEffectRunner {
                dependencies: &dependencies,
                source,
                cloud: None,
                segmenter: &mut segmenter,
                smart_turn: None,
                smart_turn_tx: &smart_turn_tx,
            };
            if let Err(error) = runner.execute(&mut state, effects).await {
                result = Err(error);
                break;
            }
        }
    }
    finish_recognition_session(&dependencies, source, &mut state.lifecycle);
    capture.shutdown().await;
    result
}

fn finish_recognition_session(
    dependencies: &PipelineDependencies,
    source: &str,
    lifecycle: &mut RecognitionLifecycle,
) {
    for utterance_id in lifecycle.terminate_all() {
        dependencies.cancel_recognition(&utterance_id, source, "stopped");
    }
    dependencies.reset_recognition(source);
    lifecycle.reset();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain_events::DomainEventHub;

    #[test]
    fn smart_turn_only_completes_on_a_positive_prediction() {
        assert!(smart_turn_should_complete(&Ok(0.75)));
        assert!(!smart_turn_should_complete(&Ok(COMPLETION_THRESHOLD)));
        assert!(!smart_turn_should_complete(&Err("timed out".into())));
    }

    #[tokio::test]
    async fn session_finish_cancels_active_utterances_then_resets_the_source() {
        let events = DomainEventHub::new();
        let mut receiver = events.subscribe();
        let dependencies = super::super::tests::test_dependencies(events);
        let mut lifecycle = RecognitionLifecycle::default();
        assert!(lifecycle.accept_partial("utterance-active"));

        finish_recognition_session(&dependencies, "speaker", &mut lifecycle);

        let cancelled = receiver.recv().await.unwrap();
        let reset = receiver.recv().await.unwrap();
        assert_eq!(cancelled.event_type, "asr.cancelled");
        assert_eq!(cancelled.message_id, "utterance-active");
        assert_eq!(reset.event_type, "asr.reset");
        assert_eq!(reset.source, "speaker");
    }
}
