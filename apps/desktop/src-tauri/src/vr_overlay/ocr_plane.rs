use super::{
    ocr_capture::{EyeCapture, eye_ray},
    ocr_geometry::Homography,
    ocr_stereo::{StereoPoint, estimate_block_depths},
    transform,
};
use serde::Serialize;
use std::sync::Arc;
use vrcs_core::ocr::{TextBlock, TranslatedBlock};

pub const MAX_OCR_PLANES: usize = 4;

#[derive(Clone, PartialEq)]
pub struct PlaneOverlay {
    pub pose: [[f32; 4]; 3],
    pub width_m: f32,
    pub texel_aspect: f32,
}

pub type Quad = [[f32; 2]; 4];

#[derive(Clone, PartialEq, Serialize)]
pub struct OcrSceneBlock {
    pub id: usize,
    pub text: String,
    pub quad: Quad,
    pub masks: Vec<Quad>,
}

#[derive(Clone, PartialEq, Serialize)]
pub struct OcrScene {
    pub blocks: Vec<OcrSceneBlock>,
    pub excluded: Vec<Quad>,
    pub opacity: f32,
    pub aspect: f32,
}

pub struct OcrPresentation {
    pub plane: PlaneOverlay,
    pub scene: Arc<OcrScene>,
    pub blocks: Vec<TranslatedBlock>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StereoDiagnostics {
    pub vertical_residual_median_px: f32,
    pub total_samples: usize,
    pub total_matched: usize,
}

pub fn scene_texture_size(aspect: f32) -> (u32, u32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect.clamp(0.15, 6.67)
    } else {
        1.0
    };
    let align16 = |v: f32| (((v.round() as u32).clamp(256, 2048) + 15) & !15).min(2048);
    if aspect >= 1.0 {
        (2048, align16(2048.0 / aspect))
    } else {
        (align16(2048.0 * aspect), 2048)
    }
}

#[derive(Default)]
pub struct PlaneRenderer {
    geometry: Option<Geometry>,
}

struct PlaneSpec {
    center: [f32; 3],
    normal: [f32; 3],
    block_indices: Vec<usize>,
}

pub(super) struct Geometry {
    eyes: [EyeCapture; 2],
    sources: Vec<(TextBlock, Vec<TextBlock>)>,
    planes: Vec<PlaneSpec>,
    diagnostics: StereoDiagnostics,
}

impl Geometry {
    pub(super) fn build(eyes: &[EyeCapture; 2], blocks: &[TranslatedBlock]) -> Self {
        Self::new(eyes, blocks)
    }

    fn matches(&self, eyes: &[EyeCapture; 2], blocks: &[TranslatedBlock]) -> bool {
        self.eyes.iter().zip(eyes).all(|(a, b)| {
            a.image.width == b.image.width
                && a.image.height == b.image.height
                && a.projection == b.projection
                && a.eye_to_head == b.eye_to_head
                && a.head_pose == b.head_pose
        }) && self.sources.len() == blocks.len()
            && self
                .sources
                .iter()
                .zip(blocks)
                .all(|((source, fragments), group)| {
                    source == &group.source && fragments == &group.fragments
                })
    }

