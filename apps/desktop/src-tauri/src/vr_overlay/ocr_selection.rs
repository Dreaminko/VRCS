use super::ocr_capture::{CaptureCrop, EyeCapture, region_crop, region_crop_max_edge};
use super::pose::SpaceId;

const SCENE_REFERENCE_DEPTH_M: f32 = 2.0;

#[derive(Clone)]
pub struct Selection {
    basis: [[f32; 4]; 3],
    world: [[f32; 3]; 4],
    pub scene_pid: u32,
    pub origin: SpaceId,
}

impl Selection {
    pub fn from_corners(
        corners: [[f32; 3]; 2],
        basis: [[f32; 4]; 3],
        scene_pid: u32,
        origin: SpaceId,
    ) -> Option<Self> {
        Self::from_basis_corners(
            corners,
            super::transform::level_roll(basis),
            scene_pid,
            origin,
        )
    }

    fn from_basis_corners(
        corners: [[f32; 3]; 2],
        basis: [[f32; 4]; 3],
        scene_pid: u32,
        origin: SpaceId,
    ) -> Option<Self> {
        if corners
            .iter()
            .flatten()
            .chain(basis.iter().flatten())
            .any(|v| !v.is_finite())
        {
            return None;
        }
        // Reuse the initial frame axes. Head motion changes projection, not frame geometry.
        let view = super::transform::inverse(basis);
        let corners: [[f32; 3]; 2] = corners.map(|point| {
            std::array::from_fn(|r| view[r][3] + (0..3).map(|c| view[r][c] * point[c]).sum::<f32>())
        });
        if corners.iter().flatten().any(|v| !v.is_finite())
            || corners.iter().any(|p| !(-2.0..=-0.05).contains(&p[2]))
        {
            return None;
        }
        let depth = (corners[0][2] + corners[1][2]) * 0.5;
        let flat = corners.map(|p| {
            let scale = depth / p[2];
            [p[0] * scale, p[1] * scale, depth]
        });
        let left_x = flat[0][0].min(flat[1][0]);
        let right_x = flat[0][0].max(flat[1][0]);
        let bottom = flat[0][1].min(flat[1][1]);
        let top = flat[0][1].max(flat[1][1]);
        if right_x - left_x < 0.015 || top - bottom < 0.015 {
            return None;
        }
        let world = [
            [left_x, top, depth],
            [right_x, top, depth],
            [right_x, bottom, depth],
            [left_x, bottom, depth],
        ]
        .map(|p| {
            std::array::from_fn(|r| basis[r][3] + (0..3).map(|c| basis[r][c] * p[c]).sum::<f32>())
        });
        Some(Self {
            basis,
            world,
            scene_pid,
            origin,
        })
    }

    pub fn with_corners(&self, corners: [[f32; 3]; 2]) -> Option<Self> {
        Self::from_basis_corners(corners, self.basis, self.scene_pid, self.origin)
    }

    pub fn project(&self, eye: &EyeCapture) -> Option<[[f32; 2]; 4]> {
        let head_view = super::transform::inverse(eye.head_pose);
        let eye_view = super::transform::inverse(eye.eye_to_head);
        let [left, right, top, bottom] = eye.projection;
        if !eye
            .projection
            .iter()
            .chain(head_view.iter().flatten())
            .chain(eye_view.iter().flatten())
            .all(|v| v.is_finite())
            || left >= right
            || top >= bottom
            || eye.image.width == 0
            || eye.image.height == 0
        {
            return None;
        }
        let mut quad = [[0.; 2]; 4];
        for (world, pixel) in self.world.iter().zip(&mut quad) {
            let head_local: [f32; 3] = std::array::from_fn(|r| {
                head_view[r][3] + (0..3).map(|c| head_view[r][c] * world[c]).sum::<f32>()
            });
            if head_local[2] >= -0.01 {
                return None;
            }
            let ref_depth = (-head_local[2]).max(SCENE_REFERENCE_DEPTH_M);
            let scale = ref_depth / -head_local[2];
            let scene_head = [head_local[0] * scale, head_local[1] * scale, -ref_depth];
            let local: [f32; 3] = std::array::from_fn(|r| {
                eye_view[r][3] + (0..3).map(|c| eye_view[r][c] * scene_head[c]).sum::<f32>()
            });
            if local[2] >= -0.01 {
                return None;
            }
            *pixel = [
                (local[0] / -local[2] - left) / (right - left) * eye.image.width as f32,
                (-local[1] / -local[2] - top) / (bottom - top) * eye.image.height as f32,
            ];
        }
        Some(quad)
    }

