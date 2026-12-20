//! Audio capture -> VAD -> ASR -> SQLite/WebSocket subtitle publishing pipeline.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::task::JoinHandle;

use crate::asr::{
    CloudRecognitionSession, spawn_cloud_recognition_session_with_context,
    spawn_managed_qwen_session,
};
use crate::audio::{AudioCapture, AudioError, CaptureSource};
use crate::config::{AsrConfig, VadConfig};
use crate::models::AudioDevice;
use crate::smart_turn::SmartTurnRuntime;
use crate::vad::{VadPreparer, VadRuntimeState};

mod audio_signal;
mod dependencies;
mod native_translation;
mod persistence;
mod player_scope;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod players;
mod recognition_lifecycle;
mod reducer;
mod runner;
mod segmentation;
mod text_processing;

pub(crate) use audio_signal::audio_level_dbfs;
pub(crate) use dependencies::PipelineDependencies;

use runner::{PipelineRunContext, run};
#[cfg(test)]
use segmentation::{EnergyActivityGate, SegmentController};
use segmentation::{PipelineDetector, build_segment_controller, prepare_detector};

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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::db::Database;
    use crate::domain_events::DomainEventHub;
    use tokio::sync::broadcast;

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
}