    fn new(eyes: &[EyeCapture; 2], blocks: &[TranslatedBlock]) -> Self {
        let block_fragments: Vec<Vec<Quad>> = blocks
            .iter()
            .map(|b| b.fragments().iter().map(|f| f.polygon).collect())
            .collect();
        let depth_map = estimate_block_depths(&[&eyes[0], &eyes[1]], &block_fragments);
        let diagnostics = StereoDiagnostics {
            vertical_residual_median_px: depth_map.vertical_residual_median_px,
            total_samples: depth_map.total_samples,
            total_matched: depth_map.total_matched,
        };

        let eye0_pose = transform::compose(eyes[0].head_pose, eyes[0].eye_to_head);
        let to_eye0 = transform::inverse(eye0_pose);
        let eye1_pose = transform::compose(eyes[1].head_pose, eyes[1].eye_to_head);
        let eye1_in_eye0 = transform::compose(to_eye0, eye1_pose);
        let baseline_vec = eye1_in_eye0.map(|row| row[3]);
        let baseline = dot(baseline_vec, baseline_vec).sqrt().max(0.01);
        let pixel_rad = eyes
            .iter()
            .map(|eye| (eye.projection[1] - eye.projection[0]) / eye.image.width.max(1) as f32)
            .sum::<f32>()
            * 0.5;
        let err_per_m2 = pixel_rad / baseline;

        let world_up_eye0 =
            normalize([to_eye0[0][1], to_eye0[1][1], to_eye0[2][1]]).unwrap_or([0.0, 1.0, 0.0]);

        let clean_blocks: Vec<Vec<InvPoint>> = depth_map
            .block_points
            .iter()
            .map(|pts| clean_block_points(pts, err_per_m2))
            .collect();

        let planes = extract_planes(
            eyes[0].image.width,
            eyes[0].image.height,
            blocks,
            &clean_blocks,
            err_per_m2,
            world_up_eye0,
        );

        Self {
            eyes: eyes.each_ref().map(EyeCapture::calibration),
            sources: blocks
                .iter()
                .map(|g| (g.source.clone(), g.fragments.clone()))
                .collect(),
            planes,
            diagnostics,
        }
    }
}

impl PlaneRenderer {
    pub(super) fn set_geometry(&mut self, geometry: Geometry) {
        self.geometry = Some(geometry);
    }

    pub fn render(
        &mut self,
        eyes: &[EyeCapture; 2],
        blocks: &[TranslatedBlock],
        opacity: f32,
        source_view: bool,
    ) -> Result<
        (
            Vec<OcrPresentation>,
            Vec<TranslatedBlock>,
            StereoDiagnostics,
        ),
        String,
    > {
        if blocks.len() > 256 {
            return Err("OCR render exceeds the block limit".into());
        }
        if self
            .geometry
            .as_ref()
            .is_none_or(|geometry| !geometry.matches(eyes, blocks))
        {
            self.geometry = Some(Geometry::new(eyes, blocks));
        }
        let geometry = self.geometry.as_ref().unwrap();
        let eye = &geometry.eyes[0];
        let eye_pose = transform::compose(eye.head_pose, eye.eye_to_head);

        let mut assigned = vec![false; blocks.len()];
        let mut presentations = Vec::new();
        let mut fallback = Vec::new();

        for spec in &geometry.planes {
            let mut selected = Vec::with_capacity(spec.block_indices.len());
            for &bi in &spec.block_indices {
                assigned[bi] = true;
                selected.push(blocks[bi].clone());
            }
            let (presentation, unplaced) = build_scene(
                eye,
                eye_pose,
                &selected,
                &[],
                spec.center,
                spec.normal,
                opacity,
                source_view,
            );
            if let Some(presentation) = presentation {
                presentations.push(presentation);
                fallback.extend(
                    selected
                        .into_iter()
                        .filter(|b| unplaced.contains(&b.source.id)),
                );
            } else {
                fallback.extend(selected);
            }
        }

        for (bi, is_assigned) in assigned.iter().enumerate() {
            if !is_assigned {
                fallback.push(blocks[bi].clone());
            }
        }

        Ok((presentations, fallback, geometry.diagnostics))
    }
}

#[derive(Clone, Copy)]
struct InvPoint {
    tx: f32,
    ty: f32,
    rho: f32,
    weight: f32,
}

impl InvPoint {
    fn from_stereo(pt: &StereoPoint) -> Option<Self> {
        let z = -pt.point_eye0[2];
        if !z.is_finite() || !(0.20..=20.0).contains(&z) {
            return None;
        }
        let rho = 1.0 / z;
        Some(Self {
            tx: pt.point_eye0[0] * rho,
            ty: pt.point_eye0[1] * rho,
            rho,
            weight: pt.confidence.clamp(0.5, 1.0),
        })
    }
}

fn rho_tolerance(rho: f32, err_per_m2: f32) -> f32 {
    (0.45 * err_per_m2).min(0.045) + 0.015 * rho.max(0.05)
}

