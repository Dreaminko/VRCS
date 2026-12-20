use openvr::tracked_device_index;

use super::overlays::create_texture_device;
use super::{VrBackend, tracking_space_i32};
use crate::vr_overlay::d3d11_texture::{Device, Readback};
use crate::vr_overlay::ocr_capture::{
    CaptureMotion, EyeCapture, OCR_MOVEMENT_LIMIT_M, OCR_ROTATION_LIMIT_DEG, StereoCapture,
    center_bounds, crop_projection, epipolar_crop_bounds, pose_within_capture_limit,
    projection_from_openvr,
};
use crate::vr_overlay::pose::SpaceId;
use crate::vr_overlay::renderer::Texture;

pub(super) struct PendingCapture {
    pub(super) capture: StereoCapture,
    pub(super) readbacks: Vec<Readback>,
    pub(super) head: [[f32; 4]; 3],
}

#[derive(Default)]
pub(super) struct CaptureResources {
    pub(super) pending: Option<PendingCapture>,
    pub(super) mirrors: [Option<Mirror>; 2],
    pub(super) device: Option<Device>,
}

impl CaptureResources {
    pub(super) fn reset(&mut self) {
        self.pending = None;
        self.mirrors = [None, None];
        self.device = None;
    }

    pub(super) fn checked<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        if result.is_err() {
            self.reset();
        }
        result
    }
}

pub(super) struct Mirror {
    pub(super) view: *mut std::ffi::c_void,
    pub(super) release: unsafe extern "C" fn(*mut std::ffi::c_void),
}

impl Mirror {
    pub(super) fn get_or_create(
        slot: &mut Option<Self>,
        acquire: impl FnOnce() -> Result<Self, String>,
    ) -> Result<*mut std::ffi::c_void, String> {
        if slot.is_none() {
            *slot = Some(acquire()?);
        }
        Ok(slot.as_ref().unwrap().view)
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        if !self.view.is_null() {
            unsafe {
                (self.release)(self.view);
            }
        }
    }
}

struct CaptureContext {
    scene_pid: u32,
    pose: openvr_sys::TrackedDevicePose_t,
    captured_at: std::time::Instant,
    origin: i32,
    motion: CaptureMotion,
}

unsafe fn validate_capture_scene_and_pose(
    compositor: &openvr_sys::VR_IVRCompositor_FnTable,
) -> Result<CaptureContext, String> {
    let scene_pid = unsafe {
        compositor
            .GetLastFrameRenderer
            .ok_or("Scene renderer query unavailable")?()
    };
    if scene_pid == 0 || !crate::vr_overlay::process::vrchat_process(scene_pid) {
        return Err("OCR requires an active VRChat VR scene".into());
    }
    let pose_fn = compositor
        .GetLastPoseForTrackedDeviceIndex
        .ok_or("Scene pose query unavailable")?;
    let mut pose: openvr_sys::TrackedDevicePose_t = unsafe { std::mem::zeroed() };
    if unsafe { pose_fn(tracked_device_index::HMD.0, &mut pose, std::ptr::null_mut()) } != 0
        || !pose.bPoseIsValid
        || !pose.bDeviceIsConnected
    {
        return Err("Headset pose is unavailable".into());
    }
    let captured_at = std::time::Instant::now();
    let origin = tracking_space_i32(unsafe {
        compositor
            .GetTrackingSpace
            .ok_or("Tracking space query unavailable")?()
    });
    let motion = CaptureMotion {
        velocity_m_s: pose.vVelocity.v,
        angular_vel_rad_s: pose.vAngularVelocity.v,
    };
    let angular_speed = motion
        .angular_vel_rad_s
        .iter()
        .map(|v| v * v)
        .sum::<f32>()
        .sqrt();
    if angular_speed > 0.35 {
        tracing::warn!(
            angular_speed_rad_s = angular_speed,
            "High head angular velocity during OCR capture"
        );
    } else {
        tracing::debug!(angular_speed_rad_s = angular_speed, "OCR capture motion");
    }
    Ok(CaptureContext {
        scene_pid,
        pose,
        captured_at,
        origin,
        motion,
    })
}

type PrimaryEyeCalibration = (EyeCapture, [u32; 4]);

struct EyeReadbackOutput {
    capture: EyeCapture,
    readback: Readback,
    next_primary: Option<PrimaryEyeCalibration>,
}

