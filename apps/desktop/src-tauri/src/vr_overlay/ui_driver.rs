//! Backend-agnostic headless VR UI driver shared by production `ui_runtime`/`surface`
//! and the dev-only `preview` module.
//!
//! Owns `SurfaceView` builders, `SurfaceState` layout/scroll diffing,
//! `GpuUiEngine::render_surface` + `SurfaceLayout::validate`, and unified
//! pointer validation, hit testing, router stepping, drag math, and layout-edit routing.

use std::time::Instant;

use super::control_protocol::ControlSnapshot;
use super::gpu_ui::draw::DrawList;
use super::gpu_ui::{GpuUiEngine, SurfaceRuntimeState};
use super::interaction::{Event, Key, Kind, Output, Router, Sample, Surface};
use super::layout_edit::{EditTarget, EditToolbarAction, GrabTarget, LayoutEditSession};
use super::placement::{Mode, Placement, Pose, Request};
use super::player_display;
use super::surface_protocol::{
    EditSurfaceOverlay, SurfaceId, SurfaceKey, SurfaceLayout, SurfaceState, SurfaceView,
};
#[cfg(any(all(windows, debug_assertions, feature = "vr-preview"), test))]
use super::transform;
use super::wrist_menu;

/// Validates normalized `[0, 1]` surface coordinates.
pub(crate) fn is_valid_pointer_point(point: [f32; 2], include_upper_bound: bool) -> bool {
    if include_upper_bound {
        point
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    } else {
        point
            .iter()
            .all(|v| v.is_finite() && (0.0..1.0).contains(v))
    }
}

/// Returns true if `a` and `b` are both `SurfaceView::Menu` with differing `hold_progress`.
pub(crate) fn menu_progress_changed(a: &SurfaceView, b: &SurfaceView) -> bool {
    match (a, b) {
        (
            SurfaceView::Menu {
                hold_progress: pa, ..
            },
            SurfaceView::Menu {
                hold_progress: pb, ..
            },
        ) => pa != pb,
        _ => false,
    }
}

/// Returns true if two `SurfaceLayout`s have identical interactive geometry.
#[cfg(any(debug_assertions, test))]
pub(crate) fn same_layout_geometry(prev: Option<&SurfaceLayout>, next: &SurfaceLayout) -> bool {
    prev.is_some_and(|prev| {
        prev.key == next.key
            && prev.regions == next.regions
            && prev.panels == next.panels
            && prev.menu_bounds == next.menu_bounds
            && prev.unplaced == next.unplaced
            && prev.page_count == next.page_count
            && prev.capture_bounds == next.capture_bounds
    })
}

/// Computes the `scroll_key` for `next_view` relative to `prev_state`, preserving
/// scroll position when `same_scroll_view` holds.
pub(crate) fn resolve_scroll_key(
    prev_state: Option<&SurfaceState>,
    next_key: SurfaceKey,
    next_view: &SurfaceView,
) -> SurfaceKey {
    prev_state
        .filter(|prev| prev.view.same_scroll_view(next_view))
        .map_or(next_key, |prev| prev.scroll_key)
}

/// Updates a `SurfaceState` slot using `same_layout` and `same_scroll_view` diffing.
///
/// Returns `(key, dirty)` where `dirty` indicates whether the surface needs re-rendering.
pub(crate) fn update_surface_state(
    slot: &mut Option<SurfaceState>,
    generation: u32,
    view: SurfaceView,
    hovered: Option<u8>,
    pressed: Option<u8>,
) -> (SurfaceKey, bool) {
    let content_changed = slot
        .as_ref()
        .is_none_or(|state| !state.view.same_layout(&view));
    let feedback_changed = slot.as_ref().is_some_and(|state| {
        state.hovered != hovered
            || state.pressed != pressed
            || menu_progress_changed(&state.view, &view)
    });

    if content_changed {
        let revision = slot
            .as_ref()
            .map_or(1, |state| state.key.revision.wrapping_add(1).max(1));
        let key = SurfaceKey {
            generation,
            revision,
        };
        let scroll_key = resolve_scroll_key(slot.as_ref(), key, &view);
        let pointer = slot.as_ref().and_then(|s| s.pointer);
        *slot = Some(SurfaceState {
            key,
            scroll_key,
            view,
            hovered,
            pressed,
            pointer,
        });
        (key, true)
    } else {
        let state = slot.as_mut().expect("state exists");
        state.view = view;
        state.hovered = hovered;
        state.pressed = pressed;
        (state.key, feedback_changed)
    }
}

