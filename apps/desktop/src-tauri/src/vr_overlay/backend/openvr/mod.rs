#[cfg(windows)]
mod capture;
mod dashboard;
#[cfg(windows)]
mod ocr_planes;
mod overlays;
#[cfg(all(test, windows))]
mod tests;

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use openvr::overlay::OverlayHandle;
use openvr::{ApplicationType, Context, Overlay, System, tracked_device_index};

use super::OverlayKind;
use crate::vr_overlay::{cursor, ocr_input};
#[cfg(windows)]
use capture::CaptureResources;
use dashboard::DashboardOverlay;

pub(super) type SurfaceCapture = crate::vr_overlay::surface::frame::Capture;
type TipPoseMap = HashMap<(u32, u64), Option<[[f32; 4]; 3]>>;

#[allow(clippy::unnecessary_cast)]
pub(super) const fn event_u32(value: openvr_sys::EVREventType) -> u32 {
    value as u32
}

#[allow(clippy::unnecessary_cast)]
pub(super) const fn tracking_space_i32(value: openvr_sys::ETrackingUniverseOrigin) -> i32 {
    value as i32
}

pub(super) fn clear_surface_reference<T>(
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum OverlayTransform {
    DeviceRelative(u32, [[f32; 4]; 3]),
    Absolute(i32, [[f32; 4]; 3]),
}

#[derive(Default)]
pub(super) struct SubmittedState {
    pub(super) visible: bool,
    pub(super) opacity: Option<f32>,
    pub(super) width_m: Option<f32>,
    pub(super) premultiplied: bool,
    pub(super) transform: Option<OverlayTransform>,
    #[cfg(windows)]
    pub(super) interactive: Option<bool>,
    #[cfg(windows)]
    pub(super) plane: Option<(crate::vr_overlay::ocr_plane::PlaneOverlay, i32)>,
}

#[cfg(windows)]
pub(super) struct OcrResultSlot {
    pub(super) handle: OverlayHandle,
    pub(super) state: SubmittedState,
    pub(super) capture: Option<Rc<RefCell<SurfaceCapture>>>,
}

pub struct VrBackend {
    pub(super) context: Context,
    pub(super) system: System,
    pub(super) raw_system: *const openvr_sys::VR_IVRSystem_FnTable,
    pub(super) raw_compositor: Option<*const openvr_sys::VR_IVRCompositor_FnTable>,
    pub(super) raw_render_models: Option<*const openvr_sys::VR_IVRRenderModels_FnTable>,
    #[cfg(windows)]
    pub(super) adapter_index: Option<u32>,
    pub(super) tip_cache: RefCell<TipPoseMap>,
    pub(super) overlay: Overlay,
    pub(super) raw_overlay: *const openvr_sys::VR_IVROverlay_FnTable,
    #[cfg(windows)]
    capture_resources: CaptureResources,
    pub(super) headset: Option<OverlayHandle>,
    pub(super) wrist: Option<OverlayHandle>,
    pub(super) wrist_menu: Option<OverlayHandle>,
    pub(super) wrist_menu_panel: Option<OverlayHandle>,
    pub(super) edit_toolbar: Option<OverlayHandle>,
    pub(super) tracking_reset: bool,
    pub(super) ocr_wrist: Option<OverlayHandle>,
    #[cfg(windows)]
    pub(super) ocr_progress: Option<OverlayHandle>,
    pub(super) player_audio: Option<OverlayHandle>,
    pub(super) ocr_wrist_device: Option<u32>,
    #[cfg(windows)]
    pub(super) ocr_frame: Option<OverlayHandle>,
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
        let raw_compositor = load_raw_interface(openvr_sys::IVRCompositor_Version, "compositor")
            .ok()
            .map(|pointer| pointer as *const openvr_sys::VR_IVRCompositor_FnTable);
        let raw_render_models =
            load_raw_interface(openvr_sys::IVRRenderModels_Version, "render models")
                .ok()
                .map(|pointer| pointer as *const openvr_sys::VR_IVRRenderModels_FnTable);
        #[cfg(windows)]
        let adapter_index = overlays::dxgi_adapter_index_from(raw_system).ok();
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

    pub fn tracking_reset(&mut self) -> bool {
        std::mem::take(&mut self.tracking_reset)
    }

    pub fn visible(&self, kind: OverlayKind) -> bool {
        self.state(kind).visible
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
        if self.cursor.target.is_some() && self.cursor.target == self.handle(kind).map(|h| h.0) {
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

    pub(super) fn handle(&self, kind: OverlayKind) -> Option<OverlayHandle> {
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

    pub(super) fn state(&self, kind: OverlayKind) -> &SubmittedState {
        &self.states[kind as usize]
    }

    pub(super) fn state_mut(&mut self, kind: OverlayKind) -> &mut SubmittedState {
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

pub(super) fn poll_runtime_events(system: &openvr_sys::VR_IVRSystem_FnTable) -> (bool, bool, bool) {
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
            || event_type == event_u32(openvr_sys::EVREventType_VREvent_ChaperoneDataHasChanged);
        devices_changed |= event_type
            == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceActivated)
            || event_type == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceDeactivated)
            || event_type == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceUpdated)
            || event_type == event_u32(openvr_sys::EVREventType_VREvent_TrackedDeviceRoleChanged);
        if event_type == event_u32(openvr_sys::EVREventType_VREvent_Quit) {
            if let Some(ack) = system.AcknowledgeQuit_Exiting {
                unsafe { ack() };
            }
            return (true, reset, devices_changed);
        }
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
