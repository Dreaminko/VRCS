//! Global TUI chrome (top status bar, tabs, footer) and [1] Live view + --compact mode.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, List, ListItem, ListState, Paragraph, Scrollbar, ScrollbarOrientation,
    ScrollbarState, Tabs,
};

use super::state::{AppState, LiveFocus, Tab};
use super::text::{fit_spans, render_input, render_meter, truncate_width, wrap_text};
use super::theme::theme;

/// VRChat Chatbox hard limit (characters).
pub const CHATBOX_LIMIT: usize = 144;

/// Shared by the help popup and the footer hints so labels never drift from behavior.
pub const GLOBAL_KEYS: &[(&str, &str)] = &[
    ("1-5 H/L", "Switch / prev / next tab"),
    ("Ctrl+K", "Subtitle search & Command AI"),
    ("Ctrl+P", "Language preset (starts capture)"),
    (
        "M",
        "Toggle mouse capture (default off: native text selection)",
    ),
    ("j/k PgUp/PgDn g/G", "Move / page / top / bottom"),
    ("?", "Help"),
    ("q Ctrl+C", "Quit"),
];

pub fn tab_keys(tab: Tab) -> &'static [(&'static str, &'static str)] {
    match tab {
        Tab::Live => &[
            ("Space", "Rec"),
            ("c", "Chatbox"),
            ("m", "Send mode"),
            ("f", "Filter"),
            ("y", "Copy"),
            ("t", "Retranslate"),
            ("s", "Save"),
            ("n", "New conv"),
            ("Tab", "Sidebar focus"),
            ("[", "Sidebar"),
            ("r", "Rename conv"),
        ],
        Tab::Learning => &[
            ("d", "Dict"),
            ("Enter", "Detail"),
            ("a", "AI analysis"),
            ("e", "Anki export"),
            ("Tab", "Scroll detail"),
            ("r", "Refresh"),
        ],
        Tab::Automations => &[
            ("Space", "Toggle"),
            ("p", "Pause all"),
            ("r", "Run now"),
            ("t", "Dry-run"),
            ("i", "AI chat"),
            ("Tab", "Scroll chat"),
        ],
        Tab::Settings => &[
            ("h/l", "Category"),
            ("Enter", "Choose/edit"),
            ("Space", "Quick toggle"),
            ("d", "Download/test"),
            ("x", "Delete"),
            ("t", "Token"),
            ("a", "Active ASR"),
            ("r", "Refresh"),
        ],
        Tab::Diagnostics => &[("f", "Level filter"), ("r", "Refresh")],
    }
}

