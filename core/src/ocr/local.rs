use super::assets::{ModelAssets, ModelStatus};
use super::{OcrImage, OcrImageData, Phase, TextBlock, processors};
use crate::config::OcrDevice;
use crate::gpu::{DirectmlTarget, GpuCatalog};
use ort::session::{RunOptions, Session};
use ort::value::Value;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct OcrExecutionStatus {
    pub requested_device: OcrDevice,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested_gpu: Option<String>,
    pub active_device: Option<OcrDevice>,
    pub active_gpu_name: Option<String>,
    pub fallback_reason: Option<String>,
}

const DIRECTML_IDLE_UNLOAD_TTL: std::time::Duration = std::time::Duration::from_secs(180);
const CPU_IDLE_UNLOAD_TTL: std::time::Duration = std::time::Duration::from_secs(300);

pub(crate) struct LocalOcrRuntime {
    assets: ModelAssets,
    gpu_catalog: Arc<GpuCatalog>,
    engine: Arc<Mutex<Option<Engine>>>,
    inference_gate: Arc<tokio::sync::Semaphore>,
    execution: Arc<RwLock<OcrExecutionStatus>>,
    keep_loaded: Arc<AtomicBool>,
    idle_unload: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl Drop for LocalOcrRuntime {
    fn drop(&mut self) {
        self.cancel_idle_unload();
    }
}

enum InferenceUpdate {
    Phase(Phase),
    Eye(usize, Vec<TextBlock>),
}

impl LocalOcrRuntime {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            assets: ModelAssets::new(directory),
            gpu_catalog: Arc::new(GpuCatalog::default()),
            engine: Arc::new(Mutex::new(None)),
            inference_gate: Arc::new(tokio::sync::Semaphore::new(1)),
            execution: Arc::new(RwLock::new(OcrExecutionStatus::default())),
            keep_loaded: Arc::new(AtomicBool::new(false)),
            idle_unload: Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) fn with_gpu_catalog(mut self, gpu_catalog: Arc<GpuCatalog>) -> Self {
        self.gpu_catalog = gpu_catalog;
        self
    }

    pub(crate) fn with_keep_loaded(self, enabled: bool) -> Self {
        self.keep_loaded.store(enabled, Ordering::Release);
        self
    }

    pub(crate) fn set_keep_loaded(&self, enabled: bool) {
        if self.keep_loaded.swap(enabled, Ordering::AcqRel) != enabled {
            self.schedule_idle_unload();
        }
    }

    fn cancel_idle_unload(&self) {
        if let Some(task) = self
            .idle_unload
            .lock()
            .expect("OCR idle unload lock")
            .take()
        {
            task.abort();
        }
    }

    pub(crate) fn unload_engine(&self) {
        self.cancel_idle_unload();
        let Ok(permit) = self.inference_gate.clone().try_acquire_owned() else {
            return;
        };
        let engine = self.engine.clone();
        let execution = self.execution.clone();
        let clear = move || {
            let _permit = permit;
            if let Ok(mut engine) = engine.lock() {
                *engine = None;
            }
            if let Ok(mut status) = execution.write() {
                *status = OcrExecutionStatus::default();
            }
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn_blocking(clear);
        } else {
            clear();
        }
    }

