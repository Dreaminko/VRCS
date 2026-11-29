//! In-place perspective OCR card layout on dynamically aspect-matched square-texel surfaces.

#[cfg(windows)]
use std::collections::HashSet;

#[cfg(windows)]
use crate::vr_overlay::ocr_plane::{OcrScene, Quad, scene_texture_size};
#[cfg(not(windows))]
type Quad = [[f32; 2]; 4];

#[cfg(windows)]
pub const LINE_HEIGHT: f32 = 1.25;

#[cfg(windows)]
pub fn card_padding(font_size: f32) -> f32 {
    (font_size * 0.18).clamp(2.0, 10.0).round()
}

#[cfg(windows)]
type Bounds = [f32; 4];

#[cfg(windows)]
#[derive(Debug, Clone)]
pub struct OcrCard {
    pub id: usize,
    pub quad: Quad,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub lines: Vec<String>,
}

#[cfg(windows)]
#[derive(Debug, Clone)]
pub struct OcrSceneLayout {
    pub cards: Vec<OcrCard>,
    pub unplaced: Vec<usize>,
    pub tex_width: u32,
    pub tex_height: u32,
    pub capture_bounds: [u32; 4],
}

#[cfg(windows)]
fn bounds(quad: &Quad) -> Bounds {
    [
        quad.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min),
        quad.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min),
        quad.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max),
        quad.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max),
    ]
}

#[cfg(windows)]
fn rectangle([l, t, r, b]: Bounds) -> Quad {
    [[l, t], [r, t], [r, b], [l, b]]
}

#[cfg(windows)]
fn edge(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(windows)]
fn clamp_quad_to_surface(mut quad: Quad, tex_w: f32, tex_h: f32) -> Quad {
    let [l, t, r, b] = bounds(&quad);
    let dx = if l < 4.0 {
        4.0 - l
    } else if r > tex_w - 4.0 {
        (tex_w - 4.0) - r
    } else {
        0.0
    };
    let dy = if t < 4.0 {
        4.0 - t
    } else if b > tex_h - 4.0 {
        (tex_h - 4.0) - b
    } else {
        0.0
    };
    for p in &mut quad {
        p[0] = (p[0] + dx).clamp(4.0, tex_w - 4.0);
        p[1] = (p[1] + dy).clamp(4.0, tex_h - 4.0);
    }
    quad
}

#[cfg(windows)]
fn tokenize(paragraph: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0usize;
    let mut in_ws = None;
    for (idx, ch) in paragraph.char_indices() {
        let ws = ch.is_whitespace();
        match in_ws {
            None => in_ws = Some(ws),
            Some(prev) if prev != ws => {
                tokens.push(&paragraph[start..idx]);
                start = idx;
                in_ws = Some(ws);
            }
            Some(_) => {}
        }
    }
    if start < paragraph.len() {
        tokens.push(&paragraph[start..]);
    }
    tokens
}

#[cfg(windows)]
fn wrap_text(
    text: &str,
    width: f32,
    font_size: f32,
    max_lines: usize,
    measure: &mut impl FnMut(&str, f32) -> f32,
) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for token in tokenize(paragraph) {
            let prev_len = line.len();
            line.push_str(token);
            if measure(&line, font_size) <= width {
                continue;
            }
            line.truncate(prev_len);
            if !line.trim().is_empty() {
                lines.push(line.trim_end().to_owned());
                line.clear();
            }
            if lines.len() >= max_lines {
                return None;
            }
            if token.trim().is_empty() {
                continue;
            }
            let mut offsets: Vec<usize> = token.char_indices().map(|(i, _)| i).collect();
            offsets.push(token.len());
            let mut start = 0usize;
            while start + 1 < offsets.len() {
                let tail = &token[offsets[start]..];
                if measure(tail, font_size) <= width {
                    line.push_str(tail);
                    break;
                }
                let (mut lo, mut hi) = (start + 1, offsets.len() - 1);
                let mut fit = start;
                while lo <= hi {
                    let mid = (lo + hi) / 2;
                    if measure(&token[offsets[start]..offsets[mid]], font_size) <= width {
                        fit = mid;
                        lo = mid + 1;
                    } else {
                        hi = mid - 1;
                    }
                }
                if fit == start || lines.len() + 1 >= max_lines {
                    return None;
                }
                lines.push(token[offsets[start]..offsets[fit]].to_owned());
                start = fit;
            }
        }
        lines.push(line.trim_end().to_owned());
        if lines.len() > max_lines {
            return None;
        }
    }
    Some(lines)
}

#[cfg(windows)]
struct FittedText {
    font_size: f32,
    lines: Vec<String>,
    height: f32,
}

