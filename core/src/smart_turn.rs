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
        let features = Arc::clone(&self.features);
        let input_features = tokio::task::spawn_blocking(move || {
            let _prio = crate::work_priority::enter_cpu_below_normal_thread();
            features.get_or_init(WhisperFeatures::new).compute(&audio)
        })
        .await
        .map_err(|error| format!("Smart Turn feature task failed: {error}"))??;

        let _permit = self
            .infer_slots
            .acquire()
            .await
            .map_err(|_| "Smart Turn inference semaphore closed".to_string())?;
        let analyzer = Arc::clone(&self.analyzer);
        let model_path = Arc::clone(&self.model_path);
        tokio::task::spawn_blocking(move || {
            let _prio = crate::work_priority::enter_cpu_below_normal_thread();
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
    weights: Vec<f32>,
}

#[derive(Clone, Copy)]
struct C32(f32, f32);

impl C32 {
    #[inline(always)]
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0, self.1 + o.1)
    }
    #[inline(always)]
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0, self.1 - o.1)
    }
    #[inline(always)]
    fn mul(self, o: Self) -> Self {
        Self(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    #[inline(always)]
    fn scale(self, s: f32) -> Self {
        Self(self.0 * s, self.1 * s)
    }
    #[inline(always)]
    fn mul_neg_i(self) -> Self {
        Self(self.1, -self.0)
    }
    #[inline(always)]
    fn mul_pos_i(self) -> Self {
        Self(-self.1, self.0)
    }
    #[inline(always)]
    fn norm_sq(self) -> f32 {
        self.0 * self.0 + self.1 * self.1
    }
}

#[inline(always)]
fn dft4(x: [C32; 4]) -> [C32; 4] {
    let t0 = x[0].add(x[2]);
    let t1 = x[0].sub(x[2]);
    let t2 = x[1].add(x[3]);
    let t3 = x[1].sub(x[3]);
    [
        t0.add(t2),
        t1.add(t3.mul_neg_i()),
        t0.sub(t2),
        t1.add(t3.mul_pos_i()),
    ]
}

#[inline(always)]
fn dft5(x: [C32; 5]) -> [C32; 5] {
    // cos(2pi/5), sin(2pi/5), cos(4pi/5), sin(4pi/5)
    const C1: f32 = 0.309_017;
    const S1: f32 = 0.951_056_54;
    const C2: f32 = -0.809_017;
    const S2: f32 = 0.587_785_24;

    let t1 = x[1].add(x[4]);
    let t2 = x[2].add(x[3]);
    let t3 = x[1].sub(x[4]);
    let t4 = x[2].sub(x[3]);
    let y0 = x[0].add(t1).add(t2);
    let r1 = x[0].add(t1.scale(C1)).add(t2.scale(C2));
    let r2 = x[0].add(t1.scale(C2)).add(t2.scale(C1));
    let i1 = t3.scale(S1).add(t4.scale(S2)).mul_neg_i();
    let i2 = t3.scale(S2).sub(t4.scale(S1)).mul_neg_i();
    [y0, r1.add(i1), r2.add(i2), r2.sub(i2), r1.sub(i1)]
}

struct Fft400 {
    tw16: [[C32; 4]; 4],
    tw25: [[C32; 5]; 5],
    tw400: [[C32; 25]; 16],
}

impl Fft400 {
    fn new() -> Self {
        let tw = |n: usize, d: f64| {
            let angle = -std::f64::consts::TAU * n as f64 / d;
            C32(angle.cos() as f32, angle.sin() as f32)
        };
        Self {
            tw16: std::array::from_fn(|b| std::array::from_fn(|d| tw(b * d, 16.0))),
            tw25: std::array::from_fn(|b| std::array::from_fn(|d| tw(b * d, 25.0))),
            tw400: std::array::from_fn(|k1| std::array::from_fn(|n2| tw(k1 * n2, 400.0))),
        }
    }

    fn fft400_complex(&self, buf: &mut [C32; N_FFT]) {
        // Stage 1: 25 columns of 16-pt (4x4) FFT + twiddle W_400^(k1 * n2).
        for n2 in 0..25 {
            let mut stage = [[C32(0.0, 0.0); 4]; 4];
            for b in 0..4 {
                let col = dft4([
                    buf[25 * b + n2],
                    buf[25 * (4 + b) + n2],
                    buf[25 * (8 + b) + n2],
                    buf[25 * (12 + b) + n2],
                ]);
                for d in 0..4 {
                    stage[b][d] = col[d].mul(self.tw16[b][d]);
                }
            }
            for d in 0..4 {
                let out = dft4([stage[0][d], stage[1][d], stage[2][d], stage[3][d]]);
                for (c, val) in out.into_iter().enumerate() {
                    let k1 = 4 * c + d;
                    buf[25 * k1 + n2] = val.mul(self.tw400[k1][n2]);
                }
            }
        }
        // Stage 2: 16 rows of 25-pt (5x5) FFT; output index k = 16 * k2 + k1.
        let mut row_out = [C32(0.0, 0.0); N_FFT];
        for k1 in 0..16 {
            let base = 25 * k1;
            let mut stage = [[C32(0.0, 0.0); 5]; 5];
            for b in 0..5 {
                let col = dft5([
                    buf[base + b],
                    buf[base + 5 + b],
                    buf[base + 10 + b],
                    buf[base + 15 + b],
                    buf[base + 20 + b],
                ]);
                for d in 0..5 {
                    stage[b][d] = col[d].mul(self.tw25[b][d]);
                }
            }
            for d in 0..5 {
                let out = dft5([
                    stage[0][d],
                    stage[1][d],
                    stage[2][d],
                    stage[3][d],
                    stage[4][d],
                ]);
                for (c, val) in out.into_iter().enumerate() {
                    let k2 = 5 * c + d;
                    row_out[16 * k2 + k1] = val;
                }
            }
        }
        *buf = row_out;
    }

    fn power_spectrum_pair(
        &self,
        a: &[f32; N_FFT],
        b: &[f32; N_FFT],
        power_a: &mut [f32; N_FFT / 2 + 1],
        power_b: &mut [f32; N_FFT / 2 + 1],
    ) {
        let mut z = std::array::from_fn(|i| C32(a[i], b[i]));
        self.fft400_complex(&mut z);
        power_a[0] = z[0].0 * z[0].0;
        power_b[0] = z[0].1 * z[0].1;
        power_a[N_FFT / 2] = z[N_FFT / 2].0 * z[N_FFT / 2].0;
        power_b[N_FFT / 2] = z[N_FFT / 2].1 * z[N_FFT / 2].1;
        for k in 1..(N_FFT / 2) {
            let zk = z[k];
            let zc = z[N_FFT - k];
            let ar = 0.5 * (zk.0 + zc.0);
            let ai = 0.5 * (zk.1 - zc.1);
            let br = 0.5 * (zk.1 + zc.1);
            let bi = 0.5 * (zc.0 - zk.0);
            power_a[k] = ar * ar + ai * ai;
            power_b[k] = br * br + bi * bi;
        }
    }

    fn power_spectrum(&self, input: &[f32; N_FFT], power: &mut [f32; N_FFT / 2 + 1]) {
        let mut z = std::array::from_fn(|i| C32(input[i], 0.0));
        self.fft400_complex(&mut z);
        for (dst, &val) in power.iter_mut().zip(z.iter()) {
            *dst = val.norm_sq();
        }
    }
}

struct WhisperFeatures {
    fft: Fft400,
    hann: [f32; N_FFT],
    mel_filters: Vec<MelFilter>,
}

impl WhisperFeatures {
    fn new() -> Self {
        Self {
            fft: Fft400::new(),
            hann: std::array::from_fn(|index| {
                (0.5 - 0.5 * (std::f64::consts::TAU * index as f64 / N_FFT as f64).cos()) as f32
            }),
            mel_filters: build_mel_filters(),
        }
    }

    fn mel_into(&self, power: &[f32; N_FFT / 2 + 1], dst: &mut [f32; N_MELS]) {
        for (slot, filter) in dst.iter_mut().zip(&self.mel_filters) {
            let energy = power[filter.start_bin..filter.start_bin + filter.weights.len()]
                .iter()
                .zip(&filter.weights)
                .map(|(p, w)| p * w)
                .sum::<f32>()
                .max(MEL_FLOOR);
            *slot = energy.log10();
        }
    }

    fn compute(&self, audio: &[f32]) -> Result<Vec<f32>, String> {
        let left_zeros = AUDIO_SAMPLES.saturating_sub(audio.len());
        let const_prefix_len = (left_zeros > N_FFT / 2).then_some(N_FFT / 2 + left_zeros);
        let mut waveform = fixed_audio_window(audio);
        normalize(&mut waveform);
        let padded = reflect_pad(&waveform, N_FFT / 2);

        let const_frames = const_prefix_len
            .filter(|&limit| N_FFT <= limit)
            .map_or(0, |limit| ((limit - N_FFT) / HOP_LENGTH + 1).min(N_FRAMES));

        let mut frame_mels = vec![[0.0_f32; N_MELS]; N_FRAMES];
        let mut const_mel = [0.0_f32; N_MELS];
        if const_frames > 0 {
            let mut win = [0.0_f32; N_FFT];
            let mut pow = [0.0_f32; N_FFT / 2 + 1];
            for (d, (&s, &h)) in win.iter_mut().zip(padded[..N_FFT].iter().zip(&self.hann)) {
                *d = s * h;
            }
            self.fft.power_spectrum(&win, &mut pow);
            self.mel_into(&pow, &mut const_mel);
            for slot in &mut frame_mels[..const_frames] {
                *slot = const_mel;
            }
        }

        let compute_slice = |start_frame: usize, dst_frames: &mut [[f32; N_MELS]]| {
            let mut win_a = [0.0_f32; N_FFT];
            let mut win_b = [0.0_f32; N_FFT];
            let mut pow_a = [0.0_f32; N_FFT / 2 + 1];
            let mut pow_b = [0.0_f32; N_FFT / 2 + 1];
            let mut idx = 0usize;
            while idx + 1 < dst_frames.len() {
                let s0 = (start_frame + idx) * HOP_LENGTH;
                let s1 = s0 + HOP_LENGTH;
                for (d, (&s, &h)) in win_a
                    .iter_mut()
                    .zip(padded[s0..s0 + N_FFT].iter().zip(&self.hann))
                {
                    *d = s * h;
                }
                for (d, (&s, &h)) in win_b
                    .iter_mut()
                    .zip(padded[s1..s1 + N_FFT].iter().zip(&self.hann))
                {
                    *d = s * h;
                }
                self.fft
                    .power_spectrum_pair(&win_a, &win_b, &mut pow_a, &mut pow_b);
                self.mel_into(&pow_a, &mut dst_frames[idx]);
                self.mel_into(&pow_b, &mut dst_frames[idx + 1]);
                idx += 2;
            }
            if idx < dst_frames.len() {
                let s0 = (start_frame + idx) * HOP_LENGTH;
                for (d, (&s, &h)) in win_a
                    .iter_mut()
                    .zip(padded[s0..s0 + N_FFT].iter().zip(&self.hann))
                {
                    *d = s * h;
                }
                self.fft.power_spectrum(&win_a, &mut pow_a);
                self.mel_into(&pow_a, &mut dst_frames[idx]);
            }
        };

        let remaining = N_FRAMES - const_frames;
        let workers = if remaining >= 64 {
            std::thread::available_parallelism()
                .map(|n| n.get().clamp(1, 4))
                .unwrap_or(1)
        } else {
            1
        };
        if workers <= 1 {
            compute_slice(const_frames, &mut frame_mels[const_frames..]);
        } else {
            let per_worker = remaining.div_ceil(workers).next_multiple_of(2);
            std::thread::scope(|scope| {
                let mut offset = const_frames;
                for chunk in frame_mels[const_frames..].chunks_mut(per_worker) {
                    let start_frame = offset;
                    offset += chunk.len();
                    scope.spawn(move || compute_slice(start_frame, chunk));
                }
            });
        }

        // Preserve exact frame 800 inclusion in the global max normalization (Whisper parity).
        let mut last_win = [0.0_f32; N_FFT];
        let mut last_pow = [0.0_f32; N_FFT / 2 + 1];
        let mut last_mel = [0.0_f32; N_MELS];
        let last_start = N_FRAMES * HOP_LENGTH;
        for (d, (&s, &h)) in last_win.iter_mut().zip(
            padded[last_start..last_start + N_FFT]
                .iter()
                .zip(&self.hann),
        ) {
            *d = s * h;
        }
        self.fft.power_spectrum(&last_win, &mut last_pow);
        self.mel_into(&last_pow, &mut last_mel);

        let mut maximum = f32::NEG_INFINITY;
        for frame in &frame_mels {
            for &v in frame {
                maximum = maximum.max(v);
            }
        }
        for &v in &last_mel {
            maximum = maximum.max(v);
        }
        if !maximum.is_finite() {
            return Err("Smart Turn feature extraction produced invalid values".into());
        }
        let floor = maximum - 8.0;
        let mut output = vec![0.0_f32; N_MELS * N_FRAMES];
        for (frame_idx, frame) in frame_mels.iter().enumerate() {
            for (mel_idx, &val) in frame.iter().enumerate() {
                output[mel_idx * N_FRAMES + frame_idx] = (val.max(floor) + 4.0) * 0.25;
            }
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
                weights: row[start..end_bin].iter().map(|&w| w as f32).collect(),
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

    let digest = crate::hex_lower(hasher.finalize());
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
    let digest = crate::hex_lower(Sha256::digest(&bytes));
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
    let digest = crate::hex_lower(Sha256::digest(&bytes));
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
        let input_a: [f32; N_FFT] = std::array::from_fn(|i| {
            ((0.17 * i as f64).sin() + 0.35 * (0.61 * i as f64).cos()) as f32
        });
        let input_b: [f32; N_FFT] = std::array::from_fn(|i| {
            ((0.41 * i as f64).cos() - 0.25 * (0.29 * i as f64).sin()) as f32
        });
        let fft = Fft400::new();
        let mut power_single = [0.0_f32; N_FFT / 2 + 1];
        fft.power_spectrum(&input_a, &mut power_single);
        let mut power_a = [0.0_f32; N_FFT / 2 + 1];
        let mut power_b = [0.0_f32; N_FFT / 2 + 1];
        fft.power_spectrum_pair(&input_a, &input_b, &mut power_a, &mut power_b);

        for k in 0..=(N_FFT / 2) {
            let (mut re_a, mut im_a) = (0.0_f64, 0.0_f64);
            let (mut re_b, mut im_b) = (0.0_f64, 0.0_f64);
            for n in 0..N_FFT {
                let angle = -std::f64::consts::TAU * (n * k) as f64 / N_FFT as f64;
                let (sin, cos) = angle.sin_cos();
                re_a += f64::from(input_a[n]) * cos;
                im_a += f64::from(input_a[n]) * sin;
                re_b += f64::from(input_b[n]) * cos;
                im_b += f64::from(input_b[n]) * sin;
            }
            let expected_a = re_a * re_a + im_a * im_a;
            let expected_b = re_b * re_b + im_b * im_b;
            assert!(
                (f64::from(power_single[k]) - expected_a).abs() < 1e-2,
                "single bin {k}"
            );
            assert!(
                (f64::from(power_a[k]) - expected_a).abs() < 1e-2,
                "pair-a bin {k}"
            );
            assert!(
                (f64::from(power_b[k]) - expected_b).abs() < 1e-2,
                "pair-b bin {k}"
            );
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