pub fn block(title: impl Into<Line<'static>>, focused: bool) -> Block<'static> {
    let t = theme();
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_set(t.border)
        .border_style(t.border_style(focused))
}

/// Draws a vertical scrollbar on the right border of a bordered `area` when content overflows.
pub fn render_scrollbar(
    frame: &mut Frame,
    area: Rect,
    total: usize,
    visible: usize,
    offset: usize,
) {
    if total <= visible {
        return;
    }
    let mut sb_state = ScrollbarState::new(total - visible).position(offset);
    let mut bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .thumb_style(Style::new().fg(theme().accent));
    if theme().glyphs.ascii {
        bar = bar.track_symbol(Some("|")).thumb_symbol("#");
    }
    frame.render_stateful_widget(
        bar,
        area.inner(Margin {
            vertical: 1,
            horizontal: 0,
        }),
        &mut sb_state,
    );
}

fn hint_spans(keys: &[(&'static str, &'static str)]) -> Vec<(u8, Vec<Span<'static>>)> {
    let t = theme();
    let mut items: Vec<(u8, Vec<Span>)> = keys
        .iter()
        .enumerate()
        .map(|(idx, (key, desc))| {
            (
                (idx + 1).min(250) as u8,
                vec![
                    Span::styled(*key, t.bold(t.accent)),
                    Span::styled(format!(" {desc}  "), t.fg(t.muted)),
                ],
            )
        })
        .collect();
    for (key, desc) in [("?", "Help  "), ("q", "Quit")] {
        items.push((
            0,
            vec![
                Span::styled(key, t.bold(t.accent)),
                Span::styled(format!(" {desc}"), t.fg(t.muted)),
            ],
        ));
    }
    items
}

pub fn render_shell(
    frame: &mut Frame,
    state: &AppState,
    render_body: impl FnOnce(&mut Frame, Rect, &AppState),
) {
    let area = frame.area();
    let (min_w, min_h) = if state.compact { (30, 5) } else { (60, 14) };
    if area.width < min_w || area.height < min_h {
        let msg = format!(
            "Terminal too small ({}x{}), need at least {min_w}x{min_h}",
            area.width, area.height
        );
        frame.render_widget(
            Paragraph::new(msg)
                .alignment(Alignment::Center)
                .wrap(ratatui::widgets::Wrap { trim: true }),
            Rect {
                y: area.y + area.height.saturating_sub(1) / 2,
                height: area.height.min(2),
                ..area
            },
        );
        return;
    }
    if state.compact {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(3),
                Constraint::Length(1),
            ])
            .split(area);
        render_status_line(frame, chunks[0], state, true);
        render_subtitle_feed(frame, chunks[1], state, false);
        render_compact_footer(frame, chunks[2], state);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(6),
            Constraint::Length(2),
        ])
        .split(area);
    render_header(frame, chunks[0], state);
    render_body(frame, chunks[1], state);
    render_footer(frame, chunks[2], state);
}

fn render_compact_footer(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    if state.live_focus == LiveFocus::Chatbox {
        let prefix = Span::styled("Chatbox> ", t.bold(t.accent));
        render_input(frame, area, prefix, &state.chatbox_input, false, true);
    } else if let Some(toast) = &state.toast {
        let color = if toast.is_error { t.error } else { t.ok };
        frame.render_widget(
            Paragraph::new(Span::styled(toast.text.as_str(), t.fg(color))),
            area,
        );
    } else {
        let keys = &tab_keys(Tab::Live)[..5];
        let line = fit_spans(hint_spans(keys), area.width as usize);
        frame.render_widget(Paragraph::new(line), area);
    }
}

pub const TAB_DIVIDER: &str = " │ ";

/// Column ranges of each tab title in the header tabs row (mirrors `Tabs` padding + divider).
pub fn tab_hit_ranges() -> Vec<(u16, u16)> {
    let mut x = 0u16;
    Tab::ALL
        .iter()
        .map(|tab| {
            let w = tab.label().len() as u16 + 2;
            let range = (x, x + w);
            x += w + TAB_DIVIDER.chars().count() as u16;
            range
        })
        .collect()
}

