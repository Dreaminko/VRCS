use super::{BackendKind, OpenXrProbe, OverlayKind, VrBackend};
#[cfg(any(windows, linux_vr))]
use super::{ControllerBinding, CursorTarget, RayHit};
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
