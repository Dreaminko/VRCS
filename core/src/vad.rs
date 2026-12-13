//! Streaming Silero ONNX VAD, energy-based fallback, and speech segmentation.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use futures_util::StreamExt;
use ndarray::{ArrayD, ArrayView1, ArrayView2};
use ort::session::Session;
use ort::value::TensorRef;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const SAMPLE_RATE: i64 = 16_000;
const FRAME_SAMPLES: usize = 512;
const CONTEXT_SAMPLES: usize = 64;
const ENERGY_REFERENCE_RMS: f32 = 0.04;
const DEFAULT_THRESHOLD: f32 = 0.5;
const DEFAULT_NEGATIVE_THRESHOLD: f32 = DEFAULT_THRESHOLD - 0.15;
const DEFAULT_MIN_SPEECH_SECONDS: f64 = 0.25;
const MIN_SILENCE_AT_TARGET_SECONDS: f64 = 0.1;
const MAX_SPEECH_BOUNDARY_LOOKBACK_SECONDS: f64 = 1.5;
const MAX_SPEECH_BOUNDARY_LOOKBACK_FRACTION: f64 = 0.4;
const SILENCE_MAX_EXTENSION_SECONDS: f64 = 6.0;
const SMART_TURN_HARD_SILENCE_SECONDS: f64 = 3.0;
const SMART_TURN_MAX_EXTENSION_SECONDS: f64 = 8.0;
const SMART_TURN_ABSOLUTE_MAX_SECONDS: f64 = 30.0;
pub const MODEL_VERSION: &str = "v6.2.1";
const MODEL_REVISION: &str = "7e30209a3e901f9842f81b225f3e93d8199902b1";
const MODEL_URL: &str = "https://raw.githubusercontent.com/snakers4/silero-vad/7e30209a3e901f9842f81b225f3e93d8199902b1/src/silero_vad/data/silero_vad.onnx";
const MODEL_BYTES: u64 = 2_327_524;
const MODEL_SHA256: &str = "1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3";

