use super::pose::SpaceId;
use super::renderer::Texture;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
pub struct CaptureMotion {
    pub velocity_m_s: [f32; 3],
    pub angular_vel_rad_s: [f32; 3],
}

#[derive(Clone)]
pub struct EyeCapture {
    pub image: Texture,
    /// Image-space tangent bounds [left, right, top, bottom], with Y pointing down.
    pub projection: [f32; 4],
    pub eye_to_head: [[f32; 4]; 3],
    /// Sampled near mirror readback; OpenVR does not guarantee a synchronized frame.
    pub head_pose: [[f32; 4]; 3],
}

impl EyeCapture {
    pub fn calibration(&self) -> Self {
        Self {
            image: Texture {
                width: self.image.width,
                height: self.image.height,
                pixels: Vec::new(),
            },
            projection: self.projection,
            eye_to_head: self.eye_to_head,
            head_pose: self.head_pose,
        }
    }

    pub fn tracking_to_eye(&self) -> [[f32; 4]; 3] {
        super::transform::inverse(super::transform::compose(self.head_pose, self.eye_to_head))
    }
}

pub fn eye_ray(eye: &EyeCapture, pixel: [f32; 2]) -> Option<[f32; 3]> {
    let [l, r, t, b] = eye.projection;
    if eye.image.width == 0
        || eye.image.height == 0
        || l >= r
        || t >= b
        || !eye
            .projection
            .iter()
            .chain(pixel.iter())
            .all(|v| v.is_finite())
        || pixel[0] < 0.
        || pixel[1] < 0.
        || pixel[0] > eye.image.width as f32
        || pixel[1] > eye.image.height as f32
    {
        return None;
    }
    Some([
        l + (r - l) * pixel[0] / eye.image.width as f32,
        -(t + (b - t) * pixel[1] / eye.image.height as f32),
        -1.,
    ])
}

