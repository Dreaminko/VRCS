//! Atomic dual-row Ruby (furigana / romaji) layout and tail fitting for VR GPU surfaces.
//!
//! Zero shader changes: each `RubyRun::Ruby { b, r }` is laid out as an indivisible
//! horizontal cluster (`width = max(w_base, w_ruby + pad)`) with the reading centered
//! in the upper band (`0.78` alpha) and the base text centered on the main baseline,
//! emitting positioned glyphs directly into a standard `ShapedText`.

use cosmic_text::{Align, Wrap};
use unicode_segmentation::UnicodeSegmentation;
use vrcs_core::RubyRun;

use super::text::{PositionedGlyph, ShapedText, TextEngine, TextStyle};

pub const DEFAULT_RUBY_FONT_SCALE: f32 = 0.55;
const MIN_SCALE: f32 = 0.40;
const MAX_SCALE: f32 = 0.80;
const RUBY_ALPHA_FACTOR: f32 = 0.78;

pub fn has_ruby_runs(runs: &[RubyRun]) -> bool {
    runs.iter().any(|run| matches!(run, RubyRun::Ruby { .. }))
}

/// Estimated total row height multiplier relative to `base_font_size` when a line has Ruby.
pub fn ruby_row_height_factor(ruby_scale: f32) -> f32 {
    let scale = ruby_scale.clamp(MIN_SCALE, MAX_SCALE);
    1.32 + scale * 1.18 + 0.08
}

enum Atom {
    Newline,
    Cluster {
        width: f32,
        is_whitespace: bool,
        base: ShapedText,
        ruby: Option<ShapedText>,
    },
}

struct PackedCluster {
    width: f32,
    is_whitespace: bool,
    base: ShapedText,
    ruby: Option<ShapedText>,
}

#[derive(Default)]
struct PackedLine {
    width: f32,
    clusters: Vec<PackedCluster>,
}

impl PackedLine {
    fn trim_trailing_whitespace(&mut self) {
        while self.clusters.last().is_some_and(|c| c.is_whitespace) {
            if let Some(removed) = self.clusters.pop() {
                self.width = (self.width - removed.width).max(0.0);
            }
        }
    }
}

fn split_plain_tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\r' {
            i += 1;
            continue;
        }
        if b == b'\n' {
            out.push(&text[i..i + 1]);
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            let start = i;
            while i < bytes.len()
                && bytes[i].is_ascii_whitespace()
                && bytes[i] != b'\n'
                && bytes[i] != b'\r'
            {
                i += 1;
            }
            out.push(&text[start..i]);
            continue;
        }
        if b.is_ascii() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push(&text[start..i]);
            continue;
        }
        // Non-ASCII segment: split into extended grapheme clusters so CJK/kana can wrap cleanly.
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii() {
            i += 1;
        }
        for g in text[start..i].graphemes(true) {
            out.push(g);
        }
    }
    out
}