#[derive(Clone)]
pub(crate) struct VadPreparer {
    model_path: PathBuf,
    managed: bool,
    sources: Arc<crate::downloads::DownloadSources>,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl VadPreparer {
    pub(crate) fn new(
        model_path: PathBuf,
        managed: bool,
        sources: Arc<crate::downloads::DownloadSources>,
    ) -> Self {
        Self {
            model_path,
            managed,
            sources,
            lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub(crate) fn is_ready(&self) -> bool {
        !self.managed || (self.model_path.is_file() && crate::ort_runtime::is_available())
    }

    pub(crate) async fn ensure_prepared(&self) -> Result<(), String> {
        if !self.managed {
            return Ok(());
        }
        let _guard = self.lock.lock().await;
        crate::ort_runtime::ensure_installed(&self.sources).await?;
        ensure_model_with_sources(&self.model_path, &self.sources).await
    }
}

#[derive(Clone, Debug, Default)]
pub struct VadRuntimeState {
    backend: Arc<AtomicU8>,
}

impl VadRuntimeState {
    pub fn backend(&self) -> &'static str {
        if self.backend.load(Ordering::Relaxed) == 1 {
            "silero-onnx"
        } else {
            "energy"
        }
    }

    pub fn model_version(&self) -> Option<&'static str> {
        (self.backend() == "silero-onnx").then_some(MODEL_VERSION)
    }

    fn set_silero(&self) {
        self.backend.store(1, Ordering::Relaxed);
    }

    fn set_energy(&self) {
        self.backend.store(0, Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub struct VoiceDetector {
    threshold: f32,
    speech_active: bool,
    backend: DetectorBackend,
    runtime: VadRuntimeState,
}

#[derive(Debug)]
enum DetectorBackend {
    Silero(Box<SileroVad>),
    Energy,
}

#[derive(Debug)]
struct SileroVad {
    session: Arc<Mutex<Session>>,
    state: ArrayD<f32>,
    context: [f32; CONTEXT_SAMPLES],
    input: Vec<f32>,
    sample_rate: [i64; 1],
}

#[derive(Clone)]
struct ValidatedSilero {
    path: PathBuf,
    bytes: u64,
    modified_nanos: i128,
}

struct CachedSilero {
    meta: ValidatedSilero,
    sessions: Vec<Arc<Mutex<Session>>>,
}

static SHARED_SILERO: Mutex<Option<CachedSilero>> = Mutex::new(None);
static NEXT_SILERO_SHARD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn clear_shared_silero() {
    if let Ok(mut guard) = SHARED_SILERO.lock() {
        *guard = None;
    }
}

struct VadJob {
    detector: Arc<Mutex<VoiceDetector>>,
    chunk: Vec<f32>,
    reply: tokio::sync::oneshot::Sender<Result<(Vec<f32>, bool), String>>,
}

fn silero_shard_count() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
}

fn vad_workers() -> &'static [std::sync::mpsc::Sender<VadJob>] {
    static WORKERS: std::sync::OnceLock<Vec<std::sync::mpsc::Sender<VadJob>>> =
        std::sync::OnceLock::new();
    WORKERS.get_or_init(|| {
        let count = silero_shard_count();
        (0..count)
            .map(|shard| {
                let (tx, rx) = std::sync::mpsc::channel::<VadJob>();
                std::thread::Builder::new()
                    .name(format!("vrcs-vad-{shard}"))
                    .spawn(move || {
                        crate::work_priority::lower_current_thread_priority();
                        while let Ok(job) = rx.recv() {
                            let result = job
                                .detector
                                .lock()
                                .map_err(|_| "VAD detector lock is poisoned".to_string())
                                .map(|mut detector| {
                                    let speech = detector.is_speech(&job.chunk);
                                    (job.chunk, speech)
                                });
                            let _ = job.reply.send(result);
                        }
                    })
                    .expect("spawn VAD worker thread");
                tx
            })
            .collect()
    })
}

pub(crate) async fn infer_silero(
    detector: Arc<Mutex<VoiceDetector>>,
    chunk: Vec<f32>,
) -> Result<(Vec<f32>, bool), String> {
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    let workers = vad_workers();
    let shard = (Arc::as_ptr(&detector) as usize / std::mem::align_of::<Mutex<VoiceDetector>>())
        % workers.len();
    workers[shard]
        .send(VadJob {
            detector,
            chunk,
            reply: reply_tx,
        })
        .map_err(|_| "VAD worker thread is unavailable".to_string())?;
    reply_rx
        .await
        .map_err(|_| "VAD inference task exited unexpectedly".to_string())?
}

fn modified_nanos(metadata: &std::fs::Metadata) -> i128 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos() as i128)
        .unwrap_or(0)
}

impl Default for VoiceDetector {
    fn default() -> Self {
        Self::energy(DEFAULT_THRESHOLD, VadRuntimeState::default())
    }
}

impl VoiceDetector {
    #[cfg(test)]
    pub fn load(model_path: &Path) -> Self {
        Self::load_with_runtime(model_path, VadRuntimeState::default())
    }

    pub fn load_with_runtime(model_path: &Path, runtime: VadRuntimeState) -> Self {
        if !model_path.is_file() {
            tracing::warn!(
                path = %model_path.display(),
                "Silero VAD model not found; using energy fallback"
            );
            return Self::energy(DEFAULT_THRESHOLD, runtime);
        }

        match SileroVad::load(model_path) {
            Ok(model) => {
                runtime.set_silero();
                Self {
                    threshold: DEFAULT_THRESHOLD,
                    speech_active: false,
                    backend: DetectorBackend::Silero(Box::new(model)),
                    runtime,
                }
            }
            Err(LoadError::ValidationFailed) => {
                tracing::warn!(
                    path = %model_path.display(),
                    version = MODEL_VERSION,
                    "Silero VAD model validation failed; using energy fallback"
                );
                Self::energy(DEFAULT_THRESHOLD, runtime)
            }
            Err(LoadError::ValidationError(error)) => {
                tracing::warn!(
                    path = %model_path.display(),
                    %error,
                    "Silero VAD model validation failed; using energy fallback"
                );
                Self::energy(DEFAULT_THRESHOLD, runtime)
            }
            Err(LoadError::Init(error)) => {
                tracing::warn!(
                    path = %model_path.display(),
                    %error,
                    "Silero VAD initialization failed; using energy fallback"
                );
                Self::energy(DEFAULT_THRESHOLD, runtime)
            }
        }
    }

