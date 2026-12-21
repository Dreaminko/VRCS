use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex as StdMutex};

use futures_util::stream::{FuturesUnordered, StreamExt};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;

use crate::config::{ApiProfile, AsrConfig, RecognitionServiceSettings};

use super::SharedAudio;
use super::qwen_runtime::{QwenConnection, QwenRuntime};
use super::runtime_context::{AsrContextSource, AsrEchoGuard};
use super::streaming::{CloudEvent, SegmentationMode};
use super::{mimo, openai_audio_transcriptions, qwen_local_asr};

const MAX_AUDIO_SECONDS: usize = 300;
const MAX_AUDIO_SAMPLES: usize = 16_000 * MAX_AUDIO_SECONDS;
const UPLOAD_QUEUE_CAPACITY: usize = 4;
const MAX_IN_FLIGHT_UPLOADS: usize = UPLOAD_QUEUE_CAPACITY;
const EVENT_QUEUE_CAPACITY: usize = 32;

#[derive(Clone, Copy)]
enum SegmentedDriver {
    OpenAiMultipart,
    LocalQwen,
    Mimo,
    VrcsLan,
}

struct TranscriptionTarget<'a> {
    http: &'a reqwest::Client,
    profile: &'a ApiProfile,
    api_key: &'a str,
    settings: &'a RecognitionServiceSettings,
}

impl SegmentedDriver {
    fn for_profile(profile: &ApiProfile) -> Self {
        match profile.provider.as_str() {
            crate::providers::MIMO_PROVIDER => Self::Mimo,
            crate::providers::QWEN_LOCAL_PROVIDER => Self::LocalQwen,
            crate::providers::VRCS_LAN_PROVIDER => Self::VrcsLan,
            _ => Self::OpenAiMultipart,
        }
    }

    fn max_audio_samples(self) -> usize {
        match self {
            Self::Mimo => mimo::MAX_AUDIO_SAMPLES,
            Self::OpenAiMultipart | Self::LocalQwen | Self::VrcsLan => MAX_AUDIO_SAMPLES,
        }
    }

    fn http_client(self) -> reqwest::Client {
        match self {
            Self::LocalQwen => qwen_local_asr::http_client().clone(),
            Self::OpenAiMultipart | Self::Mimo | Self::VrcsLan => crate::http_client(),
        }
    }

    async fn transcribe(
        self,
        target: &TranscriptionTarget<'_>,
        language: &str,
        samples: &[f32],
        allow_empty: bool,
    ) -> Result<super::transcription::Transcription, String> {
        let TranscriptionTarget {
            http,
            profile,
            api_key,
            settings,
        } = *target;
        match self {
            Self::Mimo => {
                mimo::transcribe(
                    http,
                    profile,
                    api_key,
                    settings,
                    language,
                    samples,
                    allow_empty,
                )
                .await
            }
            Self::LocalQwen => {
                qwen_local_asr::transcribe(http, profile, api_key, settings, language, samples)
                    .await
            }
            Self::VrcsLan => {
                crate::lan_server::client::transcribe(profile, api_key, language, samples).await
            }
            Self::OpenAiMultipart => {
                openai_audio_transcriptions::transcribe_result_with_empty(
                    http,
                    profile,
                    api_key,
                    settings,
                    language,
                    samples,
                    allow_empty,
                )
                .await
            }
        }
    }
}

fn upload_gate(
    profile: &ApiProfile,
    settings: &RecognitionServiceSettings,
) -> crate::work_priority::Gate {
    static GATES: LazyLock<StdMutex<HashMap<String, crate::work_priority::Gate>>> =
        LazyLock::new(Default::default);
    let key = format!(
        "{}:{}:{}",
        profile.provider,
        profile.base_url.as_deref().unwrap_or(&profile.id),
        settings.model
    );
    GATES
        .lock()
        .expect("upload admission gates")
        .entry(key)
        .or_insert_with(|| crate::work_priority::Gate::new(4, 512))
        .clone()
}

struct UploadJob {
    utterance_id: String,
    samples: Vec<f32>,
    allow_empty: bool,
}

enum UploadTarget {
    Profile {
        profile: Box<ApiProfile>,
        api_key: String,
        settings: RecognitionServiceSettings,
        admission: crate::work_priority::Gate,
        context: Option<Box<(AsrContextSource, AsrConfig)>>,
    },
    ManagedQwen {
        connection: QwenConnection,
        runtime: Arc<QwenRuntime>,
    },
}

