use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use tokio::sync::mpsc;

use super::*;
use crate::models::LiveTranscription;
use crate::player_audio::{AudioEvent, SharedStatus};

impl TranscriptionPipeline {
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn start_players(
        &self,
        config: &crate::config::PlayerAudioConfig,
        events: mpsc::Receiver<AudioEvent>,
        status: SharedStatus,
        threshold: f32,
        vad: &VadConfig,
        asr: AsrConfig,
        dependencies: PipelineDependencies,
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
        *self.last_error.lock().expect("pipeline error") = None;
        let smart_turn = if vad.endpointing == "smart_turn"
            && asr.backend != crate::providers::SERVICE_FUN_ASR_REALTIME
            && !crate::providers::is_live_translation(&asr.backend)
        {
            Some(self.smart_turn_runtime.clone())
        } else {
            None
        };
        let (stop, stop_rx) = watch::channel(false);
        self.discard_on_stop.store(false, Ordering::SeqCst);
        let input = PlayerRun {
            vad: vad.clone(),
            asr,
            dependencies,
            threshold,
            vad_path: self.vad_model_path.clone(),
            vad_runtime: self.vad_runtime.clone(),
            vad_preparer: self.vad_preparer.clone(),
            shutdown: self.shutdown.clone(),
            stop: stop_rx,
            status,
            maximum: config.max_players,
            smart_turn,
            discard: Arc::clone(&self.discard_on_stop),
        };
        let last_error = Arc::clone(&self.last_error);
        let task = tokio::spawn(async move {
            if let Err(error) = run_players(events, input).await {
                *last_error.lock().expect("pipeline error") = Some(error);
            }
        });
        let device = AudioDevice {
            id: -2,
            device_key: None,
            name: "VRChat player audio (experimental)".into(),
            is_default: false,
            is_loopback: true,
            sample_rate: 16_000,
            channels: 1,
        };
        {
            let mut state = self.state.lock().expect("pipeline state lock");
            state.stop = Some(stop);
            state.task = Some(task);
            state.device = Some(device.clone());
        }
        Ok(device)
    }
}

struct PlayerRun {
    vad: VadConfig,
    asr: AsrConfig,
    dependencies: PipelineDependencies,
    threshold: f32,
    vad_path: PathBuf,
    vad_runtime: VadRuntimeState,
    vad_preparer: VadPreparer,
    shutdown: watch::Receiver<bool>,
    stop: watch::Receiver<bool>,
    status: SharedStatus,
    maximum: usize,
    smart_turn: Option<crate::smart_turn::SmartTurnRuntime>,
    discard: Arc<AtomicBool>,
}
struct PlayerTask {
    dependencies: PipelineDependencies,
    sender: mpsc::Sender<Vec<f32>>,
    stop: watch::Sender<bool>,
    task: JoinHandle<Result<(), String>>,
    next_position: u64,
    last_frame: Instant,
    discard: Arc<AtomicBool>,
    idle: bool,
    ready: Arc<AtomicBool>,
}

const WARM_PLAYER_SESSION: Duration = Duration::from_secs(90);

fn retire_player(
    id: String,
    task: PlayerTask,
    retired: &mut tokio::task::JoinSet<String>,
    retiring: &mut HashMap<String, usize>,
) {
    *retiring.entry(id.clone()).or_default() += 1;
    retired.spawn(async move {
        let _ = task.stop.send(true);
        match task.task.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(player = %id, %error, "Retired player pipeline failed")
            }
            Err(error) => {
                tracing::error!(player = %id, %error, "Retired player pipeline panicked")
            }
        }
        id
    });
}

