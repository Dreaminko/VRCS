use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use super::capture::{CaptureResources, Mirror};
use super::dashboard::DashboardOverlay;
use super::overlays::{configure_ocr_wrist_input, submit_shared_texture, wrist_ray_hit};
use super::{clear_surface_reference, poll_runtime_events};
use crate::vr_overlay::transform;
use openvr::overlay::OverlayHandle;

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
    assert!(clear_surface_reference(&api, Some(OverlayHandle(73)), &mut submitted).is_err());
    assert!(!dropped.get());
    assert!(submitted.is_some());
    FAIL.set(false);
    clear_surface_reference(&api, Some(OverlayHandle(73)), &mut submitted).unwrap();
    assert!(dropped.get());
    assert!(submitted.is_none());
}

mod dashboard {
    use super::{DashboardOverlay, clear_surface_reference};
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
        unsafe extern "C" fn scale(handle: u64, scale: *mut openvr_sys::HmdVector2_t) -> i32 {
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
            let pixels = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 256 * 256 * 4) };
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

        clear_surface_reference(&api, dashboard.main(), &mut dashboard.placeholder).unwrap();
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
    let handle = OverlayHandle(73);
    let texture = std::ptr::without_provenance_mut(42);
    ALPHA.set(None);
    submit_shared_texture(&api, handle, texture).unwrap();
    assert_eq!(ALPHA.get(), Some(true));
    api.SetOverlayFlag = Some(rejected);
    assert!(submit_shared_texture(&api, handle, texture).is_err());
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
    assert!(!poll_runtime_events(&api).0);
    assert_eq!(ACKNOWLEDGED.get(), 0);

    EVENTS.with_borrow_mut(|events| {
        events.push_back(openvr_sys::EVREventType_VREvent_TrackedDeviceUpdated as u32);
        events.push_back(openvr_sys::EVREventType_VREvent_Quit as u32);
    });
    assert!(poll_runtime_events(&api).0);
    assert_eq!(ACKNOWLEDGED.get(), 1);
    assert!(!poll_runtime_events(&api).0);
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
    configure_ocr_wrist_input(&api, OverlayHandle(73)).unwrap();
    assert_eq!(CONFIGURED.load(Ordering::Relaxed), 3);
    assert!(!INTERACTIVE.load(Ordering::Relaxed));
    assert_eq!(
        METHOD.load(Ordering::Relaxed),
        openvr_sys::VROverlayInputMethod_None
    );
    api.SetOverlayFlag = Some(rejected);
    assert!(configure_ocr_wrist_input(&api, OverlayHandle(73)).is_err());
    api.SetOverlayFlag = None;
    assert!(configure_ocr_wrist_input(&api, OverlayHandle(73)).is_err());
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
        let dot = |v: [f32; 3], axis: usize| (0..3).map(|i| v[i] * panel[i][axis]).sum::<f32>();
        let offset = std::array::from_fn(|i| panel[i][3] - ray.vSource.v[i]);
        let distance = dot(offset, 2) / dot(ray.vDirection.v, 2);
        let point = std::array::from_fn(|i| ray.vSource.v[i] + distance * ray.vDirection.v[i]);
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
    let layout = SurfaceLayout {
        key: crate::vr_overlay::surface_protocol::SurfaceKey { revision: 1 },
        regions: vec![crate::vr_overlay::surface_protocol::Region {
            id: 1,
            bounds: [314. / mw_f, 176. / mh_f, 474. / mw_f, 336. / mh_f],
            circle: true,
            dashboard: None,
            menu: Some(crate::vr_overlay::wrist_menu::Command::Control(
                crate::vr_overlay::control_protocol::ControlAction::SetHeadsetEnabled(true),
            )),
        }],
        menu_bounds: Some([16. / mw_f, 136. / mh_f, (mw_f - 16.) / mw_f, 376. / mh_f]),
        panels: Vec::new(),
        page_count: 1,
        unplaced: Vec::new(),
    };
    layout.validate(SurfaceId::Menu).unwrap();
    let quad_w = 0.225 * mw_f / 1280.0;
    let quad_h = 0.225 * mh_f / 1280.0;
    for panel in [
        transform::matrix(0., 0., 0., [1., 2., 3.]),
        transform::matrix(-90., 0., 0., [1., 2., 3.]),
        transform::matrix(-35., 25., -10., [1., 2., 3.]),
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
            let hit = wrist_ray_hit(&api, OverlayHandle(73), 1, ray, SurfaceId::Menu.size());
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
        if ray.vSource.v != [1., 2., 3.] || ray.vDirection.v != [0., 0., -1.] || ray.eOrigin != 1 {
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
        unsafe { (*pose).m = transform::matrix(0., 0., 0., [0.75, 2.25, 2.25]) };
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
        wrist_ray_hit(
            &overlay,
            OverlayHandle(73),
            1,
            transform::matrix(0., 0., 0., [1., 2., 3.]),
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
    let mut resources = CaptureResources::default();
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
