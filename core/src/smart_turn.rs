//! Smart Turn v3.2 model preparation and native ONNX inference.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use futures_util::StreamExt;
use ndarray::Array3;
use ort::session::Session;
use ort::value::Value;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const SAMPLE_RATE: usize = 16_000;
const AUDIO_SECONDS: usize = 8;
const AUDIO_SAMPLES: usize = SAMPLE_RATE * AUDIO_SECONDS;
const N_FFT: usize = 400;
const HOP_LENGTH: usize = 160;
const N_MELS: usize = 80;
const N_FRAMES: usize = 800;
const MEL_FLOOR: f32 = 1e-10;
const NORM_VARIANCE_EPS: f32 = 1e-7;

pub const MODEL_VERSION: &str = "v3.2-cpu";
pub const MODEL_FILENAME: &str = "smart-turn-v3.2-cpu.onnx";
pub const COMPLETION_THRESHOLD: f32 = 0.5;
const MODEL_REVISION: &str = "f766f81d3cfdf7737ac64aad813d91bbfd56bf93";
const MODEL_URL: &str = "https://huggingface.co/pipecat-ai/smart-turn-v3/resolve/f766f81d3cfdf7737ac64aad813d91bbfd56bf93/smart-turn-v3.2-cpu.onnx";
const MODEL_BYTES: u64 = 8_679_182;
const MODEL_SHA256: &str = "2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f";

#[derive(Clone)]
pub struct SmartTurnRuntime {
    model_path: Arc<PathBuf>,
    analyzer: Arc<Mutex<Option<SmartTurnAnalyzer>>>,
    features: Arc<OnceLock<WhisperFeatures>>,
    prepare_lock: Arc<tokio::sync::Mutex<()>>,
    infer_slots: Arc<tokio::sync::Semaphore>,
    sources: Arc<crate::downloads::DownloadSources>,
}

impl SmartTurnRuntime {
    pub fn new(model_path: PathBuf) -> Self {
        Self {
            model_path: Arc::new(model_path),
            analyzer: Arc::new(Mutex::new(None)),
            features: Arc::new(OnceLock::new()),
            prepare_lock: Arc::new(tokio::sync::Mutex::new(())),
            infer_slots: Arc::new(tokio::sync::Semaphore::new(1)),
            sources: Arc::new(crate::downloads::DownloadSources::new(Default::default())),
        }
    }

    pub(crate) fn with_download_sources(
        mut self,
        sources: Arc<crate::downloads::DownloadSources>,
    ) -> Self {
        self.sources = sources;
        self
    }

    pub async fn prepare(&self) -> Result<(), String> {
        if self.analyzer.lock().is_ok_and(|guard| guard.is_some()) {
            return Ok(());
        }
        let _guard = self.prepare_lock.lock().await;
        if self.analyzer.lock().is_ok_and(|guard| guard.is_some()) {
            return Ok(());
        }
        crate::ort_runtime::ensure_installed(&self.sources).await?;
        ensure_model(&self.model_path, &self.sources).await?;
        let analyzer = Arc::clone(&self.analyzer);
        let model_path = Arc::clone(&self.model_path);
        tokio::task::spawn_blocking(move || {
            let mut analyzer = analyzer
                .lock()
                .map_err(|_| "Smart Turn runtime lock is poisoned".to_string())?;
            if analyzer.is_none() {
                *analyzer = Some(SmartTurnAnalyzer::load(&model_path)?);
            }
            Ok(())
        })
        .await
        .map_err(|error| format!("Smart Turn initialization task failed: {error}"))?
    }

    pub async fn predict(&self, audio: Vec<f32>) -> Result<f32, String> {
        let _permit = self
            .infer_slots
            .acquire()
            .await
            .map_err(|_| "Smart Turn inference semaphore closed".to_string())?;
        let analyzer = Arc::clone(&self.analyzer);
        let features = Arc::clone(&self.features);
        let model_path = Arc::clone(&self.model_path);
        tokio::task::spawn_blocking(move || {
            let _prio = crate::work_priority::enter_cpu_below_normal_thread();
            let input_features = features.get_or_init(WhisperFeatures::new).compute(&audio)?;
            let mut analyzer = analyzer
                .lock()
                .map_err(|_| "Smart Turn runtime lock is poisoned".to_string())?;
            if analyzer.is_none() {
                *analyzer = Some(SmartTurnAnalyzer::load(&model_path)?);
            }
            analyzer
                .as_mut()
                .expect("Smart Turn analyzer initialized")
                .predict_features(input_features)
        })
        .await
        .map_err(|error| format!("Smart Turn inference task failed: {error}"))?
    }