fn render_status_line(frame: &mut Frame, area: Rect, state: &AppState, compact: bool) {
    let t = theme();
    let g = t.glyphs;
    let rec = if state.capture_running {
        Span::styled(format!(" {} REC ", g.dot_on), t.bold(t.ok))
    } else {
        Span::styled(format!(" {} IDLE ", g.idle), t.fg(t.muted))
    };
    let meter_style = |speech: bool, fresh: bool, color| {
        if speech && fresh {
            t.fg(color)
        } else {
            t.fg(t.muted)
        }
    };
    let spk = &state.speaker_meter;
    let mic = &state.mic_meter;
    let mut items: Vec<(u8, Vec<Span>)> = Vec::new();
    if !compact {
        let ws = if state.ws_connected {
            Span::styled(g.dot_on, t.fg(t.ok))
        } else {
            Span::styled(g.dot_off, t.fg(t.warn))
        };
        items.push((0, vec![ws]));
    }
    let title = if compact {
        "VRCS".to_owned()
    } else {
        format!(" VRCS v{} ", state.version)
    };
    items.push((0, vec![Span::styled(title, t.bold(t.accent))]));
    if !compact {
        items.push((
            4,
            vec![Span::styled(
                format!("[{}]", state.mode_label),
                t.fg(t.info),
            )],
        ));
    }
    items.push((0, vec![rec]));
    items.push((
        1,
        vec![
            Span::raw("Spk "),
            Span::styled(
                render_meter(spk.rms_dbfs, spk.is_fresh()),
                meter_style(spk.speech, spk.is_fresh(), t.accent),
            ),
            Span::raw(" Mic "),
            Span::styled(
                render_meter(mic.rms_dbfs, mic.is_fresh()),
                meter_style(mic.speech, mic.is_fresh(), t.ok),
            ),
        ],
    ));
    match state.vrchat_muted {
        Some(true) => items.push((2, vec![Span::styled(" [MUTED]", t.fg(t.error))])),
        Some(false) => items.push((3, vec![Span::styled(" [MIC LIVE]", t.fg(t.ok))])),
        None => {}
    }
    if let Some(p) = &state.active_preset_name {
        items.push((
            2,
            vec![Span::styled(
                format!(" Preset:{}", truncate_width(p, 20)),
                t.fg(t.warn),
            )],
        ));
    }
    if let Some(w) = &state.room_world {
        items.push((
            5,
            vec![Span::styled(
                format!(" | {}", truncate_width(w, 24)),
                t.fg(t.special),
            )],
        ));
    }
    if state.lan_active_requests > 0 {
        items.push((
            6,
            vec![Span::styled(
                format!(" | LAN:{}", state.lan_active_requests),
                t.fg(t.accent),
            )],
        ));
    }
    if state.mouse_captured {
        items.push((3, vec![Span::styled(" [mouse]", t.fg(t.info))]));
    }
    frame.render_widget(Paragraph::new(fit_spans(items, area.width as usize)), area);
}

fn render_header(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    render_status_line(frame, rows[0], state, false);

    let titles: Vec<Line> = Tab::ALL.iter().map(|tab| Line::from(tab.label())).collect();
    let tabs = Tabs::new(titles)
        .select(state.tab.index())
        .style(t.fg(t.muted))
        .highlight_style(t.bold(t.accent).add_modifier(Modifier::UNDERLINED))
        .divider(TAB_DIVIDER);
    frame.render_widget(tabs, rows[1]);
}

fn render_footer(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    if let Some(toast) = &state.toast {
        let style = if toast.is_error {
            t.bold(t.error)
        } else {
            t.fg(t.ok)
        };
        frame.render_widget(Paragraph::new(Span::styled(&toast.text, style)), rows[0]);
    } else {
        let info = format!(
            "Core: {}  Filter: {}  Subtitles: {}",
            state.http_url,
            state.source_filter.label(),
            state.subtitles.len()
        );
        frame.render_widget(
            Paragraph::new(Span::styled(
                truncate_width(&info, area.width as usize),
                t.fg(t.muted),
            )),
            rows[0],
        );
    }

    let line = fit_spans(hint_spans(tab_keys(state.tab)), area.width as usize);
    frame.render_widget(Paragraph::new(line), rows[1]);
}

pub fn render_live_tab(frame: &mut Frame, area: Rect, state: &AppState) {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(3)])
        .split(area);

    if state.show_sidebar && area.width >= 72 {
        let horiz = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(26), Constraint::Min(30)])
            .split(vert[0]);
        render_sidebar(frame, horiz[0], state);
        render_subtitle_feed(frame, horiz[1], state, true);
    } else {
        render_subtitle_feed(frame, vert[0], state, true);
    }
    render_chatbox_bar(frame, vert[1], state);
}

fn render_sidebar(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let focused = state.live_focus == LiveFocus::Sidebar;
    let max_w = area.width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = state
        .conversations
        .iter()
        .map(|conv| {
            let marker = if conv.active {
                t.glyphs.dot_on
            } else {
                t.glyphs.dot_off
            };
            let opened = state.opened_conv_id.as_deref() == Some(conv.id.as_str());
            let label = format!("{marker} {} ({})", conv.title, conv.subtitle_count);
            let style = if opened {
                t.bold(t.accent)
            } else {
                Style::default()
            };
            ListItem::new(Span::styled(truncate_width(&label, max_w), style))
        })
        .collect();

    let mut list_state = ListState::default();
    if !state.conversations.is_empty() {
        list_state.select(Some(state.selected_conv_idx));
    }
    let list = List::new(items)
        .block(block(" Conversations ", focused))
        .highlight_style(t.selection)
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, area, &mut list_state);
}