    fn energy(threshold: f32, runtime: VadRuntimeState) -> Self {
        runtime.set_energy();
        Self {
            threshold,
            speech_active: false,
            backend: DetectorBackend::Energy,
            runtime,
        }
    }

    pub fn is_silero(&self) -> bool {
        matches!(self.backend, DetectorBackend::Silero(_))
    }

    #[cfg(test)]
    pub fn backend(&self) -> &'static str {
        match self.backend {
            DetectorBackend::Silero(_) => "silero-onnx",
            DetectorBackend::Energy => "energy",
        }
    }

    pub fn reset_state(&mut self) {
        self.speech_active = false;
        if let DetectorBackend::Silero(model) = &mut self.backend {
            model.state.fill(0.0);
            model.context.fill(0.0);
        }
    }

    pub fn is_speech(&mut self, samples: &[f32]) -> bool {
        let probability = match &mut self.backend {
            DetectorBackend::Silero(model) => match model.predict(samples) {
                Ok(probability) => probability,
                Err(error) => {
                    tracing::warn!(%error, "Silero VAD inference failed; using energy fallback");
                    self.backend = DetectorBackend::Energy;
                    self.runtime.set_energy();
                    energy_probability(samples)
                }
            },
            DetectorBackend::Energy => energy_probability(samples),
        };
        self.speech_active = if self.speech_active {
            probability >= DEFAULT_NEGATIVE_THRESHOLD
        } else {
            probability >= self.threshold
        };
        self.speech_active
    }
}

#[allow(dead_code)]
pub async fn ensure_model(model_path: &Path) -> Result<(), String> {
    let sources = crate::downloads::DownloadSources::default();
    ensure_model_with_sources(model_path, &sources).await
}

pub async fn ensure_model_with_sources(
    model_path: &Path,
    sources: &crate::downloads::DownloadSources,
) -> Result<(), String> {
    if model_file_is_valid(model_path).await? {
        return Ok(());
    }
    let parent = model_path.parent().ok_or_else(|| {
        format!(
            "Silero model path has no parent directory: {}",
            model_path.display()
        )
    })?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| format!("Failed to create Silero model directory: {error}"))?;
    let partial = model_path.with_extension("onnx.part");
    let _ = tokio::fs::remove_file(&partial).await;

    tracing::info!(
        version = MODEL_VERSION,
        revision = MODEL_REVISION,
        "downloading Silero VAD model"
    );
    let client = crate::downloads::client_builder()
        .build()
        .map_err(|error| error.to_string())?;
    let urls = sources.urls(MODEL_URL).await;
    let mut last_error = "No Silero model download source is available".to_string();
    for url in urls {
        match download_model(&client, &url, &partial, model_path).await {
            Ok(()) => {
                tracing::info!(version = MODEL_VERSION, "Silero VAD model ready");
                return Ok(());
            }
            Err(error) => {
                let _ = tokio::fs::remove_file(&partial).await;
                tracing::warn!(%error, "Silero VAD download source failed");
                last_error = error;
            }
        }
    }
    Err(last_error)
}

async fn download_model(
    client: &reqwest::Client,
    url: &str,
    partial: &Path,
    model_path: &Path,
) -> Result<(), String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Silero model download failed: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Silero model download failed: {error}"))?;
    if response
        .content_length()
        .is_some_and(|length| length != MODEL_BYTES)
    {
        return Err("Silero model download size does not match the pinned version".into());
    }

    let mut file = tokio::fs::File::create(partial)
        .await
        .map_err(|error| format!("Failed to create Silero temporary file: {error}"))?;
    let mut stream = response.bytes_stream();
    let mut downloaded = 0u64;
    let mut hasher = Sha256::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("Silero model download failed: {error}"))?;
        downloaded = downloaded
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| "Silero model size overflow".to_string())?;
        if downloaded > MODEL_BYTES {
            return Err("Silero model download exceeds the pinned version size".into());
        }
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("Failed to write Silero model: {error}"))?;
    }
    file.flush()
        .await
        .map_err(|error| format!("Failed to flush Silero model: {error}"))?;
    file.sync_all()
        .await
        .map_err(|error| format!("Failed to persist Silero model: {error}"))?;
    drop(file);

    let digest = crate::hex_lower(hasher.finalize());
    validate_model_metadata(downloaded, &digest)?;
    if cfg!(windows) && model_path.exists() {
        tokio::fs::remove_file(model_path)
            .await
            .map_err(|error| format!("Failed to replace invalid Silero model: {error}"))?;
    }
    tokio::fs::rename(partial, model_path)
        .await
        .map_err(|error| format!("Failed to install Silero model: {error}"))?;
    Ok(())
}

