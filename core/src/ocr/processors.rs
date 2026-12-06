//! Pixel processing for the PP-OCRv6 ONNX models.
//!
//! Follows PaddleX text detection/recognition processors (PaddlePaddle Authors,
//! Apache-2.0): https://github.com/PaddlePaddle/PaddleX/tree/develop/paddlex/inference/models
//! Geometry is implemented here so the local backend needs no OpenCV runtime.

use ndarray::Array4;
use std::collections::VecDeque;

pub type Quad = [[f32; 2]; 4];

pub fn det_input(rgba: &[u8], width: u32, height: u32) -> Result<Array4<f32>, String> {
    validate_image(rgba, width, height)?;
    let ratio = (736.0 / width.min(height) as f32)
        .max(1.0)
        .min(1536.0 / width.max(height) as f32);
    let resize = |side: u32| ((side as f32 * ratio / 32.0).round() as usize * 32).max(32);
    let (w, h) = (resize(width), resize(height));
    let mean = [0.485_f32, 0.456, 0.406];
    let inv_std = [1.0 / 0.229_f32, 1.0 / 0.224, 1.0 / 0.225];
    let scale = [inv_std[0] / 255.0, inv_std[1] / 255.0, inv_std[2] / 255.0];
    let bias = [
        -mean[0] * inv_std[0],
        -mean[1] * inv_std[1],
        -mean[2] * inv_std[2],
    ];
    let max_x = width as isize - 1;
    let max_y = height as isize - 1;
    let x_table: Vec<(usize, usize, f32, f32)> = (0..w)
        .map(|x| {
            let sx = (x as f32 + 0.5) * width as f32 / w as f32 - 0.5;
            let ix = sx.floor() as isize;
            let fx = sx - sx.floor();
            (
                ix.clamp(0, max_x) as usize * 4,
                (ix + 1).clamp(0, max_x) as usize * 4,
                1.0 - fx,
                fx,
            )
        })
        .collect();
    let mut input = Array4::zeros((1, 3, h, w));
    let data = input.as_slice_mut().expect("OCR input is contiguous");
    let plane = h * w;
    let (plane_b, rest) = data.split_at_mut(plane);
    let (plane_g, plane_r) = rest.split_at_mut(plane);
    let row_stride = width as usize * 4;
    let fill_rows =
        |y_start: usize, dst_b_rows: &mut [f32], dst_g_rows: &mut [f32], dst_r_rows: &mut [f32]| {
            let row_count = dst_b_rows.len() / w;
            for local_y in 0..row_count {
                let y = y_start + local_y;
                let sy = (y as f32 + 0.5) * height as f32 / h as f32 - 0.5;
                let iy = sy.floor() as isize;
                let fy = sy - sy.floor();
                let inv_fy = 1.0 - fy;
                let row0 = iy.clamp(0, max_y) as usize * row_stride;
                let row1 = (iy + 1).clamp(0, max_y) as usize * row_stride;
                let out_row = local_y * w;
                let dst_b = &mut dst_b_rows[out_row..out_row + w];
                let dst_g = &mut dst_g_rows[out_row..out_row + w];
                let dst_r = &mut dst_r_rows[out_row..out_row + w];
                for (x, &(x0, x1, inv_fx, fx)) in x_table.iter().enumerate() {
                    let w00 = inv_fx * inv_fy;
                    let w01 = fx * inv_fy;
                    let w10 = inv_fx * fy;
                    let w11 = fx * fy;
                    let o00 = row0 + x0;
                    let o01 = row0 + x1;
                    let o10 = row1 + x0;
                    let o11 = row1 + x1;
                    let r = rgba[o00] as f32 * w00
                        + rgba[o01] as f32 * w01
                        + rgba[o10] as f32 * w10
                        + rgba[o11] as f32 * w11;
                    let g = rgba[o00 + 1] as f32 * w00
                        + rgba[o01 + 1] as f32 * w01
                        + rgba[o10 + 1] as f32 * w10
                        + rgba[o11 + 1] as f32 * w11;
                    let b = rgba[o00 + 2] as f32 * w00
                        + rgba[o01 + 2] as f32 * w01
                        + rgba[o10 + 2] as f32 * w10
                        + rgba[o11 + 2] as f32 * w11;
                    dst_b[x] = b.round().mul_add(scale[0], bias[0]);
                    dst_g[x] = g.round().mul_add(scale[1], bias[1]);
                    dst_r[x] = r.round().mul_add(scale[2], bias[2]);
                }
            }
        };
    let workers = if h >= 256 {
        std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(1)
    } else {
        1
    };
    if workers <= 1 {
        fill_rows(0, plane_b, plane_g, plane_r);
    } else {
        let rows_per_chunk = h.div_ceil(workers);
        let floats_per_chunk = rows_per_chunk * w;
        std::thread::scope(|scope| {
            for (chunk_idx, ((b_chunk, g_chunk), r_chunk)) in plane_b
                .chunks_mut(floats_per_chunk)
                .zip(plane_g.chunks_mut(floats_per_chunk))
                .zip(plane_r.chunks_mut(floats_per_chunk))
                .enumerate()
            {
                let y_start = chunk_idx * rows_per_chunk;
                scope.spawn(move || fill_rows(y_start, b_chunk, g_chunk, r_chunk));
            }
        });
    }
    Ok(input)
}

