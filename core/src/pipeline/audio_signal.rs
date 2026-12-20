use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub(super) const AUDIO_LEVEL_PUBLISH_INTERVAL: Duration = Duration::from_millis(80);
pub(super) const PARTIAL_PUBLISH_INTERVAL: Duration = Duration::from_millis(80);
const TRIGGER_CONFIRM_CHUNKS: usize = 2;
pub(super) const MIN_AUDIO_LEVEL_DBFS: f32 = -80.0;

pub(super) fn confirm_trigger(chunks: &mut usize, triggered: bool) -> bool {
    *chunks = if triggered { *chunks + 1 } else { 0 };
    *chunks >= TRIGGER_CONFIRM_CHUNKS
}

pub(super) fn buffer_pre_roll(
    pre_roll: &mut VecDeque<(Vec<f32>, bool)>,
    samples: &mut usize,
    limit: usize,
    chunk: Vec<f32>,
    speech: bool,
) {
    *samples += chunk.len();
    pre_roll.push_back((chunk, speech));
    while *samples > limit {
        if let Some((removed, _)) = pre_roll.pop_front() {
            *samples = samples.saturating_sub(removed.len());
        }
    }
}

pub(crate) fn audio_level_dbfs(samples: &[f32]) -> (f32, f32) {
    if samples.is_empty() {
        return (MIN_AUDIO_LEVEL_DBFS, MIN_AUDIO_LEVEL_DBFS);
    }
    let mean_square =
        samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    let rms = mean_square.sqrt();
    let peak = samples.iter().copied().map(f32::abs).fold(0.0, f32::max);
    (amplitude_dbfs(rms), amplitude_dbfs(peak))
}

fn amplitude_dbfs(amplitude: f32) -> f32 {
    (20.0 * amplitude.max(0.0001).log10()).clamp(MIN_AUDIO_LEVEL_DBFS, 0.0)
}

pub(super) fn thresholded_speech(
    vad_speech: bool,
    rms_dbfs: f32,
    trigger_threshold_dbfs: Option<f32>,
) -> bool {
    trigger_threshold_dbfs.map_or(vad_speech, |threshold| vad_speech && rms_dbfs >= threshold)
}

pub(super) fn should_publish_audio_level(
    last_published_at: &mut Option<Instant>,
    now: Instant,
) -> bool {
    should_publish_at_interval(last_published_at, now, AUDIO_LEVEL_PUBLISH_INTERVAL)
}

pub(super) fn should_publish_partial(
    last_published_at: &mut Option<Instant>,
    now: Instant,
) -> bool {
    should_publish_at_interval(last_published_at, now, PARTIAL_PUBLISH_INTERVAL)
}

fn should_publish_at_interval(
    last_published_at: &mut Option<Instant>,
    now: Instant,
    interval: Duration,
) -> bool {
    if last_published_at.is_some_and(|last| now.duration_since(last) < interval) {
        return false;
    }
    *last_published_at = Some(now);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_level_uses_dbfs_and_a_finite_silence_floor() {
        assert_eq!(audio_level_dbfs(&[0.0; 512]), (-80.0, -80.0));
        let (rms, peak) = audio_level_dbfs(&[0.01; 512]);
        assert!((rms + 40.0).abs() < 0.001);
        assert!((peak + 40.0).abs() < 0.001);
    }

    #[test]
    fn microphone_trigger_requires_vad_and_the_configured_level() {
        assert!(!thresholded_speech(true, -46.0, Some(-45.0)));
        assert!(!thresholded_speech(false, -30.0, Some(-45.0)));
        assert!(thresholded_speech(true, -45.0, Some(-45.0)));
        assert!(thresholded_speech(true, -80.0, None));
    }

    #[test]
    fn audio_level_publication_is_rate_limited() {
        let start = Instant::now();
        let mut last_published_at = None;
        assert!(should_publish_audio_level(&mut last_published_at, start));
        assert!(!should_publish_audio_level(
            &mut last_published_at,
            start + AUDIO_LEVEL_PUBLISH_INTERVAL - Duration::from_millis(1),
        ));
        assert!(should_publish_audio_level(
            &mut last_published_at,
            start + AUDIO_LEVEL_PUBLISH_INTERVAL,
        ));
    }

    #[test]
    fn partial_publication_is_rate_limited() {
        let start = Instant::now();
        let mut last_published_at = None;
        assert!(should_publish_partial(&mut last_published_at, start));
        assert!(!should_publish_partial(
            &mut last_published_at,
            start + PARTIAL_PUBLISH_INTERVAL - Duration::from_millis(1),
        ));
        assert!(should_publish_partial(
            &mut last_published_at,
            start + PARTIAL_PUBLISH_INTERVAL,
        ));
    }

    #[test]
    fn microphone_start_requires_two_consecutive_trigger_chunks() {
        let mut chunks = 0;
        assert!(!confirm_trigger(&mut chunks, true));
        assert!(!confirm_trigger(&mut chunks, false));
        assert!(!confirm_trigger(&mut chunks, true));
        assert!(confirm_trigger(&mut chunks, true));
    }

    #[test]
    fn pre_roll_keeps_only_the_configured_tail() {
        let mut chunks = VecDeque::new();
        let mut samples = 0;
        buffer_pre_roll(&mut chunks, &mut samples, 10, vec![0.0; 6], false);
        buffer_pre_roll(&mut chunks, &mut samples, 10, vec![0.0; 6], true);
        assert_eq!(chunks.len(), 1);
        assert_eq!(samples, 6);
        assert!(chunks.front().unwrap().1);
    }
}
