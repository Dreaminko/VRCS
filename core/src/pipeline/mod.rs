//! Audio capture -> VAD -> ASR -> SQLite/WebSocket subtitle publishing pipeline.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex as AsyncMutex, mpsc, watch};
use tokio::task::JoinHandle;

use crate::asr::{
    CloudEvent, CloudRecognitionSession, SegmentationMode, share_audio,
    spawn_cloud_recognition_session_with_context, spawn_managed_qwen_session,
};
use crate::audio::{AudioCapture, AudioError, CaptureSource};
use crate::config::{AsrConfig, VadConfig};
use crate::models::{AudioDevice, LiveTranscription};
use crate::smart_turn::{COMPLETION_THRESHOLD, SmartTurnRuntime};
use crate::vad::{SpeechSegmenter, VadPreparer, VadRuntimeState, VoiceDetector};

mod dependencies;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod players;
mod recognition_lifecycle;

const AUDIO_LEVEL_PUBLISH_INTERVAL: Duration = Duration::from_millis(80);
const PARTIAL_PUBLISH_INTERVAL: Duration = Duration::from_millis(80);
const SMART_TURN_TIMEOUT: Duration = Duration::from_secs(1);
const ENERGY_GATE_HYSTERESIS_DB: f32 = 3.0;
const ENERGY_GATE_SILENCE_FLOOR_DBFS: f32 = -75.0;

pub(crate) use dependencies::PipelineDependencies;
use recognition_lifecycle::RecognitionLifecycle;

#[derive(Debug, Default)]
struct EnergyActivityGate {
    active: bool,
}

impl EnergyActivityGate {
    fn new() -> Self {
        Self { active: false }
    }

