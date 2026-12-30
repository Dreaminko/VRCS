use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{
    Arc, Mutex as StdMutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;
use tokio::sync::Mutex;

use crate::gpu::{GpuCatalog, GpuDevice};
use crate::llm::llama_server::{
    append_gpu_args, arm_orphan_guard, probe_ready, runtime_command, stop_child as stop_managed,
    with_diagnostics,
};

#[cfg(test)]
#[path = "qwen_runtime_tests.rs"]
mod tests;

#[derive(Clone, Debug)]
pub(crate) struct QwenConnection {
    pub(crate) base_url: String,
    pub(crate) token: String,
    pub(crate) model: String,
    pub(crate) generation: u64,
    pub(crate) session: u64,
}

#[derive(Clone, PartialEq, Eq)]
struct Selection {
    executable: PathBuf,
    model: PathBuf,
    mmproj: PathBuf,
    alias: String,
    device: String,
    gpu_device: Option<String>,
    effective_gpu: String,
}

#[derive(Serialize)]
pub(crate) struct RuntimeSnapshot {
    pub(crate) status: &'static str,
    pub(crate) error: Option<String>,
    pub(crate) device: Option<&'static str>,
    pub(crate) device_name: Option<String>,
    fallback: Option<String>,
}

struct RuntimeState {
    child: Option<Child>,
    selection: Option<Selection>,
    connection: Option<QwenConnection>,
    generation: u64,
    session: u64,
    status: &'static str,
    error: Option<String>,
    device: Option<&'static str>,
    device_name: Option<String>,
    fallback: Option<String>,
}
impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            child: None,
            selection: None,
            connection: None,
            generation: 0,
            session: 0,
            status: "not_loaded",
            error: None,
            device: None,
            device_name: None,
            fallback: None,
        }
    }
}

const IDLE_UNLOAD_TTL: Duration = Duration::from_secs(300);

pub(crate) struct QwenRuntime {
    pub(super) directory: PathBuf,
    gpu_catalog: Arc<GpuCatalog>,
    state: Arc<Mutex<RuntimeState>>,
    startup: Mutex<()>,
    leases: Arc<AtomicUsize>,
    deferred_stop: Arc<AtomicBool>,
    keep_loaded: Arc<AtomicBool>,
    idle_unload: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    http: reqwest::Client,
    pub(crate) requests: crate::work_priority::Gate,
}

pub(crate) struct QwenLease {
    leases: Arc<AtomicUsize>,
    deferred_stop: Arc<AtomicBool>,
    runtime: Arc<QwenRuntime>,
}

impl Drop for QwenLease {
    fn drop(&mut self) {
        if self.leases.fetch_sub(1, Ordering::AcqRel) == 1
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let runtime = Arc::clone(&self.runtime);
            if self.deferred_stop.swap(false, Ordering::AcqRel) {
                handle.spawn(async move {
                    if let Err(error) = runtime.stop().await {
                        tracing::warn!(%error, "Failed to stop deferred Qwen ASR runtime on lease drop");
                    }
                });
            } else {
                runtime.schedule_idle_unload();
            }
        }
    }
}

impl Drop for QwenRuntime {
    fn drop(&mut self) {
        self.cancel_idle_unload();
    }
}

