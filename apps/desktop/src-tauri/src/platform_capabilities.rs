use serde::Serialize;
use tauri::State;
use vrcs_core::platform_capabilities::Capability;

#[derive(Serialize)]
pub(crate) struct PlatformCapabilities {
    os: &'static str,
    arch: &'static str,
    session_type: String,
    screenshot: Capability,
    always_on_top: Capability,
    global_shortcuts: Capability,
    shortcut_bindings: Option<Vec<String>>,
    vr: VrCapabilities,
}

#[derive(Serialize)]
struct VrCapabilities {
    subtitles: Capability,
    controller_input: Capability,
    scene_capture: Capability,
}

pub use crate::display_session::session_type;

#[tauri::command]
pub(crate) async fn platform_capabilities(
    _app: tauri::AppHandle,
    vr: State<'_, crate::vr_overlay::Manager>,
) -> Result<PlatformCapabilities, String> {
    let windows = cfg!(windows);
    let macos = cfg!(target_os = "macos");
    let session_type = session_type();
    let vr_status = vr.status()?;
    let vr_supported = windows || cfg!(linux_vr);
    let vr_unsupported_reason = if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "vr.runtime_arch_unverified"
    } else {
        "platform.vr_unavailable"
    };
    let vr_available = vr_supported && vr_status.runtime_installed && vr_status.hmd_present;
    #[cfg(target_os = "linux")]
    let (screenshot, shortcuts) = tokio::join!(
        crate::desktop_capture::portal::available(),
        crate::desktop_capture::portal_shortcuts::available()
    );
    #[cfg(not(target_os = "linux"))]
    let (screenshot, shortcuts) = (windows || macos, windows || macos);
    // Without a native Wayland toplevel protocol we cannot promise global stacking.
    let topmost = windows || macos || (cfg!(target_os = "linux") && session_type == "x11");
    Ok(PlatformCapabilities {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        session_type,
        screenshot: Capability::runtime(
            cfg!(any(windows, target_os = "linux", target_os = "macos")),
            screenshot,
            "platform.screenshot_unavailable",
        ),
        always_on_top: Capability::runtime(
            topmost,
            topmost,
            "platform.window_stacking_unavailable",
        ),
        global_shortcuts: Capability::runtime(
            cfg!(any(windows, target_os = "linux", target_os = "macos")),
            shortcuts,
            "platform.shortcuts_unavailable",
        ),
        shortcut_bindings: {
            #[cfg(target_os = "linux")]
            {
                use tauri::Manager as _;
                _app.state::<crate::desktop_capture::portal_shortcuts::Manager>()
                    .bindings(&_app)
            }
            #[cfg(not(target_os = "linux"))]
            {
                None
            }
        },
        vr: VrCapabilities {
            subtitles: Capability {
                supported: vr_supported,
                available: vr_available,
                reason_code: (!vr_supported).then_some(vr_unsupported_reason),
            },
            controller_input: Capability {
                supported: vr_supported,
                available: vr_available,
                reason_code: (!vr_supported).then_some(vr_unsupported_reason),
            },
            scene_capture: Capability {
                supported: windows,
                available: windows && vr_available,
                reason_code: (!windows).then_some("vr.scene_capture_unavailable"),
            },
        },
    })
}
