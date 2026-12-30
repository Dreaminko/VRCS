//! CJK-safe wrapping, inline Ruby formatting, audio meters, clipboard, and text input.

use std::io::Write;

use base64::Engine;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::theme::theme;

/// Wraps text to at most `max_width` terminal columns without splitting graphemes.
pub fn wrap_text(text: &str, max_width: usize) -> Vec<String> {
    let width = max_width.max(4);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_w = 0usize;
        for grapheme in raw_line.graphemes(true) {
            let gw = grapheme.width();
            if current_w + gw > width && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                current_w = 0;
            }
            current.push_str(grapheme);
            current_w += gw;
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Truncates text to fit within `max_width` terminal columns, appending `…` when truncated.
pub fn truncate_width(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if text.width() <= max_width {
        return text.to_owned();
    }
    if max_width == 1 {
        return "…".into();
    }
    let budget = max_width - 1;
    let mut out = String::new();
    let mut used = 0usize;
    for g in text.graphemes(true) {
        let gw = g.width();
        if used + gw > budget {
            break;
        }
        out.push_str(g);
        used += gw;
    }
    out.push('…');
    out
}

/// Renders a compact 4-cell level meter from dBFS (`-60..=0`).
pub fn render_meter(dbfs: f32, active: bool) -> String {
    let g = theme().glyphs;
    let level = if active {
        (((dbfs + 60.0) / 60.0).clamp(0.0, 1.0) * 4.0).round() as usize
    } else {
        0
    };
    g.meter
        .iter()
        .enumerate()
        .map(|(idx, bar)| if idx < level { *bar } else { g.meter_empty })
        .collect()
}

/// Renders a fixed-width progress bar for a `0.0..=1.0` fraction.
pub fn progress_bar(fraction: f64, width: usize) -> String {
    let g = theme().glyphs;
    let filled = ((fraction.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    let mut out = String::with_capacity(width * 3);
    out.extend(std::iter::repeat_n(g.bar_full, filled));
    out.extend(std::iter::repeat_n(g.bar_empty, width - filled));
    out
}

/// Keeps groups in order while dropping the lowest-priority ones (largest number) until they
/// fit; priority `0` is never dropped.
pub fn fit_spans(mut items: Vec<(u8, Vec<Span<'_>>)>, max_width: usize) -> Line<'_> {
    let width = |items: &[(u8, Vec<Span>)]| {
        items
            .iter()
            .flat_map(|(_, spans)| spans.iter().map(Span::width))
            .sum::<usize>()
    };
    while width(&items) > max_width {
        let Some(drop_idx) = items
            .iter()
            .enumerate()
            .filter(|(_, (p, _))| *p > 0)
            .max_by_key(|(idx, (p, _))| (*p, *idx))
            .map(|(idx, _)| idx)
        else {
            break;
        };
        items.remove(drop_idx);
    }
    Line::from(items.into_iter().flat_map(|(_, s)| s).collect::<Vec<_>>())
}

/// Best-effort system UI language tag (`VRCS_LANG`, `LC_ALL`, `LC_MESSAGES`, `LANG`).
pub fn system_language_tag() -> String {
    let raw = ["VRCS_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C."))
        .unwrap_or_default();
    let tag = raw.split(['.', '@']).next().unwrap_or("").replace('_', "-");
    let lower = tag.to_ascii_lowercase();
    if lower.starts_with("zh") {
        let traditional = ["-tw", "-hk", "-mo", "hant"]
            .iter()
            .any(|m| lower.contains(m));
        return if traditional { "zh-Hant" } else { "zh-Hans" }.into();
    }
    match lower.split('-').next() {
        Some(lang) if !lang.is_empty() => lang.to_owned(),
        _ => "en".into(),
    }
}

/// Renders a single-line input with horizontal scrolling and, when focused, a real terminal
/// cursor so IME candidate windows anchor at the caret.
pub fn render_input(
    frame: &mut Frame,
    area: Rect,
    prefix: Span<'_>,
    input: &TextInput,
    masked: bool,
    focused: bool,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let masked_value;
    let (shown, cursor) = if masked {
        let before = input.value[..input.cursor].graphemes(true).count();
        masked_value = "•".repeat(input.value.graphemes(true).count());
        (masked_value.as_str(), before * '•'.len_utf8())
    } else {
        (input.value.as_str(), input.cursor)
    };
    let prefix_w = prefix.width();
    let avail = (area.width as usize).saturating_sub(prefix_w + 1);
    let (before, after) = shown.split_at(cursor);
    let mut start = 0;
    let mut before_w = before.width();
    for g in before.graphemes(true) {
        if before_w <= avail {
            break;
        }
        before_w -= g.width();
        start += g.len();
    }
    let mut after_end = 0;
    let mut used = before_w;
    for g in after.graphemes(true) {
        if used + g.width() > avail {
            break;
        }
        used += g.width();
        after_end += g.len();
    }
    let line = Line::from(vec![
        prefix,
        Span::raw(&before[start..]),
        Span::raw(&after[..after_end]),
    ]);
    frame.render_widget(Paragraph::new(line), area);
    if focused {
        let x = area.x + (prefix_w + before_w).min(area.width as usize - 1) as u16;
        frame.set_cursor_position((x, area.y));
    }
}

/// Converts a `RubyAnnotation` JSON payload into inline `漢字(かんじ)` text.
pub fn format_ruby_inline(annotation: &Value) -> Option<String> {
    let runs = annotation.get("runs")?.as_array()?;
    if runs.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut has_reading = false;
    for run in runs {
        let surface = run.get("text").and_then(Value::as_str).unwrap_or("");
        let reading = run
            .get("reading")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty() && *r != surface);
        out.push_str(surface);
        if let Some(r) = reading {
            has_reading = true;
            out.push('(');
            out.push_str(r);
            out.push(')');
        }
    }
    has_reading.then_some(out)
}

/// Copies text via OSC 52 (works over SSH) and dispatches native OS clipboard tools in the background.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut stdout = std::io::stdout();
    let _ = write!(stdout, "\x1b]52;c;{encoded}\x07");
    let _ = stdout.flush();

    let payload = text.to_owned();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn_blocking(move || run_native_clipboard_copy(&payload));
    } else {
        let _ = std::thread::Builder::new()
            .name("vrcs-clipboard".into())
            .spawn(move || run_native_clipboard_copy(&payload));
    }
    Ok(())
}

fn wait_child_bounded(child: &mut std::process::Child, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(_) => return false,
        }
    }
    false
}

