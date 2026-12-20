use std::sync::{Arc, Mutex};
use std::time::Instant;

use vrcs_core::{VrOcrConfig, VrOverlayConfig};

use crate::vr_overlay::backend::{Backend, BackendKind};
use crate::vr_overlay::caption_status::CaptionStatus;
use crate::vr_overlay::control_protocol::ControlHub;
use crate::vr_overlay::dashboard::{DashboardState, DashboardViewModel};
#[cfg(any(windows, linux_vr))]
use crate::vr_overlay::placement::Mode;
use crate::vr_overlay::presentation::{HeadsetPresentation, WristPresentation};
use crate::vr_overlay::process::OpenVrSession;

#[cfg(any(windows, linux_vr))]
pub(super) struct HeadsetPublishCache {
    pub(super) headset_revision: u64,
    pub(super) config_revision: u64,
    pub(super) dashboard_revision: u64,
    pub(super) edit_revision: u64,
    pub(super) edit_active: bool,
    pub(super) sample: bool,
    pub(super) dark: bool,
    pub(super) draft: Option<(String, String)>,
    pub(super) notice: Option<String>,
    pub(super) notice_error: bool,
    pub(super) frame_opacity: Option<f32>,
    pub(super) next_change: Option<Instant>,
}

#[cfg(any(windows, linux_vr))]
pub(super) struct DialoguePublishCache {
    pub(super) wrist_revision: u64,
    pub(super) config_revision: u64,
    pub(super) dashboard_revision: u64,
    pub(super) edit_revision: u64,
    pub(super) edit_active: bool,
    pub(super) controls_version: u64,
    pub(super) sample: bool,
    pub(super) notice: Option<String>,
    pub(super) notice_error: bool,
    pub(super) mode: Mode,
    pub(super) follow_view: bool,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) idle_expires_at: Option<Instant>,
    pub(super) has_frame: bool,
}

#[cfg(any(windows, linux_vr))]
pub(super) struct DashboardRepeat {
    pub(super) region: u8,
    pub(super) command: crate::vr_overlay::dashboard::DashboardCommand,
    pub(super) next_at: Instant,
    pub(super) repeated: bool,
}

pub(super) struct ConnectionState {
    pub(super) selected_backend: Option<BackendKind>,
    pub(super) backend: Option<Backend>,
    pub(super) session: OpenVrSession,
    pub(super) next_reconnect: Instant,
    pub(super) next_probe: Instant,
    pub(super) probe_ready: bool,
    pub(super) probe_incompatibility: Option<String>,
    pub(super) incompatible_openvr: Option<(u32, String)>,
    pub(super) xr_session_ready: bool,
    pub(super) xr_stall_count: u32,
    pub(super) last_connect_error: Option<String>,
}

pub(super) struct DashboardRuntimeState {
    pub(super) view: Option<Arc<DashboardViewModel>>,
    pub(super) state: DashboardState,
    #[cfg(any(windows, linux_vr))]
    pub(super) surface: crate::vr_overlay::surface::SurfaceRenderer,
    #[cfg(any(windows, linux_vr))]
    pub(super) pressed_key: Option<crate::vr_overlay::surface_protocol::SurfaceKey>,
    #[cfg(any(windows, linux_vr))]
    pub(super) repeat: Option<DashboardRepeat>,
    pub(super) retry_at: Option<Instant>,
    pub(super) last_error: Option<String>,
}

pub(super) struct SurfaceRuntimeState {
    #[cfg(any(windows, linux_vr))]
    pub(super) ui: crate::vr_overlay::ui_runtime::UiRuntime,
    #[cfg(any(windows, linux_vr))]
    pub(super) layout_edit: Arc<Mutex<crate::vr_overlay::layout_edit::LayoutEditSession>>,
    #[cfg(any(windows, linux_vr))]
    pub(super) edit_toolbar: crate::vr_overlay::surface::SurfaceRenderer,
    #[cfg(any(windows, linux_vr))]
    pub(super) headset: crate::vr_overlay::surface::SurfaceRenderer,
    #[cfg(any(windows, linux_vr))]
    pub(super) player_audio: crate::vr_overlay::player_audio_ui::Runtime,
    #[cfg(any(windows, linux_vr))]
    pub(super) headset_cache: Option<HeadsetPublishCache>,
    #[cfg(any(windows, linux_vr))]
    pub(super) dialogue_cache: Option<DialoguePublishCache>,
    #[cfg(any(windows, linux_vr))]
    pub(super) dormant: bool,
}

pub(super) struct PresentationState {
    pub(super) caption_status: CaptionStatus,
    pub(super) headset: HeadsetPresentation,
    pub(super) wrist: WristPresentation,
    pub(super) headset_sample: bool,
    pub(super) wrist_sample: bool,
    #[cfg(any(windows, linux_vr))]
    pub(super) dialogue_policy: u64,
    #[cfg(any(windows, linux_vr))]
    pub(super) config_revision: u64,
    #[cfg(any(windows, linux_vr))]
    pub(super) dashboard_caption_revision: u64,
    #[cfg(windows)]
    pub(super) player_progress: Option<crate::vr_overlay::ocr_progress::ProgressView>,
}

pub(super) struct WorkerState {
    pub(super) controls: Arc<Mutex<ControlHub>>,
    pub(super) config: VrOverlayConfig,
    pub(super) ocr_config: VrOcrConfig,
    pub(super) conn: ConnectionState,
    pub(super) dashboard: DashboardRuntimeState,
    pub(super) surfaces: SurfaceRuntimeState,
    pub(super) presentation: PresentationState,
    #[cfg(linux_vr)]
    pub(super) ocr_manifest: Option<std::path::PathBuf>,
    #[cfg(linux_vr)]
    pub(super) last_input_error: Option<String>,
    #[cfg(windows)]
    pub(super) ocr: crate::vr_overlay::ocr_runtime::OcrRuntime,
}

impl WorkerState {
    #[cfg(any(windows, linux_vr))]
    pub(super) fn reset_ui(&mut self) {
        self.surfaces.ui.reset();
        self.surfaces.edit_toolbar.reset();
        self.surfaces.player_audio.reset();
        self.surfaces.dialogue_cache = None;
    }

    pub(super) fn reset_dashboard(&mut self) {
        #[cfg(any(windows, linux_vr))]
        {
            self.dashboard.surface.reset();
            self.dashboard.pressed_key = None;
            self.dashboard.repeat = None;
        }
        self.dashboard.state.clear_pointer();
        self.dashboard.retry_at = None;
        self.dashboard.last_error = None;
    }

    pub(super) fn reset_headset(&mut self) {
        #[cfg(any(windows, linux_vr))]
        {
            self.surfaces.headset.reset();
            self.surfaces.headset_cache = None;
        }
    }
}

#[cfg(any(windows, linux_vr))]
pub(super) fn active_caption_notice(state: &WorkerState, now: Instant) -> (Option<String>, bool) {
    #[cfg(windows)]
    if state.presentation.player_progress.is_some() {
        return (None, false);
    }
    (
        state.presentation.caption_status.text(now),
        state.presentation.caption_status.is_error(now),
    )
}

#[cfg(any(windows, linux_vr))]
pub(super) fn dialogue_retention(
    state: &WorkerState,
) -> crate::vr_overlay::ui_runtime::DialogueRetentionKey {
    crate::vr_overlay::ui_runtime::DialogueRetentionKey {
        content: state.presentation.wrist.retention_revision(),
        policy: state.presentation.dialogue_policy,
    }
}
