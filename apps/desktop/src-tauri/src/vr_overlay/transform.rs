use vrcs_core::VrOverlayHeadsetConfig;
#[cfg(any(windows, linux_vr, test))]
use vrcs_core::{VrOverlayWristConfig, VrOverlayWristMenuConfig};

pub fn headset(config: &VrOverlayHeadsetConfig) -> [[f32; 4]; 3] {
    matrix(
        config.pitch_deg,
        config.yaw_deg,
        config.roll_deg,
        [config.offset_x_m, config.offset_y_m, -config.distance_m],
    )
}

#[cfg(any(windows, linux_vr, test))]
pub fn wrist(config: &VrOverlayWristConfig) -> [[f32; 4]; 3] {
    matrix(
        config.pitch_deg,
        config.yaw_deg,
        config.roll_deg,
        [config.offset_x_m, config.offset_y_m, config.offset_z_m],
    )
}

#[cfg(any(windows, linux_vr, test))]
pub const WRIST_MENU_CAPSULE_OFFSET: f32 = 64.0 / 1280.0;
#[cfg(any(windows, linux_vr, test))]
pub const WRIST_MENU_PANEL_OFFSET: f32 = 640.0 / 1280.0;

#[cfg(any(windows, linux_vr, test))]
pub fn wrist_menu(config: &VrOverlayWristMenuConfig) -> [[f32; 4]; 3] {
    compose(
        matrix(
            config.pitch_deg,
            config.yaw_deg,
            config.roll_deg,
            [config.offset_x_m, config.offset_y_m, config.offset_z_m],
        ),
        matrix(
            0.0,
            0.0,
            0.0,
            [0.0, WRIST_MENU_CAPSULE_OFFSET * config.width_m, 0.0],
        ),
    )
}

#[cfg(any(windows, linux_vr, test))]
pub fn wrist_menu_panel(config: &VrOverlayWristMenuConfig) -> [[f32; 4]; 3] {
    compose(
        matrix(
            config.pitch_deg,
            config.yaw_deg,
            config.roll_deg,
            [config.offset_x_m, config.offset_y_m, config.offset_z_m],
        ),
        matrix(
            0.0,
            0.0,
            0.0,
            [0.0, WRIST_MENU_PANEL_OFFSET * config.width_m, 0.0],
        ),
    )
}

pub fn compose(parent: [[f32; 4]; 3], child: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let product: f32 = (0..3).map(|k| parent[row][k] * child[k][column]).sum();
            product + if column == 3 { parent[row][3] } else { 0. }
        })
    })
}

/// Inverts a rigid OpenVR pose: transpose the rotation, then transform its translation.
pub fn inverse(pose: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            if column < 3 {
                pose[column][row]
            } else {
                -(0..3).map(|k| pose[k][row] * pose[k][3]).sum::<f32>()
            }
        })
    })
}

/// Builds a row-major OpenVR transform using intrinsic X (pitch), Y (yaw),
/// then Z (roll) rotations. The composed matrix is Rz * Ry * Rx.
pub fn matrix(pitch_deg: f32, yaw_deg: f32, roll_deg: f32, translation: [f32; 3]) -> [[f32; 4]; 3] {
    let (sx, cx) = pitch_deg.to_radians().sin_cos();
    let (sy, cy) = yaw_deg.to_radians().sin_cos();
    let (sz, cz) = roll_deg.to_radians().sin_cos();

    [
        [
            cz * cy,
            cz * sy * sx - sz * cx,
            cz * sy * cx + sz * sx,
            translation[0],
        ],
        [
            sz * cy,
            sz * sy * sx + cz * cx,
            sz * sy * cx - cz * sx,
            translation[1],
        ],
        [-sy, cy * sx, cy * cx, translation[2]],
    ]
}

/// Decomposes a rigid row-major 3x4 pose back into `(pitch_deg, yaw_deg, roll_deg, translation)`.
#[cfg(any(windows, linux_vr, test))]
pub fn decompose(pose: [[f32; 4]; 3]) -> (f32, f32, f32, [f32; 3]) {
    let translation = [pose[0][3], pose[1][3], pose[2][3]];
    let yaw = (-pose[2][0]).clamp(-1.0, 1.0).asin();
    let (pitch, roll) = if yaw.cos().abs() > 1e-5 {
        (pose[2][1].atan2(pose[2][2]), pose[1][0].atan2(pose[0][0]))
    } else {
        ((-pose[1][2]).atan2(pose[1][1]), 0.0)
    };
    (
        pitch.to_degrees(),
        yaw.to_degrees(),
        roll.to_degrees(),
        translation,
    )
}

#[cfg(any(windows, linux_vr, test))]
fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len.is_finite() && len > 1e-5).then(|| [v[0] / len, v[1] / len, v[2] / len])
}