impl QwenRuntime {
    pub(crate) fn new(directory: PathBuf) -> Self {
        let gpu_catalog = Arc::new(GpuCatalog::new(directory.clone(), "auto".to_owned()));
        Self {
            gpu_catalog,
            directory: super::qwen_runtime_download::runtime_directory(&directory),
            state: Arc::new(Mutex::new(RuntimeState::default())),
            startup: Mutex::new(()),
            leases: Arc::new(AtomicUsize::new(0)),
            deferred_stop: Arc::new(AtomicBool::new(false)),
            keep_loaded: Arc::new(AtomicBool::new(false)),
            idle_unload: StdMutex::new(None),
            requests: crate::work_priority::Gate::new(2, 32),
            http: crate::http_client_builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(2))
                .build()
                .expect("static local HTTP client options are valid"),
        }
    }

    pub(crate) fn with_gpu_catalog(mut self, gpu_catalog: Arc<GpuCatalog>) -> Self {
        self.gpu_catalog = gpu_catalog;
        self
    }

    fn cancel_idle_unload(&self) {
        if let Ok(mut slot) = self.idle_unload.lock()
            && let Some(task) = slot.take()
        {
            task.abort();
        }
    }

    fn schedule_idle_unload(&self) {
        let Ok(mut slot) = self.idle_unload.lock() else {
            return;
        };
        if let Some(task) = slot.take() {
            task.abort();
        }
        if self.keep_loaded.load(Ordering::Acquire) {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let state = Arc::clone(&self.state);
        let leases = Arc::clone(&self.leases);
        let keep_loaded = Arc::clone(&self.keep_loaded);
        *slot = Some(handle.spawn(async move {
            tokio::time::sleep(IDLE_UNLOAD_TTL).await;
            let mut state = state.lock().await;
            if !keep_loaded.load(Ordering::Acquire)
                && leases.load(Ordering::Acquire) == 0
                && state.child.is_some()
            {
                tracing::debug!(session = state.session, "Idle-unloading Qwen ASR runtime");
                if let Err(error) = unload_runtime(&mut state).await {
                    tracing::warn!(%error, "Failed to idle-unload Qwen ASR runtime");
                }
            }
        }));
    }

    pub(crate) fn set_keep_loaded(&self, enabled: bool) {
        if self.keep_loaded.swap(enabled, Ordering::AcqRel) != enabled {
            self.schedule_idle_unload();
        }
    }

    pub(crate) fn acquire_lease(self: &Arc<Self>) -> QwenLease {
        self.cancel_idle_unload();
        self.leases.fetch_add(1, Ordering::AcqRel);
        QwenLease {
            leases: Arc::clone(&self.leases),
            deferred_stop: Arc::clone(&self.deferred_stop),
            runtime: Arc::clone(self),
        }
    }

    pub(crate) async fn devices(&self) -> Vec<String> {
        self.gpu_catalog
            .vulkan_devices(false)
            .await
            .into_iter()
            .map(|device| device.raw_label)
            .collect()
    }

    pub(crate) async fn invalidate_gpu_cache(&self) {
        self.gpu_catalog.invalidate_vulkan_cache().await;
    }

    pub(crate) fn executable_path(&self) -> Result<PathBuf, String> {
        executable_path_in(&self.directory)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn ensure_started(
        &self,
        executable: &Path,
        model: &Path,
        mmproj: &Path,
        alias: &str,
        device: &str,
        gpu_device: Option<&str>,
        timeout: Duration,
    ) -> Result<QwenConnection, String> {
        let effective_gpu = self.gpu_catalog.effective_preference(gpu_device);
        let selection = Selection {
            executable: checked_file(executable)?,
            model: checked_file(model)?,
            mmproj: checked_file(mmproj)?,
            alias: alias.to_owned(),
            device: device.to_owned(),
            gpu_device: gpu_device.map(str::to_owned),
            effective_gpu,
        };
        if alias.trim().is_empty() {
            return Err("A Qwen ASR model alias is required".into());
        }
        if !["auto", "cpu", "gpu"].contains(&device) {
            return Err("Unsupported Qwen ASR device".into());
        }
        self.cancel_idle_unload();
        let _startup = self.startup.lock().await;
        let session = {
            let mut state = self.state.lock().await;
            check_child(&mut state)?;
            let same_selection = state.selection.as_ref() == Some(&selection);
            if same_selection && let Some(connection) = &state.connection {
                self.schedule_idle_unload();
                return Ok(connection.clone());
            }
            stop_child(&mut state).await?;
            if !same_selection {
                state.session = state.session.wrapping_add(1);
            }
            state.selection = Some(selection.clone());
            state.status = "loading";
            state.error = None;
            state.fallback = None;
            state.session
        };
        let guard = startup_guard(&self.state, session);
        self.deferred_stop.store(false, Ordering::Release);
        let result = self.start_selection(selection, session, timeout).await;
        std::mem::DropGuard::dismiss(guard);
        if result.is_ok() {
            self.schedule_idle_unload();
        }
        result
    }

    // Stopped or replaced captures must not be resurrected by old workers.
    pub(crate) async fn reconnect(
        &self,
        previous: &QwenConnection,
    ) -> Result<QwenConnection, String> {
        self.cancel_idle_unload();
        let _startup = self.startup.lock().await;
        let selection = {
            let mut state = self.state.lock().await;
            check_child(&mut state)?;
            if state.session != previous.session {
                return Err("Managed Qwen ASR session was stopped or replaced".into());
            }
            if let Some(connection) = &state.connection {
                self.schedule_idle_unload();
                return Ok(connection.clone());
            }
            let selection = state
                .selection
                .clone()
                .ok_or("Managed Qwen ASR session was stopped")?;
            state.status = "loading";
            state.error = None;
            selection
        };
        let guard = startup_guard(&self.state, previous.session);
        let result = self
            .start_selection(selection, previous.session, Duration::from_secs(120))
            .await;
        std::mem::DropGuard::dismiss(guard);
        if result.is_ok() {
            self.schedule_idle_unload();
        }
        result
    }

    async fn start_selection(
        &self,
        selection: Selection,
        session: u64,
        timeout: Duration,
    ) -> Result<QwenConnection, String> {
        let mut pre_fallback: Option<String> = None;
        let gpu_target = if selection.device == "cpu" {
            None
        } else if !crate::platform_capabilities::qwen_vulkan_supported() {
            if selection.device == "gpu" {
                let err = "This build does not include the Vulkan backend for Qwen ASR".to_owned();
                let mut state = self.state.lock().await;
                if state.session == session {
                    stop_child(&mut state).await?;
                    state.status = "error";
                    state.error = Some(err.clone());
                }
                return Err(err);
            }
            None
        } else {
            match self
                .gpu_catalog
                .resolve_vulkan_device(selection.gpu_device.as_deref())
                .await
            {
                Ok(gpu) => Some(gpu),
                Err(err) if selection.device == "gpu" => {
                    let mut state = self.state.lock().await;
                    if state.session == session {
                        stop_child(&mut state).await?;
                        state.status = "error";
                        state.error = Some(err.clone());
                    }
                    return Err(err);
                }
                Err(err) => {
                    if selection.effective_gpu != "auto" {
                        pre_fallback = Some(err);
                    }
                    None
                }
            }
        };
        let deadline = Instant::now() + timeout;
        let first_deadline = if selection.device == "auto" && gpu_target.is_some() {
            Instant::now() + timeout / 2
        } else {
            deadline
        };
        if let Some(reason) = pre_fallback {
            let mut state = self.state.lock().await;
            if state.session == session {
                state.fallback = Some(reason);
            }
        }
        let result = self
            .launch(&selection, session, gpu_target.as_ref(), first_deadline)
            .await;
        let result = match result {
            Err(error)
                if selection.device == "auto"
                    && gpu_target.is_some()
                    && Instant::now() < deadline =>
            {
                let mut state = self.state.lock().await;
                if state.session != session {
                    return Err(error);
                }
                stop_child(&mut state).await?;
                state.fallback = Some(error);
                drop(state);
                self.launch(&selection, session, None, deadline).await
            }
            result => result,
        };
        if let Err(error) = &result {
            let mut state = self.state.lock().await;
            if state.session == session {
                stop_child(&mut state).await?;
                state.status = "error";
                state.error = Some(error.clone());
            }
        }
        result
    }

    async fn launch(
        &self,
        selection: &Selection,
        session: u64,
        gpu_target: Option<&GpuDevice>,
        deadline: Instant,
    ) -> Result<QwenConnection, String> {
        let device = if gpu_target.is_some() { "gpu" } else { "cpu" };
        let vulkan_id = gpu_target.map(|gpu| gpu.id.as_str());
        'attempts: for attempt in 0..3usize {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")
                .map_err(|error| format!("Could not reserve a Qwen ASR port: {error}"))?;
            let port = listener
                .local_addr()
                .map_err(|error| error.to_string())?
                .port();
            let token = uuid::Uuid::new_v4().simple().to_string();
            let threads = std::thread::available_parallelism()
                .map(|count| (count.get() / 2).clamp(1, 4))
                .unwrap_or(1);
            let mut command = runtime_command(&selection.executable);
            command
                .args(launch_args(
                    &selection.model,
                    &selection.mmproj,
                    port,
                    &selection.alias,
                    vulkan_id,
                    threads,
                ))
                .env("LLAMA_API_KEY", &token)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let diagnostics = Arc::new(StdMutex::new(VecDeque::<String>::new()));
            let mut stderr_task = {
                let mut state = self.state.lock().await;
                if state.session != session {
                    return Err("Qwen ASR startup was cancelled".into());
                }
                state.status = "loading";
                state.error = None;
                drop(listener);
                let mut child = command
                    .spawn()
                    .map_err(|error| format!("Could not start Qwen ASR runtime: {error}"))?;
                arm_orphan_guard(&child);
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
                        let mut tail = tail.lock().expect("runtime diagnostics lock");
                        if tail.len() == 12 {
                            tail.pop_front();
                        }
                        tail.push_back(line);
                    }
                });
                state.generation = state.generation.wrapping_add(1);
                state.child = Some(child);
                state.device = Some(device);
                state.device_name = gpu_target.map(|gpu| gpu.name.clone());
                Some(handle)
            };
            let origin = format!("http://127.0.0.1:{port}");
            loop {
                let exited_error = {
                    let mut state = self.state.lock().await;
                    if state.session != session {
                        return Err("Qwen ASR startup was cancelled".into());
                    }
                    check_child(&mut state)?;
                    if state.child.is_none() {
                        Some(
                            state
                                .error
                                .clone()
                                .unwrap_or_else(|| "Qwen ASR runtime exited during startup".into()),
                        )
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
                            "Qwen ASR ephemeral port conflicted on startup; retrying"
                        );
                        continue 'attempts;
                    }
                    return Err(with_diagnostics(error, &diagnostics));
                }
                match probe_ready(&self.http, &origin, &token, &selection.alias, "Qwen ASR").await {
                    Ok(true) => {
                        let mut state = self.state.lock().await;
                        if state.session != session {
                            return Err("Qwen ASR startup was cancelled".into());
                        }
                        let connection = QwenConnection {
                            base_url: format!("{origin}/v1"),
                            token,
                            model: selection.alias.clone(),
                            generation: state.generation,
                            session,
                        };
                        state.status = "ready";
                        state.error = None;
                        state.connection = Some(connection.clone());
                        return Ok(connection);
                    }
                    Ok(false) => {}
                    Err(error) => {
                        if attempt < 2 && Instant::now() < deadline {
                            {
                                let mut state = self.state.lock().await;
                                if state.session != session {
                                    return Err("Qwen ASR startup was cancelled".into());
                                }
                                let _ = stop_child(&mut state).await;
                            }
                            if let Some(task) = stderr_task.take() {
                                let _ =
                                    tokio::time::timeout(Duration::from_millis(200), task).await;
                            }
                            tracing::warn!(
                                port,
                                attempt = attempt + 1,
                                %error,
                                "Qwen ASR startup probe failed; retrying on a fresh port"
                            );
                            continue 'attempts;
                        }
                        return Err(with_diagnostics(error, &diagnostics));
                    }
                }
                if Instant::now() >= deadline {
                    return Err(with_diagnostics(
                        "Qwen ASR runtime did not become ready in time".into(),
                        &diagnostics,
                    ));
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        Err("Qwen ASR runtime failed to bind a local port".into())
    }

    pub(crate) async fn connection(&self) -> Result<Option<QwenConnection>, String> {
        let mut state = self.state.lock().await;
        check_child(&mut state)?;
        if state.connection.is_some() {
            self.schedule_idle_unload();
        }
        Ok(state.connection.clone())
    }
    pub(crate) async fn snapshot(&self) -> RuntimeSnapshot {
        let mut state = self.state.lock().await;
        if let Err(error) = check_child(&mut state) {
            state.status = "error";
            state.error = Some(error);
        }
        RuntimeSnapshot {
            status: state.status,
            error: state.error.clone(),
            device: state.device,
            device_name: state.device_name.clone(),
            fallback: state.fallback.clone(),
        }
    }
    pub(crate) async fn uses_package(&self, package: &str) -> Result<bool, String> {
        let mut state = self.state.lock().await;
        check_child(&mut state)?;
        Ok(state
            .selection
            .as_ref()
            .is_some_and(|selection| selection.alias == package))
    }
    pub(crate) async fn cancel_loading(&self) -> Result<(), String> {
        if self.leases.load(Ordering::Acquire) > 0 {
            self.deferred_stop.store(true, Ordering::Release);
            return Ok(());
        }
        let mut state = self.state.lock().await;
        if state.status == "loading" {
            stop_session(&mut state).await?;
        }
        Ok(())
    }
    pub(crate) async fn stop(&self) -> Result<(), String> {
        self.cancel_idle_unload();
        if self.leases.load(Ordering::Acquire) > 0 {
            self.deferred_stop.store(true, Ordering::Release);
            return Ok(());
        }
        let mut state = self.state.lock().await;
        stop_session(&mut state).await
    }
    pub(crate) async fn force_stop(&self) -> Result<(), String> {
        self.cancel_idle_unload();
        self.deferred_stop.store(false, Ordering::Release);
        let mut state = self.state.lock().await;
        stop_session(&mut state).await
    }
}

