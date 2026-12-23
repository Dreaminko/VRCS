mod dispatch;
#[cfg(any(windows, linux_vr))]
mod openvr;
#[cfg(all(linux_vr, target_arch = "x86_64"))]
mod openxr;
#[cfg(all(not(windows), not(linux_vr)))]
mod stub;
mod types;

pub use dispatch::Backend;
#[cfg(any(windows, linux_vr))]
pub use openvr::VrBackend;
#[cfg(all(not(windows), not(linux_vr)))]
pub use stub::VrBackend;
pub use types::{BackendKind, OpenXrProbe, OverlayKind};
#[cfg(any(windows, linux_vr))]
pub use types::{
    ControllerBinding, CursorTarget, RayHit, menu_panel_wrist_config, menu_wrist_config,
};
