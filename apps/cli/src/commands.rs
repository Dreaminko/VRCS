//! Non-interactive CLI subcommands (`status`, `capture`, `tail`, `chatbox`, `preset`, ...).

use std::io::{self, Write};
use std::path::Path;

use base64::Engine;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::cli::{CaptureAction, ChatboxAction, Commands, ModelsAction, PresetAction};
use crate::session::CoreSession;
use crate::tui::modals::url_encode;

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    );
}

pub async fn run_command(
    session: &CoreSession,
    command: Commands,
    json_output: bool,
) -> Result<(), String> {
    match command {
        Commands::Status => cmd_status(session, json_output).await,
        Commands::Capture { action } => cmd_capture(session, action, json_output).await,
        Commands::Tail { source, partials } => {
            cmd_tail(session, &source, partials, json_output).await
        }
        Commands::Chatbox { action } => cmd_chatbox(session, action, json_output).await,
        Commands::Preset { action } => cmd_preset(session, action, json_output).await,
        Commands::Translate { text, to } => cmd_translate(session, text, to, json_output).await,
        Commands::Dict { query } => cmd_dict(session, &query, json_output).await,
        Commands::Search { query, limit } => cmd_search(session, &query, limit, json_output).await,
        Commands::Ai { prompt, yes } => cmd_ai(session, prompt, yes, json_output).await,
        Commands::Models { action } => cmd_models(session, action, json_output).await,
        Commands::Ocr { image } => cmd_ocr(session, &image, json_output).await,
        Commands::Vision { image, prompt } => {
            cmd_vision(session, &image, prompt, json_output).await
        }
        Commands::Tui { .. } | Commands::Daemon { .. } | Commands::Completions { .. } => {
            unreachable!("handled before run_command")
        }
    }
}

async fn cmd_status(session: &CoreSession, json_output: bool) -> Result<(), String> {
    let health = session.client.get_json("/health").await?;
    if json_output {
        print_json(&json!({
            "mode": session.mode.label(),
            "http_url": session.client.http_url(),
            "config_path": session.config_path,
            "health": health,
        }));
        return Ok(());
    }
    let version = health.get("version").and_then(Value::as_str).unwrap_or("-");
    let capture = health
        .get("capture_running")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let vad = health
        .get("vad_backend")
        .and_then(Value::as_str)
        .unwrap_or("-");
    let asr = health
        .get("asr_status")
        .and_then(Value::as_str)
        .unwrap_or("-");
    let world = health
        .pointer("/room_context/world_name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("-");
    let preset = health
        .pointer("/language_session/preset_name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("-");
    println!(
        "VRCS v{version} [{}] ({})",
        session.mode.label(),
        session.client.http_url()
    );
    println!(
        "Capture: {} | VAD: {vad} | ASR: {asr} | Preset: {preset} | World: {world}",
        if capture { "running" } else { "stopped" }
    );
    Ok(())
}

async fn cmd_capture(
    session: &CoreSession,
    action: CaptureAction,
    json_output: bool,
) -> Result<(), String> {
    let resp = match action {
        CaptureAction::Start => {
            session
                .client
                .post_json("/api/capture/start", &json!({}))
                .await?
        }
        CaptureAction::Stop => {
            session
                .client
                .post_json("/api/capture/stop", &json!({}))
                .await?
        }
        CaptureAction::NetworkStart => {
            session
                .client
                .post_json("/api/capture/network/start", &json!({}))
                .await?
        }
        CaptureAction::NetworkStop => {
            session
                .client
                .post_json("/api/capture/network/stop", &json!({}))
                .await?
        }
        CaptureAction::Devices => session.client.get_json("/api/audio/devices").await?,
    };
    if json_output {
        print_json(&resp);
    } else if matches!(action, CaptureAction::Devices) {
        if let Some(arr) = resp.as_array() {
            for (heading, want_loopback) in [("Outputs", true), ("Inputs", false)] {
                println!("{heading}:");
                for dev in arr.iter().filter(|d| {
                    d.get("is_loopback")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        == want_loopback
                }) {
                    let name = dev.get("name").and_then(Value::as_str).unwrap_or("-");
                    let id = dev
                        .get("device_key")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| dev.get("id").and_then(Value::as_i64).map(|n| n.to_string()))
                        .unwrap_or_else(|| "-".into());
                    let def = if dev
                        .get("is_default")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        " (default)"
                    } else {
                        ""
                    };
                    println!("  {name}{def} [{id}]");
                }
            }
        }
    } else {
        println!("{}", resp);
    }
    Ok(())
}