#[cfg(any(windows, linux_vr, test))]
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(any(windows, linux_vr, test))]
fn basis_pose(right: [f32; 3], up: [f32; 3], forward: [f32; 3], t: [f32; 3]) -> [[f32; 4]; 3] {
    [
        [right[0], up[0], forward[0], t[0]],
        [right[1], up[1], forward[1], t[1]],
        [right[2], up[2], forward[2], t[2]],
    ]
}

/// Removes roll relative to world up while preserving the panel's +Z normal.
#[cfg(any(windows, linux_vr, test))]
pub fn level_roll(pose: [[f32; 4]; 3]) -> [[f32; 4]; 3] {
    let Some(z) = normalize([pose[0][2], pose[1][2], pose[2][2]]) else {
        return pose;
    };
    let Some(right) = normalize(cross([0.0, 1.0, 0.0], z)) else {
        return pose;
    };
    let up = cross(z, right);
    basis_pose(right, up, z, [pose[0][3], pose[1][3], pose[2][3]])
}

/// Builds a level pose at `position` whose +Z front normal faces `target`.
#[cfg(any(windows, linux_vr, test))]
pub fn face_point(position: [f32; 3], target: [f32; 3]) -> Option<[[f32; 4]; 3]> {
    let z = normalize([
        target[0] - position[0],
        target[1] - position[1],
        target[2] - position[2],
    ])?;
    let right = normalize(cross([0.0, 1.0, 0.0], z))?;
    let up = cross(z, right);
    Some(basis_pose(right, up, z, position))
}

#[cfg(any(windows, linux_vr, test))]
pub const DRAG_DEPTH_SPEED_MPS: f32 = 1.2;
#[cfg(any(windows, linux_vr, test))]
pub const MIN_DRAG_DISTANCE_M: f32 = 0.20;
#[cfg(any(windows, linux_vr, test))]
pub const MAX_DRAG_DISTANCE_M: f32 = 5.0;
#[cfg(any(windows, linux_vr, test))]
const DRAG_DEPTH_DEADZONE: f32 = 0.01;
#[cfg(any(windows, linux_vr, test))]
const MAX_DRAG_DT_SECS: f32 = 0.05;

#[cfg(any(windows, linux_vr, test))]
fn finite_pose(pose: [[f32; 4]; 3]) -> bool {
    pose.iter().flatten().all(|v| v.is_finite())
}