fn clean_block_points(pts: &[StereoPoint], err_per_m2: f32) -> Vec<InvPoint> {
    let mut inv: Vec<InvPoint> = pts.iter().filter_map(InvPoint::from_stereo).collect();
    if inv.len() < 3 {
        return inv;
    }
    let mut rhos: Vec<f32> = inv.iter().map(|p| p.rho).collect();
    rhos.sort_by(f32::total_cmp);
    let med = rhos[rhos.len() / 2];
    let tol = 2.0 * rho_tolerance(med, err_per_m2);
    inv.retain(|p| (p.rho - med).abs() <= tol);
    inv
}

#[derive(Clone, Copy)]
struct InvPlane {
    a: f32,
    b: f32,
    c: f32,
}

impl InvPlane {
    #[inline]
    fn eval(&self, tx: f32, ty: f32) -> f32 {
        self.a * tx + self.b * ty + self.c
    }

    fn to_center_normal(self, points: &[InvPoint]) -> Option<([f32; 3], [f32; 3])> {
        let normal = normalize([-self.a, -self.b, self.c])?;
        if normal[2] < 0.35 {
            return None;
        }
        let mean_tx = points.iter().map(|p| p.tx).sum::<f32>() / points.len().max(1) as f32;
        let mean_ty = points.iter().map(|p| p.ty).sum::<f32>() / points.len().max(1) as f32;
        let rho_center = self.eval(mean_tx, mean_ty);
        if !rho_center.is_finite() || !(0.05..=5.0).contains(&rho_center) {
            return None;
        }
        let z = -1.0 / rho_center;
        let center = [mean_tx * -z, mean_ty * -z, z];
        Some((center, normal))
    }
}

fn solve_3x3(mut m: [[f64; 4]; 3]) -> Option<[f32; 3]> {
    for col in 0..3 {
        let pivot = (col..3).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        if m[pivot][col].abs() < 1e-10 {
            return None;
        }
        m.swap(col, pivot);
        let div = m[col][col];
        for v in &mut m[col][col..] {
            *v /= div;
        }
        let prow = m[col];
        for (r, row) in m.iter_mut().enumerate() {
            if r == col {
                continue;
            }
            let f = row[col];
            for (v, pv) in row[col..].iter_mut().zip(&prow[col..]) {
                *v -= f * pv;
            }
        }
    }
    Some([m[0][3] as f32, m[1][3] as f32, m[2][3] as f32])
}

fn solve_2x2(m: [[f64; 3]; 2]) -> Option<[f32; 2]> {
    let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    if det.abs() < 1e-10 {
        return None;
    }
    Some([
        ((m[0][2] * m[1][1] - m[0][1] * m[1][2]) / det) as f32,
        ((m[0][0] * m[1][2] - m[0][2] * m[1][0]) / det) as f32,
    ])
}

fn fit_yaw_only_plane(points: &[InvPoint], weights: &[f32], up: [f32; 3]) -> Option<InvPlane> {
    if up[1].abs() < 0.25 {
        return None;
    }
    let kx = up[0] / up[1];
    let kz = up[2] / up[1];
    let mut m = [[0.0_f64; 3]; 2];
    for (p, &w) in points.iter().zip(weights) {
        let w = w as f64;
        let x = (p.tx - p.ty * kx) as f64;
        let y = (1.0 + p.ty * kz) as f64;
        let r = p.rho as f64;
        m[0][0] += w * x * x;
        m[0][1] += w * x * y;
        m[0][2] += w * x * r;
        m[1][1] += w * y * y;
        m[1][2] += w * y * r;
    }
    m[1][0] = m[0][1];
    let [a, c] = solve_2x2(m)?;
    let b = c * kz - a * kx;
    Some(InvPlane { a, b, c })
}

fn fit_full_plane(points: &[InvPoint], weights: &[f32]) -> Option<InvPlane> {
    let mut m = [[0.0_f64; 4]; 3];
    for (p, &w) in points.iter().zip(weights) {
        let w = w as f64;
        let x = p.tx as f64;
        let y = p.ty as f64;
        let r = p.rho as f64;
        m[0][0] += w * x * x;
        m[0][1] += w * x * y;
        m[0][2] += w * x;
        m[0][3] += w * x * r;
        m[1][1] += w * y * y;
        m[1][2] += w * y;
        m[1][3] += w * y * r;
        m[2][2] += w;
        m[2][3] += w * r;
    }
    m[1][0] = m[0][1];
    m[2][0] = m[0][2];
    m[2][1] = m[1][2];
    let [a, b, c] = solve_3x3(m)?;
    Some(InvPlane { a, b, c })
}

