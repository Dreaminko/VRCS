//! Ratatui terminal lifecycle, panic safety guard, and async TUI event loop.

pub mod live;
pub mod modals;
pub mod settings;
pub mod state;
pub mod text;
pub mod theme;
pub mod workspace;

use std::io;
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures_util::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::session::{CoreApiClient, CoreSession};

use self::state::{
    AppState, ConfirmAction, LiveFocus, Modal, PromptAction, SearchAiModal, SettingsCategory,
    SubtitleEntry, Tab, WsFollowup,
};
use self::text::{TextInput, copy_to_clipboard, format_ruby_inline};

/// Minimum interval between redraws; bursts of WS frames are coalesced into one frame.
const FRAME_INTERVAL: Duration = Duration::from_millis(33);
const CHATBOX_HISTORY_LIMIT: usize = 50;
const CHATBOX_PREVIEW_DEBOUNCE: Duration = Duration::from_millis(135);

pub(super) struct AbortOnDrop(pub tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub enum AsyncEvent {
    WsConnected(bool),
    WsFrame(Value),
    Health(Value),
    Capabilities(Value),
    Settings(Value),
    Catalog(Value),
    Subtitles {
        request_id: u64,
        conv_id: Option<String>,
        items: Vec<SubtitleEntry>,
        focus: Option<i64>,
    },
    RubyAnnotated {
        epoch: u64,
        requested: Vec<String>,
        results: Option<Vec<(String, Option<String>)>>,
    },
    ChatboxPreview {
        request_id: u64,
        preview: Option<String>,
    },
    Logs {
        entries: Vec<Value>,
        latest_seq: u64,
    },
    AudioDevices(Value),
    Profiles(Vec<Value>),
    QwenModels(Vec<Value>),
    QwenRuntime(Value),
    PlamoStatus(Value),
    RubyAssets(Vec<Value>),
    OcrModels(Value),
    LlamaStatus(Value),
    Gpus(Value),
    Glossaries(Vec<Value>),
    LanServerStatus(Value),
    LanDisplayStatus(Value),
    LanPairPin(Value),
    StorageStats(Value),
    SearchHits {
        request_id: u64,
        hits: Vec<Value>,
    },
    CommandAiSse {
        request_id: u64,
        event: String,
        data: String,
    },
    CommandAiError {
        request_id: u64,
        error: String,
    },
    CommandAiDone {
        request_id: u64,
    },
    LearningItems(Vec<Value>),
    LearningDetail {
        request_id: u64,
        item: Value,
    },
    LearningAiSse {
        request_id: u64,
        event: String,
        data: String,
    },
    LearningAiError {
        request_id: u64,
        error: String,
    },
    LearningAiDone {
        request_id: u64,
    },
    DictResults {
        request_id: u64,
        entries: Vec<Value>,
    },
    AnkiStatus(Value),
    Automations {
        rules: Vec<Value>,
        paused: bool,
    },
    AutomationRuns {
        request_id: u64,
        runs: Vec<Value>,
    },
    AutoAiReply(String),
    Toast(String, bool),
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self, String> {
        enable_raw_mode().map_err(|e| format!("Failed to enable raw mode: {e}"))?;
        if let Err(e) = execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste) {
            let _ = disable_raw_mode();
            return Err(format!("Failed to enter alternate screen: {e}"));
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

pub fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        crossterm::cursor::Show,
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen
    );
}

fn install_panic_restore_hook() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore_terminal();
            previous(info);
        }));
    });
}

pub fn centered_rect(
    area: ratatui::layout::Rect,
    width: u16,
    height: u16,
) -> ratatui::layout::Rect {
    let w = width.min(area.width.saturating_sub(2)).max(10);
    let h = height.min(area.height.saturating_sub(2)).max(3);
    let x = area.x + area.width.saturating_sub(w) / 2;
    let y = area.y + area.height.saturating_sub(h) / 2;
    ratatui::layout::Rect::new(x, y, w, h)
}

pub async fn run_tui(session: &CoreSession, compact: bool) -> Result<(), String> {
    install_panic_restore_hook();
    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal =
        Terminal::new(backend).map_err(|e| format!("Failed to initialize terminal: {e}"))?;
    terminal.clear().map_err(|e| e.to_string())?;

    let mut state = AppState::new(
        session.mode.label(),
        session.client.http_url().to_owned(),
        compact,
    );

    let (tx, mut rx) = mpsc::channel::<AsyncEvent>(256);
    spawn_ws_loop(session.client.clone(), tx.clone());
    let subtitles_req_id = state.begin_subtitles_request();
    spawn_initial_sync(session.client.clone(), tx.clone(), subtitles_req_id);

    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(1500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut dirty = true;
    let mut last_draw = Instant::now() - FRAME_INTERVAL;

    while !state.should_quit {
        if dirty && last_draw.elapsed() >= FRAME_INTERVAL {
            state.clear_expired_toast();
            terminal
                .draw(|frame| draw(frame, &state))
                .map_err(|e| format!("Terminal draw failed: {e}"))?;
            dirty = false;
            last_draw = Instant::now();
        }
        let next_frame = tokio::time::Instant::from_std(last_draw + FRAME_INTERVAL);

        tokio::select! {
            Some(ev) = events.next() => {
                if let Ok(event) = ev {
                    handle_terminal_event(&mut state, event, &session.client, &tx);
                }
                dirty = true;
            }
            Some(msg) = rx.recv() => {
                handle_async_event(&mut state, msg, &session.client, &tx);
                dirty = true;
            }
            _ = tick.tick() => {
                spawn_periodic_refresh(
                    session.client.clone(),
                    state.latest_log_seq,
                    state.tab == Tab::Settings,
                    tx.clone(),
                );
                dirty = true;
            }
            _ = tokio::time::sleep_until(next_frame), if dirty => {}
        }
    }
    Ok(())
}

fn draw(frame: &mut ratatui::Frame, state: &AppState) {
    let area = frame.area();
    state.terminal_size.set((area.width, area.height));
    live::render_shell(frame, state, |f, area, st| match st.tab {
        Tab::Live => live::render_live_tab(f, area, st),
        Tab::Learning => workspace::render_learning_tab(f, area, st),
        Tab::Automations => workspace::render_automations_tab(f, area, st),
        Tab::Settings => settings::render_settings_tab(f, area, st),
        Tab::Diagnostics => settings::render_diagnostics_tab(f, area, st),
    });
    modals::render_modals(frame, state);
}

fn spawn_ws_loop(client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        loop {
            match client.connect_ws().await {
                Ok(mut ws) => {
                    let _ = tx.send(AsyncEvent::WsConnected(true)).await;
                    while let Some(frame) = ws.next().await {
                        match frame {
                            Ok(WsMessage::Text(text)) => {
                                if let Ok(val) = serde_json::from_str::<Value>(&text)
                                    && tx.send(AsyncEvent::WsFrame(val)).await.is_err()
                                {
                                    return;
                                }
                            }
                            Ok(WsMessage::Close(_)) | Err(_) => break,
                            _ => {}
                        }
                    }
                    let _ = tx.send(AsyncEvent::WsConnected(false)).await;
                }
                Err(_) => {
                    let _ = tx.send(AsyncEvent::WsConnected(false)).await;
                }
            }
            if tx.is_closed() {
                return;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

fn spawn_initial_sync(client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>, subtitles_req_id: u64) {
    tokio::spawn(async move {
        if let Ok(h) = client.get_json("/health").await {
            let _ = tx.send(AsyncEvent::Health(h)).await;
        }
        if let Ok(c) = client.get_json("/api/capabilities").await {
            let _ = tx.send(AsyncEvent::Capabilities(c)).await;
        }
        if let Ok(s) = client.get_json("/api/settings").await {
            let _ = tx.send(AsyncEvent::Settings(s)).await;
        }
        if let Ok(cat) = client.get_json("/api/conversations").await {
            let active_id = cat
                .get("conversations")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .find(|c| c.get("active").and_then(Value::as_bool) == Some(true))
                        .or_else(|| arr.first())
                })
                .and_then(|c| c.get("id").and_then(Value::as_str))
                .map(str::to_owned);
            let _ = tx.send(AsyncEvent::Catalog(cat)).await;
            fetch_conversation_subtitles(
                subtitles_req_id,
                client.clone(),
                active_id,
                None,
                tx.clone(),
            )
            .await;
        }
    });
}

/// Loads a conversation page; with `focus`, loads the page around that subtitle and selects it.
async fn fetch_conversation_subtitles(
    request_id: u64,
    client: CoreApiClient,
    conv_id: Option<String>,
    focus: Option<i64>,
    tx: mpsc::Sender<AsyncEvent>,
) {
    let path = match (&conv_id, focus) {
        (Some(id), Some(sub_id)) => format!(
            "/api/conversations/{id}/subtitles?limit=150&before_id={}",
            sub_id + 40
        ),
        (Some(id), None) => format!("/api/conversations/{id}/subtitles?limit=150"),
        (None, _) => "/api/subtitles?limit=150".to_owned(),
    };
    match client.get_json(&path).await {
        Ok(val) => {
            let items: Vec<SubtitleEntry> = val
                .get("items")
                .and_then(Value::as_array)
                .or_else(|| val.as_array())
                .map(|arr| arr.iter().map(SubtitleEntry::from_json).collect())
                .unwrap_or_default();
            let _ = tx
                .send(AsyncEvent::Subtitles {
                    request_id,
                    conv_id,
                    items,
                    focus,
                })
                .await;
        }
        Err(e) => {
            let _ = tx.send(AsyncEvent::Toast(e, true)).await;
        }
    }
}

fn spawn_periodic_refresh(
    client: CoreApiClient,
    after_seq: u64,
    refresh_models: bool,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        if let Ok(h) = client.get_json("/health").await {
            let _ = tx.send(AsyncEvent::Health(h)).await;
        }
        let log_path = if after_seq > 0 {
            format!("/api/diagnostics/logs?after_seq={after_seq}&limit=200")
        } else {
            "/api/diagnostics/logs?limit=200".to_owned()
        };
        if let Ok(logs) = client.get_json(&log_path).await {
            let entries = logs
                .get("entries")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let latest_seq = logs
                .get("latest_seq")
                .and_then(Value::as_u64)
                .unwrap_or(after_seq);
            if !entries.is_empty() {
                let _ = tx
                    .send(AsyncEvent::Logs {
                        entries,
                        latest_seq,
                    })
                    .await;
            }
        }
        if refresh_models {
            settings::refresh_models(&client, &tx).await;
        }
    });
}

