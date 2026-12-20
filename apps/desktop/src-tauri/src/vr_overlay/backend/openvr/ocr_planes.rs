use std::{cell::RefCell, rc::Rc};

use openvr::pose::Matrix3x4;
use openvr::tracked_device_index;
use vrcs_core::{VrOcrWristConfig, VrOverlayHeadsetConfig};

use super::overlays::{configure_ocr_wrist_input, submit_shared_texture_checked};
use super::{
    OcrResultSlot, OverlayTransform, SubmittedState, SurfaceCapture, VrBackend,
    clear_surface_reference,
};
use crate::vr_overlay::backend::{ControllerBinding, OverlayKind};
use crate::vr_overlay::transform;

impl VrBackend {
    pub fn hide_ocr(&mut self) {
        self.hide(OverlayKind::OcrFrame);
        self.hide_ocr_results_from(0);
    }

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

    pub fn ensure_ocr_progress(&mut self) -> Result<(), String> {
        if self.ocr_progress.is_none() {
            self.ocr_progress = Some(
                self.overlay
                    .create_overlay("org.vrcs.overlay.ocr.progress\0", "VRCS OCR Progress\0")
                    .map_err(|error| format!("Create OCR progress overlay failed: {error:?}"))?,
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
                .set_transform_tracked_device_relative(handle, tracked_device_index::HMD, &matrix)
                .map_err(|error| format!("Position OCR progress overlay failed: {error:?}"))?;
        }
        Ok(())
    }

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

    pub fn set_ocr_result_opacity(&mut self, slot_idx: usize, opacity: f32) -> Result<(), String> {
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

    pub fn hide_ocr_results_from(&mut self, start_slot: usize) {
        for entry in self.ocr_results.iter_mut().skip(start_slot).flatten() {
            if entry.state.visible && self.overlay.set_visibility(entry.handle, false).is_ok() {
                entry.state.visible = false;
            }
        }
    }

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

    pub fn release_ocr_staging(&mut self) {
        if let Some(device) = &mut self.capture_resources.device {
            device.release_staging();
        }
    }

    pub fn any_ocr_result_visible(&self) -> bool {
        self.ocr_results.iter().flatten().any(|s| s.state.visible)
    }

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
                    handle.0, origin, &mut matrix
                )
            };
            if error != openvr_sys::EVROverlayError_VROverlayError_None {
                return Err(format!("Position OCR world card failed: {error}"));
            }
            self.state_mut(OverlayKind::OcrWrist).transform = Some(target_transform);
        }
        Ok(())
    }
}