fn run_native_clipboard_copy(text: &str) {
    #[cfg(target_os = "macos")]
    let tool: Option<(&str, &[&str])> = Some(("pbcopy", &[]));
    #[cfg(windows)]
    let tool: Option<(&str, &[&str])> = Some(("clip", &[]));
    #[cfg(all(unix, not(target_os = "macos")))]
    let tool: Option<(&str, &[&str])> = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Some(("wl-copy", &[]))
    } else {
        Some(("xclip", &["-selection", "clipboard"]))
    };

    if let Some((bin, args)) = tool
        && let Ok(mut child) = std::process::Command::new(bin)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        // Bounded wait reaps fast-exiting tools (pbcopy/clip/xclip fork) without blocking
        // indefinitely if xclip/wl-copy stays resident to serve clipboard selections.
        let _ = wait_child_bounded(&mut child, std::time::Duration::from_millis(500));
    }
}

/// Single-line Unicode/CJK-safe text input state.
#[derive(Debug, Default, Clone)]
pub struct TextInput {
    pub value: String,
    pub cursor: usize,
}

impl TextInput {
    pub fn new(initial: impl Into<String>) -> Self {
        let value = initial.into();
        let cursor = value.len();
        Self { value, cursor }
    }

    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    pub fn set(&mut self, text: impl Into<String>) {
        self.value = text.into();
        self.cursor = self.value.len();
    }

