//! Managed llama-server supervisor for user-imported local GGUF models.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;
use tokio::sync::{Mutex, OwnedRwLockReadGuard, RwLock};

use crate::gpu::{GpuCatalog, GpuDevice};
use crate::providers::CAPABILITY_IMAGE_UNDERSTANDING;
use crate::work_priority::{Gate, Permit};

use super::LlmError;
use super::gguf;
use super::llama_server::{
    append_gpu_args, arm_orphan_guard, disarm_orphan_guard, is_address_in_use_diagnostic,
    probe_ready, runtime_command, stop_child as stop_managed, with_diagnostics,
};
use super::local_models::{CustomLocalModelRecord, CustomLocalModels, LocalLlamaOptions};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_WAITING_REQUESTS: usize = 16;

#[derive(Clone, Debug)]
pub struct LocalLlamaConnection {
    pub origin: String,
    pub token: String,
    pub generation: u64,
}

pub struct LocalLlamaLease {
    _guard: OwnedRwLockReadGuard<()>,
    active_leases: Arc<AtomicUsize>,
}

impl Drop for LocalLlamaLease {
    fn drop(&mut self) {
        self.active_leases.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Selection {
    executable: PathBuf,
    model_path: PathBuf,
    mmproj_path: Option<PathBuf>,
    alias: String,
    options: LocalLlamaOptions,
    effective_gpu: String,
}

struct RuntimeState {
    child: Option<Child>,
    selection: Option<Selection>,
    connection: Option<LocalLlamaConnection>,
    generation: u64,
    status: &'static str,
    device: Option<&'static str>,
    device_name: Option<String>,
    fallback: Option<String>,
    error: Option<String>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            child: None,
            selection: None,
            connection: None,
            generation: 0,
            status: "not_loaded",
            device: None,
            device_name: None,
            fallback: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalLlamaRuntimeSnapshot {
    pub status: &'static str,
    pub active_model_id: Option<String>,
    pub device: Option<&'static str>,
    pub device_name: Option<String>,
    pub fallback: Option<String>,
    pub runtime_available: bool,
    pub gpu_devices: Vec<String>,
    pub error: Option<String>,
}

pub struct LocalLlamaRuntime {
    runtime_directory: PathBuf,
    gpu_catalog: Arc<GpuCatalog>,
    models: Arc<CustomLocalModels>,
    state: Arc<Mutex<RuntimeState>>,
    model_switch: Arc<RwLock<()>>,
    active_leases: Arc<AtomicUsize>,
    startup: Mutex<()>,
    slots: StdMutex<(u8, Arc<Gate>)>,
    idle_unload: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    http: reqwest::Client,
}

impl Drop for LocalLlamaRuntime {
    fn drop(&mut self) {
        self.cancel_idle_unload();
    }
}

impl LocalLlamaRuntime {
    pub fn new(runtime_directory: PathBuf, models: Arc<CustomLocalModels>) -> Self {
        Self {
            gpu_catalog: Arc::new(GpuCatalog::new(
                runtime_directory.clone(),
                "auto".to_owned(),
            )),
            runtime_directory,
            models,
            state: Arc::new(Mutex::new(RuntimeState::default())),
            model_switch: Arc::new(RwLock::new(())),
            active_leases: Arc::new(AtomicUsize::new(0)),
            startup: Mutex::new(()),
            slots: StdMutex::new((2, Arc::new(Gate::new(2, MAX_WAITING_REQUESTS)))),
            idle_unload: StdMutex::new(None),
            http: crate::http_client_builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("static local llama HTTP options are valid"),
        }
    }

    pub(crate) fn with_gpu_catalog(mut self, gpu_catalog: Arc<GpuCatalog>) -> Self {
        self.gpu_catalog = gpu_catalog;
        self
    }

    pub fn models(&self) -> &Arc<CustomLocalModels> {
        &self.models
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    fn cancel_idle_unload(&self) {
        if let Ok(mut slot) = self.idle_unload.lock()
            && let Some(task) = slot.take()
        {
            task.abort();
        }
    }

    pub fn schedule_idle_unload(&self, idle_unload_seconds: u32, expected_generation: u64) {
        self.cancel_idle_unload();
        if idle_unload_seconds == 0 {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let state = Arc::clone(&self.state);
        let active_leases = Arc::clone(&self.active_leases);
        let delay = Duration::from_secs(u64::from(idle_unload_seconds));
        let task = handle.spawn(async move {
            tokio::time::sleep(delay).await;
            if active_leases.load(Ordering::Acquire) > 0 {
                return;
            }
            let mut state = state.lock().await;
            if active_leases.load(Ordering::Acquire) > 0 {
                return;
            }
            if state.generation == expected_generation && state.child.is_some() {
                state.selection = None;
                state.status = "not_loaded";
                state.device = None;
                state.device_name = None;
                state.fallback = None;
                state.error = None;
                state.generation = state.generation.wrapping_add(1);
                if let Err(error) = stop_child(&mut state).await {
                    tracing::warn!(%error, "Failed to idle-unload local llama runtime");
                }
            }
        });
        if let Ok(mut slot) = self.idle_unload.lock() {
            *slot = Some(task);
        } else {
            task.abort();
        }
    }

    pub async fn devices(&self) -> Vec<String> {
        self.gpu_catalog
            .vulkan_devices(false)
            .await
            .into_iter()
            .map(|device| device.raw_label)
            .collect()
    }

    pub async fn ensure_ready(
        &self,
        model_id: &str,
        capability: &str,
        require_vision: bool,
    ) -> Result<(LocalLlamaConnection, CustomLocalModelRecord), LlmError> {
        let (conn, record, _lease) = self
            .ensure_ready_leased(model_id, capability, require_vision)
            .await?;
        Ok((conn, record))
    }

    pub async fn ensure_ready_leased(
        &self,
        model_id: &str,
        capability: &str,
        require_vision: bool,
    ) -> Result<
        (
            LocalLlamaConnection,
            CustomLocalModelRecord,
            LocalLlamaLease,
        ),
        LlmError,
    > {
        if !crate::platform_capabilities::managed_inference_supported() {
            return Err(llm_error(
                "llm.unsupported_provider",
                "Local llama.cpp runtime is not supported on this platform",
                false,
            ));
        }
        let record = self.models.get(model_id).ok_or_else(|| {
            llm_error(
                "llm.request_failed",
                format!("Custom local model '{model_id}' is not registered"),
                false,
            )
        })?;
        if !record.capabilities.iter().any(|cap| cap == capability) {
            return Err(llm_error(
                "llm.request_failed",
                format!(
                    "Local model '{}' does not enable capability '{capability}'",
                    record.name
                ),
                false,
            ));
        }
        if require_vision && record.mmproj_path.is_none() {
            return Err(llm_error(
                "llm.request_failed",
                format!(
                    "Local model '{}' has no mmproj file configured for image input",
                    record.name
                ),
                false,
            ));
        }
        let runtime_directory = self.runtime_directory.clone();
        let record_for_check = record.clone();
        let (executable, model_path, mmproj_path) = tokio::task::spawn_blocking(move || {
            if !gguf::verify_model_files_exist(
                &record_for_check.model_path,
                &record_for_check.shard_files,
                record_for_check.mmproj_path.as_deref(),
            ) {
                return Err(format!(
                    "Local model '{}' files are missing on disk",
                    record_for_check.name
                ));
            }

            let executable = crate::asr::llama_server_executable_path(&runtime_directory)
                .and_then(|path| checked_file(&path, "llama-server executable"))?;
            let model_path = checked_file(&record_for_check.model_path, "Local model")?;
            let mmproj_path = match &record_for_check.mmproj_path {
                Some(path) => Some(checked_file(path, "Multimodal projector")?),
                None => None,
            };
            Ok::<_, String>((executable, model_path, mmproj_path))
        })
        .await
        .map_err(|error| {
            llm_error(
                "llm.request_failed",
                format!("Failed to verify local model files: {error}"),
                false,
            )
        })?
        .map_err(|detail| llm_error("llm.request_failed", detail, false))?;
        let effective_gpu = self
            .gpu_catalog
            .effective_preference(record.options.gpu_device.as_deref());
        let selection = Selection {
            executable,
            model_path,
            mmproj_path,
            alias: record.id.clone(),
            options: record.options.clone(),
            effective_gpu,
        };

        self.cancel_idle_unload();
        let wait_timeout =
            Duration::from_millis(record.options.request_timeout_ms.clamp(5_000, 60_000));
        let read_guard =
            tokio::time::timeout(wait_timeout, Arc::clone(&self.model_switch).read_owned())
                .await
                .map_err(|_| {
                    llm_error(
                        "llm.rate_limited",
                        "Local llama.cpp runtime is busy switching models",
                        true,
                    )
                })?;
        {
            let mut state = self.state.lock().await;
            let _ = check_child(&mut state);
            if state.selection.as_ref() == Some(&selection)
                && let Some(connection) = &state.connection
            {
                self.active_leases.fetch_add(1, Ordering::AcqRel);
                let lease = LocalLlamaLease {
                    _guard: read_guard,
                    active_leases: Arc::clone(&self.active_leases),
                };
                return Ok((connection.clone(), record, lease));
            }
        }
        drop(read_guard);

        let write_guard =
            tokio::time::timeout(wait_timeout, Arc::clone(&self.model_switch).write_owned())
                .await
                .map_err(|_| {
                    llm_error(
                        "llm.rate_limited",
                        "Local llama.cpp runtime is busy serving another model",
                        true,
                    )
                })?;
        let _startup = self.startup.lock().await;
        let generation = {
            let mut state = self.state.lock().await;
            let _ = check_child(&mut state);
            if state.selection.as_ref() == Some(&selection)
                && let Some(connection) = &state.connection
            {
                let connection = connection.clone();
                drop(state);
                let read_guard = write_guard.downgrade();
                self.active_leases.fetch_add(1, Ordering::AcqRel);
                let lease = LocalLlamaLease {
                    _guard: read_guard,
                    active_leases: Arc::clone(&self.active_leases),
                };
                return Ok((connection, record, lease));
            }
            stop_child(&mut state)
                .await
                .map_err(|detail| llm_error("llm.request_failed", detail, true))?;
            state.selection = Some(selection.clone());
            state.status = "loading";
            state.device = None;
            state.device_name = None;
            state.fallback = None;
            state.error = None;
            state.generation = state.generation.wrapping_add(1);
            state.generation
        };

        let guard = startup_guard(&self.state, generation);
        let result = self.start_selection(&selection, generation).await;
        std::mem::DropGuard::dismiss(guard);
        match result {
            Ok(connection) => {
                let read_guard = write_guard.downgrade();
                self.active_leases.fetch_add(1, Ordering::AcqRel);
                let lease = LocalLlamaLease {
                    _guard: read_guard,
                    active_leases: Arc::clone(&self.active_leases),
                };
                Ok((connection, record, lease))
            }
            Err(error) => {
                self.fail_startup(generation, &error.detail).await;
                Err(error)
            }
        }
    }

    pub async fn acquire_slot(&self, parallel: u8, timeout: Duration) -> Result<Permit, LlmError> {
        let gate = {
            let mut slots = self.slots.lock().expect("local llama slots lock");
            let parallel = parallel.clamp(1, 4);
            if slots.0 != parallel {
                *slots = (
                    parallel,
                    Arc::new(Gate::new(usize::from(parallel), MAX_WAITING_REQUESTS)),
                );
            }
            Arc::clone(&slots.1)
        };
        match tokio::time::timeout(timeout, gate.acquire()).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(detail)) => Err(llm_error("llm.rate_limited", detail, true)),
            Err(_) => Err(llm_error(
                "llm.timeout",
                "Local llama.cpp request timed out waiting for an inference slot",
                true,
            )),
        }
    }

    pub async fn load(&self, model_id: &str) -> Result<LocalLlamaRuntimeSnapshot, LlmError> {
        let record = self.models.get(model_id).ok_or_else(|| {
            llm_error(
                "llm.request_failed",
                format!("Custom local model '{model_id}' is not registered"),
                false,
            )
        })?;
        let capability = record
            .capabilities
            .first()
            .map(String::as_str)
            .unwrap_or(CAPABILITY_IMAGE_UNDERSTANDING);
        let (conn, loaded) = self.ensure_ready(model_id, capability, false).await?;
        self.schedule_idle_unload(loaded.options.idle_unload_seconds, conn.generation);
        Ok(self.snapshot().await)
    }

    pub async fn stop(&self) -> Result<(), String> {
        self.cancel_idle_unload();
        let mut state = self.state.lock().await;
        state.selection = None;
        state.status = "not_loaded";
        state.device = None;
        state.device_name = None;
        state.fallback = None;
        state.error = None;
        state.generation = state.generation.wrapping_add(1);
        stop_child(&mut state).await
    }

    pub async fn stop_if_loaded(&self, model_id: &str) -> Result<(), String> {
        let loaded = {
            let state = self.state.lock().await;
            state
                .selection
                .as_ref()
                .is_some_and(|selection| selection.alias == model_id)
        };
        if loaded {
            self.stop().await?;
        }
        Ok(())
    }

    pub async fn snapshot(&self) -> LocalLlamaRuntimeSnapshot {
        let runtime_available = if crate::platform_capabilities::managed_inference_supported() {
            let runtime_directory = self.runtime_directory.clone();
            tokio::task::spawn_blocking(move || {
                crate::asr::llama_server_executable_path(&runtime_directory)
                    .is_ok_and(|path| path.is_file())
            })
            .await
            .unwrap_or(false)
        } else {
            false
        };
        let gpu_devices = if runtime_available {
            self.devices().await
        } else {
            Vec::new()
        };
        let mut state = self.state.lock().await;
        let _ = check_child(&mut state);
        LocalLlamaRuntimeSnapshot {
            status: state.status,
            active_model_id: state
                .selection
                .as_ref()
                .map(|selection| selection.alias.clone()),
            device: state.device,
            device_name: state.device_name.clone(),
            fallback: state.fallback.clone(),
            runtime_available,
            gpu_devices,
            error: state.error.clone(),
        }
    }

    async fn start_selection(
        &self,
        selection: &Selection,
        generation: u64,
    ) -> Result<LocalLlamaConnection, LlmError> {
        let requested_device = selection.options.device.as_str();
        let mut pre_fallback: Option<String> = None;
        let gpu_target = if requested_device == "cpu" || selection.options.gpu_layers == 0 {
            None
        } else if !crate::platform_capabilities::qwen_vulkan_supported() {
            if requested_device == "gpu" {
                return Err(llm_error(
                    "llm.request_failed",
                    "This build does not include the Vulkan backend for local llama.cpp",
                    false,
                ));
            }
            None
        } else {
            match self
                .gpu_catalog
                .resolve_vulkan_device(selection.options.gpu_device.as_deref())
                .await
            {
                Ok(gpu) => Some(gpu),
                Err(err) if requested_device == "gpu" => {
                    return Err(llm_error("llm.request_failed", err, false));
                }
                Err(err) => {
                    if selection.effective_gpu != "auto" {
                        pre_fallback = Some(err);
                    }
                    None
                }
            }
        };

        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let first_deadline = if requested_device == "auto" && gpu_target.is_some() {
            Instant::now() + STARTUP_TIMEOUT / 2
        } else {
            deadline
        };
        if let Some(reason) = pre_fallback {
            let mut state = self.state.lock().await;
            if state.generation == generation {
                state.fallback = Some(reason);
            }
        }

        let result = self
            .launch(selection, generation, gpu_target.as_ref(), first_deadline)
            .await;
        match result {
            Err(error)
                if requested_device == "auto"
                    && gpu_target.is_some()
                    && Instant::now() < deadline =>
            {
                {
                    let mut state = self.state.lock().await;
                    if state.generation != generation {
                        return Err(error);
                    }
                    let _ = stop_child(&mut state).await;
                    state.fallback = Some(error.detail);
                }
                self.launch(selection, generation, None, deadline).await
            }
            other => other,
        }
    }

    async fn launch(
        &self,
        selection: &Selection,
        generation: u64,
        gpu_target: Option<&GpuDevice>,
        deadline: Instant,
    ) -> Result<LocalLlamaConnection, LlmError> {
        let device = if gpu_target.is_some() { "gpu" } else { "cpu" };
        let vulkan_id = gpu_target.map(|gpu| gpu.id.as_str());
        'attempts: for attempt in 0..3usize {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|error| {
                llm_error(
                    "llm.request_failed",
                    format!("Could not reserve a local llama.cpp port: {error}"),
                    true,
                )
            })?;
            let port = listener
                .local_addr()
                .map_err(|error| llm_error("llm.request_failed", error.to_string(), true))?
                .port();
            let token = uuid::Uuid::new_v4().simple().to_string();
            let threads = selection
                .options
                .threads
                .map(usize::from)
                .unwrap_or_else(|| {
                    std::thread::available_parallelism()
                        .map(|count| (count.get() / 2).clamp(1, 4))
                        .unwrap_or(1)
                });

            let mut command = runtime_command(&selection.executable);
            command
                .args(launch_args(
                    &selection.model_path,
                    selection.mmproj_path.as_deref(),
                    port,
                    &selection.alias,
                    vulkan_id,
                    threads,
                    &selection.options,
                ))
                .env("LLAMA_API_KEY", &token)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let diagnostics = Arc::new(StdMutex::new(VecDeque::<String>::new()));
            {
                let mut state = self.state.lock().await;
                if state.generation != generation {
                    return Err(llm_error(
                        "llm.request_failed",
                        "Local llama.cpp startup was cancelled",
                        false,
                    ));
                }
                state.status = "loading";
                state.device = Some(device);
                state.device_name = gpu_target.map(|gpu| gpu.name.clone());
                state.error = None;
            }
            drop(listener);

            let mut child = command.spawn().map_err(|error| {
                llm_error(
                    "llm.request_failed",
                    format!("Could not start local llama-server: {error}"),
                    true,
                )
            })?;
            arm_orphan_guard(&child);

            let mut stderr_task = {
                let mut state = self.state.lock().await;
                if state.generation != generation {
                    drop(state);
                    let pid = child.id();
                    let _ = child.kill().await;
                    if let Some(pid) = pid {
                        disarm_orphan_guard(pid);
                    }
                    return Err(llm_error(
                        "llm.request_failed",
                        "Local llama.cpp startup was cancelled",
                        false,
                    ));
                }
                let stderr = child.stderr.take().expect("piped stderr");
                let tail = Arc::clone(&diagnostics);
                let redacted = token.clone();
                let handle = tokio::spawn(async move {
                    let mut lines = BufReader::new(stderr).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let line = line
                            .replace(&redacted, "[redacted]")
                            .chars()
                            .take(512)
                            .collect();
                        let mut tail = tail.lock().expect("local llama diagnostics lock");
                        if tail.len() == 16 {
                            tail.pop_front();
                        }
                        tail.push_back(line);
                    }
                });
                state.child = Some(child);
                Some(handle)
            };

            let origin = format!("http://127.0.0.1:{port}");
            let probe_http = self.http.clone();
            loop {
                let exited_error =
                    {
                        let mut state = self.state.lock().await;
                        let _ = check_child(&mut state);
                        if state.generation != generation {
                            return Err(llm_error(
                                "llm.request_failed",
                                "Local llama.cpp startup was cancelled",
                                false,
                            ));
                        }
                        if state.child.is_none() {
                            Some(state.error.clone().unwrap_or_else(|| {
                                "Local llama-server exited during startup".into()
                            }))
                        } else {
                            None
                        }
                    };
                if let Some(error) = exited_error {
                    if let Some(task) = stderr_task.take() {
                        let _ = tokio::time::timeout(Duration::from_millis(200), task).await;
                    }
                    if attempt < 2
                        && Instant::now() < deadline
                        && is_address_in_use_diagnostic(&diagnostics)
                    {
                        tracing::warn!(
                            port,
                            attempt = attempt + 1,
                            "Local llama-server ephemeral port conflicted on startup; retrying"
                        );
                        continue 'attempts;
                    }
                    return Err(llm_error(
                        "llm.request_failed",
                        with_diagnostics(error, &diagnostics),
                        true,
                    ));
                }

                match tokio::time::timeout(
                    Duration::from_secs(2),
                    probe_ready(
                        &probe_http,
                        &origin,
                        &token,
                        &selection.alias,
                        "Local llama.cpp",
                    ),
                )
                .await
                {
                    Ok(Ok(true)) => {
                        let mut state = self.state.lock().await;
                        if state.generation != generation {
                            return Err(llm_error(
                                "llm.request_failed",
                                "Local llama.cpp startup was cancelled",
                                false,
                            ));
                        }
                        let connection = LocalLlamaConnection {
                            origin,
                            token,
                            generation,
                        };
                        state.connection = Some(connection.clone());
                        state.status = "ready";
                        state.error = None;
                        return Ok(connection);
                    }
                    Ok(Ok(false)) | Err(_) => {}
                    Ok(Err(error)) => {
                        if attempt < 2 && Instant::now() < deadline {
                            {
                                let mut state = self.state.lock().await;
                                if state.generation != generation {
                                    return Err(llm_error(
                                        "llm.request_failed",
                                        "Local llama.cpp startup was cancelled",
                                        false,
                                    ));
                                }
                                let _ = stop_child(&mut state).await;
                            }
                            if let Some(task) = stderr_task.take() {
                                let _ =
                                    tokio::time::timeout(Duration::from_millis(200), task).await;
                            }
                            continue 'attempts;
                        }
                        return Err(llm_error(
                            "llm.request_failed",
                            with_diagnostics(error, &diagnostics),
                            true,
                        ));
                    }
                }
                if Instant::now() >= deadline {
                    return Err(llm_error(
                        "llm.timeout",
                        with_diagnostics(
                            "Local llama-server did not become ready in time".into(),
                            &diagnostics,
                        ),
                        true,
                    ));
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        Err(llm_error(
            "llm.request_failed",
            "Local llama-server failed to bind a local port",
            true,
        ))
    }

    async fn fail_startup(&self, generation: u64, error: &str) {
        let mut state = self.state.lock().await;
        if state.generation == generation {
            state.status = "error";
            state.error = Some(error.to_owned());
            let _ = stop_child(&mut state).await;
        }
    }
}

pub(crate) fn launch_args(
    model: &Path,
    mmproj: Option<&Path>,
    port: u16,
    alias: &str,
    vulkan_device: Option<&str>,
    threads: usize,
    options: &LocalLlamaOptions,
) -> Vec<OsString> {
    let parallel = options.parallel.clamp(1, 4);
    let total_ctx = u64::from(options.ctx_size)
        .saturating_mul(u64::from(parallel))
        .min(131_072);
    let mut args = vec![
        "--model".into(),
        model.as_os_str().into(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--alias".into(),
        alias.into(),
        "--no-webui".into(),
        "--cors-origins".into(),
        "localhost".into(),
        "--ctx-size".into(),
        total_ctx.to_string().into(),
        "--parallel".into(),
        parallel.to_string().into(),
        "--threads".into(),
        threads.to_string().into(),
        "--threads-batch".into(),
        threads.to_string().into(),
    ];
    if let Some(mmproj) = mmproj {
        args.extend(["--mmproj".into(), mmproj.as_os_str().into()]);
    }
    if options.jinja {
        args.push("--jinja".into());
    }
    if options.reasoning_format != "auto" {
        args.extend([
            "--reasoning-format".into(),
            options.reasoning_format.clone().into(),
        ]);
    }
    append_gpu_args(
        &mut args,
        vulkan_device,
        options.gpu_layers,
        mmproj.is_some(),
    );
    args
}

fn checked_file(path: &Path, label: &str) -> Result<PathBuf, String> {
    let absolute = super::gguf::clean_display_path(
        std::fs::canonicalize(path)
            .map_err(|error| format!("{label} {} is unavailable: {error}", path.display()))?,
    );
    if !absolute.is_file() {
        return Err(format!("{label} path is not a file: {}", path.display()));
    }
    Ok(absolute)
}

fn check_child(state: &mut RuntimeState) -> Result<(), String> {
    if let Some(child) = &mut state.child
        && let Some(exit) = child.try_wait().map_err(|error| error.to_string())?
    {
        state.child = None;
        state.connection = None;
        state.status = "error";
        state.error = Some(format!("Local llama-server exited: {exit}"));
    }
    Ok(())
}

async fn stop_child(state: &mut RuntimeState) -> Result<(), String> {
    state.connection = None;
    stop_managed(&mut state.child, "local llama.cpp").await
}

type StartupGuard =
    std::mem::DropGuard<(Arc<Mutex<RuntimeState>>, u64), fn((Arc<Mutex<RuntimeState>>, u64))>;

fn startup_guard(state: &Arc<Mutex<RuntimeState>>, generation: u64) -> StartupGuard {
    fn rollback((state, generation): (Arc<Mutex<RuntimeState>>, u64)) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut state = state.lock().await;
                if state.generation == generation && state.connection.is_none() {
                    state.selection = None;
                    state.status = "not_loaded";
                    state.device = None;
                    state.device_name = None;
                    state.fallback = None;
                    state.error = None;
                    state.generation = state.generation.wrapping_add(1);
                    let _ = stop_child(&mut state).await;
                }
            });
        }
    }
    std::mem::DropGuard::new((Arc::clone(state), generation), rollback)
}