/// Renders a surface with `GpuUiEngine::render_surface` and validates its layout
/// in debug and test builds whenever geometry changes (or when no prior layout exists).
pub(crate) fn render_and_validate(
    engine: &mut GpuUiEngine,
    #[cfg_attr(not(any(debug_assertions, test)), allow(unused_variables))] surface_id: SurfaceId,
    state: &SurfaceState,
    runtime: &mut SurfaceRuntimeState,
    #[cfg_attr(not(any(debug_assertions, test)), allow(unused_variables))] prev_layout: Option<
        &SurfaceLayout,
    >,
    now: Instant,
) -> Result<(SurfaceLayout, DrawList), String> {
    let (layout, draw) = engine.render_surface(state, runtime, now);
    #[cfg(any(debug_assertions, test))]
    if !same_layout_geometry(prev_layout, &layout) {
        layout.validate(surface_id)?;
    }
    Ok((layout, draw))
}

/// Applies a scroll delta to `runtime` for `surface_id` via `GpuUiEngine::apply_scroll`.
pub(crate) fn apply_scroll(
    surface_id: SurfaceId,
    delta: f32,
    view: Option<&SurfaceView>,
    runtime: &mut SurfaceRuntimeState,
) -> bool {
    GpuUiEngine::apply_scroll(surface_id, delta, view, runtime)
}

/// Headless, backend-agnostic UI driver wrapping `GpuUiEngine` for surface
/// rendering, validation, locale/font updates, and scrolling.
pub(crate) struct VrUiDriver {
    engine: GpuUiEngine,
}

impl Default for VrUiDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl VrUiDriver {
    pub(crate) fn new() -> Self {
        Self {
            engine: GpuUiEngine::new(),
        }
    }