fn fit_flat_plane(points: &[InvPoint], weights: &[f32]) -> Option<InvPlane> {
    let mut w_sum = 0.0_f32;
    let mut r_sum = 0.0_f32;
    for (p, &w) in points.iter().zip(weights) {
        w_sum += w;
        r_sum += w * p.rho;
    }
    (w_sum > 1e-6).then_some(InvPlane {
        a: 0.0,
        b: 0.0,
        c: r_sum / w_sum,
    })
}

fn refine_irls(
    points: &[InvPoint],
    err_per_m2: f32,
    up: [f32; 3],
) -> Option<(InvPlane, [f32; 3], [f32; 3])> {
    if points.is_empty() {
        return None;
    }
    let mut weights: Vec<f32> = points.iter().map(|p| p.weight).collect();
    let n = points.len() as f32;
    let mean_tx = points.iter().map(|p| p.tx).sum::<f32>() / n;
    let mean_ty = points.iter().map(|p| p.ty).sum::<f32>() / n;
    let var_tx = points.iter().map(|p| (p.tx - mean_tx).powi(2)).sum::<f32>() / n;
    let var_ty = points.iter().map(|p| (p.ty - mean_ty).powi(2)).sum::<f32>() / n;
    let cov_xy = points
        .iter()
        .map(|p| (p.tx - mean_tx) * (p.ty - mean_ty))
        .sum::<f32>()
        / n;
    let det_xy = var_tx * var_ty - cov_xy * cov_xy;

    let mut rhos: Vec<f32> = points.iter().map(|p| p.rho).collect();
    rhos.sort_by(f32::total_cmp);
    let huber_delta = (rho_tolerance(rhos[rhos.len() / 2], err_per_m2) * 0.5).max(0.005);

    let fit_once = |w: &[f32]| -> Option<InvPlane> {
        if points.len() >= 4
            && var_ty >= 0.035_f32.powi(2)
            && det_xy > 1e-8
            && let Some(pl) = fit_full_plane(points, w)
            && pl.to_center_normal(points).is_some()
        {
            return Some(pl);
        }
        if points.len() >= 3
            && var_tx >= 0.035_f32.powi(2)
            && let Some(pl) = fit_yaw_only_plane(points, w, up)
            && pl.to_center_normal(points).is_some()
        {
            return Some(pl);
        }
        fit_flat_plane(points, w)
    };

    let mut plane = fit_once(&weights)?;
    for _ in 0..3 {
        for (i, p) in points.iter().enumerate() {
            let err = (p.rho - plane.eval(p.tx, p.ty)).abs();
            let huber = if err <= huber_delta {
                1.0
            } else {
                huber_delta / err
            };
            weights[i] = p.weight * huber;
        }
        if let Some(next) = fit_once(&weights) {
            plane = next;
        }
    }
    let (center, normal) = plane.to_center_normal(points)?;
    Some((plane, center, normal))
}