pub fn det_boxes(
    prob: &[f32],
    map_width: usize,
    map_height: usize,
    width: u32,
    height: u32,
) -> Result<Vec<Quad>, String> {
    if map_width == 0
        || map_height == 0
        || width == 0
        || height == 0
        || map_width.checked_mul(map_height) != Some(prob.len())
    {
        return Err("Invalid OCR detector output".into());
    }
    let mut bitmap = Vec::with_capacity(prob.len());
    for &p in prob {
        if !p.is_finite() {
            return Err("Invalid OCR detector output".into());
        }
        bitmap.push(p > 0.2);
    }
    let mut visited = vec![false; prob.len()];
    let mut queue = VecDeque::new();
    let mut row_min = vec![u32::MAX; map_height];
    let mut row_max = vec![0u32; map_height];
    let mut points = Vec::new();
    let mut boxes = Vec::new();
    let mut total_seeds = 0usize;
    let mut candidates = 0usize;
    for seed in 0..prob.len() {
        if visited[seed] || !bitmap[seed] {
            continue;
        }
        total_seeds += 1;
        if total_seeds > 50_000 || candidates >= 3000 || boxes.len() == 256 {
            break;
        }
        let (sx, sy) = (seed % map_width, seed / map_width);
        queue.clear();
        queue.push_back((sx, sy));
        visited[seed] = true;
        let mut count = 0usize;
        let mut min_y = sy;
        let mut max_y = sy;
        while let Some((x, y)) = queue.pop_front() {
            count += 1;
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            let xu = x as u32;
            row_min[y] = row_min[y].min(xu);
            row_max[y] = row_max[y].max(xu);
            let xi = x as isize;
            let yi = y as isize;
            for [dx, dy] in NEIGHBORS {
                let (nx, ny) = (xi + dx, yi + dy);
                if nx < 0 || ny < 0 || nx >= map_width as isize || ny >= map_height as isize {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                let next = ny * map_width + nx;
                if bitmap[next] && !visited[next] {
                    visited[next] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
        points.clear();
        for y in min_y..=max_y {
            let lo = row_min[y];
            let hi = row_max[y];
            row_min[y] = u32::MAX;
            row_max[y] = 0;
            if count >= 9 && lo <= hi {
                points.push([lo as f32, y as f32]);
                if hi != lo {
                    points.push([hi as f32, y as f32]);
                }
            }
        }
        if count < 9 {
            continue;
        }
        candidates += 1;
        let Some((quad, short)) = minimum_rect(&points) else {
            continue;
        };
        if short < 3.0 || box_score(prob, map_width, map_height, quad) < 0.45 {
            continue;
        }
        let Some((mut quad, short)) = expand_rect(quad, 1.4) else {
            continue;
        };
        if short < 5.0 {
            continue;
        }
        for point in &mut quad {
            point[0] =
                ((point[0] + 0.5) * width as f32 / map_width as f32).clamp(0.0, width as f32);
            point[1] =
                ((point[1] + 0.5) * height as f32 / map_height as f32).clamp(0.0, height as f32);
        }
        if distance(quad[0], quad[1]) > 3.0 && distance(quad[0], quad[3]) > 3.0 {
            boxes.push(quad);
        }
    }
    boxes.sort_by(|a, b| {
        a[0][1]
            .total_cmp(&b[0][1])
            .then(a[0][0].total_cmp(&b[0][0]))
    });
    // Paddle's reading order swaps nearby lines into left-to-right order.
    for i in 1..boxes.len() {
        let mut j = i;
        while j > 0
            && (boxes[j][0][1] - boxes[j - 1][0][1]).abs() < 10.0
            && boxes[j][0][0] < boxes[j - 1][0][0]
        {
            boxes.swap(j, j - 1);
            j -= 1;
        }
    }
    Ok(boxes)
}

pub(super) struct PreparedCrop {
    transform: [f32; 8],
    w: usize,
    h: usize,
    rotated: bool,
    pub resized_w: usize,
}

#[cfg(test)]
fn crop_and_rec_input(
    rgba: &[u8],
    width: u32,
    height: u32,
    quad: Quad,
) -> Result<Array4<f32>, String> {
    validate_image(rgba, width, height)?;
    crop_and_rec_input_validated(rgba, width, height, quad)
}

#[cfg(test)]
pub(super) fn crop_and_rec_input_validated(
    rgba: &[u8],
    width: u32,
    height: u32,
    quad: Quad,
) -> Result<Array4<f32>, String> {
    let prepared = prepare_rec_crop(width, height, quad)?;
    Ok(crop_and_rec_batch(rgba, width, height, &[&prepared]))
}

pub(super) fn prepare_rec_crop(
    width: u32,
    height: u32,
    quad: Quad,
) -> Result<PreparedCrop, String> {
    if quad.iter().flatten().any(|p| !p.is_finite()) {
        return Err("Invalid OCR text polygon".into());
    }
    let w = distance(quad[0], quad[1]).max(distance(quad[2], quad[3])) as usize;
    let h = distance(quad[0], quad[3]).max(distance(quad[1], quad[2])) as usize;
    if w < 2 || h < 2 || w > 2 * width as usize || h > 2 * height as usize {
        return Err("Invalid OCR text crop dimensions".into());
    }
    let transform = homography(
        [
            [0.0, 0.0],
            [w as f32, 0.0],
            [w as f32, h as f32],
            [0.0, h as f32],
        ],
        quad,
    )?;
    let rotated = h as f32 / w as f32 >= 1.5;
    let (crop_w, crop_h) = if rotated { (h, w) } else { (w, h) };
    let resized_w = (48.0 * crop_w as f32 / crop_h as f32)
        .ceil()
        .clamp(1.0, 3200.0) as usize;
    Ok(PreparedCrop {
        transform,
        w,
        h,
        rotated,
        resized_w,
    })
}

#[cfg(test)]
pub(super) fn crop_and_rec_batch(
    rgba: &[u8],
    width: u32,
    height: u32,
    crops: &[&PreparedCrop],
) -> Array4<f32> {
    crop_and_rec_batch_with_bucketing(rgba, width, height, crops, false)
}

fn bucket_rec_width(max_w: usize, bucket_widths: bool) -> usize {
    if bucket_widths {
        const BUCKETS: [usize; 5] = [320, 640, 1280, 2560, 3200];
        BUCKETS
            .iter()
            .copied()
            .find(|&bucket| max_w <= bucket)
            .unwrap_or(3200)
    } else {
        max_w.max(320).next_multiple_of(32).min(3200)
    }
}

pub(super) fn crop_and_rec_batch_with_bucketing(
    rgba: &[u8],
    width: u32,
    height: u32,
    crops: &[&PreparedCrop],
    bucket_widths: bool,
) -> Array4<f32> {
    let max_w = crops.iter().map(|c| c.resized_w).max().unwrap_or(1);
    let input_w = bucket_rec_width(max_w, bucket_widths);
    let mut input = Array4::zeros((crops.len(), 3, 48, input_w));
    let data = input.as_slice_mut().expect("OCR input is contiguous");
    let plane = 48 * input_w;
    let batch_stride = 3 * plane;
    let img_w = width as usize;
    let img_h = height as usize;

    let fill_crop = |crop: &PreparedCrop, slot: &mut [f32]| {
        let (plane0, rest) = slot.split_at_mut(plane);
        let (plane1, plane2) = rest.split_at_mut(plane);
        let (crop_w, crop_h) = if crop.rotated {
            (crop.h, crop.w)
        } else {
            (crop.w, crop.h)
        };
        let scale_x = crop_w as f32 / crop.resized_w as f32;
        let scale_y = crop_h as f32 / 48.0;
        let max_cx = (crop_w - 1) as f32;
        let max_cy = (crop_h - 1) as f32;
        let dx = 0.25 * scale_x;
        let dy = 0.25 * scale_y;
        let supersample = crop_h > 96;
        let sample_src = |cx: f32, cy: f32| {
            let (px, py) = if crop.rotated {
                ((crop.w - 1) as f32 - cy, cx)
            } else {
                (cx, cy)
            };
            project(crop.transform, px, py)
        };

        for y in 0..48 {
            let cy = ((y as f32 + 0.5) * scale_y - 0.5).clamp(0.0, max_cy);
            let out_row = y * input_w;
            let dst0 = &mut plane0[out_row..out_row + crop.resized_w];
            let dst1 = &mut plane1[out_row..out_row + crop.resized_w];
            let dst2 = &mut plane2[out_row..out_row + crop.resized_w];
            for x in 0..crop.resized_w {
                let cx = ((x as f32 + 0.5) * scale_x - 0.5).clamp(0.0, max_cx);
                let color = if !supersample {
                    let [sx, sy] = sample_src(cx, cy);
                    bicubic(rgba, img_w, img_h, sx, sy)
                } else {
                    let cxs = [(cx - dx).max(0.0), (cx + dx).min(max_cx)];
                    let cys = [(cy - dy).max(0.0), (cy + dy).min(max_cy)];
                    let mut sum = [0.0_f32; 3];
                    for sy_c in cys {
                        for sx_c in cxs {
                            let [sx, sy] = sample_src(sx_c, sy_c);
                            let sample = bilinear(rgba, img_w, img_h, 4, sx, sy);
                            sum[0] += sample[0];
                            sum[1] += sample[1];
                            sum[2] += sample[2];
                        }
                    }
                    [sum[0] * 0.25, sum[1] * 0.25, sum[2] * 0.25]
                };
                dst0[x] = color[2].round().clamp(0.0, 255.0) / 127.5 - 1.0;
                dst1[x] = color[1].round().clamp(0.0, 255.0) / 127.5 - 1.0;
                dst2[x] = color[0].round().clamp(0.0, 255.0) / 127.5 - 1.0;
            }
        }
    };

    let workers = if crops.len() >= 4 {
        std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(1)
    } else {
        1
    };
    if workers <= 1 {
        for (crop, slot) in crops.iter().zip(data.chunks_mut(batch_stride)) {
            fill_crop(crop, slot);
        }
    } else {
        let crops_per_worker = crops.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for (crop_group, slot_group) in crops
                .chunks(crops_per_worker)
                .zip(data.chunks_mut(crops_per_worker * batch_stride))
            {
                scope.spawn(move || {
                    for (crop, slot) in crop_group.iter().zip(slot_group.chunks_mut(batch_stride)) {
                        fill_crop(crop, slot);
                    }
                });
            }
        });
    }
    input
}

pub fn ctc_decode(
    prob: &[f32],
    steps: usize,
    classes: usize,
    characters: &[String],
) -> Result<(String, f32), String> {
    if classes == 0 || classes != characters.len() || steps.checked_mul(classes) != Some(prob.len())
    {
        return Err("Invalid OCR recognizer output or dictionary".into());
    }
    let mut text = String::new();
    let (mut previous, mut score, mut count) = (0, 0.0, 0);
    for row in prob.chunks_exact(classes) {
        let mut best = 0;
        let mut best_value = row[0];
        let mut finite_acc = best_value * 0.0;
        for (id, &value) in row.iter().enumerate().skip(1) {
            finite_acc += value * 0.0;
            if value > best_value {
                best = id;
                best_value = value;
            }
        }
        if !finite_acc.is_finite() || !best_value.is_finite() {
            return Err("Invalid OCR recognizer output or dictionary".into());
        }
        if best != 0 && best != previous {
            text.push_str(&characters[best]);
            score += best_value;
            count += 1;
        }
        previous = best;
    }
    Ok((
        text,
        if count == 0 {
            0.0
        } else {
            score / count as f32
        },
    ))
}

pub(super) fn validate_image(rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    if width == 0
        || height == 0
        || (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            != Some(rgba.len())
    {
        return Err("Invalid OCR RGBA image".into());
    }
    Ok(())
}

fn bilinear(
    image: &[u8],
    width: usize,
    height: usize,
    channels: usize,
    x: f32,
    y: f32,
) -> [f32; 3] {
    let (ix, iy) = (x.floor() as isize, y.floor() as isize);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let xs = [ix, ix + 1].map(|v| v.clamp(0, width as isize - 1) as usize);
    let ys = [iy, iy + 1].map(|v| v.clamp(0, height as isize - 1) as usize * width);
    std::array::from_fn(|c| {
        let upper = image[(ys[0] + xs[0]) * channels + c] as f32 * (1.0 - fx)
            + image[(ys[0] + xs[1]) * channels + c] as f32 * fx;
        let lower = image[(ys[1] + xs[0]) * channels + c] as f32 * (1.0 - fx)
            + image[(ys[1] + xs[1]) * channels + c] as f32 * fx;
        upper * (1.0 - fy) + lower * fy
    })
}

fn bicubic(image: &[u8], width: usize, height: usize, x: f32, y: f32) -> [f32; 3] {
    // OpenCV INTER_CUBIC uses a=-0.75 with replicated edge pixels.
    let weight = |t: f32| {
        let t = t.abs();
        if t <= 1.0 {
            let t2 = t * t;
            (1.25 * t - 2.25) * t2 + 1.0
        } else if t < 2.0 {
            ((-0.75 * t + 3.75) * t - 6.0) * t + 3.0
        } else {
            0.0
        }
    };
    let (ix, iy) = (x.floor() as isize, y.floor() as isize);
    let wxs: [f32; 4] = std::array::from_fn(|i| weight(x - (ix + i as isize - 1) as f32));
    let wys: [f32; 4] = std::array::from_fn(|i| weight(y - (iy + i as isize - 1) as f32));
    if ix >= 1 && ix + 2 < width as isize && iy >= 1 && iy + 2 < height as isize {
        let mut result = [0.0; 3];
        for (i, wy) in wys.into_iter().enumerate() {
            let row_base = ((iy - 1) as usize + i) * width + (ix - 1) as usize;
            for (j, wx) in wxs.into_iter().enumerate() {
                let w = wx * wy;
                let offset = (row_base + j) * 4;
                result[0] += image[offset] as f32 * w;
                result[1] += image[offset + 1] as f32 * w;
                result[2] += image[offset + 2] as f32 * w;
            }
        }
        return result;
    }
    let xs: [_; 4] = std::array::from_fn(|i| {
        let source = ix + i as isize - 1;
        (source.clamp(0, width as isize - 1) as usize, wxs[i])
    });
    let ys: [_; 4] = std::array::from_fn(|i| {
        let source = iy + i as isize - 1;
        (
            source.clamp(0, height as isize - 1) as usize * width,
            wys[i],
        )
    });
    let mut result = [0.0; 3];
    for (row, wy) in ys {
        for (column, wx) in xs {
            let w = wx * wy;
            let offset = (row + column) * 4;
            result[0] += image[offset] as f32 * w;
            result[1] += image[offset + 1] as f32 * w;
            result[2] += image[offset + 2] as f32 * w;
        }
    }
    result
}

const NEIGHBORS: [[isize; 2]; 8] = [
    [-1, 0],
    [-1, -1],
    [0, -1],
    [1, -1],
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
];

fn cross(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}
fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn convex_hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut points = points.to_vec();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let mut hull = Vec::new();
    for &p in &points {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower = hull.len();
    for &p in points[..points.len() - 1].iter().rev() {
        while hull.len() > lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    hull.pop();
    hull
}

fn order_quad(mut q: Quad) -> Quad {
    // Match Paddle's left-pair/right-pair point ordering.
    q.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (tl, bl) = if q[0][1] <= q[1][1] {
        (q[0], q[1])
    } else {
        (q[1], q[0])
    };
    let (tr, br) = if q[2][1] <= q[3][1] {
        (q[2], q[3])
    } else {
        (q[3], q[2])
    };
    [tl, tr, br, bl]
}

fn minimum_rect(points: &[[f32; 2]]) -> Option<(Quad, f32)> {
    let hull = convex_hull(points);
    if hull.len() < 3 {
        return None;
    }
    let mut best_area = f32::INFINITY;
    let mut best = None;
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let length = distance(a, b);
        let u = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let v = [-u[1], u[0]];
        let (mut lo_u, mut hi_u, mut lo_v, mut hi_v) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        for p in &hull {
            let (pu, pv) = (p[0] * u[0] + p[1] * u[1], p[0] * v[0] + p[1] * v[1]);
            lo_u = lo_u.min(pu);
            hi_u = hi_u.max(pu);
            lo_v = lo_v.min(pv);
            hi_v = hi_v.max(pv);
        }
        let area = (hi_u - lo_u) * (hi_v - lo_v);
        if area < best_area {
            best_area = area;
            let q = [[lo_u, lo_v], [hi_u, lo_v], [hi_u, hi_v], [lo_u, hi_v]]
                .map(|p| [p[0] * u[0] + p[1] * v[0], p[0] * u[1] + p[1] * v[1]]);
            best = Some((order_quad(q), (hi_u - lo_u).min(hi_v - lo_v)));
        }
    }
    best
}

fn box_score(prob: &[f32], width: usize, height: usize, q: Quad) -> f32 {
    let xmin = q
        .iter()
        .map(|p| p[0].floor() as isize)
        .min()
        .unwrap()
        .clamp(0, width as isize - 1);
    let xmax = q
        .iter()
        .map(|p| p[0].ceil() as isize)
        .max()
        .unwrap()
        .clamp(0, width as isize - 1);
    let ymin = q
        .iter()
        .map(|p| p[1].floor() as isize)
        .min()
        .unwrap()
        .clamp(0, height as isize - 1) as usize;
    let ymax = q
        .iter()
        .map(|p| p[1].ceil() as isize)
        .max()
        .unwrap()
        .clamp(0, height as isize - 1) as usize;
    let (mut score, mut count) = (0.0, 0);
    for y in ymin..=ymax {
        let yf = y as f32;
        let mut x_lo_f = xmin as f32;
        let mut x_hi_f = xmax as f32;
        let mut empty = false;
        for i in 0..4 {
            let a = q[i];
            let b = q[(i + 1) % 4];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let rhs = dx * (yf - a[1]) + 1e-3;
            if dy.abs() < 1e-6 {
                if rhs < 0.0 {
                    empty = true;
                    break;
                }
            } else if dy > 0.0 {
                x_hi_f = x_hi_f.min(a[0] + rhs / dy);
            } else {
                x_lo_f = x_lo_f.max(a[0] + rhs / dy);
            }
        }
        if empty {
            continue;
        }
        let x_lo = (x_lo_f.ceil() as isize).max(xmin);
        let x_hi = (x_hi_f.floor() as isize).min(xmax);
        if x_lo <= x_hi {
            let row = y * width;
            score += prob[row + x_lo as usize..=row + x_hi as usize]
                .iter()
                .sum::<f32>();
            count += (x_hi - x_lo + 1) as usize;
        }
    }
    if count == 0 {
        0.0
    } else {
        score / count as f32
    }
}

fn expand_rect(q: Quad, ratio: f32) -> Option<(Quad, f32)> {
    let w = distance(q[0], q[1]);
    let h = distance(q[0], q[3]);
    if w <= 1e-6 || h <= 1e-6 {
        return None;
    }
    let u = [(q[1][0] - q[0][0]) / w, (q[1][1] - q[0][1]) / w];
    let v = [(q[3][0] - q[0][0]) / h, (q[3][1] - q[0][1]) / h];
    let radius = (w * h * ratio) / (2.0 * (w + h));
    let expanded = [
        [
            q[0][0] - (u[0] + v[0]) * radius,
            q[0][1] - (u[1] + v[1]) * radius,
        ],
        [
            q[1][0] + (u[0] - v[0]) * radius,
            q[1][1] + (u[1] - v[1]) * radius,
        ],
        [
            q[2][0] + (u[0] + v[0]) * radius,
            q[2][1] + (u[1] + v[1]) * radius,
        ],
        [
            q[3][0] - (u[0] - v[0]) * radius,
            q[3][1] - (u[1] - v[1]) * radius,
        ],
    ];
    Some((order_quad(expanded), w.min(h) + 2.0 * radius))
}

fn homography(from: Quad, to: Quad) -> Result<[f32; 8], String> {
    let mut matrix = [[0.0_f64; 9]; 8];
    for i in 0..4 {
        let (x, y, u, v) = (
            from[i][0] as f64,
            from[i][1] as f64,
            to[i][0] as f64,
            to[i][1] as f64,
        );
        matrix[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        matrix[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for column in 0..8 {
        let pivot = (column..8)
            .max_by(|&a, &b| matrix[a][column].abs().total_cmp(&matrix[b][column].abs()))
            .unwrap();
        if matrix[pivot][column].abs() < 1e-10 {
            return Err("Degenerate OCR text polygon".into());
        }
        matrix.swap(column, pivot);
        let divisor = matrix[column][column];
        for value in &mut matrix[column][column..] {
            *value /= divisor;
        }
        let pivot_row = matrix[column];
        for (row_index, row) in matrix.iter_mut().enumerate() {
            if row_index == column {
                continue;
            }
            let factor = row[column];
            for (value, pivot_value) in row[column..].iter_mut().zip(&pivot_row[column..]) {
                *value -= factor * pivot_value;
            }
        }
    }
    Ok(std::array::from_fn(|i| matrix[i][8] as f32))
}

fn project(h: [f32; 8], x: f32, y: f32) -> [f32; 2] {
    let denominator = h[6] * x + h[7] * y + 1.0;
    [
        (h[0] * x + h[1] * y + h[2]) / denominator,
        (h[3] * x + h[4] * y + h[5]) / denominator,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_image(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        (0..width * height).flat_map(|_| color).collect()
    }

    #[test]
    fn bilinear_sampling_preserves_channels_and_replicates_edges() {
        let pixels = [0, 30, 60, 255, 60, 90, 120, 0];
        assert_eq!(bilinear(&pixels, 2, 1, 4, 0.5, 0.), [30., 60., 90.]);
        assert_eq!(bilinear(&pixels, 2, 1, 4, -0.5, 1.), [0., 30., 60.]);
        assert_eq!(bilinear(&pixels, 2, 1, 4, 2., -1.), [60., 90., 120.]);
    }

    #[test]
    fn bicubic_sampling_keeps_opencv_weights_at_image_edges() {
        let pixels = [0, 30, 60, 255, 60, 90, 120, 0];
        assert_eq!(bicubic(&pixels, 2, 1, 0., 0.), [0., 30., 60.]);
        assert_eq!(bicubic(&pixels, 2, 1, -0.5, 0.), [-5.625, 24.375, 54.375]);
        assert_eq!(bicubic(&pixels, 2, 1, 1.5, 0.), [65.625, 95.625, 125.625]);
    }

    #[test]
    fn detector_normalizes_bgr_and_ignores_alpha() {
        let input = det_input(&solid_image(32, 32, [255, 128, 0, 0]), 32, 32).unwrap();
        assert!(input.shape()[2] <= 1536 && input.shape()[3] <= 1536);
        assert!((input[[0, 0, 0, 0]] - (-0.485 / 0.229)).abs() < 1e-5);
        assert!((input[[0, 1, 0, 0]] - ((128.0 / 255.0 - 0.456) / 0.224)).abs() < 1e-5);
        assert!((input[[0, 2, 0, 0]] - ((1.0 - 0.406) / 0.225)).abs() < 1e-5);
    }

    #[test]
    fn detector_preserves_rotated_text_geometry() {
        let mut prob = vec![0.0; 64 * 64];
        for y in 0..64 {
            for x in 0..64 {
                let along = (x as f32 + y as f32 - 64.0) / 2.0_f32.sqrt();
                let across = (y as f32 - x as f32) / 2.0_f32.sqrt();
                if along.abs() <= 18.0 && across.abs() <= 4.0 {
                    prob[y * 64 + x] = 0.95;
                }
            }
        }
        let boxes = det_boxes(&prob, 64, 64, 128, 128).unwrap();
        assert_eq!(boxes.len(), 1);
        let q = boxes[0];
        assert!((q[1][1] - q[0][1]).abs() > 12.0, "{q:?}");
        let area = ((q[1][0] - q[0][0]) * (q[3][1] - q[0][1])
            - (q[1][1] - q[0][1]) * (q[3][0] - q[0][0]))
            .abs();
        assert!(area > 1100.0 && area < 4000.0, "{area}");
    }

    #[test]
    fn detector_rejects_low_score_and_empty_regions() {
        assert!(
            det_boxes(&vec![0.3; 32 * 32], 32, 32, 32, 32)
                .unwrap()
                .is_empty()
        );
        assert!(
            det_boxes(&vec![0.0; 32 * 32], 32, 32, 32, 32)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn round_offset_expands_a_rotated_rectangle_by_area_over_perimeter() {
        let quad = [[0.0, 0.0], [20.0, 20.0], [16.0, 24.0], [-4.0, 4.0]];
        let (expanded, short) = expand_rect(quad, 1.4).unwrap();
        let original_short = 32.0_f32.sqrt();
        let original_long = 800.0_f32.sqrt();
        let radius =
            original_short * original_long * 1.4 / (2.0 * (original_short + original_long));
        assert!((short - original_short - 2.0 * radius).abs() < 0.01);
        assert!((distance(expanded[0], expanded[1]) - original_long - 2.0 * radius).abs() < 0.01);
    }

    #[test]
    fn detector_uses_multiple_of_32_dimensions_with_a_bounded_long_side() {
        let input = det_input(&solid_image(2000, 32, [0, 0, 0, 255]), 2000, 32).unwrap();
        assert_eq!(input.shape(), &[1, 3, 32, 1536]);
    }

    #[test]
    fn recognizer_normalizes_bgr_with_zero_padding() {
        let input = crop_and_rec_input(
            &solid_image(32, 16, [255, 0, 0, 255]),
            32,
            16,
            [[0.0, 0.0], [31.0, 0.0], [31.0, 15.0], [0.0, 15.0]],
        )
        .unwrap();
        assert_eq!(input.shape(), &[1, 3, 48, 320]);
        assert_eq!(input[[0, 0, 0, 0]], -1.0);
        assert_eq!(input[[0, 2, 0, 0]], 1.0);
        assert_eq!(input[[0, 2, 0, 319]], 0.0);
    }

    #[test]
    fn perspective_crop_maps_a_trapezoid_to_a_text_line() {
        let mut rgba = solid_image(64, 32, [0, 0, 0, 255]);
        for y in 0..32 {
            for x in 0..64 {
                rgba[(y * 64 + x) * 4] = (x * 4) as u8;
            }
        }
        let input = crop_and_rec_input(
            &rgba,
            64,
            32,
            [[8.0, 4.0], [56.0, 4.0], [44.0, 28.0], [20.0, 28.0]],
        )
        .unwrap();
        assert!(input[[0, 2, 0, 0]] < input[[0, 2, 47, 0]] - 0.2);
        assert!(input[[0, 2, 0, 80]] > input[[0, 2, 47, 80]] + 0.1);
    }

    #[test]
    fn tall_text_is_rotated_counterclockwise_before_recognition() {
        let mut rgba = solid_image(16, 64, [0, 0, 0, 255]);
        for y in 0..64 {
            for x in 0..16 {
                rgba[(y * 16 + x) * 4] = (y * 4) as u8;
            }
        }
        let input = crop_and_rec_input(
            &rgba,
            16,
            64,
            [[0.0, 0.0], [15.0, 0.0], [15.0, 63.0], [0.0, 63.0]],
        )
        .unwrap();
        assert!(input[[0, 2, 24, 0]] < -0.9);
        assert!(input[[0, 2, 24, 150]] > 0.3);
    }

    #[test]
    fn projective_transform_maps_all_four_correspondences() {
        let from = [[0.0, 0.0], [48.0, 0.0], [48.0, 24.0], [0.0, 24.0]];
        let to = [[8.0, 4.0], [56.0, 4.0], [44.0, 28.0], [20.0, 28.0]];
        let h = homography(from, to).unwrap();
        for (a, b) in from.into_iter().zip(to) {
            assert!(distance(project(h, a[0], a[1]), b) < 1e-4);
        }
    }

    #[test]
    fn ctc_removes_repeats_but_retains_repeats_separated_by_blank() {
        let chars = ["", "日", "本", " "].map(String::from);
        let ids = [1, 1, 0, 1, 2, 3, 3];
        let mut prob = vec![0.0; ids.len() * 4];
        for (t, id) in ids.into_iter().enumerate() {
            prob[t * 4 + id] = 0.9;
        }
        let (text, score) = ctc_decode(&prob, 7, 4, &chars).unwrap();
        assert_eq!(text, "日日本 ");
        assert!((score - 0.9).abs() < 1e-5);
        assert_eq!(
            ctc_decode(&[1.0, 0.0, 0.0, 0.0], 1, 4, &chars).unwrap(),
            (String::new(), 0.0)
        );
    }

    #[test]
    fn malformed_image_and_model_outputs_are_rejected() {
        assert!(det_input(&[0; 3], 1, 1).is_err());
        assert!(det_boxes(&[f32::NAN], 1, 1, 1, 1).is_err());
        assert!(ctc_decode(&[0.0], 1, 2, &[String::new(), "a".into()]).is_err());
        assert!(crop_and_rec_input(&[0; 4], 1, 1, [[0.0, 0.0]; 4]).is_err());
    }

    #[test]
    fn det_boxes_preserves_subpixel_coordinates() {
        let mut prob = vec![0.0_f32; 32 * 32];
        for y in 10..16 {
            for x in 5..15 {
                prob[y * 32 + x] = 0.95;
            }
        }
        let boxes = det_boxes(&prob, 32, 32, 100, 100).unwrap();
        assert_eq!(boxes.len(), 1);
        assert!(
            boxes[0]
                .iter()
                .flatten()
                .any(|v| (v - v.round()).abs() > 0.01),
            "expected sub-pixel coordinates, got {:?}",
            boxes[0]
        );
    }

    #[test]
    fn ctc_decode_rejects_non_finite_values_and_buckets_rec_widths() {
        let chars = ["", "a", "b"].map(String::from);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(ctc_decode(&[0.5, 0.2, bad], 1, 3, &chars).is_err());
            assert!(ctc_decode(&[bad, 0.2, 0.5], 1, 3, &chars).is_err());
        }
        assert_eq!(bucket_rec_width(100, true), 320);
        assert_eq!(bucket_rec_width(321, true), 640);
        assert_eq!(bucket_rec_width(1280, true), 1280);
        assert_eq!(bucket_rec_width(1281, true), 2560);
        assert_eq!(bucket_rec_width(3100, true), 3200);
        assert_eq!(bucket_rec_width(321, false), 352);
    }

    #[test]
    fn parallel_det_and_rec_batches_produce_valid_outputs() {
        let img = solid_image(640, 480, [10, 20, 30, 255]);
        let det = det_input(&img, 640, 480).unwrap();
        assert_eq!(det.shape()[0..2], [1, 3]);
        assert!(det.shape()[2] >= 736);

        let crops: Vec<PreparedCrop> = (0..5)
            .map(|_| {
                prepare_rec_crop(
                    640,
                    480,
                    [[10.0, 10.0], [210.0, 10.0], [210.0, 40.0], [10.0, 40.0]],
                )
                .unwrap()
            })
            .collect();
        let refs: Vec<&PreparedCrop> = crops.iter().collect();
        let batch = crop_and_rec_batch_with_bucketing(&img, 640, 480, &refs, true);
        assert_eq!(batch.shape(), &[5, 3, 48, 320]);
    }
}
