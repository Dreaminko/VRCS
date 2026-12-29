use super::mock::{head_pose, sample_player_display, wrist_pose};
use super::*;
use crate::vr_overlay::transform;

fn bounds_center(bounds: [f32; 4]) -> [f32; 2] {
    [(bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5]
}

fn region_center(p: &Preview, id: u8) -> [f32; 2] {
    bounds_center(
        p.layout
            .as_ref()
            .expect("preview layout")
            .regions
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("missing region {id}"))
            .bounds,
    )
}

fn menu_region_center(p: &Preview, pred: impl Fn(&wrist_menu::Command) -> bool) -> [f32; 2] {
    bounds_center(
        p.layout
            .as_ref()
            .expect("preview layout")
            .regions
            .iter()
            .find(|r| r.menu.as_ref().is_some_and(&pred))
            .expect("missing matching menu region")
            .bounds,
    )
}

#[test]
fn personnel_entry_navigates_without_capture_and_stale_release_cannot_hide_a_track() {
    let mut p = mock();
    p.render().unwrap();
    let point = menu_region_center(&p, |cmd| {
        matches!(cmd, wrist_menu::Command::Page(wrist_menu::Page::Players))
    });
    p.input(input(&p, point, 0)).unwrap();
    p.input(input(&p, point, 1)).unwrap();
    assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
    p.render().unwrap();
    let Some(SurfaceView::MenuPanel { ui, .. }) = p.surface.as_ref().map(|s| &s.view) else {
        panic!("expected menu panel view");
    };
    assert_eq!(ui.page, wrist_menu::Page::Players);
    assert!(p.pending.iter().all(Option::is_none));
    let track_point = menu_region_center(&p, |cmd| {
        matches!(
            cmd,
            wrist_menu::Command::Display(player_display::Action::SetUserSourceDisabled { .. })
        )
    });
    p.input(input(&p, track_point, 0)).unwrap();
    p.input(input(&p, track_point, 1)).unwrap();
    let release = input(&p, track_point, 0);
    p.layout_changed();
    assert!(p.input(release).is_err());
    assert!(p.pressed.is_none());
}

#[test]
fn mock_personnel_source_and_visibility_controls_are_independent() {
    let mut p = mock();
    let first = p.players.players[0].clone();
    let languages = p.players.languages.clone();
    let select = |p: &mut Preview, action| {
        p.apply_mock(Effect::PlayerDisplay(action));
        assert!(p.players.busy);
        p.player_pending.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
        p.refresh();
        assert!(!p.players.busy);
        assert!(p.players.error.is_none());
    };
    select(
        &mut p,
        player_display::Action::SetUserSourceDisabled {
            user_id: first.user_id.clone().unwrap(),
            source: "vrchat_chatbox".into(),
            disabled: true,
        },
    );
    assert!(
        p.players
            .players
            .iter()
            .filter(|player| player.user_id == first.user_id)
            .all(|player| player.chatbox_disabled)
    );
    assert_eq!(p.players.languages, languages);
    select(
        &mut p,
        player_display::Action::SetTrackHidden {
            track_id: first.track_id.clone().unwrap(),
            hidden: true,
        },
    );
    assert!(p.players.players[0].hidden);
    assert!(
        p.players
            .players
            .iter()
            .filter(|player| player.user_id == first.user_id)
            .all(|player| player.voice_disabled && player.voice_locked)
    );
    select(&mut p, player_display::Action::ShowAllTracks(()));
    assert!(p.players.players.iter().all(|player| !player.hidden));
    select(&mut p, player_display::Action::SetFollowDefault(false));
    assert_eq!(p.players.languages, languages);
    select(
        &mut p,
        player_display::Action::SetSourceLanguageHidden {
            language: "fr".into(),
            hidden: true,
        },
    );
    assert!(
        p.players
            .languages
            .iter()
            .find(|language| language.code == "fr")
            .unwrap()
            .hidden
    );
    select(&mut p, player_display::Action::SetFollowDefault(true));
    assert!(p.players.follow_default);
    assert!(
        p.players
            .languages
            .iter()
            .find(|language| language.code == "en")
            .unwrap()
            .hidden
    );
}

#[test]
fn mock_personnel_failure_keeps_confirmed_values_and_does_not_block_quick_controls() {
    let mut p = mock();
    p.fail_save = true;
    let before = p.players.players.clone();
    let action = player_display::Action::SetTrackHidden {
        track_id: before[0].track_id.clone().unwrap(),
        hidden: true,
    };
    p.apply_mock(Effect::PlayerDisplay(action));
    assert!(p.players.busy);
    assert_eq!(p.players.players, before);
    p.apply_mock(Effect::PlayerDisplay(
        player_display::Action::ShowAllTracks(()),
    ));
    p.apply_mock(Effect::Control(ControlAction::SetOscEnabled(true)));
    assert!(p.pending[2].is_some());
    p.pending[2].as_mut().unwrap().1 = Instant::now() + Duration::from_secs(1);
    p.player_pending.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
    p.refresh();
    assert!(!p.players.busy);
    assert!(p.players.error.as_deref().unwrap().contains("failed"));
    assert_eq!(p.players.players, before);
    assert!(p.pending[2].is_some());
}