async fn run_players(
    mut events: mpsc::Receiver<AudioEvent>,
    mut input: PlayerRun,
) -> Result<(), String> {
    let keep_warm = crate::asr::connection_rate_controlled(&input.asr);
    let mut tasks: HashMap<String, PlayerTask> = HashMap::new();
    let blocked_players = Arc::clone(
        &input
            .status
            .lock()
            .expect("player status")
            .proximity
            .blocked_players,
    );
    let mut retired = tokio::task::JoinSet::new();
    // All player tracks use the same recognition profile and model.
    let (quota_stop, mut quota_failure) = watch::channel(None::<String>);
    let mut retiring: HashMap<String, usize> = HashMap::new();
    let mut retry_after: HashMap<String, Instant> = HashMap::new();
    let mut sweep = tokio::time::interval(Duration::from_millis(250));
    let (speaker_tx, mut speaker_rx) = mpsc::channel::<crate::models::SpeakerIdentity>(256);
    let speaker_deps = input.dependencies.clone();
    let speaker_task = tokio::spawn(async move {
        while let Some(speaker) = speaker_rx.recv().await {
            speaker_deps.publish_speaker(speaker).await;
        }
    });
    loop {
        if *input.shutdown.borrow() || *input.stop.borrow() || quota_failure.borrow().is_some() {
            break;
        }
        let event = tokio::select! {
            _ = input.shutdown.changed() => break,
            _ = input.stop.changed() => break,
            _ = quota_failure.changed() => break,
            _ = sweep.tick(), if !tasks.is_empty() || !retry_after.is_empty() => {
                retry_after.retain(|_, until| *until > Instant::now());
                if !tasks.is_empty() {
                    let max_idle = if keep_warm {
                        WARM_PLAYER_SESSION
                    } else {
                        Duration::from_secs(16)
                    };
                    let expired: Vec<_> = {
                        let blocked = blocked_players.lock().expect("blocked players");
                        tasks
                            .iter()
                            .filter_map(|(id, t)| {
                                let is_blocked = blocked.contains(id.as_str());
                                let deselected = !t.dependencies.current_player_selected();
                                (deselected || is_blocked || t.last_frame.elapsed() > max_idle)
                                    .then(|| (id.clone(), deselected || is_blocked))
                            })
                            .collect()
                    };
                    for (id, invalidate) in expired {
                        let task = tasks.remove(&id).unwrap();
                        if invalidate {
                            task.dependencies.invalidate_player();
                            task.discard.store(true, Ordering::SeqCst);
                        }
                        retire_player(id, task, &mut retired, &mut retiring);
                    }
                }
                continue;
            }
            result = retired.join_next(), if !retired.is_empty() => {
                if let Some(Ok(id)) = result
                    && let Some(count) = retiring.get_mut(&id) {
                        *count -= 1;
                        if *count == 0 { retiring.remove(&id); }
                    }
                continue;
            }
            event = events.recv() => match event { Some(event) => event, None => break },
        };
        match event {
            AudioEvent::Speaker(speaker) => {
                if let Some(task) = tasks.get(&speaker.id) {
                    task.dependencies.update_player(&speaker);
                }
                let _ = speaker_tx.try_send(speaker);
            }
            AudioEvent::Closed(id) => {
                if let Some(task) = tasks.remove(&id) {
                    if !task.dependencies.current_player_selected() {
                        task.dependencies.invalidate_player();
                        task.discard.store(true, Ordering::SeqCst);
                    }
                    retire_player(id, task, &mut retired, &mut retiring);
                }
            }
            AudioEvent::Excluded(id) => {
                if let Some(task) = tasks.remove(&id) {
                    task.dependencies.invalidate_player();
                    task.discard.store(true, Ordering::SeqCst);
                    retire_player(id, task, &mut retired, &mut retiring);
                }
            }
            AudioEvent::Admitted(id) => {
                let task = tasks.remove(&id);
                blocked_players.lock().expect("blocked players").remove(&id);
                if let Some(task) = task {
                    task.dependencies.invalidate_player();
                    task.discard.store(true, Ordering::SeqCst);
                    retire_player(id, task, &mut retired, &mut retiring);
                }
            }
            AudioEvent::Idle(id) => {
                if keep_warm
                    && tasks
                        .get(&id)
                        .is_some_and(|task| task.ready.load(Ordering::SeqCst))
                {
                    if let Some(task) = tasks.get_mut(&id) {
                        task.idle = true;
                    }
                } else if let Some(task) = tasks.remove(&id) {
                    retire_player(id, task, &mut retired, &mut retiring);
                }
            }
            AudioEvent::Frame {
                speaker,
                samples,
                position,
            } => {
                let id = speaker.id.clone();
                // Discard frames already queued when the selection or source policy changed too.
                let proximity_blocked = blocked_players
                    .lock()
                    .expect("blocked players")
                    .contains(&id);
                if proximity_blocked {
                    if let Some(task) = tasks.remove(&id) {
                        task.dependencies.invalidate_player();
                        task.discard.store(true, Ordering::SeqCst);
                        retire_player(id, task, &mut retired, &mut retiring);
                    }
                    continue;
                }
                if !input.dependencies.player_selected(&speaker) {
                    continue;
                }
                if (speaker.display_name.is_some() || speaker.user_id.is_some())
                    && let Some(task) = tasks.get(&id)
                    && task.dependencies.update_player(&speaker)
                {
                    let _ = speaker_tx.try_send(speaker.clone());
                }
                if retry_after
                    .get(&id)
                    .is_some_and(|until| *until > Instant::now())
                {
                    continue;
                }
                if tasks.get(&id).is_some_and(|task| task.task.is_finished()) {
                    let task = tasks.remove(&id).unwrap();
                    let error = match task.task.await {
                        Ok(Err(error)) => error,
                        Ok(Ok(())) => "Player recognition session ended".into(),
                        Err(error) => format!("Player recognition task failed: {error}"),
                    };
                    input.status.lock().expect("player status").detail = Some(error);
                    retry_after.insert(id, Instant::now() + Duration::from_secs(5));
                    continue;
                }
                if !tasks.contains_key(&id) {
                    if retiring.get(&id).copied().unwrap_or(0) >= 2
                        || (input.maximum > 0 && retired.len() >= input.maximum * 2)
                    {
                        input.status.lock().expect("player status").dropped_frames += 1;
                        continue;
                    }
                    // Also bounds live recognition sessions if a close notification
                    // was lost to capture backpressure.
                    if input.maximum > 0 && tasks.len() >= input.maximum {
                        let oldest = tasks
                            .iter()
                            .min_by_key(|(_, t)| t.last_frame)
                            .unwrap()
                            .0
                            .clone();
                        let task = tasks.remove(&oldest).unwrap();
                        retire_player(oldest, task, &mut retired, &mut retiring);
                    }
                    let (sender, receiver) = mpsc::channel(64);
                    let (stop, stop_rx) = watch::channel(false);
                    if speaker.display_name.is_some() || speaker.user_id.is_some() {
                        // Also repair history if capture backpressure dropped
                        // a metadata notification while this player was idle.
                        let _ = speaker_tx.try_send(speaker.clone());
                    }
                    let dependencies = input.dependencies.clone().with_player(speaker);
                    let player_dependencies = dependencies.clone();
                    let mut asr = input.asr.clone();
                    asr.single_speaker = true;
                    let vad = input.vad.clone();
                    let vad_path = input.vad_path.clone();
                    let vad_runtime = input.vad_runtime.clone();
                    let vad_preparer = input.vad_preparer.clone();
                    let shutdown = input.shutdown.clone();
                    let threshold = input.threshold;
                    let smart_turn = input.smart_turn.clone();
                    let discard = Arc::new(AtomicBool::new(false));
                    let task_discard = Arc::clone(&discard);
                    let ready = Arc::new(AtomicBool::new(false));
                    let task_ready = Arc::clone(&ready);
                    let quota_stop = quota_stop.clone();
                    let priority = crate::work_priority::Context::for_player(&id);
                    let task = tokio::spawn(async move {
                        let result = priority
                            .scope(run_player(
                                receiver,
                                stop_rx,
                                shutdown,
                                dependencies.clone(),
                                asr,
                                vad,
                                vad_path,
                                vad_runtime,
                                vad_preparer,
                                threshold,
                                smart_turn,
                                discard,
                                task_ready,
                            ))
                            .await;
                        dependencies.reset_recognition("speaker");
                        if let Err(detail) = &result
                            && crate::asr::alibaba_quota::exhausted(detail)
                        {
                            quota_stop.send_replace(Some(detail.clone()));
                        }
                        result
                    });
                    tasks.insert(
                        id.clone(),
                        PlayerTask {
                            dependencies: player_dependencies,
                            sender,
                            stop,
                            task,
                            next_position: position,
                            last_frame: Instant::now(),
                            discard: task_discard,
                            idle: false,
                            ready,
                        },
                    );
                }
                let task = tasks.get_mut(&id).unwrap();
                if position == 0
                    && (task.idle || task.last_frame.elapsed() > Duration::from_secs(15))
                {
                    // Capture intentionally starts a fresh decoder after silence.
                    // Keep the cloud socket, VAD state and authoritative identity.
                    task.next_position = 0;
                }
                task.idle = false;
                // A bounded queue drops a slow player's stream, never other players' audio.
                if position != task.next_position || task.sender.try_send(samples).is_err() {
                    let task = tasks.remove(&id).unwrap();
                    input.status.lock().expect("player status").dropped_frames += 1;
                    retry_after.insert(id.clone(), Instant::now() + Duration::from_millis(500));
                    retire_player(id, task, &mut retired, &mut retiring);
                } else {
                    task.next_position += 512;
                    task.last_frame = Instant::now();
                }
            }
        }
    }
    for (id, task) in tasks {
        if input.discard.load(Ordering::SeqCst) {
            task.dependencies.invalidate_player();
            task.discard.store(true, Ordering::SeqCst);
        }
        retire_player(id, task, &mut retired, &mut retiring);
    }
    while retired.join_next().await.is_some() {}
    drop(speaker_tx);
    let _ = speaker_task.await;
    if let Some(detail) = quota_failure.borrow().clone() {
        input.dependencies.publish_live(LiveTranscription::Failed {
            utterance_id: None,
            source: "speaker".into(),
            code: crate::asr::alibaba_quota::ERROR_CODE.into(),
            detail: detail.clone(),
        });
        return Err(detail);
    }
    let status = input.status.lock().expect("player status");
    if status.phase == "failed" {
        Err(status
            .detail
            .clone()
            .unwrap_or_else(|| "Player audio stopped unexpectedly".into()))
    } else {
        Ok(())
    }
}

