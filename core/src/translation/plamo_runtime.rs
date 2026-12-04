use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;
use tokio::sync::Mutex;

use crate::work_priority::{Gate, Permit};

use super::plamo::{self, CompletionRequest, MODEL_ID};
use super::{LlmProgress, TranslationError};
use crate::llm::llama_server::{
    probe_ready, runtime_command, stop_child as stop_managed, with_diagnostics,
};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_WAITING_REQUESTS: usize = 8;
const IDLE_UNLOAD_TTL: Duration = Duration::from_secs(300);

#[derive(Clone)]
struct Connection {
    origin: String,
    token: String,
    generation: u64,
}

struct RuntimeState {
    child: Option<Child>,
    model: Option<PathBuf>,
    connection: Option<Connection>,
    generation: u64,
    status: &'static str,
    error: Option<String>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            child: None,
            model: None,
            connection: None,
            generation: 0,
            status: "not_loaded",
            error: None,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct PlamoRuntimeStatus {
    pub(crate) status: &'static str,
    pub(crate) device: &'static str,
    pub(crate) model: &'static str,
    pub(crate) runtime_available: bool,
    pub(crate) error: Option<String>,
}

pub(crate) struct PlamoRuntime {
    runtime_directory: PathBuf,
    state: Arc<Mutex<RuntimeState>>,
    startup: Mutex<()>,
    slots: Gate,
    idle_unload: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    http: reqwest::Client,
}

impl Drop for PlamoRuntime {
    fn drop(&mut self) {
        self.cancel_idle_unload();
    }
}

impl PlamoRuntime {
    pub(crate) fn new(runtime_directory: PathBuf) -> Self {
        Self {
            runtime_directory,
            state: Arc::new(Mutex::new(RuntimeState::default())),
            startup: Mutex::new(()),
            slots: Gate::new(2, MAX_WAITING_REQUESTS),
            idle_unload: StdMutex::new(None),
            http: crate::http_client_builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(REQUEST_TIMEOUT)
                .build()
                .expect("static local PLaMo HTTP options are valid"),
        }
    }

    fn cancel_idle_unload(&self) {
        if let Ok(mut slot) = self.idle_unload.lock()
            && let Some(task) = slot.take()
        {
            task.abort();
        }
    }

    fn schedule_idle_unload(&self, expected_generation: u64) {
        self.cancel_idle_unload();
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let state = Arc::clone(&self.state);
        let task = handle.spawn(async move {
            tokio::time::sleep(IDLE_UNLOAD_TTL).await;
            let mut state = state.lock().await;
            if state.generation == expected_generation && state.child.is_some() {
                state.model = None;
                state.status = "not_loaded";
                state.error = None;
                state.generation = state.generation.wrapping_add(1);
                if let Err(error) = stop_child(&mut state).await {
                    tracing::warn!(%error, "Failed to idle-unload local PLaMo runtime");
                }
            }
        });
        if let Ok(mut slot) = self.idle_unload.lock() {
            *slot = Some(task);
        } else {
            task.abort();
        }
    }