fn request_missing_ruby(
    state: &mut AppState,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    if !state.ruby_enabled() {
        return;
    }
    let mut batch: Vec<String> = Vec::new();
    for sub in state.subtitles.iter().rev().take(40) {
        if sub.text.trim().is_empty()
            || state.ruby_cache.contains_key(&sub.text)
            || state.ruby_pending.contains(&sub.text)
        {
            continue;
        }
        state.ruby_pending.insert(sub.text.clone());
        batch.push(sub.text.clone());
        if batch.len() >= 32 {
            break;
        }
    }
    if batch.is_empty() {
        return;
    }
    let epoch = state.ruby_epoch;
    let client = client.clone();
    let tx = tx.clone();
    tokio::spawn(async move {
        let items: Vec<Value> = batch.iter().map(|t| json!({ "text": t })).collect();
        let results = match client
            .post_json("/api/ruby/annotate", &json!({ "items": items }))
            .await
        {
            Ok(resp) => resp.get("results").and_then(Value::as_array).map(|arr| {
                batch
                    .iter()
                    .zip(arr.iter())
                    .map(|(orig, ann)| (orig.clone(), format_ruby_inline(ann)))
                    .collect()
            }),
            Err(_) => None,
        };
        let _ = tx
            .send(AsyncEvent::RubyAnnotated {
                epoch,
                requested: batch,
                results,
            })
            .await;
    });
}