    pub fn insert_char(&mut self, ch: char) {
        self.value.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    pub fn insert_str(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !matches!(c, '\r' | '\n')).collect();
        self.value.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = self.prev_boundary();
        self.value.drain(prev..self.cursor);
        self.cursor = prev;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.value.len() {
            return;
        }
        let next = self.next_boundary();
        self.value.drain(self.cursor..next);
    }

    pub fn move_left(&mut self) {
        self.cursor = self.prev_boundary();
    }

    pub fn move_right(&mut self) {
        self.cursor = self.next_boundary();
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.value.len();
    }

    /// Deletes the word (and trailing whitespace) before the cursor (`Ctrl+W`).
    pub fn delete_word_back(&mut self) {
        let head = &self.value[..self.cursor];
        let trimmed = head.trim_end();
        let start = trimmed
            .unicode_word_indices()
            .next_back()
            .map_or(0, |(idx, _)| idx);
        self.value.drain(start..self.cursor);
        self.cursor = start;
    }

    fn prev_boundary(&self) -> usize {
        self.value[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(idx, _)| idx)
    }

    fn next_boundary(&self) -> usize {
        let rest = &self.value[self.cursor..];
        rest.grapheme_indices(true)
            .nth(1)
            .map_or(self.value.len(), |(idx, _)| self.cursor + idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wraps_and_truncates_cjk_by_display_columns() {
        let lines = wrap_text("今日は新しい世界", 8);
        assert_eq!(lines, vec!["今日は新", "しい世界"]);
        assert_eq!(truncate_width("今日は世界", 5), "今日…");
    }

    #[test]
    fn formats_ruby_runs_inline() {
        let ann = json!({
            "runs": [
                { "text": "今日", "reading": "きょう" },
                { "text": "は", "reading": null }
            ]
        });
        assert_eq!(format_ruby_inline(&ann).as_deref(), Some("今日(きょう)は"));
    }

    #[test]
    fn text_input_handles_utf8_cursor_edits() {
        let mut input = TextInput::default();
        input.insert_str("你好");
        input.move_left();
        input.insert_char('、');
        assert_eq!(input.value, "你、好");
        input.backspace();
        assert_eq!(input.value, "你好");
    }

    #[test]
    fn delete_word_back_removes_previous_word() {
        let mut input = TextInput::new("hello world  ");
        input.delete_word_back();
        assert_eq!(input.value, "hello ");
        assert_eq!(input.cursor, 6);
    }

    #[test]
    fn fit_spans_drops_low_priority_groups_first() {
        let items = vec![
            (0, vec![Span::raw("AAAA")]),
            (2, vec![Span::raw("BBBB")]),
            (1, vec![Span::raw("CCCC")]),
        ];
        assert_eq!(fit_spans(items, 9).to_string(), "AAAACCCC");
    }

    #[test]
    fn render_input_scrolls_and_places_cursor_at_caret() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut input = TextInput::new("今日は新しい世界へ");
        input.home();
        input.move_right();
        let mut terminal = Terminal::new(TestBackend::new(10, 1)).unwrap();
        terminal
            .draw(|f| render_input(f, f.area(), Span::raw("> "), &input, false, true))
            .unwrap();
        terminal.backend_mut().assert_cursor_position((4, 0));

        input.end();
        terminal
            .draw(|f| render_input(f, f.area(), Span::raw("> "), &input, false, true))
            .unwrap();
        // Only the tail that fits before the caret cell ("世界へ") stays visible.
        terminal.backend_mut().assert_cursor_position((8, 0));
    }

    #[test]
    fn wait_child_bounded_returns_without_blocking_indefinitely() {
        #[cfg(unix)]
        {
            let mut child = std::process::Command::new("sleep")
                .arg("10")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let started = std::time::Instant::now();
            let exited = wait_child_bounded(&mut child, std::time::Duration::from_millis(60));
            assert!(!exited);
            assert!(started.elapsed() < std::time::Duration::from_secs(2));
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