fn subtitle_header<'a>(
    gutter: Span<'a>,
    time: String,
    badge: String,
    lang: Option<&str>,
    header_style: Style,
) -> Line<'a> {
    let t = theme();
    let mut spans = vec![
        gutter,
        Span::styled(format!("{time} "), t.fg(t.muted)),
        Span::styled(badge, header_style),
    ];
    if let Some(l) = lang {
        spans.push(Span::styled(format!(" ({l})"), t.fg(t.muted)));
    }
    Line::from(spans)
}

fn render_subtitle_feed(frame: &mut Frame, area: Rect, state: &AppState, with_border: bool) {
    let t = theme();
    let g = t.glyphs;
    let inner = if with_border {
        let focused = state.live_focus == LiveFocus::Subtitles;
        let follow = if state.follow_bottom {
            "FOLLOW"
        } else {
            "PAUSED (G)"
        };
        let title = format!(" Subtitles [{}] · {follow} ", state.source_filter.label());
        let b = block(title, focused);
        let inner = b.inner(area);
        frame.render_widget(b, area);
        inner
    } else {
        area
    };

    if inner.height == 0 || inner.width < 6 {
        return;
    }

    // gutter (1) + indent (2) + right padding (1)
    let wrap_w = inner.width.saturating_sub(4) as usize;
    let mut lines: Vec<Line> = Vec::new();
    let mut selected_line_end: Option<usize> = None;

    for idx in state.filtered_subtitle_indices() {
        let sub = &state.subtitles[idx];
        let is_selected = state.selected_subtitle_idx == Some(idx);
        let color = t.source_color(&sub.source);
        let gutter = || {
            if is_selected {
                Span::styled(g.gutter_selected, t.bold(t.accent))
            } else {
                Span::styled(g.gutter, t.fg(color))
            }
        };
        let badge = match sub.source.as_str() {
            "microphone" => "Mic",
            "chatbox" => "Chatbox",
            "vrchat_chatbox" => "VRC-Box",
            "world" => "World",
            _ => "Speaker",
        };
        let speaker = sub
            .speaker_label
            .as_deref()
            .map(|s| format!(" · {s}"))
            .unwrap_or_default();
        let mut header_style = t.bold(color);
        if is_selected {
            header_style = header_style.add_modifier(Modifier::REVERSED);
        }
        lines.push(subtitle_header(
            gutter(),
            sub.local_time(state.utc_offset_secs),
            format!("[{badge}{speaker}]"),
            sub.language.as_deref(),
            header_style,
        ));

        let display_text = if state.ruby_enabled() {
            state
                .ruby_cache
                .get(&sub.text)
                .and_then(Option::as_deref)
                .unwrap_or(&sub.text)
        } else {
            &sub.text
        };
        for wrapped in wrap_text(display_text, wrap_w) {
            lines.push(Line::from(vec![gutter(), Span::raw(format!(" {wrapped}"))]));
        }

        for tr in &sub.translations {
            let prefix = if tr.target_language.is_empty() {
                format!(" {} ", g.arrow)
            } else {
                format!(" {} [{}] ", g.arrow, tr.target_language)
            };
            let (body, style) = match &tr.error {
                Some(err) => (format!("({err})"), t.fg(t.error)),
                None if tr.streaming => (format!("{} …", tr.text), t.fg(t.translation)),
                None => (tr.text.clone(), t.fg(t.translation)),
            };
            for (i, wrapped) in wrap_text(&body, wrap_w.saturating_sub(4))
                .into_iter()
                .enumerate()
            {
                let lead = if i == 0 {
                    prefix.clone()
                } else {
                    " ".repeat(prefix.chars().count())
                };
                lines.push(Line::from(vec![
                    gutter(),
                    Span::styled(lead, t.fg(t.muted)),
                    Span::styled(wrapped, style),
                ]));
            }
        }
        lines.push(Line::from(""));
        if is_selected {
            selected_line_end = Some(lines.len());
        }
    }

    // In-flight utterances: each partial with its own live translation directly beneath.
    let live_style = t.fg(t.warn).add_modifier(Modifier::ITALIC);
    let push_live_translation = |lines: &mut Vec<Line>, tr: &super::state::LiveTranslationEntry| {
        if tr.translation.trim().is_empty() {
            return;
        }
        for wrapped in wrap_text(&tr.translation, wrap_w.saturating_sub(4)) {
            lines.push(Line::from(Span::styled(
                format!("  {} [{}] {wrapped}", g.arrow, tr.target_language),
                live_style,
            )));
        }
    };
    for (uid, partial) in &state.partials {
        if !state.source_filter.matches(&partial.source) {
            continue;
        }
        let who = partial.speaker_label.as_deref().unwrap_or(&partial.source);
        lines.push(Line::from(Span::styled(
            format!("[live · {who}]"),
            live_style,
        )));
        for wrapped in wrap_text(&partial.text, wrap_w) {
            lines.push(Line::from(Span::styled(
                format!("  {wrapped}"),
                t.fg(t.muted),
            )));
        }
        if let Some(tr) = state.live_translations.get(uid) {
            push_live_translation(&mut lines, tr);
        }
    }
    for (uid, tr) in &state.live_translations {
        if !state.partials.contains_key(uid) && state.source_filter.matches(&tr.source) {
            push_live_translation(&mut lines, tr);
        }
    }

    if lines.is_empty() {
        let msg = if state.ws_connected {
            "No subtitles yet. Press Space to start capture, or 'c' to send a Chatbox message."
        } else {
            "Connecting to VRCS Core…"
        };
        lines.push(Line::from(Span::styled(msg, t.fg(t.muted))));
    }

    let visible_h = inner.height as usize;
    let total = lines.len();
    let max_scroll = total.saturating_sub(visible_h);
    let scroll_y = match selected_line_end {
        Some(end) if !state.follow_bottom => end.saturating_sub(visible_h / 2).min(max_scroll),
        _ => max_scroll,
    };

    frame.render_widget(Paragraph::new(lines).scroll((scroll_y as u16, 0)), inner);
    if with_border {
        render_scrollbar(frame, area, total, visible_h, scroll_y);
    }
}