    pub(crate) async fn ensure_started(&self, model: &Path) -> Result<(), TranslationError> {
        self.cancel_idle_unload();
        ensure_supported_platform()?;
        let model = checked_model(model)?;
        let _startup = self.startup.lock().await;
        let generation = {
            let mut state = self.state.lock().await;
            check_child(&mut state)?;
            if state.model.as_ref() == Some(&model) && state.connection.is_some() {
                return Ok(());
            }
            stop_child(&mut state).await.map_err(|detail| {
                local_error("translation.local_runtime_unavailable", detail, true)
            })?;
            state.model = Some(model.clone());
            state.status = "loading";
            state.error = None;
            state.generation = state.generation.wrapping_add(1);
            state.generation
        };
        let guard = std::mem::DropGuard::new(
            (Arc::clone(&self.state), generation),
            |(state, generation)| {
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        let mut state = state.lock().await;
                        if state.generation == generation && state.connection.is_none() {
                            state.model = None;
                            state.status = "not_loaded";
                            state.error = None;
                            state.generation = state.generation.wrapping_add(1);
                            let _ = stop_child(&mut state).await;
                        }
                    });
                }
            },
        );
        let executable = match crate::asr::llama_server_executable_path(&self.runtime_directory) {
            Ok(path) => path,
            Err(detail) => {
                let error = local_error("translation.local_runtime_unavailable", detail, false);
                self.fail_startup(generation, &error.detail).await?;
                std::mem::DropGuard::dismiss(guard);
                return Err(error);
            }
        };
        let result = self.launch(&executable, &model, generation).await;
        if let Err(error) = &result {
            self.fail_startup(generation, &error.detail).await?;
        }
        std::mem::DropGuard::dismiss(guard);
        result
    }

    pub(crate) async fn translate(
        &self,
        request: CompletionRequest<'_>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, TranslationError> {
        self.cancel_idle_unload();
        let connection = {
            let mut state = self.state.lock().await;
            check_child(&mut state)?;
            state.connection.clone().ok_or_else(|| {
                local_error(
                    "translation.local_runtime_unavailable",
                    "The local PLaMo runtime is not loaded",
                    true,
                )
            })?
        };
        // Wait at most two request windows for an active inference slot instead
        // of multiplying by the full queue depth.
        let _permit = self.acquire_slot(REQUEST_TIMEOUT * 2).await?;
        let result = tokio::time::timeout(REQUEST_TIMEOUT, {
            plamo::translate(
                &self.http,
                &connection.origin,
                &connection.token,
                request,
                on_progress,
            )
        })
        .await;
        let outcome = match result {
            Ok(result) => {
                let mut state = self.state.lock().await;
                check_child(&mut state)?;
                if state.generation != connection.generation {
                    return Err(local_error(
                        "translation.local_runtime_unavailable",
                        "The local PLaMo runtime changed while translating",
                        true,
                    ));
                }
                result
            }
            Err(_) => Err(local_error(
                "translation.timeout",
                "Local PLaMo translation timed out",
                true,
            )),
        };
        self.schedule_idle_unload(connection.generation);
        outcome
    }

    async fn acquire_slot(&self, timeout: Duration) -> Result<Permit, TranslationError> {
        match tokio::time::timeout(timeout, self.slots.acquire()).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(detail)) => Err(local_error("translation.local_queue_full", detail, true)),
            Err(_) => Err(local_error(
                "translation.timeout",
                "Local PLaMo translation timed out while waiting",
                true,
            )),
        }
    }

    pub(crate) async fn snapshot(&self) -> PlamoRuntimeStatus {
        let mut state = self.state.lock().await;
        if !crate::platform_capabilities::local_translation_supported() {
            state.status = "error";
            state.error = Some("Local PLaMo CPU translation requires Windows x64 or Linux GNU x86_64; ARM64 is not yet verified".to_owned());
        }
        if let Err(error) = check_child(&mut state) {
            state.status = "error";
            state.error = Some(error.detail);
        }
        PlamoRuntimeStatus {
            status: state.status,
            device: "cpu",
            model: MODEL_ID,
            runtime_available: crate::platform_capabilities::local_translation_supported()
                && crate::asr::llama_server_executable_path(&self.runtime_directory)
                    .is_ok_and(|path| path.is_file()),
            error: state.error.clone(),
        }
    }

    pub(crate) async fn stop(&self) -> Result<(), String> {
        self.cancel_idle_unload();
        let mut state = self.state.lock().await;
        state.model = None;
        state.status = "not_loaded";
        state.error = None;
        state.generation = state.generation.wrapping_add(1);
        stop_child(&mut state).await
    }

    async fn launch(
        &self,
        executable: &Path,
        model: &Path,
        generation: u64,
    ) -> Result<(), TranslationError> {
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        'attempts: for attempt in 0..3usize {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|error| {
                local_error(
                    "translation.local_runtime_unavailable",
                    format!("Could not reserve a local PLaMo port: {error}"),
                    true,
                )
            })?;
            let port = listener
                .local_addr()
                .map_err(|error| {
                    local_error(
                        "translation.local_runtime_unavailable",
                        error.to_string(),
                        true,
                    )
                })?
                .port();
            let token = uuid::Uuid::new_v4().simple().to_string();
            let threads = std::thread::available_parallelism()
                .map(|count| (count.get() / 2).clamp(1, 4))
                .unwrap_or(1);
            let mut command = runtime_command(executable);
            command
                .args(launch_args(model, port, threads))
                .env("LLAMA_API_KEY", &token)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let diagnostics = Arc::new(StdMutex::new(VecDeque::<String>::new()));
            {
                let mut state = self.state.lock().await;
                if state.generation != generation {
                    return Err(local_error(
                        "translation.local_runtime_unavailable",
                        "Local PLaMo startup was cancelled",
                        false,
                    ));
                }
                state.status = "loading";
                state.error = None;
            }
            drop(listener);
            let mut child = command.spawn().map_err(|error| {
                local_error(
                    "translation.local_runtime_unavailable",
                    format!("Could not start the local PLaMo runtime: {error}"),
                    true,
                )
            })?;
            let mut stderr_task = {
                let mut state = self.state.lock().await;
                if state.generation != generation {
                    drop(state);
                    let _ = child.kill().await;
                    return Err(local_error(
                        "translation.local_runtime_unavailable",
                        "Local PLaMo startup was cancelled",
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
                        let mut tail = tail.lock().expect("PLaMo runtime diagnostics lock");
                        if tail.len() == 12 {
                            tail.pop_front();
                        }
                        tail.push_back(line);
                    }
                });
                state.child = Some(child);
                Some(handle)
            };
            let origin = format!("http://127.0.0.1:{port}");
            loop {
                let exited_error = {
                    let mut state = self.state.lock().await;
                    check_child(&mut state)?;
                    if state.generation != generation {
                        return Err(local_error(
                            "translation.local_runtime_unavailable",
                            "Local PLaMo startup was cancelled",
                            false,
                        ));
                    }
                    if state.child.is_none() {
                        let fallback = "Local PLaMo runtime exited during startup".into();
                        Some(state.error.clone().unwrap_or(fallback))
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
                            "Local PLaMo ephemeral port conflicted on startup; retrying"
                        );
                        continue 'attempts;
                    }
                    let error = with_diagnostics(error, &diagnostics);
                    return Err(local_error(
                        "translation.local_runtime_unavailable",
                        error,
                        true,
                    ));
                }
                match probe_ready(&self.http, &origin, &token, MODEL_ID, "local PLaMo").await {
                    Ok(true) => {
                        let mut state = self.state.lock().await;
                        if state.generation != generation {
                            return Err(local_error(
                                "translation.local_runtime_unavailable",
                                "Local PLaMo startup was cancelled",
                                false,
                            ));
                        }
                        state.connection = Some(Connection {
                            origin,
                            token,
                            generation,
                        });
                        state.status = "ready";
                        state.error = None;
                        return Ok(());
                    }
                    Ok(false) => {}
                    Err(error) => {
                        if attempt < 2 && Instant::now() < deadline {
                            {
                                let mut state = self.state.lock().await;
                                if state.generation != generation {
                                    return Err(local_error(
                                        "translation.local_runtime_unavailable",
                                        "Local PLaMo startup was cancelled",
                                        false,
                                    ));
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
                                "Local PLaMo startup probe failed; retrying on a fresh port"
                            );
                            continue 'attempts;
                        }
                        let error = with_diagnostics(error, &diagnostics);
                        return Err(local_error(
                            "translation.local_runtime_unavailable",
                            error,
                            true,
                        ));
                    }
                }
                if Instant::now() >= deadline {
                    let error = with_diagnostics(
                        "Local PLaMo runtime did not become ready in time".into(),
                        &diagnostics,
                    );
                    return Err(local_error("translation.timeout", error, true));
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        Err(local_error(
            "translation.local_runtime_unavailable",
            "Local PLaMo runtime failed to bind a local port",
            true,
        ))
    }

    async fn fail_startup(&self, generation: u64, error: &str) -> Result<(), TranslationError> {
        let mut state = self.state.lock().await;
        if state.generation == generation {
            state.status = "error";
            state.error = Some(error.to_owned());
            stop_child(&mut state).await.map_err(|detail| {
                local_error("translation.local_runtime_unavailable", detail, true)
            })?;
        }
        Ok(())
    }
}