#[test]
fn live_personnel_sync_invalidates_old_hits_and_owner_or_tracking_reset_closes_settings() {
    let mut p = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    let players = sample_player_display(Scene::Long);
    p.sync_control_views(p.controls.clone(), players);
    p.menu_ui.apply(
        &wrist_menu::Command::Page(wrist_menu::Page::Players),
        &p.players,
    );
    p.menu_ui.player_page = 2;
    p.render().unwrap();
    let point = region_center(&p, 5);
    p.input(input(&p, point, 0)).unwrap();
    p.input(input(&p, point, 1)).unwrap();
    let release = input(&p, point, 0);
    let mut players = p.players.clone();
    players.players.truncate(1);
    p.sync_control_views(p.controls.clone(), players.clone());
    assert_eq!(p.menu_ui.player_page, 0);
    assert!(p.pressed.is_none());
    assert!(p.layout.is_none());
    assert!(p.input(release).is_err());
    let mut controls = p.controls.clone();
    controls.owner_epoch += 1;
    p.sync_control_views(controls, players);
    assert_eq!(p.menu_ui.page, wrist_menu::Page::Home);
    for operation in [
        Operation::Tracking { available: false },
        Operation::OriginChanged,
    ] {
        p.menu_ui.page = wrist_menu::Page::Languages;
        p.update(operation).unwrap();
        assert_eq!(p.menu_ui.page, wrist_menu::Page::Home);
    }
}

#[test]
fn live_personnel_release_emits_a_request_without_mutating_the_snapshot() {
    let mut p = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    p.sync_control_views(p.controls.clone(), sample_player_display(Scene::Normal));
    p.menu_ui.apply(
        &wrist_menu::Command::Page(wrist_menu::Page::Players),
        &p.players,
    );
    p.render().unwrap();
    let before = p.players.clone();
    let region = p
        .layout
        .as_ref()
        .unwrap()
        .regions
        .iter()
        .find(|r| {
            matches!(
                &r.menu,
                Some(wrist_menu::Command::Display(
                    player_display::Action::SetUserSourceDisabled { disabled: true, .. }
                ))
            )
        })
        .expect("source toggle region")
        .clone();
    let Some(wrist_menu::Command::Display(action)) = region.menu else {
        unreachable!();
    };
    let point = bounds_center(region.bounds);
    for buttons in [0, 1] {
        assert!(p.input(input(&p, point, buttons)).unwrap().is_empty());
    }
    let effects = p.input(input(&p, point, 0)).unwrap();
    assert!(matches!(effects.as_slice(), [Effect::PlayerDisplay(value)] if value == &action));
    assert_eq!(p.players, before);
    assert!(p.player_pending.is_none());
}

fn mock() -> Preview {
    Preview::new(false, Arc::new(Mutex::new(BridgeCoordinator::default())))
}
fn input(p: &Preview, point: [f32; 2], buttons: u8) -> Input {
    Input {
        panel: p.panel,
        generation: p.generation,
        revision: p.revision,
        point: Some(point),
        buttons,
        depth: 0.8,
        rotation: [0.; 3],
    }
}
fn apply(p: &mut Preview, operation: Operation) {
    for effect in p.update(operation).unwrap() {
        p.apply_mock(effect);
    }
    p.refresh();
    p.render().unwrap();
}

#[test]
fn passive_panels_use_gpu_ui_without_pointer_actions_and_hide_expired_content() {
    let mut p = mock();
    for panel in [3, 8, 11] {
        apply(&mut p, Operation::Select { panel });
        let surface = p.surface.as_ref().expect("passive panel uses GpuUi");
        match (panel, &surface.view) {
            (3, SurfaceView::Headset { messages, .. }) => assert!(!messages.is_empty()),
            (8 | 11, SurfaceView::OcrProgress { progress, .. }) => assert!(progress.is_some()),
            _ => panic!("unexpected passive panel view for panel {panel}"),
        }
        let pointer = input(&p, [0.5, 0.5], 1);
        assert!(p.input(pointer).unwrap().is_empty());
        p.render().unwrap();
        assert_eq!(p.info().pointer, None);
        apply(
            &mut p,
            Operation::Scene {
                scene: Scene::Expired,
            },
        );
        match (panel, &p.surface.as_ref().unwrap().view) {
            (3, SurfaceView::Headset { messages, .. }) => assert!(messages.is_empty()),
            (8 | 11, SurfaceView::OcrProgress { progress, .. }) => assert!(progress.is_none()),
            _ => panic!("unexpected expired passive panel view for panel {panel}"),
        }
        apply(
            &mut p,
            Operation::Scene {
                scene: Scene::Normal,
            },
        );
    }
}

