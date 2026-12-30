//! [2] Learning & Dictionary view and [3] Automations view.

use std::cell::Cell;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, ListState, Paragraph, Wrap};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::session::CoreApiClient;

use super::AsyncEvent;
use super::live::{block, render_scrollbar};
use super::modals::url_encode;
use super::state::AppState;
use super::text::{render_input, truncate_width};
use super::theme::theme;

/// Renders wrapped, vertically scrollable text and records the max scroll for key handling.
fn render_scrollable(
    frame: &mut Frame,
    area: Rect,
    title: &'static str,
    focused: bool,
    lines: Vec<Line<'_>>,
    scroll: u16,
    max_scroll: &Cell<u16>,
) {
    let b = block(title, focused);
    let inner = b.inner(area);
    frame.render_widget(b, area);
    let para = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total = para.line_count(inner.width);
    let visible = inner.height as usize;
    let max = total.saturating_sub(visible).min(u16::MAX as usize) as u16;
    max_scroll.set(max);
    let offset = scroll.min(max);
    frame.render_widget(para.scroll((offset, 0)), inner);
    render_scrollbar(frame, area, total, visible, offset as usize);
}

fn render_list_or_empty(
    frame: &mut Frame,
    area: Rect,
    title: String,
    focused: bool,
    items: Vec<ListItem<'_>>,
    selected: usize,
    empty_msg: &'static str,
) {
    let t = theme();
    if items.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(empty_msg, t.fg(t.muted)))
                .wrap(Wrap { trim: true })
                .block(block(title, focused)),
            area,
        );
        return;
    }
    let mut ls = ListState::default();
    ls.select(Some(selected.min(items.len() - 1)));
    let list = List::new(items)
        .block(block(title, focused))
        .highlight_style(t.selection)
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, area, &mut ls);
}

pub fn render_learning_tab(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(area);

    let anki_ok = state
        .anki_status
        .get("available")
        .or_else(|| state.anki_status.get("connected"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let dict_title = format!(
        " Yomitan Dictionary [d] · Anki: {} ",
        if anki_ok { "Connected" } else { "Offline" }
    );
    let dict_block = block(dict_title, state.dict_focused);
    let dict_inner = dict_block.inner(vert[0]);
    frame.render_widget(dict_block, vert[0]);
    if state.dict_focused || !state.dict_input.is_empty() {
        render_input(
            frame,
            dict_inner,
            Span::raw(""),
            &state.dict_input,
            false,
            state.dict_focused,
        );
    } else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "Press 'd' to search imported Yomitan dictionaries...",
                t.fg(t.muted),
            )),
            dict_inner,
        );
    }

    let horiz = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(vert[1]);

    let max_w = horiz[0].width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = state
        .learning_items
        .iter()
        .map(|item| {
            let text = item
                .get("working_text")
                .or_else(|| item.get("source_text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or("item");
            ListItem::new(truncate_width(&format!("[{kind}] {text}"), max_w))
        })
        .collect();
    render_list_or_empty(
        frame,
        horiz[0],
        format!(" Learning Items ({}) ", state.learning_items.len()),
        !state.dict_focused && !state.detail_focus,
        items,
        state.selected_learning_idx,
        "No learning items yet. Press 's' on a subtitle in Live to save one.",
    );

    let mut lines: Vec<Line> = Vec::new();
    if !state.dict_results.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("Dictionary Matches ({}):", state.dict_results.len()),
            t.bold(t.warn),
        )));
        for entry in state.dict_results.iter().take(12) {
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
            let gloss = entry
                .get("definition")
                .or_else(|| entry.get("glossary"))
                .and_then(|g| {
                    g.as_str().map(str::to_owned).or_else(|| {
                        g.as_array().map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join("; ")
                        })
                    })
                })
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{} {term}{reading}: ", t.glyphs.bullet),
                    t.bold(t.accent),
                ),
                Span::raw(gloss),
            ]));
        }
        lines.push(Line::from(""));
    }

    if let Some(item) = &state.learning_detail {
        let text = item
            .get("working_text")
            .or_else(|| item.get("source_text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        lines.push(Line::from(Span::styled("Selected item:", t.bold(t.ok))));
        lines.push(Line::from(text));
        if let Some(tr) = item.get("translation").and_then(Value::as_str)
            && !tr.is_empty()
        {
            lines.push(Line::from(Span::styled(
                format!("{} {tr}", t.glyphs.arrow),
                t.fg(t.translation),
            )));
        }
        if state.ai_stream_text.is_empty()
            && let Some(summary) = item.pointer("/analysis/summary").and_then(Value::as_str)
        {
            lines.push(Line::from(""));
            lines.extend(summary.lines().map(|l| Line::from(l.to_owned())));
        }
    }

    if state.ai_streaming || !state.ai_stream_text.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            if state.ai_streaming {
                "AI Analysis (streaming…):"
            } else {
                "AI Analysis:"
            },
            t.bold(t.special),
        )));
        lines.extend(
            state
                .ai_stream_text
                .lines()
                .map(|l| Line::from(l.to_owned())),
        );
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "Select a learning item (Enter) or search the dictionary ('d').",
            t.fg(t.muted),
        )));
    }

    render_scrollable(
        frame,
        horiz[1],
        " Dictionary / Breakdown / AI (Tab to scroll) ",
        state.detail_focus,
        lines,
        state.detail_scroll,
        &state.detail_max_scroll,
    );
}