    pub fn crop_bounds(&self, eye: &EyeCapture) -> Option<[u32; 4]> {
        let quad = self.project(eye)?;
        let bounds = [
            quad.iter()
                .map(|p| p[0])
                .fold(f32::INFINITY, f32::min)
                .floor()
                .clamp(0., eye.image.width as f32) as u32,
            quad.iter()
                .map(|p| p[1])
                .fold(f32::INFINITY, f32::min)
                .floor()
                .clamp(0., eye.image.height as f32) as u32,
            quad.iter()
                .map(|p| p[0])
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .clamp(0., eye.image.width as f32) as u32,
            quad.iter()
                .map(|p| p[1])
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .clamp(0., eye.image.height as f32) as u32,
        ];
        (bounds[2] >= bounds[0] + 2 && bounds[3] >= bounds[1] + 2).then_some(bounds)
    }

    pub fn preview(&self) -> super::ocr_plane::PlaneOverlay {
        let right: [f32; 3] = std::array::from_fn(|i| self.world[1][i] - self.world[0][i]);
        let up: [f32; 3] = std::array::from_fn(|i| self.world[0][i] - self.world[3][i]);
        let width_m = right.iter().map(|v| v * v).sum::<f32>().sqrt();
        let height_m = up.iter().map(|v| v * v).sum::<f32>().sqrt();
        let x = right.map(|v| v / width_m);
        let y = up.map(|v| v / height_m);
        let z = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        let pose = std::array::from_fn(|i| {
            [
                x[i],
                y[i],
                z[i],
                (self.world[0][i] + self.world[2][i]) * 0.5,
            ]
        });
        super::ocr_plane::PlaneOverlay {
            pose,
            width_m,
            texel_aspect: width_m / height_m,
        }
    }

    pub fn crop(&self, eye: &EyeCapture) -> Result<CaptureCrop, String> {
        let bounds = self
            .crop_bounds(eye)
            .ok_or("OCR frame left the view before capture")?;
        let quad = self.project(eye).ok_or("Invalid OCR frame position")?;
        let inverse = super::ocr_geometry::Homography::from_quad(quad)
            .and_then(super::ocr_geometry::Homography::inverse)
            .ok_or("Invalid OCR frame position")?;
        let mut crop = region_crop(&eye.image, bounds)?;
        let (cw, ch) = (crop.image.width as f32, crop.image.height as f32);
        let corners_inside = [
            (0.5, 0.5),
            (cw - 0.5, 0.5),
            (cw - 0.5, ch - 0.5),
            (0.5, ch - 0.5),
        ]
        .into_iter()
        .all(|(px, py)| {
            let point = [
                crop.offset[0] + px * crop.scale[0],
                crop.offset[1] + py * crop.scale[1],
            ];
            inverse
                .map(point)
                .is_some_and(|[u, v]| (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v))
        });
        if corners_inside {
            return Ok(crop);
        }
        // Head rotation turns the frozen rectangle into a quadrilateral. Hide the surrounding
        // bounding-box pixels before recognition or upload, while retaining the crop transform.
        let mut q = quad.map(|[px, py]| {
            [
                (px - crop.offset[0]) / crop.scale[0],
                (py - crop.offset[1]) / crop.scale[1],
            ]
        });
        let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| {
            (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
        };
        if cross(q[0], q[1], q[2]) + cross(q[0], q[2], q[3]) < 0.0 {
            q.reverse();
        }
        let row_bytes = crop.image.width as usize * 4;
        for y in 0..crop.image.height {
            let py = y as f32 + 0.5;
            let mut x_min = 0.0_f32;
            let mut x_max = cw;
            let mut empty = false;
            for i in 0..4 {
                let a = q[i];
                let b = q[(i + 1) % 4];
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                if dy.abs() < 1e-6 {
                    if dx * (py - a[1]) < -1e-5 {
                        empty = true;
                        break;
                    }
                } else {
                    let ix = a[0] + dx * (py - a[1]) / dy;
                    if dy > 0.0 {
                        x_max = x_max.min(ix);
                    } else {
                        x_min = x_min.max(ix);
                    }
                }
            }
            let (start, end) = if empty || x_min > x_max {
                (0, 0)
            } else {
                let start = (x_min - 0.5).ceil().clamp(0.0, cw) as u32;
                let end = ((x_max - 0.5).floor() + 1.0).clamp(start as f32, cw) as u32;
                (start, end)
            };
            let row_offset = y as usize * row_bytes;
            let row = &mut crop.image.pixels[row_offset..row_offset + row_bytes];
            for pixel in row[..start as usize * 4].as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&[0, 0, 0, 255]);
            }
            for pixel in row[end as usize * 4..].as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        Ok(crop)
    }

