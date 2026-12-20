use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::asr::SegmentationMode;
use crate::config::VadConfig;
use crate::vad::{SpeechSegmenter, VadPreparer, VadRuntimeState, VoiceDetector};

const ENERGY_GATE_HYSTERESIS_DB: f32 = 3.0;
const ENERGY_GATE_SILENCE_FLOOR_DBFS: f32 = -75.0;

#[derive(Debug, Default)]
pub(super) struct EnergyActivityGate {
    active: bool,
}

impl EnergyActivityGate {
    pub(super) fn new() -> Self {
        Self { active: false }
    }

    pub(super) fn is_speech(&mut self, rms_dbfs: f32, trigger_threshold_dbfs: Option<f32>) -> bool {
        let on = trigger_threshold_dbfs
            .unwrap_or(-45.0)
            .max(ENERGY_GATE_SILENCE_FLOOR_DBFS);
        let off = (on - ENERGY_GATE_HYSTERESIS_DB).max(ENERGY_GATE_SILENCE_FLOOR_DBFS);
        self.active = if self.active {
            rms_dbfs >= off
        } else {
            rms_dbfs >= on
        };
        self.active
    }
}

pub(super) enum PipelineDetector {
    Silero(Arc<Mutex<VoiceDetector>>),
    Energy(VoiceDetector),
    ThresholdGate(EnergyActivityGate),
}

impl PipelineDetector {
    fn from_voice_detector(detector: VoiceDetector) -> Self {
        if detector.is_silero() {
            Self::Silero(Arc::new(Mutex::new(detector)))
        } else {
            Self::Energy(detector)
        }
    }
}

pub(super) enum SegmentController {
    Local(SpeechSegmenter),
    ServerHangover {
        hangover_samples: usize,
        silence_samples_seen: usize,
        active: bool,
    },
    Continuous,
}

impl SegmentController {
    pub(super) fn is_active(&self) -> bool {
        match self {
            Self::Local(segmenter) => segmenter.is_active(),
            Self::ServerHangover { active, .. } => *active,
            Self::Continuous => false,
        }
    }

    pub(super) fn push(&mut self, chunk: &[f32], speech: bool) -> Option<usize> {
        match self {
            Self::Local(segmenter) => segmenter.push(chunk, speech),
            Self::ServerHangover {
                hangover_samples,
                silence_samples_seen,
                active,
            } => {
                if speech {
                    *active = true;
                    *silence_samples_seen = 0;
                } else if *active {
                    *silence_samples_seen = silence_samples_seen.saturating_add(chunk.len());
                    if *silence_samples_seen >= *hangover_samples {
                        *active = false;
                        *silence_samples_seen = 0;
                        return Some(1);
                    }
                }
                None
            }
            Self::Continuous => None,
        }
    }

    pub(super) fn take_candidate(&mut self) -> Option<(u64, Vec<f32>)> {
        match self {
            Self::Local(segmenter) => segmenter.take_candidate(),
            Self::ServerHangover { .. } | Self::Continuous => None,
        }
    }

    pub(super) fn complete_candidate(&mut self, generation: u64) -> Option<Option<usize>> {
        match self {
            Self::Local(segmenter) => segmenter.complete_candidate(generation),
            Self::ServerHangover { .. } | Self::Continuous => None,
        }
    }
}

fn server_hangover_samples(sample_rate: u32, silence_seconds: f64) -> usize {
    ((silence_seconds + 1.5).max(2.5) * f64::from(sample_rate)) as usize
}