/// Computes the right/secondary eye pixel ROI covering the entire `[0.30m, 20.0m]`
/// epipolar envelope of `primary_bounds` in `primary`.
pub fn epipolar_crop_bounds(
    primary: &EyeCapture,
    primary_bounds: [u32; 4],
    secondary: &EyeCapture,
    secondary_size: [u32; 2],
) -> Option<[u32; 4]> {
    let [pl, pt, pr, pb] = primary_bounds;
    let [sw, sh] = secondary_size;
    if pl >= pr || pt >= pb || sw < 4 || sh < 4 {
        return None;
    }
    let [sl, sr, st, sb] = secondary.projection;
    if !secondary.projection.iter().all(|v| v.is_finite()) || sl >= sr || st >= sb {
        return None;
    }
    let primary_to_secondary = super::transform::compose(
        secondary.tracking_to_eye(),
        super::transform::compose(primary.head_pose, primary.eye_to_head),
    );
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let corners = [
        [pl as f32, pt as f32],
        [pr as f32, pt as f32],
        [pr as f32, pb as f32],
        [pl as f32, pb as f32],
    ];
    for corner in corners {
        let ray = eye_ray(primary, corner)?;
        for depth in [0.30_f32, 20.0_f32] {
            let p0 = [ray[0] * depth, ray[1] * depth, ray[2] * depth];
            let p1: [f32; 3] = std::array::from_fn(|r| {
                primary_to_secondary[r][3]
                    + (0..3)
                        .map(|c| primary_to_secondary[r][c] * p0[c])
                        .sum::<f32>()
            });
            if p1[2] >= -0.05 || !p1.iter().all(|v| v.is_finite()) {
                continue;
            }
            let px = (p1[0] / -p1[2] - sl) / (sr - sl) * sw as f32;
            let py = (-p1[1] / -p1[2] - st) / (sb - st) * sh as f32;
            min_x = min_x.min(px);
            min_y = min_y.min(py);
            max_x = max_x.max(px);
            max_y = max_y.max(py);
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return None;
    }
    const PAD: f32 = 16.0;
    let l = (min_x - PAD).floor().clamp(0.0, sw as f32) as u32;
    let t = (min_y - PAD).floor().clamp(0.0, sh as f32) as u32;
    let r = (max_x + PAD).ceil().clamp(0.0, sw as f32) as u32;
    let b = (max_y + PAD).ceil().clamp(0.0, sh as f32) as u32;
    (r > l + 2 && b > t + 2).then_some([l, t, r, b])
}

pub fn projection_from_openvr([left, right, top, bottom]: [f32; 4]) -> [f32; 4] {
    // OpenVR's "top" is the lower Y bound; "bottom" is the upper Y bound.
    [left, right, -bottom, -top]
}

pub fn crop_projection(
    [left, right, top, bottom]: [f32; 4],
    [width, height]: [u32; 2],
    [x, y, end_x, end_y]: [u32; 4],
) -> [f32; 4] {
    let horizontal = (right - left) / width as f32;
    let vertical = (bottom - top) / height as f32;
    [
        left + x as f32 * horizontal,
        left + end_x as f32 * horizontal,
        top + y as f32 * vertical,
        top + end_y as f32 * vertical,
    ]
}

pub const OCR_MOVEMENT_LIMIT_M: f32 = 0.05;
pub const OCR_ROTATION_LIMIT_DEG: f32 = 2.5;

pub fn pose_within_capture_limit(
    before: [[f32; 4]; 3],
    after: [[f32; 4]; 3],
    limit_m: f32,
    limit_deg: f32,
) -> bool {
    if !limit_m.is_finite()
        || limit_m < 0.
        || !limit_deg.is_finite()
        || !(0.0..=180.0).contains(&limit_deg)
    {
        return false;
    }
    if !before
        .iter()
        .flatten()
        .chain(after.iter().flatten())
        .all(|v| v.is_finite())
    {
        return false;
    }
    let moved_sq: f32 = (0..3).map(|r| (before[r][3] - after[r][3]).powi(2)).sum();
    if moved_sq > limit_m.powi(2) {
        return false;
    }
    let trace: f32 = (0..3)
        .map(|c| (0..3).map(|r| before[r][c] * after[r][c]).sum::<f32>())
        .sum();
    ((trace - 1.0) * 0.5).clamp(-1.0, 1.0) >= limit_deg.to_radians().cos()
}

#[derive(Clone)]
pub struct StereoCapture {
    pub eyes: Vec<EyeCapture>,
    #[cfg(test)]
    pub pose: [[f32; 4]; 3],
    pub scene_pid: u32,
    pub captured_at: Instant,
    pub origin: SpaceId,
    pub motion: CaptureMotion,
}

impl StereoCapture {
    pub fn calibration(&self) -> Self {
        Self {
            eyes: self.eyes.iter().map(EyeCapture::calibration).collect(),
            #[cfg(test)]
            pose: self.pose,
            scene_pid: self.scene_pid,
            captured_at: self.captured_at,
            origin: self.origin,
            motion: self.motion,
        }
    }
}

pub fn dump_debug_capture(
    scan_id: u64,
    capture: &StereoCapture,
    vertical_residual_px: f32,
    plane_count: usize,
    block_count: usize,
) {
    let Some(dir) = std::env::var_os("VRCS_OCR_DEBUG_DIR").filter(|d| !d.is_empty()) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let capture = capture.clone();
    std::thread::spawn(move || {
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let eyes_meta: Vec<_> = capture
            .eyes
            .iter()
            .enumerate()
            .map(|(i, eye)| {
                serde_json::json!({
                    "eye": i,
                    "width": eye.image.width,
                    "height": eye.image.height,
                    "projection": eye.projection,
                    "eye_to_head": eye.eye_to_head,
                    "head_pose": eye.head_pose,
                })
            })
            .collect();
        let meta = serde_json::json!({
            "scan_id": scan_id,
            "scene_pid": capture.scene_pid,
            "origin": capture.origin.0,
            "velocity_m_s": capture.motion.velocity_m_s,
            "angular_vel_rad_s": capture.motion.angular_vel_rad_s,
            "vertical_residual_px": vertical_residual_px,
            "plane_count": plane_count,
            "block_count": block_count,
            "eyes": eyes_meta,
        });
        if let Ok(json) = serde_json::to_vec_pretty(&meta) {
            let _ = std::fs::write(dir.join(format!("scan_{scan_id}.json")), json);
        }
        for (idx, suffix) in [(0usize, "left"), (1usize, "right")] {
            if let Some(eye) = capture.eyes.get(idx)
                && !eye.image.pixels.is_empty()
                && let Ok(bytes) = crate::desktop_capture::image::encode_png(
                    &crate::desktop_capture::image::Image {
                        width: eye.image.width,
                        height: eye.image.height,
                        pixels: eye.image.pixels.clone(),
                    },
                )
            {
                let _ = std::fs::write(dir.join(format!("scan_{scan_id}_{suffix}.png")), bytes);
            }
        }
    });
}

pub struct CaptureCrop {
    pub image: Texture,
    pub offset: [f32; 2],
    pub scale: [f32; 2],
}
#[derive(Clone, Copy)]
pub struct CropTransform {
    offset: [f32; 2],
    scale: [f32; 2],
}
impl CaptureCrop {
    pub fn transform(&self) -> CropTransform {
        CropTransform {
            offset: self.offset,
            scale: self.scale,
        }
    }
}
impl CropTransform {
    pub fn restore_group(&self, block: &mut vrcs_core::ocr::TranslatedBlock) {
        self.restore(&mut block.source.polygon);
        for fragment in &mut block.fragments {
            self.restore(&mut fragment.polygon);
        }
    }

    pub fn restore(&self, polygon: &mut [[f32; 2]; 4]) {
        for [x, y] in polygon {
            *x = *x * self.scale[0] + self.offset[0];
            *y = *y * self.scale[1] + self.offset[1];
        }
    }

    pub fn to_crop_quad(self, polygon: [[f32; 2]; 4]) -> [[f32; 2]; 4] {
        polygon.map(|[x, y]| {
            [
                (x - self.offset[0]) / self.scale[0],
                (y - self.offset[1]) / self.scale[1],
            ]
        })
    }
}

pub fn center_crop(image: &Texture, fraction: f32) -> Result<CaptureCrop, String> {
    region_crop(image, center_bounds(image.width, image.height, fraction)?)
}

pub fn center_bounds(width: u32, height: u32, fraction: f32) -> Result<[u32; 4], String> {
    if !fraction.is_finite() || !(0.1..=1.0).contains(&fraction) {
        return Err("Invalid OCR crop".into());
    }
    if width == 0 || height == 0 {
        return Err("Invalid OCR crop".into());
    }
    let crop_width = ((width as f32 * fraction).round() as u32).clamp(1, width);
    let crop_height = ((height as f32 * fraction).round() as u32).clamp(1, height);
    let x = (width - crop_width) / 2;
    let y = (height - crop_height) / 2;
    Ok([x, y, x + crop_width, y + crop_height])
}

pub fn region_crop(image: &Texture, bounds: [u32; 4]) -> Result<CaptureCrop, String> {
    region_crop_max_edge(image, bounds, 1536)
}

pub fn region_crop_max_edge(
    image: &Texture,
    [x, y, right, bottom]: [u32; 4],
    max_edge: u32,
) -> Result<CaptureCrop, String> {
    if image.width == 0
        || image.height == 0
        || image.width > 16384
        || image.height > 16384
        || image.pixels.len() > 128 * 1024 * 1024
        || image.pixels.len() != image.width as usize * image.height as usize * 4
        || x >= right
        || y >= bottom
        || right > image.width
        || bottom > image.height
    {
        return Err("Invalid OCR crop".into());
    }
    let width = right - x;
    let height = bottom - y;
    let factor = (max_edge.max(1) as f32 / width.max(height) as f32).min(1.0);
    let output_width = ((width as f32 * factor).round() as u32).max(1);
    let output_height = ((height as f32 * factor).round() as u32).max(1);
    let scale_x = width as f32 / output_width as f32;
    let scale_y = height as f32 / output_height as f32;
    let out_row_len = output_width as usize * 4;
    if output_width == width && output_height == height {
        let mut pixels = Vec::with_capacity(out_row_len * output_height as usize);
        for row in 0..output_height {
            let offset = ((y + row) as usize * image.width as usize + x as usize) * 4;
            pixels.extend_from_slice(&image.pixels[offset..offset + width as usize * 4]);
        }
        return Ok(CaptureCrop {
            image: Texture {
                width: output_width,
                height: output_height,
                pixels,
            },
            offset: [x as f32, y as f32],
            scale: [
                width as f32 / output_width as f32,
                height as f32 / output_height as f32,
            ],
        });
    }
    let mut col_offsets_weights = Vec::with_capacity(output_width as usize * 2);
    let mut col_spans = Vec::with_capacity(output_width as usize);
    for column in 0..output_width {
        let left = x as f32 + column as f32 * scale_x;
        let right = x as f32 + (column + 1) as f32 * scale_x;
        let start = col_offsets_weights.len();
        for source_x in left.floor() as u32..(right.ceil() as u32).min(x + width) {
            let weight_x = (right.min(source_x as f32 + 1.0) - left.max(source_x as f32)) / scale_x;
            col_offsets_weights.push((source_x as usize * 4, weight_x));
        }
        col_spans.push((start, col_offsets_weights.len()));
    }
    let mut pixels = vec![0u8; out_row_len * output_height as usize];
    let mut horiz_row = vec![0.0_f32; out_row_len];
    let mut accum = vec![0.0_f32; out_row_len];
    let mut cached_y: Option<u32> = None;
    let src_stride = image.width as usize * 4;
    let max_y = y + height;
    for row in 0..output_height {
        accum.fill(0.0);
        let top = y as f32 + row as f32 * scale_y;
        let bottom = y as f32 + (row + 1) as f32 * scale_y;
        for source_y in top.floor() as u32..(bottom.ceil() as u32).min(max_y) {
            if cached_y != Some(source_y) {
                let row_offset = source_y as usize * src_stride;
                for (col_idx, &(start, end)) in col_spans.iter().enumerate() {
                    let mut sum = [0.0_f32; 4];
                    for &(col_offset, weight_x) in &col_offsets_weights[start..end] {
                        let offset = row_offset + col_offset;
                        sum[0] += image.pixels[offset] as f32 * weight_x;
                        sum[1] += image.pixels[offset + 1] as f32 * weight_x;
                        sum[2] += image.pixels[offset + 2] as f32 * weight_x;
                        sum[3] += image.pixels[offset + 3] as f32 * weight_x;
                    }
                    horiz_row[col_idx * 4..col_idx * 4 + 4].copy_from_slice(&sum);
                }
                cached_y = Some(source_y);
            }
            let weight_y = (bottom.min(source_y as f32 + 1.0) - top.max(source_y as f32)) / scale_y;
            for (acc, &val) in accum.iter_mut().zip(&horiz_row) {
                *acc += val * weight_y;
            }
        }
        let row_out = row as usize * out_row_len;
        for (dst, &val) in pixels[row_out..row_out + out_row_len]
            .iter_mut()
            .zip(&accum)
        {
            *dst = val.round().clamp(0.0, 255.0) as u8;
        }
    }
    Ok(CaptureCrop {
        image: Texture {
            width: output_width,
            height: output_height,
            pixels,
        },
        offset: [x as f32, y as f32],
        scale: [
            width as f32 / output_width as f32,
            height as f32 / output_height as f32,
        ],
    })
}

#[cfg(test)]
pub fn encode_png(image: Texture) -> Result<Vec<u8>, String> {
    if image.width > 16384 || image.height > 16384 {
        return Err("Invalid OCR image dimensions".into());
    }
    let image = crate::desktop_capture::image::Image {
        width: image.width,
        height: image.height,
        pixels: image.pixels,
    };
    let bytes = crate::desktop_capture::image::encode_png(&image)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Encoded OCR image exceeds size limit".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_readback_keeps_the_same_eye_rays() {
        let projection = [-1., 1., -0.75, 0.75];
        let cropped = crop_projection(projection, [400, 300], [100, 50, 300, 250]);
        assert_eq!(cropped, [-0.5, 0.5, -0.5, 0.5]);
        // The original pixel (150, 100) becomes crop pixel (50, 50).
        assert_eq!(projection[0] + 150. / 400. * 2., cropped[0] + 50. / 200.);
        assert_eq!(projection[2] + 100. / 300. * 1.5, cropped[2] + 50. / 200.);
    }

    #[test]
    fn projection_view_maps_tracking_points_into_each_eye_after_head_rotation() {
        let head = super::super::transform::matrix(0., 90., 0., [1., 2., 3.]);
        for x in [-0.03, 0.03] {
            let eye = EyeCapture {
                image: Texture {
                    width: 1,
                    height: 1,
                    pixels: vec![],
                },
                projection: [-1., 1., -1., 1.],
                eye_to_head: super::super::transform::matrix(0., 0., 0., [x, 0., 0.]),
                head_pose: head,
            };
            let view = eye.tracking_to_eye();
            let world = [0.5, 2., 3.];
            let local: [f32; 3] = std::array::from_fn(|r| {
                view[r][3] + (0..3).map(|c| view[r][c] * world[c]).sum::<f32>()
            });
            for (actual, expected) in local.into_iter().zip([-x, 0., -0.5]) {
                assert!(
                    (actual - expected).abs() < 0.00001,
                    "{actual} != {expected}"
                );
            }
        }
    }

    #[test]
    fn dragged_crop_uses_selected_pixels_and_restores_off_center_coordinates() {
        let image = Texture {
            width: 4,
            height: 4,
            pixels: (0..16).flat_map(|value| [value, 0, 0, 255]).collect(),
        };
        let crop = region_crop(&image, [2, 0, 4, 2]).unwrap();
        assert_eq!(
            crop.image.pixels,
            vec![2, 0, 0, 255, 3, 0, 0, 255, 6, 0, 0, 255, 7, 0, 0, 255]
        );
        let mut polygon = [[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
        crop.transform().restore(&mut polygon);
        assert_eq!(polygon, [[2., 0.], [4., 0.], [4., 2.], [2., 2.]]);
        assert!(region_crop(&image, [4, 0, 5, 2]).is_err());
        assert!(region_crop(&image, [2, 0, 2, 2]).is_err());
    }

    #[test]
    fn crop_restore_preserves_each_group_member_coordinate() {
        use vrcs_core::ocr::{TextBlock, TranslatedBlock};
        let source = TextBlock {
            id: 0,
            text: "two lines".into(),
            confidence: 0.9,
            polygon: [[0., 0.], [2., 0.], [2., 2.], [0., 2.]],
        };
        let mut block = TranslatedBlock {
            source: source.clone(),
            fragments: vec![source],
            translations: vec![],
        };
        let transform = CropTransform {
            offset: [10., 20.],
            scale: [2., 3.],
        };
        transform.restore_group(&mut block);
        assert_eq!(
            block.source.polygon,
            [[10., 20.], [14., 20.], [14., 26.], [10., 26.]]
        );
        assert_eq!(
            block.fragments[0].polygon,
            [[10., 20.], [14., 20.], [14., 26.], [10., 26.]]
        );
    }

    #[test]
    fn small_translation_and_rotation_are_allowed_while_large_motion_is_rejected() {
        let before = super::super::transform::matrix(0., 0., 0., [0.; 3]);
        assert!(pose_within_capture_limit(
            before,
            super::super::transform::matrix(0., 1.5, 0., [0.02, 0., 0.]),
            0.05,
            2.5,
        ));
        assert!(!pose_within_capture_limit(
            before,
            super::super::transform::matrix(0., 4.0, 0., [0., 0., 0.]),
            0.05,
            2.5,
        ));
        assert!(!pose_within_capture_limit(
            before,
            super::super::transform::matrix(0., 0., 0., [0.06, 0., 0.]),
            0.05,
            2.5,
        ));
        let mut invalid = before;
        invalid[0][0] = f32::NAN;
        assert!(!pose_within_capture_limit(before, invalid, 0.05, 2.5));
    }

    #[test]
    fn ocr_center_crop_and_coordinate_restore_keep_original_eye_positions() {
        let image = Texture {
            width: 4,
            height: 4,
            pixels: (0..16).flat_map(|value| [value, 0, 0, 255]).collect(),
        };
        let crop = center_crop(&image, 0.5).unwrap();
        assert_eq!((crop.image.width, crop.image.height), (2, 2));
        assert_eq!(
            crop.image.pixels,
            vec![5, 0, 0, 255, 6, 0, 0, 255, 9, 0, 0, 255, 10, 0, 0, 255]
        );
        let mut polygon = [[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
        crop.transform().restore(&mut polygon);
        assert_eq!(polygon, [[1., 1.], [3., 1.], [3., 3.], [1., 3.]]);
        let image = Texture {
            width: 3072,
            height: 2,
            pixels: vec![255; 3072 * 2 * 4],
        };
        let crop = center_crop(&image, 1.0).unwrap();
        assert_eq!((crop.image.width, crop.image.height), (1536, 1));
        let mut polygon = [[0., 0.], [10., 0.], [10., 1.], [0., 1.]];
        crop.transform().restore(&mut polygon);
        assert_eq!(polygon, [[0., 0.], [20., 0.], [20., 2.], [0., 2.]]);
    }

    #[test]
    fn fractional_downsampling_preserves_color_alpha_and_crop_offset() {
        let image = Texture {
            width: 2054,
            height: 1,
            pixels: (0..2054)
                .flat_map(|x| {
                    let value = ((x + 1) % 4 * 60) as u8;
                    [value, 180 - value, value, 180 - value]
                })
                .collect(),
        };
        let crop = region_crop(&image, [3, 0, 2051, 1]).unwrap();
        assert_eq!((crop.image.width, crop.image.height), (1536, 1));
        assert_eq!(
            &crop.image.pixels[..12],
            &[15, 165, 15, 165, 90, 90, 90, 90, 165, 15, 165, 15]
        );
        let mut polygon = [[0., 0.], [1536., 0.], [1536., 1.], [0., 1.]];
        crop.transform().restore(&mut polygon);
        assert_eq!(polygon, [[3., 0.], [2051., 0.], [2051., 1.], [3., 1.]]);
    }

    #[test]
    fn ultrawide_capture_is_resized_before_recognition() {
        let image = Texture {
            width: 5120,
            height: 2,
            pixels: [20, 40, 60, 255].repeat(5120 * 2),
        };
        let crop = center_crop(&image, 1.0).unwrap();
        assert_eq!((crop.image.width, crop.image.height), (1536, 1));
        assert_eq!(&crop.image.pixels[..4], &[20, 40, 60, 255]);
    }

    #[test]
    fn ocr_crop_area_sampling_preserves_a_thin_stroke_at_two_to_one_scale() {
        let mut pixels = [255_u8, 255, 255, 255].repeat(3072 * 2);
        for row in 0..2 {
            pixels[(row * 3072 + 1) * 4..(row * 3072 + 2) * 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        let crop = center_crop(
            &Texture {
                width: 3072,
                height: 2,
                pixels,
            },
            1.0,
        )
        .unwrap();

        assert_eq!((crop.image.width, crop.image.height), (1536, 1));
        assert_eq!(&crop.image.pixels[..4], &[128, 128, 128, 255]);
    }

    #[test]
    fn ocr_crop_area_sampling_preserves_a_thin_stroke_at_noninteger_scale() {
        let mut pixels = [255_u8, 255, 255, 255].repeat(3073);
        pixels[4..8].copy_from_slice(&[0, 0, 0, 255]);
        let crop = center_crop(
            &Texture {
                width: 3073,
                height: 1,
                pixels,
            },
            1.0,
        )
        .unwrap();

        assert_eq!((crop.image.width, crop.image.height), (1536, 1));
        assert_eq!(&crop.image.pixels[..4], &[128, 128, 128, 255]);
        assert_eq!(&crop.image.pixels[(1535 * 4)..], &[255, 255, 255, 255]);
    }

    #[test]
    fn ocr_crop_restore_maps_output_edges_to_fractional_crop_bounds() {
        let image = Texture {
            width: 4095,
            height: 3073,
            pixels: vec![255; 4095 * 3073 * 4],
        };
        let crop = center_crop(&image, 0.75).unwrap();
        assert_eq!((crop.image.width, crop.image.height), (1536, 1153));
        let mut polygon = [
            [0., 0.],
            [crop.image.width as f32, 0.],
            [crop.image.width as f32, crop.image.height as f32],
            [0., crop.image.height as f32],
        ];
        crop.transform().restore(&mut polygon);
        assert_eq!(
            polygon,
            [[512., 384.], [3583., 384.], [3583., 2689.], [512., 2689.]]
        );
    }

    #[test]
    fn ocr_png_preserves_capture_dimensions_and_rgba_channels() {
        let pixels = [10, 20, 30, 255].repeat(6);
        let encoded = encode_png(Texture {
            width: 3,
            height: 2,
            pixels: pixels.clone(),
        })
        .unwrap();
        let mut decoder = png::Decoder::new(std::io::Cursor::new(encoded))
            .read_info()
            .unwrap();
        let mut decoded = vec![0; decoder.output_buffer_size().unwrap()];
        let output = decoder.next_frame(&mut decoded).unwrap();
        assert_eq!((output.width, output.height), (3, 2));
        assert_eq!(&decoded[..output.buffer_size()], &pixels);
    }

    #[test]
    fn epipolar_crop_bounds_covers_near_and_far_depths() {
        let head = super::super::transform::matrix(0., 0., 0., [0.; 3]);
        let eye0 = EyeCapture {
            image: Texture {
                width: 400,
                height: 400,
                pixels: vec![],
            },
            projection: [-1., 1., -1., 1.],
            eye_to_head: super::super::transform::matrix(0., 0., 0., [-0.032, 0., 0.]),
            head_pose: head,
        };
        let eye1 = EyeCapture {
            eye_to_head: super::super::transform::matrix(0., 0., 0., [0.032, 0., 0.]),
            ..eye0.clone()
        };
        let bounds = epipolar_crop_bounds(&eye0, [150, 150, 250, 250], &eye1, [400, 400]).unwrap();
        // At 0.30m depth, disparity is ~0.064 / 0.30 * 200 ≈ 42.7px leftward in eye1.
        assert!(bounds[0] < 105 && bounds[2] >= 250, "{bounds:?}");
        assert!(bounds[1] <= 140 && bounds[3] >= 260, "{bounds:?}");
    }
}
