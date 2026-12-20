#[cfg(any(windows, linux_vr))]
#[derive(Debug, Clone, Copy)]
pub struct CursorTarget {
    pub kind: OverlayKind,
    pub position: [f32; 3],
    pub origin: SpaceId,
    pub panel: Pose,
    pub panel_width: f32,
    pub texture_width: u32,
}

#[cfg(any(windows, linux_vr))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub point: [f32; 2],
    pub position: [f32; 3],
    pub distance: f32,
    pub panel: Pose,
    pub panel_width: f32,
}

#[cfg(any(windows, linux_vr))]
mod platform {
    use openvr::overlay::OverlayHandle;
    use openvr::pose::Matrix3x4;
    use openvr::tracked_device_index;
    use openvr::{ApplicationType, Context, Overlay, System, TrackedControllerRole};
    #[cfg(windows)]
    use vrcs_core::VrOcrWristConfig;
    use vrcs_core::{VrOverlayHeadsetConfig, VrOverlayWristConfig};

    use super::{ControllerBinding, CursorTarget, OverlayKind, RayHit};
    #[cfg(windows)]
    use crate::vr_overlay::d3d11_texture::{Device, Readback};
    use crate::vr_overlay::dashboard::{
        DASHBOARD_HEIGHT, DASHBOARD_WIDTH, DashboardPointerEvent, pointer_from_openvr,
    };
    #[cfg(windows)]
    use crate::vr_overlay::ocr_capture::{
        CaptureMotion, EyeCapture, OCR_MOVEMENT_LIMIT_M, OCR_ROTATION_LIMIT_DEG, StereoCapture,
        center_bounds, crop_projection, epipolar_crop_bounds, pose_within_capture_limit,
        projection_from_openvr,
    };
    #[cfg(windows)]
    use crate::vr_overlay::pose::SpaceId;
    #[cfg(windows)]
    use crate::vr_overlay::renderer::Texture;
    use crate::vr_overlay::renderer::dashboard_placeholder;
    use crate::vr_overlay::surface_protocol::SurfaceId;
    use crate::vr_overlay::{cursor, ocr_input, transform};
    use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

    #[cfg(any(windows, linux_vr))]
    type SurfaceCapture = crate::vr_overlay::surface::frame::Capture;

    type TipPoseMap = HashMap<(u32, u64), Option<[[f32; 4]; 3]>>;

    const HEADSET_KEY: &str = "org.vrcs.overlay.headset\0";
    const HEADSET_NAME: &str = "VRCS Headset Subtitles\0";
    const WRIST_KEY: &str = "org.vrcs.overlay.wrist\0";
    const WRIST_NAME: &str = "VRCS Wrist Subtitles\0";
    const DASHBOARD_KEY: &str = "org.vrcs.dashboard.settings\0";
    const DASHBOARD_NAME: &str = "VRCS\0";
    const DASHBOARD_THUMBNAIL: tauri::image::Image<'_> =
        tauri::include_image!("icons/128x128@2x.png");
    #[allow(clippy::unnecessary_cast)]
    const fn event_u32(value: openvr_sys::EVREventType) -> u32 {
        value as u32
    }

    #[allow(clippy::unnecessary_cast)]
    const fn tracking_space_i32(value: openvr_sys::ETrackingUniverseOrigin) -> i32 {
        value as i32
    }

    #[allow(clippy::unnecessary_cast)]
    const MOUSE_LEFT_BUTTON: u32 = openvr_sys::EVRMouseButton_VRMouseButton_Left as u32;

    const VREVENT_MOUSE_MOVE: u32 = event_u32(openvr_sys::EVREventType_VREvent_MouseMove);
    const VREVENT_MOUSE_DOWN: u32 = event_u32(openvr_sys::EVREventType_VREvent_MouseButtonDown);
    const VREVENT_MOUSE_UP: u32 = event_u32(openvr_sys::EVREventType_VREvent_MouseButtonUp);
    const VREVENT_SCROLL_SMOOTH: u32 = event_u32(openvr_sys::EVREventType_VREvent_ScrollSmooth);
    const VREVENT_SCROLL_DISCRETE: u32 = event_u32(openvr_sys::EVREventType_VREvent_ScrollDiscrete);
    const VREVENT_SHOWN: u32 = event_u32(openvr_sys::EVREventType_VREvent_OverlayShown);
    const VREVENT_HIDDEN: u32 = event_u32(openvr_sys::EVREventType_VREvent_OverlayHidden);