fn is_address_in_use_diagnostic(diagnostics: &Arc<StdMutex<VecDeque<String>>>) -> bool {
    let tail = diagnostics.lock().expect("PLaMo runtime diagnostics lock");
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

fn local_error(code: &'static str, detail: impl Into<String>, retryable: bool) -> TranslationError {
    TranslationError {
        code,
        detail: detail.into(),
        retryable,
        retry_after: None,
    }
}

fn ensure_supported_platform() -> Result<(), TranslationError> {
    if crate::platform_capabilities::local_translation_supported() {
        Ok(())
    } else {
        Err(local_error(
            crate::platform_capabilities::LOCAL_TRANSLATION_UNAVAILABLE,
            "Local PLaMo CPU translation is unavailable on this platform; ARM64 inference is not yet verified",
            false,
        ))
    }
}

fn checked_model(path: &Path) -> Result<PathBuf, TranslationError> {
    let absolute = std::fs::canonicalize(path).map_err(|error| {
        local_error(
            "translation.local_model_missing",
            format!("The local PLaMo model is unavailable: {error}"),
            false,
        )
    })?;
    if !absolute.is_file() {
        return Err(local_error(
            "translation.local_model_missing",
            "The local PLaMo model path is not a file",
            false,
        ));
    }
    Ok(absolute)
}

fn check_child(state: &mut RuntimeState) -> Result<(), TranslationError> {
    if let Some(child) = &mut state.child
        && let Some(exit) = child.try_wait().map_err(|error| {
            local_error(
                "translation.local_runtime_unavailable",
                error.to_string(),
                true,
            )
        })?
    {
        state.child = None;
        state.connection = None;
        state.status = "error";
        state.error = Some(format!("Local PLaMo runtime exited: {exit}"));
    }
    Ok(())
}

async fn stop_child(state: &mut RuntimeState) -> Result<(), String> {
    state.connection = None;
    stop_managed(&mut state.child, "the local PLaMo").await
}

fn launch_args(model: &Path, port: u16, threads: usize) -> Vec<OsString> {
    vec![
        "--model".into(),
        model.as_os_str().into(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--alias".into(),
        MODEL_ID.into(),
        "--no-webui".into(),
        "--cors-origins".into(),
        "localhost".into(),
        "--ctx-size".into(),
        "8192".into(),
        "--parallel".into(),
        "2".into(),
        "--threads".into(),
        threads.to_string().into(),
        "--threads-batch".into(),
        threads.to_string().into(),
        "--device".into(),
        "none".into(),
        "--gpu-layers".into(),
        "0".into(),
        "--no-op-offload".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translation::TranslationContextEntry;
    use tokio::process::Command;

    #[test]
    fn launch_arguments_isolate_plamo_from_the_asr_runtime() {
        let arguments = launch_args(Path::new("plamo.gguf"), 43210, 3)
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();

        for pair in [
            ["--model", "plamo.gguf"],
            ["--host", "127.0.0.1"],
            ["--port", "43210"],
            ["--alias", MODEL_ID],
            ["--ctx-size", "8192"],
            ["--parallel", "2"],
            ["--device", "none"],
            ["--gpu-layers", "0"],
        ] {
            assert!(
                arguments.windows(2).any(|candidate| candidate == pair),
                "missing arguments {pair:?}"
            );
        }
        assert!(
            !arguments
                .iter()
                .any(|argument| argument == "--api-key" || argument == "secret")
        );
        assert!(arguments.contains(&"--no-webui".into()));
        assert!(arguments.contains(&"--no-op-offload".into()));
        assert!(!arguments.iter().any(|argument| argument.contains("mmproj")));
    }

    #[cfg(all(
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    #[tokio::test]
    async fn an_unchanged_ready_runtime_is_not_restarted() {
        let model = std::fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .unwrap();
        let runtime = PlamoRuntime::new(PathBuf::new());
        {
            let mut state = runtime.state.lock().await;
            state.model = Some(model.clone());
            state.connection = Some(Connection {
                origin: "http://127.0.0.1:1".into(),
                token: "token".into(),
                generation: 7,
            });
            state.generation = 7;
            state.status = "ready";
        }

        runtime.ensure_started(&model).await.unwrap();

        let state = runtime.state.lock().await;
        assert_eq!(state.generation, 7);
        assert!(state.child.is_none());
    }

    #[tokio::test]
    async fn request_queue_rejects_excess_waiters_and_times_out() {
        use std::future::{Future, poll_fn};
        use std::task::Poll;

        let runtime = PlamoRuntime::new(PathBuf::new());
        let first = runtime.acquire_slot(Duration::from_secs(1)).await.unwrap();
        let second = runtime.acquire_slot(Duration::from_secs(1)).await.unwrap();
        let mut waiters = Vec::new();
        for _ in 0..MAX_WAITING_REQUESTS {
            let mut waiter = Box::pin(runtime.acquire_slot(Duration::from_secs(2)));
            poll_fn(|cx| {
                assert!(waiter.as_mut().poll(cx).is_pending());
                Poll::Ready(())
            })
            .await;
            waiters.push(waiter);
        }
        let error = runtime
            .acquire_slot(Duration::from_millis(10))
            .await
            .err()
            .unwrap();
        assert_eq!(error.code, "translation.local_queue_full");
        drop(waiters);
        let error = runtime
            .acquire_slot(Duration::from_millis(10))
            .await
            .err()
            .unwrap();
        assert_eq!(error.code, "translation.timeout");
        drop(first);
        let replacement = runtime.acquire_slot(Duration::from_secs(1)).await.unwrap();
        drop((replacement, second));
    }

    #[tokio::test]
    async fn exited_children_invalidate_the_connection() {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd.exe");
            command.args(["/C", "exit 7"]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 7"]);
            command
        };
        let child = command.spawn().unwrap();
        let mut state = RuntimeState {
            child: Some(child),
            connection: Some(Connection {
                origin: String::new(),
                token: String::new(),
                generation: 3,
            }),
            status: "ready",
            generation: 3,
            ..RuntimeState::default()
        };

        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                check_child(&mut state).unwrap();
                if state.child.is_none() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();

        assert_eq!(state.status, "error");
        assert!(state.connection.is_none());
        assert!(
            state
                .error
                .as_deref()
                .is_some_and(|error| error.contains('7'))
        );
    }

    #[tokio::test]
    async fn unload_clears_runtime_state_without_the_startup_lock() {
        let runtime = PlamoRuntime::new(PathBuf::new());
        {
            let mut state = runtime.state.lock().await;
            state.model = Some(PathBuf::from("model.gguf"));
            state.status = "ready";
            state.generation = 4;
        }

        runtime.stop().await.unwrap();

        let state = runtime.state.lock().await;
        assert!(state.model.is_none());
        assert_eq!(state.status, "not_loaded");
        assert_eq!(state.generation, 5);
    }

    #[tokio::test]
    async fn stop_can_cancel_a_startup_that_still_holds_the_startup_lock() {
        let runtime = PlamoRuntime::new(PathBuf::new());
        let startup = runtime.startup.lock().await;

        tokio::time::timeout(Duration::from_millis(100), runtime.stop())
            .await
            .unwrap()
            .unwrap();

        drop(startup);
        let state = runtime.state.lock().await;
        assert_eq!(state.status, "not_loaded");
        assert_eq!(state.generation, 1);
    }

    #[tokio::test]
    async fn readiness_requires_the_local_token_and_model_alias() {
        use axum::http::{HeaderMap, StatusCode, header::AUTHORIZATION};
        use axum::{Json, Router, routing::get};
        use serde_json::json;

        let app = Router::new()
            .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
            .route(
                "/v1/models",
                get(|headers: HeaderMap| async move {
                    if headers
                        .get(AUTHORIZATION)
                        .is_none_or(|value| value != "Bearer secret")
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({ "data": [] })));
                    }
                    (
                        StatusCode::OK,
                        Json(json!({ "data": [{ "id": MODEL_ID }] })),
                    )
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = crate::http_client_builder().no_proxy().build().unwrap();

        assert!(
            probe_ready(&client, &origin, "secret", MODEL_ID, "local PLaMo")
                .await
                .unwrap()
        );
        assert!(
            probe_ready(&client, &origin, "wrong", MODEL_ID, "local PLaMo")
                .await
                .is_err()
        );
        server.abort();
    }

    #[tokio::test]
    #[ignore = "requires the pinned PLaMo GGUF and staged llama.cpp runtime"]
    async fn real_plamo_translates_and_restarts_on_cpu() {
        let smoke_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("plamo-smoke");
        let model = smoke_root
            .join("models")
            .join("asr")
            .join("translation")
            .join(MODEL_ID)
            .join(plamo::MODEL_REVISION)
            .join(plamo::MODEL_FILENAME);
        assert!(model.is_file(), "missing {}", model.display());
        let runtime = Arc::new(PlamoRuntime::new(smoke_root.join("runtimes").join("qwen")));
        runtime.ensure_started(&model).await.unwrap();

        for (text, source, target) in [
            ("Good morning.", "en", "ja"),
            ("今日は会議があります。", "ja", "en"),
            ("这个软件可以在本地翻译。", "zh-Hans", "zh-Hant"),
        ] {
            let translated = runtime
                .translate(
                    CompletionRequest {
                        text,
                        source: Some(source),
                        target,
                        context: &[],
                        glossary: &[],
                        max_chars: 4_000,
                        room_context: None,
                    },
                    None,
                )
                .await
                .unwrap();
            eprintln!("{source}->{target}: {translated}");
            assert!(!translated.trim().is_empty());
            assert!(!translated.contains("<|plamo:"));
        }

        runtime.stop().await.unwrap();
        runtime.ensure_started(&model).await.unwrap();
        let translated = runtime
            .translate(
                CompletionRequest {
                    text: "See you tomorrow.",
                    source: Some("en"),
                    target: "ja",
                    context: &[],
                    glossary: &[],
                    max_chars: 4_000,
                    room_context: None,
                },
                None,
            )
            .await
            .unwrap();
        assert!(!translated.trim().is_empty());

        let context = [TranslationContextEntry {
            source: "chatbox".into(),
            text: "The user is talking about a software project.".into(),
            created_at: String::new(),
            speaker: None,
        }];
        let glossary = [crate::config::GlossaryEntry {
            source: "project".into(),
            target: Some("プロジェクト".into()),
            category: crate::config::GlossaryCategory::Custom,
            case_sensitive: false,
        }];
        let translated = runtime
            .translate(
                CompletionRequest {
                    text: "Please open the project.",
                    source: Some("en"),
                    target: "ja",
                    context: &context,
                    glossary: &glossary,
                    max_chars: 4_000,
                    room_context: None,
                },
                None,
            )
            .await
            .unwrap();
        eprintln!("context/glossary en->ja: {translated}");
        assert!(!translated.trim().is_empty());

        let interrupted = tokio::spawn({
            let runtime = Arc::clone(&runtime);
            async move {
                runtime
                    .translate(
                        CompletionRequest {
                            text: &"We need to finish this project before tomorrow. ".repeat(40),
                            source: Some("en"),
                            target: "ja",
                            context: &[],
                            glossary: &[],
                            max_chars: 4_000,
                            room_context: None,
                        },
                        None,
                    )
                    .await
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        interrupted.abort();
        let _ = interrupted.await;
        runtime.stop().await.unwrap();
    }
}
