use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;

use crate::config;
use crate::credentials;

pub fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let mut url_override = std::env::var("VRCS_MCP_URL")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--url" {
            let val = args
                .next()
                .ok_or_else(|| "--url requires an endpoint URL".to_string())?;
            url_override = Some(val);
        }
    }

    let endpoint = match url_override {
        Some(url) => url,
        None => resolve_endpoint_from_config()?,
    };
    let token = credentials::read_mcp_token().unwrap_or(None);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| format!("Failed to initialize MCP stdio runtime: {error}"))?;
    let (in_tx, in_rx) = tokio::io::duplex(64 * 1024);
    let (out_tx, out_rx) = tokio::io::duplex(64 * 1024);

    let stdin_handle = runtime.handle().clone();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        let mut writer = in_tx;
        let mut line = String::new();
        while let Ok(n) = lock.read_line(&mut line) {
            if n == 0 {
                break;
            }
            if stdin_handle
                .block_on(writer.write_all(line.as_bytes()))
                .is_err()
            {
                break;
            }
            line.clear();
        }
        let _ = stdin_handle.block_on(writer.shutdown());
    });

    let stdout_handle = runtime.handle().clone();
    let stdout_thread = std::thread::spawn(move || {
        let stdout = std::io::stdout();
        let mut lock = stdout.lock();
        let mut reader = out_rx;
        let mut buf = [0u8; 8192];
        loop {
            match stdout_handle.block_on(reader.read(&mut buf)) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if lock.write_all(&buf[..n]).is_err() || lock.flush().is_err() {
                        break;
                    }
                }
            }
        }
    });

    let result = runtime.block_on(bridge_streams(endpoint, token, in_rx, out_tx));
    let _ = stdout_thread.join();
    result
}

fn resolve_endpoint_from_config() -> Result<String, String> {
    let config_path = std::env::var("VRCS_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("config.json"));
    let mcp = if config_path.is_file() {
        config::load_config(&config_path)
            .map(|cfg| cfg.mcp)
            .unwrap_or_default()
    } else {
        config::McpConfig::default()
    };
    let host = if mcp.host == "0.0.0.0" {
        "127.0.0.1".to_owned()
    } else if mcp.host == "::" {
        "[::1]".to_owned()
    } else if mcp.host.contains(':') && !mcp.host.starts_with('[') {
        format!("[{}]", mcp.host)
    } else {
        mcp.host
    };
    Ok(format!("http://{host}:{}/mcp", mcp.port))
}

async fn write_line<W: AsyncWrite + Unpin>(writer: &Arc<Mutex<W>>, line: &str) -> bool {
    let mut out = writer.lock().await;
    if out.write_all(line.as_bytes()).await.is_err() {
        return false;
    }
    if out.write_all(b"\n").await.is_err() {
        return false;
    }
    out.flush().await.is_ok()
}

pub(crate) async fn bridge_streams<R, W>(
    endpoint: String,
    token: Option<String>,
    reader: R,
    writer: W,
) -> Result<(), String>
where
    R: tokio::io::AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let client = crate::http_client();
    let stdout = Arc::new(Mutex::new(writer));
    let mut lines = BufReader::new(reader).lines();
    let mut session_id: Option<String> = None;
    let mut sse_task: Option<tokio::task::JoinHandle<()>> = None;

    while let Ok(Some(line)) = lines.next_line().await {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(error) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Invalid JSON: {error}") }
                });
                let _ = write_line(&stdout, &err.to_string()).await;
                continue;
            }
        };
        let req_id = parsed.get("id").cloned();

        let mut req = client
            .post(&endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(tok) = token.as_deref() {
            req = req.bearer_auth(tok);
        }
        if let Some(sid) = session_id.as_deref() {
            req = req.header("mcp-session-id", sid);
        }

        let resp = match req.body(trimmed.to_owned()).send().await {
            Ok(r) => r,
            Err(error) => {
                if let Some(id) = req_id {
                    let err = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32000,
                            "message": format!("VRCS is not running or MCP server is unreachable ({endpoint}): {error}")
                        }
                    });
                    if !write_line(&stdout, &err.to_string()).await {
                        break;
                    }
                }
                continue;
            }
        };

        let status = resp.status();
        if session_id.is_none()
            && let Some(new_sid) = resp
                .headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        {
            session_id = Some(new_sid.clone());
            sse_task = Some(spawn_sse_forwarder(
                client.clone(),
                endpoint.clone(),
                token.clone(),
                new_sid,
                Arc::clone(&stdout),
            ));
        }

        if status == reqwest::StatusCode::ACCEPTED || status == reqwest::StatusCode::NO_CONTENT {
            continue;
        }
        if !status.is_success() {
            let body_text = resp.text().await.unwrap_or_default();
            if let Some(id) = req_id {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32000,
                        "message": format!("MCP HTTP {status}: {body_text}")
                    }
                });
                if !write_line(&stdout, &err.to_string()).await {
                    break;
                }
            }
            continue;
        }

        let text = resp.text().await.unwrap_or_default();
        let text_trimmed = text.trim();
        if !text_trimmed.is_empty() && !write_line(&stdout, text_trimmed).await {
            break;
        }
    }

    if let Some(task) = sse_task {
        task.abort();
        let _ = task.await;
    }
    if let Some(sid) = session_id {
        let mut del = client.delete(&endpoint).header("mcp-session-id", sid);
        if let Some(tok) = token.as_deref() {
            del = del.bearer_auth(tok);
        }
        let _ = del.send().await;
    }
    Ok(())
}

fn spawn_sse_forwarder<W: AsyncWrite + Unpin + Send + 'static>(
    client: reqwest::Client,
    endpoint: String,
    token: Option<String>,
    session_id: String,
    stdout: Arc<Mutex<W>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut req = client
            .get(&endpoint)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .header("mcp-session-id", &session_id);
        if let Some(tok) = token.as_deref() {
            req = req.bearer_auth(tok);
        }
        let Ok(resp) = req.send().await else {
            return;
        };
        if !resp.status().is_success() {
            return;
        }
        let mut stream = resp.bytes_stream();
        let mut buffer = String::new();
        while let Some(Ok(chunk)) = stream.next().await {
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(pos) = buffer.find('\n') {
                let line = buffer[..pos].trim_end_matches('\r').to_owned();
                buffer.drain(..=pos);
                if let Some(data) = line.strip_prefix("data:") {
                    let payload = data.trim();
                    if !payload.is_empty() && !write_line(&stdout, payload).await {
                        return;
                    }
                }
            }
        }
    })
}