pub(super) fn executable_path_in(directory: &Path) -> Result<PathBuf, String> {
    let asset = super::qwen_runtime_download::assets::current()?;
    if std::env::var_os("VRCS_LLAMA_SERVER").is_none()
        && super::qwen_runtime_download::installed(directory)
    {
        return Ok(directory.join(&asset.executable));
    }
    executable_path()
}

pub(crate) fn executable_path() -> Result<PathBuf, String> {
    super::qwen_runtime_download::assets::current()?;
    if let Some(path) = std::env::var_os("VRCS_LLAMA_SERVER") {
        return Ok(PathBuf::from(path));
    }
    let current = std::env::current_exe()
        .map_err(|error| format!("Could not locate the Core executable: {error}"))?;
    let parent = current
        .parent()
        .ok_or("Core executable has no parent directory")?;
    let name = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    let bundled = parent.join("qwen-runtime").join(name);
    if bundled.is_file() {
        return Ok(bundled);
    }
    let adjacent = parent.join(name);
    if adjacent.is_file() {
        return Ok(adjacent);
    }
    #[cfg(debug_assertions)]
    {
        let staged = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../apps/desktop/src-tauri/resources/qwen-runtime")
            .join(name);
        if staged.is_file() {
            return Ok(staged);
        }
    }
    Ok(bundled)
}
fn is_address_in_use_diagnostic(diagnostics: &Arc<StdMutex<VecDeque<String>>>) -> bool {
    let tail = diagnostics.lock().expect("runtime diagnostics lock");
    tail.iter().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("address already in use")
            || lower.contains("only one usage of each socket address")
            || lower.contains("eaddrinuse")
            || lower.contains("couldn't bind")
            || lower.contains("failed to bind")
            || lower.contains("failed to listen")
            || lower.contains("10048")
    })
}