    pub(crate) fn unload(&self) {
        let Ok(_permit) = self.infer_slots.try_acquire() else {
            return;
        };
        if let Ok(mut analyzer) = self.analyzer.lock() {
            *analyzer = None;
        }
    }
}

struct SmartTurnAnalyzer {
    session: Session,
}

impl SmartTurnAnalyzer {
    fn load(model_path: &Path) -> Result<Self, String> {
        if !model_file_is_valid_sync(model_path)? {
            return Err(format!(
                "Smart Turn {MODEL_VERSION} model is missing or invalid"
            ));
        }
        let session = (|| -> ort::Result<Session> {
            let env = crate::ort_environment()?;
            Session::builder(&env)?
                .with_intra_threads(2)?
                .with_inter_threads(1)?
                .with_parallel_execution(false)?
                .with_intra_op_spinning(false)?
                .with_inter_op_spinning(false)?
                .commit_from_file(model_path)
        })()
        .map_err(|error| format!("Failed to initialize Smart Turn: {error}"))?;
        Ok(Self { session })
    }

    fn predict_features(&mut self, features: Vec<f32>) -> Result<f32, String> {
        let input = Array3::from_shape_vec((1, N_MELS, N_FRAMES), features)
            .map_err(|error| error.to_string())?;
        let input = Value::from_array(input).map_err(|error| error.to_string())?;
        let outputs = self
            .session
            .run(ort::inputs!["input_features" => input])
            .map_err(|error| format!("Smart Turn inference failed: {error}"))?;
        outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|error| error.to_string())?
            .1
            .first()
            .copied()
            .ok_or_else(|| "Smart Turn returned an empty output".into())
    }
}

struct MelFilter {
    start_bin: usize,
    weights: Vec<f64>,
}

struct Fft400 {
    w20: [(f64, f64); 20],
    twiddle: [[(f64, f64); 20]; 20],
}

impl Fft400 {
    fn new() -> Self {
        let w20 = std::array::from_fn(|m| {
            let angle = -std::f64::consts::TAU * m as f64 / 20.0;
            (angle.cos(), angle.sin())
        });
        let twiddle = std::array::from_fn(|n1| {
            std::array::from_fn(|k1| {
                let angle = -std::f64::consts::TAU * (n1 * k1) as f64 / N_FFT as f64;
                (angle.cos(), angle.sin())
            })
        });
        Self { w20, twiddle }
    }

    fn power_spectrum(&self, input: &[f64; N_FFT], power: &mut [f64; N_FFT / 2 + 1]) {
        let mut stage1 = [[(0.0_f64, 0.0_f64); 20]; 20];
        for n1 in 0..20 {
            for k1 in 0..20 {
                let mut re = 0.0;
                let mut im = 0.0;
                for n2 in 0..20 {
                    let x = input[n1 + 20 * n2];
                    let (wr, wi) = self.w20[(n2 * k1) % 20];
                    re += x * wr;
                    im += x * wi;
                }
                let (tr, ti) = self.twiddle[n1][k1];
                stage1[n1][k1] = (re * tr - im * ti, re * ti + im * tr);
            }
        }
        for k2 in 0..=10 {
            let k1_limit = if k2 == 10 { 1 } else { 20 };
            for k1 in 0..k1_limit {
                let mut re = 0.0;
                let mut im = 0.0;
                for n1 in 0..20 {
                    let (ar, ai) = stage1[n1][k1];
                    let (wr, wi) = self.w20[(n1 * k2) % 20];
                    re += ar * wr - ai * wi;
                    im += ar * wi + ai * wr;
                }
                power[k1 + 20 * k2] = re * re + im * im;
            }
        }
    }
}

struct WhisperFeatures {
    fft: Fft400,
    hann: [f64; N_FFT],
    mel_filters: Vec<MelFilter>,
}

impl WhisperFeatures {
    fn new() -> Self {
        Self {
            fft: Fft400::new(),
            hann: std::array::from_fn(|index| {
                0.5 - 0.5 * (std::f64::consts::TAU * index as f64 / N_FFT as f64).cos()
            }),
            mel_filters: build_mel_filters(),
        }
    }