    fn schedule_idle_unload(&self) {
        let mut slot = self.idle_unload.lock().expect("OCR idle unload lock");
        if let Some(task) = slot.take() {
            task.abort();
        }
        if self.keep_loaded.load(Ordering::Acquire) {
            return;
        }
        let Some(device) = self.execution_status().active_device else {
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let ttl = match device {
            OcrDevice::Directml => DIRECTML_IDLE_UNLOAD_TTL,
            OcrDevice::Cpu => CPU_IDLE_UNLOAD_TTL,
        };
        let gate = self.inference_gate.clone();
        let engine = self.engine.clone();
        let execution = self.execution.clone();
        let keep_loaded = Arc::clone(&self.keep_loaded);
        *slot = Some(handle.spawn(async move {
            tokio::time::sleep(ttl).await;
            if keep_loaded.load(Ordering::Acquire) {
                return;
            }
            let Ok(permit) = gate.try_acquire_owned() else {
                return;
            };
            let _ = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                if keep_loaded.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(mut engine) = engine.lock() {
                    *engine = None;
                }
                if let Ok(mut status) = execution.write() {
                    *status = OcrExecutionStatus::default();
                }
            })
            .await;
        }));
    }

    pub(crate) fn with_download_sources(
        mut self,
        sources: Arc<crate::downloads::DownloadSources>,
    ) -> Self {
        self.assets = self.assets.clone().with_download_sources(sources);
        self
    }

    pub fn execution_status(&self) -> OcrExecutionStatus {
        self.execution
            .read()
            .expect("OCR execution status lock")
            .clone()
    }

    pub async fn model_status(&self) -> Result<ModelStatus, String> {
        self.assets.status().await
    }

    pub(crate) fn model_dir(&self) -> PathBuf {
        self.assets.directory()
    }

    pub fn download_models(&self) -> Result<ModelStatus, String> {
        self.assets.start_download()
    }

    pub async fn cancel_download(&self) {
        self.assets.cancel_download().await;
    }

    pub async fn delete_models(&self) -> Result<ModelStatus, String> {
        self.cancel_idle_unload();
        let permit = self
            .inference_gate
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Local OCR is recognizing; try deleting the models again later")?;
        let engine = self.engine.clone();
        let assets = self.assets.clone();
        let execution = self.execution.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut engine = engine.lock().map_err(|_| "Local OCR engine lock failed")?;
            *engine = None;
            *execution.write().expect("OCR execution status lock") = OcrExecutionStatus::default();
            assets.delete()
        })
        .await
        .map_err(|_| "OCR model deletion worker failed")?
    }

    pub(crate) async fn move_model_dir(&self, directory: PathBuf) -> Result<(), String> {
        self.cancel_download().await;
        self.cancel_idle_unload();
        let permit = self
            .inference_gate
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Local OCR is recognizing; try changing the model directory later")?;
        let engine = self.engine.clone();
        let assets = self.assets.clone();
        let execution = self.execution.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut engine = engine.lock().map_err(|_| "Local OCR engine lock failed")?;
            *engine = None;
            *execution.write().expect("OCR execution status lock") = OcrExecutionStatus::default();
            assets.move_directory(directory)
        })
        .await
        .map_err(|_| "OCR model directory migration worker failed")?
    }

    #[cfg(test)]
    pub async fn recognize<const N: usize>(
        &self,
        images: [OcrImage; N],
        device: OcrDevice,
        progress: impl FnMut(Phase),
    ) -> Result<[Vec<TextBlock>; N], String> {
        self.recognize_with_gpu(images, device, None, progress)
            .await
    }

    pub async fn recognize_with_gpu<const N: usize>(
        &self,
        images: [OcrImage; N],
        device: OcrDevice,
        gpu_device: Option<&str>,
        progress: impl FnMut(Phase),
    ) -> Result<[Vec<TextBlock>; N], String> {
        let mut results = std::array::from_fn(|_| Vec::new());
        self.recognize_each(
            images.into_iter().collect(),
            device,
            gpu_device,
            progress,
            |eye, blocks| results[eye] = blocks,
        )
        .await?;
        Ok(results)
    }

    pub async fn has_detector_model(&self) -> bool {
        let assets = self.assets.clone();
        tokio::task::spawn_blocking(move || assets.has_detector())
            .await
            .unwrap_or(false)
    }

    pub(crate) async fn detect_polygons(
        &self,
        images: Vec<OcrImage>,
        device: OcrDevice,
        gpu_device: Option<&str>,
        mut progress: impl FnMut(Phase),
    ) -> Result<(Vec<Vec<[[f32; 2]; 4]>>, Vec<OcrImage>), String> {
        validate_images(&images)?;
        self.cancel_idle_unload();
        progress(Phase::WaitingWorker);
        let permit = self
            .inference_gate
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| "Local OCR worker is unavailable")?;
        let verify_assets = self.assets.clone();
        tokio::task::spawn_blocking(move || verify_assets.verify_detector())
            .await
            .map_err(|_| "Local OCR model check failed")??;
        crate::ort_runtime::ensure_installed(self.assets.download_sources()).await?;
        crate::ort_environment()
            .map_err(|error| format!("Could not initialize ONNX Runtime: {error}"))?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let options = Arc::new(
            RunOptions::new()
                .map_err(|error| format!("Could not create OCR inference options: {error}"))?,
        );
        let _cancel = std::mem::DropGuard::new(
            (cancelled.clone(), options.clone()),
            |(cancelled, options)| {
                cancelled.store(true, Ordering::Release);
                let _ = options.terminate();
            },
        );
        let engine = self.engine.clone();
        let assets = self.assets.clone();
        let execution = self.execution.clone();
        let gpu_catalog = self.gpu_catalog.clone();
        let gpu_device_owned = gpu_device.map(str::to_owned);
        let effective_gpu =
            (device == OcrDevice::Directml).then(|| gpu_catalog.effective_preference(gpu_device));
        let (sender, mut receiver) = tokio::sync::mpsc::channel(4);
        let span = tracing::Span::current();
        let mut worker = tokio::task::spawn_blocking(move || {
            let _span = span.enter();
            let _permit = permit;
            let mut engine = engine.lock().map_err(|_| "Local OCR engine lock failed")?;
            check_cancelled(&cancelled)?;
            if engine.as_ref().is_none_or(|engine| {
                engine.execution.requested_device != device
                    || engine.execution.requested_gpu != effective_gpu
            }) {
                let started = std::time::Instant::now();
                let _ = sender.try_send(InferenceUpdate::Phase(Phase::LoadingModel));
                assets.verify_detector()?;
                *engine = None;
                *execution.write().expect("OCR execution status lock") = OcrExecutionStatus {
                    requested_device: device,
                    requested_gpu: effective_gpu.clone(),
                    ..Default::default()
                };
                *engine = Some(Engine::load_detector(
                    &assets.directory(),
                    device,
                    effective_gpu.clone(),
                    resolve_directml(&gpu_catalog, device, gpu_device_owned.as_deref()),
                )?);
                let status = engine.as_ref().unwrap().execution.clone();
                if let Some(reason) = &status.fallback_reason {
                    tracing::warn!(reason, "OCR DirectML loading failed; using CPU");
                }
                *execution.write().expect("OCR execution status lock") = status;
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "OCR local detector loaded"
                );
            }
            check_cancelled(&cancelled)?;
            let _ = sender.try_send(InferenceUpdate::Phase(Phase::Recognizing));
            let engine_slot = &mut *engine;
            let mut all_polygons = Vec::with_capacity(images.len());
            for (index, image) in images.iter().enumerate() {
                let _eye = tracing::info_span!("ocr_detect", index).entered();
                let result = engine_slot
                    .as_mut()
                    .ok_or("Local OCR engine is unavailable")?
                    .detect(image, &options, &cancelled);
                let polygons = match result {
                    Err(error)
                        if engine_slot.as_ref().is_some_and(|e| {
                            e.execution.active_device == Some(OcrDevice::Directml)
                        }) && !cancelled.load(Ordering::Acquire) =>
                    {
                        tracing::warn!(
                            reason = error,
                            "OCR DirectML detection failed; retrying on CPU"
                        );
                        *engine_slot = None;
                        let mut cpu_engine = Engine::load_detector(
                            &assets.directory(),
                            OcrDevice::Cpu,
                            effective_gpu.clone(),
                            Ok(None),
                        )
                        .map_err(|cpu_error| {
                            format!("DirectML failed: {error}; CPU loading failed: {cpu_error}")
                        })?;
                        cpu_engine.execution.requested_device = device;
                        cpu_engine.execution.requested_gpu = effective_gpu.clone();
                        cpu_engine.execution.fallback_reason = Some(error);
                        *execution.write().expect("OCR execution status lock") =
                            cpu_engine.execution.clone();
                        *engine_slot = Some(cpu_engine);
                        check_cancelled(&cancelled)?;
                        engine_slot
                            .as_mut()
                            .unwrap()
                            .detect(image, &options, &cancelled)?
                    }
                    result => result?,
                };
                all_polygons.push(polygons);
            }
            Ok::<_, String>((all_polygons, images))
        });
        loop {
            tokio::select! {
                biased;
                Some(update) = receiver.recv() => {
                    if let InferenceUpdate::Phase(phase) = update {
                        progress(phase);
                    }
                }
                result = &mut worker => {
                    self.schedule_idle_unload();
                    return result.map_err(|_| "Local OCR detection worker failed")?;
                }
            }
        }
    }

    pub(super) async fn recognize_each(
        &self,
        images: Vec<OcrImage>,
        device: OcrDevice,
        gpu_device: Option<&str>,
        mut progress: impl FnMut(Phase),
        mut recognized: impl FnMut(usize, Vec<TextBlock>),
    ) -> Result<(), String> {
        validate_images(&images)?;
        self.cancel_idle_unload();
        progress(Phase::WaitingWorker);
        let permit = self
            .inference_gate
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| "Local OCR worker is unavailable")?;
        let verify_assets = self.assets.clone();
        tokio::task::spawn_blocking(move || verify_assets.verify())
            .await
            .map_err(|_| "Local OCR model check failed")??;
        crate::ort_runtime::ensure_installed(self.assets.download_sources()).await?;
        crate::ort_environment()
            .map_err(|error| format!("Could not initialize ONNX Runtime: {error}"))?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let options = Arc::new(
            RunOptions::new()
                .map_err(|error| format!("Could not create OCR inference options: {error}"))?,
        );
        let _cancel = std::mem::DropGuard::new(
            (cancelled.clone(), options.clone()),
            |(cancelled, options)| {
                cancelled.store(true, Ordering::Release);
                let _ = options.terminate();
            },
        );
        let engine = self.engine.clone();
        let assets = self.assets.clone();
        let execution = self.execution.clone();
        let gpu_catalog = self.gpu_catalog.clone();
        let gpu_device_owned = gpu_device.map(str::to_owned);
        let effective_gpu =
            (device == OcrDevice::Directml).then(|| gpu_catalog.effective_preference(gpu_device));
        let (sender, mut receiver) = tokio::sync::mpsc::channel(4);
        let span = tracing::Span::current();
        let mut worker = tokio::task::spawn_blocking(move || {
            let _span = span.enter();
            let _permit = permit;
            let mut engine = engine.lock().map_err(|_| "Local OCR engine lock failed")?;
            check_cancelled(&cancelled)?;
            if engine.as_ref().is_none_or(|engine| {
                engine.execution.requested_device != device
                    || engine.execution.requested_gpu != effective_gpu
            }) {
                let started = std::time::Instant::now();
                let _ = sender.try_send(InferenceUpdate::Phase(Phase::LoadingModel));
                assets.verify()?;
                // Release the previous sessions before loading another GPU backend.
                *engine = None;
                *execution.write().expect("OCR execution status lock") = OcrExecutionStatus {
                    requested_device: device,
                    requested_gpu: effective_gpu.clone(),
                    ..Default::default()
                };
                *engine = Some(Engine::load(
                    &assets.directory(),
                    device,
                    effective_gpu.clone(),
                    resolve_directml(&gpu_catalog, device, gpu_device_owned.as_deref()),
                )?);
                let status = engine.as_ref().unwrap().execution.clone();
                if let Some(reason) = &status.fallback_reason {
                    tracing::warn!(reason, "OCR DirectML loading failed; using CPU");
                }
                *execution.write().expect("OCR execution status lock") = status;
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "OCR local model loaded"
                );
            } else if engine
                .as_ref()
                .is_some_and(|engine| engine.recognizer.is_none())
            {
                let _ = sender.try_send(InferenceUpdate::Phase(Phase::LoadingModel));
                assets.verify()?;
                engine
                    .as_mut()
                    .unwrap()
                    .ensure_recognizer(&assets.directory())?;
            }
            check_cancelled(&cancelled)?;
            let _ = sender.try_send(InferenceUpdate::Phase(Phase::Recognizing));
            let engine_slot = &mut *engine;
            if engine_slot.is_none() {
                return Err("Local OCR engine is unavailable".into());
            }
            for (index, image) in images.into_iter().enumerate() {
                let _eye = tracing::info_span!("ocr_image", index).entered();
                let result = engine_slot
                    .as_mut()
                    .unwrap()
                    .recognize(&image, &options, &cancelled);
                let blocks = match result {
                    Err(error)
                        if engine_slot.as_ref().is_some_and(|e| {
                            e.execution.active_device == Some(OcrDevice::Directml)
                        }) && !cancelled.load(Ordering::Acquire) =>
                    {
                        tracing::warn!(
                            reason = error,
                            "OCR DirectML inference failed; retrying on CPU"
                        );
                        *engine_slot = None;
                        let mut cpu_engine = Engine::load(
                            &assets.directory(),
                            OcrDevice::Cpu,
                            effective_gpu.clone(),
                            Ok(None),
                        )
                        .map_err(|cpu_error| {
                            format!("DirectML failed: {error}; CPU loading failed: {cpu_error}")
                        })?;
                        cpu_engine.execution.requested_device = device;
                        cpu_engine.execution.requested_gpu = effective_gpu.clone();
                        cpu_engine.execution.fallback_reason = Some(error);
                        *execution.write().expect("OCR execution status lock") =
                            cpu_engine.execution.clone();
                        *engine_slot = Some(cpu_engine);
                        check_cancelled(&cancelled)?;
                        engine_slot
                            .as_mut()
                            .unwrap()
                            .recognize(&image, &options, &cancelled)?
                    }
                    result => result?,
                };
                sender
                    .blocking_send(InferenceUpdate::Eye(index, blocks))
                    .map_err(|_| "Local OCR was cancelled")?;
            }
            Ok(())
        });
        loop {
            tokio::select! {
                biased;
                Some(update) = receiver.recv() => match update {
                    InferenceUpdate::Phase(phase) => progress(phase),
                    InferenceUpdate::Eye(eye, blocks) => recognized(eye, blocks),
                },
                result = &mut worker => {
                    self.schedule_idle_unload();
                    return result.map_err(|_| "Local OCR inference worker failed")?;
                }
            }
        }
    }
}

