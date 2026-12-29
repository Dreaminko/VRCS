use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vrcs_core::VrOverlayConfig;

use super::pointer::{nearest_pointer, scroll_delta};
use super::state::Pointer;
use super::{DialogueRetentionKey, UiRuntime};
use crate::vr_overlay::bridge::BridgeCoordinator;
use crate::vr_overlay::interaction::{Key, Surface};
use crate::vr_overlay::placement::Mode;
use crate::vr_overlay::pose::SpaceId;
use crate::vr_overlay::surface_protocol::{self, SurfaceId, SurfaceLayout};
use crate::vr_overlay::wrist_menu;

#[test]
fn dialogue_input_survives_content_updates_but_not_policy_or_visibility_changes() {
    let mut ui = UiRuntime::new(Arc::new(Mutex::new(BridgeCoordinator::default())));
    let now = Instant::now();
    let key = DialogueRetentionKey {
        content: 1,
        policy: 1,
    };
    ui.dialogue.visible = true;
    ui.dialogue.retention = Some(key);
    ui.dialogue.fade.advance(true, true, now);
    assert!(!ui.dialogue_input_allowed(key));
    ui.dialogue
        .fade
        .advance(true, true, now + Duration::from_millis(160));
    assert!(ui.dialogue_input_allowed(DialogueRetentionKey { content: 2, ..key }));
    assert!(!ui.dialogue_input_allowed(DialogueRetentionKey { policy: 2, ..key }));
    ui.dialogue.visible = false;
    assert!(!ui.dialogue_input_allowed(key));
    ui.reset_dialogue_visibility();
    assert!(!ui.fast_tick());
}

#[test]
fn menu_pointer_covers_visible_capsule() {
    let key = Key {
        surface: Surface::Menu,
        generation: (1 << 32) | 1,
        revision: 2,
    };
    let mut layout = SurfaceLayout {
        key: surface_protocol::SurfaceKey { revision: 7 },
        regions: vec![surface_protocol::Region {
            id: 0,
            bounds: [
                0.5 - 80. / 1920.,
                176. / 384.,
                0.5 + 80. / 1920.,
                336. / 384.,
            ],
            circle: true,
            dashboard: None,
            menu: Some(wrist_menu::Command::Control(
                crate::vr_overlay::control_protocol::ControlAction::SetWristEnabled(true),
            )),
        }],
        menu_bounds: Some([16. / 1920., 136. / 384., 1904. / 1920., 376. / 384.]),
        panels: Vec::new(),
        page_count: 1,
        unplaced: Vec::new(),
    };
    layout.validate(SurfaceId::Menu).unwrap();

    let menu = Pointer {
        device: 2,
        key,
        point: [0.5, 256. / 384.],
        position: [0., 0., -1.],
        distance: 1.,
        scroll_y: 0.,
        origin: SpaceId(1),
        panel: [[0.; 4]; 3],
        panel_width: 1.,
    };
    let reader = Pointer {
        key: Key {
            surface: Surface::Reader,
            ..key
        },
        point: [0.5, 0.5],
        distance: 2.,
        ..menu
    };
    let reader_layout = SurfaceLayout {
        key: surface_protocol::SurfaceKey { revision: 1 },
        regions: Vec::new(),
        menu_bounds: None,
        panels: vec![surface_protocol::Panel {
            bounds: [0.1, 0.1, 0.9, 0.9],
            radius: [0.03, 0.03],
        }],
        page_count: 1,
        unplaced: Vec::new(),
    };
    let mut layouts = [
        Some(Arc::new(layout.clone())),
        None,
        Some(Arc::new(reader_layout)),
        None,
        None,
        None,
    ];
    let selected = nearest_pointer([menu, reader].into_iter(), &layouts).unwrap();
    assert_eq!(selected.key.surface, Surface::Menu);

    for point in [
        [0.5, 360. / 384.],
        [0.5, 148. / 384.],
        [0.25, 256. / 384.],
        [0.04, 256. / 384.],
    ] {
        assert!(layout.hit(point).is_none());
        let background = Pointer { point, ..menu };
        let selected = nearest_pointer([background, reader].into_iter(), &layouts).unwrap();
        assert_eq!(selected.key.surface, Surface::Menu, "{point:?}");
    }
    for point in [
        [0.005, 256. / 384.],
        [0.5, 382. / 384.],
        [0.02, 140. / 384.],
        [0.98, 370. / 384.],
    ] {
        let outside = Pointer { point, ..menu };
        assert!(nearest_pointer([outside].into_iter(), &layouts).is_none());
        let selected = nearest_pointer([outside, reader].into_iter(), &layouts).unwrap();
        assert_eq!(selected.key.surface, Surface::Reader);
    }
    assert!(nearest_pointer([menu].into_iter(), &[None, None, None, None, None, None]).is_none());
    assert!(nearest_pointer([reader].into_iter(), &[None, None, None, None, None, None]).is_none());
    layout.regions.clear();
    layouts[0] = Some(Arc::new(layout));
    assert!(nearest_pointer([menu].into_iter(), &layouts).is_some());
}

