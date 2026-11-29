use super::{
    ocr_capture::{EyeCapture, eye_ray},
    transform,
};

#[derive(Clone, Copy)]
pub struct StereoPoint {
    #[cfg_attr(not(test), allow(dead_code))]
    pub pixel: [f32; 2],
    pub point_eye0: [f32; 3],
    pub confidence: f32,
}

pub struct StereoDepthMap {
    pub block_points: Vec<Vec<StereoPoint>>,
    pub vertical_residual_median_px: f32,
    pub total_samples: usize,
    pub total_matched: usize,
}

struct GrayImage {
    width: usize,
    height: usize,
    luma: Vec<u8>,
}

impl GrayImage {
    fn from_eye(eye: &EyeCapture) -> Option<Self> {
        let w = eye.image.width as usize;
        let h = eye.image.height as usize;
        if w < 16 || h < 16 || eye.image.pixels.len() != w * h * 4 {
            return None;
        }
        let mut luma = Vec::with_capacity(w * h);
        for px in eye.image.pixels.as_chunks::<4>().0 {
            let y = ((77 * px[0] as u32 + 150 * px[1] as u32 + 29 * px[2] as u32) >> 8) as u8;
            luma.push(y);
        }
        Some(Self {
            width: w,
            height: h,
            luma,
        })
    }

    #[inline]
    fn get(&self, x: usize, y: usize) -> u8 {
        self.luma[y * self.width + x]
    }

    fn sample_bilinear(&self, px: f32, py: f32) -> f32 {
        let fx = (px - 0.5).clamp(0.0, (self.width - 1) as f32);
        let fy = (py - 0.5).clamp(0.0, (self.height - 1) as f32);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let top = self.get(x0, y0) as f32 * (1.0 - tx) + self.get(x1, y0) as f32 * tx;
        let bot = self.get(x0, y1) as f32 * (1.0 - tx) + self.get(x1, y1) as f32 * tx;
        top * (1.0 - ty) + bot * ty
    }

    fn downsample_2x(&self) -> Self {
        let w = (self.width / 2).max(1);
        let h = (self.height / 2).max(1);
        let mut luma = Vec::with_capacity(w * h);
        for y in 0..h {
            let sy = y * 2;
            for x in 0..w {
                let sx = x * 2;
                let sum = self.get(sx, sy) as u16
                    + self.get(sx + 1, sy) as u16
                    + self.get(sx, sy + 1) as u16
                    + self.get(sx + 1, sy + 1) as u16;
                luma.push((sum >> 2) as u8);
            }
        }
        Self {
            width: w,
            height: h,
            luma,
        }
    }
}

struct CensusPyramid {
    width: usize,
    height: usize,
    codes: Vec<u32>,
}

impl CensusPyramid {
    fn build(gray: &GrayImage, scale: usize) -> Self {
        let small;
        let img = if scale == 2 {
            small = gray.downsample_2x();
            &small
        } else {
            gray
        };
        let (w, h) = (img.width, img.height);
        let mut codes = vec![0u32; w * h];
        for y in 2..h.saturating_sub(2) {
            for x in 2..w.saturating_sub(2) {
                let center = img.get(x, y);
                let mut bits = 0u32;
                let mut bit = 0u32;
                for dy in -2_isize..=2 {
                    let ry = (y as isize + dy) as usize;
                    for dx in -2_isize..=2 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let rx = (x as isize + dx) as usize;
                        if img.get(rx, ry) > center {
                            bits |= 1u32 << bit;
                        }
                        bit += 1;
                    }
                }
                codes[y * w + x] = bits;
            }
        }
        Self {
            width: w,
            height: h,
            codes,
        }
    }

    fn cost_3x3(&self, other: &Self, x0: usize, y0: usize, x1: usize, y1: usize) -> u32 {
        if x0 < 3
            || y0 < 3
            || x0 + 3 >= self.width
            || y0 + 3 >= self.height
            || x1 < 3
            || y1 < 3
            || x1 + 3 >= other.width
            || y1 + 3 >= other.height
        {
            return u32::MAX;
        }
        let mut sum = 0u32;
        for dy in -1_isize..=1 {
            let r0 = (y0 as isize + dy) as usize * self.width;
            let r1 = (y1 as isize + dy) as usize * other.width;
            for dx in -1_isize..=1 {
                let c0 = self.codes[r0 + (x0 as isize + dx) as usize];
                let c1 = other.codes[r1 + (x1 as isize + dx) as usize];
                sum += (c0 ^ c1).count_ones();
            }
        }
        sum
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = dot(v, v).sqrt();
    (len.is_finite() && len > 1e-6).then(|| [v[0] / len, v[1] / len, v[2] / len])
}