pub fn shape_ruby_runs(
    engine: &mut TextEngine,
    runs: &[RubyRun],
    max_width: Option<f32>,
    base_style: TextStyle,
    ruby_scale: f32,
) -> ShapedText {
    if runs.is_empty() {
        return ShapedText::default();
    }
    if !has_ruby_runs(runs) {
        let mut plain = String::new();
        for run in runs {
            if let RubyRun::Plain { t } = run {
                plain.push_str(t);
            }
        }
        return engine.shape_text(&plain, max_width, base_style);
    }

    let base_font = base_style.font_size.max(1.0);
    let scale = ruby_scale.clamp(MIN_SCALE, MAX_SCALE);
    let ruby_font = (base_font * scale).round().max(9.0);
    let ruby_band_h = (ruby_font * 1.18).ceil();
    let ruby_gap = (base_font * 0.06).round().max(1.0);
    let base_band_h = (base_font * 1.32).ceil();
    let row_h = ruby_band_h + ruby_gap + base_band_h;
    let row_gap = (base_font * 0.14).round().max(2.0);
    let ruby_color = base_style.color.scale_alpha(RUBY_ALPHA_FACTOR);
    let space_min_w = (base_font * 0.28).round();

    let mut atoms = Vec::with_capacity(runs.len() * 2);
    for run in runs {
        match run {
            RubyRun::Ruby { b, r } => {
                if b.is_empty() {
                    continue;
                }
                let base_shaped = engine.shape_japanese_line(
                    b,
                    base_font,
                    base_band_h,
                    base_style.weight,
                    base_style.italic,
                    base_style.color,
                );
                let ruby_shaped = if r.is_empty() {
                    None
                } else {
                    Some(engine.shape_japanese_line(
                        r,
                        ruby_font,
                        ruby_band_h,
                        base_style.weight.max(500),
                        false,
                        ruby_color,
                    ))
                };
                let ruby_w = ruby_shaped.as_ref().map_or(0.0, |s| s.width);
                let pad = if ruby_w > base_shaped.width {
                    (ruby_font * 0.20).ceil().min(5.0)
                } else {
                    0.0
                };
                let width = base_shaped.width.max(ruby_w + pad);
                atoms.push(Atom::Cluster {
                    width,
                    is_whitespace: false,
                    base: base_shaped,
                    ruby: ruby_shaped,
                });
            }
            RubyRun::Plain { t } => {
                for token in split_plain_tokens(t) {
                    if token == "\n" {
                        atoms.push(Atom::Newline);
                        continue;
                    }
                    let is_ws = token.chars().all(char::is_whitespace);
                    let shaped = engine.shape_japanese_line(
                        token,
                        base_font,
                        base_band_h,
                        base_style.weight,
                        base_style.italic,
                        base_style.color,
                    );
                    let width = if is_ws {
                        shaped.width.max(space_min_w * token.chars().count() as f32)
                    } else {
                        shaped.width
                    };
                    atoms.push(Atom::Cluster {
                        width,
                        is_whitespace: is_ws,
                        base: shaped,
                        ruby: None,
                    });
                }
            }
        }
    }

    let wrap_enabled = base_style.wrap != Wrap::None && max_width.is_some();
    let limit_w = max_width.map(|w| w.max(1.0)).unwrap_or(f32::INFINITY);

    let mut lines: Vec<PackedLine> = Vec::new();
    let mut current = PackedLine::default();

    for atom in atoms {
        match atom {
            Atom::Newline => {
                current.trim_trailing_whitespace();
                lines.push(std::mem::take(&mut current));
            }
            Atom::Cluster {
                width,
                is_whitespace,
                base,
                ruby,
            } => {
                if wrap_enabled
                    && !current.clusters.is_empty()
                    && current.width + width > limit_w + 0.5
                {
                    current.trim_trailing_whitespace();
                    lines.push(std::mem::take(&mut current));
                    if is_whitespace {
                        continue;
                    }
                }
                current.width += width;
                current.clusters.push(PackedCluster {
                    width,
                    is_whitespace,
                    base,
                    ruby,
                });
            }
        }
    }
    current.trim_trailing_whitespace();
    if !current.clusters.is_empty() {
        lines.push(current);
    }
    if let Some(max_lines) = base_style.max_lines {
        lines.truncate(max_lines);
    }
    if lines.is_empty() {
        return ShapedText::default();
    }

    let mut glyphs = Vec::new();
    let mut max_line_w = 0.0f32;
    for (line_idx, line) in lines.iter().enumerate() {
        max_line_w = max_line_w.max(line.width);
        let y_line = line_idx as f32 * (row_h + row_gap);
        let y_base = y_line + ruby_band_h + ruby_gap;
        let mut cursor_x = match (base_style.align, max_width) {
            (Align::Center, Some(cw)) => ((cw - line.width) * 0.5).max(0.0).round(),
            (Align::Right | Align::End, Some(cw)) => (cw - line.width).max(0.0).round(),
            _ => 0.0,
        };
        for cluster in &line.clusters {
            if let Some(ruby) = &cluster.ruby {
                let rx = cursor_x + ((cluster.width - ruby.width) * 0.5).round();
                for g in &ruby.glyphs {
                    glyphs.push(PositionedGlyph {
                        x: rx + g.x,
                        y: y_line + g.y,
                        w: g.w,
                        h: g.h,
                        uv: g.uv,
                        is_rgba: g.is_rgba,
                        color: g.color,
                    });
                }
            }
            let bx = cursor_x + ((cluster.width - cluster.base.width) * 0.5).round();
            for g in &cluster.base.glyphs {
                glyphs.push(PositionedGlyph {
                    x: bx + g.x,
                    y: y_base + g.y,
                    w: g.w,
                    h: g.h,
                    uv: g.uv,
                    is_rgba: g.is_rgba,
                    color: g.color,
                });
            }
            cursor_x += cluster.width;
        }
    }

    let total_h = lines.len() as f32 * row_h + (lines.len() - 1) as f32 * row_gap;
    let out_w = match (base_style.align, max_width) {
        (Align::Center | Align::Right | Align::End, Some(cw)) => max_line_w.max(cw),
        _ => max_line_w,
    };

    ShapedText {
        width: out_w.ceil(),
        height: total_h.ceil(),
        line_count: lines.len(),
        glyphs,
    }
}