fn selected_auto_id(state: &AppState) -> Option<String> {
    state
        .automations
        .get(state.selected_auto_idx)
        .and_then(|r| r.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn selected_learning_id(state: &AppState) -> Option<i64> {
    state
        .learning_items
        .get(state.selected_learning_idx)
        .and_then(|item| item.get("id"))
        .and_then(Value::as_i64)
}

fn handle_async_event(
    state: &mut AppState,
    msg: AsyncEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match msg {
        AsyncEvent::WsConnected(ok) => state.ws_connected = ok,
        AsyncEvent::WsFrame(frame) => match state.apply_ws_frame(&frame) {
            WsFollowup::ResyncAll => {
                let req_id = state.begin_subtitles_request();
                spawn_initial_sync(client.clone(), tx.clone(), req_id);
            }
            WsFollowup::SettingsUpdated(rev) => {
                if let Some(r) = rev {
                    client.set_config_revision(r);
                }
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    if let Ok(s) = c.get_json("/api/settings").await {
                        let _ = t.send(AsyncEvent::Settings(s)).await;
                    }
                });
            }
            WsFollowup::MaybeAnnotateRuby => request_missing_ruby(state, client, tx),
            WsFollowup::None => {}
        },
        AsyncEvent::Health(h) => state.apply_health(h),
        AsyncEvent::Capabilities(c) => state.capabilities = c,
        AsyncEvent::Settings(s) => {
            state.apply_settings(s);
            request_missing_ruby(state, client, tx);
        }
        AsyncEvent::Catalog(c) => state.apply_catalog(&c),
        AsyncEvent::Subtitles {
            request_id,
            conv_id,
            items,
            focus,
        } => {
            if request_id != state.subtitles_req_id {
                return;
            }
            state.set_subtitles(conv_id, items, focus);
            request_missing_ruby(state, client, tx);
        }
        AsyncEvent::RubyAnnotated {
            epoch,
            requested,
            results,
        } => {
            for orig in &requested {
                state.ruby_pending.remove(orig);
            }
            if epoch == state.ruby_epoch
                && let Some(pairs) = results
            {
                for (orig, ruby) in pairs {
                    state.insert_ruby_cache(orig, ruby);
                }
            }
        }
        AsyncEvent::ChatboxPreview {
            request_id,
            preview,
        } => {
            if request_id == state.chatbox_preview_req_id {
                state.chatbox_preview = preview;
            }
        }
        AsyncEvent::Logs {
            entries,
            latest_seq,
        } => state.append_logs(&entries, latest_seq),
        AsyncEvent::AudioDevices(v) => state.audio_devices = v,
        AsyncEvent::Profiles(v) => state.profiles = v,
        AsyncEvent::QwenModels(v) => state.qwen_models = v,
        AsyncEvent::QwenRuntime(v) => state.qwen_runtime = v,
        AsyncEvent::PlamoStatus(v) => state.plamo_status = v,
        AsyncEvent::RubyAssets(v) => state.ruby_assets = v,
        AsyncEvent::OcrModels(v) => state.ocr_models = v,
        AsyncEvent::LlamaStatus(v) => state.llama_status = v,
        AsyncEvent::Gpus(v) => state.gpus = v,
        AsyncEvent::Glossaries(v) => state.glossaries = v,
        AsyncEvent::LanServerStatus(v) => state.lan_server_status = v,
        AsyncEvent::LanDisplayStatus(v) => state.lan_display_status = v,
        AsyncEvent::LanPairPin(v) => state.lan_pair_pin = v,
        AsyncEvent::StorageStats(v) => state.storage_stats = v,
        AsyncEvent::SearchHits { request_id, hits } => {
            if request_id != state.search_ai_req_id {
                return;
            }
            if let Modal::SearchAi(m) = &mut state.modal {
                m.hits = hits;
                m.selected = 0;
            }
        }
        AsyncEvent::CommandAiSse {
            request_id,
            event,
            data,
        } => {
            if request_id != state.search_ai_req_id {
                return;
            }
            if let Modal::SearchAi(m) = &mut state.modal {
                let parsed: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
                match event.as_str() {
                    "stage" => {
                        if let Some(s) = parsed.get("stage").and_then(Value::as_str) {
                            m.ai_stage = s.to_owned();
                        }
                    }
                    "partial" => {
                        if let Some(r) = parsed.get("reply").and_then(Value::as_str) {
                            m.ai_reply = r.to_owned();
                        }
                    }
                    "done" => {
                        m.streaming = false;
                        if let Some(r) = parsed.get("reply").and_then(Value::as_str) {
                            m.ai_reply = r.to_owned();
                        }
                        m.ai_plan = Some(parsed);
                    }
                    "error" => {
                        m.streaming = false;
                        m.error = parsed
                            .get("detail")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .or(Some(data));
                    }
                    _ => {}
                }
            }
        }
        AsyncEvent::CommandAiError { request_id, error } => {
            if request_id != state.search_ai_req_id {
                return;
            }
            state.command_ai_abort = None;
            if let Modal::SearchAi(m) = &mut state.modal {
                m.streaming = false;
                m.error = Some(error);
            }
        }
        AsyncEvent::CommandAiDone { request_id } => {
            if request_id != state.search_ai_req_id {
                return;
            }
            state.command_ai_abort = None;
            if let Modal::SearchAi(m) = &mut state.modal {
                m.streaming = false;
            }
        }
        AsyncEvent::LearningItems(items) => {
            state.learning_items = items;
            if state.selected_learning_idx >= state.learning_items.len() {
                state.selected_learning_idx = state.learning_items.len().saturating_sub(1);
            }
        }
        AsyncEvent::LearningDetail { request_id, item } => {
            if request_id == state.learning_detail_req_id {
                state.learning_detail = Some(item);
            }
        }
        AsyncEvent::LearningAiSse {
            request_id,
            event,
            data,
        } => {
            if request_id != state.learning_ai_req_id {
                return;
            }
            let parsed: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
            match event.as_str() {
                "partial" => {
                    if let Some(text) = parsed
                        .get("summary")
                        .or_else(|| parsed.get("text"))
                        .and_then(Value::as_str)
                    {
                        state.ai_stream_text = text.to_owned();
                    }
                }
                "done" => {
                    state.ai_streaming = false;
                    if let Some(summary) =
                        parsed.pointer("/analysis/summary").and_then(Value::as_str)
                    {
                        state.ai_stream_text = summary.to_owned();
                    }
                }
                "error" => {
                    state.ai_streaming = false;
                    let detail = parsed
                        .get("detail")
                        .and_then(Value::as_str)
                        .unwrap_or(&data);
                    state.set_toast(detail.to_owned(), true);
                }
                _ => {}
            }
        }
        AsyncEvent::LearningAiError { request_id, error } => {
            if request_id != state.learning_ai_req_id {
                return;
            }
            state.learning_ai_abort = None;
            state.ai_streaming = false;
            state.set_toast(error, true);
        }
        AsyncEvent::LearningAiDone { request_id } => {
            if request_id != state.learning_ai_req_id {
                return;
            }
            state.learning_ai_abort = None;
            state.ai_streaming = false;
        }
        AsyncEvent::DictResults {
            request_id,
            entries,
        } => {
            if request_id != state.dict_lookup_req_id {
                return;
            }
            if entries.is_empty() {
                state.set_toast("No dictionary matches", false);
            }
            state.dict_results = entries;
            state.detail_scroll = 0;
        }
        AsyncEvent::AnkiStatus(v) => state.anki_status = v,
        AsyncEvent::Automations { rules, paused } => {
            state.automations = rules;
            state.automations_paused = paused;
            if state.selected_auto_idx >= state.automations.len() {
                state.selected_auto_idx = state.automations.len().saturating_sub(1);
            }
            if let Some(id) = selected_auto_id(state) {
                let req_id = state.begin_automation_runs_request();
                workspace::spawn_automation_runs(req_id, id, client.clone(), tx.clone());
            }
        }
        AsyncEvent::AutomationRuns { request_id, runs } => {
            if request_id == state.automation_runs_req_id {
                state.auto_runs = runs;
            }
        }
        AsyncEvent::AutoAiReply(reply) => {
            state
                .auto_ai_messages
                .push(json!({ "role": "assistant", "content": reply }));
            state.detail_scroll = u16::MAX;
        }
        AsyncEvent::Toast(text, is_error) => state.set_toast(text, is_error),
    }
}

/// The text input that currently owns the keyboard, if any.
fn active_input(state: &mut AppState) -> Option<&mut TextInput> {
    match &mut state.modal {
        Modal::SearchAi(m) => return Some(&mut m.input),
        Modal::TextPrompt { input, .. } => return Some(input),
        Modal::None => {}
        _ => return None,
    }
    match state.tab {
        Tab::Live if state.live_focus == LiveFocus::Chatbox => Some(&mut state.chatbox_input),
        Tab::Learning if state.dict_focused => Some(&mut state.dict_input),
        Tab::Automations if state.auto_ai_focused => Some(&mut state.auto_ai_input),
        _ => None,
    }
}

fn set_mouse_capture(state: &mut AppState, on: bool) {
    let result = if on {
        execute!(io::stdout(), EnableMouseCapture)
    } else {
        execute!(io::stdout(), DisableMouseCapture)
    };
    match result {
        Ok(()) => {
            state.mouse_captured = on;
            let msg = if on {
                "Mouse capture on (click tabs, wheel scrolls). M to restore text selection"
            } else {
                "Mouse capture off: native terminal text selection enabled"
            };
            state.set_toast(msg, false);
        }
        Err(e) => state.set_toast(format!("Mouse capture toggle failed: {e}"), true),
    }
}

fn handle_terminal_event(
    state: &mut AppState,
    event: Event,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match event {
        Event::Key(key) if key.kind == KeyEventKind::Press => handle_key(state, key, client, tx),
        Event::Paste(data) => {
            if let Some(input) = active_input(state) {
                input.insert_str(&data);
                if state.tab == Tab::Live && matches!(state.modal, Modal::None) {
                    trigger_chatbox_preview(state, client, tx);
                }
            }
        }
        Event::Mouse(mouse) if matches!(state.modal, Modal::None) => match mouse.kind {
            MouseEventKind::ScrollUp => handle_nav(state, -3, client, tx),
            MouseEventKind::ScrollDown => handle_nav(state, 3, client, tx),
            MouseEventKind::Down(MouseButton::Left) if !state.compact && mouse.row == 1 => {
                if let Some(idx) = live::tab_hit_ranges()
                    .iter()
                    .position(|(start, end)| (*start..*end).contains(&mouse.column))
                {
                    switch_tab(state, Tab::ALL[idx], client, tx);
                }
            }
            _ => {}
        },
        Event::Resize(width, height) => {
            state.terminal_size.set((width, height));
        }
        _ => {}
    }
}

fn edit_text_input(input: &mut TextInput, key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Backspace => input.backspace(),
        KeyCode::Delete => input.delete(),
        KeyCode::Left => input.move_left(),
        KeyCode::Right => input.move_right(),
        KeyCode::Home => input.home(),
        KeyCode::End => input.end(),
        KeyCode::Char('a') if ctrl => input.home(),
        KeyCode::Char('e') if ctrl => input.end(),
        KeyCode::Char('u') if ctrl => input.clear(),
        KeyCode::Char('w') if ctrl => input.delete_word_back(),
        KeyCode::Char(ch) if !ctrl => input.insert_char(ch),
        _ => return false,
    }
    true
}

/// Maps list navigation keys to a signed step (`isize::MIN` / `isize::MAX` = top / bottom).
fn nav_step(key: &KeyEvent) -> Option<isize> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    Some(match key.code {
        KeyCode::Up | KeyCode::Char('k') if !ctrl => -1,
        KeyCode::Down | KeyCode::Char('j') if !ctrl => 1,
        KeyCode::PageUp => -10,
        KeyCode::PageDown => 10,
        KeyCode::Char('u') if ctrl => -10,
        KeyCode::Char('d') if ctrl => 10,
        KeyCode::Home | KeyCode::Char('g') if !ctrl => isize::MIN,
        KeyCode::End | KeyCode::Char('G') if !ctrl => isize::MAX,
        _ => return None,
    })
}