#[cfg(windows)]
fn fit_at_size(
    text: &str,
    width: f32,
    max_height: f32,
    font_size: f32,
    measure: &mut impl FnMut(&str, f32) -> f32,
) -> Option<FittedText> {
    let pad = card_padding(font_size);
    if width <= pad * 2.0 || max_height <= pad * 2.0 {
        return None;
    }
    let max_lines = ((max_height - pad * 2.0) / (font_size * LINE_HEIGHT)).floor() as usize;
    if max_lines < 1 {
        return None;
    }
    let lines = wrap_text(text, width - pad * 2.0, font_size, max_lines, measure)?;
    Some(FittedText {
        font_size,
        height: lines.len() as f32 * font_size * LINE_HEIGHT + pad * 2.0,
        lines,
    })
}

#[cfg(windows)]
fn fit_text_continuous(
    text: &str,
    width: f32,
    height: f32,
    min_font: f32,
    max_font: f32,
    measure: &mut impl FnMut(&str, f32) -> f32,
) -> Option<FittedText> {
    let mut lo = min_font;
    let mut hi = max_font.max(min_font);
    let mut best = fit_at_size(text, width, height, lo, measure)?;
    if let Some(top) = fit_at_size(text, width, height, hi, measure) {
        return Some(top);
    }
    for _ in 0..7 {
        let mid = (lo + hi) * 0.5;
        if let Some(cand) = fit_at_size(text, width, height, mid, measure) {
            best = cand;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(best)
}

/// Validates and computes a 3x3 projective homography mapping `[0..width, 0..height]` -> `quad`.
/// Returns `Some([h00, h01, h02, h10, h11, h12, h20, h21, 1.0])` (row-major).
#[cfg_attr(
    not(any(windows, all(linux_vr, target_arch = "x86_64"))),
    allow(dead_code)
)]
pub fn quad_homography(quad: &Quad, width: f32, height: f32) -> Option<[f32; 9]> {
    if !quad.iter().flatten().all(|v| v.is_finite()) || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let [a, b, c, d] = *quad;
    let dx1 = b[0] - c[0];
    let dx2 = d[0] - c[0];
    let dx3 = a[0] - b[0] + c[0] - d[0];
    let dy1 = b[1] - c[1];
    let dy2 = d[1] - c[1];
    let dy3 = a[1] - b[1] + c[1] - d[1];
    let denom = dx1 * dy2 - dx2 * dy1;
    if denom.abs() < 1e-5 {
        return None;
    }
    let g = (dx3 * dy2 - dx2 * dy3) / denom;
    let h = (dx1 * dy3 - dx3 * dy1) / denom;
    if [1.0, 1.0 + g, 1.0 + h, 1.0 + g + h]
        .iter()
        .any(|v| *v <= 1e-5)
    {
        return None;
    }
    Some([
        (b[0] - a[0] + g * b[0]) / width,
        (d[0] - a[0] + h * d[0]) / height,
        a[0],
        (b[1] - a[1] + g * b[1]) / width,
        (d[1] - a[1] + h * d[1]) / height,
        a[1],
        g / width,
        h / height,
        1.0,
    ])
}