    fn compute(&self, audio: &[f32]) -> Result<Vec<f32>, String> {
        let left_zeros = AUDIO_SAMPLES.saturating_sub(audio.len());
        let const_prefix_len = (left_zeros > N_FFT / 2).then_some(N_FFT / 2 + left_zeros);
        let mut waveform = fixed_audio_window(audio);
        normalize(&mut waveform);
        let padded = reflect_pad(&waveform, N_FFT / 2);
        let mut mel = vec![0.0_f64; N_MELS * (N_FRAMES + 1)];
        let mut windowed = [0.0_f64; N_FFT];
        let mut power = [0.0_f64; N_FFT / 2 + 1];
        let mut has_const_mel = false;

        for frame in 0..=N_FRAMES {
            let start = frame * HOP_LENGTH;
            if const_prefix_len.is_some_and(|limit| start + N_FFT <= limit) && has_const_mel {
                for mel_index in 0..N_MELS {
                    let offset = mel_index * (N_FRAMES + 1);
                    mel[offset + frame] = mel[offset];
                }
                continue;
            }
            for index in 0..N_FFT {
                windowed[index] = f64::from(padded[start + index]) * self.hann[index];
            }
            self.fft.power_spectrum(&windowed, &mut power);
            for (mel_index, filter) in self.mel_filters.iter().enumerate() {
                let value = power[filter.start_bin..filter.start_bin + filter.weights.len()]
                    .iter()
                    .zip(&filter.weights)
                    .map(|(p, w)| p * w)
                    .sum::<f64>()
                    .max(f64::from(MEL_FLOOR))
                    .log10();
                mel[mel_index * (N_FRAMES + 1) + frame] = value;
            }
            if frame == 0 && const_prefix_len.is_some_and(|limit| N_FFT <= limit) {
                has_const_mel = true;
            }
        }

        let maximum = mel.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if !maximum.is_finite() {
            return Err("Smart Turn feature extraction produced invalid values".into());
        }
        let floor = maximum - 8.0;
        let mut output = Vec::with_capacity(N_MELS * N_FRAMES);
        for mel_index in 0..N_MELS {
            let offset = mel_index * (N_FRAMES + 1);
            output.extend(
                mel[offset..offset + N_FRAMES]
                    .iter()
                    .map(|value| ((value.max(floor) + 4.0) / 4.0) as f32),
            );
        }
        Ok(output)
    }
}

fn fixed_audio_window(audio: &[f32]) -> Vec<f32> {
    if audio.len() >= AUDIO_SAMPLES {
        return audio[audio.len() - AUDIO_SAMPLES..].to_vec();
    }
    let mut output = vec![0.0; AUDIO_SAMPLES - audio.len()];
    output.extend_from_slice(audio);
    output
}

fn normalize(audio: &mut [f32]) {
    let mean = audio.iter().sum::<f32>() / audio.len() as f32;
    let variance = audio
        .iter()
        .map(|sample| {
            let centered = sample - mean;
            centered * centered
        })
        .sum::<f32>()
        / audio.len() as f32;
    let scale = (variance + NORM_VARIANCE_EPS).sqrt();
    for sample in audio {
        *sample = (*sample - mean) / scale;
    }
}

fn reflect_pad(audio: &[f32], padding: usize) -> Vec<f32> {
    let mut output = Vec::with_capacity(audio.len() + padding * 2);
    output.extend((1..=padding).rev().map(|index| audio[index]));
    output.extend_from_slice(audio);
    output.extend((1..=padding).map(|index| audio[audio.len() - 1 - index]));
    output
}

fn hertz_to_mel(frequency: f64) -> f64 {
    if frequency < 1_000.0 {
        3.0 * frequency / 200.0
    } else {
        15.0 + (frequency / 1_000.0).ln() * (27.0 / 6.4_f64.ln())
    }
}

fn mel_to_hertz(mel: f64) -> f64 {
    if mel < 15.0 {
        200.0 * mel / 3.0
    } else {
        1_000.0 * ((6.4_f64.ln() / 27.0) * (mel - 15.0)).exp()
    }
}

fn build_mel_filters() -> Vec<MelFilter> {
    let mel_min = hertz_to_mel(0.0);
    let mel_max = hertz_to_mel(SAMPLE_RATE as f64 / 2.0);
    let mel_points = (0..N_MELS + 2)
        .map(|index| {
            mel_to_hertz(mel_min + (mel_max - mel_min) * index as f64 / (N_MELS + 1) as f64)
        })
        .collect::<Vec<_>>();
    let bins = N_FFT / 2 + 1;
    let mut filters = Vec::with_capacity(N_MELS);
    for mel_index in 0..N_MELS {
        let left = mel_points[mel_index];
        let center = mel_points[mel_index + 1];
        let right = mel_points[mel_index + 2];
        let normalization = 2.0 / (right - left);
        let mut start_bin = None;
        let mut end_bin = 0;
        let mut row = vec![0.0_f64; bins];
        for (bin, weight_slot) in row.iter_mut().enumerate() {
            let frequency = bin as f64 * (SAMPLE_RATE as f64 / 2.0) / (bins - 1) as f64;
            let down = (frequency - left) / (center - left);
            let up = (right - frequency) / (right - center);
            let weight = down.min(up).max(0.0) * normalization;
            *weight_slot = weight;
            if weight > 0.0 {
                if start_bin.is_none() {
                    start_bin = Some(bin);
                }
                end_bin = bin + 1;
            }
        }
        filters.push(match start_bin {
            Some(start) => MelFilter {
                start_bin: start,
                weights: row[start..end_bin].to_vec(),
            },
            None => MelFilter {
                start_bin: 0,
                weights: Vec::new(),
            },
        });
    }
    filters
}

