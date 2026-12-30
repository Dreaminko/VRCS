//! Modals: Help, Language Presets, Ctrl+K Global Search & Command AI, prompts, confirm, picker.

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, ListState, Paragraph, Wrap};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::session::CoreApiClient;

use super::live::{GLOBAL_KEYS, block, tab_keys};
use super::state::{
    AppState, Modal, PickerOption, PromptAction, SearchAiModal, SubtitleEntry, Tab,
};
use super::text::{render_input, truncate_width};
use super::theme::theme;
use super::{AsyncEvent, centered_rect};

/// Help content generated from the same key tables as the footer.
pub fn help_lines() -> Vec<Line<'static>> {
    let t = theme();
    let mut lines = Vec::new();
    let mut section = |title: &'static str, keys: &[(&'static str, &'static str)]| {
        lines.push(Line::from(Span::styled(title, t.bold(t.warn))));
        for (key, desc) in keys {
            lines.push(Line::from(vec![
                Span::styled(format!("  {key:<18}"), t.bold(t.accent)),
                Span::raw(*desc),
            ]));
        }
        lines.push(Line::from(""));
    };
    section("Global", GLOBAL_KEYS);
    section("Live [1]", tab_keys(Tab::Live));
    section("Learning [2]", tab_keys(Tab::Learning));
    section("Automations [3]", tab_keys(Tab::Automations));
    section("Settings [4]", tab_keys(Tab::Settings));
    section("Diagnostics [5]", tab_keys(Tab::Diagnostics));
    lines.push(Line::from(Span::styled(
        "Text inputs: Ctrl+A/E home/end · Ctrl+W delete word · Ctrl+U clear",
        t.fg(t.muted),
    )));
    lines
}

fn list_popup(
    frame: &mut Frame,
    title: String,
    items: Vec<ListItem<'_>>,
    selected: usize,
    width: u16,
) {
    let height = (items.len() as u16 + 2).clamp(5, 18);
    let popup = centered_rect(frame.area(), width, height);
    frame.render_widget(Clear, popup);
    let mut ls = ListState::default();
    if !items.is_empty() {
        ls.select(Some(selected.min(items.len() - 1)));
    }
    let list = List::new(items)
        .block(block(title, true))
        .highlight_style(theme().selection)
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, popup, &mut ls);
}

fn current_marker(current: bool) -> &'static str {
    if current { theme().glyphs.dot_on } else { " " }
}

pub fn render_modals(frame: &mut Frame, state: &AppState) {
    let t = theme();
    let area = frame.area();
    match &state.modal {
        Modal::None => {}
        Modal::Help { scroll } => {
            let lines = help_lines();
            let popup = centered_rect(area, 76, lines.len() as u16 + 2);
            frame.render_widget(Clear, popup);
            frame.render_widget(
                Paragraph::new(lines)
                    .block(block(" Keybindings (j/k scroll · Esc close) ", true))
                    .scroll((*scroll, 0)),
                popup,
            );
        }
        Modal::PresetPicker { selected } => {
            let presets = state.presets();
            let items: Vec<ListItem> = presets
                .iter()
                .enumerate()
                .map(|(idx, (_, name))| {
                    let current = state.active_preset_name.as_deref() == Some(name.as_str());
                    ListItem::new(format!("{} {}. {name}", current_marker(current), idx + 1))
                })
                .collect();
            if items.is_empty() {
                let popup = centered_rect(area, 48, 5);
                frame.render_widget(Clear, popup);
                frame.render_widget(
                    Paragraph::new("No language presets configured.")
                        .block(block(" Language Presets ", true)),
                    popup,
                );
            } else {
                let title = " Presets (Enter/1-9 apply & start capture · Esc) ".to_owned();
                list_popup(frame, title, items, *selected, 56);
            }
        }
        Modal::SearchAi(modal) => render_search_ai(frame, state, modal),
        Modal::TextPrompt {
            title,
            masked,
            input,
            ..
        } => {
            let popup = centered_rect(area, 64, 3);
            frame.render_widget(Clear, popup);
            let b = block(format!(" {title} (Enter save · Esc cancel) "), true);
            let inner = b.inner(popup);
            frame.render_widget(b, popup);
            render_input(frame, inner, Span::raw(""), input, *masked, true);
        }
        Modal::Confirm { message, .. } => {
            let popup = centered_rect(area, 60, 5);
            frame.render_widget(Clear, popup);
            let lines = vec![
                Line::from(message.as_str()),
                Line::from(vec![
                    Span::styled("y/Enter", t.bold(t.error)),
                    Span::styled(" confirm   ", t.fg(t.muted)),
                    Span::styled("n/Esc", t.bold(t.accent)),
                    Span::styled(" cancel", t.fg(t.muted)),
                ]),
            ];
            frame.render_widget(
                Paragraph::new(lines)
                    .wrap(Wrap { trim: true })
                    .block(block(" Confirm ", true).border_style(t.fg(t.warn))),
                popup,
            );
        }
        Modal::Picker {
            title,
            options,
            selected,
        } => {
            let items = options
                .iter()
                .map(|o: &PickerOption| {
                    ListItem::new(format!("{} {}", current_marker(o.current), o.label))
                })
                .collect();
            list_popup(
                frame,
                format!(" {title} (Enter apply · Esc) "),
                items,
                *selected,
                64,
            );
        }
    }
}