    fn clear_surface_reference<T>(
        table: &openvr_sys::VR_IVROverlay_FnTable,
        handle: Option<OverlayHandle>,
        owner: &mut Option<T>,
    ) -> Result<(), String> {
        if let Some(handle) = handle {
            let clear = table
                .ClearOverlayTexture
                .ok_or("ClearOverlayTexture is unavailable")?;
            let error = unsafe { clear(handle.0) };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Clear surface texture failed: {error}"));
            }
        }
        *owner = None;
        Ok(())
    }

    pub struct VrBackend {
        context: Context,
        system: System,
        raw_system: *const openvr_sys::VR_IVRSystem_FnTable,
        raw_compositor: Option<*const openvr_sys::VR_IVRCompositor_FnTable>,
        raw_render_models: Option<*const openvr_sys::VR_IVRRenderModels_FnTable>,
        #[cfg(windows)]
        adapter_index: Option<u32>,
        tip_cache: RefCell<TipPoseMap>,
        overlay: Overlay,
        raw_overlay: *const openvr_sys::VR_IVROverlay_FnTable,
        #[cfg(windows)]
        capture_resources: CaptureResources,
        headset: Option<OverlayHandle>,
        wrist: Option<OverlayHandle>,
        wrist_menu: Option<OverlayHandle>,
        wrist_menu_panel: Option<OverlayHandle>,
        edit_toolbar: Option<OverlayHandle>,
        tracking_reset: bool,
        ocr_wrist: Option<OverlayHandle>,
        #[cfg(windows)]
        ocr_progress: Option<OverlayHandle>,
        player_audio: Option<OverlayHandle>,
        ocr_wrist_device: Option<u32>,
        #[cfg(windows)]
        ocr_frame: Option<OverlayHandle>,
        #[cfg(windows)]
        ocr_results: [Option<OcrResultSlot>; crate::vr_overlay::ocr_plane::MAX_OCR_PLANES],
        dashboard: DashboardOverlay,
        states: [SubmittedState; 11],
        ocr_input: Option<ocr_input::OcrInput>,
        cursor: cursor::CursorOverlay,
        cursor_interval: Duration,
        // The backend also owns submitted textures, even if a caller resets its renderer.
        surface_captures: [Option<Rc<RefCell<SurfaceCapture>>>; 11],
    }

    #[cfg(windows)]
    struct PendingCapture {
        capture: StereoCapture,
        readbacks: Vec<Readback>,
        head: [[f32; 4]; 3],
    }

    #[cfg(windows)]
    #[derive(Default)]
    struct CaptureResources {
        pending: Option<PendingCapture>,
        mirrors: [Option<Mirror>; 2],
        device: Option<Device>,
    }

    #[cfg(windows)]
    impl CaptureResources {
        fn reset(&mut self) {
            self.pending = None;
            self.mirrors = [None, None];
            self.device = None;
        }

        fn checked<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
            if result.is_err() {
                self.reset();
            }
            result
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum OverlayTransform {
        DeviceRelative(u32, [[f32; 4]; 3]),
        Absolute(i32, [[f32; 4]; 3]),
    }

    #[derive(Default)]
    struct SubmittedState {
        visible: bool,
        opacity: Option<f32>,
        width_m: Option<f32>,
        premultiplied: bool,
        transform: Option<OverlayTransform>,
        #[cfg(windows)]
        interactive: Option<bool>,
        #[cfg(windows)]
        plane: Option<(crate::vr_overlay::ocr_plane::PlaneOverlay, i32)>,
    }

    #[cfg(windows)]
    struct OcrResultSlot {
        handle: OverlayHandle,
        state: SubmittedState,
        capture: Option<Rc<RefCell<SurfaceCapture>>>,
    }

    #[derive(Default)]
    struct DashboardOverlay {
        handles: Option<[OverlayHandle; 2]>,
        placeholder: Option<String>,
    }

    impl DashboardOverlay {
        fn main(&self) -> Option<OverlayHandle> {
            self.handles.map(|handles| handles[0])
        }

        fn ensure(&mut self, table: &openvr_sys::VR_IVROverlay_FnTable) -> Result<(), String> {
            if self.handles.is_some() {
                return Ok(());
            }
            let check = |error, action| {
                if error == openvr_sys::EVROverlayError_VROverlayError_None {
                    Ok(())
                } else {
                    Err(format!("{action} failed with code {error}"))
                }
            };
            let mut main = 0;
            let mut thumbnail = 0;
            unsafe {
                check(
                    table
                        .CreateDashboardOverlay
                        .ok_or("SteamVR dashboard overlays unavailable")?(
                        DASHBOARD_KEY.as_ptr().cast_mut().cast(),
                        DASHBOARD_NAME.as_ptr().cast_mut().cast(),
                        &mut main,
                        &mut thumbnail,
                    ),
                    "Create dashboard overlay",
                )?;
            }
            self.handles = Some([OverlayHandle(main), OverlayHandle(thumbnail)]);
            let result = (|| unsafe {
                check(
                    table
                        .SetOverlayWidthInMeters
                        .ok_or("SteamVR dashboard width unavailable")?(
                        main, 2.25
                    ),
                    "Configure dashboard width",
                )?;
                check(
                    table
                        .SetOverlayInputMethod
                        .ok_or("SteamVR dashboard input unavailable")?(
                        main,
                        openvr_sys::VROverlayInputMethod_Mouse,
                    ),
                    "Configure dashboard input",
                )?;
                let mut scale = openvr_sys::HmdVector2_t {
                    v: [DASHBOARD_WIDTH as f32, DASHBOARD_HEIGHT as f32],
                };
                check(
                    table
                        .SetOverlayMouseScale
                        .ok_or("SteamVR dashboard pointer scale unavailable")?(
                        main, &mut scale
                    ),
                    "Configure dashboard pointer",
                )?;
                check(
                    table
                        .SetOverlayRaw
                        .ok_or("SteamVR dashboard thumbnail unavailable")?(
                        thumbnail,
                        DASHBOARD_THUMBNAIL.rgba().as_ptr().cast_mut().cast(),
                        DASHBOARD_THUMBNAIL.width(),
                        DASHBOARD_THUMBNAIL.height(),
                        4,
                    ),
                    "Submit dashboard thumbnail",
                )
            })();
            if result.is_err() {
                self.destroy(table);
            }
            result
        }

        fn show_placeholder(
            &mut self,
            table: &openvr_sys::VR_IVROverlay_FnTable,
            error: Option<&str>,
        ) -> Result<(), String> {
            // Keep an error visible while the dashboard retries in the background.
            if error.is_none() && self.placeholder.is_some() {
                return Ok(());
            }
            let message = match error {
                Some(error) => format!("VRCS\n\nDashboard unavailable. Retrying...\n\n{error}"),
                None => "VRCS\n\nLoading dashboard...".into(),
            };
            if self.placeholder.as_ref() == Some(&message) {
                return Ok(());
            }
            let main = self.main().ok_or("Dashboard overlay is not created")?;
            let texture = dashboard_placeholder(&message)?;
            let submit = table.SetOverlayRaw.ok_or("SetOverlayRaw is unavailable")?;
            let error = unsafe {
                submit(
                    main.0,
                    texture.pixels.as_ptr().cast_mut().cast(),
                    texture.width,
                    texture.height,
                    4,
                )
            };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Submit dashboard placeholder failed: {error}"));
            }
            self.placeholder = Some(message);
            Ok(())
        }

        fn destroy(&mut self, table: &openvr_sys::VR_IVROverlay_FnTable) {
            self.placeholder = None;
            if let Some(handles) = self.handles.take() {
                for handle in handles {
                    unsafe {
                        if let Some(clear) = table.ClearOverlayTexture {
                            let _ = clear(handle.0);
                        }
                        if let Some(destroy) = table.DestroyOverlay {
                            let _ = destroy(handle.0);
                        }
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    struct Mirror {
        view: *mut std::ffi::c_void,
        release: unsafe extern "C" fn(*mut std::ffi::c_void),
    }

    #[cfg(windows)]
    impl Mirror {
        fn get_or_create(
            slot: &mut Option<Self>,
            acquire: impl FnOnce() -> Result<Self, String>,
        ) -> Result<*mut std::ffi::c_void, String> {
            if slot.is_none() {
                *slot = Some(acquire()?);
            }
            Ok(slot.as_ref().unwrap().view)
        }
    }

    #[cfg(windows)]
    impl Drop for Mirror {
        fn drop(&mut self) {
            if !self.view.is_null() {
                unsafe {
                    (self.release)(self.view);
                }
            }
        }
    }

    impl VrBackend {
        #[cfg(windows)]
        pub fn hide_ocr(&mut self) {
            self.hide(OverlayKind::OcrFrame);
            self.hide_ocr_results_from(0);
        }

        pub fn ocr_tracking(&self) -> Result<([[f32; 4]; 3], u32, i32), String> {
            let table = self
                .raw_compositor
                .ok_or_else(|| "OpenVR raw compositor interface is unavailable".to_string())?;
            unsafe {
                let table = &*table;
                let mut pose: openvr_sys::TrackedDevicePose_t = std::mem::zeroed();
                let error = table
                    .GetLastPoseForTrackedDeviceIndex
                    .ok_or("Headset pose query unavailable")?(
                    tracked_device_index::HMD.0,
                    &mut pose,
                    std::ptr::null_mut(),
                );
                if error != 0 || !pose.bPoseIsValid || !pose.bDeviceIsConnected {
                    return Err("Headset tracking unavailable".into());
                }
                Ok((
                    pose.mDeviceToAbsoluteTracking.m,
                    table
                        .GetLastFrameRenderer
                        .ok_or("Scene query unavailable")?(),
                    tracking_space_i32(table
                        .GetTrackingSpace
                        .ok_or("Tracking space query unavailable")?(
                    )),
                ))
            }
        }
        pub fn update_ocr_input(&mut self, path: &std::path::Path) -> Result<(), String> {
            if self.ocr_input.is_none() {
                let table = load_raw_interface(openvr_sys::IVRInput_Version, "input")?
                    as *const openvr_sys::VR_IVRInput_FnTable;
                self.ocr_input = Some(unsafe { ocr_input::OcrInput::new(table, path)? });
            }
            self.ocr_input
                .as_mut()
                .expect("OCR input initialized")
                .update_actions()
        }
    }

    #[cfg(windows)]
    impl VrBackend {
        pub fn ocr_input(
            &mut self,
            gesture_enabled: bool,
            reading_focus: bool,
            vision_enabled: bool,
        ) -> Result<crate::vr_overlay::ocr_input::InputActions, String> {
            let tracking = gesture_enabled
                .then(|| self.ocr_tracking().ok())
                .flatten()
                .map(|(head, _, origin)| (head, origin));
            self.ocr_input
                .as_mut()
                .ok_or("OCR input is unavailable")?
                .poll_with_vision(tracking, reading_focus, vision_enabled)
        }
        pub fn freeze_ocr_frame(&mut self) {
            if let Some(input) = &mut self.ocr_input {
                input.freeze_frame();
            }
        }
        pub fn open_ocr_bindings(&mut self) -> Result<(), String> {
            self.ocr_input
                .as_mut()
                .ok_or("Enable VR OCR before opening its bindings")?
                .open_bindings()
        }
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
                let scene_pid = compositor
                    .GetLastFrameRenderer
                    .ok_or("Scene renderer query unavailable")?();
                if scene_pid == 0 || !crate::vr_overlay::process::vrchat_process(scene_pid) {
                    return Err("OCR requires an active VRChat VR scene".into());
                }
                let pose_fn = compositor
                    .GetLastPoseForTrackedDeviceIndex
                    .ok_or("Scene pose query unavailable")?;
                let mut pose: openvr_sys::TrackedDevicePose_t = std::mem::zeroed();
                if pose_fn(tracked_device_index::HMD.0, &mut pose, std::ptr::null_mut()) != 0
                    || !pose.bPoseIsValid
                    || !pose.bDeviceIsConnected
                {
                    return Err("Headset pose is unavailable".into());
                }
                let captured_at = std::time::Instant::now();
                let origin = tracking_space_i32(compositor
                    .GetTrackingSpace
                    .ok_or("Tracking space query unavailable")?(
                ));
                let get_mirror = compositor
                    .GetMirrorTextureD3D11
                    .ok_or("D3D11 mirror capture unavailable")?;
                let release = compositor
                    .ReleaseMirrorTextureD3D11
                    .ok_or("D3D11 mirror release unavailable")?;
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
                let mut eyes = Vec::new();
                let mut readbacks = Vec::new();
                let mut primary_full: Option<(EyeCapture, [u32; 4])> = None;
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
                    // OpenVR #1888: acquire once per eye and reuse until this backend ends.
                    let view =
                        Mirror::get_or_create(&mut self.capture_resources.mirrors[index], || {
                            let mut mirror = Mirror {
                                view: std::ptr::null_mut(),
                                release,
                            };
                            if get_mirror(eye, device.raw_device(), &mut mirror.view) != 0
                                || mirror.view.is_null()
                            {
                                return Err("Could not acquire SteamVR eye mirror".into());
                            }
                            Ok(mirror)
                        })?;
                    let mut projection = [0.; 4];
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
                    let mut eye_capture = EyeCapture {
                        image: Texture {
                            width: 0,
                            height: 0,
                            pixels: Vec::new(),
                        },
                        projection: projection_from_openvr(projection),
                        eye_to_head,
                        head_pose: pose.mDeviceToAbsoluteTracking.m,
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
                    let primary_ref = primary_full.as_ref();
                    let readback = device.begin_readback(index, view, |width, height| {
                        eye_capture.image.width = width;
                        eye_capture.image.height = height;
                        if index == 1
                            && let Some((primary, p_bounds)) = primary_ref
                            && let Some(bounds) = epipolar_crop_bounds(
                                primary,
                                *p_bounds,
                                &eye_capture,
                                [width, height],
                            )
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
                    })?;
                    let [left, top, right, bottom] = readback.bounds;
                    if index == 0 {
                        let mut full_cal = eye_capture.calibration();
                        full_cal.image.width = readback.size[0];
                        full_cal.image.height = readback.size[1];
                        primary_full = Some((full_cal, readback.bounds));
                    }
                    eye_capture.projection =
                        crop_projection(eye_capture.projection, readback.size, readback.bounds);
                    eye_capture.image.width = right - left;
                    eye_capture.image.height = bottom - top;
                    eyes.push(eye_capture);
                    readbacks.push(readback);
                }
                device.flush();
                let mut after: openvr_sys::TrackedDevicePose_t = std::mem::zeroed();
                if pose_fn(
                    tracked_device_index::HMD.0,
                    &mut after,
                    std::ptr::null_mut(),
                ) != 0
                    || !after.bPoseIsValid
                    || !after.bDeviceIsConnected
                    || !pose_within_capture_limit(
                        pose.mDeviceToAbsoluteTracking.m,
                        after.mDeviceToAbsoluteTracking.m,
                        OCR_MOVEMENT_LIMIT_M,
                        OCR_ROTATION_LIMIT_DEG,
                    )
                    || compositor
                        .GetLastFrameRenderer
                        .ok_or("Scene renderer query unavailable")?()
                        != scene_pid
                    || tracking_space_i32(compositor
                        .GetTrackingSpace
                        .ok_or("Tracking space query unavailable")?(
                    )) != origin
                {
                    return Err(
                        "Headset position or scene changed during capture; scan again".into(),
                    );
                }
                self.capture_resources.pending = Some(PendingCapture {
                    readbacks,
                    head: pose.mDeviceToAbsoluteTracking.m,
                    capture: StereoCapture {
                        eyes,
                        #[cfg(test)]
                        pose: after.mDeviceToAbsoluteTracking.m,
                        scene_pid,
                        captured_at,
                        origin: SpaceId(origin as u32),
                        motion,
                    },
                });
                Ok(())
            }
        }
    }

    impl VrBackend {
        pub fn runtime_installed() -> bool {
            openvr::is_runtime_installed()
        }

        pub fn hmd_present() -> bool {
            openvr::is_hmd_present()
        }

        pub fn runtime_path() -> Option<std::path::PathBuf> {
            #[cfg(linux_vr)]
            {
                if let Some(override_dir) =
                    std::env::var_os("VR_OVERRIDE").filter(|value| !value.is_empty())
                {
                    return Some(std::path::PathBuf::from(override_dir));
                }
                unsafe extern "C" {
                    fn VR_GetRuntimePath(
                        pch_path_buffer: *mut std::ffi::c_char,
                        un_buffer_size: u32,
                        pun_required_buffer_size: *mut u32,
                    ) -> bool;
                }
                let mut buffer = vec![0 as std::ffi::c_char; 512];
                let mut required = 0u32;
                let mut ok = unsafe {
                    VR_GetRuntimePath(buffer.as_mut_ptr(), buffer.len() as u32, &mut required)
                };
                if ok && required as usize > buffer.len() {
                    buffer.resize(required as usize, 0);
                    ok = unsafe {
                        VR_GetRuntimePath(buffer.as_mut_ptr(), buffer.len() as u32, &mut required)
                    };
                }
                if !ok {
                    return None;
                }
                let path = unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) }
                    .to_string_lossy()
                    .into_owned();
                (!path.is_empty()).then(|| std::path::PathBuf::from(path))
            }
            #[cfg(not(linux_vr))]
            {
                None
            }
        }

        pub fn connect() -> Result<Self, String> {
            let context = unsafe { openvr::init(ApplicationType::Overlay) }
                .map_err(|error| format!("OpenVR initialization failed: {error:?}"))?;
            let system = context
                .system()
                .map_err(|error| format!("OpenVR system interface failed: {error:?}"))?;
            let overlay = context
                .overlay()
                .map_err(|error| format!("OpenVR overlay interface failed: {error:?}"))?;
            let raw_overlay = load_raw_interface(openvr_sys::IVROverlay_Version, "overlay")?
                as *const openvr_sys::VR_IVROverlay_FnTable;
            let raw_system = load_raw_interface(openvr_sys::IVRSystem_Version, "system")?
                as *const openvr_sys::VR_IVRSystem_FnTable;
            let raw_compositor =
                load_raw_interface(openvr_sys::IVRCompositor_Version, "compositor")
                    .ok()
                    .map(|pointer| pointer as *const openvr_sys::VR_IVRCompositor_FnTable);
            let raw_render_models =
                load_raw_interface(openvr_sys::IVRRenderModels_Version, "render models")
                    .ok()
                    .map(|pointer| pointer as *const openvr_sys::VR_IVRRenderModels_FnTable);
            #[cfg(windows)]
            let adapter_index = dxgi_adapter_index_from(raw_system).ok();
            let cursor_interval = cursor::frame_interval(
                system
                    .float_tracked_device_property(
                        tracked_device_index::HMD,
                        openvr::property::DisplayFrequency_Float,
                    )
                    .unwrap_or(90.),
            );
            Ok(Self {
                context,
                system,
                raw_system,
                raw_compositor,
                raw_render_models,
                #[cfg(windows)]
                adapter_index,
                tip_cache: RefCell::new(HashMap::new()),
                overlay,
                raw_overlay,
                #[cfg(windows)]
                capture_resources: CaptureResources::default(),
                headset: None,
                wrist: None,
                wrist_menu: None,
                wrist_menu_panel: None,
                edit_toolbar: None,
                tracking_reset: false,
                ocr_wrist: None,
                #[cfg(windows)]
                ocr_progress: None,
                player_audio: None,
                ocr_wrist_device: None,
                #[cfg(windows)]
                ocr_frame: None,
                #[cfg(windows)]
                ocr_results: std::array::from_fn(|_| None),
                dashboard: DashboardOverlay::default(),
                states: std::array::from_fn(|_| SubmittedState::default()),
                surface_captures: std::array::from_fn(|_| None),
                ocr_input: None,
                cursor: Default::default(),
                cursor_interval,
            })
        }

        pub fn quit_requested(&mut self) -> bool {
            let (quit, reset, devices_changed) = poll_runtime_events(unsafe { &*self.raw_system });
            self.tracking_reset |= reset;
            if devices_changed {
                self.tip_cache.borrow_mut().clear();
            }
            quit
        }

        pub fn ensure_dashboard(&mut self) -> Result<(), String> {
            self.dashboard.ensure(unsafe { &*self.raw_overlay })
        }

        pub fn show_dashboard_placeholder(&mut self, error: Option<&str>) -> Result<(), String> {
            if self.has_surface_texture(OverlayKind::Dashboard) {
                self.clear_surface_texture(OverlayKind::Dashboard)?;
            }
            self.dashboard
                .show_placeholder(unsafe { &*self.raw_overlay }, error)
        }

        pub fn dashboard_visible(&self) -> bool {
            self.dashboard
                .main()
                .and_then(|handle| unsafe {
                    (&*self.raw_overlay).IsOverlayVisible.map(|f| f(handle.0))
                })
                .unwrap_or(false)
        }

        pub fn poll_dashboard_events(&mut self) -> Result<Vec<DashboardPointerEvent>, String> {
            let Some(handle) = self.dashboard.main() else {
                return Ok(Vec::new());
            };
            let poll = unsafe { (&*self.raw_overlay).PollNextOverlayEvent }
                .ok_or("SteamVR dashboard event polling unavailable")?;
            let mut events = Vec::new();
            loop {
                let mut event = openvr_sys::VREvent_t::default();
                if !unsafe {
                    poll(
                        handle.0,
                        &mut event,
                        std::mem::size_of::<openvr_sys::VREvent_t>() as u32,
                    )
                } {
                    break;
                }
                let pointer = match event.eventType {
                    VREVENT_MOUSE_MOVE => {
                        let mouse = unsafe { event.data.mouse };
                        let (x, y) = pointer_from_openvr(mouse.x, mouse.y, DASHBOARD_HEIGHT);
                        Some(DashboardPointerEvent::Move { x, y })
                    }
                    VREVENT_MOUSE_DOWN => {
                        let mouse = unsafe { event.data.mouse };
                        let (x, y) = pointer_from_openvr(mouse.x, mouse.y, DASHBOARD_HEIGHT);
                        (mouse.button & MOUSE_LEFT_BUTTON != 0)
                            .then_some(DashboardPointerEvent::Down { x, y })
                    }
                    VREVENT_MOUSE_UP => {
                        let mouse = unsafe { event.data.mouse };
                        let (x, y) = pointer_from_openvr(mouse.x, mouse.y, DASHBOARD_HEIGHT);
                        (mouse.button & MOUSE_LEFT_BUTTON != 0)
                            .then_some(DashboardPointerEvent::Up { x, y })
                    }
                    VREVENT_SCROLL_SMOOTH | VREVENT_SCROLL_DISCRETE => {
                        let ydelta = unsafe { event.data.scroll }.ydelta;
                        (ydelta.is_finite() && ydelta != 0.0).then_some(
                            DashboardPointerEvent::Scroll {
                                delta: (-ydelta * 0.25).clamp(-0.85, 0.85),
                            },
                        )
                    }
                    VREVENT_SHOWN => Some(DashboardPointerEvent::Shown),
                    VREVENT_HIDDEN => Some(DashboardPointerEvent::Hidden),
                    _ => None,
                };
                if let Some(event) = pointer {
                    events.push(event);
                }
            }
            Ok(events)
        }

        pub fn ensure_headset(
            &mut self,
            config: &VrOverlayHeadsetConfig,
            absolute_override: Option<([[f32; 4]; 3], i32)>,
        ) -> Result<(), String> {
            if self.headset.is_none() {
                let handle = self
                    .overlay
                    .create_overlay(HEADSET_KEY, HEADSET_NAME)
                    .map_err(|error| format!("Create headset overlay failed: {error:?}"))?;
                configure_ocr_wrist_input(unsafe { &*self.raw_overlay }, handle)?;
                self.headset = Some(handle);
            }
            let handle = self.headset.expect("headset overlay exists");
            if self.state(OverlayKind::Headset).width_m != Some(config.width_m) {
                self.overlay
                    .set_width(handle, config.width_m)
                    .map_err(|error| format!("Configure headset overlay failed: {error:?}"))?;
                self.state_mut(OverlayKind::Headset).width_m = Some(config.width_m);
            }
            if let Some((pose, origin)) = absolute_override {
                let target_transform = OverlayTransform::Absolute(origin, pose);
                if self.state(OverlayKind::Headset).transform != Some(target_transform) {
                    let mut matrix = openvr_sys::HmdMatrix34_t { m: pose };
                    check_wrist_input(unsafe {
                        (*self.raw_overlay)
                            .SetOverlayTransformAbsolute
                            .ok_or("Absolute overlays unavailable")?(
                            handle.0,
                            origin as _,
                            &mut matrix,
                        )
                    })?;
                    self.state_mut(OverlayKind::Headset).transform = Some(target_transform);
                }
            } else {
                let raw_matrix = transform::headset(config);
                let target_transform =
                    OverlayTransform::DeviceRelative(tracked_device_index::HMD.0, raw_matrix);
                if self.state(OverlayKind::Headset).transform != Some(target_transform) {
                    let matrix = Matrix3x4(raw_matrix);
                    self.overlay
                        .set_transform_tracked_device_relative(
                            handle,
                            tracked_device_index::HMD,
                            &matrix,
                        )
                        .map_err(|error| format!("Position headset overlay failed: {error:?}"))?;
                    self.state_mut(OverlayKind::Headset).transform = Some(target_transform);
                }
            }
            Ok(())
        }

        pub fn ensure_edit_toolbar(
            &mut self,
            pose: [[f32; 4]; 3],
            origin: i32,
        ) -> Result<(), String> {
            if self.edit_toolbar.is_none() {
                let handle = self
                    .overlay
                    .create_overlay("org.vrcs.overlay.edit.toolbar\0", "VRCS Layout Edit\0")
                    .map_err(|e| format!("Create layout edit toolbar failed: {e:?}"))?;
                configure_ocr_wrist_input(unsafe { &*self.raw_overlay }, handle)?;
                self.edit_toolbar = Some(handle);
            }
            let handle = self.edit_toolbar.expect("edit toolbar overlay");
            if self.state(OverlayKind::EditToolbar).width_m != Some(0.64) {
                self.overlay
                    .set_width(handle, 0.64)
                    .map_err(|e| format!("Set edit toolbar width failed: {e:?}"))?;
                self.state_mut(OverlayKind::EditToolbar).width_m = Some(0.64);
            }
            let target_transform = OverlayTransform::Absolute(origin, pose);
            if self.state(OverlayKind::EditToolbar).transform != Some(target_transform) {
                let mut matrix = openvr_sys::HmdMatrix34_t { m: pose };
                check_wrist_input(unsafe {
                    (*self.raw_overlay)
                        .SetOverlayTransformAbsolute
                        .ok_or("Absolute overlays unavailable")?(
                        handle.0, origin as _, &mut matrix
                    )
                })?;
                self.state_mut(OverlayKind::EditToolbar).transform = Some(target_transform);
            }
            Ok(())
        }

        pub fn ensure_player_audio(
            &mut self,
            pose: [[f32; 4]; 3],
            origin: i32,
        ) -> Result<(), String> {
            if self.player_audio.is_none() {
                let handle = self
                    .overlay
                    .create_overlay("org.vrcs.overlay.player.audio\0", "VRCS Player Audio\0")
                    .map_err(|e| format!("Create player audio overlay failed: {e:?}"))?;
                self.player_audio = Some(handle);
            }
            let handle = self.player_audio.expect("player audio overlay");
            if self.state(OverlayKind::PlayerAudio).width_m != Some(0.75) {
                self.overlay
                    .set_width(handle, 0.75)
                    .map_err(|e| format!("Set player audio overlay width failed: {e:?}"))?;
                self.state_mut(OverlayKind::PlayerAudio).width_m = Some(0.75);
            }
            let target_transform = OverlayTransform::Absolute(origin, pose);
            if self.state(OverlayKind::PlayerAudio).transform != Some(target_transform) {
                let mut matrix = openvr_sys::HmdMatrix34_t { m: pose };
                check_wrist_input(unsafe {
                    (*self.raw_overlay)
                        .SetOverlayTransformAbsolute
                        .ok_or("Absolute overlays unavailable")?(
                        handle.0, origin as _, &mut matrix
                    )
                })?;
                self.state_mut(OverlayKind::PlayerAudio).transform = Some(target_transform);
            }
            Ok(())
        }

        #[cfg(windows)]
        pub fn ensure_ocr_progress(&mut self) -> Result<(), String> {
            if self.ocr_progress.is_none() {
                self.ocr_progress = Some(
                    self.overlay
                        .create_overlay("org.vrcs.overlay.ocr.progress\0", "VRCS OCR Progress\0")
                        .map_err(|error| {
                            format!("Create OCR progress overlay failed: {error:?}")
                        })?,
                );
                let handle = self.ocr_progress.expect("OCR progress overlay exists");
                self.overlay
                    .set_width(handle, 0.32)
                    .map_err(|error| format!("Configure OCR progress overlay failed: {error:?}"))?;
                let matrix = Matrix3x4(transform::headset(&VrOverlayHeadsetConfig {
                    distance_m: 1.2,
                    offset_y_m: -0.42,
                    pitch_deg: -19.,
                    ..Default::default()
                }));
                self.overlay
                    .set_transform_tracked_device_relative(
                        handle,
                        tracked_device_index::HMD,
                        &matrix,
                    )
                    .map_err(|error| format!("Position OCR progress overlay failed: {error:?}"))?;
            }
            Ok(())
        }

        #[cfg(windows)]
        pub fn ensure_ocr_plane(
            &mut self,
            kind: OverlayKind,
            plane: &crate::vr_overlay::ocr_plane::PlaneOverlay,
            origin: i32,
        ) -> Result<(), String> {
            if kind != OverlayKind::OcrFrame {
                return Err("Invalid OCR overlay kind".into());
            }
            if self.ocr_frame.is_none() {
                self.ocr_frame = Some(
                    self.overlay
                        .create_overlay("org.vrcs.overlay.ocr.frame\0", "VRCS OCR Frame\0")
                        .map_err(|error| format!("Create OCR overlay failed: {error:?}"))?,
                );
            }
            let handle = self.ocr_frame.expect("OCR overlay exists");
            if self
                .state(kind)
                .plane
                .as_ref()
                .is_some_and(|(current, space)| current == plane && *space == origin)
            {
                return Ok(());
            }
            self.overlay
                .set_width(handle, plane.width_m)
                .map_err(|error| format!("Configure OCR width failed: {error:?}"))?;
            self.overlay
                .set_texel_aspect(handle, plane.texel_aspect)
                .map_err(|error| format!("Configure OCR aspect failed: {error:?}"))?;
            let mut matrix = openvr_sys::HmdMatrix34_t { m: plane.pose };
            let error = unsafe {
                (*self.raw_overlay)
                    .SetOverlayTransformAbsolute
                    .ok_or("OCR absolute overlays are unavailable")?(
                    handle.0, origin, &mut matrix
                )
            };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Position OCR overlay failed: {error}"));
            }
            self.state_mut(kind).plane = Some((plane.clone(), origin));
            Ok(())
        }

        #[cfg(windows)]
        pub fn ensure_ocr_result_plane(
            &mut self,
            slot_idx: usize,
            plane: &crate::vr_overlay::ocr_plane::PlaneOverlay,
            origin: i32,
        ) -> Result<(), String> {
            let slot = self
                .ocr_results
                .get_mut(slot_idx)
                .ok_or("Invalid OCR result slot")?;
            if slot.is_none() {
                let key = format!("org.vrcs.overlay.ocr.result.{slot_idx}\0");
                let handle = self
                    .overlay
                    .create_overlay(&key, "VRCS OCR Translation\0")
                    .map_err(|error| format!("Create OCR result overlay failed: {error:?}"))?;
                *slot = Some(OcrResultSlot {
                    handle,
                    state: SubmittedState::default(),
                    capture: None,
                });
            }
            let entry = slot.as_mut().expect("OCR result slot exists");
            if entry
                .state
                .plane
                .as_ref()
                .is_some_and(|(current, space)| current == plane && *space == origin)
            {
                return Ok(());
            }
            self.overlay
                .set_width(entry.handle, plane.width_m)
                .map_err(|error| format!("Configure OCR result width failed: {error:?}"))?;
            self.overlay
                .set_texel_aspect(entry.handle, plane.texel_aspect)
                .map_err(|error| format!("Configure OCR result aspect failed: {error:?}"))?;
            let mut matrix = openvr_sys::HmdMatrix34_t { m: plane.pose };
            let error = unsafe {
                (*self.raw_overlay)
                    .SetOverlayTransformAbsolute
                    .ok_or("OCR absolute overlays are unavailable")?(
                    entry.handle.0,
                    origin,
                    &mut matrix,
                )
            };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Position OCR result overlay failed: {error}"));
            }
            entry.state.plane = Some((plane.clone(), origin));
            Ok(())
        }

        #[cfg(windows)]
        pub fn upload_ocr_result_plane(
            &mut self,
            slot_idx: usize,
            frame: &crate::vr_overlay::surface::frame::Captured,
            capture: Rc<RefCell<SurfaceCapture>>,
        ) -> Result<(), String> {
            let entry = self
                .ocr_results
                .get_mut(slot_idx)
                .and_then(|s| s.as_mut())
                .ok_or("OCR result overlay is not created")?;
            if entry
                .capture
                .as_ref()
                .is_some_and(|current| !Rc::ptr_eq(current, &capture))
            {
                clear_surface_reference(
                    unsafe { &*self.raw_overlay },
                    Some(entry.handle),
                    &mut entry.capture,
                )?;
            }
            submit_shared_texture_checked(
                self.raw_overlay,
                entry.handle,
                frame.shared_handle as *mut std::ffi::c_void,
                &mut entry.state.premultiplied,
            )?;
            entry.capture = Some(capture);
            Ok(())
        }

        #[cfg(windows)]
        pub fn set_ocr_result_opacity(
            &mut self,
            slot_idx: usize,
            opacity: f32,
        ) -> Result<(), String> {
            let opacity = opacity.clamp(0.0, 1.0);
            let entry = self
                .ocr_results
                .get_mut(slot_idx)
                .and_then(|s| s.as_mut())
                .ok_or("OCR result overlay is not created")?;
            if entry.state.opacity == Some(opacity) {
                return Ok(());
            }
            self.overlay
                .set_opacity(entry.handle, opacity)
                .map_err(|error| format!("Set OCR result opacity failed: {error:?}"))?;
            entry.state.opacity = Some(opacity);
            Ok(())
        }

        #[cfg(windows)]
        pub fn show_ocr_result_plane(&mut self, slot_idx: usize) -> Result<(), String> {
            let entry = self
                .ocr_results
                .get_mut(slot_idx)
                .and_then(|s| s.as_mut())
                .ok_or("OCR result overlay is not created")?;
            if entry.state.visible {
                return Ok(());
            }
            self.overlay
                .set_visibility(entry.handle, true)
                .map_err(|error| format!("Show OCR result overlay failed: {error:?}"))?;
            entry.state.visible = true;
            Ok(())
        }

        #[cfg(windows)]
        pub fn hide_ocr_results_from(&mut self, start_slot: usize) {
            for entry in self.ocr_results.iter_mut().skip(start_slot).flatten() {
                if entry.state.visible && self.overlay.set_visibility(entry.handle, false).is_ok() {
                    entry.state.visible = false;
                }
            }
        }

        #[cfg(windows)]
        pub fn clear_ocr_results(&mut self) {
            let table = unsafe { &*self.raw_overlay };
            for slot in &mut self.ocr_results {
                let Some(mut entry) = slot.take() else {
                    continue;
                };
                if entry.state.visible {
                    let _ = self.overlay.set_visibility(entry.handle, false);
                }
                if clear_surface_reference(table, Some(entry.handle), &mut entry.capture).is_err() {
                    *slot = Some(entry);
                    continue;
                }
                unsafe {
                    if let Some(destroy) = table.DestroyOverlay {
                        let _ = destroy(entry.handle.0);
                    }
                }
            }
        }

        #[cfg(windows)]
        pub fn release_ocr_staging(&mut self) {
            if let Some(device) = &mut self.capture_resources.device {
                device.release_staging();
            }
        }

        #[cfg(windows)]
        pub fn any_ocr_result_visible(&self) -> bool {
            self.ocr_results.iter().flatten().any(|s| s.state.visible)
        }

        pub fn ensure_wrist(
            &mut self,
            config: &VrOverlayWristConfig,
        ) -> Result<ControllerBinding, String> {
            self.ensure_controller_overlay(OverlayKind::Wrist, config, transform::wrist(config))
        }

        #[cfg(windows)]
        pub fn ensure_ocr_wrist(
            &mut self,
            config: &VrOcrWristConfig,
            interactive: bool,
        ) -> Result<ControllerBinding, String> {
            let wrist_cfg = config.overlay_config();
            let binding = self.ensure_controller_overlay(
                OverlayKind::OcrWrist,
                &wrist_cfg,
                transform::wrist(&wrist_cfg),
            )?;
            if binding.available {
                if self.state(OverlayKind::OcrWrist).interactive.is_none() {
                    configure_ocr_wrist_input(
                        unsafe { &*self.raw_overlay },
                        self.ocr_wrist.ok_or("OCR wrist overlay unavailable")?,
                    )?;
                }
                self.state_mut(OverlayKind::OcrWrist).interactive = Some(interactive);
            }
            Ok(binding)
        }

        #[cfg(windows)]
        pub fn ensure_ocr_wrist_world(
            &mut self,
            origin: i32,
            pose: [[f32; 4]; 3],
            width_m: f32,
            interactive: bool,
        ) -> Result<(), String> {
            self.ocr_wrist_device = None;
            if self.ocr_wrist.is_none() {
                let handle = self
                    .overlay
                    .create_overlay("org.vrcs.overlay.ocr.wrist\0", "VRCS OCR Reader\0")
                    .map_err(|error| format!("Create wrist overlay failed: {error:?}"))?;
                configure_ocr_wrist_input(unsafe { &*self.raw_overlay }, handle)?;
                self.ocr_wrist = Some(handle);
            }
            let handle = self.ocr_wrist.expect("OCR wrist overlay exists");
            if self.state(OverlayKind::OcrWrist).interactive.is_none() {
                configure_ocr_wrist_input(unsafe { &*self.raw_overlay }, handle)?;
            }
            self.state_mut(OverlayKind::OcrWrist).interactive = Some(interactive);
            if self.state(OverlayKind::OcrWrist).width_m != Some(width_m) {
                self.overlay
                    .set_width(handle, width_m)
                    .map_err(|error| format!("Configure OCR world card width failed: {error:?}"))?;
                self.state_mut(OverlayKind::OcrWrist).width_m = Some(width_m);
            }
            let target_transform = OverlayTransform::Absolute(origin, pose);
            if self.state(OverlayKind::OcrWrist).transform != Some(target_transform) {
                let mut matrix = openvr_sys::HmdMatrix34_t { m: pose };
                let error = unsafe {
                    (*self.raw_overlay)
                        .SetOverlayTransformAbsolute
                        .ok_or("OCR absolute overlays are unavailable")?(
                        handle.0,
                        origin,
                        &mut matrix,
                    )
                };
                if error != openvr_sys::EVROverlayError_VROverlayError_None {
                    return Err(format!("Position OCR world card failed: {error}"));
                }
                self.state_mut(OverlayKind::OcrWrist).transform = Some(target_transform);
            }
            Ok(())
        }

        pub fn ocr_wrist_on_same_hand(&self, config: &VrOverlayWristConfig) -> bool {
            self.system
                .tracked_device_index_for_controller_role(controller_role(config).1)
                .is_some_and(|device| Some(device.0) == self.ocr_wrist_device)
        }

        fn ensure_controller_overlay(
            &mut self,
            kind: OverlayKind,
            config: &VrOverlayWristConfig,
            raw_matrix: [[f32; 4]; 3],
        ) -> Result<ControllerBinding, String> {
            let (role_name, role) = controller_role(config);
            let Some(device) = self.system.tracked_device_index_for_controller_role(role) else {
                self.hide(kind);
                return Ok(ControllerBinding {
                    role: Some(role_name),
                    available: false,
                });
            };
            if !self.system.is_tracked_device_connected(device)
                || self.controller_pose(device.0).is_none()
            {
                self.hide(kind);
                return Ok(ControllerBinding {
                    role: Some(role_name),
                    available: false,
                });
            }

            let (slot, key, name) = if kind == OverlayKind::OcrWrist {
                self.ocr_wrist_device = Some(device.0);
                (
                    &mut self.ocr_wrist,
                    "org.vrcs.overlay.ocr.wrist\0",
                    "VRCS OCR Reader\0",
                )
            } else if kind == OverlayKind::WristMenu {
                (
                    &mut self.wrist_menu,
                    "org.vrcs.overlay.wrist.menu\0",
                    "VRCS Wrist Menu\0",
                )
            } else if kind == OverlayKind::WristMenuPanel {
                (
                    &mut self.wrist_menu_panel,
                    "org.vrcs.overlay.wrist.menu.panel\0",
                    "VRCS Wrist Menu Panel\0",
                )
            } else {
                (&mut self.wrist, WRIST_KEY, WRIST_NAME)
            };
            if slot.is_none() {
                let handle = self
                    .overlay
                    .create_overlay(key, name)
                    .map_err(|error| format!("Create wrist overlay failed: {error:?}"))?;
                configure_ocr_wrist_input(unsafe { &*self.raw_overlay }, handle)?;
                *slot = Some(handle);
            }
            let handle = slot.expect("controller overlay exists");
            if self.state(kind).width_m != Some(config.width_m) {
                self.overlay
                    .set_width(handle, config.width_m)
                    .map_err(|error| format!("Configure wrist overlay failed: {error:?}"))?;
                self.state_mut(kind).width_m = Some(config.width_m);
            }
            let target_transform = OverlayTransform::DeviceRelative(device.0, raw_matrix);
            if self.state(kind).transform != Some(target_transform) {
                let matrix = Matrix3x4(raw_matrix);
                self.overlay
                    .set_transform_tracked_device_relative(handle, device, &matrix)
                    .map_err(|error| format!("Position wrist overlay failed: {error:?}"))?;
                self.state_mut(kind).transform = Some(target_transform);
            }
            Ok(ControllerBinding {
                role: Some(role_name),
                available: true,
            })
        }

        pub fn controller_pose(&self, device: u32) -> Option<([[f32; 4]; 3], i32)> {
            let table = self.raw_compositor?;
            let table = unsafe { &*table };
            let mut pose: openvr_sys::TrackedDevicePose_t = unsafe { std::mem::zeroed() };
            let error = unsafe {
                table.GetLastPoseForTrackedDeviceIndex?(device, &mut pose, std::ptr::null_mut())
            };
            if error != 0 || !pose.bPoseIsValid || !pose.bDeviceIsConnected {
                return None;
            }
            Some((pose.mDeviceToAbsoluteTracking.m, unsafe {
                tracking_space_i32(table.GetTrackingSpace?())
            }))
        }

        pub fn controller_pointer_pose(
            &self,
            device: openvr::TrackedDeviceIndex,
            source: u64,
        ) -> Option<([[f32; 4]; 3], i32)> {
            let (pose, origin) = self.controller_pose(device.0)?;
            // The raw tracking axis is not the pointing axis on every controller.
            let cache_key = (device.0, source);
            let cached = self.tip_cache.borrow().get(&cache_key).copied();
            let tip = match cached {
                Some(tip) => tip,
                None => {
                    let resolved = (|| {
                        let models = self.raw_render_models?;
                        let model = self
                            .system
                            .string_tracked_device_property(
                                device,
                                openvr::property::RenderModelName_String,
                            )
                            .ok()?;
                        let mut mode: openvr_sys::RenderModel_ControllerMode_State_t =
                            unsafe { std::mem::zeroed() };
                        let mut tip: openvr_sys::RenderModel_ComponentState_t =
                            unsafe { std::mem::zeroed() };
                        let found = unsafe {
                            (*models).GetComponentStateForDevicePath?(
                                model.as_ptr().cast_mut(),
                                c"tip".as_ptr().cast_mut(),
                                source,
                                &mut mode,
                                &mut tip,
                            )
                        };
                        found.then_some(tip.mTrackingToComponentLocal.m)
                    })();
                    self.tip_cache.borrow_mut().insert(cache_key, resolved);
                    resolved
                }
            };
            Some((
                tip.map(|tip| transform::compose(pose, tip)).unwrap_or(pose),
                origin,
            ))
        }

        pub fn tracking_reset(&mut self) -> bool {
            std::mem::take(&mut self.tracking_reset)
        }

        pub fn system_dashboard_visible(&mut self) -> bool {
            self.overlay.is_dashboard_visible()
        }

        pub fn visible(&self, kind: OverlayKind) -> bool {
            self.state(kind).visible
        }

        pub fn wrist_pose(&self, config: &VrOverlayWristConfig) -> Option<[[f32; 4]; 3]> {
            let device = self
                .system
                .tracked_device_index_for_controller_role(controller_role(config).1)?;
            let (controller, _) = self.controller_pose(device.0)?;
            Some(transform::compose(controller, transform::wrist(config)))
        }

        pub fn wrist_device_and_angle(
            &self,
            config: &VrOverlayWristConfig,
            head: Option<[[f32; 4]; 3]>,
        ) -> (Option<u32>, Option<f32>) {
            let Some(device) = self
                .system
                .tracked_device_index_for_controller_role(controller_role(config).1)
            else {
                return (None, None);
            };
            let Some((controller, _)) = self.controller_pose(device.0) else {
                return (None, None);
            };
            let angle = head.and_then(|head| {
                let panel = transform::compose(controller, transform::wrist(config));
                let toward: [f32; 3] = std::array::from_fn(|i| head[i][3] - panel[i][3]);
                let length = toward.iter().map(|v| v * v).sum::<f32>().sqrt();
                (length > 0.001).then(|| {
                    (toward
                        .iter()
                        .enumerate()
                        .map(|(i, v)| v * panel[i][2])
                        .sum::<f32>()
                        / length)
                        .clamp(-1., 1.)
                        .acos()
                        .to_degrees()
                })
            });
            (Some(device.0), angle)
        }

        pub fn ensure_wrist_menu(
            &mut self,
            config: &vrcs_core::VrOverlayWristMenuConfig,
        ) -> Result<(), String> {
            if self
                .ensure_controller_overlay(
                    OverlayKind::WristMenu,
                    &super::menu_wrist_config(config),
                    transform::wrist_menu(config),
                )?
                .available
            {
                Ok(())
            } else {
                Err("Controller tracking unavailable".into())
            }
        }

        pub fn ensure_wrist_menu_panel(
            &mut self,
            config: &vrcs_core::VrOverlayWristMenuConfig,
        ) -> Result<(), String> {
            if self
                .ensure_controller_overlay(
                    OverlayKind::WristMenuPanel,
                    &super::menu_panel_wrist_config(config),
                    transform::wrist_menu_panel(config),
                )?
                .available
            {
                Ok(())
            } else {
                Err("Controller tracking unavailable".into())
            }
        }

        pub fn ensure_world_wrist(
            &mut self,
            config: &VrOverlayWristConfig,
            pose: [[f32; 4]; 3],
            origin: i32,
            head_relative: Option<[[f32; 4]; 3]>,
        ) -> Result<(), String> {
            if self.wrist.is_none() {
                let handle = self
                    .overlay
                    .create_overlay(WRIST_KEY, WRIST_NAME)
                    .map_err(|e| format!("Create dialogue overlay failed: {e:?}"))?;
                configure_ocr_wrist_input(unsafe { &*self.raw_overlay }, handle)?;
                self.wrist = Some(handle);
            }
            let handle = self.wrist.expect("dialogue overlay");
            if self.state(OverlayKind::Wrist).width_m != Some(config.width_m) {
                self.overlay
                    .set_width(handle, config.width_m)
                    .map_err(|e| format!("Set dialogue width failed: {e:?}"))?;
                self.state_mut(OverlayKind::Wrist).width_m = Some(config.width_m);
            }
            if let Some(relative) = head_relative {
                let target_transform =
                    OverlayTransform::DeviceRelative(tracked_device_index::HMD.0, relative);
                if self.state(OverlayKind::Wrist).transform != Some(target_transform) {
                    self.overlay
                        .set_transform_tracked_device_relative(
                            handle,
                            tracked_device_index::HMD,
                            &Matrix3x4(relative),
                        )
                        .map_err(|e| format!("Set dialogue follow transform failed: {e:?}"))?;
                    self.state_mut(OverlayKind::Wrist).transform = Some(target_transform);
                }
                return Ok(());
            }
            let target_transform = OverlayTransform::Absolute(origin, pose);
            if self.state(OverlayKind::Wrist).transform != Some(target_transform) {
                let mut matrix = openvr_sys::HmdMatrix34_t { m: pose };
                check_wrist_input(unsafe {
                    (*self.raw_overlay)
                        .SetOverlayTransformAbsolute
                        .ok_or("Absolute overlays unavailable")?(
                        handle.0, origin as _, &mut matrix
                    )
                })?;
                self.state_mut(OverlayKind::Wrist).transform = Some(target_transform);
            }
            Ok(())
        }

        pub fn ui_inputs(&self) -> Vec<ocr_input::UiInput> {
            self.ocr_input
                .as_ref()
                .map(|input| input.ui_samples())
                .unwrap_or_default()
        }

        pub fn intersect(
            &self,
            kind: OverlayKind,
            device: u32,
            ray: ([[f32; 4]; 3], i32),
        ) -> Option<RayHit> {
            if !self.state(kind).visible {
                return None;
            }
            if kind == OverlayKind::OcrWrist && self.ocr_wrist_device == Some(device) {
                return None;
            }
            #[cfg(windows)]
            if kind == OverlayKind::OcrWrist && self.state(kind).interactive != Some(true) {
                return None;
            }
            let handle = self.handle(kind)?;
            let (pose, origin) = ray;
            let size = match kind {
                OverlayKind::Headset => SurfaceId::Headset.size(),
                OverlayKind::WristMenu => SurfaceId::Menu.size(),
                OverlayKind::WristMenuPanel => SurfaceId::MenuPanel.size(),
                OverlayKind::Wrist => SurfaceId::Dialogue.size(),
                OverlayKind::OcrWrist => SurfaceId::Reader.size(),
                OverlayKind::PlayerAudio => SurfaceId::PlayerAudio.size(),
                OverlayKind::EditToolbar => SurfaceId::EditToolbar.size(),
                _ => return None,
            };
            wrist_ray_hit(unsafe { &*self.raw_overlay }, handle, origin, pose, size)
        }

        pub fn cursor_interval(&self) -> std::time::Duration {
            self.cursor_interval
        }

        pub fn update_cursor(&mut self, target: Option<CursorTarget>) -> Result<(), String> {
            let api = unsafe { &*self.raw_overlay };
            if let Some(target) = target
                && self.visible(target.kind)
                && let Some(handle) = self.handle(target.kind)
            {
                let diameter_px = if matches!(
                    target.kind,
                    OverlayKind::WristMenu | OverlayKind::WristMenuPanel
                ) {
                    30
                } else {
                    24
                };
                self.cursor.update_with_panel(
                    api,
                    handle.0,
                    target.position,
                    target.origin.0 as i32,
                    target.panel,
                    target.panel_width,
                    target.texture_width,
                    diameter_px,
                )?;
                return Ok(());
            }
            self.cursor.hide(api)
        }

        #[cfg(windows)]
        pub fn surface_adapter_index(&self) -> Result<u32, String> {
            self.adapter_index
                .map_or_else(|| dxgi_adapter_index_from(self.raw_system), Ok)
        }

        pub fn has_surface_texture(&self, kind: OverlayKind) -> bool {
            self.surface_captures[kind as usize].is_some()
        }

        #[cfg(windows)]
        pub fn upload_surface(
            &mut self,
            kind: OverlayKind,
            frame: &crate::vr_overlay::surface::frame::Captured,
            capture: Rc<RefCell<SurfaceCapture>>,
        ) -> Result<(), String> {
            if self.surface_captures[kind as usize]
                .as_ref()
                .is_some_and(|current| !Rc::ptr_eq(current, &capture))
            {
                self.clear_surface_texture(kind)?;
            }
            let handle = self.handle(kind).ok_or("Overlay is not created")?;
            let raw_overlay = self.raw_overlay;
            submit_shared_texture_checked(
                raw_overlay,
                handle,
                frame.shared_handle as *mut std::ffi::c_void,
                &mut self.state_mut(kind).premultiplied,
            )?;
            self.surface_captures[kind as usize] = Some(capture);
            if kind == OverlayKind::Dashboard {
                self.dashboard.placeholder = None;
            }
            Ok(())
        }

        #[cfg(linux_vr)]
        pub fn upload_surface(
            &mut self,
            kind: OverlayKind,
            frame: &crate::vr_overlay::surface::frame::Captured,
            capture: Rc<RefCell<SurfaceCapture>>,
        ) -> Result<(), String> {
            if self.surface_captures[kind as usize]
                .as_ref()
                .is_some_and(|current| !Rc::ptr_eq(current, &capture))
            {
                self.clear_surface_texture(kind)?;
            }
            let handle = self.handle(kind).ok_or("Overlay is not created")?;
            let texture = frame.cpu_texture()?;
            if texture.pixels.len() != texture.width as usize * texture.height as usize * 4 {
                return Err("Invalid overlay texture".into());
            }
            let api = unsafe { &*self.raw_overlay };
            if !self.state(kind).premultiplied {
                let error = unsafe {
                    api.SetOverlayFlag
                        .ok_or("Overlay alpha mode is unavailable")?(
                        handle.0,
                        openvr_sys::VROverlayFlags_IsPremultiplied,
                        true,
                    )
                };
                if error != openvr_sys::EVROverlayError_VROverlayError_None {
                    return Err(format!("Set overlay alpha mode failed with code {error}"));
                }
                self.state_mut(kind).premultiplied = true;
            }
            let error = unsafe {
                api.SetOverlayRaw
                    .ok_or("OpenVR SetOverlayRaw is unavailable")?(
                    handle.0,
                    texture.pixels.as_ptr().cast_mut().cast(),
                    texture.width,
                    texture.height,
                    4,
                )
            };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Submit overlay texture failed with code {error}"));
            }
            self.surface_captures[kind as usize] = Some(capture);
            if kind == OverlayKind::Dashboard {
                self.dashboard.placeholder = None;
            }
            Ok(())
        }

        pub fn clear_surface_texture(&mut self, kind: OverlayKind) -> Result<(), String> {
            let handle = self.handle(kind);
            let table = unsafe { &*self.raw_overlay };
            clear_surface_reference(table, handle, &mut self.surface_captures[kind as usize])?;
            if kind == OverlayKind::Dashboard {
                self.dashboard.placeholder = None;
            }
            // Keep the handle, placement, and dashboard registration intact.
            Ok(())
        }

        pub fn set_opacity(&mut self, kind: OverlayKind, opacity: f32) -> Result<(), String> {
            let opacity = opacity.clamp(0.0, 1.0);
            if self.state(kind).opacity == Some(opacity) {
                return Ok(());
            }
            let handle = self
                .handle(kind)
                .ok_or_else(|| "Overlay is not created".to_string())?;
            self.overlay
                .set_opacity(handle, opacity)
                .map_err(|error| format!("Set overlay opacity failed: {error:?}"))?;
            self.state_mut(kind).opacity = Some(opacity);
            Ok(())
        }

        pub fn show(&mut self, kind: OverlayKind) -> Result<(), String> {
            if self.state(kind).visible {
                return Ok(());
            }
            let handle = self
                .handle(kind)
                .ok_or_else(|| "Overlay is not created".to_string())?;
            self.overlay
                .set_visibility(handle, true)
                .map_err(|error| format!("Show overlay failed: {error:?}"))?;
            self.state_mut(kind).visible = true;
            tracing::info!(?kind, "VR Overlay shown");
            Ok(())
        }

        pub fn hide(&mut self, kind: OverlayKind) {
            if self.cursor.target.is_some() && self.cursor.target == self.handle(kind).map(|h| h.0)
            {
                let _ = self.cursor.hide(unsafe { &*self.raw_overlay });
            }
            if !self.state(kind).visible {
                return;
            }
            if let Some(handle) = self.handle(kind)
                && self.overlay.set_visibility(handle, false).is_ok()
            {
                self.state_mut(kind).visible = false;
            }
        }

        pub fn hide_all(&mut self) {
            let _ = self.cursor.hide(unsafe { &*self.raw_overlay });
            for kind in [
                OverlayKind::Headset,
                OverlayKind::Wrist,
                OverlayKind::WristMenu,
                OverlayKind::WristMenuPanel,
                OverlayKind::EditToolbar,
                OverlayKind::OcrWrist,
                OverlayKind::OcrProgress,
                OverlayKind::PlayerAudio,
                OverlayKind::OcrFrame,
            ] {
                self.hide(kind);
            }
            #[cfg(windows)]
            self.hide_ocr_results_from(0);
        }

        pub fn close_dashboard(&mut self) {
            self.hide(OverlayKind::Dashboard);
        }

        pub fn reset(&mut self, kind: OverlayKind) {
            if kind == OverlayKind::Dashboard {
                // Surface recovery must not unregister the SteamVR dashboard tab.
                if self.clear_surface_texture(kind).is_ok() {
                    self.states[kind as usize] = SubmittedState::default();
                } else {
                    self.hide(kind);
                }
                return;
            }
            self.hide(kind);
            self.destroy(kind);
        }

        fn handle(&self, kind: OverlayKind) -> Option<OverlayHandle> {
            match kind {
                OverlayKind::Headset => self.headset,
                OverlayKind::Wrist => self.wrist,
                OverlayKind::WristMenu => self.wrist_menu,
                OverlayKind::WristMenuPanel => self.wrist_menu_panel,
                OverlayKind::EditToolbar => self.edit_toolbar,
                OverlayKind::OcrWrist => self.ocr_wrist,
                OverlayKind::PlayerAudio => self.player_audio,
                OverlayKind::Dashboard => self.dashboard.main(),
                #[cfg(windows)]
                OverlayKind::OcrProgress => self.ocr_progress,
                #[cfg(windows)]
                OverlayKind::OcrFrame => self.ocr_frame,
                #[cfg(windows)]
                OverlayKind::OcrResult => None,
                #[cfg(not(windows))]
                OverlayKind::OcrProgress | OverlayKind::OcrFrame | OverlayKind::OcrResult => None,
            }
        }

        fn state(&self, kind: OverlayKind) -> &SubmittedState {
            &self.states[kind as usize]
        }

        fn state_mut(&mut self, kind: OverlayKind) -> &mut SubmittedState {
            &mut self.states[kind as usize]
        }

        fn destroy(&mut self, kind: OverlayKind) {
            // Keep the original handle and Capture when detaching fails.
            if self.clear_surface_texture(kind).is_err() {
                return;
            }
            let handle = match kind {
                OverlayKind::Headset => self.headset.take(),
                OverlayKind::Wrist => self.wrist.take(),
                OverlayKind::WristMenu => self.wrist_menu.take(),
                OverlayKind::WristMenuPanel => self.wrist_menu_panel.take(),
                OverlayKind::EditToolbar => self.edit_toolbar.take(),
                OverlayKind::OcrWrist => {
                    self.ocr_wrist_device = None;
                    self.ocr_wrist.take()
                }
                OverlayKind::PlayerAudio => self.player_audio.take(),
                OverlayKind::Dashboard => {
                    self.dashboard.destroy(unsafe { &*self.raw_overlay });
                    None
                }
                #[cfg(windows)]
                OverlayKind::OcrFrame => self.ocr_frame.take(),
                #[cfg(windows)]
                OverlayKind::OcrProgress => self.ocr_progress.take(),
                #[cfg(windows)]
                OverlayKind::OcrResult => None,
                #[cfg(not(windows))]
                OverlayKind::OcrFrame | OverlayKind::OcrProgress | OverlayKind::OcrResult => None,
            };
            if let Some(handle) = handle {
                unsafe {
                    let table = &*self.raw_overlay;
                    if let Some(clear) = table.ClearOverlayTexture {
                        let _ = clear(handle.0);
                    }
                    if let Some(destroy) = table.DestroyOverlay {
                        let _ = destroy(handle.0);
                    }
                }
            }
            *self.state_mut(kind) = SubmittedState::default();
        }
    }

    impl Drop for VrBackend {
        fn drop(&mut self) {
            #[cfg(windows)]
            self.capture_resources.reset();
            self.hide_all();
            self.destroy(OverlayKind::Headset);
            self.destroy(OverlayKind::Wrist);
            self.destroy(OverlayKind::WristMenu);
            self.destroy(OverlayKind::WristMenuPanel);
            self.destroy(OverlayKind::EditToolbar);
            self.destroy(OverlayKind::OcrWrist);
            self.destroy(OverlayKind::OcrProgress);
            self.destroy(OverlayKind::PlayerAudio);
            self.destroy(OverlayKind::OcrFrame);
            #[cfg(windows)]
            self.clear_ocr_results();
            self.destroy(OverlayKind::Dashboard);
            self.cursor.destroy(unsafe { &*self.raw_overlay });
            // Detach while graphics resources are still alive; keep the desktop process running.
            unsafe { self.context.shutdown() };
        }
    }

    fn poll_runtime_events(system: &openvr_sys::VR_IVRSystem_FnTable) -> (bool, bool, bool) {
        let mut reset = false;
        let mut devices_changed = false;
        let Some(poll) = system.PollNextEvent else {
            return (false, reset, devices_changed);
        };
        loop {
            let mut event = openvr_sys::VREvent_t::default();
            if !unsafe { poll(&mut event, std::mem::size_of_val(&event) as u32) } {
                return (false, reset, devices_changed);
            }
            let event_type = event.eventType;
            reset |= event_type == event_u32(openvr_sys::EVREventType_VREvent_SeatedZeroPoseReset)
                || event_type
                    == event_u32(openvr_sys::EVREventType_VREvent_ChaperoneUniverseHasChanged)
                || event_type
                    == event_u32(openvr_sys::EVREventType_VREvent_ChaperoneDataHasChanged);
            devices_changed |= event_type
                == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceActivated)
                || event_type
                    == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceDeactivated)
                || event_type == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceUpdated)
                || event_type
                    == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceRoleChanged);
            if event_type == event_u32(openvr_sys::EVREventType_VREvent_Quit) {
                if let Some(ack) = system.AcknowledgeQuit_Exiting {
                    unsafe { ack() };
                }
                return (true, reset, devices_changed);
            }
        }
    }

    #[cfg(windows)]
    fn create_texture_device(adapter_index: Result<u32, String>) -> Option<Device> {
        let adapter_index = match adapter_index {
            Ok(index) => index,
            Err(error) => {
                tracing::warn!(error, "Unable to select SteamVR GPU for OCR capture");
                return None;
            }
        };

        match Device::create(adapter_index) {
            Ok(device) => {
                tracing::info!(adapter_index, "OCR capture D3D11 device initialized");
                Some(device)
            }
            Err(error) => {
                tracing::warn!(error, adapter_index, "D3D11 OCR capture unavailable");
                None
            }
        }
    }

    fn check_wrist_input(error: openvr_sys::EVROverlayError) -> Result<(), String> {
        if error == openvr_sys::EVROverlayError_VROverlayError_None {
            Ok(())
        } else {
            Err(format!(
                "Configure OCR wrist input failed with code {error}"
            ))
        }
    }

    fn configure_ocr_wrist_input(
        api: &openvr_sys::VR_IVROverlay_FnTable,
        handle: OverlayHandle,
    ) -> Result<(), String> {
        unsafe {
            check_wrist_input(api
                .SetOverlayInputMethod
                .ok_or("SteamVR OCR wrist input mode unavailable")?(
                handle.0,
                openvr_sys::VROverlayInputMethod_None,
            ))?;
            check_wrist_input(api
                .SetOverlayFlag
                .ok_or("SteamVR OCR wrist flags unavailable")?(
                handle.0,
                openvr_sys::VROverlayFlags_MakeOverlaysInteractiveIfVisible,
                false,
            ))
        }
    }

    fn wrist_ray_hit(
        overlay: &openvr_sys::VR_IVROverlay_FnTable,
        handle: OverlayHandle,
        origin: i32,
        matrix: [[f32; 4]; 3],
        texture_size: (u32, u32),
    ) -> Option<RayHit> {
        let intersection = overlay.ComputeOverlayIntersection?;
        let mut ray = openvr_sys::VROverlayIntersectionParams_t {
            vSource: openvr_sys::HmdVector3_t {
                v: std::array::from_fn(|i| matrix[i][3]),
            },
            vDirection: openvr_sys::HmdVector3_t {
                v: std::array::from_fn(|i| -matrix[i][2]),
            },
            eOrigin: origin as _,
        };
        let mut hit: openvr_sys::VROverlayIntersectionResults_t = unsafe { std::mem::zeroed() };
        let found = unsafe { intersection(handle.0, &mut ray, &mut hit) };
        if !found
            || !hit.fDistance.is_finite()
            || hit.fDistance < 0.
            || !hit.vPoint.v.iter().all(|v| v.is_finite())
        {
            return None;
        }
        let mut panel = openvr_sys::HmdMatrix34_t { m: [[0.; 4]; 3] };
        let mut width = 0.;
        unsafe {
            check_wrist_input(overlay.GetTransformForOverlayCoordinates?(
                handle.0,
                origin as _,
                openvr_sys::HmdVector2_t { v: [0.5, 0.5] },
                &mut panel,
            ))
            .ok()?;
            check_wrist_input(overlay.GetOverlayWidthInMeters?(handle.0, &mut width)).ok()?;
        }
        if !width.is_finite() || width <= 0. || texture_size.0 == 0 || texture_size.1 == 0 {
            return None;
        }
        // OpenVR's input UVs can use a different aspect ratio from the visible texture.
        let local: [f32; 2] = std::array::from_fn(|axis| {
            (0..3)
                .map(|i| (hit.vPoint.v[i] - panel.m[i][3]) * panel.m[i][axis])
                .sum()
        });
        let height = width * texture_size.1 as f32 / texture_size.0 as f32;
        let point = [0.5 + local[0] / width, 0.5 - local[1] / height];
        point
            .iter()
            .all(|v| v.is_finite() && (0. ..=1.).contains(v))
            .then_some(RayHit {
                point,
                position: hit.vPoint.v,
                distance: hit.fDistance,
                panel: panel.m,
                panel_width: width,
            })
    }

    #[cfg(windows)]
    fn dxgi_adapter_index_from(
        raw_system: *const openvr_sys::VR_IVRSystem_FnTable,
    ) -> Result<u32, String> {
        let mut adapter_index = -1;
        unsafe {
            (&*raw_system)
                .GetDXGIOutputInfo
                .ok_or_else(|| "OpenVR GetDXGIOutputInfo is unavailable".to_string())?(
                &mut adapter_index,
            );
        }
        u32::try_from(adapter_index)
            .map_err(|_| "OpenVR did not provide a DXGI adapter".to_string())
    }

    #[cfg(all(test, windows))]
    fn submit_shared_texture(
        raw_overlay: *const openvr_sys::VR_IVROverlay_FnTable,
        handle: OverlayHandle,
        shared_handle: *mut std::ffi::c_void,
    ) -> Result<(), String> {
        let mut premultiplied = false;
        submit_shared_texture_checked(raw_overlay, handle, shared_handle, &mut premultiplied)
    }

    #[cfg(windows)]
    fn submit_shared_texture_checked(
        raw_overlay: *const openvr_sys::VR_IVROverlay_FnTable,
        handle: OverlayHandle,
        shared_handle: *mut std::ffi::c_void,
        premultiplied: &mut bool,
    ) -> Result<(), String> {
        let api = unsafe { &*raw_overlay };
        if !*premultiplied {
            let error = unsafe {
                api.SetOverlayFlag
                    .ok_or("OpenVR overlay alpha mode is unavailable")?(
                    handle.0,
                    openvr_sys::VROverlayFlags_IsPremultiplied,
                    true,
                )
            };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Set overlay alpha mode failed with code {error}"));
            }
            *premultiplied = true;
        }
        let mut texture = openvr_sys::Texture_t {
            handle: shared_handle,
            eType: openvr_sys::ETextureType_TextureType_DXGISharedHandle,
            eColorSpace: openvr_sys::EColorSpace_ColorSpace_Auto,
        };
        let error = unsafe {
            api.SetOverlayTexture
                .ok_or_else(|| "OpenVR SetOverlayTexture is unavailable".to_string())?(
                handle.0,
                &mut texture,
            )
        };
        if error == openvr_sys::EVROverlayError_VROverlayError_None {
            Ok(())
        } else {
            Err(format!("SetOverlayTexture failed with code {error}"))
        }
    }

    fn controller_role(config: &VrOverlayWristConfig) -> (String, TrackedControllerRole) {
        let role = if config.hand == "dominant" {
            config.dominant_hand.as_str()
        } else {
            config.hand.as_str()
        };
        match role {
            "right" => ("right".into(), TrackedControllerRole::RightHand),
            _ => ("left".into(), TrackedControllerRole::LeftHand),
        }
    }

    fn load_raw_interface(version: &[u8], name: &str) -> Result<isize, String> {
        let mut interface = Vec::from(b"FnTable:".as_ref());
        interface.extend(version);
        let mut error = openvr_sys::EVRInitError_VRInitError_None;
        let pointer =
            unsafe { openvr_sys::VR_GetGenericInterface(interface.as_ptr().cast(), &mut error) };
        if error != openvr_sys::EVRInitError_VRInitError_None || pointer == 0 {
            return Err(format!(
                "OpenVR raw {name} interface failed with code {error}"
            ));
        }
        Ok(pointer)
    }

    #[cfg(all(test, windows))]
    mod tests {
        use super::Mirror;
        use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

        #[test]
        fn renderer_reset_and_failed_detach_keep_the_submitted_texture_alive() {
            use std::{cell::Cell, rc::Rc};
            thread_local! { static FAIL: Cell<bool> = const { Cell::new(true) }; }
            unsafe extern "C" fn clear(handle: u64) -> i32 {
                assert_eq!(handle, 73);
                if FAIL.get() { 10 } else { 0 }
            }
            struct Texture(Rc<Cell<bool>>);
            impl Drop for Texture {
                fn drop(&mut self) {
                    self.0.set(true);
                }
            }
            let dropped = Rc::new(Cell::new(false));
            let renderer = Rc::new(Texture(dropped.clone()));
            let mut submitted = Some(renderer.clone());
            drop(renderer);
            let mut api: openvr_sys::VR_IVROverlay_FnTable = unsafe { std::mem::zeroed() };
            api.ClearOverlayTexture = Some(clear);
            assert!(
                super::clear_surface_reference(
                    &api,
                    Some(openvr::overlay::OverlayHandle(73)),
                    &mut submitted
                )
                .is_err()
            );
            assert!(!dropped.get());
            assert!(submitted.is_some());
            FAIL.set(false);
            super::clear_surface_reference(
                &api,
                Some(openvr::overlay::OverlayHandle(73)),
                &mut submitted,
            )
            .unwrap();
            assert!(dropped.get());
            assert!(submitted.is_none());
        }

        mod dashboard {
            use super::super::DashboardOverlay;
            use std::cell::{Cell, RefCell};

            thread_local! {
                static CALLS: RefCell<Vec<(&'static str, u64)>> = const { RefCell::new(Vec::new()) };
                static FAIL: Cell<&'static str> = const { Cell::new("") };
            }

            fn call(name: &'static str, handle: u64) -> i32 {
                CALLS.with_borrow_mut(|calls| calls.push((name, handle)));
                if FAIL.get() == name { 10 } else { 0 }
            }

            fn api() -> openvr_sys::VR_IVROverlay_FnTable {
                unsafe extern "C" fn create(
                    key: *mut std::ffi::c_char,
                    name: *mut std::ffi::c_char,
                    main: *mut u64,
                    thumbnail: *mut u64,
                ) -> i32 {
                    assert_eq!(
                        unsafe { std::ffi::CStr::from_ptr(key) }.to_bytes(),
                        b"org.vrcs.dashboard.settings"
                    );
                    assert_eq!(
                        unsafe { std::ffi::CStr::from_ptr(name) }.to_bytes(),
                        b"VRCS"
                    );
                    unsafe {
                        *main = 73;
                        *thumbnail = 74;
                    }
                    call("create", 73)
                }
                unsafe extern "C" fn width(handle: u64, width: f32) -> i32 {
                    assert_eq!(width, 2.25);
                    call("width", handle)
                }
                unsafe extern "C" fn input(handle: u64, method: i32) -> i32 {
                    assert_eq!(method, openvr_sys::VROverlayInputMethod_Mouse);
                    call("input", handle)
                }
                unsafe extern "C" fn scale(
                    handle: u64,
                    scale: *mut openvr_sys::HmdVector2_t,
                ) -> i32 {
                    assert_eq!(unsafe { (*scale).v }, [1440., 900.]);
                    call("scale", handle)
                }
                unsafe extern "C" fn thumbnail(
                    handle: u64,
                    data: *mut std::ffi::c_void,
                    width: u32,
                    height: u32,
                    depth: u32,
                ) -> i32 {
                    assert_eq!((width, height, depth), (256, 256, 4));
                    let pixels =
                        unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 256 * 256 * 4) };
                    let (pixels, remainder) = pixels.as_chunks::<4>();
                    assert!(remainder.is_empty());
                    assert!(pixels.iter().any(|pixel| pixel[3] > 0));
                    assert!(pixels.iter().any(|pixel| pixel[3] == 0));
                    call("thumbnail", handle)
                }
                unsafe extern "C" fn clear(handle: u64) -> i32 {
                    call("clear", handle)
                }
                unsafe extern "C" fn destroy(handle: u64) -> i32 {
                    call("destroy", handle)
                }

                CALLS.with_borrow_mut(Vec::clear);
                FAIL.set("");
                let mut api: openvr_sys::VR_IVROverlay_FnTable = unsafe { std::mem::zeroed() };
                api.CreateDashboardOverlay = Some(create);
                api.SetOverlayWidthInMeters = Some(width);
                api.SetOverlayInputMethod = Some(input);
                api.SetOverlayMouseScale = Some(scale);
                api.SetOverlayRaw = Some(thumbnail);
                api.ClearOverlayTexture = Some(clear);
                api.DestroyOverlay = Some(destroy);
                api
            }

            fn calls() -> Vec<(&'static str, u64)> {
                CALLS.with_borrow_mut(std::mem::take)
            }

            #[test]
            fn registers_static_thumbnail_once_and_keeps_tab_during_surface_recovery() {
                let api = api();
                let mut dashboard = DashboardOverlay::default();
                dashboard.ensure(&api).unwrap();
                dashboard.ensure(&api).unwrap();
                assert_eq!(
                    calls(),
                    [
                        ("create", 73),
                        ("width", 73),
                        ("input", 73),
                        ("scale", 73),
                        ("thumbnail", 74)
                    ]
                );

                super::super::clear_surface_reference(
                    &api,
                    dashboard.main(),
                    &mut dashboard.placeholder,
                )
                .unwrap();
                dashboard.ensure(&api).unwrap();
                assert_eq!(dashboard.main().unwrap().0, 73);
                assert_eq!(calls(), [("clear", 73)]);

                dashboard.destroy(&api);
                assert!(dashboard.main().is_none());
                assert_eq!(
                    calls(),
                    [
                        ("clear", 73),
                        ("destroy", 73),
                        ("clear", 74),
                        ("destroy", 74)
                    ]
                );
                dashboard.destroy(&api);
                assert!(calls().is_empty());
            }

            #[test]
            fn initialization_failures_release_both_handles_and_retry_registration() {
                for step in ["width", "input", "scale", "thumbnail"] {
                    let api = api();
                    let mut dashboard = DashboardOverlay::default();
                    FAIL.set(step);
                    assert!(dashboard.ensure(&api).is_err());
                    assert!(dashboard.main().is_none());
                    assert!(calls().ends_with(&[
                        ("clear", 73),
                        ("destroy", 73),
                        ("clear", 74),
                        ("destroy", 74)
                    ]));

                    FAIL.set("");
                    dashboard.ensure(&api).unwrap();
                    assert_eq!(
                        calls(),
                        [
                            ("create", 73),
                            ("width", 73),
                            ("input", 73),
                            ("scale", 73),
                            ("thumbnail", 74)
                        ]
                    );
                    dashboard.destroy(&api);
                }
            }
        }

        #[test]
        fn shared_textures_configure_alpha_before_submission() {
            use std::cell::Cell;
            thread_local! {
                static ALPHA: Cell<Option<bool>> = const { Cell::new(None) };
                static SUBMITTED: Cell<usize> = const { Cell::new(0) };
            }
            unsafe extern "C" fn flag(handle: u64, flag: i32, enabled: bool) -> i32 {
                assert_eq!(handle, 73);
                assert_eq!(flag, openvr_sys::VROverlayFlags_IsPremultiplied);
                ALPHA.set(Some(enabled));
                0
            }
            unsafe extern "C" fn submit(handle: u64, texture: *mut openvr_sys::Texture_t) -> i32 {
                assert_eq!(handle, 73);
                if ALPHA.get().is_none() {
                    return 10;
                }
                assert_eq!(
                    unsafe { (*texture).eType },
                    openvr_sys::ETextureType_TextureType_DXGISharedHandle
                );
                SUBMITTED.set(SUBMITTED.get() + 1);
                0
            }
            unsafe extern "C" fn rejected(_: u64, _: i32, _: bool) -> i32 {
                10
            }
            let mut api: openvr_sys::VR_IVROverlay_FnTable = unsafe { std::mem::zeroed() };
            api.SetOverlayFlag = Some(flag);
            api.SetOverlayTexture = Some(submit);
            let handle = openvr::overlay::OverlayHandle(73);
            let texture = std::ptr::without_provenance_mut(42);
            ALPHA.set(None);
            super::submit_shared_texture(&api, handle, texture).unwrap();
            assert_eq!(ALPHA.get(), Some(true));
            api.SetOverlayFlag = Some(rejected);
            assert!(super::submit_shared_texture(&api, handle, texture).is_err());
            assert_eq!(SUBMITTED.get(), 1);
        }

        #[test]
        fn quit_is_acknowledged_but_another_process_quitting_is_not() {
            use std::cell::{Cell, RefCell};
            use std::collections::VecDeque;

            thread_local! {
                static EVENTS: RefCell<VecDeque<u32>> = const { RefCell::new(VecDeque::new()) };
                static ACKNOWLEDGED: Cell<usize> = const { Cell::new(0) };
            }
            unsafe extern "C" fn poll(event: *mut openvr_sys::VREvent_t, size: u32) -> bool {
                assert_eq!(size as usize, std::mem::size_of::<openvr_sys::VREvent_t>());
                EVENTS.with_borrow_mut(|events| {
                    let Some(kind) = events.pop_front() else {
                        return false;
                    };
                    unsafe { (*event).eventType = kind };
                    true
                })
            }
            unsafe extern "C" fn acknowledge() {
                ACKNOWLEDGED.set(ACKNOWLEDGED.get() + 1);
            }

            let mut api: openvr_sys::VR_IVRSystem_FnTable = unsafe { std::mem::zeroed() };
            api.PollNextEvent = Some(poll);
            api.AcknowledgeQuit_Exiting = Some(acknowledge);
            EVENTS.with_borrow_mut(|events| {
                events.push_back(openvr_sys::EVREventType_VREvent_ProcessQuit as u32);
            });
            assert!(!super::poll_runtime_events(&api).0);
            assert_eq!(ACKNOWLEDGED.get(), 0);

            EVENTS.with_borrow_mut(|events| {
                events.push_back(openvr_sys::EVREventType_VREvent_TrackedDeviceUpdated as u32);
                events.push_back(openvr_sys::EVREventType_VREvent_Quit as u32);
            });
            assert!(super::poll_runtime_events(&api).0);
            assert_eq!(ACKNOWLEDGED.get(), 1);
            assert!(!super::poll_runtime_events(&api).0);
        }

        #[test]
        fn ordinary_overlay_disables_system_mouse_and_focus() {
            static CONFIGURED: AtomicUsize = AtomicUsize::new(0);
            static METHOD: AtomicI32 = AtomicI32::new(-1);
            static INTERACTIVE: AtomicBool = AtomicBool::new(true);
            unsafe extern "C" fn method(handle: u64, method: i32) -> i32 {
                assert_eq!(handle, 73);
                METHOD.store(method, Ordering::Relaxed);
                CONFIGURED.fetch_or(1, Ordering::Relaxed);
                0
            }
            unsafe extern "C" fn flag(handle: u64, flag: i32, enabled: bool) -> i32 {
                assert_eq!(handle, 73);
                match flag {
                    openvr_sys::VROverlayFlags_MakeOverlaysInteractiveIfVisible => {
                        INTERACTIVE.store(enabled, Ordering::Relaxed);
                        CONFIGURED.fetch_or(2, Ordering::Relaxed);
                    }
                    _ => panic!("unexpected overlay flag"),
                }
                0
            }
            unsafe extern "C" fn rejected(_: u64, _: i32, _: bool) -> i32 {
                10
            }
            let mut api: openvr_sys::VR_IVROverlay_FnTable = unsafe { std::mem::zeroed() };
            api.SetOverlayInputMethod = Some(method);
            api.SetOverlayFlag = Some(flag);
            super::configure_ocr_wrist_input(&api, openvr::overlay::OverlayHandle(73)).unwrap();
            assert_eq!(CONFIGURED.load(Ordering::Relaxed), 3);
            assert!(!INTERACTIVE.load(Ordering::Relaxed));
            assert_eq!(
                METHOD.load(Ordering::Relaxed),
                openvr_sys::VROverlayInputMethod_None
            );
            api.SetOverlayFlag = Some(rejected);
            assert!(
                super::configure_ocr_wrist_input(&api, openvr::overlay::OverlayHandle(73)).is_err()
            );
            api.SetOverlayFlag = None;
            assert!(
                super::configure_ocr_wrist_input(&api, openvr::overlay::OverlayHandle(73)).is_err()
            );
        }

        #[test]
        fn wrist_ray_matches_texture_aspect_and_visible_menu() {
            use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceLayout};
            use std::cell::Cell;
            thread_local! {
                static PANEL: Cell<[[f32; 4]; 3]> = const { Cell::new([[0.; 4]; 3]) };
            }
            unsafe extern "C" fn coordinates(
                _: u64,
                _: i32,
                uv: openvr_sys::HmdVector2_t,
                pose: *mut openvr_sys::HmdMatrix34_t,
            ) -> i32 {
                assert_eq!(uv.v, [0.5, 0.5]);
                unsafe { (*pose).m = PANEL.get() };
                0
            }
            unsafe extern "C" fn width(_: u64, width: *mut f32) -> i32 {
                let (mw, _) = crate::vr_overlay::surface_protocol::SurfaceId::Menu.size();
                unsafe { *width = 0.225 * mw as f32 / 1280.0 };
                0
            }
            unsafe extern "C" fn intersection(
                _: u64,
                ray: *mut openvr_sys::VROverlayIntersectionParams_t,
                hit: *mut openvr_sys::VROverlayIntersectionResults_t,
            ) -> bool {
                let ray = unsafe { &*ray };
                let panel = PANEL.get();
                let dot =
                    |v: [f32; 3], axis: usize| (0..3).map(|i| v[i] * panel[i][axis]).sum::<f32>();
                let offset = std::array::from_fn(|i| panel[i][3] - ray.vSource.v[i]);
                let distance = dot(offset, 2) / dot(ray.vDirection.v, 2);
                let point =
                    std::array::from_fn(|i| ray.vSource.v[i] + distance * ray.vDirection.v[i]);
                let local = std::array::from_fn(|i| point[i] - panel[i][3]);
                // Reproduce SteamVR's square input geometry with default mouse scale.
                let (mw, _) = crate::vr_overlay::surface_protocol::SurfaceId::Menu.size();
                let quad_w = 0.225 * mw as f32 / 1280.0;
                let uv = [0.5 + dot(local, 0) / quad_w, 0.5 + dot(local, 1) / quad_w];
                unsafe {
                    (*hit).vPoint.v = point;
                    (*hit).vUVs.v = uv;
                    (*hit).fDistance = distance;
                }
                distance >= 0. && uv.iter().all(|v| (0. ..=1.).contains(v))
            }
            let mut api: openvr_sys::VR_IVROverlay_FnTable = unsafe { std::mem::zeroed() };
            api.GetTransformForOverlayCoordinates = Some(coordinates);
            api.GetOverlayWidthInMeters = Some(width);
            api.ComputeOverlayIntersection = Some(intersection);
            let (mw, mh) = SurfaceId::Menu.size();
            let (mw_f, mh_f) = (mw as f32, mh as f32);
            let layout: SurfaceLayout = serde_json::from_value(serde_json::json!({
                "key": { "generation": 1, "revision": 1 },
                "regions": [{ "id": 1, "bounds": [314./mw_f, 176./mh_f, 474./mw_f, 336./mh_f], "circle": true, "menu": {"control": {"set_headset_enabled": true}} }],
                "menu_bounds": [16./mw_f, 136./mh_f, (mw_f - 16.)/mw_f, 376./mh_f],
                "page_count": 1
            })).unwrap();
            layout.validate(SurfaceId::Menu).unwrap();
            let quad_w = 0.225 * mw_f / 1280.0;
            let quad_h = 0.225 * mh_f / 1280.0;
            for panel in [
                super::transform::matrix(0., 0., 0., [1., 2., 3.]),
                super::transform::matrix(-90., 0., 0., [1., 2., 3.]),
                super::transform::matrix(-35., 25., -10., [1., 2., 3.]),
            ] {
                PANEL.set(panel);
                for (x, y, visible, button) in [
                    (394., -64., false, None),
                    (394., 4., false, None),
                    (394., 16., true, None),
                    (394., 128., true, Some(1)),
                    (394., 224., true, None),
                    (394., 252., false, None),
                    (394., 320., false, None),
                    (20., 16., false, None),
                    (32., 128., true, None),
                ] {
                    let expected = [x / mw_f, (y + 128.) / mh_f];
                    let position: [f32; 3] = std::array::from_fn(|i| {
                        panel[i][3]
                            + panel[i][0] * (expected[0] - 0.5) * quad_w
                            + panel[i][1] * (0.5 - expected[1]) * quad_h
                    });
                    let mut ray = panel;
                    for i in 0..3 {
                        ray[i][3] = position[i] + panel[i][2] * 0.2;
                    }
                    let hit = super::wrist_ray_hit(
                        &api,
                        super::OverlayHandle(73),
                        1,
                        ray,
                        SurfaceId::Menu.size(),
                    );
                    if !(0. ..=1.).contains(&expected[1]) {
                        assert!(hit.is_none(), "outside texture: {x}, {y}");
                        continue;
                    }
                    let hit = hit.expect("hit inside the texture");
                    let (uv, point, distance) = (hit.point, hit.position, hit.distance);
                    for i in 0..2 {
                        assert!(
                            (uv[i] - expected[i]).abs() < 0.0001,
                            "pixel {x}, {y}: {uv:?} != {expected:?}"
                        );
                    }
                    for i in 0..3 {
                        assert!((point[i] - position[i]).abs() < 0.00001);
                    }
                    assert!((distance - 0.2).abs() < 0.00001);
                    assert_eq!(layout.pointer_contains(uv), visible, "pixel {x}, {y}");
                    assert_eq!(layout.hit(uv), button, "pixel {x}, {y}");
                }
            }
        }

        #[test]
        fn wrist_ray_uses_the_pointer_pose_and_rejects_misses() {
            use std::cell::Cell;
            thread_local! {
                static HIT: Cell<bool> = const { Cell::new(true) };
                static POSITION: Cell<[f32; 3]> = const { Cell::new([1., 2., 2.25]) };
            }
            unsafe extern "C" fn intersection(
                _: u64,
                ray: *mut openvr_sys::VROverlayIntersectionParams_t,
                hit: *mut openvr_sys::VROverlayIntersectionResults_t,
            ) -> bool {
                let ray = unsafe { &*ray };
                if ray.vSource.v != [1., 2., 3.]
                    || ray.vDirection.v != [0., 0., -1.]
                    || ray.eOrigin != 1
                {
                    return false;
                }
                unsafe {
                    (*hit).vUVs.v = [0.75, 0.25];
                    (*hit).vPoint.v = POSITION.get();
                    (*hit).vNormal.v = [0., 0., 1.];
                    (*hit).fDistance = 0.75;
                }
                HIT.get()
            }
            unsafe extern "C" fn coordinates(
                _: u64,
                _: i32,
                _: openvr_sys::HmdVector2_t,
                pose: *mut openvr_sys::HmdMatrix34_t,
            ) -> i32 {
                unsafe { (*pose).m = super::transform::matrix(0., 0., 0., [0.75, 2.25, 2.25]) };
                0
            }
            unsafe extern "C" fn width(_: u64, width: *mut f32) -> i32 {
                unsafe { *width = 1. };
                0
            }
            let mut overlay: openvr_sys::VR_IVROverlay_FnTable = unsafe { std::mem::zeroed() };
            overlay.ComputeOverlayIntersection = Some(intersection);
            overlay.GetTransformForOverlayCoordinates = Some(coordinates);
            overlay.GetOverlayWidthInMeters = Some(width);
            let sample = || {
                super::wrist_ray_hit(
                    &overlay,
                    openvr::overlay::OverlayHandle(73),
                    1,
                    super::transform::matrix(0., 0., 0., [1., 2., 3.]),
                    (1024, 1024),
                )
                .map(|hit| (hit.point, hit.position, hit.distance))
            };
            assert_eq!(sample(), Some(([0.75, 0.75], [1., 2., 2.25], 0.75)));
            POSITION.set([f32::NAN, 2., 2.25]);
            assert!(sample().is_none());
            POSITION.set([1., 2., 2.25]);
            HIT.set(false);
            assert!(sample().is_none());
        }

        #[test]
        fn mirrors_remain_owned_until_reacquisition_or_shutdown() {
            unsafe extern "C" fn release(view: *mut std::ffi::c_void) {
                let count = unsafe { &*view.cast::<AtomicUsize>() };
                count.fetch_add(1, Ordering::Relaxed);
            }
            let released = AtomicUsize::new(0);
            let mirror = || Mirror {
                view: std::ptr::from_ref(&released).cast_mut().cast(),
                release,
            };
            let mut mirrors = [Some(mirror()), Some(mirror())];
            assert_eq!(released.load(Ordering::Relaxed), 0);
            mirrors[0] = None;
            assert_eq!(released.load(Ordering::Relaxed), 1);
            mirrors[0] = Some(mirror());
            assert_eq!(released.load(Ordering::Relaxed), 1);
            mirrors = [None, None];
            assert_eq!(released.load(Ordering::Relaxed), 3);
            drop(mirrors);
            assert_eq!(released.load(Ordering::Relaxed), 3);
        }

        #[test]
        fn mirror_reuse_acquires_once_and_releases_on_shutdown() {
            let acquired = AtomicUsize::new(0);
            let released = AtomicUsize::new(0);
            unsafe extern "C" fn release(view: *mut std::ffi::c_void) {
                unsafe { &*view.cast::<AtomicUsize>() }.fetch_add(1, Ordering::Relaxed);
            }
            let mut slot = None;
            for _ in 0..3 {
                let view = Mirror::get_or_create(&mut slot, || {
                    acquired.fetch_add(1, Ordering::Relaxed);
                    Ok(Mirror {
                        view: std::ptr::from_ref(&released).cast_mut().cast(),
                        release,
                    })
                })
                .unwrap();
                assert!(!view.is_null());
            }
            assert_eq!(acquired.load(Ordering::Relaxed), 1);
            assert_eq!(released.load(Ordering::Relaxed), 0);
            drop(slot);
            assert_eq!(released.load(Ordering::Relaxed), 1);
        }

        #[test]
        fn failed_capture_discards_mirrors_before_reacquisition() {
            let released = AtomicUsize::new(0);
            unsafe extern "C" fn release(view: *mut std::ffi::c_void) {
                unsafe { &*view.cast::<AtomicUsize>() }.fetch_add(1, Ordering::Relaxed);
            }
            let mirror = || Mirror {
                view: std::ptr::from_ref(&released).cast_mut().cast(),
                release,
            };
            let mut resources = super::CaptureResources::default();
            resources.mirrors[0] = Some(mirror());
            assert!(resources.checked(Ok(())).is_ok());
            assert_eq!(released.load(Ordering::Relaxed), 0);
            assert!(
                resources
                    .checked(Err::<(), _>("device removed".into()))
                    .is_err()
            );
            assert_eq!(released.load(Ordering::Relaxed), 1);
            assert!(resources.mirrors.iter().all(Option::is_none));
            Mirror::get_or_create(&mut resources.mirrors[0], || Ok(mirror())).unwrap();
            drop(resources);
            assert_eq!(released.load(Ordering::Relaxed), 2);
        }
    }
}

