use std::{cell::RefCell, rc::Rc};

use openvr::overlay::OverlayHandle;
use openvr::pose::Matrix3x4;
use openvr::{TrackedControllerRole, tracked_device_index};
use vrcs_core::{VrOverlayHeadsetConfig, VrOverlayWristConfig};

use super::{
    OverlayTransform, SurfaceCapture, VrBackend, clear_surface_reference, tracking_space_i32,
};
use crate::vr_overlay::backend::{
    ControllerBinding, CursorTarget, OverlayKind, RayHit, menu_panel_wrist_config,
    menu_wrist_config,
};
#[cfg(windows)]
use crate::vr_overlay::d3d11_texture::Device;
use crate::vr_overlay::surface_protocol::SurfaceId;
use crate::vr_overlay::{ocr_input, transform};

const HEADSET_KEY: &str = "org.vrcs.overlay.headset\0";
const HEADSET_NAME: &str = "VRCS Headset Subtitles\0";
const WRIST_KEY: &str = "org.vrcs.overlay.wrist\0";
const WRIST_NAME: &str = "VRCS Wrist Subtitles\0";

impl VrBackend {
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
                        handle.0, origin as _, &mut matrix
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

    pub fn ensure_edit_toolbar(&mut self, pose: [[f32; 4]; 3], origin: i32) -> Result<(), String> {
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

    pub fn ensure_player_audio(&mut self, pose: [[f32; 4]; 3], origin: i32) -> Result<(), String> {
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

    pub fn ensure_wrist(
        &mut self,
        config: &VrOverlayWristConfig,
    ) -> Result<ControllerBinding, String> {
        self.ensure_controller_overlay(OverlayKind::Wrist, config, transform::wrist(config))
    }

    pub fn ocr_wrist_on_same_hand(&self, config: &VrOverlayWristConfig) -> bool {
        self.system
            .tracked_device_index_for_controller_role(controller_role(config).1)
            .is_some_and(|device| Some(device.0) == self.ocr_wrist_device)
    }

    pub(super) fn ensure_controller_overlay(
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
                &menu_wrist_config(config),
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
                &menu_panel_wrist_config(config),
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
}

#[cfg(windows)]
pub(super) fn create_texture_device(adapter_index: Result<u32, String>) -> Option<Device> {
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

pub(super) fn check_wrist_input(error: openvr_sys::EVROverlayError) -> Result<(), String> {
    if error == openvr_sys::EVROverlayError_VROverlayError_None {
        Ok(())
    } else {
        Err(format!(
            "Configure OCR wrist input failed with code {error}"
        ))
    }
}

pub(super) fn configure_ocr_wrist_input(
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

pub(super) fn wrist_ray_hit(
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
pub(super) fn dxgi_adapter_index_from(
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
    u32::try_from(adapter_index).map_err(|_| "OpenVR did not provide a DXGI adapter".to_string())
}

#[cfg(all(test, windows))]
pub(super) fn submit_shared_texture(
    raw_overlay: *const openvr_sys::VR_IVROverlay_FnTable,
    handle: OverlayHandle,
    shared_handle: *mut std::ffi::c_void,
) -> Result<(), String> {
    let mut premultiplied = false;
    submit_shared_texture_checked(raw_overlay, handle, shared_handle, &mut premultiplied)
}

#[cfg(windows)]
pub(super) fn submit_shared_texture_checked(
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