fn render_search_ai(frame: &mut Frame, state: &AppState, modal: &SearchAiModal) {
    let t = theme();
    let popup = centered_rect(frame.area(), 84, 22);
    frame.render_widget(Clear, popup);
    let mode_label = if modal.ai_mode {
        "Command AI"
    } else {
        "Subtitle Search"
    };
    let outer = block(format!(" Ctrl+K · {mode_label} (Tab switch) "), true);
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(4),
            Constraint::Length(1),
        ])
        .split(inner);

    let prefix = if modal.ai_mode { "AI> " } else { "Search> " };
    render_input(
        frame,
        Rect {
            height: 1,
            ..chunks[0]
        },
        Span::styled(prefix, t.bold(t.accent)),
        &modal.input,
        false,
        true,
    );

    let footer = if modal.ai_mode {
        render_ai_body(frame, chunks[1], modal);
        "Enter plan · Ctrl+Y execute · Tab search · Esc close"
    } else {
        render_hits(frame, chunks[1], state, modal);
        "Enter search / jump to selected · ↑/↓ select · Tab AI · Esc close"
    };
    frame.render_widget(
        Paragraph::new(Span::styled(footer, t.fg(t.muted))),
        chunks[2],
    );
}

fn render_ai_body(frame: &mut Frame, area: Rect, modal: &SearchAiModal) {
    let t = theme();
    let mut lines = Vec::new();
    if modal.streaming {
        let stage = if modal.ai_stage.is_empty() {
            "Planning..."
        } else {
            &modal.ai_stage
        };
        lines.push(Line::from(Span::styled(format!("… {stage}"), t.fg(t.warn))));
    }
    if let Some(err) = &modal.error {
        lines.push(Line::from(Span::styled(
            format!("Error: {err}"),
            t.fg(t.error),
        )));
    }
    if !modal.ai_reply.is_empty() {
        lines.extend(modal.ai_reply.lines().map(|l| Line::from(l.to_owned())));
    }
    if let Some(action) = modal
        .ai_plan
        .as_ref()
        .and_then(|plan| plan.get("action"))
        .filter(|v| !v.is_null())
    {
        let summary = action
            .get("summary")
            .or_else(|| action.get("description"))
            .or_else(|| action.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("action");
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("Planned: {summary} — Ctrl+Y to execute"),
            t.bold(t.ok),
        )));
        if let Some(params) = action.get("params").filter(|p| !p.is_null()) {
            let pretty = serde_json::to_string_pretty(params).unwrap_or_default();
            lines.extend(
                pretty
                    .lines()
                    .map(|l| Line::from(Span::styled(format!("  {l}"), t.fg(t.muted)))),
            );
        }
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn render_hits(frame: &mut Frame, area: Rect, state: &AppState, modal: &SearchAiModal) {
    let t = theme();
    let max_w = area.width.saturating_sub(24) as usize;
    let items: Vec<ListItem> = modal
        .hits
        .iter()
        .map(|hit| {
            let sub = SubtitleEntry::from_json(hit.get("subtitle").unwrap_or(&Value::Null));
            let matched = hit
                .get("matched_text")
                .and_then(Value::as_str)
                .unwrap_or(&sub.text);
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{} ", sub.local_time(state.utc_offset_secs)),
                    t.fg(t.muted),
                ),
                Span::styled(
                    format!("{:<8} ", truncate_width(&sub.source, 8)),
                    Style::new().fg(t.source_color(&sub.source)),
                ),
                Span::raw(truncate_width(matched, max_w)),
            ]))
        })
        .collect();
    if items.is_empty() {
        let msg = if modal.last_query.is_empty() {
            "Type a query and press Enter."
        } else {
            "No matches."
        };
        frame.render_widget(Paragraph::new(Span::styled(msg, t.fg(t.muted))), area);
        return;
    }
    let mut ls = ListState::default();
    ls.select(Some(modal.selected.min(items.len() - 1)));
    let list = List::new(items)
        .highlight_style(t.selection)
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, area, &mut ls);
}

