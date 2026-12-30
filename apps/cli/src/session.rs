//! Session arbitration (Attach vs Standalone vs Remote) and Core HTTP/WS/SSE client.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

pub const RUNTIME_SESSION_FILENAME: &str = "runtime-session.json";
const CONFIG_REVISION_HEADER: &str = "x-vrcs-config-revision";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeSessionInfo {
    pub pid: u32,
    pub started_at: u64,
    pub version: String,
    pub host_kind: String,
    pub http_url: String,
    pub ws_url: String,
    pub session_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionMode {
    Standalone,
    Attached { host_kind: String, pid: u32 },
    Remote,
}

impl ConnectionMode {
    pub fn label(&self) -> String {
        match self {
            Self::Standalone => "STANDALONE".into(),
            Self::Attached { host_kind, .. } => format!("ATTACHED:{host_kind}"),
            Self::Remote => "REMOTE".into(),
        }
    }
}

pub struct ManagedCore {
    pub http_url: String,
    pub ws_url: String,
    pub token: String,
    shutdown: Option<Box<dyn FnOnce() + Send>>,
}

impl ManagedCore {
    pub fn new(
        http_url: String,
        ws_url: String,
        token: String,
        shutdown: Option<Box<dyn FnOnce() + Send>>,
    ) -> Self {
        Self {
            http_url,
            ws_url,
            token,
            shutdown,
        }
    }

    pub fn shutdown(mut self) {
        if let Some(stop) = self.shutdown.take() {
            stop();
        }
    }
}

impl Drop for ManagedCore {
    fn drop(&mut self) {
        if let Some(stop) = self.shutdown.take() {
            stop();
        }
    }
}

pub struct LocalLaunchRequest {
    pub config_path: PathBuf,
    pub log_to_stderr: bool,
}

pub struct DaemonLaunchRequest {
    pub config_path: PathBuf,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub token: Option<String>,
}

pub struct HostHooks {
    pub start_local: Box<dyn Fn(LocalLaunchRequest) -> Result<ManagedCore, String> + Send + Sync>,
    pub run_daemon: Box<dyn Fn(DaemonLaunchRequest) -> Result<(), String> + Send + Sync>,
}

pub struct CoreSession {
    pub client: CoreApiClient,
    pub mode: ConnectionMode,
    pub config_path: PathBuf,
    managed: Option<ManagedCore>,
}

impl CoreSession {
    pub fn shutdown(mut self) {
        if let Some(managed) = self.managed.take() {
            managed.shutdown();
        }
    }
}

pub fn default_app_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(|base| PathBuf::from(base).join(".vrcs"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join(".vrcs")
            })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .map(|base| base.join(".vrcs"))
    }
}

pub fn resolve_config_path(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Ok(env_path) = std::env::var("VRCS_CONFIG")
        && !env_path.trim().is_empty()
    {
        return PathBuf::from(env_path);
    }
    default_app_data_dir()
        .map(|dir| dir.join("config.json"))
        .unwrap_or_else(|| PathBuf::from("config.json"))
}

pub fn session_file_path(config_path: &Path) -> PathBuf {
    config_path.with_file_name(RUNTIME_SESSION_FILENAME)
}

pub fn read_runtime_session(config_path: &Path) -> Option<RuntimeSessionInfo> {
    let raw = fs::read_to_string(session_file_path(config_path)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn ensure_rustls_provider() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn build_http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    ensure_rustls_provider();
    reqwest::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .map_err(|error| format!("Failed to construct HTTP client: {error}"))
}

pub fn http_to_ws_url(http_url: &str) -> String {
    let trimmed = http_url.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}/ws")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}/ws")
    } else {
        format!("ws://{trimmed}/ws")
    }
}