pub(super) async fn prepare_detector(
    requires_local_vad: bool,
    vad_preparer: &VadPreparer,
    vad_model_path: PathBuf,
    vad_runtime: VadRuntimeState,
) -> Result<(PipelineDetector, u128), String> {
    if !requires_local_vad {
        return Ok((
            PipelineDetector::ThresholdGate(EnergyActivityGate::new()),
            0,
        ));
    }
    let started = Instant::now();
    if !vad_preparer.is_ready()
        && let Err(error) = vad_preparer.ensure_prepared().await
    {
        tracing::warn!(%error, "Silero VAD model unavailable; using energy fallback");
    }
    let detector = tokio::task::spawn_blocking(move || {
        VoiceDetector::load_with_runtime(&vad_model_path, vad_runtime)
    })
    .await
    .map_err(|error| format!("VAD initialization failed: {error}"))?;
    let vad_ms = started.elapsed().as_millis();
    Ok((PipelineDetector::from_voice_detector(detector), vad_ms))
}

pub(super) fn build_segment_controller(
    segmentation_mode: SegmentationMode,
    sample_rate: u32,
    vad_config: &VadConfig,
    smart_turn: bool,
) -> SegmentController {
    match segmentation_mode {
        SegmentationMode::LocalCommit => {
            let segmenter = if smart_turn {
                SpeechSegmenter::smart(
                    sample_rate,
                    vad_config.silence_seconds,
                    vad_config.max_speech_seconds,
                )
            } else {
                SpeechSegmenter::new(
                    sample_rate,
                    vad_config.silence_seconds,
                    vad_config.max_speech_seconds,
                )
            };
            SegmentController::Local(segmenter)
        }
        SegmentationMode::ServerVad => SegmentController::ServerHangover {
            hangover_samples: server_hangover_samples(sample_rate, vad_config.silence_seconds),
            silence_samples_seen: 0,
            active: false,
        },
        SegmentationMode::Continuous => SegmentController::Continuous,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_activity_gate_uses_hysteresis_and_silence_floor() {
        let mut gate = EnergyActivityGate::new();
        assert!(!gate.is_speech(-80.0, Some(-80.0)));
        assert!(!gate.is_speech(-46.0, Some(-45.0)));
        assert!(gate.is_speech(-45.0, Some(-45.0)));
        assert!(gate.is_speech(-47.5, Some(-45.0)));
        assert!(!gate.is_speech(-48.5, Some(-45.0)));
    }

    #[test]
    fn server_hangover_waits_for_tail_silence_without_max_speech_cut() {
        let mut controller = SegmentController::ServerHangover {
            hangover_samples: server_hangover_samples(100, 0.4),
            silence_samples_seen: 0,
            active: false,
        };
        for _ in 0..20 {
            assert!(controller.push(&[0.1; 100], true).is_none());
        }
        assert!(controller.is_active());
        assert!(controller.push(&[0.0; 240], false).is_none());
        assert_eq!(controller.push(&[0.0; 10], false), Some(1));
        assert!(!controller.is_active());
    }

    #[tokio::test]
    async fn prepare_detector_skips_local_vad_when_not_required() {
        let preparer = VadPreparer::new(PathBuf::new(), true, Default::default());
        let (detector, vad_ms) =
            prepare_detector(false, &preparer, PathBuf::new(), VadRuntimeState::default())
                .await
                .unwrap();
        assert_eq!(vad_ms, 0);
        assert!(matches!(detector, PipelineDetector::ThresholdGate(_)));
    }

    #[test]
    fn build_segment_controller_matches_segmentation_mode() {
        let vad = VadConfig::default();
        assert!(matches!(
            build_segment_controller(SegmentationMode::LocalCommit, 16_000, &vad, false),
            SegmentController::Local(_)
        ));
        assert!(matches!(
            build_segment_controller(SegmentationMode::LocalCommit, 16_000, &vad, true),
            SegmentController::Local(_)
        ));
        assert!(matches!(
            build_segment_controller(SegmentationMode::ServerVad, 16_000, &vad, false),
            SegmentController::ServerHangover { .. }
        ));
        assert!(matches!(
            build_segment_controller(SegmentationMode::Continuous, 16_000, &vad, false),
            SegmentController::Continuous
        ));
    }
}