pub struct SegmentedUploadSession {
    audio: Mutex<Vec<f32>>,
    max_audio_samples: usize,
    jobs: mpsc::Sender<UploadJob>,
    events: mpsc::Receiver<CloudEvent>,
    task: JoinHandle<()>,
}

impl SegmentedUploadSession {
    #[cfg(test)]
    pub(crate) fn spawn(
        profile: ApiProfile,
        api_key: String,
        settings: RecognitionServiceSettings,
        language: String,
    ) -> Self {
        Self::spawn_inner(profile, api_key, settings, language, None)
    }

    pub(crate) fn spawn_with_context(
        profile: ApiProfile,
        api_key: String,
        settings: RecognitionServiceSettings,
        language: String,
        base_asr: AsrConfig,
        context_source: Option<AsrContextSource>,
    ) -> Self {
        Self::spawn_inner(
            profile,
            api_key,
            settings,
            language,
            context_source.map(|source| Box::new((source, base_asr))),
        )
    }

    fn spawn_inner(
        profile: ApiProfile,
        api_key: String,
        settings: RecognitionServiceSettings,
        language: String,
        context: Option<Box<(AsrContextSource, AsrConfig)>>,
    ) -> Self {
        let driver = SegmentedDriver::for_profile(&profile);
        let max_audio_samples = driver.max_audio_samples();
        let (jobs_tx, jobs_rx) = mpsc::channel(UPLOAD_QUEUE_CAPACITY);
        let (events_tx, events_rx) = mpsc::channel(EVENT_QUEUE_CAPACITY);
        let priority = crate::work_priority::Context::current();
        let admission = upload_gate(&profile, &settings);
        let task = tokio::spawn(async move {
            priority
                .scope(run_worker(
                    UploadTarget::Profile {
                        profile: Box::new(profile),
                        api_key,
                        settings,
                        admission,
                        context,
                    },
                    language,
                    jobs_rx,
                    events_tx,
                ))
                .await
        });
        Self {
            audio: Mutex::new(Vec::new()),
            max_audio_samples,
            jobs: jobs_tx,
            events: events_rx,
            task,
        }
    }

    pub(crate) fn spawn_managed_qwen(
        connection: QwenConnection,
        runtime: Arc<QwenRuntime>,
        language: String,
    ) -> Self {
        let (jobs_tx, jobs_rx) = mpsc::channel(UPLOAD_QUEUE_CAPACITY);
        let (events_tx, events_rx) = mpsc::channel(EVENT_QUEUE_CAPACITY);
        let priority = crate::work_priority::Context::current();
        let task = tokio::spawn(async move {
            priority
                .scope(run_worker(
                    UploadTarget::ManagedQwen {
                        connection,
                        runtime,
                    },
                    language,
                    jobs_rx,
                    events_tx,
                ))
                .await
        });
        Self {
            audio: Mutex::new(Vec::new()),
            max_audio_samples: MAX_AUDIO_SAMPLES,
            jobs: jobs_tx,
            events: events_rx,
            task,
        }
    }

    pub async fn send(&self, samples: SharedAudio) -> Result<(), String> {
        if samples.is_empty() {
            return Ok(());
        }
        let mut audio = self.audio.lock().await;
        if audio.len().saturating_add(samples.len()) > self.max_audio_samples {
            return Err(format!(
                "Transcription audio exceeds the {:.1}-second upload limit",
                self.max_audio_samples as f64 / 16_000.0
            ));
        }
        audio.extend_from_slice(samples.as_slice());
        Ok(())
    }

    pub async fn discard_pending(&self) {
        self.audio.lock().await.clear();
    }

    pub async fn commit(&self) -> Result<String, String> {
        self.commit_with_empty(false).await
    }

    pub(super) async fn commit_preview(&self) -> Result<String, String> {
        self.commit_with_empty(true).await
    }

    async fn commit_with_empty(&self, allow_empty: bool) -> Result<String, String> {
        let mut audio = self.audio.lock().await;
        if audio.is_empty() {
            return Err("Cannot commit empty transcription audio".into());
        }
        let utterance_id = format!("segmented-utterance-{}", uuid::Uuid::new_v4());
        let samples = std::mem::take(&mut *audio);
        match self.jobs.try_send(UploadJob {
            utterance_id: utterance_id.clone(),
            samples,
            allow_empty,
        }) {
            Ok(()) => Ok(utterance_id),
            Err(mpsc::error::TrySendError::Full(job)) => {
                *audio = job.samples;
                Err("Transcription upload queue is full".into())
            }
            Err(mpsc::error::TrySendError::Closed(job)) => {
                *audio = job.samples;
                Err("Transcription session is closed".into())
            }
        }
    }