#[test]
fn dialogue_transparent_margins_and_gaps_do_not_cover_the_reader() {
    let layout = SurfaceLayout {
        key: surface_protocol::SurfaceKey { revision: 1 },
        regions: Vec::new(),
        menu_bounds: None,
        panels: vec![
            surface_protocol::Panel {
                bounds: [0.01, 0.01, 0.99, 0.125],
                radius: [0.0575, 0.0575],
            },
            surface_protocol::Panel {
                bounds: [0.02, 0.145, 0.98, 0.98],
                radius: [0.04, 0.04],
            },
        ],
        page_count: 1,
        unplaced: Vec::new(),
    };
    let dialogue = Pointer {
        device: 2,
        key: Key {
            surface: Surface::Dialogue,
            generation: (1 << 32) | 1,
            revision: 1,
        },
        point: [0.5, 0.5],
        position: [0., 0., -1.],
        distance: 1.,
        scroll_y: 0.,
        origin: SpaceId(1),
        panel: [[0.; 4]; 3],
        panel_width: 1.,
    };
    let reader = Pointer {
        key: Key {
            surface: Surface::Reader,
            ..dialogue.key
        },
        distance: 2.,
        ..dialogue
    };
    let reader_layout = SurfaceLayout {
        key: surface_protocol::SurfaceKey { revision: 1 },
        regions: Vec::new(),
        menu_bounds: None,
        panels: vec![surface_protocol::Panel {
            bounds: [0.1, 0.1, 0.9, 0.9],
            radius: [0.03, 0.03],
        }],
        page_count: 1,
        unplaced: Vec::new(),
    };
    let layouts = [
        None,
        Some(Arc::new(layout)),
        Some(Arc::new(reader_layout)),
        None,
        None,
        None,
    ];
    for point in [[0.005, 0.5], [0.5, 0.135], [0.011, 0.011], [0.021, 0.146]] {
        let front = Pointer { point, ..dialogue };
        let selected = nearest_pointer([front, reader].into_iter(), &layouts).unwrap();
        assert_eq!(selected.key.surface, Surface::Reader, "{point:?}");
    }
    for point in [[0.5, 0.05], [0.5, 0.5], [0.05, 0.5]] {
        let front = Pointer { point, ..dialogue };
        let selected = nearest_pointer([front, reader].into_iter(), &layouts).unwrap();
        assert_eq!(selected.key.surface, Surface::Dialogue, "{point:?}");
    }
}

#[test]
fn reader_scroll_is_time_based_and_caps_stalled_ticks() {
    let at_60_hz: f32 = (0..60)
        .map(|_| scroll_delta(1.0, Duration::from_secs_f32(1.0 / 60.0)))
        .sum();
    let at_90_hz: f32 = (0..90)
        .map(|_| scroll_delta(1.0, Duration::from_secs_f32(1.0 / 90.0)))
        .sum();
    assert!((at_60_hz + 1.5).abs() < 0.001);
    assert!((at_60_hz - at_90_hz).abs() < 0.001);
    assert!(scroll_delta(-0.5, Duration::from_millis(16)) > 0.0);
    assert_eq!(scroll_delta(0.0, Duration::from_secs(1)), 0.0);
    assert!((scroll_delta(1.0, Duration::from_secs(1)) + 0.075).abs() < 0.001);
}