fn validate_images(images: &[OcrImage]) -> Result<(), String> {
    for image in images {
        if image.width == 0 || image.height == 0 || image.width > 16384 || image.height > 16384 {
            return Err("Local OCR capture exceeds image limits".into());
        }
        let OcrImageData::Rgba(pixels) = &image.data;
        if pixels.len() > 128 * 1024 * 1024
            || pixels.len() != image.width as usize * image.height as usize * 4
        {
            return Err("Invalid local OCR pixel buffer".into());
        }
    }
    Ok(())
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        Err("Local OCR was cancelled".into())
    } else {
        Ok(())
    }
}

struct Engine {
    detector: Session,
    recognizer: Option<Session>,
    characters: Vec<String>,
    execution: OcrExecutionStatus,
    directml_target: Option<DirectmlTarget>,
}

fn resolve_directml(
    gpu_catalog: &GpuCatalog,
    device: OcrDevice,
    gpu_device: Option<&str>,
) -> Result<Option<DirectmlTarget>, String> {
    if device != OcrDevice::Directml {
        return Ok(None);
    }
    gpu_catalog.resolve_directml_target(gpu_device).map(Some)
}

fn load_session(
    directory: &std::path::Path,
    filename: &str,
    device: OcrDevice,
    directml_target: Option<&DirectmlTarget>,
) -> Result<Session, String> {
    let session = || -> ort::Result<Session> {
        let env = crate::ort_environment()?;
        let intra_threads = if device == OcrDevice::Directml {
            2
        } else {
            std::thread::available_parallelism()
                .map(|n| (n.get() / 2).clamp(2, 8))
                .unwrap_or(2)
        };
        let cpu_only = device != OcrDevice::Directml;
        let builder = Session::builder(&env)?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)?
            .with_intra_threads(intra_threads)?
            .with_inter_threads(1)?
            .with_parallel_execution(false)?
            .with_intra_op_spinning(cpu_only)?
            .with_inter_op_spinning(false)?
            .with_memory_pattern(cpu_only)?;
        let mut builder = if device == OcrDevice::Directml {
            #[cfg(windows)]
            {
                let dml = if let Some(target) = directml_target {
                    if let Some(device_id) = target.device_id {
                        ort::ep::DirectML::default().with_device_id(device_id)
                    } else {
                        ort::ep::DirectML::default().with_performance_preference(target.preference)
                    }
                } else {
                    ort::ep::DirectML::default().with_performance_preference(
                        ort::ep::directml::PerformancePreference::HighPerformance,
                    )
                };
                builder.with_execution_providers([dml.build().error_on_failure()])?
            }
            #[cfg(not(windows))]
            {
                let _ = directml_target;
                return Err(ort::Error::new("DirectML OCR requires Windows"));
            }
        } else {
            builder
        };
        builder.commit_from_file(directory.join(filename))
    };
    session().map_err(|error| format!("Could not load OCR model {filename}: {error}"))
}