    pub(crate) fn engine(&self) -> &GpuUiEngine {
        &self.engine
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn engine_mut(&mut self) -> &mut GpuUiEngine {
        &mut self.engine
    }

    pub(crate) fn set_locale(&mut self, locale: &str) -> bool {
        self.engine.text.set_locale(locale)
    }

    pub(crate) fn set_custom_font(&mut self, custom_font: Option<&str>) -> bool {
        self.engine.text.set_custom_font(custom_font)
    }

    pub(crate) fn set_ruby_service(
        &mut self,
        ruby_service: Option<std::sync::Arc<vrcs_core::ruby::RubyService>>,
    ) {
        self.engine.set_ruby_service(ruby_service);
    }

    /// Renders `state` into a validated `(SurfaceLayout, DrawList)` pair.
    pub(crate) fn render_surface(
        &mut self,
        surface_id: SurfaceId,
        state: &SurfaceState,
        runtime: &mut SurfaceRuntimeState,
        prev_layout: Option<&SurfaceLayout>,
        now: Instant,
    ) -> Result<(SurfaceLayout, DrawList), String> {
        render_and_validate(
            &mut self.engine,
            surface_id,
            state,
            runtime,
            prev_layout,
            now,
        )
    }
}

/// Builds the wrist menu `SurfaceView::Menu` shared by production `ui_runtime` and preview.
pub(crate) fn build_menu_view(
    controls: &ControlSnapshot,
    players: &player_display::View,
    items: &[vrcs_core::WristMenuItemId],
    players_open: bool,
    hold_progress: Option<f32>,
    openxr_settings: bool,
    edit_mode: Option<EditSurfaceOverlay>,
) -> SurfaceView {
    let mut menu_controls = controls.clone();
    if openxr_settings {
        menu_controls
            .labels
            .insert("settings_available".into(), "1".into());
    }
    SurfaceView::Menu {
        controls: menu_controls,
        players_open,
        players_title: players.labels.get("title").cloned().unwrap_or_default(),
        items: items.to_vec(),
        hold_progress,
        edit_mode,
    }
}

/// Builds the wrist menu secondary panel `SurfaceView::MenuPanel`.
pub(crate) fn build_menu_panel_view(
    dark: bool,
    players: &player_display::View,
    ui: &wrist_menu::Ui,
) -> SurfaceView {
    SurfaceView::MenuPanel {
        dark,
        players: players.clone(),
        ui: ui.clone(),
    }
}

/// Resolves the hit region ID for `point` on `surface` given `layout`, `edit_mode`,
/// and any currently active slider region on `Surface::MenuPanel`.
pub(crate) fn resolve_hit_region(
    surface: Surface,
    layout: &SurfaceLayout,
    point: [f32; 2],
    edit_mode: bool,
    active_slider: Option<u8>,
) -> Option<u8> {
    if edit_mode {
        match surface {
            Surface::Menu => Some(if layout.hit(point) == Some(60) { 60 } else { 0 }),
            Surface::Dialogue | Surface::Headset => {
                Some(if layout.hit(point) == Some(1) { 1 } else { 0 })
            }
            Surface::EditToolbar => Some(layout.hit(point).unwrap_or(0)),
            Surface::Reader | Surface::MenuPanel => None,
        }
    } else {
        match surface {
            Surface::Menu | Surface::Dialogue | Surface::Reader => layout.hit(point),
            Surface::MenuPanel => active_slider.or_else(|| layout.hit(point)),
            Surface::Headset | Surface::EditToolbar => None,
        }
    }
}

/// Output of stepping the shared interaction `Router` with optional long-press recenter.
pub(crate) struct RouterStep {
    pub(crate) output: Output,
    pub(crate) hold_progress: Option<f32>,
}

/// Advances `router` for one tick and appends any triggered long-press recenter event.
pub(crate) fn step_router(
    router: &mut Router,
    samples: &[Sample],
    keys: &[Key],
    edit_mode: bool,
    can_recenter: bool,
    now: Instant,
) -> RouterStep {
    let mut output = router.step_mode(samples, keys, edit_mode);
    if can_recenter && let Some(event) = router.long_press(now) {
        output.events.push(event);
    }
    let hold_progress = can_recenter.then(|| router.hold_progress(now)).flatten();
    RouterStep {
        output,
        hold_progress,
    }
}

/// Maps an `EditToolbar` region ID to its corresponding `EditToolbarAction`.
pub(crate) fn edit_toolbar_action(region: u8) -> Option<EditToolbarAction> {
    match region {
        1 => Some(EditToolbarAction::ToggleAutoLevel),
        2 => Some(EditToolbarAction::ToggleFaceHead),
        3 => Some(EditToolbarAction::ToggleVisible(EditTarget::Headset)),
        4 => Some(EditToolbarAction::ToggleVisible(EditTarget::Wrist)),
        5 => Some(EditToolbarAction::ToggleVisible(EditTarget::WristMenu)),
        6 => Some(EditToolbarAction::ResetSelected),
        7 => Some(EditToolbarAction::ResetAll),
        8 => Some(EditToolbarAction::Cancel),
        9 => Some(EditToolbarAction::Save),
        _ => None,
    }
}

/// Outcome of routing a single interaction `Event` in layout-edit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayoutEditEventOutcome {
    /// No state transition occurred.
    None,
    /// Started resizing `target` (region `resize_region`).
    StartedResize {
        target: EditTarget,
        resize_region: u8,
    },
    /// Started moving `target`.
    StartedMove { target: GrabTarget },
    /// Released an active grab.
    Released,
    /// Cancelled an active grab.
    Cancelled,
    /// Pressed a button on the edit toolbar.
    ToolbarPressed(u8),
    /// Activated a toolbar action on button release.
    ToolbarAction(EditToolbarAction),
    /// Released a toolbar button that had no mapped action.
    ToolbarReleased,
}