#[test]
fn key_progress_preview_confirms_success_before_hiding() {
    use crate::vr_overlay::ocr_progress::Stage;
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 11 });
    let mut steps = Vec::new();
    for _ in 0..6 {
        let SurfaceView::OcrProgress { progress, .. } = p.surface_view().unwrap() else {
            panic!("Key acquisition must use the production progress surface");
        };
        steps.push(progress.map(|view| (view.stages, view.translation_fraction)));
        apply(&mut p, Operation::Advance);
    }
    let acquiring = [
        Stage::Complete,
        Stage::Complete,
        Stage::Active,
        Stage::Pending,
    ];
    assert_eq!(
        steps,
        vec![
            Some((acquiring, None)),
            Some((acquiring, Some((1, 4)))),
            Some((acquiring, Some((3, 4)))),
            Some((acquiring, None)),
            Some(([Stage::Complete; 4], None)),
            None,
        ]
    );
    for (scene, failed_stage) in [(Scene::Unavailable, 0), (Scene::Error, 2)] {
        apply(&mut p, Operation::Scene { scene });
        let SurfaceView::OcrProgress {
            progress: Some(view),
            ..
        } = p.surface_view().unwrap()
        else {
            panic!("Key failures must remain visible in the preview");
        };
        assert_eq!(view.stages[failed_stage], Stage::Failed);
    }
}

#[test]
fn every_panel_renders_gpu_layout_and_reset_invalidates_old_input() {
    let mut p = mock();
    for panel in 0..PANELS.len() as u32 {
        apply(&mut p, Operation::Select { panel });
        assert!(p.surface_id().is_some());
        assert!(p.layout.is_some());
        assert!(p.draw_list.is_some());
        assert!(p.info().frame_id > 0);
        assert!(p.info().width > 0 && p.info().height > 0);
    }
    let old = input(&p, [0.5, 0.5], 0);
    apply(&mut p, Operation::Reset);
    assert!(p.input(old).is_err());
}

#[test]
fn gpu_preview_pointer_tracks_panel_background_and_clears_on_leave_or_tracking_loss() {
    let mut p = mock();
    for panel in [1, 2, 4, 5, 9] {
        apply(&mut p, Operation::Select { panel });
        let key = p.surface_key();
        let idle = input(&p, [0.5, 0.5], 0);
        apply(&mut p, Operation::Pointer { input: idle });
        assert_eq!(p.info().pointer, Some([0.5, 0.5]));
        let surface = p.surface.as_ref().unwrap();
        assert_eq!(surface.pointer, Some([0.5, 0.5]));
        assert_eq!(surface.hovered, None);
        assert_eq!(surface.key, key);
        let moved = input(&p, [0.6, 0.6], 0);
        apply(&mut p, Operation::Pointer { input: moved });
        assert_eq!(p.info().pointer, Some([0.6, 0.6]));
        let mut leave = moved;
        leave.point = None;
        apply(&mut p, Operation::Pointer { input: leave });
        assert_eq!(p.info().pointer, None);
        apply(&mut p, Operation::Pointer { input: moved });
        apply(&mut p, Operation::Cancel);
        assert_eq!(p.info().pointer, None);
        apply(&mut p, Operation::Pointer { input: moved });
        apply(&mut p, Operation::Tracking { available: false });
        assert_eq!(p.info().pointer, None);
        apply(&mut p, Operation::Tracking { available: true });
    }
}

#[test]
fn mock_menu_cursor_covers_background_without_expanding_button_hits() {
    let mut p = mock();
    p.render().unwrap();
    let btn0 = region_center(&p, 0);
    let layout = p.layout.as_ref().unwrap();
    let [ml, mt, _, mb] = layout.menu_bounds.unwrap();
    let b0 = layout.regions.iter().find(|r| r.id == 0).unwrap().bounds;
    let b1 = layout.regions.iter().find(|r| r.id == 1).unwrap().bounds;
    let b0_left = b0[0];
    let gap_01 = [(b0[2] + b1[0]) * 0.5, (mt + mb) * 0.5];
    let cap_left_bg = [(ml + b0_left) * 0.5, (mt + mb) * 0.5];
    let outer_corner = [ml + 0.005, mt + 0.005];
    let left_margin = [ml * 0.5, (mt + mb) * 0.5];
    for (point, visible, hit) in [
        (btn0, true, true),
        (gap_01, true, false),
        ([0.5, 364. / 384.], true, false),
        ([0.5, 148. / 384.], true, false),
        (cap_left_bg, true, false),
        (outer_corner, false, false),
        (left_margin, false, false),
        ([0.5, 64. / 384.], false, false),
    ] {
        let idle = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        assert_eq!(p.info().pointer, visible.then_some(point), "{point:?}");
        let surface = p.surface.as_ref().unwrap();
        assert_eq!(surface.hovered, hit.then_some(0), "{point:?}");
        if !hit {
            let down = input(&p, point, 1);
            assert!(p.input(down).unwrap().is_empty());
            let up = input(&p, point, 0);
            assert!(p.input(up).unwrap().is_empty());
            assert!(p.pending.iter().all(Option::is_none));
        }
    }
    let idle = input(&p, btn0, 0);
    apply(&mut p, Operation::Pointer { input: idle });
    let down = input(&p, btn0, 1);
    apply(&mut p, Operation::Pointer { input: down });
    assert!(p.pending.iter().all(Option::is_none));
    let up = input(&p, btn0, 0);
    apply(&mut p, Operation::Pointer { input: up });
    assert!(p.pending[0].is_some());
    p.pending[0].as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
    p.refresh();
    assert!(p.controls.items[0].requested);
}