pub async fn probe_session(info: &RuntimeSessionInfo) -> bool {
    let Ok(client) = build_http_client(Duration::from_millis(350)) else {
        return false;
    };
    let url = format!("{}/health", info.http_url.trim_end_matches('/'));
    match client
        .get(&url)
        .header(AUTHORIZATION, format!("Bearer {}", info.session_token))
        .send()
        .await
    {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

/// Wait until a freshly launched local headless Core writes a live `runtime-session.json`.
pub async fn wait_for_runtime_session(
    config_path: &Path,
    expected_pid: Option<u32>,
    timeout: Duration,
) -> Result<RuntimeSessionInfo, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(info) = read_runtime_session(config_path)
            && expected_pid.is_none_or(|pid| info.pid == pid)
            && probe_session(&info).await
        {
            return Ok(info);
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    Err(format!(
        "Timed out waiting for VRCS Core to become ready at {}",
        session_file_path(config_path).display()
    ))
}

#[derive(Clone)]
pub struct CoreApiClient {
    http: reqwest::Client,
    stream_http: reqwest::Client,
    http_url: String,
    ws_url: String,
    token: String,
    config_revision: Arc<Mutex<Option<String>>>,
}

#[derive(Debug, Clone)]
pub struct SseMessage {
    pub event: String,
    pub data: String,
}

impl CoreApiClient {
    pub fn new(http_url: String, ws_url: String, token: String) -> Result<Self, String> {
        Ok(Self {
            http: build_http_client(Duration::from_secs(30))?,
            stream_http: build_http_client(Duration::from_secs(300))?,
            http_url: http_url.trim_end_matches('/').to_owned(),
            ws_url,
            token,
            config_revision: Arc::new(Mutex::new(None)),
        })
    }

    pub fn http_url(&self) -> &str {
        &self.http_url
    }

    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    pub fn set_config_revision(&self, revision: String) {
        *self
            .config_revision
            .lock()
            .unwrap_or_else(|err| err.into_inner()) = Some(revision);
    }

    fn auth_headers(&self) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        let value = HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|error| format!("Invalid bearer token header: {error}"))?;
        headers.insert(AUTHORIZATION, value);
        Ok(headers)
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{path}", self.http_url)
        } else {
            format!("{}/{path}", self.http_url)
        }
    }

    async fn parse_response(&self, resp: reqwest::Response) -> Result<Value, String> {
        if let Some(rev) = resp
            .headers()
            .get(CONFIG_REVISION_HEADER)
            .and_then(|v| v.to_str().ok())
        {
            self.set_config_revision(rev.to_owned());
        }
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|error| format!("Failed reading response body: {error}"))?;
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
        if !status.is_success() {
            let code = parsed
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("http.error");
            let detail = parsed
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or(text.as_str());
            return Err(format!("{code} ({}): {detail}", status.as_u16()));
        }
        Ok(parsed)
    }

    pub async fn get_json(&self, path: &str) -> Result<Value, String> {
        let resp = self
            .http
            .get(self.url(path))
            .headers(self.auth_headers()?)
            .send()
            .await
            .map_err(|error| format!("GET {path} failed: {error}"))?;
        self.parse_response(resp).await
    }

    pub async fn post_json(&self, path: &str, body: &Value) -> Result<Value, String> {
        let resp = self
            .http
            .post(self.url(path))
            .headers(self.auth_headers()?)
            .json(body)
            .send()
            .await
            .map_err(|error| format!("POST {path} failed: {error}"))?;
        self.parse_response(resp).await
    }

    pub async fn put_json(&self, path: &str, body: &Value) -> Result<Value, String> {
        let mut headers = self.auth_headers()?;
        if path == "/api/settings"
            && let Some(rev) = self
                .config_revision
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .clone()
            && let Ok(val) = HeaderValue::from_str(&rev)
        {
            headers.insert(HeaderName::from_static(CONFIG_REVISION_HEADER), val);
        }
        let resp = self
            .http
            .put(self.url(path))
            .headers(headers)
            .json(body)
            .send()
            .await
            .map_err(|error| format!("PUT {path} failed: {error}"))?;
        self.parse_response(resp).await
    }

    pub async fn patch_json(&self, path: &str, body: &Value) -> Result<Value, String> {
        let resp = self
            .http
            .patch(self.url(path))
            .headers(self.auth_headers()?)
            .json(body)
            .send()
            .await
            .map_err(|error| format!("PATCH {path} failed: {error}"))?;
        self.parse_response(resp).await
    }

    pub async fn delete_json(&self, path: &str) -> Result<Value, String> {
        let resp = self
            .http
            .delete(self.url(path))
            .headers(self.auth_headers()?)
            .send()
            .await
            .map_err(|error| format!("DELETE {path} failed: {error}"))?;
        self.parse_response(resp).await
    }

    pub async fn post_sse(
        &self,
        path: &str,
        body: &Value,
        tx: mpsc::Sender<Result<SseMessage, String>>,
    ) -> Result<(), String> {
        let mut headers = self.auth_headers()?;
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let resp = self
            .stream_http
            .post(self.url(path))
            .headers(headers)
            .json(body)
            .send()
            .await
            .map_err(|error| format!("POST {path} stream failed: {error}"))?;
        if !resp.status().is_success() {
            let err = self.parse_response(resp).await.unwrap_err();
            return Err(err);
        }
        let mut stream = resp.bytes_stream();
        let mut parser = SseParser::new();
        while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(error) => {
                    let _ = tx.send(Err(format!("SSE read error: {error}"))).await;
                    break;
                }
            };
            for msg in parser.push_chunk(&bytes) {
                if tx.send(Ok(msg)).await.is_err() {
                    return Ok(());
                }
            }
        }
        for msg in parser.finish() {
            if tx.send(Ok(msg)).await.is_err() {
                return Ok(());
            }
        }
        Ok(())
    }

    pub async fn connect_ws(
        &self,
    ) -> Result<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        String,
    > {
        ensure_rustls_provider();
        let mut request = self
            .ws_url
            .clone()
            .into_client_request()
            .map_err(|error| format!("Invalid WebSocket URL {}: {error}", self.ws_url))?;
        let auth = HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|error| format!("Invalid WS auth header: {error}"))?;
        request.headers_mut().insert(AUTHORIZATION, auth);
        let (ws, _) = tokio_tungstenite::connect_async(request)
            .await
            .map_err(|error| format!("WebSocket connect failed: {error}"))?;
        Ok(ws)
    }
}