fn expand_tail_units(runs: &[RubyRun]) -> Vec<RubyRun> {
    let mut units = Vec::with_capacity(runs.len() * 2);
    for run in runs {
        match run {
            RubyRun::Ruby { .. } => units.push(run.clone()),
            RubyRun::Plain { t } => {
                for tok in split_plain_tokens(t) {
                    if tok == "\n" {
                        units.push(RubyRun::Plain { t: " ".into() });
                    } else {
                        units.push(RubyRun::Plain { t: tok.to_owned() });
                    }
                }
            }
        }
    }
    units
}

fn build_prefixed_runs(prefix: &str, slice: &[RubyRun]) -> Vec<RubyRun> {
    let mut out: Vec<RubyRun> = Vec::with_capacity(slice.len() + 1);
    if !prefix.is_empty() {
        out.push(RubyRun::Plain {
            t: prefix.to_owned(),
        });
    }
    let mut skip_leading_ws = !prefix.is_empty();
    for unit in slice {
        match unit {
            RubyRun::Plain { t } => {
                if skip_leading_ws && t.chars().all(char::is_whitespace) {
                    continue;
                }
                skip_leading_ws = false;
                if let Some(RubyRun::Plain { t: prev }) = out.last_mut() {
                    prev.push_str(t);
                } else {
                    out.push(RubyRun::Plain { t: t.clone() });
                }
            }
            RubyRun::Ruby { b, r } => {
                skip_leading_ws = false;
                out.push(RubyRun::Ruby {
                    b: b.clone(),
                    r: r.clone(),
                });
            }
        }
    }
    out
}