#[test]
fn menu_hold_recenters_world_dialogue_once_without_toggling_it() {
    let mut p = mock();
    p.controls.items[0].requested = true;
    let original = transform::matrix(0., 90., 0., [3., 1., 2.]);
    {
        let mut bridge = p.bridge.lock().unwrap();
        let placement = bridge.placement_mut();
        placement.sync_mode(Mode::World);
        placement.initialize_world(original);
    }
    p.render().unwrap();
    let key = p.surface_key();
    let point = region_center(&p, 0);
    let idle = input(&p, point, 0);
    apply(&mut p, Operation::Pointer { input: idle });
    let down = input(&p, point, 1);
    apply(&mut p, Operation::Pointer { input: down });
    std::thread::sleep(Duration::from_millis(350));
    apply(&mut p, Operation::Pointer { input: down });
    let SurfaceView::Menu { hold_progress, .. } = &p.surface.as_ref().unwrap().view else {
        panic!("expected menu view");
    };
    let progress = hold_progress.expect("hold progress");
    assert!((0. ..1.).contains(&progress));
    assert_eq!(p.info().pose, Some(original));
    assert_eq!(p.surface_key(), key);
    assert!(p.layout.is_some());

    std::thread::sleep(Duration::from_millis(350));
    apply(&mut p, Operation::Pointer { input: down });
    assert_eq!(p.info().pose, Some(placement::in_front(head_pose())));
    assert_eq!(p.info().mode, Mode::World);
    let revision = p.bridge.lock().unwrap().placement().revision();
    apply(&mut p, Operation::Pointer { input: down });
    assert_eq!(p.bridge.lock().unwrap().placement().revision(), revision);
    assert_eq!(p.surface_key(), key);

    let up = input(&p, point, 0);
    apply(&mut p, Operation::Pointer { input: up });
    assert!(p.pending.iter().all(Option::is_none));
    assert!(p.controls.items[0].requested);
    assert!(matches!(
        &p.surface.as_ref().unwrap().view,
        SurfaceView::Menu {
            hold_progress: None,
            ..
        }
    ));
    assert_eq!(p.bridge.lock().unwrap().placement().revision(), revision);
}

#[test]
fn menu_hold_clears_when_cancelled_and_requires_world_dialogue() {
    let mut p = mock();
    p.controls.items[0].requested = true;
    p.bridge
        .lock()
        .unwrap()
        .placement_mut()
        .sync_mode(Mode::World);
    p.refresh();
    p.render().unwrap();
    let original = p.info().pose;
    let point = region_center(&p, 0);
    for operation in [Operation::Cancel, Operation::Tracking { available: false }] {
        let idle = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        let down = input(&p, point, 1);
        apply(&mut p, Operation::Pointer { input: down });
        assert!(p.hold_progress.is_some());
        apply(&mut p, operation);
        assert_eq!(p.hold_progress, None);
        assert_eq!(p.pressed, None);
        assert_eq!(p.info().pose, original);
        assert!(p.pending.iter().all(Option::is_none));
        apply(&mut p, Operation::Tracking { available: true });
    }
    for (mode, enabled) in [(Mode::Wrist, true), (Mode::World, false)] {
        p.bridge.lock().unwrap().placement_mut().sync_mode(mode);
        p.controls.items[0].requested = enabled;
        p.dirty = true;
        p.render().unwrap();
        let idle = input(&p, point, 0);
        apply(&mut p, Operation::Pointer { input: idle });
        let down = input(&p, point, 1);
        apply(&mut p, Operation::Pointer { input: down });
        assert_eq!(p.hold_progress, None);
        assert_eq!(p.pressed, Some(0));
        let up = input(&p, point, 0);
        let effects = p.input(up).unwrap();
        assert!(matches!(effects.as_slice(), [Effect::Control(_)]));
    }
}

#[test]
fn dashboard_activates_current_gpu_command_only_after_a_matching_release() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 1 });
    let region = p
        .layout
        .as_ref()
        .unwrap()
        .regions
        .iter()
        .find(|r| {
            matches!(
                r.dashboard,
                Some(crate::vr_overlay::dashboard::DashboardCommand::Action(_))
            )
        })
        .expect("dashboard action region")
        .clone();
    let point = bounds_center(region.bounds);
    assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
    assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
    assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
    assert_eq!(p.pressed, Some(region.id));
    let effects = p.input(input(&p, point, 0)).unwrap();
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Dashboard(_) | Effect::Control(_)))
    );
    assert!(p.layout.is_none());

    p.render().unwrap();
    assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
    assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
    let old_release = input(&p, point, 0);
    p.layout_changed();
    p.render().unwrap();
    assert!(p.input(old_release).is_err());
    assert!(p.pressed.is_none());
}

#[test]
fn live_placement_receipt_redraws_without_a_control_or_dashboard_change() {
    let mut p = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    p.panel = 2;
    let Some(Effect::Placement(request)) = p.place(Mode::World) else {
        panic!("expected placement request");
    };
    p.refresh();
    p.render().unwrap();
    let before = p.surface.clone();
    p.bridge
        .lock()
        .unwrap()
        .placement_mut()
        .resolve(request.id, false, Some("Save failed".into()));
    p.refresh();
    p.render().unwrap();
    assert!(!p.info().busy);
    assert!(p.surface != before);
}