#[cfg(any(windows, linux_vr, test))]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Adjusts a controller-local drag offset along the pointing ray's `-Z` axis.
#[cfg(any(windows, linux_vr, test))]
pub fn adjust_drag_depth(
    relative: &mut [[f32; 4]; 3],
    controller: [[f32; 4]; 3],
    ray: Option<[[f32; 4]; 3]>,
    scroll_y: f32,
    dt_secs: f32,
) {
    if !scroll_y.is_finite() || scroll_y.abs() <= DRAG_DEPTH_DEADZONE || !dt_secs.is_finite() {
        return;
    }
    let dt = dt_secs.clamp(0.0, MAX_DRAG_DT_SECS);
    if dt <= 0.0 || !finite_pose(controller) || !finite_pose(*relative) {
        return;
    }
    let (origin_local, dir_local) = ray
        .filter(|r| finite_pose(*r))
        .and_then(|r| {
            let local = compose(inverse(controller), r);
            let dir = normalize([-local[0][2], -local[1][2], -local[2][2]])?;
            Some(([local[0][3], local[1][3], local[2][3]], dir))
        })
        .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]));
    let offset = [
        relative[0][3] - origin_local[0],
        relative[1][3] - origin_local[1],
        relative[2][3] - origin_local[2],
    ];
    let current_depth = dot3(offset, dir_local);
    if !current_depth.is_finite() {
        return;
    }
    let min_depth = MIN_DRAG_DISTANCE_M.min(current_depth);
    let max_depth = MAX_DRAG_DISTANCE_M.max(current_depth);
    let step = scroll_y.clamp(-1.0, 1.0) * dt * DRAG_DEPTH_SPEED_MPS;
    let next_depth = (current_depth + step).clamp(min_depth, max_depth);
    let applied = next_depth - current_depth;
    if applied != 0.0 {
        for (row, dir) in relative.iter_mut().zip(dir_local) {
            row[3] += dir * applied;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
    }

    #[test]
    fn identity_keeps_translation() {
        let value = matrix(0.0, 0.0, 0.0, [1.0, 2.0, 3.0]);
        assert_eq!(
            value,
            [
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 2.0],
                [0.0, 0.0, 1.0, 3.0],
            ]
        );
    }

    #[test]
    fn ninety_degree_yaw_rotates_forward_to_left() {
        let value = matrix(0.0, 90.0, 0.0, [0.0; 3]);
        assert_close(value[0][0], 0.0);
        assert_close(value[0][2], 1.0);
        assert_close(value[2][0], -1.0);
        assert_close(value[2][2], 0.0);
    }

    #[test]
    fn eye_offset_is_rotated_and_translated_into_tracking_space() {
        let headset = matrix(0., 90., 0., [1., 2., 3.]);
        let eye = matrix(0., 0., 0., [-0.032, 0., 0.]);
        let value = compose(headset, eye);
        assert_close(value[0][3], 1.);
        assert_close(value[1][3], 2.);
        assert_close(value[2][3], 3.032);
        assert_close(value[0][2], 1.);
        assert_close(value[2][0], -1.);
    }

    #[test]
    fn headset_uses_negative_forward_distance() {
        let config = VrOverlayHeadsetConfig {
            offset_x_m: 0.1,
            offset_y_m: -0.2,
            distance_m: 1.4,
            ..Default::default()
        };
        let value = headset(&config);
        assert_close(value[0][3], 0.1);
        assert_close(value[1][3], -0.2);
        assert_close(value[2][3], -1.4);
    }

    #[test]
    fn decompose_round_trips_normal_and_gimbal_lock_poses() {
        for (p, y, r, t) in [
            (-8.0, 0.0, 0.0, [0.1, -0.28, -1.2]),
            (-55.0, 35.0, -22.0, [0.03, 0.08, -0.06]),
            (25.0, -140.0, 170.0, [-0.4, 0.5, -2.1]),
            (32.0, 90.0, 0.0, [0.0, 0.2, -1.0]),
            (-18.0, -90.0, 0.0, [0.3, -0.1, -0.8]),
        ] {
            let m = matrix(p, y, r, t);
            let (dp, dy, dr, dt) = decompose(m);
            let rebuilt = matrix(dp, dy, dr, dt);
            for (a, b) in m.into_iter().flatten().zip(rebuilt.into_iter().flatten()) {
                assert_close(a, b);
            }
        }
    }

    #[test]
    fn wrist_menu_defaults_match_legacy_anchor_and_free_rotation() {
        let cfg = VrOverlayWristMenuConfig::default();
        let m = wrist_menu(&cfg);
        assert_close(m[0][3], 0.0);
        assert_close(m[1][3], 0.06);
        assert_close(
            m[2][3],
            cfg.offset_z_m - WRIST_MENU_CAPSULE_OFFSET * cfg.width_m,
        );
        assert_close(m[1][2], 1.0);

        let pm = wrist_menu_panel(&cfg);
        assert_close(pm[0][3], 0.0);
        assert_close(pm[1][3], 0.06);
        assert_close(
            pm[2][3],
            cfg.offset_z_m - WRIST_MENU_PANEL_OFFSET * cfg.width_m,
        );

        let rotated = VrOverlayWristMenuConfig {
            pitch_deg: -45.0,
            yaw_deg: 30.0,
            roll_deg: 90.0,
            ..cfg.clone()
        };
        let rm = wrist_menu(&rotated);
        // Capsule center stays at [offset_x_m, offset_y_m, offset_z_m].
        let center_x = rm[0][3] + rm[0][1] * (-WRIST_MENU_CAPSULE_OFFSET * rotated.width_m);
        let center_y = rm[1][3] + rm[1][1] * (-WRIST_MENU_CAPSULE_OFFSET * rotated.width_m);
        let center_z = rm[2][3] + rm[2][1] * (-WRIST_MENU_CAPSULE_OFFSET * rotated.width_m);
        assert_close(center_x, rotated.offset_x_m);
        assert_close(center_y, rotated.offset_y_m);
        assert_close(center_z, rotated.offset_z_m);
    }

    #[test]
    fn adjust_drag_depth_moves_along_ray_and_preserves_rotation() {
        let controller = matrix(10.0, 45.0, -5.0, [0.2, 1.1, -0.3]);
        let panel = matrix(-15.0, 30.0, 5.0, [0.0, 1.4, -1.5]);
        let mut relative = compose(inverse(controller), panel);
        let original_rot = [
            [relative[0][0], relative[0][1], relative[0][2]],
            [relative[1][0], relative[1][1], relative[1][2]],
            [relative[2][0], relative[2][1], relative[2][2]],
        ];

        // Fallback to controller -Z when ray is None.
        let before = relative;
        adjust_drag_depth(&mut relative, controller, None, 1.0, 0.05);
        assert_close(relative[0][3], before[0][3]);
        assert_close(relative[1][3], before[1][3]);
        assert_close(relative[2][3], before[2][3] - 0.05 * DRAG_DEPTH_SPEED_MPS);
        for row in 0..3 {
            for col in 0..3 {
                assert_close(relative[row][col], original_rot[row][col]);
            }
        }

        // Tilted ray relative to rotated controller moves along ray's -Z in controller space.
        let ray_local = matrix(-30.0, 0.0, 0.0, [0.0, 0.04, -0.05]);
        let ray_world = compose(controller, ray_local);
        let before_ray = relative;
        adjust_drag_depth(&mut relative, controller, Some(ray_world), -0.5, 0.04);
        let step = -0.5 * 0.04 * DRAG_DEPTH_SPEED_MPS;
        let expected_dir = [-ray_local[0][2], -ray_local[1][2], -ray_local[2][2]];
        for row in 0..3 {
            assert_close(
                relative[row][3],
                before_ray[row][3] + expected_dir[row] * step,
            );
            for col in 0..3 {
                assert_close(relative[row][col], original_rot[row][col]);
            }
        }
    }

    #[test]
    fn adjust_drag_depth_ignores_deadzone_invalid_inputs_and_caps_dt() {
        let controller = matrix(0.0, 0.0, 0.0, [0.0, 0.0, 0.0]);
        let initial = matrix(15.0, -20.0, 5.0, [0.1, -0.2, -1.2]);

        for (scroll, dt) in [
            (0.0, 0.02),
            (0.01, 0.02),
            (-0.01, 0.02),
            (f32::NAN, 0.02),
            (f32::INFINITY, 0.02),
            (1.0, 0.0),
            (1.0, -0.02),
            (1.0, f32::NAN),
        ] {
            let mut relative = initial;
            adjust_drag_depth(&mut relative, controller, None, scroll, dt);
            assert_eq!(relative, initial);
        }

        // dt > 0.05 is capped to 0.05, scroll > 1.0 is clamped to 1.0.
        let mut capped = initial;
        adjust_drag_depth(&mut capped, controller, None, 2.5, 0.5);
        assert_close(capped[2][3], initial[2][3] - 0.05 * DRAG_DEPTH_SPEED_MPS);
    }

    #[test]
    fn adjust_drag_depth_clamps_without_overshoot_or_boundary_jumps() {
        let controller = matrix(0.0, 0.0, 0.0, [0.0, 0.0, 0.0]);

        // Clamp at MIN_DRAG_DISTANCE_M and reverse immediately on opposite input.
        let mut near = matrix(0.0, 0.0, 0.0, [0.0, 0.0, -(MIN_DRAG_DISTANCE_M + 0.02)]);
        for _ in 0..5 {
            adjust_drag_depth(&mut near, controller, None, -1.0, 0.05);
        }
        assert_close(near[2][3], -MIN_DRAG_DISTANCE_M);
        adjust_drag_depth(&mut near, controller, None, 1.0, 0.05);
        assert_close(
            near[2][3],
            -(MIN_DRAG_DISTANCE_M + 0.05 * DRAG_DEPTH_SPEED_MPS),
        );

        // Clamp at MAX_DRAG_DISTANCE_M and reverse immediately on opposite input.
        let mut far = matrix(0.0, 0.0, 0.0, [0.0, 0.0, -(MAX_DRAG_DISTANCE_M - 0.02)]);
        for _ in 0..5 {
            adjust_drag_depth(&mut far, controller, None, 1.0, 0.05);
        }
        assert_close(far[2][3], -MAX_DRAG_DISTANCE_M);
        adjust_drag_depth(&mut far, controller, None, -1.0, 0.05);
        assert_close(
            far[2][3],
            -(MAX_DRAG_DISTANCE_M - 0.05 * DRAG_DEPTH_SPEED_MPS),
        );

        // Grab starting closer than MIN_DRAG_DISTANCE_M must not jump when pulling closer,
        // and must move smoothly when pushing away.
        let mut too_close = matrix(0.0, 0.0, 0.0, [0.0, 0.0, -0.05]);
        adjust_drag_depth(&mut too_close, controller, None, -1.0, 0.05);
        assert_close(too_close[2][3], -0.05);
        adjust_drag_depth(&mut too_close, controller, None, 1.0, 0.05);
        assert_close(too_close[2][3], -(0.05 + 0.05 * DRAG_DEPTH_SPEED_MPS));

        // Grab starting farther than MAX_DRAG_DISTANCE_M must not jump when pushing further,
        // and must move smoothly when pulling closer.
        let mut too_far = matrix(0.0, 0.0, 0.0, [0.0, 0.0, -6.5]);
        adjust_drag_depth(&mut too_far, controller, None, 1.0, 0.05);
        assert_close(too_far[2][3], -6.5);
        adjust_drag_depth(&mut too_far, controller, None, -1.0, 0.05);
        assert_close(too_far[2][3], -(6.5 - 0.05 * DRAG_DEPTH_SPEED_MPS));
    }
}