fn checked_file(path: &Path) -> Result<PathBuf, String> {
    let absolute = std::fs::canonicalize(path).map_err(|error| {
        format!(
            "Qwen ASR runtime file {} is unavailable: {error}",
            path.display()
        )
    })?;
    if !absolute.is_file() {
        return Err(format!(
            "Qwen ASR runtime path is not a file: {}",
            path.display()
        ));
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
        state.error = Some(format!("Qwen ASR runtime exited: {exit}"));
    }
    Ok(())
}
type StartupGuard =
    std::mem::DropGuard<(Arc<Mutex<RuntimeState>>, u64), fn((Arc<Mutex<RuntimeState>>, u64))>;

fn startup_guard(state: &Arc<Mutex<RuntimeState>>, session: u64) -> StartupGuard {
    fn rollback((state, session): (Arc<Mutex<RuntimeState>>, u64)) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut state = state.lock().await;
                if state.session == session
                    && state.connection.is_none()
                    && let Err(error) = stop_session(&mut state).await
                {
                    tracing::warn!(%error, "Failed to stop Qwen ASR session during startup rollback");
                }
            });
        }
    }

    std::mem::DropGuard::new((Arc::clone(state), session), rollback)
}

async fn stop_child(state: &mut RuntimeState) -> Result<(), String> {
    state.connection = None;
    stop_managed(&mut state.child, "Qwen ASR").await
}
async fn stop_session(state: &mut RuntimeState) -> Result<(), String> {
    state.session = state.session.wrapping_add(1);
    state.selection = None;
    unload_runtime(state).await
}

// Idle unload releases the model while existing recognition workers can still
// reconnect the same selection. Explicit stop also invalidates those workers.
async fn unload_runtime(state: &mut RuntimeState) -> Result<(), String> {
    state.status = "not_loaded";
    state.error = None;
    state.device = None;
    state.device_name = None;
    state.fallback = None;
    stop_child(state).await
}
pub(super) fn launch_args(
    model: &Path,
    mmproj: &Path,
    port: u16,
    alias: &str,
    vulkan_device: Option<&str>,
    threads: usize,
) -> Vec<OsString> {
    let mut args = vec![
        "--model".into(),
        model.as_os_str().into(),
        "--mmproj".into(),
        mmproj.as_os_str().into(),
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
        "4096".into(),
        "--parallel".into(),
        "2".into(),
        "--threads".into(),
        threads.to_string().into(),
        "--threads-batch".into(),
        threads.to_string().into(),
    ];
    append_gpu_args(&mut args, vulkan_device, -1, true);
    args
}