async fn cmd_tail(
    session: &CoreSession,
    sources: &[String],
    include_partials: bool,
    json_output: bool,
) -> Result<(), String> {
    let mut ws = session.client.connect_ws().await?;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            frame = ws.next() => {
                let Some(frame) = frame else { break };
                let text = match frame {
                    Ok(WsMessage::Text(t)) => t,
                    Ok(WsMessage::Close(_)) | Err(_) => break,
                    _ => continue,
                };
                let Ok(val) = serde_json::from_str::<Value>(&text) else { continue };
                let kind = val.get("type").and_then(Value::as_str).unwrap_or("");
                let keep = match kind {
                    "subtitle" | "translation_completed" => true,
                    "partial" | "live_translation_updated" => include_partials,
                    _ => false,
                };
                if !keep {
                    continue;
                }
                let src = val
                    .pointer("/subtitle/source")
                    .or_else(|| val.get("source"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !sources.is_empty() && !src.is_empty() && !sources.iter().any(|s| s == src) {
                    continue;
                }
                if json_output {
                    println!("{val}");
                } else {
                    match kind {
                        "subtitle" => {
                            let body = val.pointer("/subtitle/text").and_then(Value::as_str).unwrap_or("");
                            println!("[{src}] {body}");
                            if let Some(trs) = val.pointer("/subtitle/translations").and_then(Value::as_array) {
                                for tr in trs {
                                    if let Some(t) = tr.get("text").and_then(Value::as_str) {
                                        let lang = tr.get("target_language").and_then(Value::as_str).unwrap_or("");
                                        println!("  -> [{lang}] {t}");
                                    }
                                }
                            }
                        }
                        "translation_completed" => {
                            let lang = val.pointer("/translation/target_language").and_then(Value::as_str).unwrap_or("");
                            let t = val.pointer("/translation/text").and_then(Value::as_str).unwrap_or("");
                            println!("  -> [{lang}] {t}");
                        }
                        "partial" => {
                            let body = val.get("text").and_then(Value::as_str).unwrap_or("");
                            println!("[{src} ~] {body}");
                        }
                        "live_translation_updated" => {
                            let lang = val.get("target_language").and_then(Value::as_str).unwrap_or("");
                            let t = val.get("translation").and_then(Value::as_str).unwrap_or("");
                            println!("  ~> [{lang}] {t}");
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(())
}

async fn cmd_chatbox(
    session: &CoreSession,
    action: ChatboxAction,
    json_output: bool,
) -> Result<(), String> {
    let settings = session.client.get_json("/api/settings").await?;
    let message_format = settings
        .pointer("/osc/message_format")
        .and_then(Value::as_str)
        .unwrap_or("original_newline_translation");
    let overflow_policy = settings
        .pointer("/osc/overflow_policy")
        .and_then(Value::as_str)
        .unwrap_or("split");
    let default_target = settings
        .pointer("/translation/microphone_targets/0/target_language")
        .and_then(Value::as_str);

    let (path, original, mode, target_lang) = match action {
        ChatboxAction::Send { text, mode, to } => (
            "/api/chatbox/messages",
            text,
            mode.unwrap_or_else(|| "bilingual".into()),
            to.or_else(|| default_target.map(str::to_owned)),
        ),
        ChatboxAction::Preview { text, mode } => (
            "/api/chatbox/preview",
            text,
            mode.unwrap_or_else(|| "bilingual".into()),
            default_target.map(str::to_owned),
        ),
    };
    let mut translation: Option<String> = None;
    let mut translation_origin: Option<Value> = None;
    let mut effective_mode = mode;
    if effective_mode != "original" {
        if let Ok(tr) = session
            .client
            .post_json(
                "/api/translations/preview",
                &json!({ "text": original, "target_language": target_lang }),
            )
            .await
            && let Some(text) = tr
                .get("translation")
                .or_else(|| tr.get("text"))
                .and_then(Value::as_str)
        {
            translation = Some(text.to_owned());
            if let Some(provider) = tr.get("provider").and_then(Value::as_str) {
                translation_origin = Some(json!({
                    "provider": provider,
                    "model": tr.get("model").cloned().unwrap_or(Value::Null),
                }));
            }
        } else {
            effective_mode = "original".into();
        }
    }
    let body = json!({
        "original": original,
        "translation": translation,
        "translation_origin": translation_origin,
        "target_language": target_lang,
        "send_mode": effective_mode,
        "output_target": "both",
        "message_format": message_format,
        "overflow_policy": overflow_policy,
    });
    let resp = session.client.post_json(path, &body).await?;
    if json_output {
        print_json(&resp);
    } else if let Some(text) = resp
        .get("rendered_text")
        .or_else(|| resp.get("text"))
        .and_then(Value::as_str)
    {
        println!("{text}");
    } else {
        println!("OK");
    }
    Ok(())
}

async fn cmd_preset(
    session: &CoreSession,
    action: PresetAction,
    json_output: bool,
) -> Result<(), String> {
    let settings = session.client.get_json("/api/settings").await?;
    let presets = settings
        .get("language_presets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    match action {
        PresetAction::List => {
            if json_output {
                print_json(&Value::Array(presets));
            } else if presets.is_empty() {
                println!("No language presets configured.");
            } else {
                for p in presets {
                    let id = p.get("id").and_then(Value::as_str).unwrap_or("-");
                    let name = p.get("name").and_then(Value::as_str).unwrap_or(id);
                    println!("{name} ({id})");
                }
            }
            Ok(())
        }
        PresetAction::Use { target } => {
            let found = presets.iter().find(|p| {
                p.get("id").and_then(Value::as_str) == Some(target.as_str())
                    || p.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&target))
            });
            let preset_id = found
                .and_then(|p| p.get("id"))
                .and_then(Value::as_str)
                .ok_or_else(|| format!("Language preset not found: {target}"))?;
            let resp = session
                .client
                .post_json(
                    "/api/capture/start",
                    &json!({ "language_preset_id": preset_id }),
                )
                .await?;
            if json_output {
                print_json(&resp);
            } else {
                println!("Activated preset: {target} ({preset_id})");
            }
            Ok(())
        }
    }
}

async fn cmd_translate(
    session: &CoreSession,
    text: String,
    to: Option<String>,
    json_output: bool,
) -> Result<(), String> {
    let resp = session
        .client
        .post_json(
            "/api/translations/preview",
            &json!({ "text": text, "target_language": to }),
        )
        .await?;
    if json_output {
        print_json(&resp);
    } else {
        let out = resp
            .get("translation")
            .or_else(|| resp.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        println!("{out}");
    }
    Ok(())
}

async fn cmd_dict(session: &CoreSession, query: &str, json_output: bool) -> Result<(), String> {
    let q = url_encode(query);
    let resp = session
        .client
        .get_json(&format!("/api/dictionary?q={q}"))
        .await?;
    if json_output {
        print_json(&resp);
        return Ok(());
    }
    let entries = resp
        .get("entries")
        .and_then(Value::as_array)
        .or_else(|| resp.as_array())
        .cloned()
        .unwrap_or_default();
    if entries.is_empty() {
        println!("No dictionary entries found for '{query}'.");
        return Ok(());
    }
    for entry in entries.iter().take(20) {
        let term = entry
            .get("term")
            .or_else(|| entry.get("expression"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let reading = entry
            .get("reading")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        let def = entry
            .get("definition")
            .and_then(Value::as_str)
            .unwrap_or("");
        println!("{term}{reading}: {def}");
    }
    Ok(())
}

async fn cmd_search(
    session: &CoreSession,
    query: &str,
    limit: usize,
    json_output: bool,
) -> Result<(), String> {
    let q = url_encode(query);
    let resp = session
        .client
        .get_json(&format!("/api/subtitles/search?q={q}&limit={limit}"))
        .await?;
    if json_output {
        print_json(&resp);
        return Ok(());
    }
    let items = resp
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if items.is_empty() {
        println!("No matching subtitles for '{query}'.");
        return Ok(());
    }
    for hit in items {
        let ts = hit
            .pointer("/subtitle/created_at")
            .and_then(Value::as_str)
            .unwrap_or("-");
        let src = hit
            .pointer("/subtitle/source")
            .and_then(Value::as_str)
            .unwrap_or("-");
        let text = hit
            .pointer("/subtitle/text")
            .and_then(Value::as_str)
            .unwrap_or("");
        println!("[{ts}] [{src}] {text}");
    }
    Ok(())
}

async fn cmd_ai(
    session: &CoreSession,
    prompt: String,
    auto_yes: bool,
    json_output: bool,
) -> Result<(), String> {
    let plan = session
        .client
        .post_json("/api/search/ai/plan", &json!({ "query": prompt }))
        .await?;
    let action = plan.get("action").filter(|v| !v.is_null()).cloned();
    if !json_output && let Some(reply) = plan.get("reply").and_then(Value::as_str) {
        println!("{reply}");
    }
    let Some(action) = action else {
        if json_output {
            print_json(&plan);
        }
        return Ok(());
    };
    let proceed = if auto_yes {
        true
    } else {
        let summary = action
            .get("summary")
            .or_else(|| action.get("description"))
            .or_else(|| action.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("action");
        println!("Planned action: {summary}");
        print!("Execute planned action? [y/N]: ");
        let _ = io::stdout().flush();
        let line = tokio::task::spawn_blocking(|| {
            let mut line = String::new();
            io::stdin()
                .read_line(&mut line)
                .map_err(|e| e.to_string())?;
            Ok::<String, String>(line)
        })
        .await
        .map_err(|e| format!("Failed to read confirmation input: {e}"))??;
        matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    };
    if !proceed {
        if json_output {
            print_json(&json!({ "executed": false, "plan": plan }));
        } else {
            println!("Cancelled.");
        }
        return Ok(());
    }
    let exec = session
        .client
        .post_json(
            "/api/search/ai/execute",
            &json!({
                "kind": action.get("kind").cloned().unwrap_or(Value::Null),
                "params": action.get("params").cloned().unwrap_or_else(|| json!({})),
            }),
        )
        .await?;
    if json_output {
        print_json(&exec);
    } else {
        println!("Executed successfully.");
    }
    Ok(())
}

async fn cmd_models(
    session: &CoreSession,
    action: ModelsAction,
    json_output: bool,
) -> Result<(), String> {
    let resp = match action {
        ModelsAction::List => {
            let qwen = session
                .client
                .get_json("/api/asr/local-models/qwen")
                .await
                .unwrap_or(Value::Null);
            let runtime = session
                .client
                .get_json("/api/asr/local-models/qwen/runtime")
                .await
                .unwrap_or(Value::Null);
            let plamo = session
                .client
                .get_json("/api/local-translation")
                .await
                .unwrap_or(Value::Null);
            let ruby = session
                .client
                .get_json("/api/ruby/assets")
                .await
                .unwrap_or(Value::Null);
            let ocr = session
                .client
                .get_json("/api/ocr/models")
                .await
                .unwrap_or(Value::Null);
            let llama = session
                .client
                .get_json("/api/local-models/llama")
                .await
                .unwrap_or(Value::Null);
            json!({
                "qwen_runtime": runtime,
                "qwen_models": qwen,
                "plamo": plamo,
                "ruby": ruby,
                "ocr": ocr,
                "custom_llama": llama,
            })
        }
        ModelsAction::Download { target } => match target.as_str() {
            "qwen-runtime" => {
                session
                    .client
                    .post_json("/api/asr/local-models/qwen/runtime/download", &json!({}))
                    .await?
            }
            "qwen-0.6b" => {
                session
                    .client
                    .post_json(
                        "/api/asr/local-models/qwen/qwen3-asr-0.6b-q8_0/download",
                        &json!({}),
                    )
                    .await?
            }
            "qwen-1.7b" => {
                session
                    .client
                    .post_json(
                        "/api/asr/local-models/qwen/qwen3-asr-1.7b-q8_0/download",
                        &json!({}),
                    )
                    .await?
            }
            "plamo" => {
                let status = session.client.get_json("/api/local-translation").await?;
                let rev = status
                    .pointer("/model/revision")
                    .and_then(Value::as_str)
                    .unwrap_or("7de4409f84a9d70e3a5e87b81e84883d49f77b58");
                session
                    .client
                    .post_json(
                        "/api/local-translation/download",
                        &json!({ "id": "plamo-3-translate-0.8b", "revision": rev }),
                    )
                    .await?
            }
            "ocr" => {
                session
                    .client
                    .post_json("/api/ocr/models/download", &json!({}))
                    .await?
            }
            "ruby" => {
                session
                    .client
                    .post_json("/api/ruby/assets/ja-sudachi/download", &json!({}))
                    .await?
            }
            other => {
                return Err(format!(
                    "Unknown model target '{other}' (expected qwen-runtime, qwen-0.6b, qwen-1.7b, plamo, ocr, ruby)"
                ));
            }
        },
        ModelsAction::Verify { package } => {
            session
                .client
                .post_json(
                    &format!("/api/asr/local-models/qwen/{package}/verify"),
                    &json!({}),
                )
                .await?
        }
        ModelsAction::Remove { target } => match target.as_str() {
            "qwen-0.6b" => {
                session
                    .client
                    .delete_json("/api/asr/local-models/qwen/qwen3-asr-0.6b-q8_0")
                    .await?
            }
            "qwen-1.7b" => {
                session
                    .client
                    .delete_json("/api/asr/local-models/qwen/qwen3-asr-1.7b-q8_0")
                    .await?
            }
            "plamo" => {
                session
                    .client
                    .delete_json("/api/local-translation/models/plamo-3-translate-0.8b")
                    .await?
            }
            "ocr" => session.client.delete_json("/api/ocr/models").await?,
            "ruby" => {
                session
                    .client
                    .delete_json("/api/ruby/assets/ja-sudachi")
                    .await?
            }
            other => return Err(format!("Unknown model target '{other}'")),
        },
    };
    if json_output {
        print_json(&resp);
    } else if let Some(rt) = resp.get("qwen_runtime") {
        let rt_ok = rt
            .get("available")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        println!(
            "Qwen Runtime: {}",
            if rt_ok { "installed" } else { "not installed" }
        );
        if let Some(models) = resp
            .pointer("/qwen_models/models")
            .or_else(|| resp.get("qwen_models"))
            .and_then(Value::as_array)
        {
            for m in models {
                let id = m.get("id").and_then(Value::as_str).unwrap_or("-");
                let st = m.get("state").and_then(Value::as_str).unwrap_or("-");
                println!("  Qwen {id}: {st}");
            }
        }
        println!(
            "PLaMo: {}",
            resp.pointer("/plamo/model/state")
                .and_then(Value::as_str)
                .unwrap_or("-")
        );
        println!(
            "OCR: {}",
            resp.pointer("/ocr/state")
                .and_then(Value::as_str)
                .unwrap_or("-")
        );
        if let Some(assets) = resp.pointer("/ruby/assets").and_then(Value::as_array) {
            for a in assets {
                let id = a.get("id").and_then(Value::as_str).unwrap_or("-");
                let st = a.get("state").and_then(Value::as_str).unwrap_or("-");
                println!("Ruby {id}: {st}");
            }
        }
    } else {
        println!("{resp}");
    }
    Ok(())
}

const MAX_IMAGE_FILE_BYTES: u64 = 20 * 1024 * 1024;

async fn read_image_file(image_path: &Path) -> Result<Vec<u8>, String> {
    let meta = tokio::fs::metadata(image_path)
        .await
        .map_err(|e| format!("Failed to inspect {}: {e}", image_path.display()))?;
    if meta.len() > MAX_IMAGE_FILE_BYTES {
        return Err(format!(
            "Image file {} is too large ({} bytes; max {} bytes)",
            image_path.display(),
            meta.len(),
            MAX_IMAGE_FILE_BYTES
        ));
    }
    let bytes = tokio::fs::read(image_path)
        .await
        .map_err(|e| format!("Failed to read {}: {e}", image_path.display()))?;
    if bytes.len() as u64 > MAX_IMAGE_FILE_BYTES {
        return Err(format!(
            "Image file {} is too large ({} bytes; max {} bytes)",
            image_path.display(),
            bytes.len(),
            MAX_IMAGE_FILE_BYTES
        ));
    }
    Ok(bytes)
}

async fn cmd_ocr(
    session: &CoreSession,
    image_path: &Path,
    json_output: bool,
) -> Result<(), String> {
    let bytes = read_image_file(image_path).await?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let resp = session
        .client
        .post_json("/api/ocr/recognize", &json!({ "image_base64": encoded }))
        .await?;
    if json_output {
        print_json(&resp);
        return Ok(());
    }
    let blocks = resp
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if blocks.is_empty() {
        println!("No text detected.");
        return Ok(());
    }
    for block in blocks {
        let src = block
            .pointer("/source/text")
            .and_then(Value::as_str)
            .unwrap_or("");
        println!("{src}");
        if let Some(trs) = block.get("translations").and_then(Value::as_array) {
            for tr in trs {
                if let Some(text) = tr.get("text").and_then(Value::as_str) {
                    let lang = tr
                        .get("target_language")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    println!("  -> [{lang}] {text}");
                }
            }
        }
    }
    Ok(())
}

async fn cmd_vision(
    session: &CoreSession,
    image_path: &Path,
    prompt: String,
    json_output: bool,
) -> Result<(), String> {
    let bytes = read_image_file(image_path).await?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let (tx, mut rx) = mpsc::channel(32);
    let client = session.client.clone();
    let body = json!({ "image_base64": encoded, "question": prompt });
    let task =
        tokio::spawn(async move { client.post_sse("/api/vision/ask/stream", &body, tx).await });

    let mut printed_len = 0usize;
    let mut final_payload: Option<Value> = None;
    let mut stream_err: Option<String> = None;
    while let Some(item) = rx.recv().await {
        match item {
            Ok(msg) => {
                let parsed: Value = serde_json::from_str(&msg.data).unwrap_or(Value::Null);
                match msg.event.as_str() {
                    "partial" if !json_output => {
                        if let Some(ans) = parsed.get("answer").and_then(Value::as_str)
                            && ans.len() > printed_len
                            && ans.is_char_boundary(printed_len)
                        {
                            print!("{}", &ans[printed_len..]);
                            let _ = io::stdout().flush();
                            printed_len = ans.len();
                        }
                    }
                    "done" => {
                        if !json_output
                            && let Some(ans) = parsed.get("answer").and_then(Value::as_str)
                            && ans.len() > printed_len
                            && ans.is_char_boundary(printed_len)
                        {
                            print!("{}", &ans[printed_len..]);
                            printed_len = ans.len();
                        }
                        final_payload = Some(parsed);
                    }
                    "error" => {
                        stream_err = parsed
                            .get("detail")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .or(Some(msg.data));
                    }
                    _ => {}
                }
            }
            Err(e) => {
                stream_err = Some(e);
                break;
            }
        }
    }
    if let Ok(Err(e)) = task.await {
        return Err(e);
    }
    if let Some(err) = stream_err {
        return Err(err);
    }
    if json_output {
        if let Some(v) = final_payload {
            print_json(&v);
        }
    } else if printed_len > 0 {
        println!();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_image_file_reads_valid_file_and_rejects_oversized_file() {
        let dir = std::env::temp_dir().join(format!("vrcs-cli-img-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);

        let small_path = dir.join("small.png");
        std::fs::write(&small_path, b"\x89PNG\r\n\x1a\n").unwrap();
        let bytes = read_image_file(&small_path).await.unwrap();
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\n");

        let large_path = dir.join("oversized.bin");
        let file = std::fs::File::create(&large_path).unwrap();
        file.set_len(MAX_IMAGE_FILE_BYTES + 1).unwrap();
        drop(file);
        let err = read_image_file(&large_path).await.unwrap_err();
        assert!(err.contains("too large"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