impl Engine {
    fn load(
        directory: &std::path::Path,
        device: OcrDevice,
        requested_gpu: Option<String>,
        target: Result<Option<DirectmlTarget>, String>,
    ) -> Result<Self, String> {
        let mut engine = Self::load_detector(directory, device, requested_gpu, target)?;
        engine.ensure_recognizer(directory)?;
        Ok(engine)
    }

    fn load_detector(
        directory: &std::path::Path,
        device: OcrDevice,
        requested_gpu: Option<String>,
        target: Result<Option<DirectmlTarget>, String>,
    ) -> Result<Self, String> {
        let (target_opt, pre_error) = match target {
            Ok(opt) => (opt, None),
            Err(err) => (None, Some(err)),
        };
        let gpu_name = target_opt.as_ref().and_then(|t| t.gpu_name.clone());
        let (detector, mut execution) = load_with_device_fallback(device, |attempt_device| {
            if attempt_device == OcrDevice::Directml
                && let Some(err) = &pre_error
            {
                return Err(err.clone());
            }
            load_session(
                directory,
                "det.onnx",
                attempt_device,
                (attempt_device == OcrDevice::Directml)
                    .then_some(target_opt.as_ref())
                    .flatten(),
            )
        })?;
        execution.requested_gpu = requested_gpu;
        if execution.active_device == Some(OcrDevice::Directml) {
            execution.active_gpu_name = gpu_name;
        }
        Ok(Self {
            detector,
            recognizer: None,
            characters: Vec::new(),
            directml_target: (execution.active_device == Some(OcrDevice::Directml))
                .then_some(target_opt)
                .flatten(),
            execution,
        })
    }

    fn ensure_recognizer(&mut self, directory: &std::path::Path) -> Result<(), String> {
        if self.recognizer.is_none() {
            let device = self.execution.active_device.unwrap_or(OcrDevice::Cpu);
            self.recognizer = Some(load_session(
                directory,
                "rec.onnx",
                device,
                self.directml_target.as_ref(),
            )?);
        }
        if self.characters.is_empty() {
            self.characters = characters(
                &std::fs::read_to_string(directory.join("dict.txt"))
                    .map_err(|error| format!("Could not read the OCR dictionary: {error}"))?,
            )?;
        }
        Ok(())
    }

    fn detect(
        &mut self,
        image: &OcrImage,
        options: &RunOptions,
        cancelled: &AtomicBool,
    ) -> Result<Vec<processors::Quad>, String> {
        check_cancelled(cancelled)?;
        let OcrImageData::Rgba(pixels) = &image.data;
        let detecting = std::time::Instant::now();
        let input = Value::from_array(processors::det_input(pixels, image.width, image.height)?)
            .map_err(|error| format!("Could not create OCR detector input: {error}"))?;
        let preparation_ms = detecting.elapsed().as_millis() as u64;
        check_cancelled(cancelled)?;
        let inference = std::time::Instant::now();
        let output = self
            .detector
            .run_with_options(ort::inputs![input], options)
            .map_err(|error| format!("OCR detection failed: {error}"))?;
        let inference_ms = inference.elapsed().as_millis() as u64;
        let (shape, probabilities) = output[0]
            .try_extract_tensor::<f32>()
            .map_err(|error| format!("Invalid OCR detector tensor: {error}"))?;
        if shape.len() != 4 || shape[0] != 1 || shape[1] != 1 || shape[2] <= 0 || shape[3] <= 0 {
            return Err("Unexpected OCR detector output shape".into());
        }
        check_cancelled(cancelled)?;
        let polygons = processors::det_boxes(
            probabilities,
            shape[3] as usize,
            shape[2] as usize,
            image.width,
            image.height,
        )?;
        drop(output);
        tracing::info!(
            elapsed_ms = detecting.elapsed().as_millis() as u64,
            preparation_ms,
            inference_ms,
            regions = polygons.len(),
            "OCR local detection processed"
        );
        Ok(polygons)
    }