    pub fn crop_for_vision(
        &self,
        eye: &EyeCapture,
        max_edge: u32,
    ) -> Result<crate::desktop_capture::image::Image, String> {
        let bounds = self
            .crop_bounds(eye)
            .ok_or("OCR frame left the view before capture")?;
        let quad = self.project(eye).ok_or("Invalid OCR frame position")?;
        let homography =
            super::ocr_geometry::Homography::from_quad(quad).ok_or("Invalid OCR frame position")?;
        let inverse = homography.inverse().ok_or("Invalid OCR frame position")?;
        let bw = (bounds[2] - bounds[0]) as f32;
        let bh = (bounds[3] - bounds[1]) as f32;
        let corners_inside = [
            (0.5, 0.5),
            (bw - 0.5, 0.5),
            (bw - 0.5, bh - 0.5),
            (0.5, bh - 0.5),
        ]
        .into_iter()
        .all(|(px, py)| {
            inverse
                .map([bounds[0] as f32 + px, bounds[1] as f32 + py])
                .is_some_and(|[u, v]| (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v))
        });
        if corners_inside {
            return Ok(region_crop_max_edge(&eye.image, bounds, max_edge)?.image);
        }
        if eye.image.width == 0
            || eye.image.height == 0
            || eye.image.width > 16384
            || eye.image.height > 16384
            || eye.image.pixels.len() != eye.image.width as usize * eye.image.height as usize * 4
        {
            return Err("Invalid OCR crop".into());
        }
        let edge = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
        let qw = ((edge(quad[0], quad[1]) + edge(quad[3], quad[2])) * 0.5).max(1.0);
        let qh = ((edge(quad[0], quad[3]) + edge(quad[1], quad[2])) * 0.5).max(1.0);
        let scale = (max_edge.max(1) as f32 / qw.max(qh)).min(1.0);
        let out_w = ((qw * scale).round() as u32).max(1);
        let out_h = ((qh * scale).round() as u32).max(1);
        let sw = eye.image.width as usize;
        let sh = eye.image.height as usize;
        let src = &eye.image.pixels;
        let mut pixels = vec![0u8; out_w as usize * out_h as usize * 4];
        for y in 0..out_h {
            let v = (y as f32 + 0.5) / out_h as f32;
            for x in 0..out_w {
                let u = (x as f32 + 0.5) / out_w as f32;
                let dst = (y as usize * out_w as usize + x as usize) * 4;
                let Some([sx, sy]) = homography.map([u, v]) else {
                    pixels[dst..dst + 4].copy_from_slice(&[0, 0, 0, 255]);
                    continue;
                };
                let fx = sx - 0.5;
                let fy = sy - 0.5;
                if fx < -0.5 || fy < -0.5 || fx > sw as f32 - 0.5 || fy > sh as f32 - 0.5 {
                    pixels[dst..dst + 4].copy_from_slice(&[0, 0, 0, 255]);
                    continue;
                }
                let x0 = (fx.floor() as isize).clamp(0, sw as isize - 1) as usize;
                let y0 = (fy.floor() as isize).clamp(0, sh as isize - 1) as usize;
                let x1 = (x0 + 1).min(sw - 1);
                let y1 = (y0 + 1).min(sh - 1);
                let tx = (fx - x0 as f32).clamp(0.0, 1.0);
                let ty = (fy - y0 as f32).clamp(0.0, 1.0);
                let o00 = (y0 * sw + x0) * 4;
                let o01 = (y0 * sw + x1) * 4;
                let o10 = (y1 * sw + x0) * 4;
                let o11 = (y1 * sw + x1) * 4;
                for c in 0..3 {
                    let top = src[o00 + c] as f32 * (1.0 - tx) + src[o01 + c] as f32 * tx;
                    let bot = src[o10 + c] as f32 * (1.0 - tx) + src[o11 + c] as f32 * tx;
                    pixels[dst + c] = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
                }
                pixels[dst + 3] = 255;
            }
        }
        Ok(crate::desktop_capture::image::Image {
            width: out_w,
            height: out_h,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::transform;
    use super::*;
    use crate::desktop_capture::image::Image;

    fn eye(x: f32, head: [[f32; 4]; 3]) -> EyeCapture {
        EyeCapture {
            image: Image {
                width: 200,
                height: 100,
                pixels: vec![],
            },
            projection: [-1., 1., -0.5, 0.5],
            eye_to_head: transform::matrix(0., 0., 0., [x, 0., 0.]),
            head_pose: head,
        }
    }

    fn assert_quad(actual: [[f32; 2]; 4], expected: [[f32; 2]; 4]) {
        for (a, b) in actual
            .into_iter()
            .flatten()
            .zip(expected.into_iter().flatten())
        {
            assert!((a - b).abs() < 0.0001, "{a} != {b}");
        }
    }

    fn world_corners(corners: [[f32; 3]; 2], head: [[f32; 4]; 3]) -> [[f32; 3]; 2] {
        corners.map(|point| {
            std::array::from_fn(|r| head[r][3] + (0..3).map(|c| head[r][c] * point[c]).sum::<f32>())
        })
    }

    #[test]
    fn world_anchors_are_not_transformed_twice_when_the_head_is_rotated_and_translated() {
        let head = transform::matrix(15., -25., 0., [1., 1.6, 0.]);
        let anchors = world_corners([[-0.2, 0.1, -0.5], [0.2, -0.1, -0.5]], head);
        let selection = Selection::from_corners(anchors, head, 7, SpaceId(1)).unwrap();
        for (actual, expected) in [selection.world[0], selection.world[2]]
            .into_iter()
            .zip(anchors)
        {
            for (a, b) in actual.into_iter().zip(expected) {
                assert!((a - b).abs() < 0.0001, "{a} != {b}");
            }
        }
    }

    #[test]
    fn dragging_world_anchors_resizes_the_frame_on_a_flat_leveled_plane() {
        let basis = transform::matrix(15., -25., 30., [1., 1.6, -2.]);
        let leveled = super::super::transform::level_roll(basis);
        let initial = world_corners([[-0.2, 0.1, -0.4], [0.2, -0.1, -0.7]], leveled);
        let selection = Selection::from_corners(initial, basis, 7, SpaceId(1)).unwrap();
        assert!(selection.with_corners([initial[0]; 2]).is_none());
        let anchors = world_corners([[-0.3, 0.2, -0.4], [0.4, -0.2, -0.6]], leveled);
        let resized = selection.with_corners([anchors[1], anchors[0]]).unwrap();
        let plane = resized.preview();
        // Both corners are ray-projected onto the flat average depth (-0.5 m) and remain coplanar.
        let expected_w = 0.4 * (0.5 / 0.6) - (-0.3) * (0.5 / 0.4);
        let expected_h = 0.2 * (0.5 / 0.4) - (-0.2) * (0.5 / 0.6);
        assert!((plane.width_m - expected_w).abs() < 0.0001);
        assert!((plane.width_m / plane.texel_aspect - expected_h).abs() < 0.0001);
        assert_eq!((resized.scene_pid, resized.origin), (7, SpaceId(1)));
    }

    #[test]
    fn head_rotation_keeps_pixels_outside_the_confirmed_frame_out_of_ocr() {
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let selection =
            Selection::from_corners([[-0.2, 0.1, -0.5], [0.2, -0.1, -0.5]], head, 7, SpaceId(1))
                .unwrap();
        let mut view = eye(0., transform::matrix(0., 0., 30., [0.; 3]));
        view.image.pixels = [200, 200, 200, 255].repeat(200 * 100);
        let crop = selection.crop(&view).unwrap();
        assert_eq!(&crop.image.pixels[..4], &[0, 0, 0, 255]);
        let center =
            ((crop.image.height / 2 * crop.image.width + crop.image.width / 2) * 4) as usize;
        assert_eq!(
            &crop.image.pixels[center..center + 4],
            &[200, 200, 200, 255]
        );
        let bounds = selection.crop_bounds(&view).unwrap();
        let readback = region_crop(&view.image, bounds).unwrap().image;
        view.projection = super::super::ocr_capture::crop_projection(
            view.projection,
            [view.image.width, view.image.height],
            bounds,
        );
        view.image = readback;
        let selected = selection.crop(&view).unwrap();
        assert_eq!(selected.image.width, crop.image.width);
        assert_eq!(selected.image.height, crop.image.height);
        assert_eq!(selected.image.pixels, crop.image.pixels);
    }

    #[test]
    fn dragged_frame_projects_to_each_eye_and_stays_fixed_after_head_motion() {
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let selection =
            Selection::from_corners([[-0.2, 0.1, -0.5], [0.4, -0.2, -0.5]], head, 7, SpaceId(1))
                .unwrap();
        // Near-field corners at z = -0.5 are cyclopean-projected to ref_depth = 2.0 (4x scale),
        // so eye offset +-0.03 shifts horizontally by -+1.5 px instead of -+6 px.
        assert_quad(
            selection.project(&eye(-0.03, head)).unwrap(),
            [[61.5, 30.], [181.5, 30.], [181.5, 90.], [61.5, 90.]],
        );
        assert_quad(
            selection.project(&eye(0.03, head)).unwrap(),
            [[58.5, 30.], [178.5, 30.], [178.5, 90.], [58.5, 90.]],
        );
        let moved = transform::matrix(0., 0., 0., [0.1, 0., 0.]);
        assert_quad(
            selection.project(&eye(0.03, moved)).unwrap(),
            [[38.5, 30.], [158.5, 30.], [158.5, 90.], [38.5, 90.]],
        );
    }

    #[test]
    fn asymmetric_openvr_projection_keeps_the_crop_on_the_hand_frame() {
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let selection =
            Selection::from_corners([[-0.2, 0.1, -0.5], [0.4, -0.2, -0.5]], head, 7, SpaceId(1))
                .unwrap();
        for (x, left, right) in [(-0.03, 61.5, 181.5), (0.03, 58.5, 178.5)] {
            let mut view = eye(x, head);
            view.projection =
                super::super::ocr_capture::projection_from_openvr([-1., 1., -0.7, 0.3]);
            assert_quad(
                selection.project(&view).unwrap(),
                [[left, 10.], [right, 10.], [right, 70.], [left, 70.]],
            );
        }
    }

    #[test]
    fn frame_corners_level_unequal_depths_and_project_along_cyclopean_rays() {
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let selection = Selection::from_corners(
            [[-0.2, 0.1, -0.25], [0.2, -0.1, -0.75]],
            head,
            7,
            SpaceId(1),
        )
        .unwrap();
        // Flat depth is -0.5: [-0.2, 0.1, -0.25] -> [-0.4, 0.2, -0.5]; [0.2, -0.1, -0.75] -> [0.4/3, -0.2/3, -0.5].
        for x in [-0.03, 0.03] {
            let quad = selection.project(&eye(x, head)).unwrap();
            let dx = -x / 2.0 * 100.0;
            let expected = [
                [20. + dx, 10.],
                [
                    100. + (0.4 / 3.0 / 0.5) * 100. + dx,
                    50. + (0.2 / 3.0 / 0.5) * 100.,
                ],
            ];
            for (actual, expected) in [quad[0], quad[2]].into_iter().zip(expected) {
                for (a, b) in actual.into_iter().zip(expected) {
                    assert!((a - b).abs() < 0.0001, "{a} != {b}");
                }
            }
        }
    }

    #[test]
    fn crop_for_vision_rectifies_rotated_frame_without_black_corners() {
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let selection =
            Selection::from_corners([[-0.2, 0.1, -0.5], [0.2, -0.1, -0.5]], head, 7, SpaceId(1))
                .unwrap();
        let mut view = eye(0., transform::matrix(0., 0., 30., [0.; 3]));
        view.image.pixels = [180, 120, 60, 255].repeat(200 * 100);
        let rectified = selection.crop_for_vision(&view, 64).unwrap();
        assert!(rectified.width <= 64 && rectified.height <= 64);
        assert!(rectified.width > rectified.height);
        assert_eq!(&rectified.pixels[..4], &[180, 120, 60, 255]);
    }

    #[test]
    fn preview_plane_retains_both_hand_anchors() {
        for head in [
            transform::matrix(0., 0., 0., [0.; 3]),
            transform::matrix(25., -30., 15., [1., 1.6, -2.]),
        ] {
            for corners in [
                [[-0.2, 0.1, -0.25], [0.2, -0.1, -0.75]],
                [[0.2, 0.1, -0.75], [-0.2, -0.1, -0.25]],
            ] {
                let selection =
                    Selection::from_corners(world_corners(corners, head), head, 7, SpaceId(1))
                        .unwrap();
                let plane = selection.preview();
                let height_m = plane.width_m / plane.texel_aspect;
                for ([u, v], expected) in [[-0.5, 0.5], [0.5, 0.5], [0.5, -0.5], [-0.5, -0.5]]
                    .into_iter()
                    .zip(selection.world)
                {
                    for (row, expected) in plane.pose.iter().zip(expected) {
                        let actual = row[3] + row[0] * u * plane.width_m + row[1] * v * height_m;
                        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
                    }
                }
            }
        }
    }

    #[test]
    fn reversed_corners_work_and_invalid_frames_are_rejected() {
        let head = transform::matrix(0., 0., 0., [0.; 3]);
        let selection =
            Selection::from_corners([[0.4, -0.2, -0.5], [-0.2, 0.1, -0.5]], head, 7, SpaceId(1))
                .unwrap();
        assert_quad(
            selection.project(&eye(0., head)).unwrap(),
            [[60., 30.], [180., 30.], [180., 90.], [60., 90.]],
        );
        for corners in [
            [[0., 0., -0.5]; 2],
            [[f32::NAN, 0., -0.5], [0.4, 0.2, -0.5]],
            [[0., 0., 0.5], [0.4, 0.2, -0.5]],
        ] {
            assert!(Selection::from_corners(corners, head, 7, SpaceId(1)).is_none());
        }
    }
}