fn step(cur: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    (cur as isize)
        .saturating_add(delta)
        .clamp(0, len as isize - 1) as usize
}

fn scroll_detail(state: &mut AppState, delta: isize) {
    let max = state.detail_max_scroll.get();
    state.detail_scroll = step(
        state.detail_scroll.min(max) as usize,
        max as usize + 1,
        delta,
    ) as u16;
}

/// Applies a navigation step to whatever list or pane has focus on the current tab.
fn handle_nav(
    state: &mut AppState,
    delta: isize,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match state.tab {
        Tab::Live if state.live_focus == LiveFocus::Sidebar => {
            state.selected_conv_idx =
                step(state.selected_conv_idx, state.conversations.len(), delta);
        }
        Tab::Live => move_live_selection(state, delta),
        Tab::Learning | Tab::Automations if state.detail_focus => scroll_detail(state, delta),
        Tab::Learning => {
            let prev = state.selected_learning_idx;
            state.selected_learning_idx = step(prev, state.learning_items.len(), delta);
            if state.selected_learning_idx != prev {
                state.abort_learning_ai();
            }
        }
        Tab::Automations => {
            let prev = state.selected_auto_idx;
            state.selected_auto_idx = step(prev, state.automations.len(), delta);
            if state.selected_auto_idx != prev
                && let Some(id) = selected_auto_id(state)
            {
                let req_id = state.begin_automation_runs_request();
                workspace::spawn_automation_runs(req_id, id, client.clone(), tx.clone());
            }
        }
        Tab::Settings => {
            let rows = settings::rows_for_category(state).len();
            state.settings_row = step(state.settings_row, rows, delta);
        }
        Tab::Diagnostics => {
            // log_scroll counts lines up from the bottom, so the direction is inverted.
            let max = state.log_max_scroll.get();
            state.log_scroll = step(state.log_scroll.min(max), max + 1, delta.saturating_neg());
        }
    }
}

fn confirm_quit(state: &mut AppState) {
    state.abort_command_ai();
    let message = if state.mode_label == "STANDALONE" {
        "Quit VRCS? This also stops the standalone Core and any running downloads."
    } else {
        "Quit the VRCS terminal UI? The Core keeps running."
    };
    state.modal = Modal::Confirm {
        message: message.into(),
        action: ConfirmAction::Quit,
    };
}

fn run_confirmed(
    action: ConfirmAction,
    state: &mut AppState,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match action {
        ConfirmAction::Quit => state.should_quit = true,
        ConfirmAction::Delete { path, ok_msg } => {
            settings::simple_delete(client.clone(), path, ok_msg, tx.clone());
        }
        ConfirmAction::SubmitPrompt { action, value } => {
            modals::submit_text_prompt(action, value, client.clone(), tx.clone());
        }
    }
}

fn handle_modal_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let nav = nav_step(&key);
    let presets = if matches!(state.modal, Modal::PresetPicker { .. }) {
        state.presets()
    } else {
        Vec::new()
    };
    match &mut state.modal {
        Modal::None => {}
        Modal::Help { scroll } => match key.code {
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') => state.modal = Modal::None,
            _ => {
                if let Some(delta) = nav {
                    let (_, rows) = state.terminal_size.get();
                    let visible = rows.saturating_sub(4) as usize;
                    let max = modals::help_lines().len().saturating_sub(visible);
                    *scroll = step(*scroll as usize, max + 1, delta) as u16;
                }
            }
        },
        Modal::PresetPicker { selected } => {
            let chosen = match key.code {
                KeyCode::Esc => {
                    state.modal = Modal::None;
                    return;
                }
                KeyCode::Enter => Some(*selected),
                KeyCode::Char(c @ '1'..='9') => Some((c as u8 - b'1') as usize),
                _ => {
                    if let Some(delta) = nav {
                        *selected = step(*selected, presets.len(), delta);
                    }
                    None
                }
            };
            if let Some((id, name)) = chosen.and_then(|i| presets.get(i).cloned()) {
                state.modal = Modal::None;
                apply_preset(client.clone(), id, name, tx.clone());
            }
        }
        Modal::SearchAi(_) => {
            enum SearchAiAction {
                None,
                Close,
                ToggleMode,
                ExecutePlan(Value),
                JumpToSubtitle { conv_id: String, sub_id: i64 },
                ToastNoConv,
                Submit,
            }
            let action = if let Modal::SearchAi(m) = &mut state.modal {
                match key.code {
                    KeyCode::Esc => SearchAiAction::Close,
                    KeyCode::Tab => SearchAiAction::ToggleMode,
                    KeyCode::Char('y') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        if let Some(plan) = m.ai_plan.take() {
                            SearchAiAction::ExecutePlan(plan)
                        } else {
                            SearchAiAction::None
                        }
                    }
                    KeyCode::Enter => {
                        let unchanged = m.input.value.trim() == m.last_query;
                        if !m.ai_mode && unchanged && !m.hits.is_empty() {
                            let sub = m.hits.get(m.selected).and_then(|h| h.get("subtitle"));
                            let sub_id = sub.and_then(|s| s.get("id")).and_then(Value::as_i64);
                            let conv_id = sub
                                .and_then(|s| s.get("conversation_id"))
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            if let (Some(sub_id), Some(conv_id)) = (sub_id, conv_id) {
                                SearchAiAction::JumpToSubtitle { conv_id, sub_id }
                            } else {
                                SearchAiAction::ToastNoConv
                            }
                        } else {
                            SearchAiAction::Submit
                        }
                    }
                    KeyCode::Up if !m.ai_mode => {
                        m.selected = m.selected.saturating_sub(1);
                        SearchAiAction::None
                    }
                    KeyCode::Down if !m.ai_mode && !m.hits.is_empty() => {
                        m.selected = (m.selected + 1).min(m.hits.len() - 1);
                        SearchAiAction::None
                    }
                    _ => {
                        edit_text_input(&mut m.input, key);
                        SearchAiAction::None
                    }
                }
            } else {
                SearchAiAction::None
            };
            match action {
                SearchAiAction::None => {}
                SearchAiAction::Close => {
                    state.abort_command_ai();
                    state.modal = Modal::None;
                }
                SearchAiAction::ToggleMode => {
                    state.abort_command_ai();
                    if let Modal::SearchAi(m) = &mut state.modal {
                        m.ai_mode = !m.ai_mode;
                    }
                }
                SearchAiAction::ExecutePlan(plan) => {
                    state.abort_command_ai();
                    state.modal = Modal::None;
                    modals::execute_ai_plan(plan, client.clone(), tx.clone());
                }
                SearchAiAction::JumpToSubtitle { conv_id, sub_id } => {
                    state.abort_command_ai();
                    state.modal = Modal::None;
                    state.tab = Tab::Live;
                    state.live_focus = LiveFocus::Subtitles;
                    let req_id = state.begin_subtitles_request();
                    let (c, t) = (client.clone(), tx.clone());
                    tokio::spawn(fetch_conversation_subtitles(
                        req_id,
                        c,
                        Some(conv_id),
                        Some(sub_id),
                        t,
                    ));
                }
                SearchAiAction::ToastNoConv => {
                    state.set_toast("This result has no conversation to jump to", true);
                }
                SearchAiAction::Submit => {
                    let req_id = state.begin_search_ai_request();
                    let handle = if let Modal::SearchAi(m) = &mut state.modal {
                        modals::submit_search_or_ai(req_id, m, client, tx)
                    } else {
                        None
                    };
                    state.command_ai_abort = handle;
                }
            }
        }
        Modal::TextPrompt { input, masked, .. } => match key.code {
            KeyCode::Esc => state.modal = Modal::None,
            KeyCode::Enter => {
                let value = input.value.clone();
                let clears_secret = *masked && value.trim().is_empty();
                if let Modal::TextPrompt { action, .. } =
                    std::mem::replace(&mut state.modal, Modal::None)
                {
                    if clears_secret {
                        state.modal = Modal::Confirm {
                            message: "Clear the stored secret from the OS Keyring?".into(),
                            action: ConfirmAction::SubmitPrompt { action, value },
                        };
                    } else {
                        modals::submit_text_prompt(action, value, client.clone(), tx.clone());
                    }
                }
            }
            _ => {
                edit_text_input(input, key);
            }
        },
        Modal::Confirm { .. } => match key.code {
            KeyCode::Char('y' | 'Y') | KeyCode::Enter => {
                if let Modal::Confirm { action, .. } =
                    std::mem::replace(&mut state.modal, Modal::None)
                {
                    run_confirmed(action, state, client, tx);
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => state.modal = Modal::None,
            _ => {}
        },
        Modal::Picker {
            options, selected, ..
        } => match key.code {
            KeyCode::Esc => state.modal = Modal::None,
            KeyCode::Enter => {
                if let Some(option) = options.get(*selected) {
                    let patch = option.patch.clone();
                    state.modal = Modal::None;
                    settings::apply_patch(patch, client, tx);
                }
            }
            _ => {
                if let Some(delta) = nav {
                    *selected = step(*selected, options.len(), delta);
                }
            }
        },
    }
}