async fn model_file_is_valid(path: &Path) -> Result<bool, String> {
    let metadata = match tokio::fs::metadata(path).await {
        Ok(metadata) if metadata.is_file() && metadata.len() == MODEL_BYTES => metadata,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Failed to inspect Silero model: {error}")),
    };
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|error| format!("Failed to read Silero model: {error}"))?;
    debug_assert_eq!(metadata.len(), bytes.len() as u64);
    let digest = crate::hex_lower(Sha256::digest(&bytes));
    Ok(validate_model_metadata(bytes.len() as u64, &digest).is_ok())
}

fn validate_model_metadata(bytes: u64, sha256: &str) -> Result<(), String> {
    if bytes != MODEL_BYTES {
        return Err(format!(
            "Silero {MODEL_VERSION} model size mismatch: expected {MODEL_BYTES} bytes, found {bytes} bytes"
        ));
    }
    if sha256 != MODEL_SHA256 {
        return Err(format!(
            "Silero {MODEL_VERSION} model SHA-256 verification failed"
        ));
    }
    Ok(())
}

fn model_file_is_valid_sync(path: &Path) -> Result<bool, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("Failed to inspect Silero model: {error}"))?;
    if !metadata.is_file() || metadata.len() != MODEL_BYTES {
        return Ok(false);
    }
    let bytes =
        std::fs::read(path).map_err(|error| format!("Failed to read Silero model: {error}"))?;
    let digest = crate::hex_lower(Sha256::digest(&bytes));
    Ok(validate_model_metadata(bytes.len() as u64, &digest).is_ok())
}

enum LoadError {
    ValidationFailed,
    ValidationError(String),
    Init(String),
}