#[allow(clippy::too_many_arguments)]
unsafe fn capture_eye_readback(
    index: usize,
    eye: openvr_sys::EVREye,
    compositor: &openvr_sys::VR_IVRCompositor_FnTable,
    system: &openvr_sys::VR_IVRSystem_FnTable,
    device: &mut Device,
    mirror_slot: &mut Option<Mirror>,
    head_pose: [[f32; 4]; 3],
    config: &vrcs_core::VrOcrConfig,
    selection: Option<&crate::vr_overlay::ocr_selection::Selection>,
    primary_full: Option<&PrimaryEyeCalibration>,
) -> Result<EyeReadbackOutput, String> {
    let get_mirror = compositor
        .GetMirrorTextureD3D11
        .ok_or("D3D11 mirror capture unavailable")?;
    let release = compositor
        .ReleaseMirrorTextureD3D11
        .ok_or("D3D11 mirror release unavailable")?;
    // OpenVR #1888: acquire once per eye and reuse until this backend ends.
    let view = Mirror::get_or_create(mirror_slot, || {
        let mut mirror = Mirror {
            view: std::ptr::null_mut(),
            release,
        };
        if unsafe { get_mirror(eye, device.raw_device(), &mut mirror.view) } != 0
            || mirror.view.is_null()
        {
            return Err("Could not acquire SteamVR eye mirror".into());
        }
        Ok(mirror)
    })?;
    let mut projection = [0.; 4];
    unsafe {
        system
            .GetProjectionRaw
            .ok_or("Eye projection query unavailable")?(
            eye,
            &mut projection[0],
            &mut projection[1],
            &mut projection[2],
            &mut projection[3],
        );
    }
    let eye_to_head = unsafe {
        system
            .GetEyeToHeadTransform
            .ok_or("Eye transform query unavailable")?(eye)
    }
    .m;
    let mut eye_capture = EyeCapture {
        image: Texture {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        },
        projection: projection_from_openvr(projection),
        eye_to_head,
        head_pose,
    };
    if eye_capture
        .projection
        .iter()
        .any(|value| !value.is_finite())
        || eye_capture.projection[0] >= eye_capture.projection[1]
        || eye_capture.projection[2] >= eye_capture.projection[3]
        || eye_capture
            .eye_to_head
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
    {
        return Err("Invalid eye projection".into());
    }
    let readback = unsafe {
        device.begin_readback(index, view, |width, height| {
            eye_capture.image.width = width;
            eye_capture.image.height = height;
            if index == 1
                && let Some((primary, p_bounds)) = primary_full
                && let Some(bounds) =
                    epipolar_crop_bounds(primary, *p_bounds, &eye_capture, [width, height])
            {
                return Ok(bounds);
            }
            if let Some(selection) = selection {
                selection
                    .crop_bounds(&eye_capture)
                    .ok_or_else(|| "OCR frame left the view before capture".into())
            } else {
                center_bounds(width, height, config.region_fraction)
            }
        })
    }?;
    let [left, top, right, bottom] = readback.bounds;
    let next_primary = if index == 0 {
        let mut full_cal = eye_capture.calibration();
        full_cal.image.width = readback.size[0];
        full_cal.image.height = readback.size[1];
        Some((full_cal, readback.bounds))
    } else {
        None
    };
    eye_capture.projection =
        crop_projection(eye_capture.projection, readback.size, readback.bounds);
    eye_capture.image.width = right - left;
    eye_capture.image.height = bottom - top;
    Ok(EyeReadbackOutput {
        capture: eye_capture,
        readback,
        next_primary,
    })
}

unsafe fn verify_capture_stability(
    compositor: &openvr_sys::VR_IVRCompositor_FnTable,
    ctx: &CaptureContext,
) -> Result<[[f32; 4]; 3], String> {
    let pose_fn = compositor
        .GetLastPoseForTrackedDeviceIndex
        .ok_or("Scene pose query unavailable")?;
    let mut after: openvr_sys::TrackedDevicePose_t = unsafe { std::mem::zeroed() };
    if unsafe {
        pose_fn(
            tracked_device_index::HMD.0,
            &mut after,
            std::ptr::null_mut(),
        )
    } != 0
        || !after.bPoseIsValid
        || !after.bDeviceIsConnected
        || !pose_within_capture_limit(
            ctx.pose.mDeviceToAbsoluteTracking.m,
            after.mDeviceToAbsoluteTracking.m,
            OCR_MOVEMENT_LIMIT_M,
            OCR_ROTATION_LIMIT_DEG,
        )
        || unsafe {
            compositor
                .GetLastFrameRenderer
                .ok_or("Scene renderer query unavailable")?()
        } != ctx.scene_pid
        || tracking_space_i32(unsafe {
            compositor
                .GetTrackingSpace
                .ok_or("Tracking space query unavailable")?()
        }) != ctx.origin
    {
        return Err("Headset position or scene changed during capture; scan again".into());
    }
    Ok(after.mDeviceToAbsoluteTracking.m)
}

impl VrBackend {
    /// Projection metadata for crop validation; no mirror readback needed.
    pub fn ocr_view(&self) -> Result<([EyeCapture; 2], u32, i32), String> {
        let (head, pid, origin) = self.ocr_tracking()?;
        let system = self.raw_system;
        let mut eyes = Vec::with_capacity(2);
        for eye in [openvr_sys::EVREye_Eye_Left, openvr_sys::EVREye_Eye_Right] {
            let mut projection = [0.; 4];
            unsafe {
                let system = &*system;
                system
                    .GetProjectionRaw
                    .ok_or("Eye projection query unavailable")?(
                    eye,
                    &mut projection[0],
                    &mut projection[1],
                    &mut projection[2],
                    &mut projection[3],
                );
                let eye_to_head =
                    system
                        .GetEyeToHeadTransform
                        .ok_or("Eye transform query unavailable")?(eye)
                    .m;
                eyes.push(EyeCapture {
                    image: Texture {
                        width: 1024,
                        height: 1024,
                        pixels: vec![],
                    },
                    projection: projection_from_openvr(projection),
                    eye_to_head,
                    head_pose: head,
                });
            }
        }
        Ok((
            eyes.try_into().map_err(|_| "Missing OCR eye projection")?,
            pid,
            origin,
        ))
    }