#[test]
fn suspended_input_keeps_submitted_placement_until_its_receipt() {
    for success in [false, true] {
        let bridge = Arc::new(Mutex::new(BridgeCoordinator::default()));
        let mut runtime = UiRuntime::new(bridge.clone());
        let pose = crate::vr_overlay::transform::matrix(0., 20., 0., [1., 1., -2.]);
        let request = bridge
            .lock()
            .unwrap()
            .placement_mut()
            .set_mode(Mode::World, Some(pose))
            .unwrap();
        runtime.suspend_input();
        runtime.suspend_input();
        let mut guard = bridge.lock().unwrap();
        let p = guard.placement_mut();
        assert!(p.busy());
        assert_eq!(p.absolute_pose(), Some(pose));
        assert!(p.resolve(
            request.id,
            success,
            (!success).then(|| "Save failed".into())
        ));
        assert!(!p.busy());
        assert_eq!(p.mode(), if success { Mode::World } else { Mode::Wrist });
        assert_eq!(p.error().is_some(), !success);
    }
}

#[test]
fn context_changes_reset_only_the_affected_surface() {
    let bridge = Arc::new(Mutex::new(BridgeCoordinator::default()));
    let mut runtime = UiRuntime::new(bridge.clone());
    let mut config = VrOverlayConfig {
        enabled: true,
        ..Default::default()
    };
    config.wrist_menu.enabled = true;
    let now = Instant::now();

    runtime.apply_context(&config, 1, true);
    let menu_gen = runtime.menu.generation;
    let dialogue_gen = runtime.dialogue.generation;

    assert!(!runtime.menu.lift.update(Some(30.), false, now));
    assert!(
        runtime
            .menu
            .lift
            .update(Some(30.), false, now + Duration::from_millis(150))
    );
    runtime.menu.fade.advance(true, true, now);
    runtime
        .menu
        .fade
        .advance(true, true, now + Duration::from_millis(160));
    runtime.menu.ui.page = wrist_menu::Page::Players;
    runtime.dialogue.fade.advance(true, true, now);
    runtime
        .dialogue
        .fade
        .advance(true, true, now + Duration::from_millis(160));
    let pose = crate::vr_overlay::transform::matrix(0., 20., 0., [1., 1., -2.]);
    let _ = bridge
        .lock()
        .unwrap()
        .placement_mut()
        .set_mode(Mode::World, Some(pose));

    // Toggling wrist subtitles resets only dialogue state and keeps the wrist menu intact.
    config.wrist.enabled = false;
    assert!(!runtime.apply_context(&config, 1, true));
    assert_eq!(runtime.menu.generation, menu_gen);
    assert_eq!(runtime.menu.ui.page, wrist_menu::Page::Players);
    assert!(runtime.menu.fade.input_allowed(true));
    assert!(
        runtime
            .menu
            .lift
            .update(Some(30.), false, now + Duration::from_millis(200))
    );
    assert!(runtime.dialogue.generation > dialogue_gen);
    assert!(!runtime.dialogue.fade.active());
    assert!(!bridge.lock().unwrap().placement().busy());

    // Changing wrist menu hand resets only menu state and keeps dialogue intact.
    let menu_gen = runtime.menu.generation;
    let dialogue_gen = runtime.dialogue.generation;
    runtime
        .dialogue
        .fade
        .advance(true, true, now + Duration::from_millis(300));
    config.wrist_menu.hand = "right".into();
    assert!(!runtime.apply_context(&config, 1, true));
    assert!(runtime.menu.generation > menu_gen);
    assert_eq!(runtime.menu.ui.page, wrist_menu::Page::Home);
    assert!(!runtime.menu.fade.active());
    assert!(
        !runtime
            .menu
            .lift
            .update(Some(30.), false, now + Duration::from_millis(350))
    );
    assert_eq!(runtime.dialogue.generation, dialogue_gen);
    assert!(runtime.dialogue.fade.active());
}