impl SileroVad {
    fn load_shared_session(model_path: &Path) -> Result<Arc<Mutex<Session>>, LoadError> {
        let metadata = std::fs::metadata(model_path).map_err(|error| {
            LoadError::ValidationError(format!("Failed to inspect Silero model: {error}"))
        })?;
        let bytes = metadata.len();
        let modified = modified_nanos(&metadata);
        {
            let guard = SHARED_SILERO
                .lock()
                .map_err(|_| LoadError::Init("Silero VAD validation cache lock poisoned".into()))?;
            if let Some(entry) = guard.as_ref()
                && entry.meta.path == model_path
                && entry.meta.bytes == bytes
                && entry.meta.modified_nanos == modified
            {
                let idx = NEXT_SILERO_SHARD.fetch_add(1, Ordering::Relaxed) % entry.sessions.len();
                return Ok(Arc::clone(&entry.sessions[idx]));
            }
        }
        match model_file_is_valid_sync(model_path) {
            Ok(true) => {}
            Ok(false) => return Err(LoadError::ValidationFailed),
            Err(error) => return Err(LoadError::ValidationError(error)),
        }
        let shard_count = silero_shard_count();
        let sessions = (|| -> ort::Result<Vec<Arc<Mutex<Session>>>> {
            let env = crate::ort_environment()?;
            let mut list = Vec::with_capacity(shard_count);
            for _ in 0..shard_count {
                let session = Session::builder(&env)?
                    .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)?
                    .with_intra_threads(1)?
                    .with_inter_threads(1)?
                    .with_parallel_execution(false)?
                    .with_intra_op_spinning(false)?
                    .with_inter_op_spinning(false)?
                    .commit_from_file(model_path)?;
                list.push(Arc::new(Mutex::new(session)));
            }
            Ok(list)
        })()
        .map_err(|error| LoadError::Init(error.to_string()))?;
        let mut guard = SHARED_SILERO
            .lock()
            .map_err(|_| LoadError::Init("Silero VAD validation cache lock poisoned".into()))?;
        if let Some(entry) = guard.as_ref()
            && entry.meta.path == model_path
            && entry.meta.bytes == bytes
            && entry.meta.modified_nanos == modified
        {
            let idx = NEXT_SILERO_SHARD.fetch_add(1, Ordering::Relaxed) % entry.sessions.len();
            return Ok(Arc::clone(&entry.sessions[idx]));
        }
        let first = Arc::clone(&sessions[0]);
        *guard = Some(CachedSilero {
            meta: ValidatedSilero {
                path: model_path.to_path_buf(),
                bytes,
                modified_nanos: modified,
            },
            sessions,
        });
        Ok(first)
    }

    fn load(model_path: &Path) -> Result<Self, LoadError> {
        let session = Self::load_shared_session(model_path)?;
        Ok(Self {
            session,
            state: ArrayD::zeros(vec![2, 1, 128]),
            context: [0.0; CONTEXT_SAMPLES],
            input: vec![0.0; CONTEXT_SAMPLES + FRAME_SAMPLES],
            sample_rate: [SAMPLE_RATE],
        })
    }

    fn predict(&mut self, samples: &[f32]) -> Result<f32, String> {
        self.input[..CONTEXT_SAMPLES].copy_from_slice(&self.context);
        let copied = samples.len().min(FRAME_SAMPLES);
        self.input[CONTEXT_SAMPLES..CONTEXT_SAMPLES + copied].copy_from_slice(&samples[..copied]);
        self.input[CONTEXT_SAMPLES + copied..].fill(0.0);

        let input_view = ArrayView2::from_shape((1, CONTEXT_SAMPLES + FRAME_SAMPLES), &self.input)
            .map_err(|error| error.to_string())?;
        let input = TensorRef::from_array_view(input_view).map_err(|error| error.to_string())?;
        let state =
            TensorRef::from_array_view(self.state.view()).map_err(|error| error.to_string())?;
        let sample_rate = TensorRef::from_array_view(ArrayView1::from(&self.sample_rate))
            .map_err(|error| error.to_string())?;

        let mut session = self
            .session
            .lock()
            .map_err(|_| "Silero VAD session lock poisoned".to_string())?;
        let outputs = session
            .run([(&*input).into(), (&*state).into(), (&*sample_rate).into()])
            .map_err(|error| error.to_string())?;
        let (state_shape, state_data) = outputs
            .get("stateN")
            .ok_or_else(|| "Silero VAD did not return stateN".to_string())?
            .try_extract_tensor::<f32>()
            .map_err(|error| error.to_string())?;
        let expected_shape = self.state.shape();
        if state_shape.len() == expected_shape.len()
            && state_shape
                .iter()
                .zip(expected_shape)
                .all(|(&got, &want)| got as usize == want)
        {
            self.state
                .as_slice_mut()
                .expect("contiguous Silero state")
                .copy_from_slice(state_data);
        } else {
            let shape = state_shape
                .iter()
                .map(|dimension| *dimension as usize)
                .collect::<Vec<_>>();
            self.state = ArrayD::from_shape_vec(shape, state_data.to_vec())
                .map_err(|error| error.to_string())?;
        }
        self.context
            .copy_from_slice(&self.input[self.input.len() - CONTEXT_SAMPLES..]);

        outputs
            .get("output")
            .ok_or_else(|| "Silero VAD did not return output".to_string())?
            .try_extract_tensor::<f32>()
            .map_err(|error| error.to_string())?
            .1
            .first()
            .copied()
            .ok_or_else(|| "Silero VAD returned an empty output".into())
    }
}

fn energy_probability(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mean_square =
        samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    (mean_square.sqrt() / ENERGY_REFERENCE_RMS).min(1.0)
}

#[derive(Debug)]
pub struct SpeechSegmenter {
    silence_samples: usize,
    hard_silence_samples: usize,
    min_silence_at_target_samples: usize,
    min_speech_samples: usize,
    preferred_boundary_start_samples: usize,
    absolute_max_samples: usize,
    smart_endpointing: bool,
    smart_window_samples: usize,
    active: bool,
    smart_audio: VecDeque<f32>,
    buffered_samples: usize,
    speech_samples: usize,
    silence_samples_seen: usize,
    candidate_ready: bool,
    candidate_pending: bool,
    generation: u64,
}