async fn ensure_model(
    model_path: &Path,
    sources: &crate::downloads::DownloadSources,
) -> Result<(), String> {
    if model_file_is_valid(model_path).await? {
        return Ok(());
    }
    let parent = model_path.parent().ok_or_else(|| {
        format!(
            "Smart Turn model path has no parent directory: {}",
            model_path.display()
        )
    })?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| format!("Failed to create Smart Turn model directory: {error}"))?;
    let partial = model_path.with_extension("onnx.part");
    let _ = tokio::fs::remove_file(&partial).await;

    tracing::info!(
        version = MODEL_VERSION,
        revision = MODEL_REVISION,
        "downloading Smart Turn model"
    );
    let client = crate::downloads::client_builder()
        .build()
        .map_err(|error| error.to_string())?;
    let mut last_error = "No Smart Turn model download source is available".to_string();
    for url in sources.urls(MODEL_URL).await {
        match download_model(&client, &url, &partial, model_path).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = tokio::fs::remove_file(&partial).await;
                tracing::warn!(%error, "Smart Turn model download source failed");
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
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("Smart Turn model download failed: {}", error.without_url()))?;
    if response
        .content_length()
        .is_some_and(|length| length != MODEL_BYTES)
    {
        return Err("Smart Turn model download size does not match the pinned version".into());
    }

    let mut file = tokio::fs::File::create(partial)
        .await
        .map_err(|error| format!("Failed to create Smart Turn temporary file: {error}"))?;
    let mut stream = response.bytes_stream();
    let mut downloaded = 0u64;
    let mut hasher = Sha256::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            format!("Smart Turn model download failed: {}", error.without_url())
        })?;
        downloaded = downloaded
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| "Smart Turn model size overflow".to_string())?;
        if downloaded > MODEL_BYTES {
            return Err("Smart Turn model download exceeds the pinned version size".into());
        }
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("Failed to write Smart Turn model: {error}"))?;
    }
    file.flush()
        .await
        .map_err(|error| format!("Failed to flush Smart Turn model: {error}"))?;
    file.sync_all()
        .await
        .map_err(|error| format!("Failed to persist Smart Turn model: {error}"))?;
    drop(file);

    let digest = format!("{:x}", hasher.finalize());
    validate_model_metadata(downloaded, &digest)?;
    if cfg!(windows) && model_path.exists() {
        tokio::fs::remove_file(model_path)
            .await
            .map_err(|error| format!("Failed to replace invalid Smart Turn model: {error}"))?;
    }
    tokio::fs::rename(partial, model_path)
        .await
        .map_err(|error| format!("Failed to install Smart Turn model: {error}"))?;
    Ok(())
}

async fn model_file_is_valid(path: &Path) -> Result<bool, String> {
    let metadata = match tokio::fs::metadata(path).await {
        Ok(metadata) if metadata.is_file() && metadata.len() == MODEL_BYTES => metadata,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Failed to inspect Smart Turn model: {error}")),
    };
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|error| format!("Failed to read Smart Turn model: {error}"))?;
    debug_assert_eq!(metadata.len(), bytes.len() as u64);
    let digest = format!("{:x}", Sha256::digest(&bytes));
    Ok(validate_model_metadata(bytes.len() as u64, &digest).is_ok())
}

fn model_file_is_valid_sync(path: &Path) -> Result<bool, String> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() && metadata.len() == MODEL_BYTES => metadata,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Failed to inspect Smart Turn model: {error}")),
    };
    let bytes =
        std::fs::read(path).map_err(|error| format!("Failed to read Smart Turn model: {error}"))?;
    debug_assert_eq!(metadata.len(), bytes.len() as u64);
    let digest = format!("{:x}", Sha256::digest(&bytes));
    Ok(validate_model_metadata(bytes.len() as u64, &digest).is_ok())
}