#[cfg(all(not(windows), not(linux_vr)))]
mod platform {
    use vrcs_core::VrOverlayHeadsetConfig;

    use super::OverlayKind;

    pub struct VrBackend;

    impl VrBackend {
        pub fn quit_requested(&mut self) -> bool {
            false
        }

        pub fn runtime_installed() -> bool {
            false
        }
        pub fn hmd_present() -> bool {
            false
        }
        pub fn runtime_path() -> Option<std::path::PathBuf> {
            None
        }
        pub fn connect() -> Result<Self, String> {
            Err("VR Overlay is not available on this platform".into())
        }
        pub fn ensure_headset(
            &mut self,
            _: &VrOverlayHeadsetConfig,
            _: Option<([[f32; 4]; 3], i32)>,
        ) -> Result<(), String> {
            Err("VR Overlay is not available on this platform".into())
        }
        pub fn hide(&mut self, _: OverlayKind) {}
        #[cfg(any(windows, linux_vr))]
        pub fn close_dashboard(&mut self) {}
        pub fn hide_all(&mut self) {}
        pub fn reset(&mut self, _: OverlayKind) {}
    }
}

pub use platform::VrBackend;

#[cfg(all(linux_vr, target_arch = "x86_64"))]
use crate::vr_overlay::openxr::OpenXrBackend;
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::pose::{DeviceId, PointerId, PointerInput, Pose, SpaceId, TrackedPose};