pub async fn connect_or_launch(
    config_override: Option<&Path>,
    connect_url: Option<&str>,
    token_override: Option<&str>,
    standalone: bool,
    log_to_stderr: bool,
    allow_launch: bool,
    hooks: &HostHooks,
) -> Result<CoreSession, String> {
    let config_path = resolve_config_path(config_override);

    if let Some(url) = connect_url {
        let token = token_override
            .filter(|t| !t.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                "Connecting to --connect requires --token or VRCS_SESSION_TOKEN".to_owned()
            })?;
        let client = CoreApiClient::new(url.to_owned(), http_to_ws_url(url), token)?;
        client
            .get_json("/health")
            .await
            .map_err(|error| format!("Cannot reach VRCS Core at {url}: {error}"))?;
        return Ok(CoreSession {
            client,
            mode: ConnectionMode::Remote,
            config_path,
            managed: None,
        });
    }

    if let Some(existing) = read_runtime_session(&config_path)
        && probe_session(&existing).await
    {
        if standalone {
            return Err(format!(
                "Another VRCS instance ({}, pid {}) is already running for {}. Omit --standalone to attach to it.",
                existing.host_kind,
                existing.pid,
                config_path.display()
            ));
        }
        let client = CoreApiClient::new(
            existing.http_url.clone(),
            existing.ws_url.clone(),
            existing.session_token.clone(),
        )?;
        return Ok(CoreSession {
            client,
            mode: ConnectionMode::Attached {
                host_kind: existing.host_kind,
                pid: existing.pid,
            },
            config_path,
            managed: None,
        });
    }

    if !allow_launch {
        return Err(format!(
            "No running VRCS instance found for {}. Start VRCS or omit --no-launch.",
            config_path.display()
        ));
    }

    let managed = (hooks.start_local)(LocalLaunchRequest {
        config_path: config_path.clone(),
        log_to_stderr,
    })?;
    let client = CoreApiClient::new(
        managed.http_url.clone(),
        managed.ws_url.clone(),
        managed.token.clone(),
    )?;
    Ok(CoreSession {
        client,
        mode: ConnectionMode::Standalone,
        config_path,
        managed: Some(managed),
    })
}