fn ransac_plane(
    points: &[InvPoint],
    block_slices: &[&[InvPoint]],
    err_per_m2: f32,
    up: [f32; 3],
) -> Option<(InvPlane, [f32; 3], [f32; 3])> {
    if points.len() < 3 {
        return None;
    }
    let mut rhos: Vec<f32> = points.iter().map(|p| p.rho).collect();
    rhos.sort_by(f32::total_cmp);
    let med_rho = rhos[rhos.len() / 2];
    let tol = rho_tolerance(med_rho, err_per_m2);

    let mut candidates = vec![InvPlane {
        a: 0.0,
        b: 0.0,
        c: med_rho,
    }];
    for &blk in block_slices {
        if blk.is_empty() {
            continue;
        }
        let mut br: Vec<f32> = blk.iter().map(|p| p.rho).collect();
        br.sort_by(f32::total_cmp);
        candidates.push(InvPlane {
            a: 0.0,
            b: 0.0,
            c: br[br.len() / 2],
        });
        if blk.len() >= 3
            && let Some((pl, _, _)) = refine_irls(blk, err_per_m2, up)
        {
            candidates.push(pl);
        }
    }

    // Stratified 2-point yaw-only candidates (for single-line horizontal banners).
    let n = points.len();
    let step2 = (n / 12).max(1);
    'yaw_loop: for i in (0..n).step_by(step2) {
        for j in (i + 1..n).step_by(step2) {
            if (points[i].tx - points[j].tx).abs() < 0.04 {
                continue;
            }
            if let Some(pl) = fit_yaw_only_plane(&[points[i], points[j]], &[1.0, 1.0], up)
                && pl.to_center_normal(points).is_some()
            {
                candidates.push(pl);
                if candidates.len() >= 25 {
                    break 'yaw_loop;
                }
            }
        }
    }

    // Stratified 3-point plane candidates distributed across all unassigned points.
    let step3 = (n / 8).max(1);
    'full_loop: for i in (0..n).step_by(step3) {
        for j in (i + step3..n).step_by(step3) {
            for k in (j + step3..n).step_by(step3) {
                if let Some(pl) =
                    fit_full_plane(&[points[i], points[j], points[k]], &[1.0, 1.0, 1.0])
                    && pl.to_center_normal(points).is_some()
                {
                    candidates.push(pl);
                    if candidates.len() >= 72 {
                        break 'full_loop;
                    }
                }
            }
        }
    }

    let mut best_count = 0usize;
    let mut best_cost = f32::INFINITY;
    let mut best_inliers = Vec::new();
    let tol_sq = tol * tol;
    for cand in candidates {
        let mut inliers = Vec::new();
        let mut cost = 0.0_f32;
        for &p in points {
            let d = (p.rho - cand.eval(p.tx, p.ty)).abs();
            if d <= tol {
                inliers.push(p);
                cost += d * d;
            } else {
                cost += tol_sq;
            }
        }
        if inliers.len() > best_count || (inliers.len() == best_count && cost < best_cost) {
            best_count = inliers.len();
            best_cost = cost;
            best_inliers = inliers;
        }
    }
    if best_inliers.len() < 3 {
        return None;
    }
    refine_irls(&best_inliers, err_per_m2, up)
}

fn quad_center(quad: Quad) -> [f32; 2] {
    [
        quad.iter().map(|p| p[0]).sum::<f32>() * 0.25,
        quad.iter().map(|p| p[1]).sum::<f32>() * 0.25,
    ]
}