/// The closed backend boundary used by the worker and shared VR modules.
///
/// One backend is active per process; shared code never sees native handles.
#[cfg(any(windows, linux_vr))]
type TrackingResult = Result<(Pose, u32, SpaceId), String>;

pub struct Backend {
    inner: Inner,
    #[cfg(any(windows, linux_vr))]
    tracking_cache: std::cell::RefCell<Option<TrackingResult>>,
    #[cfg(any(windows, linux_vr))]
    dashboard_visible_cache: std::cell::Cell<Option<bool>>,
}

enum Inner {
    Vr(Box<VrBackend>),
    #[cfg(all(linux_vr, target_arch = "x86_64"))]
    Xr(Box<OpenXrBackend>),
}

macro_rules! backend_mut {
    ($self:ident, $method:ident($($arg:expr),*)) => {
        match &mut $self.inner {
            Inner::Vr(vr) => vr.$method($($arg),*),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.$method($($arg),*),
        }
    };
}

#[cfg(any(windows, linux_vr))]
macro_rules! backend_ref {
    ($self:ident, $method:ident($($arg:expr),*)) => {
        match &$self.inner {
            Inner::Vr(vr) => vr.$method($($arg),*),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.$method($($arg),*),
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum BackendKind {
    #[serde(rename = "openvr")]
    OpenVr,
    #[serde(rename = "openxr")]
    OpenXr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenXrProbe {
    pub runtime_installed: bool,
    pub hmd_present: bool,
    pub detail: Option<String>,
}

impl Backend {
    fn from_inner(inner: Inner) -> Self {
        Self {
            inner,
            #[cfg(any(windows, linux_vr))]
            tracking_cache: std::cell::RefCell::new(None),
            #[cfg(any(windows, linux_vr))]
            dashboard_visible_cache: std::cell::Cell::new(None),
        }
    }

    #[cfg(any(windows, linux_vr))]
    pub fn clear_tick_cache(&self) {
        *self.tracking_cache.borrow_mut() = None;
        self.dashboard_visible_cache.set(None);
    }

    pub fn kind(&self) -> BackendKind {
        match self.inner {
            Inner::Vr(_) => BackendKind::OpenVr,
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(_) => BackendKind::OpenXr,
        }
    }

    #[cfg(all(test, any(windows, linux_vr)))]
    fn choose_kind(preference: &str, openxr_available: bool) -> Result<BackendKind, String> {
        match preference {
            "openxr" => Ok(BackendKind::OpenXr),
            "openvr" => Ok(BackendKind::OpenVr),
            "auto" => Ok(if openxr_available {
                BackendKind::OpenXr
            } else {
                BackendKind::OpenVr
            }),
            other => Err(format!("Unsupported VR Overlay backend: {other}")),
        }
    }

    /// `auto` follows the platform backend; an explicit backend never falls
    /// back to the other implementation.
    pub fn connect(preference: &str) -> Result<Self, String> {
        match preference {
            "openxr" => {
                #[cfg(all(linux_vr, target_arch = "x86_64"))]
                {
                    Ok(Self::from_inner(Inner::Xr(Box::new(
                        OpenXrBackend::connect()?,
                    ))))
                }
                #[cfg(not(all(linux_vr, target_arch = "x86_64")))]
                {
                    Err("vr.openxr_backend_unavailable".into())
                }
            }
            "auto" => {
                #[cfg(all(linux_vr, target_arch = "x86_64"))]
                if crate::vr_overlay::xr::probe().is_ok() {
                    return Ok(Self::from_inner(Inner::Xr(Box::new(
                        OpenXrBackend::connect()?,
                    ))));
                }
                Ok(Self::from_inner(Inner::Vr(Box::new(VrBackend::connect()?))))
            }
            "openvr" => Ok(Self::from_inner(Inner::Vr(Box::new(VrBackend::connect()?)))),
            other => Err(format!("Unsupported VR Overlay backend: {other}")),
        }
    }

    pub fn runtime_installed() -> bool {
        VrBackend::runtime_installed()
    }

    pub fn hmd_present() -> bool {
        VrBackend::hmd_present()
    }

    pub fn openvr_runtime_path() -> Option<std::path::PathBuf> {
        VrBackend::runtime_path()
    }

    pub fn openxr_probe() -> OpenXrProbe {
        #[cfg(all(linux_vr, target_arch = "x86_64"))]
        {
            match crate::vr_overlay::xr::probe_status() {
                Ok(status) => OpenXrProbe {
                    runtime_installed: status.runtime_installed,
                    hmd_present: status.hmd_present,
                    detail: None,
                },
                Err(error) => OpenXrProbe {
                    runtime_installed: false,
                    hmd_present: false,
                    detail: Some(error),
                },
            }
        }
        #[cfg(not(all(linux_vr, target_arch = "x86_64")))]
        {
            OpenXrProbe {
                runtime_installed: false,
                hmd_present: false,
                detail: Some("vr.openxr_backend_unavailable".into()),
            }
        }
    }

    pub fn quit_requested(&mut self) -> bool {
        backend_mut!(self, quit_requested())
    }

    pub fn ensure_headset(
        &mut self,
        config: &vrcs_core::VrOverlayHeadsetConfig,
        #[cfg(any(windows, linux_vr))] absolute_override: Option<(Pose, SpaceId)>,
        #[cfg(not(any(windows, linux_vr)))] absolute_override: Option<()>,
    ) -> Result<(), String> {
        #[cfg(any(windows, linux_vr))]
        {
            match &mut self.inner {
                Inner::Vr(vr) => vr.ensure_headset(
                    config,
                    absolute_override.map(|(pose, space)| (pose, space.0 as i32)),
                ),
                #[cfg(all(linux_vr, target_arch = "x86_64"))]
                Inner::Xr(xr) => xr.ensure_headset(config, absolute_override),
            }
        }
        #[cfg(all(not(windows), not(linux_vr)))]
        {
            let _ = absolute_override;
            backend_mut!(self, ensure_headset(config, None))
        }
    }

    pub fn hide(&mut self, kind: OverlayKind) {
        backend_mut!(self, hide(kind));
    }

    #[cfg(any(windows, linux_vr))]
    pub fn close_dashboard(&mut self) {
        self.dashboard_visible_cache.set(None);
        backend_mut!(self, close_dashboard());
    }

    pub fn hide_all(&mut self) {
        backend_mut!(self, hide_all());
    }

    pub fn reset(&mut self, kind: OverlayKind) {
        backend_mut!(self, reset(kind));
    }

    /// Begin one backend frame. OpenVR returns immediately; OpenXR blocks in
    /// `xrWaitFrame`. `false` means the session is not ready for rendering.
    pub fn begin_frame(&mut self) -> Result<bool, String> {
        #[cfg(any(windows, linux_vr))]
        self.clear_tick_cache();
        match &mut self.inner {
            Inner::Vr(_) => Ok(true),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.begin_frame(),
        }
    }

    pub fn end_frame(&mut self) -> Result<bool, String> {
        match &mut self.inner {
            Inner::Vr(_) => Ok(true),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.end_frame(),
        }
    }

    /// OpenXR confirms a frame only after `xrEndFrame`; OpenVR confirms at upload.
    #[cfg(any(windows, linux_vr))]
    pub fn defers_submission(&self) -> bool {
        match self.inner {
            Inner::Vr(_) => false,
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(_) => true,
        }
    }

    /// True when the active backend owns a shared-device `VulkanPainter` (Linux OpenXR).
    #[cfg(all(linux_vr, target_arch = "x86_64"))]
    pub fn uses_shared_vulkan_painter(&self) -> bool {
        matches!(self.inner, Inner::Xr(_))
    }

    /// Syncs dirty glyph atlas regions into the OpenXR shared-device painter.
    #[cfg(all(linux_vr, target_arch = "x86_64"))]
    pub fn sync_vulkan_atlases(&mut self, atlas: &crate::vr_overlay::gpu_ui::text::GlyphAtlas) {
        if let Inner::Xr(xr) = &mut self.inner {
            xr.sync_vulkan_atlases(atlas);
        }
    }
}

#[cfg(any(windows, linux_vr))]
impl Backend {
    #[cfg(windows)]
    pub fn surface_adapter_index(&self) -> Result<u32, String> {
        backend_ref!(self, surface_adapter_index())
    }

    pub fn ensure_wrist(
        &mut self,
        config: &vrcs_core::VrOverlayWristConfig,
    ) -> Result<ControllerBinding, String> {
        backend_mut!(self, ensure_wrist(config))
    }

    pub fn ensure_wrist_menu(
        &mut self,
        config: &vrcs_core::VrOverlayWristMenuConfig,
    ) -> Result<(), String> {
        backend_mut!(self, ensure_wrist_menu(config))
    }

    pub fn ensure_wrist_menu_panel(
        &mut self,
        config: &vrcs_core::VrOverlayWristMenuConfig,
    ) -> Result<(), String> {
        backend_mut!(self, ensure_wrist_menu_panel(config))
    }

    pub fn ensure_edit_toolbar(&mut self, pose: Pose, space: SpaceId) -> Result<(), String> {
        match &mut self.inner {
            Inner::Vr(vr) => vr.ensure_edit_toolbar(pose, space.0 as i32),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.ensure_edit_toolbar(pose, space),
        }
    }

    pub fn ensure_world_wrist(
        &mut self,
        config: &vrcs_core::VrOverlayWristConfig,
        pose: Pose,
        space: SpaceId,
        head_relative: Option<Pose>,
    ) -> Result<(), String> {
        match &mut self.inner {
            Inner::Vr(vr) => vr.ensure_world_wrist(config, pose, space.0 as i32, head_relative),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.ensure_world_wrist(config, pose, space, head_relative),
        }
    }

    pub fn ocr_wrist_on_same_hand(&self, config: &vrcs_core::VrOverlayWristConfig) -> bool {
        backend_ref!(self, ocr_wrist_on_same_hand(config))
    }

    pub fn controller_pose(&self, device: DeviceId) -> Option<TrackedPose> {
        match &self.inner {
            Inner::Vr(vr) => {
                let (pose, origin) = vr.controller_pose(device.0)?;
                Some(TrackedPose {
                    pose,
                    space: SpaceId(origin as u32),
                })
            }
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.controller_pose(device),
        }
    }

    pub fn pointer_pose(&self, pointer: PointerId) -> Option<TrackedPose> {
        match &self.inner {
            Inner::Vr(vr) => {
                let (pose, origin) = vr.controller_pointer_pose(
                    openvr::TrackedDeviceIndex(pointer.device.0),
                    pointer.source,
                )?;
                Some(TrackedPose {
                    pose,
                    space: SpaceId(origin as u32),
                })
            }
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.pointer_pose(pointer),
        }
    }

    pub fn wrist_pose(&self, config: &vrcs_core::VrOverlayWristConfig) -> Option<Pose> {
        backend_ref!(self, wrist_pose(config))
    }

    pub fn wrist_device_and_angle(
        &self,
        config: &vrcs_core::VrOverlayWristConfig,
        head: Option<Pose>,
    ) -> (Option<DeviceId>, Option<f32>) {
        match &self.inner {
            Inner::Vr(vr) => {
                let (device, angle) = vr.wrist_device_and_angle(config, head);
                (device.map(DeviceId), angle)
            }
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.wrist_device_and_angle(config, head),
        }
    }

    pub fn intersect(
        &self,
        kind: OverlayKind,
        device: DeviceId,
        ray: TrackedPose,
    ) -> Option<RayHit> {
        match &self.inner {
            Inner::Vr(vr) => vr.intersect(kind, device.0, (ray.pose, ray.space.0 as i32)),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.intersect(kind, device, ray),
        }
    }

    pub fn cursor_interval(&self) -> std::time::Duration {
        backend_ref!(self, cursor_interval())
    }

    pub fn update_cursor(&mut self, target: Option<CursorTarget>) -> Result<(), String> {
        backend_mut!(self, update_cursor(target))
    }

    pub fn pointer_inputs(&self) -> Vec<PointerInput> {
        match &self.inner {
            Inner::Vr(vr) => vr
                .ui_inputs()
                .into_iter()
                .map(|input| PointerInput {
                    pointer: PointerId::new(DeviceId(input.device), input.source),
                    device: DeviceId(input.device),
                    trigger: input.trigger,
                    grip: input.grip,
                    scroll_y: input.scroll_y,
                })
                .collect(),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.pointer_inputs(),
        }
    }

    pub fn update_ocr_input(&mut self, path: &std::path::Path) -> Result<(), String> {
        backend_mut!(self, update_ocr_input(path))
    }

    #[cfg(windows)]
    pub fn ocr_input(
        &mut self,
        gesture_enabled: bool,
        reading_focus: bool,
        vision_enabled: bool,
    ) -> Result<crate::vr_overlay::ocr_input::InputActions, String> {
        backend_mut!(
            self,
            ocr_input(gesture_enabled, reading_focus, vision_enabled)
        )
    }

    #[cfg(windows)]
    pub fn freeze_ocr_frame(&mut self) {
        backend_mut!(self, freeze_ocr_frame());
    }

    #[cfg(windows)]
    pub fn open_ocr_bindings(&mut self) -> Result<(), String> {
        backend_mut!(self, open_ocr_bindings())
    }

    pub fn ocr_tracking(&self) -> Result<(Pose, u32, SpaceId), String> {
        if let Some(cached) = self.tracking_cache.borrow().as_ref() {
            return cached.clone();
        }
        let res = match &self.inner {
            Inner::Vr(vr) => vr
                .ocr_tracking()
                .map(|(pose, pid, origin)| (pose, pid, SpaceId(origin as u32))),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.ocr_tracking(),
        };
        *self.tracking_cache.borrow_mut() = Some(res.clone());
        res
    }

    pub fn system_dashboard_visible(&mut self) -> bool {
        if let Some(cached) = self.dashboard_visible_cache.get() {
            return cached;
        }
        let visible = backend_mut!(self, system_dashboard_visible());
        self.dashboard_visible_cache.set(Some(visible));
        visible
    }

    pub fn ensure_dashboard(&mut self) -> Result<(), String> {
        backend_mut!(self, ensure_dashboard())
    }

    pub fn show_dashboard_placeholder(&mut self, error: Option<&str>) -> Result<(), String> {
        backend_mut!(self, show_dashboard_placeholder(error))
    }

    pub fn dashboard_visible(&self) -> bool {
        backend_ref!(self, dashboard_visible())
    }

    /// Open or close the application-owned settings quad. OpenVR's dashboard is
    /// owned by SteamVR, so only the OpenXR backend can change it here.
    pub fn toggle_dashboard(&mut self) -> Result<bool, String> {
        self.dashboard_visible_cache.set(None);
        match &mut self.inner {
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.toggle_dashboard(),
            Inner::Vr(_) => Ok(false),
        }
    }

    pub fn poll_dashboard_events(
        &mut self,
    ) -> Result<Vec<crate::vr_overlay::dashboard::DashboardPointerEvent>, String> {
        backend_mut!(self, poll_dashboard_events())
    }

    pub fn visible(&self, kind: OverlayKind) -> bool {
        backend_ref!(self, visible(kind))
    }

    pub fn tracking_reset(&mut self) -> bool {
        backend_mut!(self, tracking_reset())
    }

    pub fn has_surface_texture(&self, kind: OverlayKind) -> bool {
        backend_ref!(self, has_surface_texture(kind))
    }

    pub fn upload_surface(
        &mut self,
        kind: OverlayKind,
        frame: &crate::vr_overlay::surface::frame::Captured,
        capture: std::rc::Rc<std::cell::RefCell<crate::vr_overlay::surface::frame::Capture>>,
    ) -> Result<(), String> {
        backend_mut!(self, upload_surface(kind, frame, capture))
    }

    pub fn clear_surface_texture(&mut self, kind: OverlayKind) -> Result<(), String> {
        backend_mut!(self, clear_surface_texture(kind))
    }

    pub fn set_opacity(&mut self, kind: OverlayKind, opacity: f32) -> Result<(), String> {
        backend_mut!(self, set_opacity(kind, opacity))
    }

    pub fn show(&mut self, kind: OverlayKind) -> Result<(), String> {
        backend_mut!(self, show(kind))
    }

    pub fn ensure_player_audio(&mut self, pose: Pose, space: SpaceId) -> Result<(), String> {
        match &mut self.inner {
            Inner::Vr(vr) => vr.ensure_player_audio(pose, space.0 as i32),
            #[cfg(all(linux_vr, target_arch = "x86_64"))]
            Inner::Xr(xr) => xr.ensure_player_audio(pose, space),
        }
    }
}

#[cfg(windows)]
impl Backend {
    fn vr(&mut self) -> &mut VrBackend {
        match &mut self.inner {
            Inner::Vr(vr) => vr,
        }
    }

    fn vr_ref(&self) -> &VrBackend {
        match &self.inner {
            Inner::Vr(vr) => vr,
        }
    }

    pub fn hide_ocr(&mut self) {
        self.vr().hide_ocr();
    }

    pub fn ocr_view(
        &self,
    ) -> Result<
        (
            [crate::vr_overlay::ocr_capture::EyeCapture; 2],
            u32,
            SpaceId,
        ),
        String,
    > {
        self.vr_ref()
            .ocr_view()
            .map(|(eyes, pid, origin)| (eyes, pid, SpaceId(origin as u32)))
    }

    pub fn cancel_ocr_capture(&mut self) {
        self.vr().cancel_ocr_capture();
    }

    pub fn poll_ocr_capture(
        &mut self,
    ) -> Result<Option<crate::vr_overlay::ocr_capture::StereoCapture>, String> {
        self.vr().poll_ocr_capture()
    }

    pub fn begin_ocr_capture(
        &mut self,
        config: &vrcs_core::VrOcrConfig,
        selection: Option<&crate::vr_overlay::ocr_selection::Selection>,
    ) -> Result<(), String> {
        self.vr().begin_ocr_capture(config, selection)
    }

    pub fn ensure_ocr_progress(&mut self) -> Result<(), String> {
        self.vr().ensure_ocr_progress()
    }

    pub fn ensure_ocr_plane(
        &mut self,
        kind: OverlayKind,
        plane: &crate::vr_overlay::ocr_plane::PlaneOverlay,
        space: SpaceId,
    ) -> Result<(), String> {
        self.vr().ensure_ocr_plane(kind, plane, space.0 as i32)
    }

    pub fn ensure_ocr_result_plane(
        &mut self,
        slot: usize,
        plane: &crate::vr_overlay::ocr_plane::PlaneOverlay,
        space: SpaceId,
    ) -> Result<(), String> {
        self.vr()
            .ensure_ocr_result_plane(slot, plane, space.0 as i32)
    }

    pub fn upload_ocr_result_plane(
        &mut self,
        slot: usize,
        frame: &crate::vr_overlay::surface::frame::Captured,
        capture: std::rc::Rc<std::cell::RefCell<crate::vr_overlay::surface::frame::Capture>>,
    ) -> Result<(), String> {
        self.vr().upload_ocr_result_plane(slot, frame, capture)
    }

    pub fn set_ocr_result_opacity(&mut self, slot: usize, opacity: f32) -> Result<(), String> {
        self.vr().set_ocr_result_opacity(slot, opacity)
    }

    pub fn show_ocr_result_plane(&mut self, slot: usize) -> Result<(), String> {
        self.vr().show_ocr_result_plane(slot)
    }

    pub fn hide_ocr_results_from(&mut self, start_slot: usize) {
        self.vr().hide_ocr_results_from(start_slot);
    }

    pub fn clear_ocr_results(&mut self) {
        self.vr().clear_ocr_results();
    }

    pub fn release_ocr_staging(&mut self) {
        self.vr().release_ocr_staging();
    }

    pub fn any_ocr_result_visible(&self) -> bool {
        self.vr_ref().any_ocr_result_visible()
    }

    pub fn ensure_ocr_wrist(
        &mut self,
        config: &vrcs_core::VrOcrWristConfig,
        interactive: bool,
    ) -> Result<ControllerBinding, String> {
        self.vr().ensure_ocr_wrist(config, interactive)
    }

    pub fn ensure_ocr_wrist_world(
        &mut self,
        origin: SpaceId,
        pose: [[f32; 4]; 3],
        width_m: f32,
        interactive: bool,
    ) -> Result<(), String> {
        self.vr()
            .ensure_ocr_wrist_world(origin.0 as i32, pose, width_m, interactive)
    }
}

#[cfg(any(windows, linux_vr))]
pub fn menu_wrist_config(
    config: &vrcs_core::VrOverlayWristMenuConfig,
) -> vrcs_core::VrOverlayWristConfig {
    let (menu_w, _) = super::surface_protocol::SurfaceId::Menu.size();
    let (pitch_deg, yaw_deg, roll_deg, translation) =
        super::transform::decompose(super::transform::wrist_menu(config));
    vrcs_core::VrOverlayWristConfig {
        hand: config.hand.clone(),
        width_m: config.width_m * (menu_w as f32 / 1280.0),
        offset_x_m: translation[0],
        offset_y_m: translation[1],
        offset_z_m: translation[2],
        pitch_deg,
        yaw_deg,
        roll_deg,
        ..Default::default()
    }
}

#[cfg(any(windows, linux_vr))]
pub fn menu_panel_wrist_config(
    config: &vrcs_core::VrOverlayWristMenuConfig,
) -> vrcs_core::VrOverlayWristConfig {
    let (panel_w, _) = super::surface_protocol::SurfaceId::MenuPanel.size();
    let (pitch_deg, yaw_deg, roll_deg, translation) =
        super::transform::decompose(super::transform::wrist_menu_panel(config));
    vrcs_core::VrOverlayWristConfig {
        hand: config.hand.clone(),
        width_m: config.width_m * (panel_w as f32 / 1280.0),
        offset_x_m: translation[0],
        offset_y_m: translation[1],
        offset_z_m: translation[2],
        pitch_deg,
        yaw_deg,
        roll_deg,
        ..Default::default()
    }
}

#[cfg(all(test, windows))]
#[test]
fn expanded_menu_keeps_quick_buttons_at_the_original_wrist_anchor() {
    let (menu_w, menu_h) = super::surface_protocol::SurfaceId::Menu.size();
    let (panel_w, panel_h) = super::surface_protocol::SurfaceId::MenuPanel.size();
    for hand in ["left", "right"] {
        let cfg = vrcs_core::VrOverlayWristMenuConfig {
            hand: hand.into(),
            ..Default::default()
        };
        let config = menu_wrist_config(&cfg);
        assert_eq!(config.hand, hand);
        assert_eq!(config.pitch_deg, -90.0);
        assert!((config.width_m / menu_w as f32 - 0.18 / 1024.0).abs() < 0.000001);
        // Overlay -Y maps to controller +Z at pitch -90 degrees; capsule center is at y=256 in 384px.
        let height_m = config.width_m * menu_h as f32 / menu_w as f32;
        let capsule_z = config.offset_z_m + (256.0 - 192.0) * height_m / menu_h as f32;
        assert!((capsule_z - 0.18).abs() < 0.000001);
        assert!((config.offset_y_m - 0.06).abs() < 0.000001);

        let panel_cfg = menu_panel_wrist_config(&cfg);
        let panel_height_m = panel_cfg.width_m * panel_h as f32 / panel_w as f32;
        let panel_bottom_z =
            panel_cfg.offset_z_m + (1008.0 - 512.0) * panel_height_m / panel_h as f32;
        let capsule_top_z = config.offset_z_m + (136.0 - 192.0) * height_m / menu_h as f32;
        assert!(((capsule_top_z - panel_bottom_z) - 24.0 * 0.18 / 1024.0).abs() < 0.000001);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Not every platform constructs every overlay kind.
pub enum OverlayKind {
    PlayerAudio,
    Headset,
    Wrist,
    WristMenu,
    WristMenuPanel,
    EditToolbar,
    OcrWrist,
    OcrProgress,
    OcrFrame,
    OcrResult,
    Dashboard,
}

#[cfg(any(windows, linux_vr))]
#[derive(Debug, Clone)]
pub struct ControllerBinding {
    pub role: Option<String>,
    pub available: bool,
}

#[cfg(all(test, any(windows, linux_vr)))]
mod selection_tests {
    use super::{Backend, BackendKind};

    #[test]
    fn backend_status_uses_the_public_name() {
        assert_eq!(
            serde_json::to_value(BackendKind::OpenVr).unwrap(),
            serde_json::json!("openvr")
        );
    }

    #[test]
    fn selection_policy_prefers_openxr_only_when_available() {
        assert_eq!(
            Backend::choose_kind("auto", true).unwrap(),
            BackendKind::OpenXr
        );
        assert_eq!(
            Backend::choose_kind("auto", false).unwrap(),
            BackendKind::OpenVr
        );
        assert_eq!(
            Backend::choose_kind("openvr", true).unwrap(),
            BackendKind::OpenVr
        );
        assert_eq!(
            Backend::choose_kind("openxr", false).unwrap(),
            BackendKind::OpenXr
        );
        assert!(Backend::choose_kind("steamvr", true).is_err());
    }

    #[test]
    fn explicit_backend_names_are_validated_without_falling_back() {
        assert!(Backend::connect("steamvr").is_err());
    }
}