    pub fn segmentation_mode(&self) -> SegmentationMode {
        SegmentationMode::LocalCommit
    }

    pub async fn recv(&mut self) -> Option<CloudEvent> {
        self.events.recv().await
    }

    pub(crate) fn cancel(&self) {
        self.task.abort();
    }

    pub async fn stop(self) {
        drop(self.jobs);
        self.task.abort();
        let _ = self.task.await;
    }

    pub async fn stop_and_drain(mut self) -> Vec<CloudEvent> {
        drop(self.jobs);
        let mut task = self.task;
        let mut drained = Vec::new();
        loop {
            tokio::select! {
                _ = &mut task => break,
                event = self.events.recv() => match event {
                    Some(event) => drained.push(event),
                    None => {
                        let _ = task.await;
                        break;
                    }
                },
            }
        }
        while let Ok(event) = self.events.try_recv() {
            drained.push(event);
        }
        drained
    }
}

enum WorkerTarget {
    Profile {
        driver: SegmentedDriver,
        http: reqwest::Client,
        profile: Box<ApiProfile>,
        api_key: String,
        admission: crate::work_priority::Gate,
    },
    ManagedQwen {
        connection: QwenConnection,
        runtime: Arc<QwenRuntime>,
    },
}

struct PreparedJob {
    seq: u64,
    job: UploadJob,
    active_settings: Option<RecognitionServiceSettings>,
    echo_guard: Option<AsrEchoGuard>,
}

async fn execute_job(
    target: Arc<WorkerTarget>,
    language: Arc<str>,
    prepared: PreparedJob,
) -> (u64, CloudEvent) {
    let PreparedJob {
        seq,
        job,
        active_settings,
        echo_guard,
    } = prepared;
    let result = match target.as_ref() {
        WorkerTarget::Profile {
            driver,
            http,
            profile,
            api_key,
            admission,
        } => {
            let active_settings = active_settings.as_ref().expect("profile settings exist");
            match admission.acquire().await {
                Ok(_permit) => {
                    let target = TranscriptionTarget {
                        http,
                        profile,
                        api_key,
                        settings: active_settings,
                    };
                    let result = driver
                        .transcribe(&target, &language, &job.samples, job.allow_empty)
                        .await;
                    drop(_permit);
                    result
                }
                Err(error) => Err(error.to_owned()),
            }
        }
        WorkerTarget::ManagedQwen {
            connection,
            runtime,
        } => match runtime.requests.acquire().await {
            Ok(_permit) => match runtime.reconnect(connection).await {
                Ok(current) => {
                    let result =
                        qwen_local_asr::transcribe_managed_qwen(&current, &language, &job.samples)
                            .await;
                    drop(_permit);
                    match runtime.connection().await {
                        Ok(Some(latest)) if latest.generation == current.generation => result,
                        _ => Err("Managed Qwen ASR runtime changed during transcription".into()),
                    }
                }
                Err(error) => Err(error),
            },
            Err(error) => Err(error.to_owned()),
        },
    };
    let event = match result {
        Ok(result)
            if echo_guard
                .as_ref()
                .is_some_and(|guard| guard.is_echo(&result.text)) =>
        {
            CloudEvent::EchoFiltered {
                utterance_id: job.utterance_id,
            }
        }
        Ok(result) => CloudEvent::Final {
            utterance_id: job.utterance_id,
            text: result.text,
            language: result.language,
        },
        Err(detail) => CloudEvent::Failed {
            utterance_id: Some(job.utterance_id),
            reset_session: false,
            code: "asr.cloud_transcription_failed".into(),
            detail,
        },
    };
    (seq, event)
}

async fn flush_completed(
    completed: &mut BTreeMap<u64, CloudEvent>,
    next_emit_seq: &mut u64,
    events: &mpsc::Sender<CloudEvent>,
) -> bool {
    while let Some(event) = completed.remove(next_emit_seq) {
        if events.send(event).await.is_err() {
            return false;
        }
        *next_emit_seq += 1;
    }
    true
}