enum PlayerStartupOutcome<C> {
    Ready {
        session: C,
        smart_turn: Option<SmartTurnRuntime>,
        detector: PipelineDetector,
        priming: VecDeque<Vec<f32>>,
    },
    Stopped,
}

#[allow(clippy::too_many_arguments)]
async fn prime_player_startup<C, S, F, V>(
    receiver: &mut mpsc::Receiver<Vec<f32>>,
    stop: &mut watch::Receiver<bool>,
    shutdown: &mut watch::Receiver<bool>,
    controlled: bool,
    connect_timeout: Duration,
    smart_turn_future: S,
    session_future: F,
    vad_future: V,
) -> Result<PlayerStartupOutcome<C>, String>
where
    C: StoppableSession,
    S: std::future::Future<Output = Option<SmartTurnRuntime>>,
    F: std::future::Future<Output = Result<C, String>>,
    V: std::future::Future<Output = Result<(PipelineDetector, u128), String>>,
{
    let connect = async move {
        let (smart_turn, session_result, vad_result) =
            tokio::join!(smart_turn_future, session_future, vad_future);
        let session = session_result?;
        let (detector, _) = match vad_result {
            Ok(prepared) => prepared,
            Err(error) => {
                session.stop_session().await;
                return Err(error);
            }
        };
        Ok::<_, String>((session, smart_turn, detector))
    };
    let connect = async {
        if controlled {
            // Queue admission is not a network timeout. The actual handshake
            // has its own deadlines; stop/selection changes cancel this wait.
            connect.await
        } else {
            tokio::time::timeout(connect_timeout, connect)
                .await
                .map_err(|_| "Player recognition connection timed out")?
        }
    };
    tokio::pin!(connect);
    // Preserve up to three seconds of recent speech during quota admission.
    // A slow connection
    // cannot build up minutes of latency or repeatedly overflow and restart.
    let mut priming = VecDeque::new();
    let mut last_priming = Instant::now();
    let (session, smart_turn, detector) = loop {
        tokio::select! {
            result = &mut connect => break result?,
            _ = stop.changed() => return Ok(PlayerStartupOutcome::Stopped),
            _ = shutdown.changed() => return Ok(PlayerStartupOutcome::Stopped),
            frame = receiver.recv() => match frame {
                None => return Ok(PlayerStartupOutcome::Stopped),
                Some(frame) => {
                    last_priming = Instant::now();
                    priming.push_back(frame);
                    if priming.len() > if controlled { 94 } else { 32 } {
                        priming.pop_front();
                    }
                }
            },
        }
    };
    if controlled && last_priming.elapsed() >= Duration::from_secs(3) {
        priming.clear();
    }
    Ok(PlayerStartupOutcome::Ready {
        session,
        smart_turn,
        detector,
        priming,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_player(
    mut receiver: mpsc::Receiver<Vec<f32>>,
    mut stop: watch::Receiver<bool>,
    mut shutdown: watch::Receiver<bool>,
    dependencies: PipelineDependencies,
    asr: AsrConfig,
    vad: VadConfig,
    vad_path: PathBuf,
    vad_runtime: VadRuntimeState,
    vad_preparer: VadPreparer,
    threshold: f32,
    smart_turn: Option<crate::smart_turn::SmartTurnRuntime>,
    discard: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
) -> Result<(), String> {
    if *stop.borrow() || *shutdown.borrow() {
        return Ok(());
    }
    let managed_qwen = dependencies.managed_qwen();
    let asr_context_source =
        dependencies.asr_context_source(dependencies.player_identity().as_ref());
    let controlled = crate::asr::connection_rate_controlled(&asr);
    let connect_timeout = if asr.backend == crate::config::QWEN_MANAGED_BACKEND {
        Duration::from_secs(120)
    } else {
        Duration::from_secs(15)
    };
    let silence_seconds = vad.silence_seconds;
    let requires_local_vad = crate::providers::requires_local_vad(&asr.backend);
    // Defer model preparation until there is actual player audio. While it
    // connects, the priming loop below bounds retained speech to a short tail.
    let smart_turn_future = async {
        if let Some(runtime) = smart_turn {
            match runtime.prepare().await {
                Ok(()) => Some(runtime),
                Err(error) => {
                    tracing::warn!(%error, "Smart Turn preparation failed; using silence VAD");
                    None
                }
            }
        } else {
            None
        }
    };
    let session_future = async {
        if asr.backend == crate::config::QWEN_MANAGED_BACKEND {
            let (runtime, manager) =
                managed_qwen.ok_or_else(|| "Managed Qwen runtime is unavailable".to_string())?;
            spawn_managed_qwen_session(asr, runtime, manager).await
        } else {
            spawn_cloud_recognition_session_with_context(asr, silence_seconds, asr_context_source)
                .await
        }
    };
    let vad_future = prepare_detector(requires_local_vad, &vad_preparer, vad_path, vad_runtime);
    let PlayerStartupOutcome::Ready {
        session,
        smart_turn,
        detector,
        priming,
    } = prime_player_startup(
        &mut receiver,
        &mut stop,
        &mut shutdown,
        controlled,
        connect_timeout,
        smart_turn_future,
        session_future,
        vad_future,
    )
    .await?
    else {
        return Ok(());
    };
    ready.store(true, Ordering::SeqCst);
    let segmenter = build_segment_controller(
        session.segmentation_mode(),
        16_000,
        &vad,
        smart_turn.is_some(),
    );
    let mut capture = AudioCapture::from_stream(receiver, priming);
    run(
        &mut capture,
        detector,
        segmenter,
        PipelineRunContext {
            dependencies,
            source: "speaker",
            cloud: session,
            sample_rate: 16_000,
            trigger_threshold_dbfs: Some(threshold),
            publish_audio_level: false,
            discard_on_stop: discard,
            smart_turn,
        },
        &mut shutdown,
        stop,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubPlayerSession {
        stopped: Arc<AtomicBool>,
    }

    impl StoppableSession for StubPlayerSession {
        async fn stop_session(self) {
            self.stopped.store(true, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn prime_player_startup_overlaps_stages_while_draining_priming_frames() {
        let (frame_tx, mut frame_rx) = mpsc::channel::<Vec<f32>>(64);
        let (_stop_tx, mut stop_rx) = watch::channel(false);
        let (_shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let barrier = Arc::new(tokio::sync::Barrier::new(3));
        let delay = Duration::from_millis(80);
        let started = Instant::now();

        let feeder = tokio::spawn(async move {
            for index in 0..40u32 {
                if frame_tx.send(vec![index as f32; 4]).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        });

        let b1 = Arc::clone(&barrier);
        let smart_turn_future = async move {
            b1.wait().await;
            tokio::time::sleep(delay).await;
            None
        };
        let b2 = Arc::clone(&barrier);
        let session_stopped = Arc::new(AtomicBool::new(false));
        let session_stopped_handle = Arc::clone(&session_stopped);
        let session_future = async move {
            b2.wait().await;
            tokio::time::sleep(delay).await;
            Ok(StubPlayerSession {
                stopped: session_stopped_handle,
            })
        };
        let b3 = Arc::clone(&barrier);
        let vad_future = async move {
            b3.wait().await;
            tokio::time::sleep(delay).await;
            Ok((
                PipelineDetector::ThresholdGate(EnergyActivityGate::new()),
                delay.as_millis(),
            ))
        };

        let outcome = tokio::time::timeout(
            Duration::from_secs(2),
            prime_player_startup(
                &mut frame_rx,
                &mut stop_rx,
                &mut shutdown_rx,
                false,
                Duration::from_secs(5),
                smart_turn_future,
                session_future,
                vad_future,
            ),
        )
        .await
        .expect("player startup stages must run concurrently without deadlocking")
        .expect("player startup should succeed");

        let total_ms = started.elapsed().as_millis();
        let serial_sum_ms = delay.as_millis() * 3;
        assert!(
            total_ms < serial_sum_ms,
            "concurrent player startup took {total_ms}ms, expected less than serial sum {serial_sum_ms}ms"
        );
        let _ = feeder.await;
        match outcome {
            PlayerStartupOutcome::Ready { priming, .. } => {
                assert!(
                    !priming.is_empty(),
                    "priming loop must drain incoming frames during concurrent startup"
                );
                assert!(
                    priming.len() <= 32,
                    "priming ring must stay capped at 32 frames, got {}",
                    priming.len()
                );
            }
            PlayerStartupOutcome::Stopped => panic!("expected Ready outcome"),
        }
        assert!(!session_stopped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn prime_player_startup_stops_session_when_vad_fails() {
        let (_frame_tx, mut frame_rx) = mpsc::channel::<Vec<f32>>(8);
        let (_stop_tx, mut stop_rx) = watch::channel(false);
        let (_shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let session_stopped = Arc::new(AtomicBool::new(false));
        let session_stopped_handle = Arc::clone(&session_stopped);

        let error = match prime_player_startup(
            &mut frame_rx,
            &mut stop_rx,
            &mut shutdown_rx,
            false,
            Duration::from_secs(5),
            async { None },
            async move {
                Ok(StubPlayerSession {
                    stopped: session_stopped_handle,
                })
            },
            async { Err("VAD initialization failed".to_string()) },
        )
        .await
        {
            Ok(_) => panic!("expected VAD failure"),
            Err(error) => error,
        };

        assert_eq!(error, "VAD initialization failed");
        assert!(
            session_stopped.load(Ordering::SeqCst),
            "connected player ASR session must be stopped when VAD loading fails"
        );
    }

    #[tokio::test]
    async fn prime_player_startup_preserves_session_error_priority_over_vad_error() {
        let (_frame_tx, mut frame_rx) = mpsc::channel::<Vec<f32>>(8);
        let (_stop_tx, mut stop_rx) = watch::channel(false);
        let (_shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let error = match prime_player_startup::<StubPlayerSession, _, _, _>(
            &mut frame_rx,
            &mut stop_rx,
            &mut shutdown_rx,
            false,
            Duration::from_secs(5),
            async { None },
            async { Err("ASR connect failed".to_string()) },
            async { Err("VAD initialization failed".to_string()) },
        )
        .await
        {
            Ok(_) => panic!("expected ASR error"),
            Err(error) => error,
        };

        assert_eq!(error, "ASR connect failed");
    }
}
