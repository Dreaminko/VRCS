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
    pub fn hide_all(&mut self) {}
    pub fn reset(&mut self, _: OverlayKind) {}
}