fn render_chatbox_bar(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = theme();
    let focused = state.live_focus == LiveFocus::Chatbox;
    let count = state.chatbox_input.value.chars().count();
    let count_style = if count > CHATBOX_LIMIT {
        t.bold(t.error)
    } else {
        t.fg(t.muted)
    };
    let mut title = vec![
        Span::raw(format!(" Chatbox [c] · {} (m) · ", state.chatbox_send_mode)),
        Span::styled(format!("{count}/{CHATBOX_LIMIT}"), count_style),
        Span::raw(" "),
    ];
    if let Some(preview) = state.chatbox_preview.as_deref().filter(|s| !s.is_empty()) {
        let room = (area.width as usize).saturating_sub(48).max(10);
        title.push(Span::styled(
            format!("│ {} ", truncate_width(&preview.replace('\n', " / "), room)),
            t.fg(t.translation),
        ));
    }
    let b = block(Line::from(title), focused);
    let inner = b.inner(area);
    frame.render_widget(b, area);

    if focused || !state.chatbox_input.is_empty() {
        render_input(
            frame,
            inner,
            Span::raw(""),
            &state.chatbox_input,
            false,
            focused,
        );
    } else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "Press 'c' to compose (Enter send, ↑/↓ history, Esc cancel)",
                t.fg(t.muted),
            )),
            inner,
        );
    }
}