impl SpeechSegmenter {
    pub fn new(sample_rate: u32, silence_seconds: f64, max_speech_seconds: f64) -> Self {
        Self::with_min_speech_seconds(
            sample_rate,
            silence_seconds,
            DEFAULT_MIN_SPEECH_SECONDS,
            max_speech_seconds,
            false,
        )
    }

    pub fn smart(sample_rate: u32, silence_seconds: f64, max_speech_seconds: f64) -> Self {
        Self::with_min_speech_seconds(
            sample_rate,
            silence_seconds,
            DEFAULT_MIN_SPEECH_SECONDS,
            max_speech_seconds,
            true,
        )
    }

    fn with_min_speech_seconds(
        sample_rate: u32,
        silence_seconds: f64,
        min_speech_seconds: f64,
        max_speech_seconds: f64,
        smart_endpointing: bool,
    ) -> Self {
        let samples = |seconds: f64| (seconds * f64::from(sample_rate)) as usize;
        let max_extension_seconds = if smart_endpointing {
            SMART_TURN_MAX_EXTENSION_SECONDS
        } else {
            max_speech_seconds.min(SILENCE_MAX_EXTENSION_SECONDS)
        };
        let boundary_lookback_seconds = MAX_SPEECH_BOUNDARY_LOOKBACK_SECONDS
            .min(max_speech_seconds * MAX_SPEECH_BOUNDARY_LOOKBACK_FRACTION);
        Self {
            silence_samples: samples(silence_seconds),
            hard_silence_samples: samples(SMART_TURN_HARD_SILENCE_SECONDS),
            min_silence_at_target_samples: samples(MIN_SILENCE_AT_TARGET_SECONDS),
            min_speech_samples: samples(min_speech_seconds),
            preferred_boundary_start_samples: samples(
                max_speech_seconds - boundary_lookback_seconds,
            ),
            absolute_max_samples: samples(
                (max_speech_seconds + max_extension_seconds).min(SMART_TURN_ABSOLUTE_MAX_SECONDS),
            ),
            smart_endpointing,
            smart_window_samples: if smart_endpointing { samples(8.0) } else { 0 },
            active: false,
            smart_audio: VecDeque::new(),
            buffered_samples: 0,
            speech_samples: 0,
            silence_samples_seen: 0,
            candidate_ready: false,
            candidate_pending: false,
            generation: 0,
        }
    }

    fn push_smart_audio(&mut self, chunk: &[f32]) {
        if !self.smart_endpointing || self.smart_window_samples == 0 || chunk.is_empty() {
            return;
        }
        if chunk.len() >= self.smart_window_samples {
            self.smart_audio.clear();
            self.smart_audio
                .extend(&chunk[chunk.len() - self.smart_window_samples..]);
        } else {
            let overflow =
                (self.smart_audio.len() + chunk.len()).saturating_sub(self.smart_window_samples);
            if overflow > 0 {
                self.smart_audio.drain(..overflow);
            }
            self.smart_audio.extend(chunk);
        }
    }

    /// Accepts a PCM chunk and returns the segment sample count once trailing silence, a preferred boundary, or the hard limit is reached.
    pub fn push(&mut self, chunk: &[f32], speech: bool) -> Option<usize> {
        if speech {
            if self.candidate_pending {
                self.generation = self.generation.wrapping_add(1);
                self.candidate_pending = false;
                self.candidate_ready = false;
            }
            self.active = true;
            self.push_smart_audio(chunk);
            self.buffered_samples += chunk.len();
            self.speech_samples += chunk.len();
            self.silence_samples_seen = 0;
        } else if self.active {
            self.push_smart_audio(chunk);
            self.buffered_samples += chunk.len();
            self.silence_samples_seen += chunk.len();
        }

        let total = self.speech_samples + self.silence_samples_seen;
        let short_silence_near_target = self.speech_samples >= self.min_speech_samples
            && self.silence_samples_seen >= self.min_silence_at_target_samples
            && total >= self.preferred_boundary_start_samples;
        if self.smart_endpointing
            && !self.candidate_pending
            && (self.silence_samples_seen >= self.silence_samples || short_silence_near_target)
        {
            self.candidate_pending = true;
            self.candidate_ready = true;
            let reason = if self.silence_samples_seen >= self.silence_samples {
                "pause"
            } else {
                "target_window"
            };
            tracing::debug!(reason, "Smart Turn endpoint candidate");
        }
        let finished = if self.smart_endpointing {
            let hard_silence = self.silence_samples_seen >= self.hard_silence_samples;
            let absolute_max = self.buffered_samples >= self.absolute_max_samples;
            if hard_silence || absolute_max {
                let reason = if hard_silence {
                    "hard_silence"
                } else {
                    "absolute_max"
                };
                tracing::debug!(reason, "Smart Turn segment ended by safety limit");
            }
            hard_silence || absolute_max
        } else {
            self.silence_samples_seen >= self.silence_samples
                || short_silence_near_target
                || self.buffered_samples >= self.absolute_max_samples
        };
        if !finished {
            return None;
        }
        self.finish()
    }

