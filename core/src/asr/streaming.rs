use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
#[cfg(test)]
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
#[cfg(test)]
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
#[cfg(test)]
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::config::{ApiProfile, AsrConfig};
use crate::providers::{self, RecognitionTransport};

#[cfg(test)]
use crate::providers::{
    ALIBABA_PROVIDER, ALIBABA_TOKEN_PLAN_PROVIDER, CAPABILITY_SPEECH_TO_TEXT, OPENAI_PROVIDER,
    SERVICE_FUN_ASR_REALTIME, SERVICE_OPENAI_REALTIME, SERVICE_QWEN_REALTIME,
    SERVICE_TOKEN_PLAN_REALTIME,
};

use super::{SharedAudio, alibaba_quota, read_credential};

mod alignment;
mod idle;
mod provider;
#[cfg(test)]
mod quota_tests;
mod rate_limit;
mod reconnect;

pub(crate) use rate_limit::controlled as connection_rate_controlled;

pub use provider::SegmentationMode;
use provider::{InitializationEvent, NormalizationState, Provider};

#[cfg(test)]
use tokio_tungstenite::tungstenite::http::Request;

type Socket = crate::proxy::ProxyWebSocket;

#[derive(Debug, Clone, PartialEq)]
pub struct LiveTranslationResult {
    /// Whether the native translation is still streaming.
    pub pending: bool,
    /// Source sentence IDs covered by this translation.
    pub source_utterance_ids: Vec<String>,
    pub provider: String,
    pub transcript: crate::models::LiveTranslation,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloudEvent {
    LiveTranslation {
        service: String,
        snapshot: Box<crate::models::LiveTranslation>,
        completed: Vec<LiveTranslationResult>,
        translations: Vec<LiveTranslationResult>,
        /// Display previews that ended independently of the current snapshot.
        finished_preview_ids: Vec<String>,
    },
    Partial {
        utterance_id: String,
        text: String,
        language: Option<String>,
    },
    Final {
        utterance_id: String,
        text: String,
        language: Option<String>,
    },
    EchoFiltered {
        utterance_id: String,
    },
    Failed {
        utterance_id: Option<String>,
        reset_session: bool,
        code: String,
        detail: String,
    },
}

enum StreamingInput {
    Audio(SharedAudio),
    AudioActivity(SharedAudio, bool),
    Commit(oneshot::Sender<Result<(), String>>),
    FinishQuestion(oneshot::Sender<Result<(), String>>),
}

pub struct StreamingSession {
    audio: mpsc::Sender<StreamingInput>,
    events: mpsc::Receiver<CloudEvent>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
    segmentation_mode: SegmentationMode,
}

impl StreamingSession {
    pub async fn send(&self, samples: SharedAudio) -> Result<(), String> {
        self.audio
            .send(StreamingInput::Audio(samples))
            .await
            .map_err(|_| "Cloud recognition session is closed".to_string())
    }

    pub async fn send_with_activity(
        &self,
        samples: SharedAudio,
        speech: bool,
    ) -> Result<(), String> {
        if self.segmentation_mode != SegmentationMode::Continuous {
            return self.send(samples).await;
        }
        self.audio
            .send(StreamingInput::AudioActivity(samples, speech))
            .await
            .map_err(|_| "Cloud recognition session is closed".to_string())
    }

    pub async fn commit(&self) -> Result<(), String> {
        let (result_tx, result_rx) = oneshot::channel();
        self.audio
            .send(StreamingInput::Commit(result_tx))
            .await
            .map_err(|_| "Cloud recognition session is closed".to_string())?;
        result_rx
            .await
            .map_err(|_| "Cloud recognition session is closed".to_string())?
    }

    pub fn segmentation_mode(&self) -> SegmentationMode {
        self.segmentation_mode
    }

    pub async fn recv(&mut self) -> Option<CloudEvent> {
        self.events.recv().await
    }

    pub(crate) fn cancel(&self) {
        let _ = self.stop.send(true);
        self.task.abort();
    }

    #[cfg(test)]
    pub(crate) async fn transcribe_question_audio(
        &mut self,
        samples: SharedAudio,
    ) -> Result<Vec<CloudEvent>, String> {
        self.transcribe_question_input(async move { Ok(samples) }, |_| {})
            .await
    }

    pub(crate) async fn transcribe_question_live(
        &mut self,
        mut reader: crate::audio::AudioReader,
        on_event: impl FnMut(&CloudEvent),
    ) -> Result<Vec<CloudEvent>, String> {
        let audio = self.audio.clone();
        self.transcribe_question_input(
            async move {
                let mut samples = Vec::new();
                while let Some(chunk) = reader.next().await? {
                    if chunk.iter().any(|sample| !sample.is_finite()) {
                        return Err("Question audio contains non-finite samples".into());
                    }
                    samples.extend_from_slice(&chunk);
                    audio
                        .send(StreamingInput::Audio(super::share_audio(chunk)))
                        .await
                        .map_err(|_| "Question recognition session is closed".to_string())?;
                }
                super::question::validate_audio(&samples)?;
                Ok(super::share_audio(Vec::new()))
            },
            on_event,
        )
        .await
    }

    async fn transcribe_question_input(
        &mut self,
        input: impl std::future::Future<Output = Result<SharedAudio, String>>,
        mut on_event: impl FnMut(&CloudEvent),
    ) -> Result<Vec<CloudEvent>, String> {
        let audio = self.audio.clone();
        let sending = async move {
            let samples = input.await?;
            if !samples.is_empty() {
                audio
                    .send(StreamingInput::Audio(samples))
                    .await
                    .map_err(|_| "Question recognition session is closed".to_string())?;
            }
            // The FIFO commit acknowledgement is a barrier for all queued PCM.
            let (tx, rx) = oneshot::channel();
            audio
                .send(StreamingInput::Commit(tx))
                .await
                .map_err(|_| "Question recognition session is closed".to_string())?;
            rx.await
                .map_err(|_| "Question audio commit was cancelled".to_string())??;
            let (tx, rx) = oneshot::channel();
            audio
                .send(StreamingInput::FinishQuestion(tx))
                .await
                .map_err(|_| "Question recognition session is closed".to_string())?;
            rx.await
                .map_err(|_| "Question recognition finish was cancelled".to_string())?
        };
        tokio::pin!(sending);
        let mut collected = Vec::new();
        loop {
            tokio::select! {
                result = &mut sending => {
                    result?;
                    while let Ok(event) = self.events.try_recv() {
                        on_event(&event);
                        collected.push(event);
                    }
                    return Ok(collected);
                }
                event = self.events.recv() => match event {
                    Some(CloudEvent::Failed { code, detail, .. }) => return Err(format!("{code}: {detail}")),
                    Some(event) => {
                        on_event(&event);
                        collected.push(event);
                    }
                    None => {
                        // The finish acknowledgement can become ready with channel closure.
                        sending.await?;
                        return Ok(collected);
                    }
                }
            }
        }
    }

    pub async fn stop(self) {
        self.stop_and_drain().await;
    }

    pub async fn stop_and_drain(mut self) -> Vec<CloudEvent> {
        let _ = self.stop.send(true);
        let mut drained = Vec::new();
        while let Some(event) = self.events.recv().await {
            drained.push(event);
        }
        let _ = self.task.await;
        drained
    }
}

fn active_profile(config: &AsrConfig) -> Result<&ApiProfile, String> {
    let active_id = config
        .active_profile_id
        .as_deref()
        .ok_or_else(|| format!("No API profile is selected for service {}", config.backend))?;
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == active_id)
        .ok_or_else(|| "The active API profile does not exist".to_string())?;
    providers::resolve_profile_service(profile, &config.backend)?;
    Ok(profile)
}

pub fn validate_cloud_connection(config: &AsrConfig) -> Result<(), String> {
    let provider = Provider::from_config(config)?;
    let profile = active_profile(config)?;
    let key = read_credential(&profile.id, &profile.provider)?
        .ok_or_else(|| format!("API key is not configured for {}", profile.name))?;
    provider.build_request(config, profile, &key).map(|_| ())
}

pub(crate) async fn spawn_streaming_session_with_context(
    base_config: AsrConfig,
    silence_seconds: f64,
    context_source: Option<super::runtime_context::AsrContextSource>,
) -> Result<StreamingSession, String> {
    let prepared = context_source
        .as_ref()
        .map(|source| source.prepare(&base_config));
    let config = prepared
        .as_ref()
        .map(|prepared| prepared.asr_config.clone())
        .unwrap_or_else(|| base_config.clone());
    let provider = Provider::from_config(&config)?;
    let profile = active_profile(&config)?.clone();
    let key = crate::credentials::read_credential_async(&profile.id, &profile.provider)
        .await?
        .ok_or_else(|| format!("API key is not configured for {}", profile.name))?;
    let (socket, task_id) =
        connect_initialized(provider, &config, &profile, silence_seconds, &key).await?;
    let (audio_tx, audio_rx) = mpsc::channel(32);
    let (event_tx, event_rx) = mpsc::channel(32);
    let (stop_tx, stop_rx) = watch::channel(false);
    let priority = crate::work_priority::Context::current();
    let task = tokio::spawn(async move {
        priority
            .scope(async move {
                run_with_reconnect_context(
                    provider,
                    base_config,
                    prepared,
                    context_source,
                    profile,
                    silence_seconds,
                    key,
                    socket,
                    task_id,
                    audio_rx,
                    event_tx,
                    stop_rx,
                )
                .await;
            })
            .await;
    });
    Ok(StreamingSession {
        audio: audio_tx,
        events: event_rx,
        stop: stop_tx,
        task,
        segmentation_mode: provider.segmentation_mode(),
    })
}

fn resolve_test_service(
    profile: &ApiProfile,
    configured_service: &str,
    requested_service: Option<&str>,
) -> Result<String, String> {
    if let Some(service_id) = requested_service {
        let resolved = providers::resolve_profile_service(profile, service_id)?;
        if resolved.service.recognition_transport != Some(RecognitionTransport::RealtimeStream) {
            return Err(format!(
                "Service {service_id} is not a realtime cloud recognition service"
            ));
        }
        Provider::from_service(service_id)?;
        return Ok(service_id.to_owned());
    }

    if providers::resolve_profile_service(profile, configured_service).is_ok_and(|resolved| {
        resolved.service.recognition_transport == Some(RecognitionTransport::RealtimeStream)
            && Provider::from_service(configured_service).is_ok()
    }) {
        return Ok(configured_service.to_owned());
    }

    let definition = providers::definition(&profile.provider)
        .ok_or_else(|| format!("Unsupported API provider: {}", profile.provider))?;
    definition
        .services
        .iter()
        .find(|service| {
            service.recognition_transport == Some(RecognitionTransport::RealtimeStream)
                && Provider::from_service(service.id).is_ok()
                && providers::resolve_profile_service(profile, service.id).is_ok()
        })
        .map(|service| service.id.to_owned())
        .ok_or_else(|| {
            format!(
                "API profile {} does not support realtime speech recognition",
                profile.id
            )
        })
}

pub fn streaming_test_backend(
    config: &AsrConfig,
    profile_id: &str,
    service_id: Option<&str>,
) -> Result<String, String> {
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "API profile does not exist".to_string())?;
    resolve_test_service(profile, &config.backend, service_id)
}

pub async fn test_streaming_connection(
    config: &AsrConfig,
    profile_id: &str,
    service_id: Option<&str>,
) -> Result<(), String> {
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "API profile does not exist".to_string())?;
    let key = crate::credentials::read_credential_async(&profile.id, &profile.provider)
        .await?
        .ok_or_else(|| format!("API key is not configured for {}", profile.name))?;
    let mut test_config = config.clone();
    test_config.preferred_languages = config.resolved_test_languages().to_vec();
    test_config.backend = streaming_test_backend(config, profile_id, service_id)?;
    test_config.active_profile_id = Some(profile.id.clone());
    let provider = Provider::from_config(&test_config)?;
    let (mut socket, task_id) =
        connect_initialized(provider, &test_config, profile, 0.4, &key).await?;
    let result = if provider.needs_silence_probe_on_test() {
        probe_fun_asr(
            provider,
            &mut socket,
            &test_config,
            task_id.as_deref(),
            Duration::from_millis(profile.timeout_ms),
        )
        .await
    } else {
        let (events, _) = mpsc::channel(1);
        finish(
            provider,
            &mut socket,
            &test_config,
            task_id.as_deref(),
            &mut NormalizationState::default(),
            &events,
            false,
        )
        .await
    };
    result.map_err(|detail| provider.wrap_quota_error(detail, &test_config, profile))
}