    pub fn cancel_ocr_capture(&mut self) {
        self.capture_resources.pending = None;
    }

    pub fn poll_ocr_capture(&mut self) -> Result<Option<StereoCapture>, String> {
        let result = self.poll_ocr_capture_inner();
        self.capture_resources.checked(result)
    }

    fn poll_ocr_capture_inner(&mut self) -> Result<Option<StereoCapture>, String> {
        let Some(pending) = &mut self.capture_resources.pending else {
            return Ok(None);
        };
        if pending.capture.captured_at.elapsed() >= std::time::Duration::from_secs(2) {
            return Err("OCR capture timed out".into());
        }
        let device = self
            .capture_resources
            .device
            .as_ref()
            .ok_or("OCR texture device unavailable")?;
        for (eye, readback) in pending.capture.eyes.iter_mut().zip(&pending.readbacks) {
            if eye.image.pixels.is_empty() {
                let Some(image) = device.poll_readback(readback)? else {
                    return Ok(None);
                };
                eye.image = image;
            }
        }
        let pending = self.capture_resources.pending.take().unwrap();
        let (head, pid, origin) = self.ocr_tracking()?;
        if pid != pending.capture.scene_pid
            || SpaceId(origin as u32) != pending.capture.origin
            || !pose_within_capture_limit(
                pending.head,
                head,
                OCR_MOVEMENT_LIMIT_M,
                OCR_ROTATION_LIMIT_DEG,
            )
        {
            return Err("Headset position or scene changed during capture; scan again".into());
        }
        Ok(Some(pending.capture))
    }

    pub fn begin_ocr_capture(
        &mut self,
        config: &vrcs_core::VrOcrConfig,
        selection: Option<&crate::vr_overlay::ocr_selection::Selection>,
    ) -> Result<(), String> {
        let result = self.begin_ocr_capture_inner(config, selection);
        self.capture_resources.checked(result)
    }

    fn begin_ocr_capture_inner(
        &mut self,
        config: &vrcs_core::VrOcrConfig,
        selection: Option<&crate::vr_overlay::ocr_selection::Selection>,
    ) -> Result<(), String> {
        self.cancel_ocr_capture();
        if self.capture_resources.device.is_none() {
            let adapter_index = self.surface_adapter_index();
            self.capture_resources.device = create_texture_device(adapter_index);
        }
        let system = self.raw_system;
        let compositor = self
            .raw_compositor
            .ok_or_else(|| "OpenVR raw compositor interface is unavailable".to_string())?;
        let device = self
            .capture_resources
            .device
            .as_mut()
            .ok_or("OCR requires a D3D11 texture device")?;
        unsafe {
            let compositor = &*compositor;
            let system = &*system;
            let ctx = validate_capture_scene_and_pose(compositor)?;
            let mut eyes = Vec::new();
            let mut readbacks = Vec::new();
            let mut primary_full: Option<PrimaryEyeCalibration> = None;
            let eye_count = if config.display_mode == vrcs_core::VrOcrDisplayMode::Stereo {
                2
            } else {
                1
            };
            for (index, eye) in [openvr_sys::EVREye_Eye_Left, openvr_sys::EVREye_Eye_Right]
                .into_iter()
                .take(eye_count)
                .enumerate()
            {
                let EyeReadbackOutput {
                    capture: eye_capture,
                    readback,
                    next_primary,
                } = capture_eye_readback(
                    index,
                    eye,
                    compositor,
                    system,
                    device,
                    &mut self.capture_resources.mirrors[index],
                    ctx.pose.mDeviceToAbsoluteTracking.m,
                    config,
                    selection,
                    primary_full.as_ref(),
                )?;
                if let Some(primary) = next_primary {
                    primary_full = Some(primary);
                }
                eyes.push(eye_capture);
                readbacks.push(readback);
            }
            device.flush();
            let after_pose = verify_capture_stability(compositor, &ctx)?;
            #[cfg(not(test))]
            let _ = after_pose;
            self.capture_resources.pending = Some(PendingCapture {
                readbacks,
                head: ctx.pose.mDeviceToAbsoluteTracking.m,
                capture: StereoCapture {
                    eyes,
                    #[cfg(test)]
                    pose: after_pose,
                    scene_pid: ctx.scene_pid,
                    captured_at: ctx.captured_at,
                    origin: SpaceId(ctx.origin as u32),
                    motion: ctx.motion,
                },
            });
            Ok(())
        }
    }
}