    pub fn take_candidate(&mut self) -> Option<(u64, Vec<f32>)> {
        if !self.candidate_ready {
            return None;
        }
        self.candidate_ready = false;
        let mut audio = Vec::with_capacity(self.smart_audio.len());
        let (first, second) = self.smart_audio.as_slices();
        audio.extend_from_slice(first);
        audio.extend_from_slice(second);
        Some((self.generation, audio))
    }

    pub fn complete_candidate(&mut self, generation: u64) -> Option<Option<usize>> {
        (self.candidate_pending && self.generation == generation).then(|| self.finish())
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn reset(&mut self) {
        if self.active || self.candidate_pending {
            self.generation = self.generation.wrapping_add(1);
        }
        self.active = false;
        self.smart_audio.clear();
        self.buffered_samples = 0;
        self.speech_samples = 0;
        self.silence_samples_seen = 0;
        self.candidate_ready = false;
        self.candidate_pending = false;
    }

    fn finish(&mut self) -> Option<usize> {
        let valid = self.speech_samples >= self.min_speech_samples;
        let segment_len = valid.then_some(self.buffered_samples);
        self.reset();
        segment_len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_detector_distinguishes_speech_from_silence() {
        let mut detector = VoiceDetector::default();
        assert_eq!(detector.backend(), "energy");
        assert!(!detector.is_speech(&[0.0; 512]));
        assert!(detector.is_speech(&[0.04; 512]));
    }

    #[test]
    fn detector_uses_hysteresis_after_speech_starts() {
        let mut detector = VoiceDetector::default();

        assert!(detector.is_speech(&[0.04; 512]));
        assert!(detector.is_speech(&[0.016; 512]));
        assert!(!detector.is_speech(&[0.012; 512]));
    }

    #[test]
    fn missing_model_uses_energy_fallback() {
        let detector = VoiceDetector::load(Path::new("missing-silero-vad.onnx"));
        assert_eq!(detector.backend(), "energy");
    }

    #[test]
    #[ignore = "requires a real model specified by VRCS_SILERO_MODEL"]
    fn silero_model_runs_when_provided() {
        let path = std::env::var("VRCS_SILERO_MODEL").expect("VRCS_SILERO_MODEL");
        let mut detector = VoiceDetector::load(Path::new(&path));
        assert_eq!(detector.backend(), "silero-onnx");
        assert!(!detector.is_speech(&[0.0; FRAME_SAMPLES]));
    }

    #[test]
    fn segmenter_emits_after_silence() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.2, 0.1, 6.0, false);
        let speech = [1.0; 10];
        let silence = [0.0; 10];

        assert!(segmenter.push(&speech, true).is_none());
        assert!(segmenter.push(&silence, false).is_none());
        assert_eq!(segmenter.push(&silence, false).unwrap(), 30);
    }