/// Default host hooks for the thin `vrcs` binary: spawns sibling `vrcs-desktop[.exe] --headless-core`.
pub fn sibling_desktop_host_hooks() -> HostHooks {
    HostHooks {
        start_local: Box::new(|req| {
            spawn_sibling_headless_core(&req.config_path, req.log_to_stderr)
        }),
        run_daemon: Box::new(run_sibling_daemon),
    }
}

pub fn find_sibling_desktop_exe() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("Cannot resolve current executable path: {error}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "Cannot resolve executable directory".to_owned())?;
    let candidates: &[&str] = if cfg!(windows) {
        &["vrcs-desktop.exe", "VRCS.exe"]
    } else {
        &["vrcs-desktop", "VRCS"]
    };
    for name in candidates {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "Cannot locate sibling VRCS desktop binary in {} (expected {})",
        dir.display(),
        candidates.join(" or ")
    ))
}

fn spawn_sibling_headless_core(
    config_path: &Path,
    log_to_stderr: bool,
) -> Result<ManagedCore, String> {
    use std::process::{Command, Stdio};

    let desktop = find_sibling_desktop_exe()?;
    let mut cmd = Command::new(&desktop);
    cmd.arg("--headless-core")
        .arg("--config")
        .arg(config_path)
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg("0")
        .arg("--host-kind")
        .arg("cli")
        .arg("--stdin-eof-exit")
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    if log_to_stderr {
        cmd.stderr(Stdio::inherit());
    } else {
        cmd.stderr(Stdio::null());
    }
    let mut child = cmd.spawn().map_err(|error| {
        format!(
            "Failed to launch {} --headless-core: {error}",
            desktop.display()
        )
    })?;
    let pid = child.id();
    let keepalive_stdin = child.stdin.take();

    let rt = tokio::runtime::Handle::current();
    let info = tokio::task::block_in_place(|| {
        rt.block_on(wait_for_runtime_session(
            config_path,
            Some(pid),
            Duration::from_secs(15),
        ))
    });
    match info {
        Ok(session) => {
            let shutdown = Box::new(move || {
                // Closing stdin triggers immediate graceful CoreHandle::shutdown in --headless-core.
                drop(keepalive_stdin);
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
            Ok(ManagedCore::new(
                session.http_url,
                session.ws_url,
                session.session_token,
                Some(shutdown),
            ))
        }
        Err(error) => {
            drop(keepalive_stdin);
            let _ = child.kill();
            let _ = child.wait();
            Err(error)
        }
    }
}

fn run_sibling_daemon(req: DaemonLaunchRequest) -> Result<(), String> {
    use std::process::{Command, Stdio};

    let desktop = find_sibling_desktop_exe()?;
    let mut cmd = Command::new(&desktop);
    cmd.arg("--headless-core")
        .arg("--config")
        .arg(&req.config_path)
        .arg("--host-kind")
        .arg("headless")
        .arg("--log-to-stderr");
    if let Some(host) = &req.host {
        cmd.arg("--host").arg(host);
    }
    if let Some(port) = req.port {
        cmd.arg("--port").arg(port.to_string());
    }
    if let Some(token) = &req.token {
        cmd.arg("--token").arg(token);
    }
    let status = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|error| {
            format!(
                "Failed to run {} --headless-core: {error}",
                desktop.display()
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("VRCS daemon exited with status {status}"))
    }
}

struct SseParser {
    byte_buf: Vec<u8>,
    current_event: String,
    data_lines: Vec<String>,
}

impl SseParser {
    fn new() -> Self {
        Self {
            byte_buf: Vec::new(),
            current_event: String::from("message"),
            data_lines: Vec::new(),
        }
    }

    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<SseMessage> {
        self.byte_buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.byte_buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes = &self.byte_buf[..pos];
            if line_bytes.ends_with(b"\r") {
                line_bytes = &line_bytes[..line_bytes.len() - 1];
            }
            let line = String::from_utf8_lossy(line_bytes).into_owned();
            self.byte_buf.drain(..=pos);
            if let Some(msg) = self.process_line(&line) {
                out.push(msg);
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<SseMessage> {
        let mut out = Vec::new();
        if !self.byte_buf.is_empty() {
            let mut trailing = std::mem::take(&mut self.byte_buf);
            if trailing.ends_with(b"\r") {
                trailing.pop();
            }
            let line = String::from_utf8_lossy(&trailing).into_owned();
            if let Some(msg) = self.process_line(&line) {
                out.push(msg);
            }
        }
        if !self.data_lines.is_empty() {
            out.push(SseMessage {
                event: std::mem::take(&mut self.current_event),
                data: self.data_lines.join("\n"),
            });
            self.current_event = String::from("message");
            self.data_lines.clear();
        }
        out
    }

    fn process_line(&mut self, line: &str) -> Option<SseMessage> {
        if line.is_empty() {
            if !self.data_lines.is_empty() {
                let msg = SseMessage {
                    event: std::mem::take(&mut self.current_event),
                    data: self.data_lines.join("\n"),
                };
                self.current_event = String::from("message");
                self.data_lines.clear();
                return Some(msg);
            }
        } else if let Some(ev) = line.strip_prefix("event:") {
            self.current_event = ev.trim().to_owned();
        } else if let Some(data) = line.strip_prefix("data:") {
            self.data_lines.push(data.trim_start().to_owned());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_preserves_multibyte_utf8_split_across_chunks() {
        let payload = "event: partial\r\ndata: 今日は新しい世界です\r\n\r\n";
        let raw = payload.as_bytes();
        // Split at every single byte to guarantee multi-byte CJK sequences are split mid-character.
        let mut parser = SseParser::new();
        let mut messages = Vec::new();
        for byte in raw {
            messages.extend(parser.push_chunk(&[*byte]));
        }
        messages.extend(parser.finish());
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].event, "partial");
        assert_eq!(messages[0].data, "今日は新しい世界です");
    }

    #[test]
    fn sse_parser_flushes_trailing_unterminated_line_on_eof() {
        let mut parser = SseParser::new();
        let mut messages = parser.push_chunk(b"event: done\ndata: ");
        assert!(messages.is_empty());
        // Split a 3-byte UTF-8 character across chunks with no trailing newline at EOF.
        let cjk = "完了".as_bytes();
        messages.extend(parser.push_chunk(&cjk[..2]));
        messages.extend(parser.push_chunk(&cjk[2..]));
        assert!(messages.is_empty());
        messages.extend(parser.finish());
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].event, "done");
        assert_eq!(messages[0].data, "完了");
    }

    #[test]
    fn sse_parser_handles_multiline_data_and_default_event() {
        let mut parser = SseParser::new();
        let mut messages = parser.push_chunk(b"data: line1\ndata: line2\n\n");
        messages.extend(parser.finish());
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].event, "message");
        assert_eq!(messages[0].data, "line1\nline2");
    }
}