fn transform_point(m: &[[f32; 4]; 3], p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    ]
}

fn project_eye(eye: &EyeCapture, p: [f32; 3]) -> Option<[f32; 2]> {
    if p[2] >= -0.05 || !p.iter().all(|v| v.is_finite()) {
        return None;
    }
    let [l, r, t, b] = eye.projection;
    Some([
        (p[0] / -p[2] - l) / (r - l) * eye.image.width as f32,
        (-p[1] / -p[2] - t) / (b - t) * eye.image.height as f32,
    ])
}

fn clip_segment_to_rect(
    p0: [f32; 2],
    p1: [f32; 2],
    [min_x, min_y, max_x, max_y]: [f32; 4],
) -> Option<([f32; 2], [f32; 2])> {
    let dx = p1[0] - p0[0];
    let dy = p1[1] - p0[1];
    let mut t0 = 0.0_f32;
    let mut t1 = 1.0_f32;
    for (p, q) in [
        (-dx, p0[0] - min_x),
        (dx, max_x - p0[0]),
        (-dy, p0[1] - min_y),
        (dy, max_y - p0[1]),
    ] {
        if p.abs() < 1e-6 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((
        [p0[0] + t0 * dx, p0[1] + t0 * dy],
        [p0[0] + t1 * dx, p0[1] + t1 * dy],
    ))
}

fn triangulate_eye0(
    eye0: &EyeCapture,
    eye1: &EyeCapture,
    eye1_to_eye0: &[[f32; 4]; 3],
    p0: [f32; 2],
    p1: [f32; 2],
) -> Option<[f32; 3]> {
    let d0 = normalize(eye_ray(eye0, p0)?)?;
    let r1_local = normalize(eye_ray(eye1, p1)?)?;
    let o1 = [eye1_to_eye0[0][3], eye1_to_eye0[1][3], eye1_to_eye0[2][3]];
    let d1 = normalize([
        eye1_to_eye0[0][0] * r1_local[0]
            + eye1_to_eye0[0][1] * r1_local[1]
            + eye1_to_eye0[0][2] * r1_local[2],
        eye1_to_eye0[1][0] * r1_local[0]
            + eye1_to_eye0[1][1] * r1_local[1]
            + eye1_to_eye0[1][2] * r1_local[2],
        eye1_to_eye0[2][0] * r1_local[0]
            + eye1_to_eye0[2][1] * r1_local[1]
            + eye1_to_eye0[2][2] * r1_local[2],
    ])?;
    let c = dot(d0, d1);
    let denom = 1.0 - c * c;
    if denom <= 1e-6 {
        return None;
    }
    let t0 = (dot(o1, d0) - c * dot(o1, d1)) / denom;
    let t1 = c * t0 - dot(o1, d1);
    if t0 <= 0.15 || t1 <= 0.15 {
        return None;
    }
    let a = [d0[0] * t0, d0[1] * t0, d0[2] * t0];
    let b = [o1[0] + d1[0] * t1, o1[1] + d1[1] * t1, o1[2] + d1[2] * t1];
    let gap_sq = (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
    if gap_sq > (0.03 + t0 * 0.008).powi(2) {
        return None;
    }
    let pt = [
        (a[0] + b[0]) * 0.5,
        (a[1] + b[1]) * 0.5,
        (a[2] + b[2]) * 0.5,
    ];
    (pt.iter().all(|v| v.is_finite()) && (0.20..=20.0).contains(&-pt[2])).then_some(pt)
}

fn sample_block_features(
    gray: &GrayImage,
    fragments: &[[[f32; 2]; 4]],
    budget: usize,
) -> Vec<[f32; 2]> {
    if fragments.is_empty() || budget == 0 {
        return Vec::new();
    }
    let per_frag = (budget / fragments.len()).clamp(4, 24);
    let mut out = Vec::with_capacity(budget);
    let w = gray.width as isize;
    let h = gray.height as isize;
    for quad in fragments {
        let qw = (quad[1][0] - quad[0][0]).hypot(quad[1][1] - quad[0][1]);
        let qh = (quad[3][0] - quad[0][0]).hypot(quad[3][1] - quad[0][1]);
        if qw < 4.0 || qh < 4.0 {
            continue;
        }
        let cols = ((qw / qh.max(8.0) * 2.0).round() as usize).clamp(3, 12);
        let rows = (per_frag / cols).clamp(2, 4);
        for ry in 0..rows {
            let v = (ry as f32 + 0.5) / rows as f32;
            let v_pad = -0.10 + v * 1.20;
            for rx in 0..cols {
                if out.len() >= budget {
                    return out;
                }
                let u = (rx as f32 + 0.5) / cols as f32;
                let u_pad = -0.05 + u * 1.10;
                let cx = (1.0 - v_pad) * ((1.0 - u_pad) * quad[0][0] + u_pad * quad[1][0])
                    + v_pad * ((1.0 - u_pad) * quad[3][0] + u_pad * quad[2][0]);
                let cy = (1.0 - v_pad) * ((1.0 - u_pad) * quad[0][1] + u_pad * quad[1][1])
                    + v_pad * ((1.0 - u_pad) * quad[3][1] + u_pad * quad[2][1]);
                let ix = cx.round() as isize;
                let iy = cy.round() as isize;
                let mut best_grad = 17_i32;
                let mut best_pt = None;
                for dy in -3_isize..=3 {
                    let py = iy + dy;
                    if py < 6 || py >= h - 6 {
                        continue;
                    }
                    for dx in -3_isize..=3 {
                        let px = ix + dx;
                        if px < 6 || px >= w - 6 {
                            continue;
                        }
                        let (ux, uy) = (px as usize, py as usize);
                        let gx = (gray.get(ux + 1, uy) as i32 - gray.get(ux - 1, uy) as i32).abs();
                        let gy = (gray.get(ux, uy + 1) as i32 - gray.get(ux, uy - 1) as i32).abs();
                        let grad = gx + gy;
                        if grad > best_grad {
                            best_grad = grad;
                            best_pt = Some([px as f32 + 0.5, py as f32 + 0.5]);
                        }
                    }
                }
                if let Some(pt) = best_pt {
                    out.push(pt);
                }
            }
        }
    }
    out
}

pub fn estimate_block_depths(
    eyes: &[&EyeCapture; 2],
    block_fragments: &[Vec<[[f32; 2]; 4]>],
) -> StereoDepthMap {
    let mut empty = StereoDepthMap {
        block_points: vec![Vec::new(); block_fragments.len()],
        vertical_residual_median_px: 0.0,
        total_samples: 0,
        total_matched: 0,
    };
    let (Some(g0), Some(g1)) = (GrayImage::from_eye(eyes[0]), GrayImage::from_eye(eyes[1])) else {
        return empty;
    };
    let scale = if g0.width.max(g0.height) >= 480 && g1.width.max(g1.height) >= 480 {
        2
    } else {
        1
    };
    let c0 = CensusPyramid::build(&g0, scale);
    let c1 = CensusPyramid::build(&g1, scale);

    let eye0_to_eye1 = transform::compose(
        eyes[1].tracking_to_eye(),
        transform::compose(eyes[0].head_pose, eyes[0].eye_to_head),
    );
    let eye1_to_eye0 = transform::inverse(eye0_to_eye1);

    let per_block_cap = if block_fragments.is_empty() {
        0
    } else {
        (600 / block_fragments.len()).clamp(12, 48)
    };
    let margin1 = 6.0_f32;
    let rect1 = [
        margin1,
        margin1,
        g1.width as f32 - margin1,
        g1.height as f32 - margin1,
    ];
    let rect0 = [
        6.0_f32,
        6.0_f32,
        g0.width as f32 - 6.0_f32,
        g0.height as f32 - 6.0_f32,
    ];

    const HW: isize = 4;
    const HH: isize = 3;
    const PATCH_LEN: usize = 9 * 7;

    let mut vert_errs = Vec::new();
    for (bi, frags) in block_fragments.iter().enumerate() {
        let samples = sample_block_features(&g0, frags, per_block_cap);
        empty.total_samples += samples.len();
        let mut pts = Vec::new();
        for p0 in samples {
            let Some(r0) = eye_ray(eyes[0], p0).and_then(normalize) else {
                continue;
            };
            let Some(p_far) = project_eye(
                eyes[1],
                transform_point(&eye0_to_eye1, r0.map(|v| v * 20.0)),
            ) else {
                continue;
            };
            // Step back along inverse depth if 0.25m projects behind Eye 1.
            let p_near = [0.25_f32, 0.35, 0.50].into_iter().find_map(|d| {
                project_eye(eyes[1], transform_point(&eye0_to_eye1, r0.map(|v| v * d)))
            });
            let Some(p_near) = p_near else {
                continue;
            };
            let Some((s_start, s_end)) = clip_segment_to_rect(p_far, p_near, rect1) else {
                continue;
            };
            let seg_dx = s_end[0] - s_start[0];
            let seg_dy = s_end[1] - s_start[1];
            let seg_len = seg_dx.hypot(seg_dy);
            if seg_len < 2.0 {
                continue;
            }
            let epi = [seg_dx / seg_len, seg_dy / seg_len];
            let perp = [-epi[1], epi[0]];

            let cx0 = (p0[0] / scale as f32).floor() as usize;
            let cy0 = (p0[1] / scale as f32).floor() as usize;
            let step_px = scale as f32;
            let steps = (seg_len / step_px).ceil().clamp(2.0, 600.0) as usize;
            let actual_step = seg_len / steps as f32;

            let mut step_costs = Vec::with_capacity(steps + 1);
            let mut best_idx = 0usize;
            let mut best_cost = u32::MAX;
            let mut best_pt1 = s_start;
            for s in 0..=steps {
                let dist = s as f32 * actual_step;
                let bx = s_start[0] + epi[0] * dist;
                let by = s_start[1] + epi[1] * dist;
                let mut local_best = u32::MAX;
                let mut local_pt = [bx, by];
                for dv in -1_isize..=1 {
                    let px = bx + perp[0] * (dv as f32 * step_px);
                    let py = by + perp[1] * (dv as f32 * step_px);
                    if px < rect1[0] || px >= rect1[2] || py < rect1[1] || py >= rect1[3] {
                        continue;
                    }
                    let cx1 = (px / scale as f32).floor() as usize;
                    let cy1 = (py / scale as f32).floor() as usize;
                    let cost = c0.cost_3x3(&c1, cx0, cy0, cx1, cy1);
                    if cost < local_best {
                        local_best = cost;
                        local_pt = [px, py];
                    }
                }
                step_costs.push(local_best);
                if local_best < best_cost {
                    best_cost = local_best;
                    best_idx = s;
                    best_pt1 = local_pt;
                }
            }
            if best_cost > 84 {
                continue;
            }
            let min_sep = if scale == 1 { 4 } else { 3 };
            let second_cost = step_costs
                .iter()
                .enumerate()
                .filter(|(idx, _)| idx.abs_diff(best_idx) >= min_sep)
                .map(|(_, &cost)| cost)
                .min()
                .unwrap_or(u32::MAX);
            if second_cost < best_cost + 12 {
                continue;
            }

            // Left-Right Consistency (LRC) check around p0 along the reverse epipolar line.
            let Some(r1) = eye_ray(eyes[1], best_pt1).and_then(normalize) else {
                continue;
            };
            let (Some(rev_far), Some(rev_near)) = (
                project_eye(
                    eyes[0],
                    transform_point(&eye1_to_eye0, r1.map(|v| v * 20.0)),
                ),
                project_eye(
                    eyes[0],
                    transform_point(&eye1_to_eye0, r1.map(|v| v * 0.25)),
                ),
            ) else {
                continue;
            };
            let rev_len = (rev_near[0] - rev_far[0]).hypot(rev_near[1] - rev_far[1]);
            if rev_len < 1.0 {
                continue;
            }
            let rev_epi = [
                (rev_near[0] - rev_far[0]) / rev_len,
                (rev_near[1] - rev_far[1]) / rev_len,
            ];
            let cx1 = (best_pt1[0] / scale as f32).floor() as usize;
            let cy1 = (best_pt1[1] / scale as f32).floor() as usize;
            let mut rev_best_cost = u32::MAX;
            let mut rev_best_dt = 99_isize;
            for dt in -4_isize..=4 {
                let rx = p0[0] + rev_epi[0] * (dt as f32 * step_px);
                let ry = p0[1] + rev_epi[1] * (dt as f32 * step_px);
                if rx < rect0[0] || rx >= rect0[2] || ry < rect0[1] || ry >= rect0[3] {
                    continue;
                }
                let rcx = (rx / scale as f32).floor() as usize;
                let rcy = (ry / scale as f32).floor() as usize;
                let cost = c1.cost_3x3(&c0, cx1, cy1, rcx, rcy);
                if cost < rev_best_cost {
                    rev_best_cost = cost;
                    rev_best_dt = dt;
                }
            }
            if rev_best_cost == u32::MAX || rev_best_dt.abs() > 1 {
                continue;
            }

            // Stage 2: Fine 9x7 full-res ZNCC search around coarse match.
            let mut tmpl = [0.0_f32; PATCH_LEN];
            let mut mean_a = 0.0_f32;
            let mut k = 0usize;
            for dy in -HH..=HH {
                for dx in -HW..=HW {
                    let v = g0.sample_bilinear(p0[0] + dx as f32, p0[1] + dy as f32);
                    tmpl[k] = v;
                    mean_a += v;
                    k += 1;
                }
            }
            mean_a /= PATCH_LEN as f32;
            let var_a: f32 = tmpl.iter().map(|v| (v - mean_a).powi(2)).sum();
            if var_a < 20.0 * PATCH_LEN as f32 {
                continue;
            }

            let mut zncc_grid = [[-1.0_f32; 9]; 3];
            let mut best_zncc = -1.0_f32;
            let mut best_t = 4usize;
            let mut best_v = 1usize;
            for (vi, dv) in (-1_isize..=1).enumerate() {
                for (ti, dt) in (-4_isize..=4).enumerate() {
                    let cx = best_pt1[0] + epi[0] * dt as f32 + perp[0] * dv as f32;
                    let cy = best_pt1[1] + epi[1] * dt as f32 + perp[1] * dv as f32;
                    if cx < 5.0
                        || cx >= g1.width as f32 - 5.0
                        || cy < 5.0
                        || cy >= g1.height as f32 - 5.0
                    {
                        continue;
                    }
                    let mut samples1 = [0.0_f32; PATCH_LEN];
                    let mut mean_b = 0.0_f32;
                    let mut idx = 0usize;
                    for dy in -HH..=HH {
                        for dx in -HW..=HW {
                            let val = g1.sample_bilinear(cx + dx as f32, cy + dy as f32);
                            samples1[idx] = val;
                            mean_b += val;
                            idx += 1;
                        }
                    }
                    mean_b /= PATCH_LEN as f32;
                    let mut num = 0.0_f32;
                    let mut var_b = 0.0_f32;
                    for i in 0..PATCH_LEN {
                        let db = samples1[i] - mean_b;
                        num += (tmpl[i] - mean_a) * db;
                        var_b += db * db;
                    }
                    let denom = (var_a * var_b).sqrt();
                    if denom > 1e-3 {
                        let score = num / denom;
                        zncc_grid[vi][ti] = score;
                        if score > best_zncc {
                            best_zncc = score;
                            best_t = ti;
                            best_v = vi;
                        }
                    }
                }
            }
            if best_zncc < 0.72 {
                continue;
            }
            let sub_t = if best_t > 0 && best_t < 8 {
                let (s0, s1, s2) = (
                    zncc_grid[best_v][best_t - 1],
                    best_zncc,
                    zncc_grid[best_v][best_t + 1],
                );
                let denom = 2.0 * (s0 - 2.0 * s1 + s2);
                if denom.abs() > 1e-6 {
                    ((s0 - s2) / denom).clamp(-0.5, 0.5)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let shift_t = (best_t as f32 - 4.0) + sub_t;
            let shift_v = best_v as f32 - 1.0;
            let p1_refined = [
                best_pt1[0] + epi[0] * shift_t + perp[0] * shift_v,
                best_pt1[1] + epi[1] * shift_t + perp[1] * shift_v,
            ];
            let Some(point_eye0) =
                triangulate_eye0(eyes[0], eyes[1], &eye1_to_eye0, p0, p1_refined)
            else {
                continue;
            };
            let ideal_len = (p_near[0] - p_far[0]).hypot(p_near[1] - p_far[1]);
            let vertical_err_px = if ideal_len > 1e-3 {
                ((p1_refined[0] - p_far[0]) * -(p_near[1] - p_far[1])
                    + (p1_refined[1] - p_far[1]) * (p_near[0] - p_far[0]))
                    .abs()
                    / ideal_len
            } else {
                0.0
            };
            vert_errs.push(vertical_err_px);
            empty.total_matched += 1;
            pts.push(StereoPoint {
                pixel: p0,
                point_eye0,
                confidence: best_zncc,
            });
        }
        empty.block_points[bi] = pts;
    }

    if !vert_errs.is_empty() {
        vert_errs.sort_by(f32::total_cmp);
        empty.vertical_residual_median_px = vert_errs[vert_errs.len() / 2];
        if empty.vertical_residual_median_px > 1.5 {
            tracing::warn!(
                vertical_residual_median_px = empty.vertical_residual_median_px,
                matched = empty.total_matched,
                "High stereo epipolar vertical residual (possible eye frame desync)"
            );
        }
    }
    empty
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::vr_overlay::renderer::Texture;

    pub(crate) fn make_textured_stereo(
        depth: f32,
        tilt: [f32; 2],
        quad_eye0: [[f32; 2]; 4],
        uniform: bool,
    ) -> [EyeCapture; 2] {
        let (w, h) = (320u32, 240u32);
        let raw_proj = [[-1.0, 1.0, -0.75, 0.75], [-1.0, 1.0, -0.75, 0.75]];
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let mut eyes: [EyeCapture; 2] = std::array::from_fn(|i| EyeCapture {
            image: Texture {
                width: w,
                height: h,
                pixels: vec![128; w as usize * h as usize * 4],
            },
            projection: super::super::ocr_capture::projection_from_openvr(raw_proj[i]),
            eye_to_head: transform::matrix(
                0.,
                0.,
                0.,
                [if i == 0 { -0.032 } else { 0.032 }, 0., 0.],
            ),
            head_pose: head,
        });
        if uniform {
            return eyes;
        }
        // Paint high-contrast non-periodic pseudo-random texture projected from the 3D plane onto both eyes.
        let [l0, r0, t0, b0] = eyes[0].projection;
        let p_center_ray = eye_ray(&eyes[0], [160.0, 120.0]).unwrap();
        let center_z = -depth;
        let normal = normalize([-tilt[0], -tilt[1], 1.0]).unwrap();
        let center_3d = [p_center_ray[0] * depth, p_center_ray[1] * depth, center_z];
        let eye0_to_eye1 = transform::compose(
            eyes[1].tracking_to_eye(),
            transform::compose(eyes[0].head_pose, eyes[0].eye_to_head),
        );
        for y in 0..h {
            for x in 0..w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                // Only paint inside/around quad bounds to avoid wasted work.
                let min_x = quad_eye0.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min) - 24.0;
                let max_x = quad_eye0
                    .iter()
                    .map(|p| p[0])
                    .fold(f32::NEG_INFINITY, f32::max)
                    + 24.0;
                let min_y = quad_eye0.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min) - 24.0;
                let max_y = quad_eye0
                    .iter()
                    .map(|p| p[1])
                    .fold(f32::NEG_INFINITY, f32::max)
                    + 24.0;
                if px < min_x || px > max_x || py < min_y || py > max_y {
                    continue;
                }
                let ray = [
                    l0 + (r0 - l0) * px / w as f32,
                    -(t0 + (b0 - t0) * py / h as f32),
                    -1.0,
                ];
                let t = dot(normal, center_3d) / dot(normal, ray);
                let world = [ray[0] * t, ray[1] * t, ray[2] * t];
                let val = synthetic_luma(world);
                let off0 = (y as usize * w as usize + x as usize) * 4;
                eyes[0].image.pixels[off0..off0 + 4].copy_from_slice(&[val, val, val, 255]);
            }
        }
        // Render eye1 by raycasting each eye1 pixel onto the same 3D plane in eye0 space.
        let eye1_to_eye0 = transform::inverse(eye0_to_eye1);
        let o1 = [eye1_to_eye0[0][3], eye1_to_eye0[1][3], eye1_to_eye0[2][3]];
        let [l1, r1, t1, b1] = eyes[1].projection;
        for y in 0..h {
            for x in 0..w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let ray1 = [
                    l1 + (r1 - l1) * px / w as f32,
                    -(t1 + (b1 - t1) * py / h as f32),
                    -1.0,
                ];
                let d0 = [
                    eye1_to_eye0[0][0] * ray1[0]
                        + eye1_to_eye0[0][1] * ray1[1]
                        + eye1_to_eye0[0][2] * ray1[2],
                    eye1_to_eye0[1][0] * ray1[0]
                        + eye1_to_eye0[1][1] * ray1[1]
                        + eye1_to_eye0[1][2] * ray1[2],
                    eye1_to_eye0[2][0] * ray1[0]
                        + eye1_to_eye0[2][1] * ray1[1]
                        + eye1_to_eye0[2][2] * ray1[2],
                ];
                let t = (dot(normal, center_3d) - dot(normal, o1)) / dot(normal, d0);
                if t <= 0.1 {
                    continue;
                }
                let world = [o1[0] + d0[0] * t, o1[1] + d0[1] * t, o1[2] + d0[2] * t];
                let val = synthetic_luma(world);
                let off1 = (y as usize * w as usize + x as usize) * 4;
                eyes[1].image.pixels[off1..off1 + 4].copy_from_slice(&[val, val, val, 255]);
            }
        }
        eyes
    }

    fn synthetic_luma(world: [f32; 3]) -> u8 {
        fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
            let hash = |ix: i32, iy: i32| -> f32 {
                let mut h = (ix as u32).wrapping_mul(374_761_393)
                    ^ (iy as u32).wrapping_mul(668_265_263)
                    ^ seed.wrapping_mul(2_246_822_519);
                h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
                ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
            };
            let ix = x.floor() as i32;
            let iy = y.floor() as i32;
            let fx = x - ix as f32;
            let fy = y - iy as f32;
            let ux = fx * fx * (3.0 - 2.0 * fx);
            let uy = fy * fy * (3.0 - 2.0 * fy);
            let n00 = hash(ix, iy);
            let n10 = hash(ix + 1, iy);
            let n01 = hash(ix, iy + 1);
            let n11 = hash(ix + 1, iy + 1);
            let top = n00 + (n10 - n00) * ux;
            let bot = n01 + (n11 - n01) * ux;
            top + (bot - top) * uy
        }
        let f1 = value_noise(world[0] / 0.06, world[1] / 0.06, 1);
        let f2 = value_noise(world[0] / 0.13, world[1] / 0.13, 2);
        let v = 0.55 * f1 + 0.45 * f2;
        (24.0 + v * 208.0).round().clamp(0.0, 255.0) as u8
    }

    #[test]
    fn recovers_flat_and_tilted_depths_and_rejects_uniform_regions() {
        let quad = [[80.0, 70.0], [240.0, 70.0], [240.0, 150.0], [80.0, 150.0]];
        let flat = make_textured_stereo(2.2, [0.0, 0.0], quad, false);
        let map = estimate_block_depths(&[&flat[0], &flat[1]], &[vec![quad]]);
        assert!(map.total_matched >= 10, "matched {}", map.total_matched);
        let mut zs: Vec<f32> = map.block_points[0]
            .iter()
            .map(|p| -p.point_eye0[2])
            .collect();
        zs.sort_by(f32::total_cmp);
        let med = zs[zs.len() / 2];
        assert!((med - 2.2).abs() < 0.05, "expected ~2.2, got {med}");
        assert!(map.vertical_residual_median_px < 0.5);

        let tilted = make_textured_stereo(2.0, [0.45, 0.0], quad, false);
        let tmap = estimate_block_depths(&[&tilted[0], &tilted[1]], &[vec![quad]]);
        assert!(tmap.total_matched >= 10);
        let left_zs: Vec<f32> = tmap.block_points[0]
            .iter()
            .filter(|p| p.pixel[0] < 130.0)
            .map(|p| -p.point_eye0[2])
            .collect();
        let right_zs: Vec<f32> = tmap.block_points[0]
            .iter()
            .filter(|p| p.pixel[0] > 190.0)
            .map(|p| -p.point_eye0[2])
            .collect();
        assert!(!left_zs.is_empty() && !right_zs.is_empty());
        let l_avg = left_zs.iter().sum::<f32>() / left_zs.len() as f32;
        let r_avg = right_zs.iter().sum::<f32>() / right_zs.len() as f32;
        assert!(
            l_avg > r_avg + 0.15,
            "expected left deeper than right for normal [-0.45, 0, 1], got {l_avg} vs {r_avg}"
        );

        let uniform = make_textured_stereo(2.0, [0.0, 0.0], quad, true);
        let umap = estimate_block_depths(&[&uniform[0], &uniform[1]], &[vec![quad]]);
        assert_eq!(umap.total_matched, 0);
    }
}