    fn is_speech(&mut self, rms_dbfs: f32, trigger_threshold_dbfs: Option<f32>) -> bool {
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

enum PipelineDetector {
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

enum SegmentController {
    Local(SpeechSegmenter),
    ServerHangover {
        hangover_samples: usize,
        silence_samples_seen: usize,
        active: bool,
    },
    Continuous,
}

impl SegmentController {
    fn is_active(&self) -> bool {
        match self {
            Self::Local(segmenter) => segmenter.is_active(),
            Self::ServerHangover { active, .. } => *active,
            Self::Continuous => false,
        }
    }

    fn push(&mut self, chunk: &[f32], speech: bool) -> Option<usize> {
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

    fn take_candidate(&mut self) -> Option<(u64, Vec<f32>)> {
        match self {
            Self::Local(segmenter) => segmenter.take_candidate(),
            Self::ServerHangover { .. } | Self::Continuous => None,
        }
    }

    fn complete_candidate(&mut self, generation: u64) -> Option<Option<usize>> {
        match self {
            Self::Local(segmenter) => segmenter.complete_candidate(generation),
            Self::ServerHangover { .. } | Self::Continuous => None,
        }
    }
}

fn server_hangover_samples(sample_rate: u32, silence_seconds: f64) -> usize {
    ((silence_seconds + 1.5).max(2.5) * f64::from(sample_rate)) as usize
}

async fn prepare_detector(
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

fn build_segment_controller(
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

trait StoppableSession {
    async fn stop_session(self);
}

impl StoppableSession for CloudRecognitionSession {
    async fn stop_session(self) {
        self.stop().await;
    }
}

struct PipelineStartupOutput<C> {
    smart_turn: Option<SmartTurnRuntime>,
    capture: AudioCapture,
    device: AudioDevice,
    cloud: C,
    detector: PipelineDetector,
    audio_ms: u128,
    cloud_ms: u128,
    vad_ms: u128,
}

async fn join_pipeline_startup<C, S, A, F, V>(
    smart_turn_future: S,
    audio_future: A,
    cloud_future: F,
    vad_future: V,
) -> Result<PipelineStartupOutput<C>, AudioError>
where
    C: StoppableSession,
    S: std::future::Future<Output = Option<SmartTurnRuntime>>,
    A: std::future::Future<Output = (Result<(AudioCapture, AudioDevice), AudioError>, u128)>,
    F: std::future::Future<Output = (Result<C, AudioError>, u128)>,
    V: std::future::Future<Output = Result<(PipelineDetector, u128), String>>,
{
    let (smart_turn, (audio_result, audio_ms), (cloud_result, cloud_ms), vad_result) =
        tokio::join!(smart_turn_future, audio_future, cloud_future, vad_future);
    let (mut capture, device) = match audio_result {
        Ok(audio) => audio,
        Err(error) => {
            if let Ok(cloud) = cloud_result {
                cloud.stop_session().await;
            }
            return Err(error);
        }
    };
    let cloud = match cloud_result {
        Ok(cloud) => cloud,
        Err(error) => {
            capture.shutdown().await;
            return Err(error);
        }
    };
    let (detector, vad_ms) = match vad_result {
        Ok(prepared) => prepared,
        Err(error) => {
            tokio::join!(capture.shutdown(), cloud.stop_session());
            return Err(AudioError::with_code("vad.init_failed", error));
        }
    };
    Ok(PipelineStartupOutput {
        smart_turn,
        capture,
        device,
        cloud,
        detector,
        audio_ms,
        cloud_ms,
        vad_ms,
    })
}

#[derive(Default)]
struct PipelineRuntimeState {
    task: Option<JoinHandle<()>>,
    stop: Option<watch::Sender<bool>>,
    device: Option<AudioDevice>,
}

pub struct TranscriptionPipeline {
    source: CaptureSource,
    source_name: &'static str,
    vad_model_path: PathBuf,
    vad_runtime: VadRuntimeState,
    vad_preparer: VadPreparer,
    smart_turn_runtime: SmartTurnRuntime,
    shutdown: watch::Receiver<bool>,
    lifecycle: AsyncMutex<()>,
    state: Mutex<PipelineRuntimeState>,
    last_error: Arc<Mutex<Option<String>>>,
    discard_on_stop: Arc<AtomicBool>,
}

impl TranscriptionPipeline {
    pub fn new(
        source: CaptureSource,
        source_name: &'static str,
        vad_model_path: PathBuf,
        vad_runtime: VadRuntimeState,
        vad_preparer: VadPreparer,
        smart_turn_runtime: SmartTurnRuntime,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            source,
            source_name,
            vad_model_path,
            vad_runtime,
            vad_preparer,
            smart_turn_runtime,
            shutdown,
            lifecycle: AsyncMutex::new(()),
            state: Mutex::new(PipelineRuntimeState::default()),
            last_error: Arc::new(Mutex::new(None)),
            discard_on_stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn running(&self) -> bool {
        let state = self.state.lock().expect("pipeline state lock");
        state.task.as_ref().is_some_and(|task| !task.is_finished())
    }

    pub fn device(&self) -> Option<AudioDevice> {
        let state = self.state.lock().expect("pipeline state lock");
        if state.task.as_ref().is_some_and(|task| !task.is_finished()) {
            state.device.clone()
        } else {
            None
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().expect("pipeline error lock").clone()
    }

    pub(crate) fn set_start_error(&self, error: String) {
        *self.last_error.lock().expect("pipeline error lock") = Some(error);
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &self,
        sample_rate: u32,
        device_id: Option<i64>,
        device_key: Option<&str>,
        process_name: Option<&str>,
        trigger_threshold_dbfs: Option<f32>,
        vad_config: &VadConfig,
        asr_config: AsrConfig,
        dependencies: PipelineDependencies,
    ) -> Result<AudioDevice, AudioError> {
        let source_kind = self.source;
        let process_name = process_name.map(str::to_owned);
        let device_key = device_key.map(str::to_owned);
        self.start_with_audio(
            sample_rate,
            trigger_threshold_dbfs,
            vad_config,
            asr_config,
            dependencies,
            move || {
                let mut capture = AudioCapture::new(sample_rate, source_kind);
                let device =
                    capture.start(device_id, device_key.as_deref(), process_name.as_deref())?;
                Ok((capture, device))
            },
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn start_with_audio(
        &self,
        sample_rate: u32,
        trigger_threshold_dbfs: Option<f32>,
        vad_config: &VadConfig,
        asr_config: AsrConfig,
        dependencies: PipelineDependencies,
        start_audio: impl FnOnce() -> Result<(AudioCapture, AudioDevice), AudioError> + Send + 'static,
    ) -> Result<AudioDevice, AudioError> {
        let _lifecycle = self.lifecycle.lock().await;
        if self.running() {
            return Err(AudioError::with_code(
                "capture.already_running",
                "Transcription is already running",
            ));
        }
        {
            let mut state = self.state.lock().expect("pipeline state lock");
            state.task.take();
            state.stop.take();
            state.device = None;
        }
        *self.last_error.lock().expect("pipeline error lock") = None;
        self.discard_on_stop.store(false, Ordering::SeqCst);

        let startup_started = Instant::now();
        let requires_local_vad = crate::providers::requires_local_vad(&asr_config.backend);
        let use_smart_turn = vad_config.endpointing == "smart_turn"
            && asr_config.backend != crate::providers::SERVICE_FUN_ASR_REALTIME
            && !crate::providers::is_live_translation(&asr_config.backend);
        let smart_turn_future = async {
            if use_smart_turn {
                match self.smart_turn_runtime.prepare().await {
                    Ok(()) => Some(self.smart_turn_runtime.clone()),
                    Err(error) => {
                        tracing::warn!(%error, "Smart Turn is unavailable; using silence endpointing");
                        None
                    }
                }
            } else {
                None
            }
        };
        let audio_future = async {
            let started = Instant::now();
            let result = tokio::task::spawn_blocking(start_audio)
                .await
                .map_err(|error| {
                    AudioError::with_code(
                        "audio.start_task_failed",
                        format!("Audio startup task exited unexpectedly: {error}"),
                    )
                })
                .and_then(|res| res);
            (result, started.elapsed().as_millis())
        };
        let cloud_future = async {
            let started = Instant::now();
            let session = if asr_config.backend == crate::config::QWEN_MANAGED_BACKEND {
                match dependencies.managed_qwen() {
                    Some((runtime, manager)) => {
                        spawn_managed_qwen_session(asr_config.clone(), runtime, manager).await
                    }
                    None => Err("Managed Qwen ASR runtime is unavailable".into()),
                }
            } else {
                spawn_cloud_recognition_session_with_context(
                    asr_config.clone(),
                    vad_config.silence_seconds,
                    dependencies.asr_context_source(None),
                )
                .await
            };
            let result = session.map_err(|error| {
                let code = if crate::asr::alibaba_quota::exhausted(&error) {
                    crate::asr::alibaba_quota::ERROR_CODE
                } else {
                    "asr.cloud_connect_failed"
                };
                AudioError::with_code(code, error)
            });
            (result, started.elapsed().as_millis())
        };
        let vad_future = prepare_detector(
            requires_local_vad,
            &self.vad_preparer,
            self.vad_model_path.clone(),
            self.vad_runtime.clone(),
        );
        let PipelineStartupOutput {
            smart_turn,
            mut capture,
            device,
            cloud,
            detector,
            audio_ms,
            cloud_ms,
            vad_ms,
        } = join_pipeline_startup(smart_turn_future, audio_future, cloud_future, vad_future)
            .await?;
        let segmenter = build_segment_controller(
            cloud.segmentation_mode(),
            sample_rate,
            vad_config,
            smart_turn.is_some(),
        );
        let source = self.source_name;

        let last_error = Arc::clone(&self.last_error);
        let discard_on_stop = Arc::clone(&self.discard_on_stop);
        let mut shutdown = self.shutdown.clone();
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            if let Err(error) = run(
                &mut capture,
                detector,
                segmenter,
                PipelineRunContext {
                    dependencies,
                    source,
                    cloud,
                    sample_rate,
                    trigger_threshold_dbfs,
                    publish_audio_level: trigger_threshold_dbfs.is_some(),
                    discard_on_stop,
                    smart_turn,
                },
                &mut shutdown,
                stop_rx,
            )
            .await
            {
                *last_error.lock().expect("pipeline error lock") = Some(error.clone());
                tracing::warn!(source, %error, "transcription pipeline stopped");
            }
        });
        {
            let mut state = self.state.lock().expect("pipeline state lock");
            state.stop = Some(stop_tx);
            state.task = Some(task);
            state.device = Some(device.clone());
        }
        tracing::info!(
            source = self.source_name,
            audio_ms,
            cloud_ms,
            vad_ms,
            total_ms = startup_started.elapsed().as_millis(),
            "transcription pipeline ready"
        );
        Ok(device)
    }

    pub async fn stop(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_inner().await;
    }

    async fn stop_inner(&self) {
        let (stop, task) = {
            let mut state = self.state.lock().expect("pipeline state lock");
            state.device = None;
            (state.stop.take(), state.task.take())
        };
        if let Some(stop) = stop {
            let _ = stop.send(true);
        }
        if let Some(task) = task
            && let Err(error) = task.await
            && error.is_panic()
        {
            tracing::warn!(source = self.source_name, %error, "Transcription pipeline task panicked");
        }
    }

    pub async fn stop_discarding_results(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.discard_on_stop.store(true, Ordering::SeqCst);
        self.stop_inner().await;
    }

    pub(crate) fn unload_smart_turn(&self) {
        self.smart_turn_runtime.unload();
    }
}

impl Drop for TranscriptionPipeline {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock()
            && let Some(stop) = state.stop.take()
        {
            let _ = stop.send(true);
        }
    }
}

struct PipelineRunContext {
    dependencies: PipelineDependencies,
    source: &'static str,
    cloud: CloudRecognitionSession,
    sample_rate: u32,
    trigger_threshold_dbfs: Option<f32>,
    publish_audio_level: bool,
    discard_on_stop: Arc<AtomicBool>,
    smart_turn: Option<SmartTurnRuntime>,
}

struct PipelineState {
    pre_roll: VecDeque<(Vec<f32>, bool)>,
    pre_roll_samples: usize,
    pre_roll_limit: usize,
    streaming: bool,
    trigger_chunks: usize,
    last_audio_level_published_at: Option<Instant>,
    last_partial_published_at: Option<Instant>,
    lifecycle: RecognitionLifecycle,
}

impl PipelineState {
    fn new(sample_rate: u32) -> Self {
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
enum PartialPublication {
    Throttled(Instant),
    Immediate,
}

enum PipelineEvent {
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

enum PipelineEffect {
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

fn reduce_pipeline_event(state: &mut PipelineState, event: PipelineEvent) -> Vec<PipelineEffect> {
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

struct AudioAnalysis {
    rms_dbfs: f32,
    peak_dbfs: f32,
    vad_speech: bool,
    trigger_speech: bool,
    publish_audio_level: bool,
    now: Instant,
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

async fn run(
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

enum PipelineInput {
    Audio(Vec<f32>),
    Cloud(CloudEvent),
    SmartTurn(SmartTurnResult),
}

const TRIGGER_CONFIRM_CHUNKS: usize = 2;

fn confirm_trigger(chunks: &mut usize, triggered: bool) -> bool {
    *chunks = if triggered { *chunks + 1 } else { 0 };
    *chunks >= TRIGGER_CONFIRM_CHUNKS
}

fn buffer_pre_roll(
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

const MIN_AUDIO_LEVEL_DBFS: f32 = -80.0;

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

fn thresholded_speech(
    vad_speech: bool,
    rms_dbfs: f32,
    trigger_threshold_dbfs: Option<f32>,
) -> bool {
    trigger_threshold_dbfs.map_or(vad_speech, |threshold| vad_speech && rms_dbfs >= threshold)
}

fn should_publish_audio_level(last_published_at: &mut Option<Instant>, now: Instant) -> bool {
    should_publish_at_interval(last_published_at, now, AUDIO_LEVEL_PUBLISH_INTERVAL)
}

fn should_publish_partial(last_published_at: &mut Option<Instant>, now: Instant) -> bool {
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
    use crate::db::Database;
    use crate::domain_events::DomainEventHub;
    use tokio::sync::broadcast;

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
    fn smart_turn_only_completes_on_a_positive_prediction() {
        assert!(smart_turn_should_complete(&Ok(0.75)));
        assert!(!smart_turn_should_complete(&Ok(COMPLETION_THRESHOLD)));
        assert!(!smart_turn_should_complete(&Err("timed out".into())));
    }

    #[test]
    fn audio_level_uses_dbfs_and_a_finite_silence_floor() {
        assert_eq!(audio_level_dbfs(&[0.0; 512]), (-80.0, -80.0));
        let (rms, peak) = audio_level_dbfs(&[0.01; 512]);
        assert!((rms + 40.0).abs() < 0.001);
        assert!((peak + 40.0).abs() < 0.001);
    }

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

    pub(super) fn test_dependencies(events: DomainEventHub) -> PipelineDependencies {
        // The old TempDir was dropped on return, removing the database beneath async jobs.
        let db = Arc::new(Mutex::new(
            Database::open(std::path::Path::new(":memory:")).unwrap(),
        ));
        let (subtitles, _) = broadcast::channel(4);
        let (live, _) = broadcast::channel(4);
        let (catalog, _) = broadcast::channel(4);
        let (translations, _) = broadcast::channel(4);
        let output = crate::subtitle_output::SubtitleLifecyclePublisher::with_domain_events(
            subtitles,
            translations,
            crate::osc::OscChatboxDispatcher::new(crate::config::OscConfig::default()),
            events,
        );
        let translation = crate::translation::TranslationDispatcher::new(
            Arc::new(crate::translation::TranslationService::new().unwrap()),
            Arc::clone(&db),
            catalog.clone(),
            output.clone(),
            crate::vrcx::VrcxIntegration::new(tokio::sync::watch::channel(false).1),
        );
        let mut config = crate::config::AppConfig::default();
        // These fixtures exercise identity and output scoping, not source admission.
        config.audio.output.player_audio.source_mode = "everyone".into();
        PipelineDependencies::new(
            db,
            live,
            catalog,
            translation,
            Arc::new(std::sync::RwLock::new(config)),
            Arc::new(std::sync::RwLock::new(
                crate::language_session::ActiveLanguageSession::Global,
            )),
            output,
        )
    }

    #[tokio::test]
    async fn session_finish_cancels_active_utterances_then_resets_the_source() {
        let events = DomainEventHub::new();
        let mut receiver = events.subscribe();
        let dependencies = test_dependencies(events);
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

    #[tokio::test]
    async fn empty_cloud_finals_publish_a_cancellation() {
        let events = DomainEventHub::new();
        let mut receiver = events.subscribe();
        let dependencies = test_dependencies(events);

        dependencies
            .publish_text("   ".into(), None, "speaker", "utterance-empty".into())
            .await
            .unwrap();

        let event = receiver.recv().await.unwrap();
        assert_eq!(event.event_type, "asr.cancelled");
        assert_eq!(event.message_id, "utterance-empty");
        assert_eq!(event.payload["reason"], "empty");
    }

    #[tokio::test]
    async fn transcription_is_persisted_and_broadcast() {
        let directory = tempfile::tempdir().unwrap();
        let db = Arc::new(Mutex::new(
            Database::open(&directory.path().join("test.db")).unwrap(),
        ));
        let (tx, mut rx) = broadcast::channel(4);
        let (live_tx, _) = broadcast::channel(4);
        let (catalog_tx, mut catalog_rx) = broadcast::channel(4);
        let (translation_tx, _) = broadcast::channel(4);
        let output = crate::subtitle_output::SubtitleLifecyclePublisher::new(
            tx,
            translation_tx,
            crate::osc::OscChatboxDispatcher::new(crate::config::OscConfig::default()),
        );
        let translation = crate::translation::TranslationDispatcher::new(
            Arc::new(crate::translation::TranslationService::new().unwrap()),
            Arc::clone(&db),
            catalog_tx.clone(),
            output.clone(),
            crate::vrcx::VrcxIntegration::new(tokio::sync::watch::channel(false).1),
        );
        let dependencies = PipelineDependencies::new(
            Arc::clone(&db),
            live_tx,
            catalog_tx,
            translation,
            Arc::new(std::sync::RwLock::new(crate::config::AppConfig::default())),
            Arc::new(std::sync::RwLock::new(
                crate::language_session::ActiveLanguageSession::Global,
            )),
            output,
        );

        dependencies
            .publish_text(
                "こんにちは".into(),
                Some("ja".into()),
                "microphone",
                "utterance-fixture".into(),
            )
            .await
            .unwrap();

        let published = rx.recv().await.unwrap();
        assert_eq!(published.text, "こんにちは");
        assert_eq!(published.source, "microphone");
        let updated = match catalog_rx.recv().await.unwrap().event {
            crate::conversation_catalog::CatalogBroadcastEvent::Updated(conversation) => {
                conversation
            }
            other => panic!("expected conversation_updated delta, got {other:?}"),
        };
        assert_eq!(updated.subtitle_count, 1);
        assert_eq!(updated.automatic_title.as_deref(), Some("こんにちは"));
        let history = db.lock().unwrap().subtitle_history(10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].language.as_deref(), Some("ja"));
    }

    #[tokio::test]
    async fn stop_waits_for_running_blocking_work() {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let pipeline = TranscriptionPipeline::new(
            CaptureSource::Speaker,
            "speaker",
            PathBuf::new(),
            VadRuntimeState::default(),
            VadPreparer::new(PathBuf::new(), false, Default::default()),
            SmartTurnRuntime::new(PathBuf::new()),
            shutdown_rx,
        );
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let (stop_seen_tx, stop_seen_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        {
            let mut state = pipeline.state.lock().unwrap();
            state.stop = Some(stop_tx);
            state.task = Some(tokio::spawn(async move {
                stop_rx.changed().await.unwrap();
                stop_seen_tx.send(()).unwrap();
                tokio::task::spawn_blocking(move || release_rx.recv().unwrap())
                    .await
                    .unwrap();
            }));
        }

        let stopping = tokio::spawn(async move { pipeline.stop().await });
        stop_seen_rx.await.unwrap();
        assert!(!stopping.is_finished());
        release_tx.send(()).unwrap();
        stopping.await.unwrap();
    }

    #[cfg(test)]
    impl TranscriptionPipeline {
        pub(crate) fn install_test_task(
            &self,
            device: AudioDevice,
            stop: watch::Sender<bool>,
            task: JoinHandle<()>,
        ) {
            let mut state = self.state.lock().expect("pipeline state lock");
            state.device = Some(device);
            state.stop = Some(stop);
            state.task = Some(task);
        }
    }

    #[tokio::test]
    async fn startup_failure_after_audio_init_shuts_down_capture_and_preserves_error_reporting() {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let pipeline = TranscriptionPipeline::new(
            CaptureSource::Speaker,
            "speaker",
            PathBuf::new(),
            VadRuntimeState::default(),
            VadPreparer::new(PathBuf::new(), false, Default::default()),
            SmartTurnRuntime::new(PathBuf::new()),
            shutdown_rx,
        );
        let dependencies = test_dependencies(DomainEventHub::new());

        let capture_stopped = Arc::new(AtomicBool::new(false));
        let capture_exited = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&capture_stopped);
        let exited_flag = Arc::clone(&capture_exited);

        let asr_config = AsrConfig {
            backend: crate::config::QWEN_MANAGED_BACKEND.into(),
            ..Default::default()
        };
        let error = pipeline
            .start_with_audio(
                16_000,
                None,
                &VadConfig::default(),
                asr_config,
                dependencies,
                move || {
                    let worker_stop = Arc::clone(&stop_flag);
                    let worker_exited = Arc::clone(&exited_flag);
                    let join = std::thread::spawn(move || {
                        while !worker_stop.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        worker_exited.store(true, Ordering::SeqCst);
                    });
                    Ok((
                        AudioCapture::for_test_shutdown(stop_flag, join),
                        AudioDevice {
                            id: 1,
                            device_key: Some("spk-test".into()),
                            name: "Test Speaker".into(),
                            is_default: true,
                            is_loopback: true,
                            sample_rate: 16_000,
                            channels: 1,
                        },
                    ))
                },
            )
            .await
            .unwrap_err();

        assert_eq!(error.code(), "asr.cloud_connect_failed");
        assert!(
            capture_stopped.load(Ordering::SeqCst),
            "AudioCapture::shutdown must signal capture stop on later startup failure"
        );
        assert!(
            capture_exited.load(Ordering::SeqCst),
            "AudioCapture::shutdown must join capture worker on later startup failure"
        );
        assert!(!pipeline.running());
        assert!(pipeline.device().is_none());

        pipeline.set_start_error(error.to_string());
        assert_eq!(
            pipeline.last_error().as_deref(),
            Some("Managed Qwen ASR runtime is unavailable")
        );
    }

    struct StubSession {
        stopped: Arc<AtomicBool>,
    }

    impl StoppableSession for StubSession {
        async fn stop_session(self) {
            self.stopped.store(true, Ordering::SeqCst);
        }
    }

    fn test_audio_capture_with_flags()
    -> (AudioCapture, AudioDevice, Arc<AtomicBool>, Arc<AtomicBool>) {
        let capture_stopped = Arc::new(AtomicBool::new(false));
        let capture_exited = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&capture_stopped);
        let worker_exited = Arc::clone(&capture_exited);
        let join = std::thread::spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            worker_exited.store(true, Ordering::SeqCst);
        });
        let capture = AudioCapture::for_test_shutdown(Arc::clone(&capture_stopped), join);
        let device = AudioDevice {
            id: 1,
            device_key: Some("spk-test".into()),
            name: "Test Speaker".into(),
            is_default: true,
            is_loopback: true,
            sample_rate: 16_000,
            channels: 1,
        };
        (capture, device, capture_stopped, capture_exited)
    }

    #[tokio::test]
    async fn join_pipeline_startup_overlaps_all_four_stages_concurrently() {
        let barrier = Arc::new(tokio::sync::Barrier::new(4));
        let delay = Duration::from_millis(80);
        let started = Instant::now();

        let b1 = Arc::clone(&barrier);
        let smart_turn_future = async move {
            b1.wait().await;
            tokio::time::sleep(delay).await;
            None
        };
        let b2 = Arc::clone(&barrier);
        let audio_future = async move {
            let stage = Instant::now();
            b2.wait().await;
            tokio::time::sleep(delay).await;
            let (capture, device, _, _) = test_audio_capture_with_flags();
            (Ok((capture, device)), stage.elapsed().as_millis())
        };
        let b3 = Arc::clone(&barrier);
        let cloud_stopped = Arc::new(AtomicBool::new(false));
        let cloud_stopped_handle = Arc::clone(&cloud_stopped);
        let cloud_future = async move {
            let stage = Instant::now();
            b3.wait().await;
            tokio::time::sleep(delay).await;
            (
                Ok(StubSession {
                    stopped: cloud_stopped_handle,
                }),
                stage.elapsed().as_millis(),
            )
        };
        let b4 = Arc::clone(&barrier);
        let vad_future = async move {
            let stage = Instant::now();
            b4.wait().await;
            tokio::time::sleep(delay).await;
            Ok((
                PipelineDetector::ThresholdGate(EnergyActivityGate::new()),
                stage.elapsed().as_millis(),
            ))
        };

        let mut output = tokio::time::timeout(
            Duration::from_secs(2),
            join_pipeline_startup(smart_turn_future, audio_future, cloud_future, vad_future),
        )
        .await
        .expect("all four startup stages must run concurrently without deadlocking")
        .expect("startup should succeed");

        let total_ms = started.elapsed().as_millis();
        let serial_sum_ms = delay.as_millis() * 4;
        assert!(
            total_ms < serial_sum_ms,
            "concurrent startup took {total_ms}ms, expected less than serial sum {serial_sum_ms}ms"
        );
        assert!(output.audio_ms >= delay.as_millis() / 2);
        assert!(output.cloud_ms >= delay.as_millis() / 2);
        assert!(output.vad_ms >= delay.as_millis() / 2);
        assert!(!cloud_stopped.load(Ordering::SeqCst));
        output.capture.shutdown().await;
    }

    #[tokio::test]
    async fn join_pipeline_startup_stops_cloud_session_when_audio_fails() {
        let cloud_stopped = Arc::new(AtomicBool::new(false));
        let cloud_stopped_handle = Arc::clone(&cloud_stopped);

        let error = match join_pipeline_startup(
            async { None },
            async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                (
                    Err(AudioError::with_code(
                        "audio.start_task_failed",
                        "Audio startup failed",
                    )),
                    20,
                )
            },
            async move {
                (
                    Ok(StubSession {
                        stopped: cloud_stopped_handle,
                    }),
                    5,
                )
            },
            async {
                Ok((
                    PipelineDetector::ThresholdGate(EnergyActivityGate::new()),
                    0,
                ))
            },
        )
        .await
        {
            Ok(_) => panic!("expected audio startup failure"),
            Err(error) => error,
        };

        assert_eq!(error.code(), "audio.start_task_failed");
        assert!(
            cloud_stopped.load(Ordering::SeqCst),
            "connected cloud session must be stopped when audio startup fails"
        );
    }

    #[tokio::test]
    async fn join_pipeline_startup_shuts_down_capture_and_stops_cloud_when_vad_fails() {
        let (capture, device, capture_stopped, capture_exited) = test_audio_capture_with_flags();
        let cloud_stopped = Arc::new(AtomicBool::new(false));
        let cloud_stopped_handle = Arc::clone(&cloud_stopped);

        let error = match join_pipeline_startup(
            async { None },
            async move { (Ok((capture, device)), 5) },
            async move {
                (
                    Ok(StubSession {
                        stopped: cloud_stopped_handle,
                    }),
                    5,
                )
            },
            async { Err("detector load panicked".to_string()) },
        )
        .await
        {
            Ok(_) => panic!("expected VAD initialization failure"),
            Err(error) => error,
        };

        assert_eq!(error.code(), "vad.init_failed");
        assert!(capture_stopped.load(Ordering::SeqCst));
        assert!(capture_exited.load(Ordering::SeqCst));
        assert!(cloud_stopped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn join_pipeline_startup_preserves_audio_error_priority_over_cloud_error() {
        let error = match join_pipeline_startup::<StubSession, _, _, _, _>(
            async { None },
            async {
                (
                    Err(AudioError::with_code(
                        "audio.simulated_error",
                        "Audio error",
                    )),
                    10,
                )
            },
            async {
                (
                    Err(AudioError::with_code(
                        "asr.cloud_connect_failed",
                        "Cloud error",
                    )),
                    5,
                )
            },
            async { Err("vad error".into()) },
        )
        .await
        {
            Ok(_) => panic!("expected audio error"),
            Err(error) => error,
        };

        assert_eq!(error.code(), "audio.simulated_error");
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