fn handle_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        if matches!(
            state.modal,
            Modal::Confirm {
                action: ConfirmAction::Quit,
                ..
            }
        ) {
            state.should_quit = true;
        } else if let Some(input) = active_input(state).filter(|i| !i.is_empty()) {
            input.clear();
        } else {
            confirm_quit(state);
        }
        return;
    }

    if !matches!(state.modal, Modal::None) {
        handle_modal_key(state, key, client, tx);
        return;
    }

    // Global Ctrl shortcuts
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('p') => {
                state.modal = Modal::PresetPicker { selected: 0 };
                return;
            }
            KeyCode::Char('k') => {
                state.modal = Modal::SearchAi(SearchAiModal::new(false));
                return;
            }
            _ => {}
        }
    }

    // Focused inline text inputs block single-character hotkeys (safe for IME typing)
    if state.tab == Tab::Live && state.live_focus == LiveFocus::Chatbox {
        handle_chatbox_key(state, key, client, tx);
        return;
    }
    if state.tab == Tab::Learning && state.dict_focused {
        match key.code {
            KeyCode::Esc => state.dict_focused = false,
            KeyCode::Enter => {
                let q = state.dict_input.value.trim().to_owned();
                if !q.is_empty() {
                    let req_id = state.begin_dict_lookup_request();
                    workspace::spawn_dict_lookup(req_id, q, client.clone(), tx.clone());
                }
                state.dict_focused = false;
            }
            _ => {
                edit_text_input(&mut state.dict_input, key);
            }
        }
        return;
    }
    if state.tab == Tab::Automations && state.auto_ai_focused {
        match key.code {
            KeyCode::Esc => state.auto_ai_focused = false,
            KeyCode::Enter => submit_automation_prompt(state, client, tx),
            _ => {
                edit_text_input(&mut state.auto_ai_input, key);
            }
        }
        return;
    }

    // Global navigation keys
    match key.code {
        KeyCode::Char('q') => return confirm_quit(state),
        KeyCode::Char('?') => {
            state.modal = Modal::Help { scroll: 0 };
            return;
        }
        KeyCode::Char('M') => return set_mouse_capture(state, !state.mouse_captured),
        KeyCode::Char(c @ '1'..='5') if !state.compact => {
            if let Some(tab) = Tab::from_number((c as u8) - b'0') {
                switch_tab(state, tab, client, tx);
            }
            return;
        }
        KeyCode::Char(c @ ('H' | 'L')) if !state.compact => {
            let len = Tab::ALL.len();
            let delta = if c == 'L' { 1 } else { len - 1 };
            switch_tab(
                state,
                Tab::ALL[(state.tab.index() + delta) % len],
                client,
                tx,
            );
            return;
        }
        _ => {}
    }

    if let Some(delta) = nav_step(&key) {
        handle_nav(state, delta, client, tx);
        return;
    }

    match state.tab {
        Tab::Live => handle_live_key(state, key, client, tx),
        Tab::Learning => handle_learning_key(state, key, client, tx),
        Tab::Automations => handle_automations_key(state, key, client, tx),
        Tab::Settings => handle_settings_key(state, key, client, tx),
        Tab::Diagnostics => handle_diagnostics_key(state, key, client, tx),
    }
}

fn switch_tab(
    state: &mut AppState,
    tab: Tab,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    if state.tab == Tab::Learning && tab != Tab::Learning {
        state.abort_learning_ai();
    }
    state.tab = tab;
    state.detail_focus = false;
    state.detail_scroll = 0;
    match tab {
        Tab::Settings | Tab::Diagnostics => {
            settings::spawn_settings_refresh(client.clone(), tx.clone())
        }
        Tab::Learning => workspace::spawn_learning_refresh(client.clone(), tx.clone()),
        Tab::Automations => workspace::spawn_automations_refresh(client.clone(), tx.clone()),
        Tab::Live => {}
    }
}

fn handle_chatbox_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let len = state.chatbox_history.len();
    match key.code {
        KeyCode::Esc => state.live_focus = LiveFocus::Subtitles,
        KeyCode::Enter => send_chatbox(state, client, tx),
        KeyCode::Up if len > 0 => {
            let pos = state
                .chatbox_history_pos
                .map_or(len - 1, |p| p.saturating_sub(1));
            state.chatbox_input.set(state.chatbox_history[pos].clone());
            state.chatbox_history_pos = Some(pos);
            trigger_chatbox_preview(state, client, tx);
        }
        KeyCode::Down if state.chatbox_history_pos.is_some() => {
            match state.chatbox_history_pos.map(|p| p + 1) {
                Some(next) if next < len => {
                    state.chatbox_input.set(state.chatbox_history[next].clone());
                    state.chatbox_history_pos = Some(next);
                }
                _ => {
                    state.chatbox_input.clear();
                    state.chatbox_history_pos = None;
                }
            }
            trigger_chatbox_preview(state, client, tx);
        }
        _ => {
            if edit_text_input(&mut state.chatbox_input, key) {
                trigger_chatbox_preview(state, client, tx);
            }
        }
    }
}