/// Routes a single layout-edit `Event` against `edit`, invoking `begin_resize`,
/// `begin_move`, `end_grab`, or `cancel_grab` as appropriate.
pub(crate) fn route_layout_edit_event(
    edit: &mut LayoutEditSession,
    event: Event,
    head: Option<Pose>,
    ctrl_pose: Option<Pose>,
    ray_pose: Option<Pose>,
    panel_world: Option<Pose>,
) -> LayoutEditEventOutcome {
    match event.kind {
        Kind::Grab => match (event.hit.key.surface, event.hit.region) {
            (Surface::Headset, 1) => {
                if let (Some(ray), Some(panel)) = (ray_pose, panel_world)
                    && edit.begin_resize(EditTarget::Headset, event.device, ray, panel)
                {
                    LayoutEditEventOutcome::StartedResize {
                        target: EditTarget::Headset,
                        resize_region: 1,
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            (Surface::Headset, _) => {
                if let (Some(ctrl), Some(panel)) = (ctrl_pose, panel_world)
                    && edit.begin_move(
                        GrabTarget::Component(EditTarget::Headset),
                        event.device,
                        ctrl,
                        panel,
                    )
                {
                    LayoutEditEventOutcome::StartedMove {
                        target: GrabTarget::Component(EditTarget::Headset),
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            (Surface::Dialogue, 1) => {
                if let (Some(ray), Some(panel)) = (ray_pose, panel_world)
                    && edit.begin_resize(EditTarget::Wrist, event.device, ray, panel)
                {
                    LayoutEditEventOutcome::StartedResize {
                        target: EditTarget::Wrist,
                        resize_region: 1,
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            (Surface::Dialogue, _) => {
                if let (Some(ctrl), Some(panel)) = (ctrl_pose, panel_world)
                    && edit.begin_move(
                        GrabTarget::Component(EditTarget::Wrist),
                        event.device,
                        ctrl,
                        panel,
                    )
                {
                    LayoutEditEventOutcome::StartedMove {
                        target: GrabTarget::Component(EditTarget::Wrist),
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            (Surface::Menu, 60) => {
                if let (Some(ray), Some(panel)) = (ray_pose, panel_world)
                    && edit.begin_resize(EditTarget::WristMenu, event.device, ray, panel)
                {
                    LayoutEditEventOutcome::StartedResize {
                        target: EditTarget::WristMenu,
                        resize_region: 60,
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            (Surface::Menu, _) => {
                if let (Some(ctrl), Some(panel)) = (ctrl_pose, panel_world)
                    && edit.begin_move(
                        GrabTarget::Component(EditTarget::WristMenu),
                        event.device,
                        ctrl,
                        panel,
                    )
                {
                    LayoutEditEventOutcome::StartedMove {
                        target: GrabTarget::Component(EditTarget::WristMenu),
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            (Surface::EditToolbar, _) => {
                if let (Some(ctrl), Some(panel)) = (ctrl_pose, edit.toolbar_pose)
                    && edit.begin_move(GrabTarget::Toolbar, event.device, ctrl, panel)
                {
                    LayoutEditEventOutcome::StartedMove {
                        target: GrabTarget::Toolbar,
                    }
                } else {
                    LayoutEditEventOutcome::None
                }
            }
            _ => LayoutEditEventOutcome::None,
        },
        Kind::Release => {
            edit.end_grab(event.device, head);
            LayoutEditEventOutcome::Released
        }
        Kind::Cancel => {
            if edit.grabbing_device() == Some(event.device) {
                edit.cancel_grab();
            }
            LayoutEditEventOutcome::Cancelled
        }
        Kind::Down if event.hit.key.surface == Surface::EditToolbar => {
            LayoutEditEventOutcome::ToolbarPressed(event.hit.region)
        }
        Kind::Up if event.hit.key.surface == Surface::EditToolbar => {
            match edit_toolbar_action(event.hit.region) {
                Some(action) => LayoutEditEventOutcome::ToolbarAction(action),
                None => LayoutEditEventOutcome::ToolbarReleased,
            }
        }
        _ => LayoutEditEventOutcome::None,
    }
}

/// Routes a `Surface::Dialogue` interaction event against `placement`.
pub(crate) fn route_dialogue_event(
    placement: &mut Placement,
    event: Event,
    controller: Option<Pose>,
    panel_pose: Option<Pose>,
) -> Option<Request> {
    match event.kind {
        Kind::Grab if !placement.busy() => {
            if let (Some(controller), Some(panel)) = (controller, panel_pose) {
                placement.grab(event.device, controller, panel);
            }
            None
        }
        Kind::Release => placement.release(event.device),
        Kind::Cancel => {
            placement.cancel_drag();
            None
        }
        Kind::Up if !placement.busy() => match event.hit.region {
            1 => placement.set_mode(Mode::Wrist, None),
            2 => placement.set_mode(Mode::World, panel_pose),
            3 => {
                let enabled = !placement.follow_view();
                placement.set_follow_view(enabled)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Outcome of routing a `Surface::Menu` or `Surface::MenuPanel` event.
pub(crate) enum MenuEventOutcome {
    Pressed(u8),
    LongPress,
    Command(Option<wrist_menu::Command>),
    Cleared,
}

/// Routes a `Surface::Menu` or `Surface::MenuPanel` event using `layout`.
pub(crate) fn route_menu_event(event: Event, layout: Option<&SurfaceLayout>) -> MenuEventOutcome {
    match event.kind {
        Kind::Down => MenuEventOutcome::Pressed(event.hit.region),
        Kind::LongPress if event.hit.key.surface == Surface::Menu => MenuEventOutcome::LongPress,
        Kind::Up => MenuEventOutcome::Command(
            layout.and_then(|layout| layout.menu_action(event.hit.region, event.hit.point)),
        ),
        _ => MenuEventOutcome::Cleared,
    }
}

/// Shared 6-DoF drag state for world-anchored reader / vision panels.
#[cfg(any(all(windows, debug_assertions, feature = "vr-preview"), test))]
#[derive(Clone, Copy)]
pub(crate) struct SurfaceDrag {
    relative: Pose,
    pub(crate) pose: Pose,
}

#[cfg(any(all(windows, debug_assertions, feature = "vr-preview"), test))]
impl SurfaceDrag {
    pub(crate) fn begin(controller: Pose, panel: Pose) -> Self {
        Self {
            relative: transform::compose(transform::inverse(controller), panel),
            pose: panel,
        }
    }

    pub(crate) fn update(&mut self, controller: Pose) -> Pose {
        self.pose = transform::compose(controller, self.relative);
        self.pose
    }
}

/// Translates a `Surface::Reader` interaction event into an `ocr_wrist::LaserEvent`.
#[cfg(any(windows, linux_vr))]
pub(crate) fn reader_laser_event(
    kind: Kind,
    device: u32,
    point: [f32; 2],
) -> super::ocr_wrist::LaserEvent {
    use super::ocr_wrist::LaserEvent;
    let scaled = point.map(|v| v * SurfaceId::Reader.size().0 as f32);
    match kind {
        Kind::Down => LaserEvent::Down {
            device,
            point: scaled,
        },
        Kind::Up => LaserEvent::Up {
            device,
            point: scaled,
        },
        Kind::Grab => LaserEvent::Grab { device },
        Kind::Release => LaserEvent::Release { device },
        Kind::Cancel => LaserEvent::Cancel { device },
        _ => LaserEvent::Leave,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::vr_overlay::interaction::Hit;
    use crate::vr_overlay::surface_protocol::Region;
    use vrcs_core::VrOverlayConfig;

    fn sample_key(surface: Surface) -> Key {
        Key {
            surface,
            generation: 1,
            revision: 1,
        }
    }

    #[test]
    fn valid_pointer_point_respects_bounds_and_finiteness() {
        assert!(is_valid_pointer_point([0.0, 0.5], false));
        assert!(!is_valid_pointer_point([1.0, 0.5], false));
        assert!(is_valid_pointer_point([1.0, 0.5], true));
        assert!(!is_valid_pointer_point([-0.01, 0.5], true));
        assert!(!is_valid_pointer_point([f32::NAN, 0.5], true));
        assert!(!is_valid_pointer_point([f32::INFINITY, 0.5], true));
    }

    #[test]
    fn update_surface_state_preserves_scroll_key_across_same_scroll_view() {
        let mut slot = None;
        let view1 = build_menu_panel_view(
            true,
            &player_display::View::default(),
            &wrist_menu::Ui::default(),
        );
        let (k1, dirty1) = update_surface_state(&mut slot, 1, view1.clone(), None, None);
        assert!(dirty1);
        assert_eq!(
            k1,
            SurfaceKey {
                generation: 1,
                revision: 1
            }
        );

        // Same layout + same feedback -> not dirty, same key.
        let (k2, dirty2) = update_surface_state(&mut slot, 1, view1.clone(), None, None);
        assert!(!dirty2);
        assert_eq!(k2, k1);

        // Feedback change only -> dirty, same key.
        let (k3, dirty3) = update_surface_state(&mut slot, 1, view1, Some(2), None);
        assert!(dirty3);
        assert_eq!(k3, k1);
        assert_eq!(slot.as_ref().unwrap().hovered, Some(2));
    }

    #[test]
    fn driver_renders_and_validates_menu_and_panel_views() {
        let mut driver = VrUiDriver::new();
        let mut controls = ControlSnapshot::default();
        controls.items[0].label = "Dialogue".into();
        controls.items[0].available = true;
        let players = player_display::View::default();
        let view = build_menu_view(
            &controls,
            &players,
            &vrcs_core::DEFAULT_WRIST_MENU_ITEMS,
            false,
            None,
            true,
            None,
        );
        if let SurfaceView::Menu { controls: c, .. } = &view {
            assert_eq!(
                c.labels.get("settings_available").map(String::as_str),
                Some("1")
            );
        } else {
            panic!("expected SurfaceView::Menu");
        }

        let mut slot = None;
        update_surface_state(&mut slot, 1, view, None, None);
        let mut runtime = SurfaceRuntimeState::default();
        let (layout, draw) = driver
            .render_surface(
                SurfaceId::Menu,
                slot.as_ref().unwrap(),
                &mut runtime,
                None,
                Instant::now(),
            )
            .expect("menu render and validate");
        assert!(draw.width > 0 && draw.height > 0);
        assert!(!layout.regions.is_empty());

        let panel_view = build_menu_panel_view(true, &players, &wrist_menu::Ui::default());
        let mut panel_slot = None;
        update_surface_state(&mut panel_slot, 1, panel_view, None, None);
        let mut panel_rt = SurfaceRuntimeState::default();
        let (_panel_layout, panel_draw) = driver
            .render_surface(
                SurfaceId::MenuPanel,
                panel_slot.as_ref().unwrap(),
                &mut panel_rt,
                None,
                Instant::now(),
            )
            .expect("menu panel render and validate");
        assert!(panel_draw.width > 0 && panel_draw.height > 0);
    }

    #[test]
    fn resolve_hit_region_handles_normal_slider_and_edit_modes() {
        let layout = SurfaceLayout {
            key: SurfaceKey {
                generation: 1,
                revision: 1,
            },
            regions: vec![
                Region {
                    id: 1,
                    bounds: [0.0, 0.0, 0.2, 0.2],
                    circle: false,
                    dashboard: None,
                    menu: None,
                },
                Region {
                    id: 60,
                    bounds: [0.8, 0.8, 1.0, 1.0],
                    circle: false,
                    dashboard: None,
                    menu: None,
                },
            ],
            menu_bounds: None,
            panels: Vec::new(),
            page_count: 1,
            unplaced: Vec::new(),
            capture_bounds: None,
        };

        // Normal mode
        assert_eq!(
            resolve_hit_region(Surface::Menu, &layout, [0.1, 0.1], false, None),
            Some(1)
        );
        assert_eq!(
            resolve_hit_region(Surface::Menu, &layout, [0.5, 0.5], false, None),
            None
        );
        assert_eq!(
            resolve_hit_region(Surface::MenuPanel, &layout, [0.5, 0.5], false, Some(42)),
            Some(42)
        );
        assert_eq!(
            resolve_hit_region(Surface::Headset, &layout, [0.1, 0.1], false, None),
            None
        );

        // Edit mode
        assert_eq!(
            resolve_hit_region(Surface::Menu, &layout, [0.9, 0.9], true, None),
            Some(60)
        );
        assert_eq!(
            resolve_hit_region(Surface::Menu, &layout, [0.5, 0.5], true, None),
            Some(0)
        );
        assert_eq!(
            resolve_hit_region(Surface::Dialogue, &layout, [0.1, 0.1], true, None),
            Some(1)
        );
        assert_eq!(
            resolve_hit_region(Surface::Headset, &layout, [0.5, 0.5], true, None),
            Some(0)
        );
        assert_eq!(
            resolve_hit_region(Surface::EditToolbar, &layout, [0.1, 0.1], true, None),
            Some(1)
        );
        assert_eq!(
            resolve_hit_region(Surface::EditToolbar, &layout, [0.5, 0.5], true, None),
            Some(0)
        );
        assert_eq!(
            resolve_hit_region(Surface::Reader, &layout, [0.1, 0.1], true, None),
            None
        );
    }

    #[test]
    fn step_router_emits_long_press_and_hold_progress_when_recenter_allowed() {
        let mut router = Router::default();
        let key = sample_key(Surface::Menu);
        let hit = Hit {
            key,
            region: 0,
            point: [0.5, 0.5],
            distance: 1.0,
        };
        let idle = Sample {
            device: 1,
            trigger: Some(false),
            grip: Some(false),
            hit: Some(hit),
        };
        let down = Sample {
            trigger: Some(true),
            ..idle
        };
        let t0 = Instant::now();
        let step0 = step_router(&mut router, &[idle], &[key], false, true, t0);
        assert!(step0.output.events.is_empty());
        assert!(step0.hold_progress.is_none());

        let step1 = step_router(&mut router, &[down], &[key], false, true, t0);
        assert_eq!(step1.output.events.len(), 1);
        assert_eq!(step1.output.events[0].kind, Kind::Down);
        assert!(step1.hold_progress.is_some());

        let step2 = step_router(
            &mut router,
            &[down],
            &[key],
            false,
            true,
            t0 + Duration::from_millis(700),
        );
        assert_eq!(step2.output.events.len(), 1);
        assert_eq!(step2.output.events[0].kind, Kind::LongPress);
    }

    #[test]
    fn route_layout_edit_event_handles_move_release_and_toolbar_actions() {
        let mut edit = LayoutEditSession::default();
        let head = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.6, 0.0]);
        let ctrl = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.2, -0.5]);
        edit.enter(&VrOverlayConfig::default(), false, Some(head));

        let panel = edit.headset_world_pose(head);
        let grab = Event {
            device: 1,
            hit: Hit {
                key: sample_key(Surface::Headset),
                region: 0,
                point: [0.5, 0.5],
                distance: 1.0,
            },
            kind: Kind::Grab,
        };
        assert_eq!(
            route_layout_edit_event(&mut edit, grab, Some(head), Some(ctrl), None, panel),
            LayoutEditEventOutcome::StartedMove {
                target: GrabTarget::Component(EditTarget::Headset),
            }
        );
        assert_eq!(edit.grabbing_device(), Some(1));

        let release = Event {
            kind: Kind::Release,
            ..grab
        };
        assert_eq!(
            route_layout_edit_event(&mut edit, release, Some(head), Some(ctrl), None, panel),
            LayoutEditEventOutcome::Released
        );
        assert_eq!(edit.grabbing_device(), None);

        let save_up = Event {
            device: 1,
            hit: Hit {
                key: sample_key(Surface::EditToolbar),
                region: 9,
                point: [0.9, 0.5],
                distance: 1.0,
            },
            kind: Kind::Up,
        };
        assert_eq!(
            route_layout_edit_event(&mut edit, save_up, Some(head), None, None, None),
            LayoutEditEventOutcome::ToolbarAction(EditToolbarAction::Save)
        );
    }

    #[test]
    fn route_dialogue_event_handles_mode_and_follow_view() {
        let mut placement = Placement::default();
        let head = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.6, 0.0]);
        let panel = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.4, -1.0]);
        placement.update_head(head);

        let to_world = Event {
            device: 1,
            hit: Hit {
                key: sample_key(Surface::Dialogue),
                region: 2,
                point: [0.5, 0.1],
                distance: 1.0,
            },
            kind: Kind::Up,
        };
        let req = route_dialogue_event(&mut placement, to_world, None, Some(panel))
            .expect("world request");
        assert_eq!(req.mode, Mode::World);
        assert!(placement.busy());
        placement.resolve(req.id, true, None);

        let toggle_follow = Event {
            hit: Hit {
                region: 3,
                ..to_world.hit
            },
            ..to_world
        };
        let req = route_dialogue_event(&mut placement, toggle_follow, None, Some(panel))
            .expect("follow request");
        assert!(req.follow_view);
    }

    #[test]
    fn surface_drag_preserves_initial_relative_pose() {
        let ctrl0 = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.0, -0.5]);
        let panel0 = transform::matrix(0.0, 0.0, 0.0, [0.0, 1.2, -1.0]);
        let mut drag = SurfaceDrag::begin(ctrl0, panel0);
        let ctrl1 = transform::matrix(0.0, 0.0, 0.0, [0.5, 1.0, -0.5]);
        let panel1 = drag.update(ctrl1);
        assert!((panel1[0][3] - 0.5).abs() < 1e-4);
        assert!((panel1[1][3] - 1.2).abs() < 1e-4);
        assert!((panel1[2][3] + 1.0).abs() < 1e-4);
    }
}
