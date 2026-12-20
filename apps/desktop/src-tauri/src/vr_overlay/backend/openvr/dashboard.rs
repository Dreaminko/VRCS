use openvr::overlay::OverlayHandle;

use super::{VrBackend, event_u32};
use crate::vr_overlay::backend::OverlayKind;
use crate::vr_overlay::dashboard::{
    DASHBOARD_HEIGHT, DASHBOARD_WIDTH, DashboardPointerEvent, pointer_from_openvr,
};
use crate::vr_overlay::renderer::dashboard_placeholder;

const DASHBOARD_KEY: &str = "org.vrcs.dashboard.settings\0";
const DASHBOARD_NAME: &str = "VRCS\0";
const DASHBOARD_THUMBNAIL: tauri::image::Image<'_> = tauri::include_image!("icons/128x128@2x.png");

#[allow(clippy::unnecessary_cast)]
const MOUSE_LEFT_BUTTON: u32 = openvr_sys::EVRMouseButton_VRMouseButton_Left as u32;

const VREVENT_MOUSE_MOVE: u32 = event_u32(openvr_sys::EVREventType_VREvent_MouseMove);
const VREVENT_MOUSE_DOWN: u32 = event_u32(openvr_sys::EVREventType_VREvent_MouseButtonDown);
const VREVENT_MOUSE_UP: u32 = event_u32(openvr_sys::EVREventType_VREvent_MouseButtonUp);
const VREVENT_SCROLL_SMOOTH: u32 = event_u32(openvr_sys::EVREventType_VREvent_ScrollSmooth);
const VREVENT_SCROLL_DISCRETE: u32 = event_u32(openvr_sys::EVREventType_VREvent_ScrollDiscrete);
const VREVENT_SHOWN: u32 = event_u32(openvr_sys::EVREventType_VREvent_OverlayShown);
const VREVENT_HIDDEN: u32 = event_u32(openvr_sys::EVREventType_VREvent_OverlayHidden);

#[derive(Default)]
pub(super) struct DashboardOverlay {
    handles: Option<[OverlayHandle; 2]>,
    pub(super) placeholder: Option<String>,
}

impl DashboardOverlay {
    pub(super) fn main(&self) -> Option<OverlayHandle> {
        self.handles.map(|handles| handles[0])
    }

    pub(super) fn ensure(
        &mut self,
        table: &openvr_sys::VR_IVROverlay_FnTable,
    ) -> Result<(), String> {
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
                    .ok_or("SteamVR dashboard width unavailable")?(main, 2.25),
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

    pub(super) fn show_placeholder(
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

    pub(super) fn destroy(&mut self, table: &openvr_sys::VR_IVROverlay_FnTable) {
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

impl VrBackend {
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

    pub fn system_dashboard_visible(&mut self) -> bool {
        self.overlay.is_dashboard_visible()
    }

    pub fn close_dashboard(&mut self) {
        self.hide(OverlayKind::Dashboard);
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
                    (ydelta.is_finite() && ydelta != 0.0).then_some(DashboardPointerEvent::Scroll {
                        delta: (-ydelta * 0.25).clamp(-0.85, 0.85),
                    })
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
}