#[cfg(windows)]
pub fn layout_ocr_scene(
    scene: &OcrScene,
    measure: &mut impl FnMut(&str, f32) -> f32,
) -> OcrSceneLayout {
    let (tex_width, tex_height) = scene_texture_size(scene.aspect);
    let (tw, th) = (tex_width as f32, tex_height as f32);
    if scene.blocks.len() > 256 {
        let mut seen = HashSet::new();
        let unplaced = scene
            .blocks
            .iter()
            .filter_map(|b| seen.insert(b.id).then_some(b.id))
            .collect();
        return OcrSceneLayout {
            cards: Vec::new(),
            unplaced,
            tex_width,
            tex_height,
            capture_bounds: [0, 0, tex_width, tex_height],
        };
    }

    let scale_quad = |quad: &Quad| -> Quad { quad.map(|[x, y]| [x * tw, y * th]) };

    let mut cards = Vec::new();
    let mut unplaced = Vec::new();
    let mut orig_centers = Vec::new();

    for b in &scene.blocks {
        let raw_quad = scale_quad(&b.quad);
        let src_w = ((edge(raw_quad[0], raw_quad[1]) + edge(raw_quad[3], raw_quad[2])) * 0.5)
            .clamp(1.0, tw - 8.0);
        let src_h = ((edge(raw_quad[0], raw_quad[3]) + edge(raw_quad[1], raw_quad[2])) * 0.5)
            .clamp(1.0, th - 8.0);
        let [l, t, r, bt] = bounds(&raw_quad);
        let cx = (l + r) * 0.5;
        let cy = (t + bt) * 0.5;

        // Vertical strip adaptation: widen narrow vertical boxes gently so horizontal translations stay centered.
        let is_vertical_strip = src_h > src_w * 1.8 && src_w < 80.0;
        let (try_quad, try_w, try_h) = if is_vertical_strip {
            let expanded_w = (src_w * 2.4).min(220.0).min(tw - 8.0);
            let q = clamp_quad_to_surface(
                rectangle([
                    cx - expanded_w * 0.5,
                    cy - src_h * 0.5,
                    cx + expanded_w * 0.5,
                    cy + src_h * 0.5,
                ]),
                tw,
                th,
            );
            (q, expanded_w, src_h)
        } else {
            (clamp_quad_to_surface(raw_quad, tw, th), src_w, src_h)
        };

        let max_font = (try_h * 0.82).clamp(12.0, 96.0);
        let in_place = quad_homography(&try_quad, try_w, try_h)
            .and_then(|_| fit_text_continuous(&b.text, try_w, try_h, 10.0, max_font, measure));

        if let Some(fitted) = in_place {
            orig_centers.push(cy);
            cards.push(OcrCard {
                id: b.id,
                quad: try_quad,
                width: try_w,
                height: try_h,
                font_size: fitted.font_size,
                lines: fitted.lines,
            });
            continue;
        }

        // Level 2: Grow card height (and up to +25% width) centered in-place on the source quad.
        let mut placed = false;
        let max_h = (th - 8.0).max(16.0);
        for (grow_w, font) in [
            ((try_w * 1.25).clamp(try_w.max(120.0), tw - 8.0), 14.0),
            ((try_w * 1.25).clamp(try_w.max(120.0), tw - 8.0), 12.0),
        ] {
            if let Some(fitted) = fit_at_size(&b.text, grow_w, max_h, font, measure) {
                let card_h = fitted.height.max(try_h).min(max_h);
                let q = clamp_quad_to_surface(
                    rectangle([
                        cx - grow_w * 0.5,
                        cy - card_h * 0.5,
                        cx + grow_w * 0.5,
                        cy + card_h * 0.5,
                    ]),
                    tw,
                    th,
                );
                if quad_homography(&q, grow_w, card_h).is_some() {
                    orig_centers.push(cy);
                    cards.push(OcrCard {
                        id: b.id,
                        quad: q,
                        width: grow_w,
                        height: card_h,
                        font_size: fitted.font_size,
                        lines: fitted.lines,
                    });
                    placed = true;
                    break;
                }
            }
        }
        if !placed {
            unplaced.push(b.id);
        }
    }

    // Local 1D vertical spring relaxation: separate overlapping cards without horizontal drift.
    const GAP: f32 = 4.0;
    for _ in 0..12 {
        let mut moved = false;
        for i in 0..cards.len() {
            for j in (i + 1)..cards.len() {
                let bi = bounds(&cards[i].quad);
                let bj = bounds(&cards[j].quad);
                if bi[2] <= bj[0] || bj[2] <= bi[0] {
                    continue;
                }
                let ci = (bi[1] + bi[3]) * 0.5;
                let cj = (bj[1] + bj[3]) * 0.5;
                let (top_idx, bot_idx, b_top, b_bot) = if ci <= cj {
                    (i, j, bi, bj)
                } else {
                    (j, i, bj, bi)
                };
                let overlap = (b_top[3] + GAP) - b_bot[1];
                if overlap <= 0.5 {
                    continue;
                }
                let half = overlap * 0.5;
                let max_shift_top = (cards[top_idx].height * 1.2).max(72.0);
                let max_shift_bot = (cards[bot_idx].height * 1.2).max(72.0);

                let top_min_dy = (4.0 - b_top[1])
                    .max((orig_centers[top_idx] - max_shift_top) - (b_top[1] + b_top[3]) * 0.5);
                let dy_top = (-half).max(top_min_dy).min(0.0);

                let bot_max_dy = ((th - 4.0) - b_bot[3])
                    .min((orig_centers[bot_idx] + max_shift_bot) - (b_bot[1] + b_bot[3]) * 0.5);
                let dy_bot = half.min(bot_max_dy).max(0.0);

                if dy_top.abs() > 0.1 || dy_bot.abs() > 0.1 {
                    for p in &mut cards[top_idx].quad {
                        p[1] += dy_top;
                    }
                    for p in &mut cards[bot_idx].quad {
                        p[1] += dy_bot;
                    }
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }

    let capture_bounds = if cards.is_empty() {
        [0, 0, 1, 1]
    } else {
        let mut cb = [tex_width, tex_height, 0u32, 0u32];
        for card in &cards {
            for [x, y] in card.quad {
                cb[0] = cb[0].min((x.floor() as i32 - 4).max(0) as u32);
                cb[1] = cb[1].min((y.floor() as i32 - 4).max(0) as u32);
                cb[2] = cb[2].max((x.ceil() as i32 + 4).min(tex_width as i32) as u32);
                cb[3] = cb[3].max((y.ceil() as i32 + 4).min(tex_height as i32) as u32);
            }
        }
        cb
    };

    let mut seen = HashSet::new();
    unplaced.retain(|id| seen.insert(*id));

    OcrSceneLayout {
        cards,
        unplaced,
        tex_width,
        tex_height,
        capture_bounds,
    }
}