fn llm_error(code: &'static str, detail: impl Into<String>, retryable: bool) -> LlmError {
    LlmError {
        code,
        detail: detail.into(),
        retryable,
        retry_after: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_handle_cpu_gpu_and_mmproj() {
        let mut opts = LocalLlamaOptions {
            reasoning_format: "none".into(),
            ..LocalLlamaOptions::default()
        };
        let cpu = launch_args(
            Path::new("model.gguf"),
            Some(Path::new("mmproj.gguf")),
            41000,
            "local-demo",
            None,
            4,
            &opts,
        )
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();

        assert!(cpu.windows(2).any(|w| w == ["--mmproj", "mmproj.gguf"]));
        assert!(cpu.windows(2).any(|w| w == ["--device", "none"]));
        assert!(cpu.windows(2).any(|w| w == ["--gpu-layers", "0"]));
        assert!(cpu.windows(2).any(|w| w == ["--ctx-size", "4096"]));
        assert!(cpu.windows(2).any(|w| w == ["--parallel", "1"]));
        assert!(cpu.windows(2).any(|w| w == ["--reasoning-format", "none"]));
        assert!(cpu.contains(&"--no-mmproj-offload".into()));
        assert!(cpu.contains(&"--jinja".into()));
        assert!(!cpu.contains(&"--api-key".into()));

        opts.reasoning_format = "auto".into();
        opts.parallel = 2;
        let gpu = launch_args(
            Path::new("model.gguf"),
            Some(Path::new("mmproj.gguf")),
            41001,
            "local-demo",
            Some("Vulkan1"),
            4,
            &opts,
        )
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
        assert!(!gpu.iter().any(|a| a == "--reasoning-format"));
        assert!(gpu.windows(2).any(|w| w == ["--ctx-size", "8192"]));
        assert!(gpu.windows(2).any(|w| w == ["--parallel", "2"]));
        if crate::platform_capabilities::qwen_vulkan_supported() {
            assert!(gpu.windows(2).any(|w| w == ["--gpu-layers", "all"]));
            assert!(gpu.windows(2).any(|w| w == ["--device", "Vulkan1"]));
            assert!(gpu.windows(2).any(|w| w == ["--split-mode", "none"]));
            assert!(gpu.windows(2).any(|w| w == ["--mmproj-device", "Vulkan1"]));
        } else {
            assert!(gpu.windows(2).any(|w| w == ["--gpu-layers", "0"]));
        }
    }

    #[tokio::test]
    async fn stop_and_stop_if_loaded_clear_matching_model() {
        let dir = tempfile::tempdir().unwrap();
        let models = Arc::new(CustomLocalModels::load(dir.path().join("reg.json")).unwrap());
        let runtime = LocalLlamaRuntime::new(dir.path().to_path_buf(), models);
        {
            let mut state = runtime.state.lock().await;
            state.selection = Some(Selection {
                executable: PathBuf::from("llama-server"),
                model_path: PathBuf::from("m.gguf"),
                mmproj_path: None,
                alias: "local-a".into(),
                options: LocalLlamaOptions::default(),
                effective_gpu: "auto".into(),
            });
            state.status = "ready";
            state.generation = 5;
        }

        runtime.stop_if_loaded("local-other").await.unwrap();
        assert_eq!(runtime.state.lock().await.status, "ready");

        runtime.stop_if_loaded("local-a").await.unwrap();
        let state = runtime.state.lock().await;
        assert_eq!(state.status, "not_loaded");
        assert!(state.selection.is_none());
        assert_eq!(state.generation, 6);
    }

    #[tokio::test]
    async fn ensure_ready_detects_missing_files_and_snapshot_checks_runtime() {
        use crate::llm::local_models::ImportLocalModelInput;
        use crate::providers::CAPABILITY_TEXT_GENERATION;

        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("missing-check.gguf");
        let mut gguf = Vec::new();
        gguf.extend_from_slice(b"GGUF");
        gguf.extend_from_slice(&3u32.to_le_bytes());
        gguf.extend_from_slice(&0u64.to_le_bytes());
        gguf.extend_from_slice(&2u64.to_le_bytes());
        for (k, v) in [
            ("general.architecture", "llama"),
            ("general.name", "Missing Check"),
        ] {
            gguf.extend_from_slice(&(k.len() as u64).to_le_bytes());
            gguf.extend_from_slice(k.as_bytes());
            gguf.extend_from_slice(&8u32.to_le_bytes());
            gguf.extend_from_slice(&(v.len() as u64).to_le_bytes());
            gguf.extend_from_slice(v.as_bytes());
        }
        std::fs::write(&model, gguf).unwrap();

        let models = Arc::new(CustomLocalModels::load(dir.path().join("reg.json")).unwrap());
        let imported = models
            .import(ImportLocalModelInput {
                model_path: model.to_string_lossy().into_owned(),
                mmproj_path: None,
                name: None,
                capabilities: None,
                options: None,
            })
            .unwrap();
        let runtime = LocalLlamaRuntime::new(dir.path().to_path_buf(), models);

        let snap = runtime.snapshot().await;
        assert!(!snap.runtime_available);
        assert_eq!(snap.status, "not_loaded");

        std::fs::remove_file(&model).unwrap();
        let err = runtime
            .ensure_ready(&imported.record.id, CAPABILITY_TEXT_GENERATION, false)
            .await
            .unwrap_err();
        if crate::platform_capabilities::managed_inference_supported() {
            assert_eq!(err.code, "llm.request_failed");
            assert!(
                err.detail.contains("files are missing on disk"),
                "unexpected detail: {}",
                err.detail
            );
            assert!(!err.retryable);
        } else {
            assert_eq!(err.code, "llm.unsupported_provider");
        }
    }
}