/// Binary-search the longest suffix of `runs` that fits within `(max_width, max_lines)`,
/// truncating strictly at atomic `RubyRun::Ruby` / grapheme boundaries and prefixing `…`.
pub fn visible_tail_ruby(
    engine: &mut TextEngine,
    runs: &[RubyRun],
    max_width: f32,
    max_lines: usize,
    base_style: TextStyle,
    ruby_scale: f32,
) -> Vec<RubyRun> {
    let max_lines = max_lines.max(1);
    if runs.is_empty() {
        return Vec::new();
    }
    let probe_style = TextStyle {
        align: Align::Left,
        wrap: if max_lines == 1 {
            Wrap::None
        } else {
            Wrap::WordOrGlyph
        },
        max_lines: None,
        ellipsis: false,
        ..base_style
    };
    let probe_w = if max_lines == 1 {
        None
    } else {
        Some(max_width)
    };
    let fits = |engine: &mut TextEngine, candidate: &[RubyRun]| -> bool {
        let shaped = engine.shape_ruby_cached(candidate, probe_w, probe_style, ruby_scale);
        shaped.line_count <= max_lines && shaped.width <= max_width + 1.0
    };

    if fits(engine, runs) {
        return runs.to_vec();
    }

    let ellipsis_only = [RubyRun::Plain { t: "…".into() }];
    if !fits(engine, &ellipsis_only) {
        return Vec::new();
    }

    let units = expand_tail_units(runs);
    if units.is_empty() {
        return Vec::new();
    }

    let mut low = 0usize;
    let mut high = units.len();
    while low < high {
        let mid = (low + high) / 2;
        let cand = build_prefixed_runs("…", &units[mid..]);
        if fits(engine, &cand) {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    build_prefixed_runs("…", &units[low..])
}

#[cfg(test)]
mod tests {
    use super::super::theme::Color;
    use super::*;

    fn sample_runs() -> Vec<RubyRun> {
        vec![
            RubyRun::Ruby {
                b: "東京".into(),
                r: "とうきょう".into(),
            },
            RubyRun::Plain { t: "で".into() },
            RubyRun::Ruby {
                b: "食".into(),
                r: "た".into(),
            },
            RubyRun::Plain { t: "べ".into() },
            RubyRun::Ruby {
                b: "物".into(),
                r: "もの".into(),
            },
            RubyRun::Plain {
                t: "を申し込む。".into(),
            },
        ]
    }

    #[test]
    fn shape_ruby_runs_centers_furigana_above_base_and_caches() {
        let mut engine = TextEngine::new();
        let runs = vec![RubyRun::Ruby {
            b: "今".into(),
            r: "いま".into(),
        }];
        let style = TextStyle {
            font_size: 28.0,
            line_height: 36.0,
            weight: 600,
            color: Color::WHITE,
            ..Default::default()
        };
        let a = engine.shape_ruby_cached(&runs, Some(400.0), style, 0.55);
        let b = engine.shape_ruby_cached(&runs, Some(400.0), style, 0.55);
        assert!(std::sync::Arc::ptr_eq(&a, &b));
        assert_eq!(a.line_count, 1);
        assert!(
            a.height > 36.0,
            "dual-row ruby height should exceed single-row base height"
        );
        assert!(
            a.glyphs.len() >= 3,
            "expected 2 furigana glyphs + 1 kanji glyph"
        );
        // Upper furigana glyphs have smaller y and dimmed alpha compared to base kanji glyph.
        let ruby_glyphs: Vec<_> = a.glyphs.iter().filter(|g| g.color.a < 0.95).collect();
        let base_glyphs: Vec<_> = a.glyphs.iter().filter(|g| g.color.a >= 0.95).collect();
        assert!(!ruby_glyphs.is_empty() && !base_glyphs.is_empty());
        let max_ruby_y = ruby_glyphs.iter().map(|g| g.y).fold(0.0f32, f32::max);
        let min_base_y = base_glyphs
            .iter()
            .map(|g| g.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            max_ruby_y < min_base_y,
            "furigana y ({max_ruby_y}) must sit above base kanji y ({min_base_y})"
        );
    }

    #[test]
    fn visible_tail_ruby_never_splits_atomic_kanji_furigana_clusters() {
        let mut engine = TextEngine::new();
        let mut long_runs = Vec::new();
        for _ in 0..8 {
            long_runs.extend(sample_runs());
        }
        let style = TextStyle {
            font_size: 32.0,
            line_height: 42.0,
            weight: 600,
            color: Color::WHITE,
            ..Default::default()
        };
        let fitted = visible_tail_ruby(&mut engine, &long_runs, 340.0, 1, style, 0.55);
        assert!(!fitted.is_empty());
        match &fitted[0] {
            RubyRun::Plain { t } => {
                assert!(t.starts_with('…'), "expected leading ellipsis, got {t}")
            }
            other => panic!("expected leading Plain ellipsis, got {other:?}"),
        }
        // Every RubyRun::Ruby in the truncated tail must match one of the original intact pairs!
        for run in &fitted {
            if let RubyRun::Ruby { b, r } = run {
                assert!(
                    matches!(
                        (b.as_str(), r.as_str()),
                        ("東京", "とうきょう") | ("食", "た") | ("物", "もの")
                    ),
                    "atomic cluster was corrupted: {b}[{r}]"
                );
            }
        }
        let shaped = engine.shape_ruby_cached(
            &fitted,
            None,
            TextStyle {
                wrap: Wrap::None,
                align: Align::Left,
                ..style
            },
            0.55,
        );
        assert_eq!(shaped.line_count, 1);
        assert!(
            shaped.width <= 341.0,
            "fitted tail width {} exceeded 340px",
            shaped.width
        );
    }
}