fn extract_planes(
    img_w: u32,
    img_h: u32,
    blocks: &[TranslatedBlock],
    clean_blocks: &[Vec<InvPoint>],
    err_per_m2: f32,
    up: [f32; 3],
) -> Vec<PlaneSpec> {
    let mut assigned = vec![false; blocks.len()];
    let mut planes: Vec<PlaneSpec> = Vec::new();

    for _ in 0..MAX_OCR_PLANES {
        let block_slices: Vec<&[InvPoint]> = clean_blocks
            .iter()
            .enumerate()
            .filter(|(bi, pts)| !assigned[*bi] && pts.len() >= 3)
            .map(|(_, pts)| pts.as_slice())
            .collect();
        let pool: Vec<InvPoint> = block_slices
            .iter()
            .flat_map(|pts| pts.iter().copied())
            .collect();
        let Some((inv_plane, center, normal)) = ransac_plane(&pool, &block_slices, err_per_m2, up)
        else {
            break;
        };

        let mut members = Vec::new();
        for (bi, pts) in clean_blocks.iter().enumerate() {
            if assigned[bi] || pts.len() < 3 {
                continue;
            }
            let inliers = pts
                .iter()
                .filter(|p| {
                    let pred = inv_plane.eval(p.tx, p.ty);
                    pred > 0.05 && (p.rho - pred).abs() <= rho_tolerance(pred, err_per_m2)
                })
                .count();
            if inliers * 2 >= pts.len() && inliers >= 2 {
                members.push(bi);
            }
        }
        if members.is_empty() {
            break;
        }
        // Final refit using all clean points from the assigned member blocks.
        let member_pts: Vec<InvPoint> = members
            .iter()
            .flat_map(|&bi| clean_blocks[bi].iter().copied())
            .collect();
        let (final_center, final_normal) = refine_irls(&member_pts, err_per_m2, up)
            .map(|(_, c, n)| (c, n))
            .unwrap_or((center, normal));

        for &bi in &members {
            assigned[bi] = true;
        }
        planes.push(PlaneSpec {
            center: final_center,
            normal: final_normal,
            block_indices: members,
        });
    }

    // Soft inheritance: attach remaining blocks (e.g., low-texture or <3 points) to the nearest plane.
    if !planes.is_empty() {
        let diag = (img_w as f32).hypot(img_h as f32);
        let max_dist_sq = (diag * 0.30).powi(2);
        let centers: Vec<[f32; 2]> = blocks
            .iter()
            .map(|b| quad_center(b.source.polygon))
            .collect();
        for bi in 0..blocks.len() {
            if assigned[bi] {
                continue;
            }
            let c = centers[bi];
            let best_plane = planes
                .iter()
                .enumerate()
                .filter_map(|(pi, plane)| {
                    let min_d2 = plane
                        .block_indices
                        .iter()
                        .map(|&mi| {
                            let mc = centers[mi];
                            (mc[0] - c[0]).powi(2) + (mc[1] - c[1]).powi(2)
                        })
                        .fold(f32::INFINITY, f32::min);
                    (min_d2 <= max_dist_sq).then_some((pi, min_d2))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(pi, _)| pi);
            if let Some(pi) = best_plane {
                assigned[bi] = true;
                planes[pi].block_indices.push(bi);
            }
        }
    }

    planes
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn scaled_add(a: [f32; 3], b: [f32; 3], scale: f32) -> [f32; 3] {
    [
        a[0] + b[0] * scale,
        a[1] + b[1] * scale,
        a[2] + b[2] * scale,
    ]
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let length = dot(v, v).sqrt();
    (length.is_finite() && length > 1e-6).then(|| v.map(|x| x / length))
}

fn display_text(block: &TranslatedBlock, source_view: bool) -> String {
    let translated = if source_view {
        String::new()
    } else {
        block
            .translations
            .iter()
            .filter_map(|translation| translation.text.as_deref())
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    };
    if translated.is_empty() {
        block.source.text.clone()
    } else {
        translated
    }
}

#[allow(clippy::too_many_arguments)]
fn build_scene(
    eye: &EyeCapture,
    eye_pose: [[f32; 4]; 3],
    selected: &[TranslatedBlock],
    excluded: &[TranslatedBlock],
    center: [f32; 3],
    normal: [f32; 3],
    opacity: f32,
    source_view: bool,
) -> (Option<OcrPresentation>, Vec<usize>) {
    let Some(axis_x) = normalize([normal[2], 0., -normal[0]]) else {
        return (None, selected.iter().map(|block| block.source.id).collect());
    };
    let axis_y = [
        normal[1] * axis_x[2] - normal[2] * axis_x[1],
        normal[2] * axis_x[0] - normal[0] * axis_x[2],
        normal[0] * axis_x[1] - normal[1] * axis_x[0],
    ];
    let project = |quad: Quad| -> Option<Quad> {
        Homography::from_quad(quad).and_then(Homography::inverse)?;
        let mut projected = [[0.; 2]; 4];
        for (pixel, point) in quad.into_iter().zip(&mut projected) {
            let direction = eye_ray(eye, pixel)?;
            let denom = dot(normal, direction);
            if denom.abs() < 1e-4 {
                return None;
            }
            let distance = dot(normal, center) / denom;
            if !distance.is_finite() || !(0.15..=25.0).contains(&distance) {
                return None;
            }
            let relative = [
                direction[0] * distance - center[0],
                direction[1] * distance - center[1],
                direction[2] * distance - center[2],
            ];
            *point = [dot(relative, axis_x), dot(relative, axis_y)];
        }
        Some(projected)
    };
    let mut blocks = Vec::new();
    let mut unplaced = Vec::new();
    for block in selected {
        let projected = project(block.source.polygon).zip(
            block
                .fragments()
                .iter()
                .map(|fragment| project(fragment.polygon))
                .collect::<Option<Vec<_>>>(),
        );
        let Some((quad, masks)) = projected else {
            unplaced.push(block.source.id);
            continue;
        };
        blocks.push(OcrSceneBlock {
            id: block.source.id,
            text: display_text(block, source_view),
            quad,
            masks,
        });
    }
    if blocks.is_empty() {
        return (None, unplaced);
    }
    let mut extent = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for point in blocks
        .iter()
        .flat_map(|block| std::iter::once(&block.quad).chain(&block.masks))
        .flatten()
    {
        extent = [
            extent[0].min(point[0]),
            extent[1].min(point[1]),
            extent[2].max(point[0]),
            extent[3].max(point[1]),
        ];
    }
    let width = extent[2] - extent[0];
    let height = extent[3] - extent[1];
    if !width.is_finite() || !height.is_finite() || width <= 0.001 || height <= 0.001 {
        unplaced.extend(blocks.iter().map(|block| block.id));
        return (None, unplaced);
    }
    let margin_x = (width * 0.06).clamp(0.015, 0.08);
    let margin_y = (height * 0.08).clamp(0.015, 0.08);
    let [x0, y0, x1, y1] = [
        extent[0] - margin_x,
        extent[1] - margin_y,
        extent[2] + margin_x,
        extent[3] + margin_y,
    ];
    let (width_m, height_m) = (x1 - x0, y1 - y0);
    let normalize_quad = |quad: Quad| quad.map(|[x, y]| [(x - x0) / width_m, (y1 - y) / height_m]);
    for block in &mut blocks {
        block.quad = normalize_quad(block.quad);
        for mask in &mut block.masks {
            *mask = normalize_quad(*mask);
        }
    }
    let excluded = excluded
        .iter()
        .flat_map(TranslatedBlock::fragments)
        .filter_map(|fragment| project(fragment.polygon))
        .map(normalize_quad)
        .collect();
    let position = scaled_add(
        scaled_add(center, axis_x, (x0 + x1) * 0.5),
        axis_y,
        (y0 + y1) * 0.5,
    );
    let local_pose = std::array::from_fn(|r| [axis_x[r], axis_y[r], normal[r], position[r]]);
    let aspect = width_m / height_m;
    let (tex_w, tex_h) = scene_texture_size(aspect);
    let texel_aspect = aspect / (tex_w as f32 / tex_h as f32);
    (
        Some(OcrPresentation {
            plane: PlaneOverlay {
                pose: transform::compose(eye_pose, local_pose),
                width_m,
                texel_aspect,
            },
            blocks: selected
                .iter()
                .filter(|source| blocks.iter().any(|block| block.id == source.source.id))
                .cloned()
                .collect(),
            scene: Arc::new(OcrScene {
                blocks,
                excluded,
                opacity: opacity.clamp(0., 1.),
                aspect,
            }),
        }),
        unplaced,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vr_overlay::ocr_stereo::tests::make_textured_stereo;
    use vrcs_core::ocr::{BlockTranslation, TextBlock};

    fn block_at(id: usize, quad: Quad, text: &str, tr: Option<&str>) -> TranslatedBlock {
        TranslatedBlock {
            fragments: vec![],
            source: TextBlock {
                id,
                text: text.into(),
                confidence: 0.95,
                polygon: quad,
            },
            translations: vec![BlockTranslation {
                target_language: "zh-Hans".into(),
                text: tr.map(str::to_string),
                error_code: None,
            }],
        }
    }

    #[test]
    fn cached_geometry_reuses_planes_when_streaming_translations_arrive() {
        let quad = [[80.0, 70.0], [240.0, 70.0], [240.0, 150.0], [80.0, 150.0]];
        let eyes = make_textured_stereo(2.0, [0.0, 0.0], quad, false);
        let mut blocks = vec![block_at(0, quad, "Settings", None)];
        let mut renderer = PlaneRenderer::default();
        let (first, fb0, _) = renderer.render(&eyes, &blocks, 0.9, false).unwrap();
        assert_eq!(first.len(), 1);
        assert!(fb0.is_empty());
        assert!((first[0].plane.pose[2][3] + 2.0).abs() < 0.05);

        blocks[0].translations[0].text = Some("设置".into());
        assert!(renderer.geometry.as_ref().unwrap().matches(&eyes, &blocks));
        let (updated, _, _) = renderer.render(&eyes, &blocks, 0.9, false).unwrap();
        assert_eq!(updated[0].plane.pose, first[0].plane.pose);
        assert_eq!(updated[0].scene.blocks[0].text, "设置");
    }

    #[test]
    fn single_line_angled_banner_recovers_yaw_tilt_instead_of_falling_back() {
        let quad = [[60.0, 108.0], [260.0, 108.0], [260.0, 128.0], [60.0, 128.0]];
        let eyes = make_textured_stereo(2.0, [0.45, 0.0], quad, false);
        let blocks = vec![block_at(
            0,
            quad,
            "Welcome to VRChat",
            Some("欢迎来到 VRChat"),
        )];
        let (planes, fallback, _) = PlaneRenderer::default()
            .render(&eyes, &blocks, 0.9, false)
            .unwrap();
        assert_eq!(planes.len(), 1);
        assert!(fallback.is_empty());
        let expected_n = normalize([-0.45, 0.0, 1.0]).unwrap();
        let actual_n = planes[0].plane.pose.map(|r| r[2]);
        assert!(
            dot(expected_n, actual_n) > 0.97,
            "expected yaw tilt {expected_n:?}, got {actual_n:?}"
        );
    }

    #[test]
    fn multi_plane_clustering_separates_distinct_depths_and_inherits_nearby_low_texture_block() {
        let near_q = [[40.0, 50.0], [150.0, 50.0], [150.0, 100.0], [40.0, 100.0]];
        let near_neighbor = [[40.0, 110.0], [120.0, 110.0], [120.0, 130.0], [40.0, 130.0]];
        let far_q = [
            [180.0, 130.0],
            [290.0, 130.0],
            [290.0, 190.0],
            [180.0, 190.0],
        ];

        let mut eyes = make_textured_stereo(1.4, [0.0, 0.0], near_q, false);
        let far_eyes = make_textured_stereo(3.4, [0.0, 0.0], far_q, false);
        let w = eyes[0].image.width as usize;
        // Composite far_q region from far_eyes into eyes, leaving near_neighbor uniform so it must soft-inherit.
        for ei in 0..2 {
            for y in 115..210 {
                for x in 160..310 {
                    let off = (y * w + x) * 4;
                    eyes[ei].image.pixels[off..off + 4]
                        .copy_from_slice(&far_eyes[ei].image.pixels[off..off + 4]);
                }
            }
        }
        for y in 104..138 {
            for x in 32..128 {
                let off = (y * w + x) * 4;
                eyes[0].image.pixels[off..off + 4].copy_from_slice(&[128, 128, 128, 255]);
            }
        }

        let blocks = vec![
            block_at(0, near_q, "Near", Some("近处")),
            block_at(1, near_neighbor, "Sub", Some("邻近")),
            block_at(2, far_q, "Far", Some("远处")),
        ];
        let (planes, fallback, _) = PlaneRenderer::default()
            .render(&eyes, &blocks, 0.9, false)
            .unwrap();
        assert_eq!(planes.len(), 2, "expected 2 distinct depth planes");
        assert!(fallback.is_empty());
        let mut by_depth: Vec<(f32, usize)> = planes
            .iter()
            .map(|p| (-p.plane.pose[2][3], p.blocks.len()))
            .collect();
        by_depth.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!((by_depth[0].0 - 1.4).abs() < 0.08, "{by_depth:?}");
        assert_eq!(
            by_depth[0].1, 2,
            "expected near_neighbor to soft-inherit onto near plane"
        );
        assert!((by_depth[1].0 - 3.4).abs() < 0.15, "{by_depth:?}");
        assert_eq!(by_depth[1].1, 1);
    }

    #[test]
    fn uniform_or_pixel_less_capture_falls_back_cleanly() {
        let quad = [[80.0, 70.0], [240.0, 70.0], [240.0, 150.0], [80.0, 150.0]];
        let eyes = make_textured_stereo(2.0, [0.0, 0.0], quad, true);
        let blocks = vec![block_at(0, quad, "Blank", Some("空白"))];
        let (planes, fallback, _) = PlaneRenderer::default()
            .render(&eyes, &blocks, 0.9, false)
            .unwrap();
        assert!(planes.is_empty());
        assert_eq!(fallback.len(), 1);
    }
}