    fn recognize(
        &mut self,
        image: &OcrImage,
        options: &RunOptions,
        cancelled: &AtomicBool,
    ) -> Result<Vec<TextBlock>, String> {
        let polygons = self.detect(image, options, cancelled)?;
        let OcrImageData::Rgba(pixels) = &image.data;
        let recognizing = std::time::Instant::now();
        let mut skipped = 0usize;
        let mut preparation_time = std::time::Duration::ZERO;
        let mut inference_time = std::time::Duration::ZERO;
        processors::validate_image(pixels, image.width, image.height)?;
        let mut prepared = Vec::with_capacity(polygons.len());
        for (orig_index, polygon) in polygons.into_iter().enumerate() {
            match processors::prepare_rec_crop(image.width, image.height, polygon) {
                Ok(crop) => prepared.push((orig_index, polygon, crop)),
                Err(_) => skipped += 1,
            }
        }
        let active_device = self.execution.active_device.unwrap_or(OcrDevice::Cpu);
        let recognizer = self
            .recognizer
            .as_mut()
            .ok_or("OCR recognizer session is not loaded")?;
        let dynamic_batch = recognizer
            .inputs()
            .first()
            .and_then(|input| input.dtype().tensor_shape())
            .is_some_and(|shape| shape.first() == Some(&-1));
        let bucket_widths = active_device == OcrDevice::Directml;
        let batch_size = if !dynamic_batch {
            1
        } else if active_device == OcrDevice::Directml {
            16
        } else {
            8
        };
        prepared.sort_by_key(|(_, _, crop)| crop.resized_w);
        let mut decoded = Vec::with_capacity(prepared.len());
        for chunk in prepared.chunks(batch_size) {
            check_cancelled(cancelled)?;
            let preparation = std::time::Instant::now();
            let batch_refs: Vec<&processors::PreparedCrop> =
                chunk.iter().map(|(_, _, crop)| crop).collect();
            let input = Value::from_array(processors::crop_and_rec_batch_with_bucketing(
                pixels,
                image.width,
                image.height,
                &batch_refs,
                bucket_widths,
            ))
            .map_err(|error| format!("Could not create OCR recognition input: {error}"))?;
            preparation_time += preparation.elapsed();
            check_cancelled(cancelled)?;
            let inference = std::time::Instant::now();
            let output = recognizer
                .run_with_options(ort::inputs![input], options)
                .map_err(|error| format!("OCR recognition failed: {error}"))?;
            inference_time += inference.elapsed();
            let (shape, probabilities) = output[0]
                .try_extract_tensor::<f32>()
                .map_err(|error| format!("Invalid OCR recognizer tensor: {error}"))?;
            if shape.len() != 3
                || shape[0] as usize != chunk.len()
                || shape[1] <= 0
                || shape[2] <= 0
            {
                return Err("Unexpected OCR recognizer output shape".into());
            }
            let (steps, classes) = (shape[1] as usize, shape[2] as usize);
            let stride = steps * classes;
            for (slot, &(orig_index, polygon, _)) in chunk.iter().enumerate() {
                let (text, confidence) = processors::ctc_decode(
                    &probabilities[slot * stride..(slot + 1) * stride],
                    steps,
                    classes,
                    &self.characters,
                )?;
                let text = text.trim().to_owned();
                if !text.is_empty() && confidence.is_finite() && (0.0..=1.0).contains(&confidence) {
                    decoded.push((orig_index, text, confidence, polygon));
                }
            }
        }
        decoded.sort_by_key(|(orig_index, _, _, _)| *orig_index);
        let mut blocks = Vec::with_capacity(decoded.len());
        for (_, text, confidence, polygon) in decoded {
            blocks.push(TextBlock {
                id: blocks.len(),
                text,
                confidence,
                polygon,
            });
        }
        check_cancelled(cancelled)?;
        tracing::info!(
            elapsed_ms = recognizing.elapsed().as_millis() as u64,
            preparation_ms = preparation_time.as_millis() as u64,
            inference_ms = inference_time.as_millis() as u64,
            blocks = blocks.len(),
            skipped,
            "OCR local recognition processed"
        );
        Ok(blocks)
    }
}