    #[test]
    fn segmenter_drops_short_noise() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.1, 0.25, 6.0, false);
        assert!(segmenter.push(&[1.0; 10], true).is_none());
        assert!(segmenter.push(&[0.0; 10], false).is_none());
    }

    #[test]
    fn segmenter_treats_the_configured_maximum_as_a_soft_target() {
        let mut segmenter = SpeechSegmenter::new(100, 0.4, 6.0);
        for _ in 0..11 {
            assert!(segmenter.push(&[1.0; 100], true).is_none());
        }
        assert_eq!(segmenter.push(&[1.0; 100], true).unwrap(), 1200);
    }

    #[test]
    fn segmenter_ends_at_a_short_pause_after_the_soft_target() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.4, 0.1, 1.0, false);

        assert!(segmenter.push(&[1.0; 100], true).is_none());
        assert_eq!(segmenter.push(&[0.0; 10], false).unwrap(), 110);
    }

    #[test]
    fn segmenter_prefers_a_short_silence_near_the_maximum() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.4, 0.1, 1.0, false);

        assert!(segmenter.push(&[1.0; 60], true).is_none());
        assert_eq!(segmenter.push(&[0.0; 10], false).unwrap(), 70);
    }

    #[test]
    fn segmenter_ignores_a_short_silence_well_before_the_maximum() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.4, 0.1, 1.0, false);

        assert!(segmenter.push(&[1.0; 40], true).is_none());
        assert!(segmenter.push(&[0.0; 10], false).is_none());
    }

    #[test]
    fn smart_segmenter_waits_for_a_completion_decision() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.2, 0.1, 6.0, true);
        assert!(segmenter.push(&[1.0; 10], true).is_none());
        assert!(segmenter.push(&[0.0; 20], false).is_none());

        let (generation, audio) = segmenter.take_candidate().unwrap();
        assert_eq!(audio.len(), 30);
        assert_eq!(
            segmenter.complete_candidate(generation).unwrap().unwrap(),
            30
        );
        assert!(!segmenter.is_active());
    }

    #[test]
    fn resumed_speech_invalidates_a_smart_turn_result() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.2, 0.1, 6.0, true);
        assert!(segmenter.push(&[1.0; 10], true).is_none());
        assert!(segmenter.push(&[0.0; 20], false).is_none());
        let (generation, _) = segmenter.take_candidate().unwrap();
        assert!(segmenter.push(&[1.0; 10], true).is_none());
        assert!(segmenter.complete_candidate(generation).is_none());
        assert!(segmenter.is_active());
    }

    #[test]
    fn smart_segmenter_finishes_after_hard_silence_without_a_result() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.2, 0.1, 6.0, true);
        assert!(segmenter.push(&[1.0; 10], true).is_none());
        assert!(segmenter.push(&[0.0; 20], false).is_none());
        assert_eq!(segmenter.push(&[0.0; 280], false).unwrap(), 310);
        assert!(!segmenter.is_active());
    }

    #[test]
    fn smart_segmenter_treats_the_configured_maximum_as_soft() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.4, 0.1, 1.0, true);
        assert!(segmenter.push(&[1.0; 100], true).is_none());
        assert!(segmenter.push(&[0.0; 10], false).is_none());

        let (generation, audio) = segmenter.take_candidate().unwrap();
        assert_eq!(audio.len(), 110);
        assert!(segmenter.push(&[1.0; 10], true).is_none());
        assert!(segmenter.complete_candidate(generation).is_none());
        assert!(segmenter.is_active());
    }

    #[test]
    fn smart_segmenter_enforces_an_absolute_maximum() {
        let mut segmenter = SpeechSegmenter::with_min_speech_seconds(100, 0.4, 0.1, 1.0, true);
        assert_eq!(segmenter.push(&[1.0; 900], true).unwrap(), 900);
        assert!(!segmenter.is_active());
    }

    #[test]
    fn validates_pinned_model_metadata() {
        assert!(validate_model_metadata(MODEL_BYTES, MODEL_SHA256).is_ok());
        assert!(validate_model_metadata(MODEL_BYTES - 1, MODEL_SHA256).is_err());
        assert!(validate_model_metadata(MODEL_BYTES, "invalid").is_err());
    }

    #[test]
    fn runtime_state_tracks_the_active_backend() {
        let runtime = VadRuntimeState::default();
        assert_eq!(runtime.backend(), "energy");
        assert_eq!(runtime.model_version(), None);
        runtime.set_silero();
        assert_eq!(runtime.backend(), "silero-onnx");
        assert_eq!(runtime.model_version(), Some(MODEL_VERSION));
        runtime.set_energy();
        assert_eq!(runtime.backend(), "energy");
    }
}