#[test]
fn dialogue_drag_survives_streaming_but_cancel_and_save_failure_restore_anchor() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 2 });
    let point = region_center(&p, 0);
    let idle = input(&p, point, 0);
    apply(&mut p, Operation::Pointer { input: idle });
    let down = input(&p, point, 2);
    apply(&mut p, Operation::Pointer { input: down });
    assert_eq!(p.bridge.lock().unwrap().placement().dragging(), Some(1));
    apply(
        &mut p,
        Operation::Text {
            source: "A new partial".into(),
            translation: "更新".into(),
        },
    );
    assert_eq!(p.bridge.lock().unwrap().placement().dragging(), Some(1));
    let mut moved = input(&p, [0.8, 0.7], 2);
    moved.depth = 1.5;
    apply(&mut p, Operation::Pointer { input: moved });
    assert_ne!(p.info().pose, Some(wrist_pose()));
    apply(&mut p, Operation::SaveFailure { enabled: true });
    moved.buttons = 0;
    apply(&mut p, Operation::Pointer { input: moved });
    assert_eq!(p.bridge.lock().unwrap().placement().mode(), Mode::Wrist);
    assert!(p.bridge.lock().unwrap().placement().error().is_some());
    let idle = input(&p, point, 0);
    apply(&mut p, Operation::Pointer { input: idle });
    let down = input(&p, point, 2);
    apply(&mut p, Operation::Pointer { input: down });
    apply(&mut p, Operation::Tracking { available: false });
    assert!(p.bridge.lock().unwrap().placement().dragging().is_none());
    assert_eq!(p.bridge.lock().unwrap().placement().mode(), Mode::Wrist);
}

#[test]
fn dialogue_follow_button_saves_and_rolls_back_through_the_placement_flow() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 2 });
    assert!(!p.layout.as_ref().unwrap().regions.iter().any(|r| r.id == 3));
    assert!(!p.bridge.lock().unwrap().placement().follow_view());
    apply(&mut p, Operation::Place { mode: Mode::World });
    let pose = p.info().pose;
    for (fail, expected) in [(false, true), (true, true), (false, false)] {
        apply(&mut p, Operation::SaveFailure { enabled: fail });
        let point = region_center(&p, 3);
        for buttons in [0, 1, 0] {
            let sample = input(&p, point, buttons);
            apply(&mut p, Operation::Pointer { input: sample });
        }
        let bridge = p.bridge.lock().unwrap();
        let placement = bridge.placement();
        assert_eq!(placement.follow_view(), expected);
        assert_eq!(placement.error().is_some(), fail);
        assert!(!placement.busy());
        drop(bridge);
        assert_eq!(p.info().pose, pose);
        assert!(matches!(
            &p.surface.as_ref().unwrap().view,
            SurfaceView::Dialogue { follow_view, .. } if *follow_view == expected
        ));
    }
}

#[test]
fn live_dialogue_follow_button_dispatches_and_resolves_a_placement_request() {
    let mut p = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    apply(&mut p, Operation::Select { panel: 2 });
    let Some(Effect::Placement(anchor)) = p.place(Mode::World) else {
        panic!("expected world placement request");
    };
    p.bridge
        .lock()
        .unwrap()
        .placement_mut()
        .resolve(anchor.id, true, None);
    p.refresh();
    p.render().unwrap();
    let pose = p.info().pose;
    let point = region_center(&p, 3);
    for buttons in [0, 1] {
        assert!(p.input(input(&p, point, buttons)).unwrap().is_empty());
    }
    let effects = p.input(input(&p, point, 0)).unwrap();
    let [Effect::Placement(request)] = effects.as_slice() else {
        panic!("expected follow-view placement request");
    };
    assert_eq!(request.mode, Mode::World);
    assert!(request.follow_view);
    assert!(p.bridge.lock().unwrap().placement().busy());
    p.bridge
        .lock()
        .unwrap()
        .placement_mut()
        .resolve(request.id, true, None);
    p.refresh();
    p.render().unwrap();
    assert!(!p.info().busy);
    assert!(p.bridge.lock().unwrap().placement().follow_view());
    assert!(
        p.bridge
            .lock()
            .unwrap()
            .placement()
            .head_relative_pose()
            .is_some()
    );
    assert_eq!(p.info().pose, pose);
    assert!(matches!(
        &p.surface.as_ref().unwrap().view,
        SurfaceView::Dialogue {
            follow_view: true,
            ..
        }
    ));
}