pub fn render_automations_tab(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let horiz = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);

    let max_w = horiz[0].width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = state
        .automations
        .iter()
        .map(|rule| {
            let name = rule
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("unnamed");
            let enabled = rule
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (mark, style) = if enabled {
                (t.glyphs.dot_on, t.fg(t.ok))
            } else {
                (t.glyphs.dot_off, t.fg(t.muted))
            };
            ListItem::new(Span::styled(
                truncate_width(&format!("{mark} {name}"), max_w),
                style,
            ))
        })
        .collect();
    let title = format!(
        " Automations ({}) · {} ",
        state.automations.len(),
        if state.automations_paused {
            "PAUSED"
        } else {
            "ACTIVE"
        }
    );
    render_list_or_empty(
        frame,
        horiz[0],
        title,
        !state.auto_ai_focused && !state.detail_focus,
        items,
        state.selected_auto_idx,
        "No automation rules. Press 'i' to ask the AI to create one.",
    );

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(45),
            Constraint::Min(5),
            Constraint::Length(3),
        ])
        .split(horiz[1]);

    let mut run_lines = Vec::new();
    if let Some(rule) = state.automations.get(state.selected_auto_idx) {
        let desc = rule
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !desc.is_empty() {
            run_lines.push(Line::from(Span::styled(desc, t.fg(t.accent))));
        }
        let trigger = rule
            .pointer("/trigger/type")
            .and_then(Value::as_str)
            .unwrap_or("-");
        run_lines.push(Line::from(format!("Trigger: {trigger}")));
        run_lines.push(Line::from(""));
    }
    run_lines.push(Line::from(Span::styled(
        format!("Recent Runs ({}):", state.auto_runs.len()),
        t.fg(t.warn),
    )));
    for run in state.auto_runs.iter().take(10) {
        let status = run.get("status").and_then(Value::as_str).unwrap_or("-");
        let ts = run.get("started_at").and_then(Value::as_str).unwrap_or("-");
        let color = if status == "failed" || status == "error" {
            t.error
        } else {
            t.muted
        };
        run_lines.push(Line::from(vec![
            Span::styled(format!("{} [{status}] ", t.glyphs.bullet), t.fg(color)),
            Span::raw(ts),
        ]));
    }
    frame.render_widget(
        Paragraph::new(run_lines)
            .wrap(Wrap { trim: false })
            .block(block(" Rule Details & Runs ", false)),
        right[0],
    );

    let mut chat: Vec<Line> = Vec::new();
    for msg in &state.auto_ai_messages {
        let assistant = msg.get("role").and_then(Value::as_str) == Some("assistant");
        let (who, style) = if assistant {
            ("AI", t.bold(t.special))
        } else {
            ("You", t.bold(t.accent))
        };
        chat.push(Line::from(Span::styled(format!("{who}:"), style)));
        let content = msg.get("content").and_then(Value::as_str).unwrap_or("");
        chat.extend(content.lines().map(|l| Line::from(format!("  {l}"))));
    }
    if chat.is_empty() {
        chat.push(Line::from(Span::styled(
            "Press 'i' to ask AI to build or explain an automation rule.",
            t.fg(t.muted),
        )));
    }
    render_scrollable(
        frame,
        right[1],
        " Automation AI Assistant (Tab to scroll) ",
        state.detail_focus,
        chat,
        state.detail_scroll,
        &state.detail_max_scroll,
    );

    let prompt_block = block(" Prompt [i] ", state.auto_ai_focused);
    let prompt_inner = prompt_block.inner(right[2]);
    frame.render_widget(prompt_block, right[2]);
    if state.auto_ai_focused {
        render_input(
            frame,
            prompt_inner,
            Span::raw(""),
            &state.auto_ai_input,
            false,
            true,
        );
    }
}