fn submit_automation_prompt(
    state: &mut AppState,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let prompt = state.auto_ai_input.value.trim().to_owned();
    state.auto_ai_input.clear();
    state.auto_ai_focused = false;
    if prompt.is_empty() {
        return;
    }
    state
        .auto_ai_messages
        .push(json!({ "role": "user", "content": prompt }));
    state.detail_scroll = u16::MAX;
    let body = json!({ "messages": state.auto_ai_messages });
    let c = client.clone();
    let t = tx.clone();
    tokio::spawn(async move {
        match c.post_json("/api/automations/ai/chat", &body).await {
            Ok(res) => {
                let reply = res
                    .get("reply")
                    .or_else(|| res.get("message"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| res.to_string());
                let _ = t.send(AsyncEvent::AutoAiReply(reply)).await;
            }
            Err(e) => {
                let _ = t.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

fn handle_live_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match key.code {
        KeyCode::Char(' ') => toggle_capture(state.capture_running, client.clone(), tx.clone()),
        KeyCode::Char('c') | KeyCode::Char('/') => state.live_focus = LiveFocus::Chatbox,
        KeyCode::Char('m') => {
            state.chatbox_send_mode = match state.chatbox_send_mode.as_str() {
                "bilingual" => "translation".into(),
                "translation" => "original".into(),
                _ => "bilingual".into(),
            };
            trigger_chatbox_preview(state, client, tx);
        }
        KeyCode::Char('[') if !state.compact => {
            state.show_sidebar = !state.show_sidebar;
            if !state.show_sidebar && state.live_focus == LiveFocus::Sidebar {
                state.live_focus = LiveFocus::Subtitles;
            }
        }
        KeyCode::Tab if state.show_sidebar && !state.compact => {
            state.live_focus = match state.live_focus {
                LiveFocus::Subtitles => LiveFocus::Sidebar,
                LiveFocus::Sidebar | LiveFocus::Chatbox => LiveFocus::Subtitles,
            };
        }
        KeyCode::Char('f') => {
            state.source_filter = state.source_filter.next();
            state.set_toast(format!("Filter: {}", state.source_filter.label()), false);
        }
        KeyCode::Enter if state.live_focus == LiveFocus::Sidebar => {
            if let Some(conv) = state.conversations.get(state.selected_conv_idx) {
                let id = Some(conv.id.clone());
                let req_id = state.begin_subtitles_request();
                let (c, t) = (client.clone(), tx.clone());
                tokio::spawn(fetch_conversation_subtitles(req_id, c, id, None, t));
                state.live_focus = LiveFocus::Subtitles;
            }
        }
        KeyCode::Char('r') => {
            let target = if state.live_focus == LiveFocus::Sidebar {
                state.conversations.get(state.selected_conv_idx)
            } else {
                let opened = state.opened_conv_id.as_deref();
                state
                    .conversations
                    .iter()
                    .find(|c| Some(c.id.as_str()) == opened)
            };
            if let Some(conv) = target {
                state.modal = Modal::TextPrompt {
                    title: "Rename conversation (empty resets)".into(),
                    masked: false,
                    input: TextInput::new(conv.title.clone()),
                    action: PromptAction::RenameConversation {
                        conversation_id: conv.id.clone(),
                    },
                };
            }
        }
        KeyCode::Char('y') => {
            if let Some(sub) = state.selected_subtitle() {
                let mut payload = sub.text.clone();
                for tr in &sub.translations {
                    payload.push('\n');
                    payload.push_str(&tr.text);
                }
                match copy_to_clipboard(&payload) {
                    Ok(()) => state.set_toast("Copied subtitle to clipboard", false),
                    Err(e) => state.set_toast(e, true),
                }
            }
        }
        KeyCode::Char('t') => {
            if let Some(id) = state.selected_subtitle().and_then(|s| s.id) {
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    match c
                        .post_json(&format!("/api/subtitles/{id}/translation"), &json!({}))
                        .await
                    {
                        Ok(_) => {
                            let _ = t
                                .send(AsyncEvent::Toast("Re-translation requested".into(), false))
                                .await;
                        }
                        Err(e) => {
                            let _ = t.send(AsyncEvent::Toast(e, true)).await;
                        }
                    }
                });
            }
        }
        KeyCode::Char('s') => {
            if let Some(sub) = state.selected_subtitle().cloned() {
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    let first_tr = sub.translations.first();
                    let body = json!({
                        "kind": "sentence",
                        "source_text": sub.text,
                        "working_text": sub.text,
                        "source_language": sub.language,
                        "source_translation": first_tr.map(|tr| tr.text.as_str()),
                        "source_translation_language": first_tr
                            .map(|tr| tr.target_language.as_str())
                            .filter(|s| !s.is_empty()),
                        "source_subtitle_ids": sub.id.into_iter().collect::<Vec<_>>(),
                    });
                    match c.post_json("/api/learning/items", &body).await {
                        Ok(_) => {
                            let _ = t
                                .send(AsyncEvent::Toast("Saved to Learning items".into(), false))
                                .await;
                        }
                        Err(e) => {
                            let _ = t.send(AsyncEvent::Toast(e, true)).await;
                        }
                    }
                });
            }
        }
        KeyCode::Char('n') => {
            let c = client.clone();
            let t = tx.clone();
            tokio::spawn(async move {
                match c.post_json("/api/conversations", &json!({})).await {
                    Ok(cat) => {
                        let _ = t.send(AsyncEvent::Catalog(cat)).await;
                        let _ = t
                            .send(AsyncEvent::Toast(
                                "Started a new conversation".into(),
                                false,
                            ))
                            .await;
                    }
                    Err(e) => {
                        let _ = t.send(AsyncEvent::Toast(e, true)).await;
                    }
                }
            });
        }
        _ => {}
    }
}

fn handle_learning_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match key.code {
        KeyCode::Tab => state.detail_focus = !state.detail_focus,
        KeyCode::Char('d') | KeyCode::Char('/') => state.dict_focused = true,
        KeyCode::Char('r') => workspace::spawn_learning_refresh(client.clone(), tx.clone()),
        KeyCode::Enter => {
            if let Some(id) = selected_learning_id(state) {
                state.abort_learning_ai();
                state.ai_stream_text.clear();
                state.detail_scroll = 0;
                let req_id = state.begin_learning_detail_request();
                workspace::spawn_load_learning_detail(req_id, id, client.clone(), tx.clone());
            }
        }
        KeyCode::Char('a') => {
            if let Some(id) = selected_learning_id(state) {
                let req_id = state.begin_learning_ai_request();
                state.ai_streaming = true;
                state.ai_stream_text.clear();
                state.detail_scroll = 0;
                state.learning_ai_abort = Some(workspace::spawn_learning_analysis_stream(
                    req_id,
                    id,
                    client.clone(),
                    tx.clone(),
                ));
            }
        }
        KeyCode::Char('e') => {
            if let Some(id) = selected_learning_id(state) {
                workspace::spawn_export_anki(id, client.clone(), tx.clone());
            }
        }
        _ => {}
    }
}

fn handle_automations_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let selected_id = selected_auto_id(state);
    match key.code {
        KeyCode::Tab => state.detail_focus = !state.detail_focus,
        KeyCode::Char('i') => state.auto_ai_focused = true,
        KeyCode::Char('p') => {
            let next = !state.automations_paused;
            let c = client.clone();
            let t = tx.clone();
            tokio::spawn(async move {
                match c
                    .put_json("/api/automations/paused", &json!({ "paused": next }))
                    .await
                {
                    Ok(_) => workspace::spawn_automations_refresh(c, t),
                    Err(e) => {
                        let _ = t.send(AsyncEvent::Toast(e, true)).await;
                    }
                }
            });
        }
        KeyCode::Char(' ') => {
            if let Some(id) = selected_id {
                let enabled = state
                    .automations
                    .get(state.selected_auto_idx)
                    .and_then(|r| r.get("enabled"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    match c
                        .patch_json(
                            &format!("/api/automations/{id}/enabled"),
                            &json!({ "enabled": !enabled }),
                        )
                        .await
                    {
                        Ok(_) => workspace::spawn_automations_refresh(c, t),
                        Err(e) => {
                            let _ = t.send(AsyncEvent::Toast(e, true)).await;
                        }
                    }
                });
            }
        }
        KeyCode::Char('r') | KeyCode::Char('t') => {
            if let Some(id) = selected_id {
                let is_test = key.code == KeyCode::Char('t');
                let suffix = if is_test { "test" } else { "run" };
                let req_id = state.begin_automation_runs_request();
                let c = client.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    match c
                        .post_json(&format!("/api/automations/{id}/{suffix}"), &json!({}))
                        .await
                    {
                        Ok(_) => {
                            let label = if is_test {
                                "Dry-run completed"
                            } else {
                                "Rule triggered"
                            };
                            let _ = t.send(AsyncEvent::Toast(label.into(), false)).await;
                            workspace::spawn_automation_runs(req_id, id, c, t);
                        }
                        Err(e) => {
                            let _ = t.send(AsyncEvent::Toast(e, true)).await;
                        }
                    }
                });
            }
        }
        _ => {}
    }
}