#[test]
fn live_preview_loads_saved_follow_preference_and_can_disable_it() {
    let mut p = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    apply(&mut p, Operation::Select { panel: 2 });
    let mut view = p.view.clone();
    view.wrist.anchor_mode = "world".into();
    view.wrist.follow_view = true;
    p.sync_dashboard_view(view).unwrap();
    p.refresh();
    p.render().unwrap();
    assert_eq!(p.info().mode, Mode::World);
    assert!(p.bridge.lock().unwrap().placement().follow_view());
    assert!(
        p.bridge
            .lock()
            .unwrap()
            .placement()
            .head_relative_pose()
            .is_some()
    );
    let pose = p.info().pose;
    assert!(matches!(
        &p.surface.as_ref().unwrap().view,
        SurfaceView::Dialogue {
            follow_view: true,
            ..
        }
    ));

    let point = region_center(&p, 3);
    for buttons in [0, 1] {
        assert!(p.input(input(&p, point, buttons)).unwrap().is_empty());
    }
    let effects = p.input(input(&p, point, 0)).unwrap();
    let [Effect::Placement(request)] = effects.as_slice() else {
        panic!("expected follow-view placement request");
    };
    assert!(!request.follow_view);
    let mut view = p.view.clone();
    view.wrist.follow_view = false;
    p.sync_dashboard_view(view).unwrap();
    assert!(p.bridge.lock().unwrap().placement().busy());
    p.bridge
        .lock()
        .unwrap()
        .placement_mut()
        .resolve(request.id, true, None);
    p.refresh();
    p.render().unwrap();
    assert!(!p.info().busy);
    assert_eq!(p.info().pose, pose);
    assert!(!p.bridge.lock().unwrap().placement().follow_view());
    assert!(matches!(
        &p.surface.as_ref().unwrap().view,
        SurfaceView::Dialogue {
            follow_view: false,
            ..
        }
    ));
}

#[test]
fn live_preview_rejects_reset_and_failure_injection() {
    let mut p = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    assert!(p.update(Operation::Reset).is_err());
    assert!(p.update(Operation::SaveFailure { enabled: true }).is_err());
}

#[test]
fn gpu_input_requires_current_layout_and_scroll_updates_runtime_and_rgba_frame() {
    let mut p = mock();
    p.render().unwrap();
    let point = region_center(&p, 0);
    p.layout = None;
    assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
    assert!(p.input(input(&p, point, 1)).unwrap().is_empty());
    assert!(p.input(input(&p, point, 0)).unwrap().is_empty());
    apply(&mut p, Operation::Select { panel: 5 });
    let close_region = p
        .layout
        .as_ref()
        .unwrap()
        .regions
        .iter()
        .find(|r| reader_action(r.id) == Some(Action::Close))
        .expect("reader close button")
        .clone();
    let close_point = bounds_center(close_region.bounds);
    for buttons in [0, 1, 0] {
        let sample = input(&p, close_point, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.info().closed);

    apply(&mut p, Operation::Select { panel: 4 });
    apply(&mut p, Operation::Scene { scene: Scene::Long });
    let rgba = p.render_rgba().unwrap();
    let info = p.info();
    assert_eq!(rgba.len(), (info.width * info.height * 4) as usize);
    assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    let frame_before = info.frame_id;
    let scroll_before = p.runtime.scroll_y;
    apply(&mut p, Operation::Scroll { delta: 0.4 });
    assert!(p.runtime.scroll_y > scroll_before);
    assert!(p.info().frame_id > frame_before);
}

#[test]
fn vision_draft_panel_renders_placeholder_text_and_expired_states() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 12 });
    assert_eq!(p.surface_id(), Some(SurfaceId::Headset));
    let SurfaceView::VisionDraft { text, .. } = &p.surface.as_ref().unwrap().view else {
        panic!("expected vision draft view");
    };
    assert!(!text.is_empty());

    apply(
        &mut p,
        Operation::Scene {
            scene: Scene::Empty,
        },
    );
    let SurfaceView::VisionDraft {
        text, placeholder, ..
    } = &p.surface.as_ref().unwrap().view
    else {
        panic!("expected vision draft view");
    };
    assert!(text.is_empty());
    assert!(!placeholder.is_empty());

    apply(
        &mut p,
        Operation::Scene {
            scene: Scene::Expired,
        },
    );
    let SurfaceView::VisionDraft {
        text, placeholder, ..
    } = &p.surface.as_ref().unwrap().view
    else {
        panic!("expected vision draft view");
    };
    assert!(text.is_empty());
    assert!(placeholder.is_empty());
}