async fn run_worker(
    target: UploadTarget,
    language: String,
    mut jobs: mpsc::Receiver<UploadJob>,
    events: mpsc::Sender<CloudEvent>,
) {
    let (worker_target, profile_context) = match target {
        UploadTarget::Profile {
            profile,
            api_key,
            settings,
            admission,
            context,
        } => {
            let driver = SegmentedDriver::for_profile(&profile);
            let http = driver.http_client();
            (
                Arc::new(WorkerTarget::Profile {
                    driver,
                    http,
                    profile,
                    api_key,
                    admission,
                }),
                Some((settings, context)),
            )
        }
        UploadTarget::ManagedQwen {
            connection,
            runtime,
        } => (
            Arc::new(WorkerTarget::ManagedQwen {
                connection,
                runtime,
            }),
            None,
        ),
    };
    let language: Arc<str> = Arc::from(language);
    let mut in_flight = FuturesUnordered::new();
    let mut completed = BTreeMap::new();
    let mut next_seq: u64 = 0;
    let mut next_emit_seq: u64 = 0;
    let mut jobs_closed = false;

    loop {
        let can_accept = !jobs_closed && in_flight.len() + completed.len() < MAX_IN_FLIGHT_UPLOADS;
        if !can_accept && in_flight.is_empty() {
            break;
        }

        tokio::select! {
            biased;
            Some((seq, event)) = in_flight.next(), if !in_flight.is_empty() => {
                completed.insert(seq, event);
                if !flush_completed(&mut completed, &mut next_emit_seq, &events).await {
                    break;
                }
            }
            maybe_job = jobs.recv(), if can_accept => {
                match maybe_job {
                    Some(job) => {
                        let (active_settings, echo_guard) = match &profile_context {
                            Some((settings, context)) => {
                                let prepared = context
                                    .as_deref()
                                    .map(|(source, base)| source.prepare(base));
                                let active_settings = prepared
                                    .as_ref()
                                    .and_then(|p| {
                                        p.asr_config.service_settings.get(&p.asr_config.backend)
                                    })
                                    .cloned()
                                    .unwrap_or_else(|| settings.clone());
                                let echo_guard = prepared.map(|p| p.echo_guard);
                                (Some(active_settings), echo_guard)
                            }
                            None => (None, None),
                        };
                        let seq = next_seq;
                        next_seq += 1;
                        in_flight.push(execute_job(
                            Arc::clone(&worker_target),
                            Arc::clone(&language),
                            PreparedJob {
                                seq,
                                job,
                                active_settings,
                                echo_guard,
                            },
                        ));
                    }
                    None => {
                        jobs_closed = true;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApiAuthMode, ApiProfile, RecognitionServiceSettings};
    use crate::providers::OPENAI_COMPATIBLE_PROVIDER;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_profile(request_count: usize) -> (ApiProfile, tokio::task::JoinHandle<usize>) {
        mock_profile_with_bodies(
            (0..request_count)
                .map(|index| format!(r#"{{"text":"language Chinese<asr_text>result-{index}"}}"#))
                .collect(),
        )
        .await
    }

    async fn mock_profile_with_bodies(
        bodies: Vec<String>,
    ) -> (ApiProfile, tokio::task::JoinHandle<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let request_count = bodies.len();
            for body in bodies {
                let (mut stream, _) = listener.accept().await.unwrap();
                read_request(&mut stream).await;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
            request_count
        });
        (
            ApiProfile {
                provider: OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: ApiAuthMode::None,
                ..ApiProfile::default()
            },
            task,
        )
    }

    async fn read_request(stream: &mut tokio::net::TcpStream) {
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut expected = None;
        loop {
            let read = stream.read(&mut buffer).await.unwrap();
            assert!(read > 0);
            request.extend_from_slice(&buffer[..read]);
            if expected.is_none()
                && let Some(header_end) = request.windows(4).position(|value| value == b"\r\n\r\n")
            {
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(str::trim)
                            .map(str::to_owned)
                    })
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap();
                expected = Some(header_end + 4 + content_length);
            }
            if expected.is_some_and(|length| request.len() >= length) {
                return;
            }
        }
    }

    fn settings() -> RecognitionServiceSettings {
        RecognitionServiceSettings {
            model: "whisper-test".into(),
            context: String::new(),
        }
    }

    #[tokio::test]
    async fn isolated_question_upload_returns_only_final_source_text() {
        let (mut profile, requests) = mock_profile(1).await;
        profile.provider = crate::providers::QWEN_LOCAL_PROVIDER.into();
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());
        let result = super::super::question::recognize_session(
            super::super::CloudRecognitionSession::Segmented(session),
            super::super::share_audio(vec![0.1; 320]),
        )
        .await
        .unwrap();
        assert_eq!(result, "result-0");
        assert_eq!(requests.await.unwrap(), 1);
    }

    #[tokio::test]
    async fn empty_question_preview_then_final_succeeds() {
        for provider in [
            crate::providers::QWEN_LOCAL_PROVIDER,
            crate::providers::OPENAI_COMPATIBLE_PROVIDER,
        ] {
            let (mut profile, requests) = mock_profile_with_bodies(vec![
                r#"{"text":" "}"#.into(),
                r#"{"text":"final question"}"#.into(),
            ])
            .await;
            profile.provider = provider.into();
            let session =
                SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());
            let tap = crate::audio::MicrophoneTap::default();
            tap.started();
            let start = std::time::Instant::now();
            let mut window = tap.begin(2).unwrap();
            let draft = Arc::new(std::sync::Mutex::new("waiting for preview".to_owned()));
            let mut recognition = Box::pin(super::super::question::recognize_live_session(
                super::super::CloudRecognitionSession::Segmented(session),
                window.reader(),
                draft.clone(),
            ));
            std::future::poll_fn(|cx| {
                assert!(std::future::Future::poll(recognition.as_mut(), cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            let preview_end = std::time::Instant::now();
            tap.push(&[0.1; 12800], start, preview_end);
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                loop {
                    tokio::select! {
                        result = &mut recognition => panic!("preview ended the question: {result:?}"),
                        _ = tokio::time::sleep(std::time::Duration::from_millis(10)) => {}
                    }
                    if draft.lock().unwrap().is_empty() {
                        break;
                    }
                }
            })
            .await
            .unwrap();
            window.release();
            tap.push(
                &[0.2; 320],
                preview_end,
                std::time::Instant::now() + std::time::Duration::from_millis(20),
            );
            let result = tokio::time::timeout(std::time::Duration::from_secs(1), recognition)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(result, "final question");
            assert_eq!(*draft.lock().unwrap(), "final question");
            assert_eq!(requests.await.unwrap(), 2);
        }
    }

    #[tokio::test]
    async fn released_question_skips_preview_and_uploads_final_once() {
        let (profile, requests) =
            mock_profile_with_bodies(vec![r#"{"text":"final question"}"#.into()]).await;
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());
        let tap = crate::audio::MicrophoneTap::default();
        tap.started();
        let start = std::time::Instant::now();
        let mut window = tap.begin(2).unwrap();
        let mut recognition = Box::pin(super::super::question::recognize_live_session(
            super::super::CloudRecognitionSession::Segmented(session),
            window.reader(),
            Arc::new(std::sync::Mutex::new(String::new())),
        ));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(recognition.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        window.release();
        tap.push(&[0.1; 12800], start, std::time::Instant::now());
        let result = tokio::time::timeout(std::time::Duration::from_secs(1), recognition)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result, "final question");
        assert_eq!(requests.await.unwrap(), 1);
    }

    #[tokio::test]
    async fn empty_released_question_still_fails() {
        let (mut profile, requests) = mock_profile_with_bodies(vec![r#"{"text":""}"#.into()]).await;
        profile.provider = crate::providers::QWEN_LOCAL_PROVIDER.into();
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());
        let tap = crate::audio::MicrophoneTap::default();
        tap.started();
        let start = std::time::Instant::now();
        let mut window = tap.begin(1).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        window.release();
        tap.push(&[0.1; 32], start, std::time::Instant::now());
        let error = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            super::super::question::recognize_live_session(
                super::super::CloudRecognitionSession::Segmented(session),
                window.reader(),
                Arc::new(std::sync::Mutex::new(String::new())),
            ),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert!(error.contains("no final source text"));
        assert_eq!(requests.await.unwrap(), 1);
    }

    #[tokio::test]
    async fn question_drop_aborts_the_upload_worker() {
        let session = SegmentedUploadSession::spawn(
            ApiProfile::default(),
            String::new(),
            settings(),
            "auto".into(),
        );
        let worker = session.task.abort_handle();
        let mut future = Box::pin(super::super::question::recognize_session(
            super::super::CloudRecognitionSession::Segmented(session),
            super::super::share_audio(vec![0.1; 320]),
        ));
        // Poll exactly once to install the scope guard, without timing sleeps.
        std::future::poll_fn(|cx| {
            let _ = std::future::Future::poll(future.as_mut(), cx);
            std::task::Poll::Ready(())
        })
        .await;
        drop(future);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !worker.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn qwen_auto_language_reaches_final_events() {
        let (mut profile, requests) = mock_profile(1).await;
        profile.provider = crate::providers::QWEN_LOCAL_PROVIDER.into();
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());
        session
            .send(super::super::share_audio(vec![0.1; 320]))
            .await
            .unwrap();
        let id = session.commit().await.unwrap();
        let events = session.stop_and_drain().await;
        assert_eq!(requests.await.unwrap(), 1);
        assert_eq!(
            events,
            vec![CloudEvent::Final {
                utterance_id: id,
                text: "result-0".into(),
                language: Some("zh".into()),
            }]
        );
    }

    #[tokio::test]
    async fn commits_are_uploaded_once_and_completed_in_order() {
        let (profile, requests) = mock_profile(2).await;
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());
        session
            .send(super::super::share_audio(vec![0.1; 320]))
            .await
            .unwrap();
        let first_id = session.commit().await.unwrap();
        session
            .send(super::super::share_audio(vec![0.2; 320]))
            .await
            .unwrap();
        let second_id = session.commit().await.unwrap();
        assert_ne!(first_id, second_id);

        let events = session.stop_and_drain().await;
        assert_eq!(requests.await.unwrap(), 2);
        assert_eq!(
            events,
            vec![
                CloudEvent::Final {
                    utterance_id: first_id,
                    text: "language Chinese<asr_text>result-0".into(),
                    language: None,
                },
                CloudEvent::Final {
                    utterance_id: second_id,
                    text: "language Chinese<asr_text>result-1".into(),
                    language: None,
                },
            ]
        );
    }

    #[tokio::test]
    async fn empty_audio_cannot_be_committed() {
        let session = SegmentedUploadSession::spawn(
            ApiProfile::default(),
            String::new(),
            RecognitionServiceSettings::default(),
            "auto".into(),
        );
        assert!(session.commit().await.unwrap_err().contains("empty"));
        session.stop().await;
    }

    #[tokio::test]
    async fn mimo_audio_buffer_respects_the_base64_upload_limit() {
        let session = SegmentedUploadSession::spawn(
            ApiProfile {
                provider: crate::providers::MIMO_PROVIDER.into(),
                ..ApiProfile::default()
            },
            "test-key".into(),
            RecognitionServiceSettings {
                model: "mimo-v2.5-asr".into(),
                context: String::new(),
            },
            "auto".into(),
        );
        session
            .send(super::super::share_audio(
                vec![0.0; super::super::mimo::MAX_AUDIO_SAMPLES],
            ))
            .await
            .unwrap();
        assert!(
            session
                .send(super::super::share_audio(vec![0.0]))
                .await
                .is_err()
        );
        session.discard_pending().await;
        session
            .send(super::super::share_audio(vec![0.1; 320]))
            .await
            .unwrap();
        session.stop().await;
    }

    #[tokio::test]
    async fn audio_buffer_has_a_bounded_size() {
        let session = SegmentedUploadSession::spawn(
            ApiProfile::default(),
            String::new(),
            RecognitionServiceSettings::default(),
            "auto".into(),
        );
        assert!(
            session
                .send(super::super::share_audio(vec![0.0; MAX_AUDIO_SAMPLES + 1]))
                .await
                .is_err()
        );
        session.stop().await;
    }

    async fn send_json_response(
        stream: &mut tokio::net::TcpStream,
        status: &str,
        body: &str,
    ) -> std::io::Result<()> {
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).await
    }

    #[tokio::test]
    async fn concurrent_uploads_reach_server_while_first_is_delayed_and_emit_in_order() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (req1_arrived_tx, req1_arrived_rx) = tokio::sync::oneshot::channel();
        let (req2_responded_tx, req2_responded_rx) = tokio::sync::oneshot::channel();
        let (release_req1_tx, release_req1_rx) = tokio::sync::oneshot::channel();

        let server = tokio::spawn(async move {
            let (mut stream1, _) = listener.accept().await.unwrap();
            let req1_task = tokio::spawn(async move {
                read_request(&mut stream1).await;
                let _ = req1_arrived_tx.send(());
                let _ = release_req1_rx.await;
                send_json_response(&mut stream1, "200 OK", r#"{"text":"first-response"}"#)
                    .await
                    .unwrap();
            });

            let (mut stream2, _) = listener.accept().await.unwrap();
            let req2_task = tokio::spawn(async move {
                read_request(&mut stream2).await;
                send_json_response(&mut stream2, "200 OK", r#"{"text":"second-response"}"#)
                    .await
                    .unwrap();
                let _ = req2_responded_tx.send(());
            });

            req1_task.await.unwrap();
            req2_task.await.unwrap();
        });

        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let test_settings = settings();
        let gate = upload_gate(&profile, &test_settings);
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), test_settings, "auto".into());

        session
            .send(super::super::share_audio(vec![0.1; 320]))
            .await
            .unwrap();
        let first_id = session.commit().await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), req1_arrived_rx)
            .await
            .unwrap()
            .unwrap();

        session
            .send(super::super::share_audio(vec![0.2; 320]))
            .await
            .unwrap();
        let second_id = session.commit().await.unwrap();

        // Request 2 must reach the server and complete while request 1 is still blocked.
        tokio::time::timeout(std::time::Duration::from_secs(2), req2_responded_rx)
            .await
            .unwrap()
            .unwrap();

        // Request 2's admission permit must be released as soon as its HTTP request finishes,
        // even while its event is still buffered behind request 1.
        let permits = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut acquired = Vec::with_capacity(3);
            for _ in 0..3 {
                acquired.push(gate.acquire().await.unwrap());
            }
            acquired
        })
        .await
        .expect("request 2 should release its upload_gate permit before request 1 finishes");
        drop(permits);

        let _ = release_req1_tx.send(());
        let events =
            tokio::time::timeout(std::time::Duration::from_secs(2), session.stop_and_drain())
                .await
                .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            events,
            vec![
                CloudEvent::Final {
                    utterance_id: first_id,
                    text: "first-response".into(),
                    language: None,
                },
                CloudEvent::Final {
                    utterance_id: second_id,
                    text: "second-response".into(),
                    language: None,
                },
            ]
        );
    }

    #[tokio::test]
    async fn burst_of_four_commits_succeeds_while_first_request_is_in_flight() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (arrived_tx, mut arrived_rx) = tokio::sync::mpsc::channel::<()>(4);
        let (release_tx, _) = tokio::sync::broadcast::channel::<usize>(8);
        let release_tx_server = release_tx.clone();

        let server = tokio::spawn(async move {
            let mut handlers = Vec::with_capacity(4);
            for index in 0..4usize {
                let (mut stream, _) = listener.accept().await.unwrap();
                let arrived_tx = arrived_tx.clone();
                let mut release_rx = release_tx_server.subscribe();
                handlers.push(tokio::spawn(async move {
                    read_request(&mut stream).await;
                    let _ = arrived_tx.send(()).await;
                    // Release responses in reverse order (3, 2, 1, 0) once signaled.
                    while let Ok(target_index) = release_rx.recv().await {
                        if target_index == index {
                            break;
                        }
                    }
                    let body = format!(r#"{{"text":"burst-{index}"}}"#);
                    send_json_response(&mut stream, "200 OK", &body)
                        .await
                        .unwrap();
                }));
            }
            drop(arrived_tx);
            for handler in handlers {
                handler.await.unwrap();
            }
        });

        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());

        let mut ids = Vec::with_capacity(4);
        for index in 0..4usize {
            session
                .send(super::super::share_audio(vec![
                    0.1 + index as f32 * 0.05;
                    320
                ]))
                .await
                .unwrap();
            let id = session
                .commit()
                .await
                .expect("burst of 4 commits must not hit queue-full error");
            ids.push(id);
        }

        // Wait until all 4 uploads are simultaneously in flight at the mock server.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            for _ in 0..4 {
                arrived_rx
                    .recv()
                    .await
                    .expect("all four requests should arrive");
            }
        })
        .await
        .unwrap();

        // Complete requests in reverse order (3 -> 2 -> 1 -> 0).
        for index in (0..4usize).rev() {
            let _ = release_tx.send(index);
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }

        let events =
            tokio::time::timeout(std::time::Duration::from_secs(2), session.stop_and_drain())
                .await
                .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(events.len(), 4);
        let texts: Vec<_> = events
            .iter()
            .map(|event| match event {
                CloudEvent::Final {
                    utterance_id, text, ..
                } => (utterance_id.clone(), text.clone()),
                other => panic!("expected Final event, got {other:?}"),
            })
            .collect();
        // Utterance IDs must be delivered in exact commit order.
        let delivered_ids: Vec<_> = texts.iter().map(|(id, _)| id.clone()).collect();
        assert_eq!(delivered_ids, ids);
    }

    #[tokio::test]
    async fn stop_cancels_in_flight_uploads_and_releases_permits() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (arrived_tx, mut arrived_rx) = tokio::sync::mpsc::channel::<()>(2);
        let (shutdown_tx, _) = tokio::sync::broadcast::channel::<()>(1);
        let shutdown_tx_server = shutdown_tx.clone();

        let server = tokio::spawn(async move {
            let mut handlers = Vec::with_capacity(2);
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let arrived_tx = arrived_tx.clone();
                let mut shutdown_rx = shutdown_tx_server.subscribe();
                handlers.push(tokio::spawn(async move {
                    read_request(&mut stream).await;
                    let _ = arrived_tx.send(()).await;
                    let _ = shutdown_rx.recv().await;
                }));
            }
            drop(arrived_tx);
            for handler in handlers {
                let _ = handler.await;
            }
        });

        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let test_settings = settings();
        let gate = upload_gate(&profile, &test_settings);
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), test_settings, "auto".into());

        for _ in 0..2 {
            session
                .send(super::super::share_audio(vec![0.1; 320]))
                .await
                .unwrap();
            session.commit().await.unwrap();
        }
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            for _ in 0..2 {
                arrived_rx
                    .recv()
                    .await
                    .expect("both requests should arrive before stop()");
            }
        })
        .await
        .unwrap();

        tokio::time::timeout(std::time::Duration::from_secs(2), session.stop())
            .await
            .unwrap();

        // All 4 admission permits must be released immediately after stop().
        let permits = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut acquired = Vec::with_capacity(4);
            for _ in 0..4 {
                acquired.push(gate.acquire().await.unwrap());
            }
            acquired
        })
        .await
        .expect("stop() must release all in-flight upload permits");
        drop(permits);

        let _ = shutdown_tx.send(());
        tokio::time::timeout(std::time::Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn failed_second_upload_still_emits_after_delayed_first_final() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (req1_arrived_tx, req1_arrived_rx) = tokio::sync::oneshot::channel();
        let (req2_done_tx, req2_done_rx) = tokio::sync::oneshot::channel();
        let (release_req1_tx, release_req1_rx) = tokio::sync::oneshot::channel();

        let server = tokio::spawn(async move {
            let (mut stream1, _) = listener.accept().await.unwrap();
            let req1_task = tokio::spawn(async move {
                read_request(&mut stream1).await;
                let _ = req1_arrived_tx.send(());
                let _ = release_req1_rx.await;
                send_json_response(&mut stream1, "200 OK", r#"{"text":"ok-first"}"#)
                    .await
                    .unwrap();
            });

            let (mut stream2, _) = listener.accept().await.unwrap();
            let req2_task = tokio::spawn(async move {
                read_request(&mut stream2).await;
                send_json_response(
                    &mut stream2,
                    "500 Internal Server Error",
                    r#"{"error":{"message":"upstream failure"}}"#,
                )
                .await
                .unwrap();
                let _ = req2_done_tx.send(());
            });

            req1_task.await.unwrap();
            req2_task.await.unwrap();
        });

        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let session =
            SegmentedUploadSession::spawn(profile, String::new(), settings(), "auto".into());

        session
            .send(super::super::share_audio(vec![0.1; 320]))
            .await
            .unwrap();
        let first_id = session.commit().await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), req1_arrived_rx)
            .await
            .unwrap()
            .unwrap();

        session
            .send(super::super::share_audio(vec![0.2; 320]))
            .await
            .unwrap();
        let second_id = session.commit().await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), req2_done_rx)
            .await
            .unwrap()
            .unwrap();

        let _ = release_req1_tx.send(());
        let events =
            tokio::time::timeout(std::time::Duration::from_secs(2), session.stop_and_drain())
                .await
                .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            CloudEvent::Final {
                utterance_id: first_id,
                text: "ok-first".into(),
                language: None,
            }
        );
        match &events[1] {
            CloudEvent::Failed {
                utterance_id,
                reset_session,
                code,
                ..
            } => {
                assert_eq!(utterance_id.as_deref(), Some(second_id.as_str()));
                assert!(!reset_session);
                assert_eq!(code, "asr.cloud_transcription_failed");
            }
            other => panic!("expected Failed event for second utterance, got {other:?}"),
        }
    }
}