pub fn submit_search_or_ai(
    request_id: u64,
    modal: &mut SearchAiModal,
    client: &CoreApiClient,
    tx: &mpsc::Sender<AsyncEvent>,
) -> Option<tokio::task::AbortHandle> {
    let query = modal.input.value.trim().to_owned();
    if query.is_empty() {
        return None;
    }
    if modal.ai_mode {
        modal.streaming = true;
        modal.ai_reply.clear();
        modal.ai_plan = None;
        modal.error = None;
        modal.ai_stage = "Connecting...".into();
        let c = client.clone();
        let t = tx.clone();
        let handle = tokio::spawn(async move {
            let (sse_tx, mut sse_rx) = mpsc::channel(32);
            let req = json!({ "query": query });
            let c_stream = c.clone();
            let stream_task = tokio::spawn(async move {
                c_stream
                    .post_sse("/api/search/ai/plan/stream", &req, sse_tx)
                    .await
            });
            let _inner_abort = super::AbortOnDrop(stream_task.abort_handle());
            let mut errored = false;
            while let Some(item) = sse_rx.recv().await {
                match item {
                    Ok(msg) => {
                        let _ = t
                            .send(AsyncEvent::CommandAiSse {
                                request_id,
                                event: msg.event,
                                data: msg.data,
                            })
                            .await;
                    }
                    Err(e) => {
                        errored = true;
                        let _ = t
                            .send(AsyncEvent::CommandAiError {
                                request_id,
                                error: e,
                            })
                            .await;
                        break;
                    }
                }
            }
            if !errored {
                match stream_task.await {
                    Ok(Err(e)) => {
                        let _ = t
                            .send(AsyncEvent::CommandAiError {
                                request_id,
                                error: e,
                            })
                            .await;
                    }
                    Ok(Ok(())) | Err(_) => {
                        let _ = t.send(AsyncEvent::CommandAiDone { request_id }).await;
                    }
                }
            }
        })
        .abort_handle();
        Some(handle)
    } else {
        modal.last_query = query.clone();
        let c = client.clone();
        let t = tx.clone();
        let handle = tokio::spawn(async move {
            let encoded = url_encode(&query);
            match c
                .get_json(&format!("/api/subtitles/search?q={encoded}&limit=30"))
                .await
            {
                Ok(page) => {
                    let hits = page
                        .get("items")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let _ = t.send(AsyncEvent::SearchHits { request_id, hits }).await;
                }
                Err(e) => {
                    let _ = t.send(AsyncEvent::Toast(e, true)).await;
                }
            }
        })
        .abort_handle();
        Some(handle)
    }
}

pub fn execute_ai_plan(plan: Value, client: CoreApiClient, tx: mpsc::Sender<AsyncEvent>) {
    tokio::spawn(async move {
        let Some(action) = plan.get("action").filter(|v| !v.is_null()) else {
            return;
        };
        let body = json!({
            "kind": action.get("kind").cloned().unwrap_or(Value::Null),
            "params": action.get("params").cloned().unwrap_or_else(|| json!({})),
        });
        match client.post_json("/api/search/ai/execute", &body).await {
            Ok(_) => {
                let _ = tx
                    .send(AsyncEvent::Toast("AI command executed".into(), false))
                    .await;
                if let Ok(s) = client.get_json("/api/settings").await {
                    let _ = tx.send(AsyncEvent::Settings(s)).await;
                }
            }
            Err(e) => {
                let _ = tx.send(AsyncEvent::Toast(e, true)).await;
            }
        }
    });
}

pub fn submit_text_prompt(
    action: PromptAction,
    value: String,
    client: CoreApiClient,
    tx: mpsc::Sender<AsyncEvent>,
) {
    tokio::spawn(async move {
        match action {
            PromptAction::SaveProfileCredential { profile_id } => {
                let trimmed = value.trim();
                let res = if trimmed.is_empty() {
                    client
                        .delete_json(&format!("/api/profile/{profile_id}/credential"))
                        .await
                } else {
                    client
                        .put_json(
                            &format!("/api/profile/{profile_id}/credential"),
                            &json!({ "api_key": trimmed }),
                        )
                        .await
                };
                match res {
                    Ok(_) => {
                        let msg = if trimmed.is_empty() {
                            "Cleared credential from OS Keyring"
                        } else {
                            "Saved credential to OS Keyring"
                        };
                        let _ = tx.send(AsyncEvent::Toast(msg.into(), false)).await;
                        super::settings::spawn_settings_refresh(client, tx);
                    }
                    Err(e) => {
                        let _ = tx.send(AsyncEvent::Toast(e, true)).await;
                    }
                }
            }
            PromptAction::SaveServiceToken { path, label } => {
                let trimmed = value.trim();
                let res = if trimmed.is_empty() {
                    client.delete_json(path).await
                } else {
                    client.put_json(path, &json!({ "token": trimmed })).await
                };
                match res {
                    Ok(_) => {
                        let msg = if trimmed.is_empty() {
                            format!("Cleared {label} token from OS Keyring")
                        } else {
                            format!("Saved {label} token to OS Keyring")
                        };
                        let _ = tx.send(AsyncEvent::Toast(msg, false)).await;
                        super::settings::spawn_settings_refresh(client, tx);
                    }
                    Err(e) => {
                        let _ = tx.send(AsyncEvent::Toast(e, true)).await;
                    }
                }
            }
            PromptAction::RenameConversation { conversation_id } => {
                let res = client
                    .patch_json(
                        &format!("/api/conversations/{conversation_id}"),
                        &json!({ "custom_title": value.trim() }),
                    )
                    .await;
                match res {
                    Ok(_) => {
                        let _ = tx
                            .send(AsyncEvent::Toast("Conversation renamed".into(), false))
                            .await;
                    }
                    Err(e) => {
                        let _ = tx.send(AsyncEvent::Toast(e, true)).await;
                    }
                }
            }
        }
    });
}

pub fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