#[test]
fn vision_card_supports_world_drag_wrist_anchor_and_follow_view() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 5 });
    assert_eq!(p.info().mode, Mode::World);
    assert!(!p.info().follow_view);

    // Toggle follow-view (region 10).
    let follow_pt = region_center(&p, 10);
    for buttons in [0, 1, 0] {
        let sample = input(&p, follow_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.info().follow_view);

    // Attach to wrist (region 9).
    let wrist_pt = region_center(&p, 9);
    for buttons in [0, 1, 0] {
        let sample = input(&p, wrist_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert_eq!(p.info().mode, Mode::Wrist);
    assert!(!p.info().follow_view);

    // Drag title handle (READER_DRAG_REGION) with grip and release to re-anchor in world.
    let drag_pt = region_center(&p, READER_DRAG_REGION);
    let drag_idle = input(&p, drag_pt, 0);
    apply(&mut p, Operation::Pointer { input: drag_idle });
    let drag_down = input(&p, drag_pt, 2);
    apply(&mut p, Operation::Pointer { input: drag_down });
    assert!(p.info().dragging);
    let mut moved = input(&p, [0.75, 0.3], 2);
    moved.depth = 1.6;
    apply(&mut p, Operation::Pointer { input: moved });
    moved.buttons = 0;
    apply(&mut p, Operation::Pointer { input: moved });
    assert!(!p.info().dragging);
    assert_eq!(p.info().mode, Mode::World);
    assert_ne!(p.info().pose, Some(wrist_pose()));
}

#[test]
fn layout_edit_mode_and_toolbar_sync_with_dashboard_and_overlays() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 1 });
    let enter_region = p
        .layout
        .as_ref()
        .unwrap()
        .regions
        .iter()
        .find(|r| {
            matches!(
                r.dashboard,
                Some(crate::vr_overlay::dashboard::DashboardCommand::Action(
                    DashboardAction::EnterLayoutEdit
                ))
            )
        })
        .expect("enter layout edit button")
        .clone();
    let enter_pt = bounds_center(enter_region.bounds);
    for buttons in [0, 1, 0] {
        let sample = input(&p, enter_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.info().edit_mode);
    assert!(p.dashboard.ui.edit_waiting_close);
    apply(&mut p, Operation::Advance);
    assert!(p.dashboard.ui.edit_active);
    assert!(!p.dashboard.ui.edit_waiting_close);

    for panel in [0, 2, 3] {
        apply(&mut p, Operation::Select { panel });
        assert!(matches!(
            &p.surface.as_ref().unwrap().view,
            SurfaceView::Menu {
                edit_mode: Some(_),
                ..
            } | SurfaceView::Dialogue {
                edit_mode: Some(_),
                ..
            } | SurfaceView::Headset {
                edit_mode: Some(_),
                ..
            }
        ));
    }

    // Move headset in edit mode so draft becomes dirty, then test EditToolbar save & failure.
    let before_x = p.layout_edit.draft.as_ref().unwrap().headset.offset_x_m;
    let center_pt = [0.5, 0.5];
    for (point, buttons) in [
        (center_pt, 0),
        (center_pt, 1),
        ([0.7, 0.5], 1),
        ([0.7, 0.5], 0),
    ] {
        let sample = input(&p, point, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    let after_x = p.layout_edit.draft.as_ref().unwrap().headset.offset_x_m;
    assert_ne!(after_x, before_x);
    assert!(p.layout_edit.is_dirty());

    apply(&mut p, Operation::Select { panel: 13 });
    let auto_level_pt = region_center(&p, 1);
    for buttons in [0, 1, 0] {
        let sample = input(&p, auto_level_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.layout_edit.auto_level);

    apply(&mut p, Operation::SaveFailure { enabled: true });
    let save_pt = region_center(&p, 9);
    for buttons in [0, 1, 0] {
        let sample = input(&p, save_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.layout_edit.is_saving());
    p.edit_pending_commit.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
    p.refresh();
    p.render().unwrap();
    assert!(!p.layout_edit.is_saving());
    assert!(p.layout_edit.error().is_some());
    assert!(!p.info().closed);

    apply(&mut p, Operation::SaveFailure { enabled: false });
    let save_pt = region_center(&p, 9);
    for buttons in [0, 1, 0] {
        let sample = input(&p, save_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    p.edit_pending_commit.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(1);
    p.refresh();
    p.render().unwrap();
    assert!(!p.info().edit_mode);
    assert!(p.info().closed);
}

#[test]
fn ocr_result_uses_dynamic_texture_dimensions_for_readback() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 7 });
    let draw = p.draw_list.as_ref().unwrap();
    let info = p.info();
    assert_eq!((info.width, info.height), (draw.width, draw.height));
    assert_ne!((info.width, info.height), SurfaceId::OcrResult.size());
    let rgba = p.render_rgba().unwrap();
    assert_eq!(rgba.len(), (info.width * info.height * 4) as usize);
}

#[test]
fn player_audio_panel_scrolls_and_confirms() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 14 });
    apply(&mut p, Operation::Scene { scene: Scene::Long });
    assert!(p.info().can_scroll);
    assert!(p.runtime.scroll_height > p.runtime.client_height);
    let next_pt = region_center(&p, 3);
    for buttons in [0, 1, 0] {
        let sample = input(&p, next_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.runtime.scroll_y > 0.0);

    let confirm_pt = region_center(&p, 1);
    for buttons in [0, 1, 0] {
        let sample = input(&p, confirm_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.info().closed);
}

#[test]
fn wrist_menu_customization_renders_new_actions_and_triggers_layout_edit() {
    use vrcs_core::WristMenuItemId;

    let mut p = mock();
    let custom_items = vec![
        WristMenuItemId::Wrist,
        WristMenuItemId::Headset,
        WristMenuItemId::Osc,
        WristMenuItemId::Unitext,
        WristMenuItemId::OscMuteSync,
        WristMenuItemId::Translation,
        WristMenuItemId::Ocr,
        WristMenuItemId::Vision,
        WristMenuItemId::LayoutEdit,
        WristMenuItemId::Settings,
    ];
    apply(
        &mut p,
        Operation::MenuItems {
            items: custom_items.clone(),
        },
    );
    apply(&mut p, Operation::MenuOpenxrSettings { enabled: true });
    assert_eq!(p.info().menu_items, custom_items);
    assert!(p.info().menu_openxr_settings);

    let regions = &p.layout.as_ref().unwrap().regions;
    for id in [0u8, 1, 2, 56, 57, 58, 59, 61, 62, 31] {
        assert!(
            regions.iter().any(|r| r.id == id),
            "missing custom wrist menu region {id}"
        );
    }

    let layout_edit_pt = region_center(&p, 62);
    for buttons in [0, 1, 0] {
        let sample = input(&p, layout_edit_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.info().edit_mode);
    assert_eq!(p.layout_edit.selected, Some(EditTarget::WristMenu));

    apply(&mut p, Operation::EditMode { enabled: false });
    apply(
        &mut p,
        Operation::MenuItems {
            items: vec![WristMenuItemId::Players, WristMenuItemId::Capture],
        },
    );
    let players_pt = region_center(&p, 4);
    for buttons in [0, 1, 0] {
        let sample = input(&p, players_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert_eq!(p.menu_ui.page, wrist_menu::Page::Players);

    apply(
        &mut p,
        Operation::MenuItems {
            items: vec![WristMenuItemId::Capture],
        },
    );
    assert_eq!(p.menu_ui.page, wrist_menu::Page::Home);
}

#[test]
fn wrist_menu_opacity_and_live_config_sync() {
    use vrcs_core::WristMenuItemId;

    let mut p = mock();
    apply(&mut p, Operation::MenuOpacity { opacity: 0.45 });
    assert!((p.info().menu_opacity - 0.45).abs() < 1e-4);
    assert_eq!(p.view.wrist_menu.opacity, "45%");
    assert!(p.view.wrist_menu.can_decrease_opacity);
    assert!(p.view.wrist_menu.can_increase_opacity);

    p.apply_mock(Effect::Dashboard(DashboardAction::AdjustWristMenuOpacity {
        direction: 1,
        coarse: true,
    }));
    assert!((p.info().menu_opacity - 0.55).abs() < 1e-4);
    assert_eq!(p.view.wrist_menu.opacity, "55%");

    apply(&mut p, Operation::MenuOpacity { opacity: 0.01 });
    assert!((p.info().menu_opacity - 0.1).abs() < 1e-4);
    assert_eq!(p.view.wrist_menu.opacity, "10%");
    assert!(!p.view.wrist_menu.can_decrease_opacity);
    assert!(p.view.wrist_menu.can_increase_opacity);
    assert!(
        p.update(Operation::MenuOpacity { opacity: f32::NAN })
            .is_err()
    );

    let mut live = Preview::new(true, Arc::new(Mutex::new(BridgeCoordinator::default())));
    assert!(
        live.update(Operation::MenuItems {
            items: vec![WristMenuItemId::Capture],
        })
        .is_err()
    );
    assert!(
        live.update(Operation::MenuOpacity { opacity: 0.5 })
            .is_err()
    );
    assert!(
        live.update(Operation::MenuOpenxrSettings { enabled: true })
            .is_err()
    );

    let mut cfg = VrOverlayConfig::default();
    cfg.wrist_menu.items = vec![WristMenuItemId::Unitext, WristMenuItemId::Capture];
    cfg.wrist_menu.opacity = 0.65;
    live.sync_overlay_config(&cfg);
    assert_eq!(
        live.info().menu_items,
        vec![WristMenuItemId::Unitext, WristMenuItemId::Capture]
    );
    assert!((live.info().menu_opacity - 0.65).abs() < 1e-4);
}

#[test]
fn ocr_reader_supports_world_drag_wrist_anchor_and_follow_view() {
    let mut p = mock();
    apply(&mut p, Operation::Select { panel: 4 });
    assert_eq!(p.info().mode, Mode::World);
    assert!(!p.info().follow_view);

    let follow_pt = region_center(&p, 10);
    for buttons in [0, 1, 0] {
        let sample = input(&p, follow_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert!(p.info().follow_view);

    let wrist_pt = region_center(&p, 9);
    for buttons in [0, 1, 0] {
        let sample = input(&p, wrist_pt, buttons);
        apply(&mut p, Operation::Pointer { input: sample });
    }
    assert_eq!(p.info().mode, Mode::Wrist);
    assert!(!p.info().follow_view);

    let drag_pt = region_center(&p, READER_DRAG_REGION);
    let drag_idle = input(&p, drag_pt, 0);
    apply(&mut p, Operation::Pointer { input: drag_idle });
    let drag_down = input(&p, drag_pt, 2);
    apply(&mut p, Operation::Pointer { input: drag_down });
    assert!(p.info().dragging);
    let mut moved = input(&p, [0.75, 0.3], 2);
    moved.depth = 1.6;
    apply(&mut p, Operation::Pointer { input: moved });
    moved.buttons = 0;
    apply(&mut p, Operation::Pointer { input: moved });
    assert!(!p.info().dragging);
    assert_eq!(p.info().mode, Mode::World);
    assert_ne!(p.info().pose, Some(wrist_pose()));
}