fn validate_model_metadata(bytes: u64, sha256: &str) -> Result<(), String> {
    if bytes != MODEL_BYTES {
        return Err(format!(
            "Smart Turn {MODEL_VERSION} model size mismatch: expected {MODEL_BYTES} bytes, found {bytes} bytes"
        ));
    }
    if sha256 != MODEL_SHA256 {
        return Err(format!(
            "Smart Turn {MODEL_VERSION} model SHA-256 verification failed"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_is_left_padded_and_keeps_the_latest_eight_seconds() {
        let padded = fixed_audio_window(&[1.0, 2.0]);
        assert_eq!(padded.len(), AUDIO_SAMPLES);
        assert_eq!(&padded[AUDIO_SAMPLES - 2..], &[1.0, 2.0]);

        let long = (0..AUDIO_SAMPLES + 2)
            .map(|value| value as f32)
            .collect::<Vec<_>>();
        let truncated = fixed_audio_window(&long);
        assert_eq!(truncated[0], 2.0);
        assert_eq!(truncated.len(), AUDIO_SAMPLES);
    }

    #[test]
    fn feature_extractor_returns_the_model_shape() {
        let features = WhisperFeatures::new()
            .compute(&vec![0.0; SAMPLE_RATE])
            .unwrap();
        assert_eq!(features.len(), N_MELS * N_FRAMES);
        assert!(features.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn fft400_matches_direct_dft_power_spectrum() {
        let input: [f64; N_FFT] =
            std::array::from_fn(|i| (0.17 * i as f64).sin() + 0.35 * (0.61 * i as f64).cos());
        let mut power = [0.0_f64; N_FFT / 2 + 1];
        Fft400::new().power_spectrum(&input, &mut power);
        for (k, &got) in power.iter().enumerate() {
            let (mut re, mut im) = (0.0_f64, 0.0_f64);
            for (n, &x) in input.iter().enumerate() {
                let angle = -std::f64::consts::TAU * (n * k) as f64 / N_FFT as f64;
                re += x * angle.cos();
                im += x * angle.sin();
            }
            assert!((got - (re * re + im * im)).abs() < 1e-9, "bin {k}");
        }
    }

    #[test]
    fn validates_pinned_model_metadata() {
        assert!(validate_model_metadata(MODEL_BYTES, MODEL_SHA256).is_ok());
        assert!(validate_model_metadata(MODEL_BYTES - 1, MODEL_SHA256).is_err());
        assert!(validate_model_metadata(MODEL_BYTES, "bad").is_err());
    }

    #[tokio::test]
    async fn download_errors_do_not_expose_signed_urls() {
        use axum::{Router, http::StatusCode, routing::get};
        let app = Router::new()
            .route(
                "/repo",
                get(|| async {
                    axum::response::Redirect::temporary("/cdn?auth_key=test-signature")
                }),
            )
            .route("/cdn", get(|| async { StatusCode::FORBIDDEN }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(MODEL_FILENAME);
        let error = download_model(
            &crate::http_client(),
            &format!("http://{address}/repo"),
            &path.with_extension("onnx.part"),
            &path,
        )
        .await
        .unwrap_err();
        server.abort();
        assert!(error.contains("403"));
        assert!(!error.contains("auth_key"));
        assert!(!error.contains("test-signature"));
        assert!(!path.exists());
    }

    #[tokio::test]
    #[ignore = "downloads the pinned 8.7 MB Smart Turn model from ModelScope"]
    async fn live_modelscope_download_passes_integrity_checks() {
        let sources =
            crate::downloads::DownloadSources::new(crate::config::ModelDownloadSource::Mirror);
        let urls = sources.urls(MODEL_URL).await;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(MODEL_FILENAME);
        let partial = path.with_extension("onnx.part");
        let client = crate::downloads::client_builder().build().unwrap();
        // Do not allow an official-source fallback to hide a broken mirror.
        download_model(&client, &urls[0], &partial, &path)
            .await
            .unwrap();
        assert!(model_file_is_valid(&path).await.unwrap());
        assert!(!partial.exists());
    }

    #[tokio::test]
    #[ignore = "requires a real model specified by VRCS_SMART_TURN_MODEL"]
    async fn model_runs_when_provided() {
        let path = std::env::var("VRCS_SMART_TURN_MODEL").expect("VRCS_SMART_TURN_MODEL");
        let runtime = SmartTurnRuntime::new(PathBuf::from(path));
        runtime.prepare().await.unwrap();
        let probability = runtime.predict(vec![0.0; SAMPLE_RATE]).await.unwrap();
        assert!((0.0..=1.0).contains(&probability));
    }
}