fn handle_settings_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let cats = SettingsCategory::ALL;
    let cur_cat = cats
        .iter()
        .position(|c| *c == state.settings_cat)
        .unwrap_or(0);
    match key.code {
        KeyCode::Left | KeyCode::Char('h') => {
            state.settings_cat = cats[cur_cat.saturating_sub(1)];
            state.settings_row = 0;
        }
        KeyCode::Right | KeyCode::Char('l') => {
            state.settings_cat = cats[(cur_cat + 1).min(cats.len() - 1)];
            state.settings_row = 0;
        }
        KeyCode::Enter => settings::trigger_setting_action(state, '\n', client, tx),
        KeyCode::Char(c @ (' ' | 'd' | 'x' | 'a' | 't')) => {
            settings::trigger_setting_action(state, c, client, tx);
        }
        KeyCode::Char('r') => settings::spawn_settings_refresh(client.clone(), tx.clone()),
        _ => {}
    }
}

fn handle_diagnostics_key(
    state: &mut AppState,
    key: KeyEvent,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    match key.code {
        KeyCode::Char('f') => {
            state.log_level_filter = match state.log_level_filter.as_str() {
                "ALL" => "INFO".into(),
                "INFO" => "WARN".into(),
                "WARN" => "ERROR".into(),
                _ => "ALL".into(),
            };
            state.log_scroll = 0;
        }
        KeyCode::Char('r') => settings::spawn_settings_refresh(client.clone(), tx.clone()),
        _ => {}
    }
}

fn move_live_selection(state: &mut AppState, delta: isize) {
    let filtered = state.filtered_subtitle_indices();
    if filtered.is_empty() {
        return;
    }
    let cur_pos = state
        .selected_subtitle_idx
        .and_then(|idx| filtered.iter().position(|&x| x == idx))
        .unwrap_or(filtered.len() - 1);
    let next_pos = step(cur_pos, filtered.len(), delta);
    state.selected_subtitle_idx = Some(filtered[next_pos]);
    state.follow_bottom = next_pos + 1 >= filtered.len();
}