pub fn spawn_learning_refresh(client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        if let Ok(v) = client.get_json("/api/learning/items?limit=100").await
            && let Some(arr) = v.as_array()
        {
            let _ = tx.send(AsyncEvent::LearningItems(arr.clone())).await;
        }
        if let Ok(v) = client.get_json("/api/anki/status").await {
            let _ = tx.send(AsyncEvent::AnkiStatus(v)).await;
        }
    });
}

pub fn spawn_dict_lookup(
    request_id: u64,
    query: String,
    client: CoreApiClient,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        let q = url_encode(&query);
        match client.get_json(&format!("/api/dictionary?q={q}")).await {
            Ok(v) => {
                let entries = v
                    .get("entries")
                    .and_then(Value::as_array)
                    .or_else(|| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let _ = tx
                    .send(AsyncEvent::DictResults {
                        request_id,
                        entries,
                    })
                    .await;
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

pub fn spawn_load_learning_detail(
    request_id: u64,
    id: i64,
    client: CoreApiClient,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        match client.get_json(&format!("/api/learning/items/{id}")).await {
            Ok(item) => {
                let _ = tx
                    .send(AsyncEvent::LearningDetail { request_id, item })
                    .await;
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

pub fn spawn_learning_analysis_stream(
    request_id: u64,
    id: i64,
    client: CoreApiClient,
    tx: mpsc::Sender<AsyncEvent>,
) -> tokio::task::AbortHandle {
    tokio::spawn(async move {
        let (sse_tx, mut sse_rx) = mpsc::channel(32);
        let c = client.clone();
        let body = json!({
            "task_type": "sentence_analysis",
            "explanation_language": super::text::system_language_tag(),
            "level": "intermediate",
        });
        let path = format!("/api/learning/items/{id}/analysis/stream");
        let task = tokio::spawn(async move { c.post_sse(&path, &body, sse_tx).await });
        let _inner_abort = super::AbortOnDrop(task.abort_handle());
        let mut errored = false;
        while let Some(item) = sse_rx.recv().await {
            match item {
                Ok(msg) => {
                    let _ = tx
                        .send(AsyncEvent::LearningAiSse {
                            request_id,
                            event: msg.event,
                            data: msg.data,
                        })
                        .await;
                }
                Err(e) => {
                    errored = true;
                    let _ = tx
                        .send(AsyncEvent::LearningAiError {
                            request_id,
                            error: e,
                        })
                        .await;
                    break;
                }
            }
        }
        if !errored {
            match task.await {
                Ok(Err(e)) => {
                    let _ = tx
                        .send(AsyncEvent::LearningAiError {
                            request_id,
                            error: e,
                        })
                        .await;
                }
                Ok(Ok(())) | Err(_) => {
                    let _ = tx.send(AsyncEvent::LearningAiDone { request_id }).await;
                }
            }
        }
    })
    .abort_handle()
}

pub fn spawn_export_anki(id: i64, client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        match client
            .post_json(&format!("/api/learning/items/{id}/export"), &json!({}))
            .await
        {
            Ok(_) => {
                let _ = tx
                    .send(AsyncEvent::Toast("Exported card to Anki".into(), false))
                    .await;
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

pub fn spawn_automations_refresh(client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        if let Ok(v) = client.get_json("/api/automations").await {
            let paused = v.get("paused").and_then(Value::as_bool).unwrap_or(false);
            let rules = v
                .get("automations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let _ = tx.send(AsyncEvent::Automations { rules, paused }).await;
        }
    });
}

pub fn spawn_automation_runs(
    request_id: u64,
    id: String,
    client: CoreApiClient,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        if let Ok(v) = client
            .get_json(&format!("/api/automations/{id}/runs?limit=20"))
            .await
        {
            let runs = v
                .get("runs")
                .and_then(Value::as_array)
                .or_else(|| v.as_array())
                .cloned()
                .unwrap_or_default();
            let _ = tx
                .send(AsyncEvent::AutomationRuns { request_id, runs })
                .await;
        }
    });
}