// DashScope can admit a task and check its quota only when it receives PCM.
async fn probe_fun_asr(
    provider: Provider,
    socket: &mut Socket,
    config: &AsrConfig,
    task_id: Option<&str>,
    timeout: Duration,
) -> Result<(), String> {
    send_audio(provider, socket, &[0.0; 1600]).await?;
    tokio::time::timeout(
        timeout,
        finish_confirmed(
            provider,
            socket,
            config,
            task_id,
            &mut NormalizationState::default(),
            None,
        ),
    )
    .await
    .map_err(|_| "Timed out waiting for the recognition test to finish".to_string())?
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
async fn run_with_reconnect(
    provider: Provider,
    config: AsrConfig,
    profile: ApiProfile,
    silence_seconds: f64,
    key: String,
    socket: Socket,
    task_id: Option<String>,
    audio: mpsc::Receiver<StreamingInput>,
    events: mpsc::Sender<CloudEvent>,
    stop: watch::Receiver<bool>,
) {
    run_with_reconnect_context(
        provider,
        config,
        None,
        None,
        profile,
        silence_seconds,
        key,
        socket,
        task_id,
        audio,
        events,
        stop,
    )
    .await;
}

fn is_permanent_failure(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    [
        "401",
        "403",
        "unauthorized",
        "forbidden",
        "invalidapikey",
        "invalid_api_key",
        "api key contains invalid characters",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

#[allow(clippy::too_many_arguments)]
async fn run_with_reconnect_context(
    provider: Provider,
    base_config: AsrConfig,
    initial_prepared: Option<super::runtime_context::PreparedAsrContext>,
    context_source: Option<super::runtime_context::AsrContextSource>,
    profile: ApiProfile,
    silence_seconds: f64,
    key: String,
    mut socket: Socket,
    mut task_id: Option<String>,
    mut audio: mpsc::Receiver<StreamingInput>,
    events: mpsc::Sender<CloudEvent>,
    mut stop: watch::Receiver<bool>,
) {
    let report_failure = async |fallback: &'static str, detail: String| {
        let quota_code = provider.quota_error_code(&detail);
        let permanent = quota_code.is_some() || is_permanent_failure(&detail);
        let (code, detail) = if let Some(quota_code) = quota_code {
            (
                quota_code,
                provider.wrap_quota_error(detail, &base_config, &profile),
            )
        } else {
            (fallback, detail)
        };
        let _ = events
            .send(CloudEvent::Failed {
                utterance_id: None,
                reset_session: true,
                code: code.into(),
                detail,
            })
            .await;
        permanent
    };
    let mut active = initial_prepared;
    let mut config = active
        .as_ref()
        .map(|prepared| prepared.asr_config.clone())
        .unwrap_or_else(|| base_config.clone());
    let mut context_rx = context_source.as_ref().map(|source| source.subscribe());
    let quota = provider.connection_gate(&config, &profile);
    let mut backoff = Duration::from_millis(500);
    let mut replay = VecDeque::new();
    let mut last_intra_refresh = None;
    let mut gemini_resumption_handle: Option<String> = None;
    loop {
        let context_state = context_source
            .as_ref()
            .zip(active.as_mut())
            .zip(context_rx.as_mut())
            .map(|((source, prepared), rx)| SessionContextState {
                source,
                base_config: &base_config,
                rx,
                active: prepared,
                last_intra_refresh: &mut last_intra_refresh,
            });
        let outcome = run_session_buffered(
            provider,
            &config,
            &mut socket,
            task_id.as_deref(),
            &mut audio,
            &events,
            &mut stop,
            &mut replay,
            context_state,
            Some(&mut gemini_resumption_handle),
        )
        .await;
        if let Some(prepared) = active.as_ref() {
            config = prepared.asr_config.clone();
        }
        let (is_refresh, outcome) = match outcome {
            Ok(SessionEnd::RefreshContext) => {
                if let Some(source) = &context_source {
                    let next = source.prepare(&base_config);
                    if active
                        .as_ref()
                        .is_some_and(|prev| prev.scope_id == next.scope_id)
                    {
                        last_intra_refresh = Some(Instant::now());
                    }
                    config = next.asr_config.clone();
                    active = Some(next);
                }
                gemini_resumption_handle = None;
                (true, Err(String::new()))
            }
            Ok(SessionEnd::ResumeHandoff) => (true, Err(String::new())),
            Ok(SessionEnd::Idle(mut resume)) => {
                gemini_resumption_handle = None;
                while !resume.ready && !*stop.borrow() && !resume.closed {
                    tokio::select! {
                        _ = stop.changed() => {}
                        input = audio.recv() => match input { Some(input) => resume.push(input), None => { resume.closed = true; break; } },
                    }
                }
                if !resume.ready {
                    break;
                }
                if let Some(source) = &context_source {
                    let next = source.prepare(&base_config);
                    config = next.asr_config.clone();
                    active = Some(next);
                }
                // Planned resumption is independent of the network failure policy.
                let mut resume_backoff = Duration::from_millis(500);
                let connection = loop {
                    let connection = tokio::select! { result = idle::collect_until(
                        connect_initialized(provider, &config, &profile, silence_seconds, &key),
                        &mut audio,
                        &mut resume,
                    ) => result, _ = stop.changed() => return };
                    match connection {
                        Ok(connection) => break Ok(connection),
                        Err(error) => {
                            if *stop.borrow()
                                || !resume.has_capacity()
                                || provider.quota_error_code(&error).is_some()
                            {
                                break Err(error);
                            }
                            report_failure("asr.cloud_reconnect_failed", error).await;
                            tokio::select! { _ = idle::collect_until(
                                tokio::time::sleep(resume_backoff),
                                &mut audio,
                                &mut resume,
                            ) => {}, _ = stop.changed() => return }
                            resume_backoff = (resume_backoff * 2).min(Duration::from_secs(8));
                        }
                    }
                };
                match connection {
                    Ok((next_socket, next_task_id)) => {
                        socket = next_socket;
                        task_id = next_task_id;
                        replay.extend(resume.take());
                        tracing::info!("Cloud recognition resumed with buffered speech onset");
                        continue;
                    }
                    Err(error) => {
                        report_failure("asr.cloud_reconnect_failed", error).await;
                        break;
                    }
                }
            }
            other => (false, other),
        };
        if matches!(&outcome, Ok(SessionEnd::QuestionFinished)) {
            break;
        }
        if *stop.borrow() || audio.is_closed() {
            if let Err(detail) = outcome
                && !detail.is_empty()
            {
                report_failure("asr.cloud_drain_failed", detail).await;
            }
            break;
        }
        if !is_refresh {
            let detail = match outcome {
                Ok(_) => "Cloud recognition connection was closed".to_string(),
                Err(error) => error,
            };
            if provider.is_expected_idle_disconnect(&detail) {
                tracing::info!(
                    %detail,
                    "Cloud recognition reached server idle window; reconnecting silently"
                );
            } else {
                if let Some(quota) = &quota {
                    quota.failed(&detail);
                }
                if report_failure("asr.cloud_disconnected", detail).await {
                    break;
                }
            }
            if let Some(source) = &context_source {
                let next = source.prepare(&base_config);
                config = next.asr_config.clone();
                active = Some(next);
            }
        }
        // Retry on a fresh socket only; keep draining input so the pipeline never stalls.
        let mut pending = if quota.is_some() {
            reconnect::ReconnectBuffer::realtime()
        } else {
            reconnect::ReconnectBuffer::default()
        };
        let mut immediate_refresh = is_refresh;
        let mut resumption_for_reconnect = gemini_resumption_handle.take();
        let connection = loop {
            if !immediate_refresh && quota.is_some() && config.single_speaker {
                // An idle player's closed socket should not consume another
                // request until that player speaks again.
                let ready = tokio::select! {
                    ready = pending.wait_for_speech(&mut audio) => ready,
                    _ = stop.changed() => break None,
                };
                if !ready {
                    break None;
                }
            }
            let wait_before_attempt = if std::mem::take(&mut immediate_refresh) {
                Duration::ZERO
            } else {
                backoff
            };
            let attempt_resumption = resumption_for_reconnect.take();
            let attempt = async {
                if !wait_before_attempt.is_zero() {
                    tokio::time::sleep(wait_before_attempt).await;
                }
                connect_initialized_with_resumption(
                    provider,
                    &config,
                    &profile,
                    silence_seconds,
                    &key,
                    attempt_resumption.as_deref(),
                )
                .await
            };
            let result = tokio::select! {
                result = reconnect::buffer_until(attempt, &mut audio, &mut pending) => result,
                _ = stop.changed() => break None,
            };
            match result {
                Ok(connection) => break Some(connection),
                Err(error) => {
                    if report_failure("asr.cloud_reconnect_failed", error).await {
                        break None;
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(8));
                }
            }
            if pending.closed {
                break None;
            }
        };
        let Some((next_socket, next_task_id)) = connection else {
            break;
        };
        socket = next_socket;
        task_id = next_task_id;
        backoff = Duration::from_millis(500);
        // OpenAI translation restarts from live speech rather than stale audio.
        if provider.replay_audio_on_reconnect() {
            replay.extend(pending.into_inputs());
        }
    }
}

enum SessionEnd {
    Closed,
    QuestionFinished,
    Idle(idle::ResumeBuffer),
    RefreshContext,
    ResumeHandoff,
}

struct SessionContextState<'a> {
    source: &'a super::runtime_context::AsrContextSource,
    base_config: &'a AsrConfig,
    rx: &'a mut super::runtime_context::AsrContextWatcher,
    active: &'a mut super::runtime_context::PreparedAsrContext,
    last_intra_refresh: &'a mut Option<Instant>,
}

const CONTEXT_REFRESH_DEBOUNCE: Duration = Duration::from_secs(2);
const CONTEXT_REFRESH_THROTTLE: Duration = Duration::from_secs(30);

fn filter_echo_event(
    event: CloudEvent,
    guard: Option<&super::runtime_context::AsrEchoGuard>,
) -> Option<CloudEvent> {
    let Some(guard) = guard else {
        return Some(event);
    };
    match event {
        CloudEvent::Final {
            utterance_id,
            text,
            language: _,
        } if guard.is_echo(&text) => Some(CloudEvent::EchoFiltered { utterance_id }),
        CloudEvent::Partial {
            utterance_id: _,
            text,
            language: _,
        } if guard.suppresses_partial(&text) => None,
        other => Some(other),
    }
}

fn event_updates_transcript_state(event: &CloudEvent, in_transcript: &mut bool) {
    match event {
        CloudEvent::Partial { .. } => *in_transcript = true,
        CloudEvent::Final { .. } | CloudEvent::EchoFiltered { .. } | CloudEvent::Failed { .. } => {
            *in_transcript = false
        }
        CloudEvent::LiveTranslation {
            snapshot,
            completed,
            translations,
            ..
        } => {
            if !completed.is_empty() && translations.is_empty() && snapshot.text.is_empty() {
                *in_transcript = false;
            } else if !snapshot.text.is_empty() || !translations.is_empty() {
                *in_transcript = true;
            }
        }
    }
}

#[cfg(test)]
async fn run_session(
    provider: Provider,
    config: &AsrConfig,
    socket: &mut Socket,
    task_id: Option<&str>,
    audio: &mut mpsc::Receiver<StreamingInput>,
    events: &mpsc::Sender<CloudEvent>,
    stop: &mut watch::Receiver<bool>,
) -> Result<SessionEnd, String> {
    run_session_buffered(
        provider,
        config,
        socket,
        task_id,
        audio,
        events,
        stop,
        &mut VecDeque::new(),
        None,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_session_buffered(
    provider: Provider,
    config: &AsrConfig,
    socket: &mut Socket,
    task_id: Option<&str>,
    audio: &mut mpsc::Receiver<StreamingInput>,
    events: &mpsc::Sender<CloudEvent>,
    stop: &mut watch::Receiver<bool>,
    replay: &mut VecDeque<StreamingInput>,
    context_state: Option<SessionContextState<'_>>,
    resumption_handle: Option<&mut Option<String>>,
) -> Result<SessionEnd, String> {
    let mut normalization = NormalizationState::default();
    let outcome = run_session_inner(
        provider,
        config,
        task_id,
        &mut normalization,
        SessionIo {
            socket,
            audio,
            events,
            stop,
            replay,
            context_state,
            resumption_handle,
        },
    )
    .await;
    if provider.is_live_translate()
        && outcome.is_err()
        && let Some(event) = provider.finish_translation(config, &mut normalization)
    {
        let _ = events.send(event).await;
    }
    outcome
}

struct SessionIo<'a> {
    socket: &'a mut Socket,
    audio: &'a mut mpsc::Receiver<StreamingInput>,
    events: &'a mpsc::Sender<CloudEvent>,
    stop: &'a mut watch::Receiver<bool>,
    replay: &'a mut VecDeque<StreamingInput>,
    context_state: Option<SessionContextState<'a>>,
    resumption_handle: Option<&'a mut Option<String>>,
}

async fn run_session_inner(
    provider: Provider,
    config: &AsrConfig,
    task_id: Option<&str>,
    normalization: &mut NormalizationState,
    io: SessionIo<'_>,
) -> Result<SessionEnd, String> {
    let SessionIo {
        socket,
        audio,
        events,
        stop,
        replay,
        mut context_state,
        mut resumption_handle,
    } = io;
    let mut audio_buffer = Vec::with_capacity(2048);
    let mut audio_head = 0usize;
    let mut pending_audio = false;
    let mut in_transcript = false;
    let mut last_active_audio_at = Instant::now() - CONTEXT_REFRESH_DEBOUNCE;
    let mut pending_room_switch = false;
    let mut intra_change_since: Option<Instant> = None;
    let mut handoff_pending: Option<Instant> = None;
    let mut activity = idle::Activity::default();
    let mut translation_tick = tokio::time::interval(Duration::from_millis(100));
    let mut context_tick = tokio::time::interval(Duration::from_millis(250));
    let server_vad_idle = tokio::time::sleep(idle::IDLE_DURATION);
    tokio::pin!(server_vad_idle);
    loop {
        let refresh_pending =
            pending_room_switch || intra_change_since.is_some() || handoff_pending.is_some();
        tokio::select! {
            _ = translation_tick.tick(), if provider.segmentation_mode() == SegmentationMode::Continuous => {
                if let Some(event) = provider.poll_translation(config, normalization) {
                    event_updates_transcript_state(&event, &mut in_transcript);
                    if let Some(event) = filter_echo_event(event, context_state.as_ref().map(|c| &c.active.echo_guard))
                        && events.send(event).await.is_err() { return Ok(SessionEnd::Closed); }
                }
            }
            _ = &mut server_vad_idle, if provider.segmentation_mode() == SegmentationMode::ServerVad && pending_audio && !in_transcript => {
                return suspend_idle_session(
                    provider,
                    config,
                    socket,
                    task_id,
                    normalization,
                    audio,
                    events,
                    &mut audio_buffer,
                    &mut audio_head,
                    pending_audio,
                )
                .await;
            }
            changed = async {
                match context_state.as_mut() {
                    Some(ctx) => ctx.rx.changed().await,
                    None => std::future::pending::<bool>().await,
                }
            } => {
                if !changed {
                    context_state = None;
                    pending_room_switch = false;
                    intra_change_since = None;
                } else if let Some(ctx) = context_state.as_mut() {
                    let next = ctx.source.prepare(ctx.base_config);
                    if next.fingerprint == ctx.active.fingerprint {
                        pending_room_switch = false;
                        intra_change_since = None;
                    } else if next.scope_id != ctx.active.scope_id {
                        pending_room_switch = true;
                        intra_change_since = None;
                    } else if intra_change_since.is_none() {
                        intra_change_since = Some(Instant::now());
                    }
                }
            }
            _ = context_tick.tick(), if refresh_pending => {
                let quiet_required = if pending_room_switch {
                    Duration::from_millis(500)
                } else {
                    CONTEXT_REFRESH_DEBOUNCE
                };
                let safe_boundary = !in_transcript
                    && audio_head == audio_buffer.len()
                    && match provider.segmentation_mode() {
                        SegmentationMode::LocalCommit => !pending_audio,
                        SegmentationMode::ServerVad | SegmentationMode::Continuous => {
                            last_active_audio_at.elapsed() >= quiet_required
                        }
                    };
                let timing_ready = if pending_room_switch {
                    true
                } else if let Some(since) = intra_change_since {
                    since.elapsed() >= CONTEXT_REFRESH_DEBOUNCE
                        && context_state
                            .as_ref()
                            .and_then(|ctx| *ctx.last_intra_refresh)
                            .is_none_or(|at| at.elapsed() >= CONTEXT_REFRESH_THROTTLE)
                } else {
                    false
                };
                if safe_boundary && timing_ready {
                    if let Some(ctx) = context_state.as_mut() {
                        let next = ctx.source.prepare(ctx.base_config);
                        if let Some(message) = provider.in_session_context_update_message(
                            &ctx.active.asr_config,
                            &next.asr_config,
                            task_id,
                        )? {
                            send_ws_message(
                                socket,
                                message,
                                "Failed to update cloud recognition context",
                            )
                            .await?;
                            if ctx.active.scope_id == next.scope_id {
                                *ctx.last_intra_refresh = Some(Instant::now());
                            }
                            *ctx.active = next;
                            pending_room_switch = false;
                            intra_change_since = None;
                            continue;
                        }
                    }
                    let _ = socket.close(None).await;
                    return Ok(SessionEnd::RefreshContext);
                }
                if let Some(since) = handoff_pending
                    && ((!in_transcript
                        && audio_head == audio_buffer.len()
                        && last_active_audio_at.elapsed() >= Duration::from_millis(500))
                        || since.elapsed() >= Duration::from_secs(20))
                {
                    flush_audio_buffer(provider, socket, &mut audio_buffer, &mut audio_head).await?;
                    finish_aligned(
                        provider,
                        socket,
                        config,
                        task_id,
                        normalization,
                        events,
                        pending_audio,
                    )
                    .await?;
                    return Ok(SessionEnd::ResumeHandoff);
                }
            }
            _ = async { if provider.segmentation_mode() != SegmentationMode::Continuous || !*stop.borrow() { let _ = stop.changed().await; } } => {
                // Send speech queued before stop; remaining commits fold into the final segment.
                audio.close();
                while let Some(input) = match replay.pop_front() { Some(input) => Some(input), None => audio.recv().await } {
                    match input {
                        StreamingInput::Audio(samples) | StreamingInput::AudioActivity(samples, _) => {
                            pending_audio = true;
                            audio_buffer.extend_from_slice(&samples);
                            send_ready_packets(
                                provider,
                                socket,
                                &mut audio_buffer,
                                &mut audio_head,
                            )
                            .await?;
                        }
                        StreamingInput::Commit(result) => { let _ = result.send(Ok(())); }
                        StreamingInput::FinishQuestion(result) => { let _ = result.send(Err("Question session was stopped".into())); }
                    }
                }
                flush_audio_buffer(provider, socket, &mut audio_buffer, &mut audio_head).await?;
                if pending_audio {
                    let _ = commit_utterance(provider, socket).await;
                }
                return finish_aligned(provider, socket, config, task_id, normalization, events, pending_audio).await.map(|()| SessionEnd::Closed);
            }
            input = async { if replay.is_empty() { audio.recv().await } else { None } } => {
                let input = if replay.is_empty() { input } else { replay.pop_front() };
                match input {
                    Some(input @ (StreamingInput::Audio(_) | StreamingInput::AudioActivity(_, _))) => {
                        let (samples, speech) = match input {
                            StreamingInput::Audio(samples) => (samples, true),
                            StreamingInput::AudioActivity(samples, speech) => (samples, speech),
                            _ => unreachable!(),
                        };
                        if speech {
                            last_active_audio_at = Instant::now();
                        }
                        if provider.segmentation_mode() == SegmentationMode::ServerVad {
                            server_vad_idle
                                .as_mut()
                                .reset(tokio::time::Instant::now() + idle::IDLE_DURATION);
                        }
                        let idle = provider.segmentation_mode() == SegmentationMode::Continuous && activity.push(samples.len(), speech);
                        pending_audio = true;
                        audio_buffer.extend_from_slice(samples.as_slice());
                        send_ready_packets(
                            provider,
                            socket,
                            &mut audio_buffer,
                            &mut audio_head,
                        )
                        .await?;
                        if idle {
                            return suspend_idle_session(
                                provider,
                                config,
                                socket,
                                task_id,
                                normalization,
                                audio,
                                events,
                                &mut audio_buffer,
                                &mut audio_head,
                                pending_audio,
                            )
                            .await;
                        }
                    }
                    Some(StreamingInput::FinishQuestion(result)) => {
                        let outcome = finish_confirmed(
                            provider,
                            socket,
                            config,
                            task_id,
                            normalization,
                            Some(events),
                        )
                        .await
                        .map_err(|detail| {
                            if let Some(code) = provider.quota_error_code(&detail) {
                                let detail = match active_profile(config) {
                                    Ok(profile) => {
                                        provider.wrap_quota_error(detail, config, profile)
                                    }
                                    Err(_) => detail,
                                };
                                format!("{code}: {detail}")
                            } else {
                                detail
                            }
                        });
                        let _ = result.send(outcome);
                        return Ok(SessionEnd::QuestionFinished);
                    }
                    Some(StreamingInput::Commit(result)) => {
                        let commit = async {
                            flush_audio_buffer(provider, socket, &mut audio_buffer, &mut audio_head).await?;
                            commit_utterance(provider, socket).await
                        }
                        .await;
                        match commit {
                            Ok(()) => {
                                pending_audio = false;
                                let _ = result.send(Ok(()));
                            }
                            Err(error) => {
                                let _ = result.send(Err(error.clone()));
                                return Err(error);
                            }
                        }
                    }
                    None => {
                        flush_audio_buffer(provider, socket, &mut audio_buffer, &mut audio_head).await?;
                        if pending_audio {
                            let _ = commit_utterance(provider, socket).await;
                        }
                        return finish_aligned(provider, socket, config, task_id, normalization, events, pending_audio).await.map(|()| SessionEnd::Closed);
                    }
                }
            }
            message = receive_event(provider, socket) => {
                let value = message?;
                if let Some(handle) = provider.resumption_handle(&value)
                    && let Some(slot) = resumption_handle.as_deref_mut()
                {
                    *slot = Some(handle);
                }
                if provider.is_go_away(&value) && handoff_pending.is_none() {
                    tracing::info!("Gemini Live Translate received goAway; scheduling graceful resumption");
                    handoff_pending = Some(Instant::now());
                }
                if provider.closes_on_finish_event() && provider.is_finished(&value) {
                    if let Some(event) = provider.finish_translation(config, normalization) {
                        let _ = events.send(event).await;
                    }
                    return Err("OpenAI closed the translation session".into());
                }
                let activity_before = normalization.live_activity_count();
                if let Some(event) = provider.normalize_event(config, &value, normalization)? {
                    if matches!(&event, CloudEvent::Partial { .. } | CloudEvent::Final { .. }) {
                        last_active_audio_at = Instant::now();
                        if provider.segmentation_mode() == SegmentationMode::ServerVad {
                            server_vad_idle
                                .as_mut()
                                .reset(tokio::time::Instant::now() + idle::IDLE_DURATION);
                        }
                    }
                    // Actual transcript growth protects quiet speech missed by local VAD.
                    if provider.segmentation_mode() == SegmentationMode::Continuous
                        && normalization.live_activity_count() > activity_before
                    {
                        activity.push(0, true);
                        last_active_audio_at = Instant::now();
                    }
                    event_updates_transcript_state(&event, &mut in_transcript);
                    if let Some(event) = filter_echo_event(event, context_state.as_ref().map(|c| &c.active.echo_guard))
                        && events.send(event).await.is_err() {
                            return Ok(SessionEnd::Closed);
                        }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn suspend_idle_session(
    provider: Provider,
    config: &AsrConfig,
    socket: &mut Socket,
    task_id: Option<&str>,
    normalization: &mut NormalizationState,
    audio: &mut mpsc::Receiver<StreamingInput>,
    events: &mpsc::Sender<CloudEvent>,
    audio_buffer: &mut Vec<f32>,
    audio_head: &mut usize,
    pending_audio: bool,
) -> Result<SessionEnd, String> {
    flush_audio_buffer(provider, socket, audio_buffer, audio_head).await?;
    let mut resume = if connection_rate_controlled(config) {
        idle::ResumeBuffer::realtime()
    } else {
        idle::ResumeBuffer::default()
    };
    let closing = finish_aligned(
        provider,
        socket,
        config,
        task_id,
        normalization,
        events,
        pending_audio,
    );
    if let Err(error) = idle::collect_until(closing, audio, &mut resume).await {
        if provider.quota_error_code(&error).is_some() {
            return Err(error);
        }
        // A failed close must not discard speech captured for the next session.
        if let Some(event) = provider.finish_translation(config, normalization) {
            let _ = events.send(event).await;
        }
        let _ = socket.close(None).await;
        tracing::warn!(%error, "Idle cloud close incomplete; retained received text and resume audio");
    }
    tracing::info!("Cloud recognition suspended after 30 seconds without speech");
    Ok(SessionEnd::Idle(resume))
}

#[cfg(test)]
tokio::task_local! {
    static TEST_CONNECT_URL: String;
}

async fn connect(
    provider: Provider,
    config: &AsrConfig,
    profile: &ApiProfile,
    key: &str,
) -> Result<Socket, String> {
    #[cfg(test)]
    if let Ok(url) = TEST_CONNECT_URL.try_with(Clone::clone) {
        let request = url
            .into_client_request()
            .map_err(|error| error.to_string())?;
        return crate::proxy::connect_websocket(request)
            .await
            .map_err(|error| error.to_string());
    }
    let request = provider.build_request(config, profile, key)?;
    crate::proxy::connect_websocket(request)
        .await
        .map_err(|error| provider.connection_error(error))
}

async fn connect_initialized(
    provider: Provider,
    config: &AsrConfig,
    profile: &ApiProfile,
    silence_seconds: f64,
    key: &str,
) -> Result<(Socket, Option<String>), String> {
    connect_initialized_with_resumption(provider, config, profile, silence_seconds, key, None).await
}

async fn connect_initialized_with_resumption(
    provider: Provider,
    config: &AsrConfig,
    profile: &ApiProfile,
    silence_seconds: f64,
    key: &str,
    resumption_handle: Option<&str>,
) -> Result<(Socket, Option<String>), String> {
    let quota = provider.connection_gate(config, profile);
    if let Some(quota) = &quota {
        quota.acquire().await?;
    }
    let result = match connect_admitted(
        provider,
        config,
        profile,
        silence_seconds,
        key,
        resumption_handle,
    )
    .await
    {
        Ok(connection) => Ok(connection),
        Err(error) if resumption_handle.is_some() => {
            tracing::warn!(%error, "Gemini session resumption failed; falling back to fresh session");
            connect_admitted(provider, config, profile, silence_seconds, key, None).await
        }
        Err(error) => Err(error),
    }
    .map_err(|detail| provider.wrap_quota_error(detail, config, profile));
    if let (Some(quota), Err(detail)) = (&quota, &result) {
        quota.failed(detail);
    }
    result
}

async fn connect_admitted(
    provider: Provider,
    config: &AsrConfig,
    profile: &ApiProfile,
    silence_seconds: f64,
    key: &str,
    resumption_handle: Option<&str>,
) -> Result<(Socket, Option<String>), String> {
    let mut socket = tokio::time::timeout(
        Duration::from_secs(10),
        connect(provider, config, profile, key),
    )
    .await
    .map_err(|_| "Timed out while connecting to cloud recognition service".to_string())??;
    let task_id = provider.task_id();
    let update = provider.start_message_with_resumption(
        config,
        silence_seconds,
        task_id.as_deref(),
        resumption_handle,
    )?;
    initialize_socket(provider, &mut socket, update).await?;
    Ok((socket, task_id))
}

const WS_SEND_TIMEOUT: Duration = Duration::from_secs(5);

async fn send_ws_message(
    socket: &mut Socket,
    message: Message,
    context: &str,
) -> Result<(), String> {
    tokio::time::timeout(WS_SEND_TIMEOUT, socket.send(message))
        .await
        .map_err(|_| format!("{context}: timed out"))?
        .map_err(|error| format!("{context}: {error}"))
}

async fn initialize_socket(
    provider: Provider,
    socket: &mut Socket,
    update: Value,
) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(10), async {
        if provider.waits_for_session_created() {
            loop {
                let event = receive_event(provider, socket).await?;
                match event.get("type").and_then(Value::as_str) {
                    Some("session.created") => break,
                    Some("error") => {
                        return Err(event
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("Cloud recognition session creation failed")
                            .to_string());
                    }
                    _ => {}
                }
            }
        }
        send_ws_message(
            socket,
            Message::Text(update.to_string().into()),
            "Failed to initialize cloud recognition session",
        )
        .await?;
        loop {
            match provider.initialization_event(&receive_event(provider, socket).await?, &update) {
                InitializationEvent::Ready => return Ok(()),
                InitializationEvent::Failed(detail) => return Err(detail),
                InitializationEvent::Pending => {}
            }
        }
    })
    .await
    .map_err(|_| "Timed out waiting for cloud recognition session confirmation".to_string())?
}

async fn receive_event(provider: Provider, socket: &mut Socket) -> Result<Value, String> {
    loop {
        let message = socket
            .next()
            .await
            .ok_or_else(|| "Cloud recognition connection was closed".to_string())?
            .map_err(|error| format!("Failed to read cloud recognition event: {error}"))?;
        let parsed = match message {
            Message::Text(text) => serde_json::from_str(&text),
            Message::Binary(bytes) => serde_json::from_slice(&bytes),
            Message::Close(frame) => {
                let detail = frame
                    .map(|frame| format!(": {} {}", frame.code, frame.reason))
                    .unwrap_or_default();
                return Err(format!(
                    "Cloud recognition service closed the connection{detail}"
                ));
            }
            Message::Ping(value) => {
                send_ws_message(
                    socket,
                    Message::Pong(value),
                    "Cloud recognition heartbeat failed",
                )
                .await?;
                continue;
            }
            _ => continue,
        };
        let event =
            parsed.map_err(|error| format!("Cloud recognition returned invalid JSON: {error}"))?;
        if provider.free_tier_exhausted(&event) {
            let message = event
                .pointer("/error/message")
                .or_else(|| event.pointer("/header/error_message"))
                .or_else(|| event.get("message"))
                .and_then(Value::as_str);
            let request_id = event
                .pointer("/header/task_id")
                .or_else(|| event.get("request_id"))
                .and_then(Value::as_str);
            tracing::warn!(
                ?provider,
                ?request_id,
                ?message,
                "Alibaba free-tier recognition quota exhausted"
            );
            return Err(alibaba_quota::PROVIDER_CODE.into());
        }
        return Ok(event);
    }
}

#[cfg(test)]
fn normalize_event(
    provider: Provider,
    config: &AsrConfig,
    message: &str,
    state: &mut NormalizationState,
) -> Result<Option<CloudEvent>, String> {
    let value: Value = serde_json::from_str(message)
        .map_err(|error| format!("Cloud recognition returned invalid JSON: {error}"))?;
    provider.normalize_event(config, &value, state)
}

#[cfg(test)]
const AUDIO_PACKET_SAMPLES: usize = 1600;

#[cfg(test)]
fn take_audio_packet(buffer: &mut Vec<f32>, packet_samples: usize) -> Option<Vec<f32>> {
    (buffer.len() >= packet_samples).then(|| buffer.drain(..packet_samples).collect())
}

#[cfg(test)]
fn take_buffered_audio(buffer: &mut Vec<f32>) -> Option<Vec<f32>> {
    (!buffer.is_empty()).then(|| std::mem::take(buffer))
}

async fn send_ready_packets(
    provider: Provider,
    socket: &mut Socket,
    buffer: &mut Vec<f32>,
    head: &mut usize,
) -> Result<(), String> {
    let packet_samples = provider.audio_packet_samples();
    while buffer.len() - *head >= packet_samples {
        send_audio(provider, socket, &buffer[*head..*head + packet_samples]).await?;
        *head += packet_samples;
    }
    if *head == buffer.len() {
        buffer.clear();
        *head = 0;
    } else if *head >= 4096 {
        let remaining = buffer.len() - *head;
        buffer.copy_within(*head.., 0);
        buffer.truncate(remaining);
        *head = 0;
    }
    Ok(())
}

async fn flush_audio_buffer(
    provider: Provider,
    socket: &mut Socket,
    buffer: &mut Vec<f32>,
    head: &mut usize,
) -> Result<(), String> {
    if *head < buffer.len() {
        send_audio(provider, socket, &buffer[*head..]).await?;
        buffer.clear();
        *head = 0;
    }
    Ok(())
}

async fn send_audio(
    provider: Provider,
    socket: &mut Socket,
    samples: &[f32],
) -> Result<(), String> {
    send_ws_message(
        socket,
        provider.audio_message(samples),
        "Failed to send cloud recognition audio",
    )
    .await
}

async fn commit_utterance(provider: Provider, socket: &mut Socket) -> Result<(), String> {
    let Some(message) = provider.commit_message() else {
        return Ok(());
    };
    send_ws_message(socket, message, "Failed to commit cloud recognition audio").await
}

async fn finish_confirmed(
    provider: Provider,
    socket: &mut Socket,
    config: &AsrConfig,
    task_id: Option<&str>,
    state: &mut NormalizationState,
    events: Option<&mpsc::Sender<CloudEvent>>,
) -> Result<(), String> {
    if !provider.requires_finish_confirmation() {
        return Err("Unsupported recognition completion protocol".into());
    }
    let message = provider
        .finish_message(task_id)
        .ok_or_else(|| "Recognition session has no finish message".to_string())?;
    send_ws_message(socket, message, "Failed to finish cloud recognition").await?;
    // Only the protocol completion event proves that the server drained the PCM.
    // The caller owns the timeout; cancellation aborts this session's worker.
    loop {
        let value = receive_event(provider, socket).await?;
        let finished = provider.is_finished(&value);
        if let Some(event) = provider.normalize_event(config, &value, state)? {
            if let CloudEvent::Failed { code, detail, .. } = &event {
                return Err(format!("{code}: {detail}"));
            }
            if let Some(events) = events {
                events
                    .send(event)
                    .await
                    .map_err(|_| "Question result receiver is closed".to_string())?;
            }
        }
        if finished {
            if config.question_source
                && let Some(events) = events
            {
                for event in provider.finish_question_source(state)? {
                    events
                        .send(event)
                        .await
                        .map_err(|_| "Question result receiver is closed".to_string())?;
                }
            }
            return Ok(());
        }
    }
}

async fn finish(
    provider: Provider,
    socket: &mut Socket,
    config: &AsrConfig,
    task_id: Option<&str>,
    state: &mut NormalizationState,
    events: &mpsc::Sender<CloudEvent>,
    had_audio: bool,
) -> Result<(), String> {
    finish_aligned(provider, socket, config, task_id, state, events, had_audio).await
}

fn has_gemini_transcription(value: &Value) -> bool {
    value.pointer("/serverContent/inputTranscription").is_some()
        || value
            .pointer("/serverContent/outputTranscription")
            .is_some()
}

#[allow(clippy::too_many_arguments)]
async fn finish_aligned(
    provider: Provider,
    socket: &mut Socket,
    config: &AsrConfig,
    task_id: Option<&str>,
    state: &mut NormalizationState,
    events: &mpsc::Sender<CloudEvent>,
    had_audio: bool,
) -> Result<(), String> {
    if provider.uses_padded_silence_finish() {
        let mut socket_closed = false;
        if had_audio {
            let mut silent_frames = 0usize;
            let mut empty_heartbeats = 0usize;
            let mut last_text_at = tokio::time::Instant::now();
            let mut silence_tick = tokio::time::interval(Duration::from_millis(100));
            silence_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            while silent_frames < 25
                && !(silent_frames >= 5
                    && (empty_heartbeats >= 2
                        || last_text_at.elapsed() >= Duration::from_millis(1500)))
            {
                tokio::select! {
                    _ = silence_tick.tick() => {
                        if send_audio(provider, socket, &[0.0; 1600]).await.is_err() {
                            socket_closed = true;
                            break;
                        }
                        silent_frames += 1;
                    }
                    message = receive_event(provider, socket) => {
                        let Ok(value) = message else {
                            socket_closed = true;
                            break;
                        };
                        let activity_before = state.live_activity_count();
                        match provider.normalize_event(config, &value, state) {
                            Ok(Some(event)) => {
                                if state.live_activity_count() > activity_before {
                                    empty_heartbeats = 0;
                                    last_text_at = tokio::time::Instant::now();
                                } else if has_gemini_transcription(&value) {
                                    empty_heartbeats += 1;
                                }
                                let _ = events.send(event).await;
                            }
                            Ok(None) => {
                                if has_gemini_transcription(&value) {
                                    empty_heartbeats += 1;
                                }
                            }
                            Err(_) => {
                                socket_closed = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
        if !socket_closed
            && let Some(message) = provider.finish_message(task_id)
            && send_ws_message(socket, message, "Failed to close cloud recognition session")
                .await
                .is_err()
        {
            socket_closed = true;
        }
        if !socket_closed {
            let idle_wait = if had_audio {
                Duration::from_millis(2000)
            } else {
                Duration::from_millis(500)
            };
            let idle_deadline = tokio::time::sleep(idle_wait);
            let total_deadline = tokio::time::sleep(Duration::from_secs(10));
            tokio::pin!(idle_deadline);
            tokio::pin!(total_deadline);
            loop {
                tokio::select! {
                    _ = &mut total_deadline => break,
                    _ = &mut idle_deadline => break,
                    message = receive_event(provider, socket) => {
                        let Ok(value) = message else { break; };
                        let activity_before = state.live_activity_count();
                        match provider.normalize_event(config, &value, state) {
                            Ok(Some(event)) => {
                                let _ = events.send(event).await;
                            }
                            Ok(None) => {}
                            Err(_) => break,
                        }
                        if state.live_activity_count() > activity_before {
                            idle_deadline
                                .as_mut()
                                .reset(tokio::time::Instant::now() + Duration::from_millis(1500));
                        } else if provider.is_turn_finished(&value) {
                            idle_deadline
                                .as_mut()
                                .reset(tokio::time::Instant::now() + Duration::from_millis(300));
                        }
                    }
                }
            }
        }
        let _ = socket.close(None).await;
        if let Some(event) = provider.finish_translation(config, state) {
            let _ = events.send(event).await;
        }
        return Ok(());
    }
    if let Some(message) = provider.finish_message(task_id) {
        send_ws_message(socket, message, "Failed to close cloud recognition session").await?;
    }
    let (step_timeout, progressive_drain) = provider.finish_drain_timeout();
    let deadline = tokio::time::sleep(step_timeout);
    tokio::pin!(deadline);
    let total_deadline = tokio::time::sleep(Duration::from_secs(60));
    tokio::pin!(total_deadline);
    let outcome = loop {
        tokio::select! {
            _ = &mut total_deadline, if progressive_drain => break Err("Timed out draining Qwen translation results".to_owned()),
            _ = &mut deadline => break Err("Timed out waiting for cloud recognition to finish".to_owned()),
            message = receive_event(provider, socket) => {
                let value = match message { Ok(value) => value, Err(error) => break Err(error) };
                if progressive_drain {
                    deadline.as_mut().reset(tokio::time::Instant::now() + step_timeout);
                }
                let finished = provider.is_finished(&value);
                match provider.normalize_event(config, &value, state) {
                    Ok(Some(event)) => { let _ = events.send(event).await; }
                    Ok(None) => {}
                    Err(error) => break Err(error),
                }
                if finished { break Ok(()); }
            }
        }
    };
    let _ = socket.close(None).await;
    // Preserve buffered native text even when close or final alignment times out.
    if let Some(event) = provider.finish_translation(config, state) {
        let _ = events.send(event).await;
    }
    if provider.propagates_finish_timeout()
        || outcome
            .as_ref()
            .is_err_and(|err| provider.quota_error_code(err).is_some())
    {
        outcome
    } else {
        Ok(())
    }
}

#[cfg(test)]
fn build_request(
    config: &AsrConfig,
    profile: &ApiProfile,
    key: &str,
) -> Result<Request<()>, String> {
    Provider::from_config(config)?.build_request(config, profile, key)
}

#[cfg(test)]
fn session_update(config: &AsrConfig, silence_seconds: f64) -> Value {
    Provider::from_config(config)
        .unwrap()
        .start_message(config, silence_seconds, None)
        .unwrap()
}

#[cfg(test)]
fn fun_run_task(config: &AsrConfig, silence_seconds: f64, task_id: &str) -> Value {
    Provider::FunAsr
        .start_message(config, silence_seconds, Some(task_id))
        .unwrap()
}

#[cfg(test)]
fn pcm16_bytes(samples: &[f32]) -> Vec<u8> {
    provider::pcm16_bytes(samples)
}

#[cfg(test)]
fn resample_16k_to_24k(samples: &[f32]) -> Vec<f32> {
    provider::resample_16k_to_24k(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn native_delta(provider: Provider, kind: &str, text: &str) -> Value {
        if provider == Provider::OpenAiLiveTranslate {
            serde_json::json!({"type":format!("session.{kind}_transcript.delta"),"delta":text})
        } else {
            serde_json::json!({"serverContent":{format!("{kind}Transcription"):{"text":text}}})
        }
    }

    #[tokio::test(start_paused = true)]
    async fn server_vad_suspends_after_idle_duration_and_resumes_on_audio() {
        let (mut client, mut server) = socket_pair().await;
        let (tx, mut rx) = mpsc::channel(4);
        let (_stop, mut stop_rx) = watch::channel(false);
        let (events, _received) = mpsc::channel(8);
        tx.send(StreamingInput::Audio(std::sync::Arc::new(vec![0.1; 1600])))
            .await
            .unwrap();
        let task = tokio::spawn(async move {
            let config = AsrConfig {
                backend: crate::providers::SERVICE_FUN_ASR_REALTIME.into(),
                ..AsrConfig::default()
            };
            run_session(
                Provider::FunAsr,
                &config,
                &mut client,
                Some("task-1"),
                &mut rx,
                &events,
                &mut stop_rx,
            )
            .await
        });
        let audio_msg = server.next().await.unwrap().unwrap();
        assert!(audio_msg.is_binary());
        tokio::time::advance(idle::IDLE_DURATION + Duration::from_millis(10)).await;
        let finish_msg = server.next().await.unwrap().unwrap();
        assert!(finish_msg.to_text().unwrap().contains("finish-task"));
        server
            .send(json_frame(
                serde_json::json!({"header": {"event": "task-finished"}}),
                false,
            ))
            .await
            .unwrap();
        let Ok(SessionEnd::Idle(mut resume)) = task.await.unwrap() else {
            panic!("expected server_vad session to suspend into Idle");
        };
        assert!(!resume.ready);
        resume.push(StreamingInput::Audio(std::sync::Arc::new(vec![0.2; 512])));
        assert!(resume.ready);
    }

    #[tokio::test]
    async fn long_silence_closes_live_sessions_normally_and_retains_native_tail() {
        for provider in [Provider::OpenAiLiveTranslate, Provider::GeminiLiveTranslate] {
            let (mut client, mut server) = socket_pair().await;
            let (tx, mut rx) = mpsc::channel(2);
            let (_stop, mut stop_rx) = watch::channel(false);
            let (events, mut received) = mpsc::channel(8);
            tx.send(StreamingInput::AudioActivity(
                std::sync::Arc::new(vec![0.1; 512]),
                true,
            ))
            .await
            .unwrap();
            tx.send(StreamingInput::AudioActivity(
                std::sync::Arc::new(vec![0.0; idle::IDLE_SAMPLES]),
                false,
            ))
            .await
            .unwrap();
            let task = tokio::spawn(async move {
                let mut config = translation_config();
                if provider.uses_padded_silence_finish() {
                    config.backend = crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE.into();
                }
                run_session(
                    provider,
                    &config,
                    &mut client,
                    None,
                    &mut rx,
                    &events,
                    &mut stop_rx,
                )
                .await
            });
            let mut packets = 0;
            loop {
                let frame = server.next().await.unwrap().unwrap();
                let text = frame.to_text().unwrap();
                if text.contains("session.close") || text.contains("audioStreamEnd") {
                    break;
                }
                packets += 1;
            }
            assert!(packets > 100);
            for (kind, text) in [("input", "Tail."), ("output", "尾句。")] {
                server
                    .send(json_frame(native_delta(provider, kind, text), false))
                    .await
                    .unwrap();
            }
            if provider == Provider::OpenAiLiveTranslate {
                server
                    .send(json_frame(
                        serde_json::json!({"type":"session.closed"}),
                        false,
                    ))
                    .await
                    .unwrap();
            } else {
                server.close(None).await.unwrap();
            }
            let outcome = tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(matches!(outcome, SessionEnd::Idle(_)));
            let mut tails = Vec::new();
            while let Some(CloudEvent::LiveTranslation { translations, .. }) = received.recv().await
            {
                tails.extend(translations);
            }
            assert_eq!(tails.len(), 1);
            assert_eq!(tails[0].transcript.translation, "尾句。");
        }
    }

    #[tokio::test]
    async fn abrupt_gemini_disconnect_preserves_received_native_text() {
        let (mut client, mut server) = socket_pair().await;
        let (_audio_tx, mut audio_rx) = mpsc::channel(1);
        let (_stop_tx, mut stop_rx) = watch::channel(false);
        let (events, mut received) = mpsc::channel(8);
        let task = tokio::spawn(async move {
            let config = AsrConfig {
                backend: crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE.into(),
                live_translation_target: Some("zh-Hans".into()),
                ..Default::default()
            };
            run_session(
                Provider::GeminiLiveTranslate,
                &config,
                &mut client,
                None,
                &mut audio_rx,
                &events,
                &mut stop_rx,
            )
            .await
        });
        server
            .send(json_frame(
                serde_json::json!({"serverContent": {
                    "inputTranscription": {"text": "Original tail"},
                    "outputTranscription": {"text": "译文尾部"}
                }}),
                false,
            ))
            .await
            .unwrap();
        // Wait for the delta before closing, so the test checks a buffered tail.
        let first = tokio::time::timeout(Duration::from_secs(1), received.recv())
            .await
            .unwrap()
            .unwrap();
        let CloudEvent::LiveTranslation {
            service,
            completed,
            translations,
            snapshot,
            ..
        } = first
        else {
            panic!()
        };
        assert_eq!(service, crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE);
        assert_eq!(snapshot.text, "Original tail");
        assert!(completed.is_empty() && translations.is_empty());
        server.close(None).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
        let mut originals = Vec::new();
        let mut translated = Vec::new();
        while let Some(event) = received.recv().await {
            let CloudEvent::LiveTranslation {
                completed,
                translations,
                ..
            } = event
            else {
                panic!()
            };
            originals.extend(completed);
            translated.extend(translations);
        }
        assert_eq!(originals.len(), 1);
        assert_eq!(originals[0].transcript.text, "Original tail");
        assert_eq!(translated.len(), 1);
        assert_eq!(translated[0].transcript.translation, "译文尾部");
    }

    async fn mock_question_session(
        provider: Provider,
    ) -> (StreamingSession, WebSocketStream<TcpStream>) {
        let (mut socket, server) = socket_pair().await;
        let (audio, mut audio_rx) = mpsc::channel(32);
        let (events_tx, events) = mpsc::channel(32);
        let (stop, mut stop_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            let result = run_session(
                provider,
                &AsrConfig::default(),
                &mut socket,
                Some("question-task"),
                &mut audio_rx,
                &events_tx,
                &mut stop_rx,
            )
            .await;
            assert!(matches!(result, Ok(SessionEnd::QuestionFinished)));
        });
        (
            StreamingSession {
                audio,
                events,
                stop,
                task,
                segmentation_mode: provider.segmentation_mode(),
            },
            server,
        )
    }

    #[tokio::test]
    async fn live_question_replaces_draft_before_release_and_waits_for_tail_final() {
        let (session, mut server) = mock_question_session(Provider::Qwen).await;
        let tap = crate::audio::MicrophoneTap::default();
        tap.started();
        let base = std::time::Instant::now();
        let mut window = tap.begin(2).unwrap();
        let reader = window.reader();
        let draft = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let task_draft = draft.clone();
        let task = tokio::spawn(super::super::question::recognize_live_session(
            super::super::CloudRecognitionSession::Realtime(session),
            reader,
            task_draft,
        ));
        let server_task =
            tokio::spawn(async move {
                let mut bytes = 0;
                let mut preview_sent = false;
                while let Some(Ok(message)) = server.next().await {
                    let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                    if value["type"] == "input_audio_buffer.append" {
                        bytes += base64::Engine::decode(
                            &base64::engine::general_purpose::STANDARD,
                            value["audio"].as_str().unwrap(),
                        )
                        .unwrap()
                        .len();
                        if !preview_sent {
                            for text in ["old draft", "replacement"] {
                                server.send(json_frame(serde_json::json!({
                                "type":"conversation.item.input_audio_transcription.text",
                                "item_id":"one", "text":text
                            }), false)).await.unwrap();
                            }
                            preview_sent = true;
                        }
                    } else if value["type"] == "session.finish" {
                        assert!(preview_sent);
                        assert!(bytes > 4000 * 2 && bytes <= 4320 * 2);
                        server
                            .send(json_frame(
                                serde_json::json!({
                                    "type":"conversation.item.input_audio_transcription.completed",
                                    "item_id":"one", "transcript":"final question"
                                }),
                                false,
                            ))
                            .await
                            .unwrap();
                        server
                            .send(json_frame(
                                serde_json::json!({"type":"session.finished"}),
                                false,
                            ))
                            .await
                            .unwrap();
                        break;
                    }
                }
            });
        tokio::time::sleep(Duration::from_millis(250)).await;
        let first_end = std::time::Instant::now();
        tap.push(&[0.1; 4000], base, first_end);
        tokio::time::timeout(Duration::from_secs(2), async {
            while draft.lock().unwrap().as_str() != "replacement" {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(!task.is_finished());
        window.release();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!task.is_finished());
        tap.push(&[0.2; 320], first_end, std::time::Instant::now());
        let text = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(text, "final question");
        assert_eq!(draft.lock().unwrap().as_str(), "final question");
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn live_question_cancellation_aborts_worker_before_release() {
        let (session, _server) = mock_question_session(Provider::Qwen).await;
        let worker = session.task.abort_handle();
        let tap = crate::audio::MicrophoneTap::default();
        tap.started();
        let window = tap.begin(2).unwrap();
        let result = tokio::time::timeout(
            Duration::from_millis(25),
            super::super::question::recognize_live_session(
                super::super::CloudRecognitionSession::Realtime(session),
                window.reader(),
                std::sync::Arc::new(std::sync::Mutex::new(String::new())),
            ),
        )
        .await;
        assert!(result.is_err());
        tokio::time::timeout(Duration::from_secs(1), async {
            while !worker.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        drop(window);
        assert!(tap.begin(2).is_ok());
    }

    #[tokio::test]
    async fn question_realtime_flushes_pcm_and_waits_for_explicit_completion() {
        for provider in [Provider::Qwen, Provider::FunAsr] {
            let (session, mut server) = mock_question_session(provider).await;
            let server_task = tokio::spawn(async move {
                let mut bytes = 0;
                let mut committed = false;
                loop {
                    let message = server.next().await.unwrap().unwrap();
                    if let Message::Binary(data) = &message {
                        bytes += data.len();
                        continue;
                    }
                    let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                    match value["type"].as_str() {
                        Some("input_audio_buffer.append") => {
                            bytes += base64::Engine::decode(
                                &base64::engine::general_purpose::STANDARD,
                                value["audio"].as_str().unwrap(),
                            )
                            .unwrap()
                            .len();
                        }
                        Some("input_audio_buffer.commit") => {
                            assert_eq!(bytes, 3207 * 2);
                            committed = true;
                        }
                        Some("session.finish") => {
                            assert!(committed);
                            break;
                        }
                        _ if value["header"]["action"] == "finish-task" => {
                            assert_eq!(bytes, 3207 * 2);
                            break;
                        }
                        _ => panic!("Unexpected question frame: {value}"),
                    }
                }
                // More than the event queue capacity also checks concurrent draining.
                for index in 0..40 {
                    let event = if provider == Provider::Qwen {
                        serde_json::json!({"type":"conversation.item.input_audio_transcription.completed", "item_id":format!("id-{index}"), "transcript":format!("word-{index}")})
                    } else {
                        serde_json::json!({"header":{"event":"result-generated"}, "payload":{"output":{"sentence":{"sentence_id":index,"sentence_end":true,"text":format!("word-{index}")}}}})
                    };
                    server.send(json_frame(event, false)).await.unwrap();
                }
                let completed = if provider == Provider::Qwen {
                    serde_json::json!({"type":"session.finished"})
                } else {
                    serde_json::json!({"header":{"event":"task-finished"}})
                };
                server.send(json_frame(completed, false)).await.unwrap();
            });
            let text = tokio::time::timeout(
                Duration::from_secs(2),
                super::super::question::recognize_session(
                    super::super::CloudRecognitionSession::Realtime(session),
                    super::super::share_audio(vec![0.1; 3207]),
                ),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(
                text,
                (0..40)
                    .map(|index| format!("word-{index}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            server_task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn question_disconnect_after_final_is_not_success() {
        let (session, mut server) = mock_question_session(Provider::Qwen).await;
        let server_task = tokio::spawn(async move {
            while let Some(Ok(message)) = server.next().await {
                let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                if value["type"] == "session.finish" {
                    server
                        .send(json_frame(
                            serde_json::json!({
                                "type":"conversation.item.input_audio_transcription.completed",
                                "item_id":"one", "transcript":"not sufficient"
                            }),
                            false,
                        ))
                        .await
                        .unwrap();
                    server.close(None).await.unwrap();
                    break;
                }
            }
        });
        let result = super::super::question::recognize_session(
            super::super::CloudRecognitionSession::Realtime(session),
            super::super::share_audio(vec![0.1; 320]),
        )
        .await;
        assert!(result.is_err());
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn question_timeout_aborts_the_realtime_worker() {
        let (session, _server) = mock_question_session(Provider::Qwen).await;
        let worker = session.task.abort_handle();
        let result = tokio::time::timeout(
            Duration::from_millis(25),
            super::super::question::recognize_session(
                super::super::CloudRecognitionSession::Realtime(session),
                super::super::share_audio(vec![0.1; 320]),
            ),
        )
        .await;
        assert!(result.is_err());
        tokio::time::timeout(Duration::from_secs(1), async {
            while !worker.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn reconnect_replays_audio_and_commits_received_while_disconnected() {
        async fn accept_initialized(
            listener: &tokio::net::TcpListener,
        ) -> WebSocketStream<TcpStream> {
            let (stream, _) = listener.accept().await.unwrap();
            let mut server = tokio_tungstenite::accept_async(stream).await.unwrap();
            server.next().await.unwrap().unwrap();
            server
                .send(json_frame(
                    serde_json::json!({"type": "session.updated"}),
                    false,
                ))
                .await
                .unwrap();
            server
        }
        async fn next_type(server: &mut WebSocketStream<TcpStream>) -> String {
            let message = server.next().await.unwrap().unwrap();
            let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            value["type"].as_str().unwrap().to_owned()
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let (acked_tx, acked_rx) = oneshot::channel::<()>();
        let server_task = tokio::spawn(async move {
            let mut first = accept_initialized(&listener).await;
            assert_eq!(next_type(&mut first).await, "input_audio_buffer.append");
            drop(first);
            // The pipeline must not wait for the new connection.
            acked_rx.await.unwrap();
            let mut second = accept_initialized(&listener).await;
            let mut received = Vec::new();
            for _ in 0..3 {
                received.push(next_type(&mut second).await);
            }
            received
        });

        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let profile = ApiProfile::default();
        TEST_CONNECT_URL
            .scope(url, async move {
                let (socket, task_id) =
                    connect_initialized(Provider::Qwen, &config, &profile, 0.4, "key")
                        .await
                        .unwrap();
                let (audio_tx, audio_rx) = mpsc::channel(32);
                let (event_tx, mut event_rx) = mpsc::channel(32);
                let (stop_tx, stop_rx) = watch::channel(false);
                let worker = run_with_reconnect(
                    Provider::Qwen,
                    config.clone(),
                    profile.clone(),
                    0.4,
                    "key".into(),
                    socket,
                    task_id,
                    audio_rx,
                    event_tx,
                    stop_rx,
                );
                let driver = async {
                    let audio =
                        || StreamingInput::Audio(super::super::share_audio(vec![0.1; 1600]));
                    audio_tx.send(audio()).await.unwrap();
                    loop {
                        if let Some(CloudEvent::Failed { code, .. }) = event_rx.recv().await
                            && code == "asr.cloud_disconnected"
                        {
                            break;
                        }
                    }
                    // Sent during reconnect backoff: must be acknowledged without waiting.
                    audio_tx.send(audio()).await.unwrap();
                    let (commit_tx, commit_rx) = oneshot::channel();
                    audio_tx
                        .send(StreamingInput::Commit(commit_tx))
                        .await
                        .unwrap();
                    assert_eq!(commit_rx.await.unwrap(), Ok(()));
                    acked_tx.send(()).unwrap();
                    audio_tx.send(audio()).await.unwrap();
                    let received = server_task.await.unwrap();
                    assert_eq!(
                        received,
                        [
                            "input_audio_buffer.append",
                            "input_audio_buffer.commit",
                            "input_audio_buffer.append"
                        ]
                    );
                    stop_tx.send(true).unwrap();
                };
                let ((), ()) = tokio::time::timeout(Duration::from_secs(5), async {
                    tokio::join!(worker, driver)
                })
                .await
                .unwrap();
            })
            .await;
    }

    pub(super) async fn socket_pair() -> (Socket, WebSocketStream<TcpStream>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let request = url.into_client_request().unwrap();
        let (client, server) = tokio::join!(crate::proxy::connect_websocket(request), async {
            let (stream, _) = listener.accept().await.unwrap();
            tokio_tungstenite::accept_async(stream).await.unwrap()
        });
        (client.unwrap(), server)
    }

    pub(super) fn json_frame(value: Value, binary: bool) -> Message {
        if binary {
            Message::Binary(serde_json::to_vec(&value).unwrap().into())
        } else {
            Message::Text(value.to_string().into())
        }
    }

    fn translation_config() -> AsrConfig {
        AsrConfig {
            backend: providers::SERVICE_OPENAI_REALTIME_TRANSLATE.into(),
            live_translation_target: Some("zh-Hant".into()),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn openai_translation_displays_without_target_punctuation_or_stop() {
        let (mut client, mut server) = socket_pair().await;
        let (_audio_tx, mut audio_rx) = mpsc::channel(1);
        let (events, mut received) = mpsc::channel(16);
        let (stop, mut stopped) = watch::channel(false);
        let task = tokio::spawn(async move {
            run_session(
                Provider::OpenAiLiveTranslate,
                &translation_config(),
                &mut client,
                None,
                &mut audio_rx,
                &events,
                &mut stopped,
            )
            .await
            .unwrap();
        });
        let exchange = async {
            for (kind, delta, frame) in [
                ("input_transcript", "Hello.", 200),
                ("output_transcript", "你好", 400),
                ("input_transcript", " How are you?", 1000),
                ("output_transcript", "最近怎么样", 1200),
            ] {
                server.send(json_frame(serde_json::json!({
                    "type": format!("session.{kind}.delta"), "delta": delta, "elapsed_ms": frame
                }), true)).await.unwrap();
            }
            let mut originals = Vec::new();
            loop {
                let CloudEvent::LiveTranslation {
                    snapshot,
                    completed,
                    translations,
                    ..
                } = received.recv().await.unwrap()
                else {
                    panic!()
                };
                originals.extend(completed);
                assert!(translations.is_empty());
                if snapshot.translation == "你好最近怎么样" {
                    break;
                }
            }
            // Display does not depend on punctuation, source silence, a key or model completion.
            stop.send(true).unwrap();
            let close = server.next().await.unwrap().unwrap();
            assert!(close.to_text().unwrap().contains("session.close"));
            server
                .send(json_frame(
                    serde_json::json!({"type":"session.closed"}),
                    false,
                ))
                .await
                .unwrap();
            task.await.unwrap();
            let mut updates = Vec::new();
            while let Ok(CloudEvent::LiveTranslation {
                completed,
                translations,
                ..
            }) = received.try_recv()
            {
                originals.extend(completed);
                updates.extend(translations.into_iter().filter(|update| !update.pending));
            }
            assert_eq!(originals.len(), 1);
            assert_eq!(originals[0].transcript.text, "Hello. How are you?");
            assert_eq!(updates.len(), 1);
            assert_eq!(updates[0].transcript.translation, "你好最近怎么样");
        };
        tokio::time::timeout(Duration::from_secs(4), exchange)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn openai_translation_sends_queued_audio_before_close_and_flushes_tail_once() {
        use base64::Engine as _;
        for binary in [false, true] {
            let (mut client, mut server) = socket_pair().await;
            let (audio_tx, audio_rx) = mpsc::channel(4);
            let (event_tx, event_rx) = mpsc::channel(1);
            let (stop_tx, stop_rx) = watch::channel(false);
            for size in [1600, 1600, 1600, 100] {
                audio_tx
                    .send(StreamingInput::Audio(std::sync::Arc::new(vec![0.0; size])))
                    .await
                    .unwrap();
            }
            let task = tokio::spawn(async move {
                let mut audio_rx = audio_rx;
                let mut stop_rx = stop_rx;
                run_session(
                    Provider::OpenAiLiveTranslate,
                    &translation_config(),
                    &mut client,
                    None,
                    &mut audio_rx,
                    &event_tx,
                    &mut stop_rx,
                )
                .await
                .unwrap();
            });
            let session = StreamingSession {
                audio: audio_tx,
                events: event_rx,
                stop: stop_tx,
                task,
                segmentation_mode: SegmentationMode::Continuous,
            };
            let exchange = async {
                let (events, ()) = tokio::join!(session.stop_and_drain(), async {
                    for size in [3200, 1700] {
                        let message = server.next().await.unwrap().unwrap();
                        let value: Value =
                            serde_json::from_str(message.to_text().unwrap()).unwrap();
                        assert_eq!(value["type"], "session.input_audio_buffer.append");
                        let bytes = base64::engine::general_purpose::STANDARD
                            .decode(value["audio"].as_str().unwrap())
                            .unwrap();
                        assert_eq!(bytes, vec![0; size * 3]);
                    }
                    let close = server.next().await.unwrap().unwrap();
                    let close: Value = serde_json::from_str(close.to_text().unwrap()).unwrap();
                    assert_eq!(close["type"], "session.close");
                    server.send(Message::Ping(vec![1].into())).await.unwrap();
                    for (kind, delta, frame) in [
                        ("input_transcript", "Hello.", 200),
                        ("output_audio", "AA==", 400),
                        ("output_transcript", "你好。", 400),
                        ("input_transcript", " Tail", 1000),
                        ("output_transcript", "尾句", 1200),
                    ] {
                        server.send(json_frame(serde_json::json!({"type": format!("session.{kind}.delta"), "delta": delta, "elapsed_ms": frame}), binary)).await.unwrap();
                    }
                    server
                        .send(json_frame(
                            serde_json::json!({"type":"session.closed"}),
                            binary,
                        ))
                        .await
                        .unwrap();
                    while let Some(Ok(message)) = server.next().await {
                        match message {
                            Message::Close(_) => break,
                            Message::Pong(_) => {}
                            other => {
                                panic!("unexpected client message after session.close: {other:?}")
                            }
                        }
                    }
                });
                let mut results = Vec::new();
                let mut updates = Vec::new();
                for event in events {
                    let CloudEvent::LiveTranslation {
                        completed,
                        translations,
                        ..
                    } = event
                    else {
                        panic!()
                    };
                    results.extend(completed);
                    updates.extend(translations.into_iter().filter(|update| !update.pending));
                }
                assert_eq!(results.len(), 1);
                assert_eq!(results[0].transcript.text, "Hello. Tail");
                assert_eq!(updates.len(), 1);
                assert_eq!(updates[0].transcript.translation, "你好。尾句");
                assert_eq!(
                    updates[0].source_utterance_ids,
                    results
                        .iter()
                        .map(|r| r.transcript.utterance_id.clone())
                        .collect::<Vec<_>>()
                );
            };
            tokio::time::timeout(Duration::from_secs(2), exchange)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn openai_translation_incomplete_drain_preserves_received_native_text() {
        for disconnect in [false, true] {
            let (mut client, mut server) = socket_pair().await;
            let config = translation_config();
            let mut state = NormalizationState::default();
            Provider::OpenAiLiveTranslate
                .normalize_event(
                    &config,
                    &serde_json::json!({"type":"session.input_transcript.delta","delta":"pending"}),
                    &mut state,
                )
                .unwrap();
            let (events, mut received) = mpsc::channel(4);
            let (result, ()) = tokio::join!(
                finish(
                    Provider::OpenAiLiveTranslate,
                    &mut client,
                    &config,
                    None,
                    &mut state,
                    &events,
                    true
                ),
                async {
                    server.next().await.unwrap().unwrap();
                    server.send(json_frame(serde_json::json!({"type":"session.output_transcript.delta","delta":"未完成"}), false)).await.unwrap();
                    if disconnect {
                        server.close(None).await.unwrap();
                    } else {
                        while let Some(Ok(message)) = server.next().await {
                            if matches!(message, Message::Close(_)) {
                                break;
                            }
                        }
                    }
                }
            );
            assert!(result.is_err());
            if !disconnect {
                assert!(result.unwrap_err().contains("Timed out"));
            }
            let mut originals = Vec::new();
            let mut updates = Vec::new();
            while let Ok(event) = received.try_recv() {
                let CloudEvent::LiveTranslation {
                    completed,
                    translations,
                    ..
                } = event
                else {
                    panic!()
                };
                originals.extend(completed);
                updates.extend(translations);
            }
            assert_eq!(originals.len(), 1);
            assert_eq!(originals[0].transcript.text, "pending");
            assert_eq!(updates[0].transcript.translation, "未完成");
            // A new session has no source text to pair with an old translation.
            let mut reconnected = NormalizationState::default();
            Provider::OpenAiLiveTranslate
                .normalize_event(
                    &config,
                    &serde_json::json!({"type":"session.output_transcript.delta","delta":"stale"}),
                    &mut reconnected,
                )
                .unwrap();
            if let Some(CloudEvent::LiveTranslation {
                completed,
                translations,
                ..
            }) = Provider::OpenAiLiveTranslate.finish_translation(&config, &mut reconnected)
            {
                assert!(completed.is_empty() && translations.is_empty());
            }
            assert!(
                Provider::OpenAiLiveTranslate
                    .finish_translation(&config, &mut reconnected)
                    .is_none()
            );
        }
    }

    #[tokio::test]
    async fn qwen_close_drains_late_speaker_translation_after_finish() {
        let (mut client, mut server) = socket_pair().await;
        let mut config = translation_config();
        config.backend = crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into();
        let mut state = NormalizationState::default();
        let (events, mut received) = mpsc::channel(16);
        let (result, ()) = tokio::join!(
            finish(
                Provider::QwenLiveTranslate,
                &mut client,
                &config,
                None,
                &mut state,
                &events,
                true
            ),
            async {
                let Message::Text(message) = server.next().await.unwrap().unwrap() else {
                    panic!()
                };
                let value: Value = serde_json::from_str(&message).unwrap();
                assert_eq!(value["type"], "session.finish");
                // Real Qwen responses can keep arriving beyond the former
                // five-second total deadline after input has finished.
                tokio::time::sleep(Duration::from_secs(6)).await;
                for value in [
                    serde_json::json!({"type":"input_audio_buffer.speech_started","item_id":"source","speaker_id":1}),
                    serde_json::json!({"type":"conversation.item.created","previous_item_id":"source","item":{"id":"target","role":"assistant"}}),
                    serde_json::json!({"type":"conversation.item.input_audio_transcription.completed","item_id":"source","transcript":"Hello."}),
                    serde_json::json!({"type":"response.done","response":{"id":"response","status":"completed","output":[{"id":"target","content":[{"text":"你好。"}]}]}}),
                    serde_json::json!({"type":"session.finished"}),
                ] {
                    server.send(json_frame(value, false)).await.unwrap();
                }
                while let Some(Ok(message)) = server.next().await {
                    if matches!(message, Message::Close(_)) {
                        break;
                    }
                }
            }
        );
        assert!(result.is_ok(), "{result:?}");
        let (mut originals, mut translations) = (Vec::new(), Vec::new());
        while let Ok(CloudEvent::LiveTranslation {
            completed,
            translations: done,
            ..
        }) = received.try_recv()
        {
            originals.extend(completed);
            translations.extend(done);
        }
        assert_eq!(originals.len(), 1);
        assert_eq!(translations.len(), 1);
        assert_eq!(translations[0].transcript.translation, "你好。");
        assert_eq!(
            translations[0].transcript.speaker.as_ref().unwrap().index,
            0
        );
    }

    #[tokio::test]
    async fn abrupt_translation_disconnect_preserves_buffered_source_and_target() {
        let (mut client, mut server) = socket_pair().await;
        let (_audio_tx, mut audio_rx) = mpsc::channel(1);
        let (_stop_tx, mut stop_rx) = watch::channel(false);
        let (events, mut received) = mpsc::channel(8);
        let task = tokio::spawn(async move {
            run_session(
                Provider::OpenAiLiveTranslate,
                &translation_config(),
                &mut client,
                None,
                &mut audio_rx,
                &events,
                &mut stop_rx,
            )
            .await
        });
        for (kind, delta) in [("input", "Original tail"), ("output", "译文尾部")] {
            server.send(json_frame(serde_json::json!({"type":format!("session.{kind}_transcript.delta"),"delta":delta}),false)).await.unwrap();
        }
        server.close(None).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
        let mut originals = Vec::new();
        let mut updates = Vec::new();
        while let Some(CloudEvent::LiveTranslation {
            completed,
            translations,
            ..
        }) = received.recv().await
        {
            originals.extend(completed);
            updates.extend(translations);
        }
        assert_eq!(originals.len(), 1);
        assert_eq!(originals[0].transcript.text, "Original tail");
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].transcript.translation, "译文尾部");
    }

    #[tokio::test]
    async fn stop_drains_a_full_event_channel_before_joining() {
        let (audio, _audio_rx) = mpsc::channel(1);
        let (event_tx, events) = mpsc::channel(1);
        let (stop, mut stop_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            stop_rx.changed().await.unwrap();
            for index in 0..64 {
                event_tx
                    .send(CloudEvent::Partial {
                        utterance_id: index.to_string(),
                        text: "tail".into(),
                        language: None,
                    })
                    .await
                    .unwrap();
            }
        });
        let session = StreamingSession {
            audio,
            events,
            stop,
            task,
            segmentation_mode: SegmentationMode::Continuous,
        };
        let drained = tokio::time::timeout(Duration::from_secs(2), session.stop_and_drain())
            .await
            .unwrap();
        assert_eq!(drained.len(), 64);
    }

    #[tokio::test]
    async fn stopping_before_speech_sends_no_audio_for_either_live_translator() {
        for provider in [Provider::OpenAiLiveTranslate, Provider::GeminiLiveTranslate] {
            let (mut client, mut server) = socket_pair().await;
            let mut config = translation_config();
            if provider.uses_padded_silence_finish() {
                config.backend = providers::SERVICE_GEMINI_LIVE_TRANSLATE.into();
            }
            let (_audio_tx, mut audio_rx) = mpsc::channel(4);
            let (stop_tx, mut stop_rx) = watch::channel(false);
            stop_tx.send(true).unwrap();
            let (events, _) = mpsc::channel(4);
            let task = tokio::spawn(async move {
                run_session(
                    provider,
                    &config,
                    &mut client,
                    None,
                    &mut audio_rx,
                    &events,
                    &mut stop_rx,
                )
                .await
            });
            let message = tokio::time::timeout(Duration::from_secs(1), server.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            if provider == Provider::OpenAiLiveTranslate {
                assert_eq!(value["type"], "session.close");
                server
                    .send(json_frame(
                        serde_json::json!({"type":"session.closed"}),
                        false,
                    ))
                    .await
                    .unwrap();
            } else {
                assert_eq!(
                    value.pointer("/realtimeInput/audioStreamEnd"),
                    Some(&Value::Bool(true))
                );
                server.close(None).await.unwrap();
            }
            tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .unwrap();
        }
    }

    #[tokio::test]
    async fn gemini_translation_drains_audio_and_pads_before_ending_the_stream() {
        use base64::Engine as _;
        for explicit_stop in [false, true] {
            let (mut client, mut server) = socket_pair().await;
            let mut config = translation_config();
            config.backend = providers::SERVICE_GEMINI_LIVE_TRANSLATE.into();
            let (audio_tx, mut audio_rx) = mpsc::channel(4);
            for size in [1700, 3200] {
                audio_tx
                    .send(StreamingInput::Audio(std::sync::Arc::new(vec![0.5; size])))
                    .await
                    .unwrap();
            }
            let (stop_tx, mut stop_rx) = watch::channel(false);
            if explicit_stop {
                stop_tx.send(true).unwrap();
            } else {
                drop(audio_tx);
            }
            let (events, mut received) = mpsc::channel(16);
            let task = tokio::spawn(async move {
                run_session(
                    Provider::GeminiLiveTranslate,
                    &config,
                    &mut client,
                    None,
                    &mut audio_rx,
                    &events,
                    &mut stop_rx,
                )
                .await
            });
            let exchange = async {
                let mut speech_samples = 0;
                let mut silent_packets = 0;
                let mut silence_started = None;
                loop {
                    let message = server.next().await.unwrap().unwrap();
                    let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                    if value.pointer("/realtimeInput/audioStreamEnd") == Some(&Value::Bool(true)) {
                        break;
                    }
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(
                            value
                                .pointer("/realtimeInput/audio/data")
                                .unwrap()
                                .as_str()
                                .unwrap(),
                        )
                        .unwrap();
                    assert_eq!(
                        value.pointer("/realtimeInput/audio/mimeType").unwrap(),
                        "audio/pcm;rate=16000"
                    );
                    if bytes.iter().all(|byte| *byte == 0) {
                        assert_eq!(speech_samples, 4900);
                        assert_eq!(bytes.len(), 3200);
                        silent_packets += 1;
                        silence_started.get_or_insert(tokio::time::Instant::now());
                        if silent_packets == 1 {
                            server
                                .send(json_frame(
                                    serde_json::json!({"serverContent": {
                                        "inputTranscription": {"text":"The train leaves at "},
                                        "outputTranscription": {"text":"火车"}
                                    }}),
                                    true,
                                ))
                                .await
                                .unwrap();
                        }
                    } else {
                        assert_eq!(silent_packets, 0);
                        speech_samples += bytes.len() / 2;
                    }
                }
                assert!((5..=25).contains(&silent_packets));
                assert!(silence_started.unwrap().elapsed() >= Duration::from_millis(450));
                // Empty transcript events during silence are not sentence boundaries.
                server
                    .send(json_frame(
                        serde_json::json!({"serverContent": {
                            "inputTranscription": {"languageCode":"en"},
                            "outputTranscription": {"languageCode":"zh"}
                        }}),
                        true,
                    ))
                    .await
                    .unwrap();
                server
                    .send(json_frame(
                        serde_json::json!({"serverContent": {
                            "inputTranscription": {"text":"seven."},
                            "outputTranscription": {"text":"七点出发。"}
                        }}),
                        true,
                    ))
                    .await
                    .unwrap();
                server.close(None).await.unwrap();
                task.await.unwrap().unwrap();
                let mut originals = Vec::new();
                let mut translations = Vec::new();
                while let Some(CloudEvent::LiveTranslation {
                    completed,
                    translations: updates,
                    ..
                }) = received.recv().await
                {
                    originals.extend(completed);
                    translations.extend(updates.into_iter().filter(|update| !update.pending));
                }
                assert_eq!(originals.len(), 1);
                assert_eq!(originals[0].transcript.text, "The train leaves at seven.");
                assert_eq!(translations.len(), 1);
                assert_eq!(translations[0].transcript.translation, "火车七点出发。");
                assert_eq!(
                    originals[0].transcript.utterance_id,
                    translations[0].transcript.utterance_id
                );
            };
            tokio::time::timeout(Duration::from_secs(3), exchange)
                .await
                .unwrap();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn gemini_go_away_schedules_graceful_resumption_handoff_with_handle() {
        let (mut client, mut server) = socket_pair().await;
        let (_audio_tx, mut audio_rx) = mpsc::channel(2);
        let (_stop_tx, mut stop_rx) = watch::channel(false);
        let (events, _received) = mpsc::channel(4);
        let mut captured_handle = None;
        let task = tokio::spawn(async move {
            let mut config = translation_config();
            config.backend = providers::SERVICE_GEMINI_LIVE_TRANSLATE.into();
            let result = run_session_buffered(
                Provider::GeminiLiveTranslate,
                &config,
                &mut client,
                None,
                &mut audio_rx,
                &events,
                &mut stop_rx,
                &mut VecDeque::new(),
                None,
                Some(&mut captured_handle),
            )
            .await;
            (result, captured_handle)
        });
        server
            .send(json_frame(
                serde_json::json!({
                    "sessionResumptionUpdate": { "resumable": true, "newHandle": "handle-v4" }
                }),
                false,
            ))
            .await
            .unwrap();
        server
            .send(json_frame(
                serde_json::json!({ "goAway": { "timeLeft": "30s" } }),
                false,
            ))
            .await
            .unwrap();
        tokio::time::advance(Duration::from_millis(600)).await;
        let end_msg = server.next().await.unwrap().unwrap();
        let end_val: Value = serde_json::from_str(end_msg.to_text().unwrap()).unwrap();
        assert_eq!(
            end_val.pointer("/realtimeInput/audioStreamEnd"),
            Some(&Value::Bool(true))
        );
        server.close(None).await.unwrap();
        let (result, handle) = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(result, Ok(SessionEnd::ResumeHandoff)));
        assert_eq!(handle.as_deref(), Some("handle-v4"));
    }

    #[tokio::test]
    async fn gemini_initializes_with_text_and_binary_confirmation() {
        for binary in [false, true] {
            let (mut client, mut server) = socket_pair().await;
            let config = AsrConfig::default();
            let update = Provider::Gemini.start_message(&config, 0.4, None).unwrap();
            let exchange = async {
                tokio::join!(
                    initialize_socket(Provider::Gemini, &mut client, update),
                    async {
                        assert!(matches!(server.next().await, Some(Ok(Message::Text(_)))));
                        server.send(Message::Ping(vec![1].into())).await.unwrap();
                        server
                            .send(json_frame(serde_json::json!({"setupComplete":{}}), binary))
                            .await
                            .unwrap();
                    }
                )
                .0
                .unwrap();
            };
            tokio::time::timeout(Duration::from_secs(2), exchange)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn gemini_streams_binary_transcripts_and_drains_the_last_sentence() {
        for binary in [false, true] {
            let (mut client, mut server) = socket_pair().await;
            let config = AsrConfig::default();
            let (audio_tx, mut audio_rx) = mpsc::channel(1);
            let (event_tx, mut event_rx) = mpsc::channel(4);
            let (stop_tx, mut stop_rx) = watch::channel(false);
            let (audio_seen_tx, audio_seen_rx) = oneshot::channel();
            let task = tokio::spawn(async move {
                run_session(
                    Provider::Gemini,
                    &config,
                    &mut client,
                    None,
                    &mut audio_rx,
                    &event_tx,
                    &mut stop_rx,
                )
                .await
            });
            let server_task = tokio::spawn(async move {
                server.send(json_frame(serde_json::json!({"serverContent":{"interimInputTranscription":{"text":"hello"}}}), binary)).await.unwrap();
                let audio = server.next().await.unwrap().unwrap();
                assert!(audio.to_text().unwrap().contains("audio/pcm"));
                audio_seen_tx.send(()).unwrap();
                let commit = server.next().await.unwrap().unwrap();
                assert!(commit.to_text().unwrap().contains("audioStreamEnd"));
                server.send(Message::Ping(vec![2].into())).await.unwrap();
                server.send(json_frame(serde_json::json!({"serverContent":{"inputTranscription":{"text":"hello world"}}}), binary)).await.unwrap();
                server.close(None).await.unwrap();
            });
            let exchange = async {
                let partial_id = match event_rx.recv().await.unwrap() {
                    CloudEvent::Partial {
                        utterance_id, text, ..
                    } => {
                        assert_eq!(text, "hello");
                        utterance_id
                    }
                    other => panic!("unexpected event: {other:?}"),
                };
                audio_tx
                    .send(StreamingInput::Audio(std::sync::Arc::new(
                        vec![0.0; AUDIO_PACKET_SAMPLES],
                    )))
                    .await
                    .unwrap();
                audio_seen_rx.await.unwrap();
                stop_tx.send(true).unwrap();
                task.await.unwrap().unwrap();
                assert!(
                    matches!(event_rx.recv().await, Some(CloudEvent::Final { utterance_id, text, .. })
                    if utterance_id == partial_id && text == "hello world")
                );
                server_task.await.unwrap();
            };
            tokio::time::timeout(Duration::from_secs(2), exchange)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn cloud_initialization_reports_binary_errors_and_close_reasons() {
        use tokio_tungstenite::tungstenite::{
            protocol::CloseFrame, protocol::frame::coding::CloseCode,
        };
        for (frame, expected) in [
            (
                json_frame(
                    serde_json::json!({"error":{"message":"Model unavailable"}}),
                    true,
                ),
                "Model unavailable",
            ),
            (
                Message::Close(Some(CloseFrame {
                    code: CloseCode::Policy,
                    reason: "Permission denied".into(),
                })),
                "1008 Permission denied",
            ),
            (Message::Binary(vec![0xff].into()), "invalid JSON"),
        ] {
            let (mut client, mut server) = socket_pair().await;
            let exchange = async {
                let (result, ()) = tokio::join!(
                    initialize_socket(
                        Provider::Gemini,
                        &mut client,
                        serde_json::json!({"setup":{}})
                    ),
                    async {
                        server.next().await.unwrap().unwrap();
                        server.send(frame).await.unwrap();
                    }
                );
                assert!(result.unwrap_err().contains(expected));
            };
            tokio::time::timeout(Duration::from_secs(2), exchange)
                .await
                .unwrap();
        }
    }

    fn normalize(
        config: &AsrConfig,
        message: &str,
        state: &mut NormalizationState,
    ) -> Result<Option<CloudEvent>, String> {
        normalize_event(Provider::from_config(config)?, config, message, state)
    }

    fn asr_profile(provider: &str) -> ApiProfile {
        ApiProfile {
            id: "profile".into(),
            name: "Test".into(),
            provider: provider.into(),
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..ApiProfile::default()
        }
    }

    #[test]
    fn active_profile_must_own_the_selected_service() {
        let mut config = AsrConfig {
            backend: SERVICE_QWEN_REALTIME.into(),
            active_profile_id: Some("profile".into()),
            api_profiles: vec![asr_profile(ALIBABA_PROVIDER)],
            ..AsrConfig::default()
        };
        assert_eq!(active_profile(&config).unwrap().id, "profile");

        config.api_profiles[0].provider = OPENAI_PROVIDER.into();
        assert!(active_profile(&config).is_err());
    }

    #[test]
    fn explicit_test_service_selects_any_compatible_realtime_service() {
        let alibaba = asr_profile(ALIBABA_PROVIDER);
        assert_eq!(
            resolve_test_service(
                &alibaba,
                SERVICE_QWEN_REALTIME,
                Some(SERVICE_FUN_ASR_REALTIME)
            )
            .unwrap(),
            SERVICE_FUN_ASR_REALTIME
        );
        assert_eq!(
            resolve_test_service(
                &alibaba,
                SERVICE_FUN_ASR_REALTIME,
                Some(SERVICE_QWEN_REALTIME)
            )
            .unwrap(),
            SERVICE_QWEN_REALTIME
        );

        let openai = asr_profile(OPENAI_PROVIDER);
        assert_eq!(
            resolve_test_service(
                &openai,
                crate::config::QWEN_MANAGED_BACKEND,
                Some(SERVICE_OPENAI_REALTIME)
            )
            .unwrap(),
            SERVICE_OPENAI_REALTIME
        );
        assert!(
            resolve_test_service(
                &alibaba,
                SERVICE_QWEN_REALTIME,
                Some(SERVICE_OPENAI_REALTIME)
            )
            .is_err()
        );
        assert!(
            resolve_test_service(
                &openai,
                SERVICE_OPENAI_REALTIME,
                Some(SERVICE_FUN_ASR_REALTIME)
            )
            .is_err()
        );
        assert!(Provider::from_service(providers::SERVICE_GROQ_TRANSCRIPTION).is_err());
    }

    #[test]
    fn test_service_falls_back_to_a_realtime_service_on_the_profile() {
        let alibaba = asr_profile(ALIBABA_PROVIDER);
        assert_eq!(
            resolve_test_service(&alibaba, SERVICE_FUN_ASR_REALTIME, None).unwrap(),
            SERVICE_FUN_ASR_REALTIME
        );
        assert_eq!(
            resolve_test_service(&alibaba, SERVICE_OPENAI_REALTIME, None).unwrap(),
            SERVICE_QWEN_REALTIME
        );

        let openai = asr_profile(OPENAI_PROVIDER);
        assert_eq!(
            resolve_test_service(&openai, SERVICE_QWEN_REALTIME, None).unwrap(),
            SERVICE_OPENAI_REALTIME
        );
    }

    #[test]
    fn openai_deltas_are_accumulated_and_completed() {
        let config = AsrConfig {
            backend: "openai_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let first = normalize(&config, r#"{"type":"conversation.item.input_audio_transcription.delta","item_id":"a","delta":"hel"}"#, &mut state).unwrap();
        let second = normalize(&config, r#"{"type":"conversation.item.input_audio_transcription.delta","item_id":"a","delta":"lo"}"#, &mut state).unwrap();
        let final_event = normalize(&config, r#"{"type":"conversation.item.input_audio_transcription.completed","item_id":"a","transcript":"hello"}"#, &mut state).unwrap();
        assert!(matches!(first, Some(CloudEvent::Partial { text, .. }) if text == "hel"));
        assert!(matches!(second, Some(CloudEvent::Partial { text, .. }) if text == "hello"));
        assert!(matches!(final_event, Some(CloudEvent::Final { text, .. }) if text == "hello"));
        assert!(state.transcripts.is_empty());
    }

    #[test]
    fn protocol_event_ids_do_not_split_one_utterance() {
        let config = AsrConfig {
            backend: "openai_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let partial = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.delta","event_id":"event-1","delta":"hello"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();
        let final_event = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.completed","event_id":"event-2","transcript":"hello"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();

        let CloudEvent::Partial {
            utterance_id: partial_id,
            ..
        } = partial
        else {
            panic!("expected partial");
        };
        let CloudEvent::Final {
            utterance_id: final_id,
            ..
        } = final_event
        else {
            panic!("expected final");
        };
        assert_eq!(partial_id, final_id);
        assert_ne!(partial_id, "event-1");
        assert_ne!(final_id, "event-2");
    }

    #[test]
    fn snapshot_partial_id_is_reused_when_final_omits_it() {
        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let partial = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.text","item_id":"item-1","text":"hello"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();
        let final_event = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.completed","event_id":"event-2","transcript":"hello"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();

        let CloudEvent::Partial {
            utterance_id: partial_id,
            ..
        } = partial
        else {
            panic!("expected partial");
        };
        let CloudEvent::Final {
            utterance_id: final_id,
            ..
        } = final_event
        else {
            panic!("expected final");
        };
        assert_eq!(partial_id, "item-1");
        assert_eq!(partial_id, final_id);
    }

    #[test]
    fn fallback_ids_rotate_after_final() {
        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let first = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.text","text":"first"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();
        let first_final = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.completed","transcript":"first"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();
        let second = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.text","text":"second"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();

        let CloudEvent::Partial {
            utterance_id: first_id,
            ..
        } = first
        else {
            panic!("expected first partial");
        };
        let CloudEvent::Final {
            utterance_id: final_id,
            ..
        } = first_final
        else {
            panic!("expected first final");
        };
        let CloudEvent::Partial {
            utterance_id: second_id,
            ..
        } = second
        else {
            panic!("expected second partial");
        };
        assert_eq!(first_id, final_id);
        assert_ne!(first_id, second_id);
    }

    #[test]
    fn explicit_final_ids_take_priority_over_an_active_fallback() {
        let config = AsrConfig {
            backend: "openai_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.delta","delta":"first"}"#,
            &mut state,
        )
        .unwrap();
        normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.delta","item_id":"item-2","delta":"second"}"#,
            &mut state,
        )
        .unwrap();
        let final_event = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.completed","item_id":"item-2","transcript":"second"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();

        assert!(matches!(
            final_event,
            CloudEvent::Final { utterance_id, .. } if utterance_id == "item-2"
        ));
    }

    #[test]
    fn explicit_failure_ids_take_priority_over_an_active_fallback() {
        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.delta","delta":"first"}"#,
            &mut state,
        )
        .unwrap();
        let failure = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.failed","item_id":"item-2","message":"failed"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();

        assert!(matches!(
            failure,
            CloudEvent::Failed {
                utterance_id: Some(utterance_id),
                ..
            } if utterance_id == "item-2"
        ));
    }

    #[test]
    fn cloud_failures_keep_the_active_fallback_id() {
        let config = AsrConfig {
            backend: "openai_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let partial = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.delta","delta":"hello"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();
        let failure = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.failed","event_id":"failure-event","message":"failed"}"#,
            &mut state,
        )
        .unwrap()
        .unwrap();

        let CloudEvent::Partial { utterance_id, .. } = partial else {
            panic!("expected partial");
        };
        assert!(matches!(
            failure,
            CloudEvent::Failed {
                utterance_id: Some(failed_id),
                ..
            } if failed_id == utterance_id
        ));
    }

    #[test]
    fn cloud_transcripts_reject_too_many_active_ids() {
        let config = AsrConfig {
            backend: "openai_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        for index in 0..provider::MAX_ACTIVE_TRANSCRIPTS {
            let message = serde_json::json!({
                "type": "conversation.item.input_audio_transcription.delta",
                "item_id": format!("item-{index}"),
                "delta": "a",
            })
            .to_string();
            normalize(&config, &message, &mut state).unwrap();
        }
        let overflow = serde_json::json!({
            "type": "conversation.item.input_audio_transcription.delta",
            "item_id": "overflow",
            "delta": "a",
        })
        .to_string();
        assert_eq!(
            normalize(&config, &overflow, &mut state).unwrap_err(),
            "Cloud recognition exceeded the active transcript limit"
        );
    }

    #[test]
    fn cloud_transcripts_reject_oversized_delta() {
        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let message = serde_json::json!({
            "type": "conversation.item.input_audio_transcription.delta",
            "item_id": "a",
            "delta": "a".repeat(provider::MAX_TRANSCRIPT_BYTES + 1),
        })
        .to_string();
        assert_eq!(
            normalize(&config, &message, &mut state).unwrap_err(),
            "Cloud recognition transcript exceeded 65536 bytes"
        );
        assert!(!state.transcripts.contains_key("a"));
    }

    #[test]
    fn audio_buffer_flushes_the_final_partial_packet() {
        let mut buffer = Vec::new();
        let mut sent_samples = 0;
        for _ in 0..13 {
            buffer.extend(vec![0.0; 512]);
            while let Some(packet) = take_audio_packet(&mut buffer, AUDIO_PACKET_SAMPLES) {
                assert_eq!(packet.len(), 1600);
                sent_samples += packet.len();
            }
        }

        assert_eq!(sent_samples, 6400);
        assert_eq!(buffer.len(), 256);
        let final_packet = take_buffered_audio(&mut buffer).unwrap();
        assert_eq!(final_packet.len(), 256);
        assert!(buffer.is_empty());
        assert_eq!(sent_samples + final_packet.len(), 6656);
    }

    #[test]
    fn empty_audio_buffer_does_not_create_a_packet() {
        assert!(take_buffered_audio(&mut Vec::new()).is_none());
    }

    #[test]
    fn resampler_produces_24khz_length() {
        assert_eq!(resample_16k_to_24k(&vec![0.0; 1600]).len(), 2400);
    }

    #[test]
    fn qwen_partial_combines_stable_and_draft_text() {
        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let event = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.text","item_id":"a","text":"hello ","stash":"world","language":"en"}"#,
            &mut state,
        )
        .unwrap();
        assert!(matches!(event, Some(CloudEvent::Partial { text, .. }) if text == "hello world"));
    }

    #[test]
    fn token_plan_transcription_delta_combines_text_and_stash() {
        let config = AsrConfig {
            backend: SERVICE_TOKEN_PLAN_REALTIME.into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let event = normalize(
            &config,
            r#"{"type":"conversation.item.input_audio_transcription.delta","item_id":"a","text":"hello ","stash":"world"}"#,
            &mut state,
        )
        .unwrap();
        assert!(matches!(event, Some(CloudEvent::Partial { text, .. }) if text == "hello world"));
    }

    fn message_json(message: Message) -> Value {
        let Message::Text(text) = message else {
            panic!("expected a text message");
        };
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn session_updates_use_local_commit_when_supported() {
        let mut qwen = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        qwen.preferred_languages.clear();
        qwen.service_settings
            .get_mut(SERVICE_QWEN_REALTIME)
            .unwrap()
            .context = "VRChat, VRCX".into();
        let qwen_update = session_update(&qwen, 0.7);
        assert_eq!(qwen_update["session"]["sample_rate"], 16_000);
        assert!(qwen_update["session"]["turn_detection"].is_null());
        assert!(
            qwen_update["session"]["input_audio_transcription"]
                .get("language")
                .is_none()
        );
        assert_eq!(
            qwen_update["session"]["input_audio_transcription"]["corpus"]["text"],
            "VRChat, VRCX"
        );

        let mut openai = AsrConfig {
            backend: "openai_realtime".into(),
            ..AsrConfig::default()
        };
        openai
            .service_settings
            .get_mut(SERVICE_OPENAI_REALTIME)
            .unwrap()
            .model = "gpt-custom-transcribe".into();
        let openai_update = session_update(&openai, 0.4);
        assert_eq!(
            openai_update["session"]["audio"]["input"]["format"]["rate"],
            24_000
        );
        assert_eq!(
            openai_update["session"]["audio"]["input"]["transcription"]["model"],
            "gpt-custom-transcribe"
        );
        assert!(openai_update["session"]["audio"]["input"]["turn_detection"].is_null());
    }

    #[test]
    fn fixed_language_is_forwarded_to_cloud_providers() {
        let qwen = AsrConfig {
            backend: "qwen_realtime".into(),
            preferred_languages: vec!["ja".into(), "zh".into()],
            ..AsrConfig::default()
        };
        assert_eq!(
            session_update(&qwen, 0.7)["session"]["input_audio_transcription"]["language"],
            "ja"
        );

        let openai = AsrConfig {
            backend: "openai_realtime".into(),
            preferred_languages: vec!["yue".into(), "en".into()],
            ..AsrConfig::default()
        };
        assert_eq!(
            session_update(&openai, 0.4)["session"]["audio"]["input"]["transcription"]["language"],
            "zh"
        );

        let fun_asr = AsrConfig {
            backend: "fun_asr_realtime".into(),
            preferred_languages: vec!["ja".into(), "zh".into()],
            ..AsrConfig::default()
        };
        assert_eq!(
            fun_run_task(&fun_asr, 0.4, "task-id")["payload"]["parameters"]["language_hints"],
            serde_json::json!(["ja", "zh"])
        );
    }

    #[test]
    fn providers_expose_their_segmentation_capabilities() {
        assert_eq!(
            Provider::Qwen.segmentation_mode(),
            SegmentationMode::LocalCommit
        );
        assert_eq!(
            Provider::OpenAi.segmentation_mode(),
            SegmentationMode::LocalCommit
        );
        assert_eq!(
            Provider::TokenPlan.segmentation_mode(),
            SegmentationMode::LocalCommit
        );
        assert_eq!(
            Provider::FunAsr.segmentation_mode(),
            SegmentationMode::ServerVad
        );

        assert_eq!(
            message_json(Provider::Qwen.commit_message().unwrap())["type"],
            "input_audio_buffer.commit"
        );
        assert_eq!(
            message_json(Provider::OpenAi.commit_message().unwrap())["type"],
            "input_audio_buffer.commit"
        );
        assert!(Provider::FunAsr.commit_message().is_none());
    }

    #[test]
    fn qwen_request_uses_workspace_endpoint_and_realtime_headers() {
        let mut config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        config
            .service_settings
            .get_mut(SERVICE_QWEN_REALTIME)
            .unwrap()
            .model = "qwen-custom-realtime".into();
        let profile = ApiProfile {
            id: "profile".into(),
            name: "Test".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("china_beijing".into()),
            workspace_id: Some("ws-example".into()),
            base_url: None,
            ..ApiProfile::default()
        };
        let request = build_request(&config, &profile, "sk-test").unwrap();
        assert_eq!(
            request.uri().to_string(),
            "wss://ws-example.cn-beijing.maas.aliyuncs.com/api-ws/v1/realtime?model=qwen-custom-realtime"
        );
        assert_eq!(request.headers()["Authorization"], "Bearer sk-test");
        assert_eq!(request.headers()["OpenAI-Beta"], "realtime=v1");
    }

    #[test]
    fn qwen_request_rejects_missing_workspace() {
        let config = AsrConfig {
            backend: "qwen_realtime".into(),
            ..AsrConfig::default()
        };
        let profile = ApiProfile {
            id: "profile".into(),
            name: "Test".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("china_beijing".into()),
            workspace_id: Some(String::new()),
            base_url: None,
            ..ApiProfile::default()
        };
        assert_eq!(
            build_request(&config, &profile, "sk-test").unwrap_err(),
            "Alibaba Cloud Workspace ID is not configured"
        );
    }

    #[test]
    fn token_plan_request_uses_realtime_endpoint_without_workspace() {
        let config = AsrConfig {
            backend: SERVICE_TOKEN_PLAN_REALTIME.into(),
            ..AsrConfig::default()
        };
        let profile = ApiProfile {
            id: "token-plan".into(),
            name: "Token Plan".into(),
            provider: ALIBABA_TOKEN_PLAN_PROVIDER.into(),
            ..ApiProfile::default()
        };
        let request = build_request(&config, &profile, "sk-sp-test").unwrap();
        assert_eq!(
            request.uri().to_string(),
            "wss://token-plan.cn-beijing.maas.aliyuncs.com/api-ws/v1/realtime?model=qwen-audio-3.0-realtime-plus"
        );
        assert_eq!(request.headers()["Authorization"], "Bearer sk-sp-test");
        assert!(!request.headers().contains_key("OpenAI-Beta"));

        let update = session_update(&config, 0.4);
        assert_eq!(update["session"]["modalities"][0], "text");
        assert_eq!(update["session"]["input_audio_format"], "pcm");
        assert!(update["session"]["turn_detection"].is_null());
    }

    #[test]
    fn fun_asr_request_uses_inference_endpoint_without_realtime_header() {
        let config = AsrConfig {
            backend: "fun_asr_realtime".into(),
            ..AsrConfig::default()
        };
        let profile = ApiProfile {
            id: "profile".into(),
            name: "Test".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("singapore".into()),
            workspace_id: Some("ws-example".into()),
            base_url: None,
            ..ApiProfile::default()
        };
        let request = build_request(&config, &profile, "sk-test").unwrap();
        assert_eq!(
            request.uri().to_string(),
            "wss://ws-example.ap-southeast-1.maas.aliyuncs.com/api-ws/v1/inference"
        );
        assert_eq!(request.headers()["Authorization"], "Bearer sk-test");
        assert!(!request.headers().contains_key("OpenAI-Beta"));
    }

    #[test]
    fn fun_asr_run_task_contains_streaming_audio_and_context_options() {
        let mut config = AsrConfig {
            backend: "fun_asr_realtime".into(),
            preferred_languages: vec!["zh".into()],
            ..AsrConfig::default()
        };
        let settings = config
            .service_settings
            .get_mut(SERVICE_FUN_ASR_REALTIME)
            .unwrap();
        settings.model = "fun-asr-custom".into();
        settings.context = "VRChat 专有名词".into();
        let task = fun_run_task(&config, 0.7, "task-1");
        assert_eq!(task["header"]["action"], "run-task");
        assert_eq!(task["header"]["streaming"], "duplex");
        assert_eq!(task["payload"]["model"], "fun-asr-custom");
        assert_eq!(task["payload"]["parameters"]["format"], "pcm");
        assert_eq!(task["payload"]["parameters"]["sample_rate"], 16_000);
        assert_eq!(task["payload"]["parameters"]["max_sentence_silence"], 700);
        assert_eq!(task["payload"]["parameters"]["language_hints"][0], "zh");
        assert_eq!(
            task["payload"]["input"]["context"][0]["content"][0]["text"],
            "VRChat 专有名词"
        );
    }

    #[test]
    fn fun_asr_results_are_normalized_and_heartbeats_are_ignored() {
        let config = AsrConfig {
            backend: "fun_asr_realtime".into(),
            ..AsrConfig::default()
        };
        let mut state = NormalizationState::default();
        let partial = normalize(&config, r#"{"header":{"event":"result-generated"},"payload":{"output":{"sentence":{"sentence_id":1,"text":"你好","sentence_end":false}}}}"#, &mut state).unwrap();
        let final_event = normalize(&config, r#"{"header":{"event":"result-generated"},"payload":{"output":{"sentence":{"sentence_id":1,"text":"你好世界","sentence_end":true}}}}"#, &mut state).unwrap();
        let heartbeat = normalize(&config, r#"{"header":{"event":"result-generated"},"payload":{"output":{"sentence":{"heartbeat":true,"text":""}}}}"#, &mut state).unwrap();
        let failure = normalize(&config, r#"{"header":{"event":"task-failed","error_code":"InvalidParameter","error_message":"bad request"}}"#, &mut state).unwrap();
        assert!(
            matches!(partial, Some(CloudEvent::Partial { utterance_id, text, .. }) if utterance_id == "1" && text == "你好")
        );
        assert!(matches!(final_event, Some(CloudEvent::Final { text, .. }) if text == "你好世界"));
        assert_eq!(heartbeat, None);
        assert!(
            matches!(failure, Some(CloudEvent::Failed { code, detail, .. }) if code == "InvalidParameter" && detail == "bad request")
        );
        assert_eq!(pcm16_bytes(&[0.0; 1600]).len(), 3200);

        let multi = AsrConfig {
            backend: "fun_asr_realtime".into(),
            preferred_languages: vec!["zh".into(), "ja".into()],
            ..AsrConfig::default()
        };
        let multi_final = normalize(&multi, r#"{"header":{"event":"result-generated"},"payload":{"output":{"sentence":{"sentence_id":2,"text":"こんにちは","sentence_end":true}}}}"#, &mut state).unwrap();
        assert!(matches!(
            multi_final,
            Some(CloudEvent::Final { language: None, .. })
        ));
    }

    #[test]
    fn qwen_audio_31_run_task_continue_task_and_finish_task_payloads() {
        let mut config = AsrConfig {
            backend: SERVICE_FUN_ASR_REALTIME.into(),
            single_speaker: true,
            preferred_languages: vec!["zh".into(), "ja".into()],
            ..AsrConfig::default()
        };
        config
            .service_settings
            .get_mut(SERVICE_FUN_ASR_REALTIME)
            .unwrap()
            .context = "VRChat".into();
        config.asr_hotwords.insert("Alice".into(), 5);
        config.asr_hotwords.insert("Bob".into(), 4);

        let streaming = fun_run_task(&config, 0.7, "task-31");
        assert_eq!(
            streaming["payload"]["model"],
            "qwen-audio-3.1-asr-flash-streaming"
        );
        assert_eq!(
            streaming["payload"]["parameters"]["vad_model"],
            "near_meeting_16k"
        );
        assert_eq!(streaming["payload"]["parameters"]["heartbeat"], true);
        assert!(
            streaming["payload"]["parameters"]
                .get("semantic_punctuation_enabled")
                .is_none()
        );
        assert!(
            streaming["payload"]["parameters"]
                .get("intermediate_result_enabled")
                .is_none()
        );
        assert_eq!(
            streaming["payload"]["parameters"]["vocabulary"],
            serde_json::json!({"Alice": 5, "Bob": 4})
        );

        let mut next = config.clone();
        next.service_settings
            .get_mut(SERVICE_FUN_ASR_REALTIME)
            .unwrap()
            .context = "VRChat, Starlight".into();
        let continue_msg = Provider::FunAsr
            .in_session_context_update_message(&config, &next, Some("task-31"))
            .unwrap()
            .expect("qwen-audio-3.1 streaming should support continue-task");
        let continue_json = message_json(continue_msg);
        assert_eq!(continue_json["header"]["action"], "continue-task");
        assert_eq!(continue_json["header"]["task_id"], "task-31");
        assert_eq!(continue_json["header"]["streaming"], "duplex");
        assert_eq!(
            continue_json["payload"]["input"]["context"][0]["content"][0]["text"],
            "VRChat, Starlight"
        );

        let mut next_hotwords = next.clone();
        next_hotwords.asr_hotwords.insert("Charlie".into(), 4);
        assert!(
            Provider::FunAsr
                .in_session_context_update_message(&config, &next_hotwords, Some("task-31"))
                .unwrap()
                .is_none(),
            "hotword vocabulary changes require a fresh run-task session"
        );

        let finish_json = message_json(
            Provider::FunAsr
                .finish_message(Some("task-31"))
                .expect("finish-task message"),
        );
        assert_eq!(finish_json["header"]["action"], "finish-task");
        assert_eq!(finish_json["header"]["streaming"], "duplex");

        config.single_speaker = false;
        config
            .service_settings
            .get_mut(SERVICE_FUN_ASR_REALTIME)
            .unwrap()
            .model = "qwen-audio-3.1-asr-flash-message".into();
        let message_task = fun_run_task(&config, 0.1, "task-msg");
        assert_eq!(
            message_task["payload"]["parameters"]["vad_model"],
            "far_field_meeting_16k"
        );
        assert_eq!(
            message_task["payload"]["parameters"]["max_sentence_silence"],
            200
        );
        assert_eq!(
            message_task["payload"]["parameters"]["intermediate_result_enabled"],
            true
        );
        assert!(
            Provider::FunAsr
                .in_session_context_update_message(&config, &next, Some("task-msg"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn token_plan_singapore_and_alibaba_frankfurt_ws_requests() {
        let token_config = AsrConfig {
            backend: SERVICE_TOKEN_PLAN_REALTIME.into(),
            ..AsrConfig::default()
        };
        let sg_profile = ApiProfile {
            id: "token-plan-sg".into(),
            name: "Token Plan SG".into(),
            provider: ALIBABA_TOKEN_PLAN_PROVIDER.into(),
            region: Some("singapore".into()),
            ..ApiProfile::default()
        };
        let sg_request = build_request(&token_config, &sg_profile, "sk-sp-sg").unwrap();
        assert_eq!(
            sg_request.uri().to_string(),
            "wss://token-plan.ap-southeast-1.maas.aliyuncs.com/api-ws/v1/realtime?model=qwen-audio-3.0-realtime-plus"
        );

        let fun_config = AsrConfig {
            backend: SERVICE_FUN_ASR_REALTIME.into(),
            ..AsrConfig::default()
        };
        let mut eu_profile = ApiProfile {
            id: "alibaba-eu".into(),
            name: "Alibaba EU".into(),
            provider: ALIBABA_PROVIDER.into(),
            region: Some("germany_frankfurt".into()),
            workspace_id: None,
            ..ApiProfile::default()
        };
        assert!(build_request(&fun_config, &eu_profile, "sk-eu").is_err());

        eu_profile.workspace_id = Some("ws-eu".into());
        let eu_fun = build_request(&fun_config, &eu_profile, "sk-eu").unwrap();
        assert_eq!(
            eu_fun.uri().to_string(),
            "wss://ws-eu.eu-central-1.maas.aliyuncs.com/api-ws/v1/inference"
        );

        let qwen_config = AsrConfig {
            backend: SERVICE_QWEN_REALTIME.into(),
            ..AsrConfig::default()
        };
        let eu_qwen = build_request(&qwen_config, &eu_profile, "sk-eu").unwrap();
        assert_eq!(
            eu_qwen.uri().to_string(),
            "wss://ws-eu.eu-central-1.maas.aliyuncs.com/api-ws/v1/realtime?model=qwen3-asr-flash-realtime"
        );
    }

    #[tokio::test]
    async fn qwen_live_translate_waits_for_session_created_before_session_update() {
        let (mut client, mut server) = socket_pair().await;
        let mut config = translation_config();
        config.backend = crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into();
        let (result, ()) = tokio::join!(
            initialize_socket(
                Provider::QwenLiveTranslate,
                &mut client,
                session_update(&config, 0.5),
            ),
            async {
                // Client must wait for session.created instead of immediately sending session.update.
                let premature =
                    tokio::time::timeout(Duration::from_millis(80), server.next()).await;
                assert!(
                    premature.is_err(),
                    "client sent frame before session.created: {premature:?}"
                );
                server
                    .send(json_frame(
                        serde_json::json!({"type": "session.created"}),
                        false,
                    ))
                    .await
                    .unwrap();
                let Message::Text(raw) = server.next().await.unwrap().unwrap() else {
                    panic!("expected session.update frame");
                };
                let value: Value = serde_json::from_str(&raw).unwrap();
                assert_eq!(value["type"], "session.update");
                assert_eq!(
                    value["session"]["input_modalities"],
                    serde_json::json!(["audio"])
                );
                server
                    .send(json_frame(
                        serde_json::json!({"type": "session.updated"}),
                        false,
                    ))
                    .await
                    .unwrap();
            }
        );
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn qwen_live_translate_expected_60s_idle_disconnect_is_detected() {
        assert!(Provider::QwenLiveTranslate.is_expected_idle_disconnect(
            "Qwen Live Translate failed: no semantic result after merged audio exceeded 60s"
        ));
        assert!(
            Provider::QwenLiveTranslate
                .is_expected_idle_disconnect("session closed: merged audio exceeded 60s")
        );
        assert!(!Provider::QwenLiveTranslate.is_expected_idle_disconnect("authentication failed"));
        assert!(
            !Provider::FunAsr
                .is_expected_idle_disconnect("no semantic result after merged audio exceeded 60s")
        );
    }
}