fn toggle_capture(running: bool, client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        let path = if running {
            "/api/capture/stop"
        } else {
            "/api/capture/start"
        };
        match client.post_json(path, &json!({})).await {
            Ok(_) => {
                if let Ok(h) = client.get_json("/health").await {
                    let _ = tx.send(AsyncEvent::Health(h)).await;
                }
                let msg = if running {
                    "Capture stopped"
                } else {
                    "Capture started"
                };
                let _ = tx.send(AsyncEvent::Toast(msg.into(), false)).await;
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

/// Core binds language presets to a capture session, so applying one (re)starts capture.
fn apply_preset(
    client: CoreApiClient,
    preset_id: String,
    name: String,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        match client
            .post_json(
                "/api/capture/start",
                &json!({ "language_preset_id": preset_id }),
            )
            .await
        {
            Ok(_) => {
                if let Ok(h) = client.get_json("/health").await {
                    let _ = tx.send(AsyncEvent::Health(h)).await;
                }
                let _ = tx
                    .send(AsyncEvent::Toast(
                        format!("Preset {name} applied, capture running"),
                        false,
                    ))
                    .await;
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

fn chatbox_payload(state: &AppState, translation: Option<String>, origin: Option<Value>) -> Value {
    let message_format = state
        .settings
        .pointer("/osc/message_format")
        .and_then(Value::as_str)
        .unwrap_or("original_newline_translation");
    let overflow_policy = state
        .settings
        .pointer("/osc/overflow_policy")
        .and_then(Value::as_str)
        .unwrap_or("split");
    let target_lang = state
        .settings
        .pointer("/translation/microphone_targets/0/target_language")
        .and_then(Value::as_str);
    let effective_mode = if translation.is_none() && state.chatbox_send_mode != "original" {
        "original"
    } else {
        state.chatbox_send_mode.as_str()
    };
    json!({
        "original": state.chatbox_input.value,
        "translation": translation,
        "translation_origin": origin,
        "target_language": target_lang,
        "send_mode": effective_mode,
        "output_target": "both",
        "message_format": message_format,
        "overflow_policy": overflow_policy,
    })
}

fn trigger_chatbox_preview(
    state: &mut AppState,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) {
    let request_id = state.begin_chatbox_preview_request();
    if state.chatbox_input.value.trim().is_empty() {
        state.chatbox_preview = None;
        return;
    }
    let body = chatbox_payload(state, None, None);
    let c = client.clone();
    let t = tx.clone();
    let handle = tokio::spawn(async move {
        tokio::time::sleep(CHATBOX_PREVIEW_DEBOUNCE).await;
        let preview = c
            .post_json("/api/chatbox/preview", &body)
            .await
            .ok()
            .and_then(|v| v.get("text").and_then(Value::as_str).map(str::to_owned));
        let _ = t
            .send(AsyncEvent::ChatboxPreview {
                request_id,
                preview,
            })
            .await;
    })
    .abort_handle();
    state.chatbox_preview_abort = Some(handle);
}

fn send_chatbox(state: &mut AppState, client: &CoreApiClient, tx: &mpsc::Sender<AsyncEvent>) {
    let original = state.chatbox_input.value.trim().to_owned();
    if original.is_empty() {
        return;
    }
    let _ = state.begin_chatbox_preview_request();
    if state.chatbox_history.last() != Some(&original) {
        state.chatbox_history.push(original.clone());
        if state.chatbox_history.len() > CHATBOX_HISTORY_LIMIT {
            state.chatbox_history.remove(0);
        }
    }
    state.chatbox_history_pos = None;
    let want_translation = state.chatbox_send_mode != "original";
    let target_lang = state
        .settings
        .pointer("/translation/microphone_targets/0/target_language")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut body = chatbox_payload(state, None, None);
    let requested_mode = state.chatbox_send_mode.clone();
    state.chatbox_input.clear();
    state.chatbox_preview = None;
    state.live_focus = LiveFocus::Subtitles;
    let c = client.clone();
    let t = tx.clone();
    tokio::spawn(async move {
        if want_translation {
            match c
                .post_json(
                    "/api/translations/preview",
                    &json!({ "text": original, "target_language": target_lang }),
                )
                .await
            {
                Ok(tr) => {
                    if let Some(translated) = tr
                        .get("translation")
                        .or_else(|| tr.get("text"))
                        .and_then(Value::as_str)
                    {
                        body["translation"] = json!(translated);
                        body["send_mode"] = json!(requested_mode);
                        if let Some(provider) = tr.get("provider").and_then(Value::as_str) {
                            body["translation_origin"] = json!({
                                "provider": provider,
                                "model": tr.get("model").cloned().unwrap_or(Value::Null),
                            });
                        }
                    }
                }
                Err(e) => {
                    let _ = t
                        .send(AsyncEvent::Toast(
                            format!("Chatbox translation failed ({e}); sent original"),
                            true,
                        ))
                        .await;
                }
            }
        }
        match c.post_json("/api/chatbox/messages", &body).await {
            Ok(_) => {
                let _ = t
                    .send(AsyncEvent::Toast("Chatbox message sent".into(), false))
                    .await;
            }
            Err(e) => {
                let _ = t.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_tabs_and_modals_at_various_sizes() {
        use ratatui::backend::TestBackend;

        for (w, h, compact) in [
            (80, 24, false),
            (120, 40, false),
            (50, 12, true),
            (40, 10, false),
        ] {
            let mut state =
                AppState::new("STANDALONE".into(), "http://127.0.0.1:1".into(), compact);
            state.push_subtitle(SubtitleEntry::from_json(&json!({
                "id": 1,
                "source": "microphone",
                "text": "今日は新しいワールドに行きましょう",
                "created_at": "2026-12-30T12:00:00.000000Z",
                "translations": [{ "target_language": "zh-Hans", "text": "今天去新世界" }]
            })));
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            for tab in Tab::ALL {
                state.tab = tab;
                terminal.draw(|f| draw(f, &state)).unwrap();
            }
            for modal in [
                Modal::Help { scroll: 0 },
                Modal::SearchAi(SearchAiModal::new(true)),
                Modal::Confirm {
                    message: "Quit?".into(),
                    action: ConfirmAction::Quit,
                },
            ] {
                state.modal = modal;
                terminal.draw(|f| draw(f, &state)).unwrap();
            }
        }
    }

    #[test]
    fn step_clamps_and_jumps_to_edges() {
        assert_eq!(step(3, 10, -1), 2);
        assert_eq!(step(0, 10, -10), 0);
        assert_eq!(step(5, 10, isize::MAX), 9);
        assert_eq!(step(5, 10, isize::MIN), 0);
        assert_eq!(step(0, 0, 1), 0);
    }

    fn test_client() -> CoreApiClient {
        CoreApiClient::new(
            "http://127.0.0.1:1".into(),
            "ws://127.0.0.1:1/ws".into(),
            "tok".into(),
        )
        .unwrap()
    }

    #[test]
    fn stale_async_responses_are_dropped_and_learning_error_resets_streaming() {
        let mut state = AppState::new("STANDALONE".into(), "http://127.0.0.1:1".into(), false);
        let client = test_client();
        let (tx, _rx) = mpsc::channel(8);

        // Chatbox preview sequencing
        let req1 = state.begin_chatbox_preview_request();
        let req2 = state.begin_chatbox_preview_request();
        handle_async_event(
            &mut state,
            AsyncEvent::ChatboxPreview {
                request_id: req2,
                preview: Some("new".into()),
            },
            &client,
            &tx,
        );
        handle_async_event(
            &mut state,
            AsyncEvent::ChatboxPreview {
                request_id: req1,
                preview: Some("stale".into()),
            },
            &client,
            &tx,
        );
        assert_eq!(state.chatbox_preview.as_deref(), Some("new"));

        // Subtitles sequencing
        let sub_req1 = state.begin_subtitles_request();
        let sub_req2 = state.begin_subtitles_request();
        handle_async_event(
            &mut state,
            AsyncEvent::Subtitles {
                request_id: sub_req2,
                conv_id: Some("c2".into()),
                items: vec![],
                focus: None,
            },
            &client,
            &tx,
        );
        handle_async_event(
            &mut state,
            AsyncEvent::Subtitles {
                request_id: sub_req1,
                conv_id: Some("c1".into()),
                items: vec![],
                focus: None,
            },
            &client,
            &tx,
        );
        assert_eq!(state.opened_conv_id.as_deref(), Some("c2"));

        // Dict lookup sequencing
        let dict1 = state.begin_dict_lookup_request();
        let dict2 = state.begin_dict_lookup_request();
        handle_async_event(
            &mut state,
            AsyncEvent::DictResults {
                request_id: dict2,
                entries: vec![json!({"term": "new"})],
            },
            &client,
            &tx,
        );
        handle_async_event(
            &mut state,
            AsyncEvent::DictResults {
                request_id: dict1,
                entries: vec![json!({"term": "stale"})],
            },
            &client,
            &tx,
        );
        assert_eq!(state.dict_results.len(), 1);
        assert_eq!(state.dict_results[0]["term"], "new");

        // Learning detail sequencing
        let ld1 = state.begin_learning_detail_request();
        let ld2 = state.begin_learning_detail_request();
        handle_async_event(
            &mut state,
            AsyncEvent::LearningDetail {
                request_id: ld2,
                item: json!({"id": 2}),
            },
            &client,
            &tx,
        );
        handle_async_event(
            &mut state,
            AsyncEvent::LearningDetail {
                request_id: ld1,
                item: json!({"id": 1}),
            },
            &client,
            &tx,
        );
        assert_eq!(state.learning_detail.as_ref().unwrap()["id"], 2);

        // Automation runs sequencing
        let ar1 = state.begin_automation_runs_request();
        let ar2 = state.begin_automation_runs_request();
        handle_async_event(
            &mut state,
            AsyncEvent::AutomationRuns {
                request_id: ar2,
                runs: vec![json!({"status": "ok"})],
            },
            &client,
            &tx,
        );
        handle_async_event(
            &mut state,
            AsyncEvent::AutomationRuns {
                request_id: ar1,
                runs: vec![json!({"status": "stale"})],
            },
            &client,
            &tx,
        );
        assert_eq!(state.auto_runs[0]["status"], "ok");

        // Learning AI error resets ai_streaming = false (P0-2 stuck-state fix)
        let ai_req = state.begin_learning_ai_request();
        state.ai_streaming = true;
        handle_async_event(
            &mut state,
            AsyncEvent::LearningAiError {
                request_id: ai_req,
                error: "stream failed".into(),
            },
            &client,
            &tx,
        );
        assert!(!state.ai_streaming);
        assert!(state.toast.as_ref().is_some_and(|t| t.is_error));
    }

    #[test]
    fn ruby_annotated_clears_pending_on_success_and_failure() {
        let mut state = AppState::new("STANDALONE".into(), "http://127.0.0.1:1".into(), false);
        let client = test_client();
        let (tx, _rx) = mpsc::channel(8);

        let epoch = state.ruby_epoch;
        state.ruby_pending.insert("漢字".into());
        state.ruby_pending.insert("hello".into());
        handle_async_event(
            &mut state,
            AsyncEvent::RubyAnnotated {
                epoch,
                requested: vec!["漢字".into(), "hello".into()],
                results: Some(vec![
                    ("漢字".into(), Some("漢字(かんじ)".into())),
                    ("hello".into(), None),
                ]),
            },
            &client,
            &tx,
        );
        assert!(state.ruby_pending.is_empty());
        assert_eq!(
            state.ruby_cache.get("漢字"),
            Some(&Some("漢字(かんじ)".into()))
        );
        assert_eq!(state.ruby_cache.get("hello"), Some(&None));

        // Failure removes from ruby_pending without writing to ruby_cache.
        state.ruby_pending.insert("失敗".into());
        handle_async_event(
            &mut state,
            AsyncEvent::RubyAnnotated {
                epoch,
                requested: vec!["失敗".into()],
                results: None,
            },
            &client,
            &tx,
        );
        assert!(state.ruby_pending.is_empty());
        assert!(!state.ruby_cache.contains_key("失敗"));
    }

    #[tokio::test]
    async fn abort_handles_cancel_in_flight_tasks_on_modal_close_and_debounce() {
        let mut state = AppState::new("STANDALONE".into(), "http://127.0.0.1:1".into(), false);
        let client = test_client();
        let (tx, _rx) = mpsc::channel(8);

        // Closing SearchAi modal aborts the active Command AI task.
        let mut modal = SearchAiModal::new(true);
        modal.streaming = true;
        state.modal = Modal::SearchAi(modal);
        let handle = tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let abort = handle.abort_handle();
        state.command_ai_abort = Some(abort);

        handle_modal_key(
            &mut state,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &client,
            &tx,
        );
        assert!(matches!(state.modal, Modal::None));
        assert!(state.command_ai_abort.is_none());
        assert!(handle.await.unwrap_err().is_cancelled());

        // Rapid chatbox preview triggers abort the prior debounced task.
        state.chatbox_input.set("a");
        trigger_chatbox_preview(&mut state, &client, &tx);
        let first_abort = state.chatbox_preview_abort.as_ref().unwrap().clone();
        state.chatbox_input.set("ab");
        trigger_chatbox_preview(&mut state, &client, &tx);
        tokio::task::yield_now().await;
        assert!(first_abort.is_finished());
        if let Some(h) = state.chatbox_preview_abort.take() {
            h.abort();
        }
    }

    #[test]
    fn help_modal_scroll_uses_cached_terminal_size_and_panic_hook_is_idempotent() {
        install_panic_restore_hook();
        install_panic_restore_hook();

        let mut state = AppState::new("STANDALONE".into(), "http://127.0.0.1:1".into(), false);
        let client = test_client();
        let (tx, _rx) = mpsc::channel(8);

        handle_terminal_event(&mut state, Event::Resize(80, 12), &client, &tx);
        assert_eq!(state.terminal_size.get(), (80, 12));

        state.modal = Modal::Help { scroll: 0 };
        handle_modal_key(
            &mut state,
            KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
            &client,
            &tx,
        );
        assert!(matches!(state.modal, Modal::Help { scroll: 1 }));
    }
}