fn load_with_device_fallback<T>(
    requested_device: OcrDevice,
    mut load: impl FnMut(OcrDevice) -> Result<T, String>,
) -> Result<(T, OcrExecutionStatus), String> {
    match load(requested_device) {
        Ok(loaded) => Ok((
            loaded,
            OcrExecutionStatus {
                requested_device,
                requested_gpu: None,
                active_device: Some(requested_device),
                active_gpu_name: None,
                fallback_reason: None,
            },
        )),
        Err(reason) if requested_device == OcrDevice::Directml => {
            let loaded = load(OcrDevice::Cpu).map_err(|cpu_error| {
                format!("DirectML failed: {reason}; CPU loading failed: {cpu_error}")
            })?;
            Ok((
                loaded,
                OcrExecutionStatus {
                    requested_device,
                    requested_gpu: None,
                    active_device: Some(OcrDevice::Cpu),
                    active_gpu_name: None,
                    fallback_reason: Some(reason),
                },
            ))
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
fn rec_input(
    pixels: &[u8],
    width: u32,
    height: u32,
    polygon: [[f32; 2]; 4],
) -> Result<Option<ndarray::Array4<f32>>, String> {
    processors::validate_image(pixels, width, height)?;
    // Once pixels are valid, crop errors describe only invalid polygon geometry.
    Ok(processors::crop_and_rec_input_validated(pixels, width, height, polygon).ok())
}

fn characters(text: &str) -> Result<Vec<String>, String> {
    let mut characters = vec![String::new()];
    for character in text.lines() {
        if character.is_empty() || character.chars().count() != 1 {
            return Err("Invalid OCR character dictionary".into());
        }
        characters.push(character.into());
    }
    if characters.len() < 2 {
        return Err("OCR character dictionary is empty".into());
    }
    characters.push(" ".into());
    Ok(characters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_loading_reports_gpu_success_and_cpu_fallback() {
        let (loaded, status) =
            load_with_device_fallback(OcrDevice::Directml, |device| match device {
                OcrDevice::Directml => Ok("gpu engine"),
                OcrDevice::Cpu => Err("CPU must not replace a working GPU".into()),
            })
            .unwrap();
        assert_eq!(loaded, "gpu engine");
        assert_eq!(status.active_device, Some(OcrDevice::Directml));
        assert_eq!(status.fallback_reason, None);

        let (loaded, status) =
            load_with_device_fallback(OcrDevice::Directml, |device| match device {
                OcrDevice::Directml => Err("GPU unavailable".into()),
                OcrDevice::Cpu => Ok("cpu engine"),
            })
            .unwrap();
        assert_eq!(loaded, "cpu engine");
        assert_eq!(status.requested_device, OcrDevice::Directml);
        assert_eq!(status.active_device, Some(OcrDevice::Cpu));
        assert_eq!(status.fallback_reason.as_deref(), Some("GPU unavailable"));
    }

    #[test]
    fn cpu_selection_does_not_try_gpu_and_failed_fallback_keeps_both_errors() {
        let error = load_with_device_fallback(OcrDevice::Cpu, |device| match device {
            OcrDevice::Cpu => Err("CPU load failed".into()),
            OcrDevice::Directml => Ok("gpu engine"),
        })
        .unwrap_err();
        assert_eq!(error, "CPU load failed");
        let error = load_with_device_fallback::<()>(OcrDevice::Directml, |device| match device {
            OcrDevice::Directml => Err("GPU unavailable".into()),
            OcrDevice::Cpu => Err("CPU load failed".into()),
        })
        .unwrap_err();
        assert!(error.contains("GPU unavailable"));
        assert!(error.contains("CPU load failed"));
    }

    #[tokio::test]
    async fn ocr_model_delete_rejects_active_recognition_and_allows_retry() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = LocalOcrRuntime::new(directory.path().into());
        let path = directory.path().join("det.onnx");
        std::fs::write(&path, b"model").unwrap();
        let inference = runtime.inference_gate.acquire().await.unwrap();
        assert!(runtime.delete_models().await.is_err());
        assert!(path.exists());
        drop(inference);
        assert_eq!(
            runtime.delete_models().await.unwrap().state,
            super::super::ModelState::Missing
        );
        assert!(!path.exists());
        assert_eq!(runtime.inference_gate.available_permits(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn keep_loaded_prevents_idle_unload_until_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = LocalOcrRuntime::new(directory.path().into());
        runtime.execution.write().unwrap().active_device = Some(OcrDevice::Cpu);

        runtime.schedule_idle_unload();
        runtime.set_keep_loaded(true);
        tokio::time::advance(super::CPU_IDLE_UNLOAD_TTL).await;
        assert_eq!(
            runtime.execution_status().active_device,
            Some(OcrDevice::Cpu)
        );
        assert!(runtime.idle_unload.lock().unwrap().is_none());

        runtime.set_keep_loaded(false);
        tokio::task::yield_now().await;
        tokio::time::advance(super::CPU_IDLE_UNLOAD_TTL).await;
        tokio::task::yield_now().await;
        let task = runtime.idle_unload.lock().unwrap().take().unwrap();
        task.await.unwrap();

        assert!(runtime.execution_status().active_device.is_none());
    }

    #[test]
    fn ocr_local_skips_geometry_errors_but_rejects_invalid_images() {
        assert!(rec_input(&[255; 16], 2, 2, [[0.; 2]; 4]).unwrap().is_none());
        assert!(rec_input(&[], 2, 2, [[0.; 2]; 4]).is_err());
        assert!(
            rec_input(&[255; 16], 2, 2, [[0., 0.], [2., 0.], [2., 2.], [0., 2.]])
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn ocr_dictionary_adds_ctc_blank_and_space_without_reordering() {
        let dictionary = characters("!\nあ\n字\n").unwrap();
        assert_eq!(dictionary, ["", "!", "あ", "字", " "]);
        assert!(characters("").is_err());
        assert!(characters("a\n\na\n").is_err());
    }

    fn sample() -> OcrImage {
        sample_offset(0)
    }

    fn sample_offset(offset: usize) -> OcrImage {
        let fixture = include_bytes!("../../tests/fixtures/ocr-multilingual.pgm");
        let mut gray = vec![255; 520 * 180];
        for y in 0..180 {
            gray[y * 520 + offset..(y + 1) * 520]
                .copy_from_slice(&fixture[15 + y * 520..15 + (y + 1) * 520 - offset]);
        }
        let pixels = gray
            .into_iter()
            .flat_map(|gray| [gray, gray, gray, 255])
            .collect();
        OcrImage {
            data: OcrImageData::Rgba(pixels),
            width: 520,
            height: 180,
        }
    }

    #[tokio::test]
    async fn ocr_local_missing_models_reports_preparation() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = LocalOcrRuntime::new(directory.path().into());
        let error = runtime
            .recognize([sample(), sample()], OcrDevice::Cpu, |_| {})
            .await
            .unwrap_err();
        assert!(error.contains("models are missing"), "{error}");
    }

    #[tokio::test]
    async fn desktop_scan_uses_local_recognition_with_vr_ocr_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = crate::config::AppConfig::default();
        config.ocr.desktop_enabled = true;
        let service = super::super::VrOcrService::new(
            Arc::new(std::sync::RwLock::new(config)),
            Arc::new(crate::translation::TranslationService::new().unwrap()),
            Arc::new(LocalOcrRuntime::new(directory.path().into())),
        );
        let snapshot = service.configuration().unwrap();
        assert!(!snapshot.ocr().enabled);
        let error = service
            .process_scan(
                [sample()],
                &snapshot,
                1,
                tokio::time::Instant::now() + std::time::Duration::from_secs(2),
                |_| {},
                |_| {},
            )
            .await
            .err()
            .expect("Missing local models must fail recognition");
        assert!(error.contains("models are missing"), "{error}");
    }

    #[tokio::test]
    async fn vr_single_eye_uses_vr_enablement_independently_of_desktop() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = crate::config::AppConfig::default();
        config.ocr.enabled = true;
        config.ocr.desktop_enabled = false;
        let service = super::super::VrOcrService::new(
            Arc::new(std::sync::RwLock::new(config)),
            Arc::new(crate::translation::TranslationService::new().unwrap()),
            Arc::new(LocalOcrRuntime::new(directory.path().into())),
        );
        let snapshot = service.configuration().unwrap();
        let error = service
            .process_vr_scan_with_progress(
                vec![sample()],
                &snapshot,
                1,
                tokio::time::Instant::now() + std::time::Duration::from_secs(2),
                |_| {},
                |_| {},
                |_| {},
            )
            .await
            .err()
            .unwrap();
        assert!(error.contains("models are missing"), "{error}");
        for images in [vec![], vec![sample(), sample(), sample()]] {
            let error = service
                .process_vr_scan_with_progress(
                    images,
                    &snapshot,
                    1,
                    tokio::time::Instant::now() + std::time::Duration::from_secs(2),
                    |_| {},
                    |_| {},
                    |_| {},
                )
                .await
                .err()
                .unwrap();
            assert!(error.contains("one or two images"), "{error}");
        }
        service.config.write().unwrap().ocr.enabled = false;
        service.config.write().unwrap().ocr.desktop_enabled = true;
        let snapshot = service.configuration().unwrap();
        let error = service
            .process_vr_scan_with_progress(
                vec![sample()],
                &snapshot,
                1,
                tokio::time::Instant::now() + std::time::Duration::from_secs(2),
                |_| {},
                |_| {},
                |_| {},
            )
            .await
            .err()
            .unwrap();
        assert_eq!(error, "OCR is disabled");
    }

    #[tokio::test]
    async fn local_ocr_accepts_original_desktop_resolution_before_loading_models() {
        let directory = tempfile::tempdir().unwrap();
        let runtime = LocalOcrRuntime::new(directory.path().into());
        let image = OcrImage {
            width: 5120,
            height: 2,
            data: OcrImageData::Rgba(vec![255; 5120 * 2 * 4]),
        };
        let error = runtime
            .recognize([image], OcrDevice::Cpu, |_| {})
            .await
            .err()
            .unwrap();
        assert!(error.contains("models are missing"), "{error}");
    }

    #[tokio::test]
    #[ignore = "requires downloaded official PP-OCRv6 small weights"]
    async fn ocr_official_onnx_models_recognize_multilingual_sample() {
        let directory = std::env::var_os("VRCS_TEST_OCR_MODELS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models/ocr/ppocrv6-small")
            });
        let runtime = LocalOcrRuntime::new(directory);
        assert_eq!(
            runtime.model_status().await.unwrap().state,
            super::super::ModelState::Ready
        );
        let started = std::time::Instant::now();
        let result = runtime
            .recognize([sample(), sample_offset(30)], OcrDevice::Cpu, |_| {})
            .await
            .unwrap();
        println!("Cold stereo OCR: {:?}", started.elapsed());
        for blocks in &result {
            println!("Recognized: {blocks:?}");
            for expected in [
                "LOCAL OCR TEST 123",
                "こんにちは",
                "本地文字识别",
                "本地文字識別",
            ] {
                assert!(
                    blocks.iter().any(|block| block.text == expected),
                    "Missing {expected}"
                );
            }
            assert!(blocks.iter().all(|block| {
                block.confidence >= 0.6
                    && block
                        .polygon
                        .iter()
                        .flatten()
                        .all(|coordinate| coordinate.is_finite())
            }));
        }
        for (left, right) in result[0].iter().zip(&result[1]) {
            assert_eq!(left.text, right.text);
            assert!((right.polygon[0][0] - left.polygon[0][0] - 30.0).abs() <= 5.0);
        }
        let started = std::time::Instant::now();
        let warm = runtime
            .recognize([sample(), sample_offset(30)], OcrDevice::Cpu, |_| {})
            .await
            .unwrap();
        assert_eq!(warm, result);
        println!("Warm stereo OCR: {:?}", started.elapsed());
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires official PP-OCRv6 small weights and a DirectML GPU"]
    async fn ocr_directml_matches_cpu_supports_dynamic_widths_and_switches_devices() {
        let directory = std::env::var_os("VRCS_TEST_OCR_MODELS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models/ocr/ppocrv6-small")
            });
        let runtime = LocalOcrRuntime::new(directory);
        let cpu = runtime
            .recognize([sample()], OcrDevice::Cpu, |_| {})
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let gpu = runtime
            .recognize([sample()], OcrDevice::Directml, |_| {})
            .await
            .unwrap();
        println!("Cold DirectML OCR: {:?}", started.elapsed());
        let status = runtime.execution_status();
        assert_eq!(
            status.active_device,
            Some(OcrDevice::Directml),
            "{status:?}"
        );
        assert!(status.fallback_reason.is_none());
        assert_eq!(
            gpu[0].iter().map(|block| &block.text).collect::<Vec<_>>(),
            cpu[0].iter().map(|block| &block.text).collect::<Vec<_>>()
        );
        let started = std::time::Instant::now();
        let warm = runtime
            .recognize([sample_offset(30)], OcrDevice::Directml, |_| {})
            .await
            .unwrap();
        println!("Warm DirectML OCR: {:?}", started.elapsed());
        assert_eq!(warm[0].len(), gpu[0].len());
        {
            let mut engine = runtime.engine.lock().unwrap();
            let recognizer = engine.as_mut().unwrap().recognizer.as_mut().unwrap();
            for width in [320, 640, 320] {
                let input =
                    Value::from_array(ndarray::Array4::<f32>::zeros((1, 3, 48, width))).unwrap();
                let output = recognizer.run(ort::inputs![input]).unwrap();
                let (shape, _) = output[0].try_extract_tensor::<f32>().unwrap();
                assert_eq!(shape.len(), 3);
                assert_eq!(shape[0], 1);
                assert!(shape[1] > 0 && shape[2] > 0);
            }
        }
        runtime
            .recognize([sample()], OcrDevice::Cpu, |_| {})
            .await
            .unwrap();
        let status = runtime.execution_status();
        assert_eq!(status.active_device, Some(OcrDevice::Cpu));
        assert_eq!(status.requested_device, OcrDevice::Cpu);
        assert!(status.fallback_reason.is_none());
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires official PP-OCRv6 small weights and a DirectML GPU"]
    async fn ocr_directml_inference_failure_retries_on_cpu_and_keeps_fallback() {
        let directory = std::env::var_os("VRCS_TEST_OCR_MODELS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models/ocr/ppocrv6-small")
            });
        let runtime = LocalOcrRuntime::new(directory.clone());
        runtime
            .recognize([sample()], OcrDevice::Directml, |_| {})
            .await
            .unwrap();
        assert_eq!(
            runtime.execution_status().active_device,
            Some(OcrDevice::Directml)
        );
        // A detector in the recognizer slot forces a real session/output failure.
        let env = crate::ort_environment().unwrap();
        runtime.engine.lock().unwrap().as_mut().unwrap().recognizer = Some(
            Session::builder(&env)
                .unwrap()
                .commit_from_file(directory.join("det.onnx"))
                .unwrap(),
        );
        let result = runtime
            .recognize([sample()], OcrDevice::Directml, |_| {})
            .await
            .unwrap();
        assert!(
            result[0]
                .iter()
                .any(|block| block.text == "LOCAL OCR TEST 123")
        );
        let status = runtime.execution_status();
        assert_eq!(status.active_device, Some(OcrDevice::Cpu));
        assert_eq!(status.requested_device, OcrDevice::Directml);
        assert!(status.fallback_reason.is_some());
        runtime
            .recognize([sample()], OcrDevice::Directml, |_| {})
            .await
            .unwrap();
        assert_eq!(
            runtime.execution_status().fallback_reason,
            status.fallback_reason
        );
    }

    #[tokio::test]
    #[ignore = "requires downloaded official PP-OCRv6 small weights"]
    async fn ocr_local_vr_streams_translations_while_the_second_eye_is_recognizing() {
        use axum::{Json, Router, routing::post};
        use std::sync::atomic::AtomicUsize;
        let directory = std::env::var_os("VRCS_TEST_OCR_MODELS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models/ocr/ppocrv6-small")
            });
        let runtime = Arc::new(LocalOcrRuntime::new(directory));
        let overlapped = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicUsize::new(0));
        let (worker, overlap, count) = (runtime.clone(), overlapped.clone(), requests.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, Router::new().route("/chat/completions", post(move || {
                let (worker, overlap, count) = (worker.clone(), overlap.clone(), count.clone());
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    if worker.inference_gate.available_permits() == 0 {
                        overlap.store(true, Ordering::SeqCst);
                    }
                    Json(serde_json::json!({"choices":[{"message":{"content":"translated"}}]}))
                }
            }))).await.unwrap();
        });
        let mut config = crate::config::AppConfig::default();
        config.ocr.enabled = true;
        config.ocr.desktop_enabled = false;
        config.ocr.targets[0].profile_id = Some("ocr-test".into());
        config.asr.api_profiles.push(crate::config::ApiProfile {
            id: "ocr-test".into(),
            provider: crate::providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(origin),
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_TRANSLATION.into()],
            ..crate::config::ApiProfile::default()
        });
        let service = super::super::VrOcrService::new(
            Arc::new(std::sync::RwLock::new(config)),
            Arc::new(crate::translation::TranslationService::new().unwrap()),
            runtime,
        );
        let snapshot = service.configuration().unwrap();
        let mut updates = Vec::new();
        let mut snapshots = Vec::new();
        let stereo = service
            .process_vr_scan_with_progress(
                vec![sample(), sample_offset(30)],
                &snapshot,
                4,
                tokio::time::Instant::now() + std::time::Duration::from_secs(30),
                |_| {},
                |update| updates.push(update),
                |snapshot| snapshots.push(snapshot),
            )
            .await
            .unwrap();
        assert!(
            overlapped.load(Ordering::SeqCst),
            "Translation must begin while sequential OCR still holds its worker permit"
        );
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(stereo.summary.success_count, 2);
        assert!(
            snapshots
                .iter()
                .any(|snapshot| snapshot.recognition_phases.contains(&Phase::LoadingModel))
        );
        assert!(snapshots.iter().any(|snapshot| snapshot.translation_started
            && !snapshot.recognition_done
            && snapshot.images_done == 1));
        let last = snapshots.last().unwrap();
        assert_eq!(
            (
                last.images_total,
                last.images_done,
                last.translation_total,
                last.translation_completed
            ),
            (2, 2, 1, 1)
        );
        assert_eq!((stereo.blocks[0].len(), stereo.blocks[1].len()), (1, 1));
        assert!(
            updates
                .iter()
                .any(|update| update.eye == 0 && update.target_language.is_some())
        );
        assert!(
            updates
                .iter()
                .any(|update| update.eye == 1 && update.target_language.is_some())
        );
        snapshots.clear();
        let mono = service
            .process_vr_scan_with_progress(
                vec![sample()],
                &snapshot,
                5,
                tokio::time::Instant::now() + std::time::Duration::from_secs(30),
                |_| {},
                |_| {},
                |snapshot| snapshots.push(snapshot),
            )
            .await
            .unwrap();
        server.abort();
        assert_eq!(mono.blocks[0].len(), 1);
        assert!(mono.blocks[1].is_empty());
        assert_eq!(mono.summary.success_count, 1);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert!(
            !snapshots
                .iter()
                .any(|snapshot| snapshot.recognition_phases.contains(&Phase::LoadingModel))
        );
        let last = snapshots.last().unwrap();
        assert_eq!(
            (
                last.images_total,
                last.images_done,
                last.translation_total,
                last.translation_completed
            ),
            (1, 1, 1, 1)
        );
    }

    #[tokio::test]
    #[ignore = "requires downloaded official PP-OCRv6 small weights"]
    async fn ocr_local_cancel_releases_worker_and_allows_a_new_scan() {
        let directory = std::env::var_os("VRCS_TEST_OCR_MODELS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models/ocr/ppocrv6-small")
            });
        let runtime = Arc::new(LocalOcrRuntime::new(directory));
        let recognizing = Arc::new(tokio::sync::Notify::new());
        let worker_runtime = runtime.clone();
        let worker_recognizing = recognizing.clone();
        let task = tokio::spawn(async move {
            worker_runtime
                .recognize([sample(), sample()], OcrDevice::Cpu, move |phase| {
                    if phase == Phase::Recognizing {
                        worker_recognizing.notify_one();
                    }
                })
                .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), recognizing.notified())
            .await
            .unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        let permit = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            runtime.inference_gate.acquire(),
        )
        .await
        .unwrap()
        .unwrap();
        drop(permit);
        let blocks = runtime
            .recognize([sample(), sample()], OcrDevice::Cpu, |_| {})
            .await
            .unwrap();
        assert_eq!(blocks[0][0].text, "LOCAL OCR TEST 123");
    }
}
