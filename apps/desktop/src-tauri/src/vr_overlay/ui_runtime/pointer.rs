use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager as _};
use vrcs_core::VrOverlayConfig;

use super::UiRuntime;
use super::state::{Pointer, UiTick};
use super::visibility::{TickContext, VisibilitySnapshot};
use crate::vr_overlay::backend::{Backend, BackendKind, CursorTarget, OverlayKind};
use crate::vr_overlay::interaction::{Event, Hit, Key, Sample, Surface};
use crate::vr_overlay::ocr_wrist::LaserEvent;
use crate::vr_overlay::placement::Mode;
use crate::vr_overlay::pose::{DeviceId, PointerId, PointerInput};
use crate::vr_overlay::surface::SurfaceHub;
use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceLayout, SurfaceView};
use crate::vr_overlay::wrist_menu;

pub(super) struct InteractionTargets {
    pub(super) menu_view: Option<SurfaceView>,
    pub(super) menu_panel_view: Option<SurfaceView>,
    pub(super) menu_layout: Option<Arc<SurfaceLayout>>,
    pub(super) menu_panel_layout: Option<Arc<SurfaceLayout>>,
    pub(super) dialogue_layout: Option<Arc<SurfaceLayout>>,
    pub(super) reader_layout: Option<Arc<SurfaceLayout>>,
    pub(super) headset_layout: Option<Arc<SurfaceLayout>>,
    pub(super) toolbar_layout: Option<Arc<SurfaceLayout>>,
    pub(super) pointer_layouts: [Option<Arc<SurfaceLayout>>; 6],
    pub(super) keys: Vec<Key>,
    pub(super) input_allowed: bool,
    pub(super) can_recenter: bool,
}

pub(super) struct RoutedPointer {
    pub(super) inputs: Vec<PointerInput>,
    pub(super) events: Vec<Event>,
    pub(super) laser_events: Vec<LaserEvent>,
    pub(super) hovered: Option<u8>,
    pub(super) menu_panel_hovered: Option<u8>,
    pub(super) hold_progress: Option<f32>,
    pub(super) ui_focus: bool,
}

pub(super) fn pointer_overlay(surface: Surface) -> (OverlayKind, SurfaceId) {
    match surface {
        Surface::Headset => (OverlayKind::Headset, SurfaceId::Headset),
        Surface::Menu => (OverlayKind::WristMenu, SurfaceId::Menu),
        Surface::MenuPanel => (OverlayKind::WristMenuPanel, SurfaceId::MenuPanel),
        Surface::Dialogue => (OverlayKind::Wrist, SurfaceId::Dialogue),
        Surface::Reader => (OverlayKind::OcrWrist, SurfaceId::Reader),
        Surface::EditToolbar => (OverlayKind::EditToolbar, SurfaceId::EditToolbar),
    }
}

pub(super) fn surface_index(surface: Surface) -> usize {
    match surface {
        Surface::Menu => 0,
        Surface::Dialogue => 1,
        Surface::Reader => 2,
        Surface::Headset => 3,
        Surface::EditToolbar => 4,
        Surface::MenuPanel => 5,
    }
}

pub(super) fn nearest_pointer(
    pointers: impl Iterator<Item = Pointer>,
    layouts: &[Option<Arc<SurfaceLayout>>; 6],
) -> Option<Pointer> {
    pointers
        .filter(|pointer| {
            layouts[surface_index(pointer.key.surface)]
                .as_ref()
                .is_some_and(|layout| layout.pointer_contains(pointer.point))
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}

// Viewport heights per second, capped to avoid jumps after a stalled tick.
pub(super) fn scroll_delta(axis: f32, elapsed: Duration) -> f32 {
    -axis * elapsed.as_secs_f32().min(0.05) * 1.5
}

impl UiRuntime {
    fn probe_device_pointer(
        &self,
        backend: &Backend,
        layouts: &[Option<Arc<SurfaceLayout>>; 6],
        device: DeviceId,
        pointer: PointerId,
        scroll_y: f32,
    ) -> Option<Option<Pointer>> {
        let ray = backend.pointer_pose(pointer)?;
        if self.pointer.origin != Some(ray.space) {
            return None;
        }
        Some(nearest_pointer(
            self.pointer
                .targets
                .iter()
                .filter(|(_, _, bound)| *bound != Some(device.0))
                .filter_map(|&(kind, key, _)| {
                    let hit = backend.intersect(kind, device, ray)?;
                    Some(Pointer {
                        device: device.0,
                        key,
                        point: hit.point,
                        position: hit.position,
                        distance: hit.distance,
                        scroll_y,
                        origin: ray.space,
                        panel: hit.panel,
                        panel_width: hit.panel_width,
                    })
                }),
            layouts,
        ))
    }

    fn finish_pointer_selection(&mut self, pointers: Vec<Pointer>) {
        let candidates: Vec<_> = pointers.iter().map(|p| (p.device, p.distance)).collect();
        let device = self.pointer.router.select_pointer_device(&candidates);
        self.pointer.active = pointers.into_iter().find(|p| Some(p.device) == device);
    }

    fn sample_pointer(
        &mut self,
        backend: &Backend,
        layouts: &[Option<Arc<SurfaceLayout>>; 6],
    ) -> Vec<PointerInput> {
        let mut inputs = backend.pointer_inputs();
        let mut pointers = Vec::with_capacity(inputs.len());
        inputs.retain(|input| {
            match self.probe_device_pointer(
                backend,
                layouts,
                input.device,
                input.pointer,
                input.scroll_y,
            ) {
                None => false,
                Some(hit) => {
                    if let Some(pointer) = hit {
                        pointers.push(pointer);
                    }
                    true
                }
            }
        });
        self.pointer.devices.clear();
        self.pointer
            .devices
            .extend(inputs.iter().map(|input| (input.device, input.pointer)));
        self.finish_pointer_selection(pointers);
        inputs
    }

    pub fn sync_cursor(&mut self, app: &AppHandle, backend: &mut Backend) {
        let target = self.pointer.active.map(|p| {
            let (kind, surface) = pointer_overlay(p.key.surface);
            CursorTarget {
                kind,
                position: p.position,
                origin: p.origin,
                panel: p.panel,
                panel_width: p.panel_width,
                texture_width: surface.size().0,
            }
        });
        match backend.update_cursor(target) {
            Ok(()) => self.pointer.cursor_error = None,
            Err(error) => {
                if self.pointer.cursor_error.as_ref() != Some(&error) {
                    tracing::warn!(%error, "VR cursor unavailable");
                }
                self.pointer.cursor_error = Some(error);
            }
        }
        let slider_point = if self.menu.visible && self.menu.ui.page != wrist_menu::Page::Home {
            self.menu.panel_pressed.and_then(|region| {
                let surfaces = app.state::<SurfaceHub>();
                let layout = surfaces.pointer_layout(SurfaceId::MenuPanel)?;
                if !matches!(
                    layout.menu_command(region),
                    Some(wrist_menu::Command::Slider(_))
                ) {
                    return None;
                }
                self.pointer
                    .active
                    .filter(|pointer| pointer.key.surface == Surface::MenuPanel)
                    .map(|pointer| pointer.point)
            })
        } else {
            None
        };
        if let Err(error) = app
            .state::<SurfaceHub>()
            .point(app, SurfaceId::MenuPanel, slider_point)
        {
            tracing::debug!(%error, "VR menu panel pointer unavailable");
        }
    }

    /// Updates only the shared cursor; panel content stays on the regular render tick.
    pub fn update_pointer(&mut self, app: &AppHandle, backend: &mut Backend) {
        if self.pointer.targets.is_empty()
            || self.pointer.devices.is_empty()
            || backend.system_dashboard_visible()
            || backend.ocr_tracking().is_err()
        {
            self.pointer.active = None;
        } else {
            let surfaces = app.state::<SurfaceHub>();
            let layouts = [
                surfaces.pointer_layout(SurfaceId::Menu),
                surfaces.pointer_layout(SurfaceId::Dialogue),
                surfaces.pointer_layout(SurfaceId::Reader),
                surfaces.pointer_layout(SurfaceId::Headset),
                surfaces.pointer_layout(SurfaceId::EditToolbar),
                surfaces.pointer_layout(SurfaceId::MenuPanel),
            ];
            let mut pointers = Vec::with_capacity(self.pointer.devices.len());
            for &(device, pointer) in &self.pointer.devices {
                if let Some(Some(pointer)) =
                    self.probe_device_pointer(backend, &layouts, device, pointer, 0.0)
                {
                    pointers.push(pointer);
                }
            }
            self.finish_pointer_selection(pointers);
        }
        self.sync_cursor(app, backend);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_interaction_targets(
        &mut self,
        app: &AppHandle,
        backend: &Backend,
        config: &VrOverlayConfig,
        ctx: &TickContext,
        vis: &VisibilitySnapshot,
        tick: &UiTick,
    ) -> InteractionTargets {
        let (view, _, _, _) = ctx.snapshot.as_ref();
        let active_menu_cfg = ctx
            .edit_draft
            .as_ref()
            .map(|d| &d.wrist_menu)
            .unwrap_or(&config.wrist_menu);
        let surfaces = app.state::<SurfaceHub>();
        let menu_layout = surfaces.layout(SurfaceId::Menu);
        let menu_panel_layout = surfaces.layout(SurfaceId::MenuPanel);
        let dialogue_layout = surfaces.layout(SurfaceId::Dialogue);
        let reader_layout = surfaces.layout(SurfaceId::Reader);
        let headset_layout = surfaces.layout(SurfaceId::Headset);
        let toolbar_layout = surfaces.layout(SurfaceId::EditToolbar);
        let pointer_layouts = [
            surfaces.pointer_layout(SurfaceId::Menu),
            surfaces.pointer_layout(SurfaceId::Dialogue),
            surfaces.pointer_layout(SurfaceId::Reader),
            surfaces.pointer_layout(SurfaceId::Headset),
            surfaces.pointer_layout(SurfaceId::EditToolbar),
            surfaces.pointer_layout(SurfaceId::MenuPanel),
        ];
        let players_open = !ctx.edit_active && self.menu.ui.page != wrist_menu::Page::Home;
        let (menu_view, menu_panel_view) =
            self.build_menu_views(backend, ctx, tick, active_menu_cfg, players_open);
        let bridge = crate::vr_overlay::sync::lock_unpoisoned(&self.layout.bridge);
        let placement = bridge.placement();
        let [
            menu_key,
            menu_panel_key,
            dialogue_key,
            reader_key,
            headset_key,
            toolbar_key,
        ] = self.build_surface_keys(
            &surfaces,
            ctx.edit_active,
            placement.revision(),
            tick.reader_revision,
            menu_layout.as_deref(),
            menu_panel_layout.as_deref(),
        );
        let menu_input_ready = if ctx.edit_active {
            self.menu.visible
        } else {
            self.menu.fade.input_allowed(self.menu.visible)
        };
        let dialogue_input_ready = if ctx.edit_active {
            self.dialogue.visible
        } else {
            self.dialogue_input_allowed(tick.dialogue_retention)
        };
        let keys = self.collect_active_keys(
            backend,
            ctx,
            placement,
            menu_input_ready,
            dialogue_input_ready,
            players_open,
            menu_key,
            menu_panel_key,
            dialogue_key,
            reader_key,
            headset_key,
            toolbar_key,
            menu_view.as_ref(),
            menu_panel_view.as_ref(),
            menu_layout.is_some(),
            menu_panel_layout.is_some(),
            dialogue_layout.is_some(),
            reader_layout.is_some(),
            headset_layout.is_some(),
            toolbar_layout.is_some(),
            tick.content_owns_input,
        );
        let input_allowed = !ctx.dashboard
            && !tick.content_owns_input
            && ctx.owner_active
            && ctx.tracking.is_some();
        self.pointer.targets = Self::build_pointer_targets(
            backend,
            ctx.edit_active,
            input_allowed,
            menu_input_ready,
            dialogue_input_ready,
            players_open,
            placement,
            self.dialogue.revision,
            vis,
            menu_key,
            menu_panel_key,
            dialogue_key,
            reader_key,
            headset_key,
            toolbar_key,
            &pointer_layouts,
        );
        let can_recenter = !ctx.edit_active
            && placement.display_mode() == Mode::World
            && !placement.busy()
            && view.items[0].requested
            && active_menu_cfg
                .items
                .contains(&vrcs_core::WristMenuItemId::Wrist);
        InteractionTargets {
            menu_view,
            menu_panel_view,
            menu_layout,
            menu_panel_layout,
            dialogue_layout,
            reader_layout,
            headset_layout,
            toolbar_layout,
            pointer_layouts,
            keys,
            input_allowed,
            can_recenter,
        }
    }

    fn build_surface_keys(
        &self,
        surfaces: &SurfaceHub,
        edit_active: bool,
        placement_revision: u64,
        reader_revision: u64,
        menu_layout: Option<&SurfaceLayout>,
        menu_panel_layout: Option<&SurfaceLayout>,
    ) -> [Key; 6] {
        let generation = |surface| {
            let local = match surface {
                SurfaceId::Menu => self.menu.generation,
                SurfaceId::Dialogue => self.dialogue.generation,
                _ => self.snapshot.generation,
            };
            (local << 32) | u64::from(surfaces.generation(surface))
        };
        [
            Key {
                surface: Surface::Menu,
                generation: generation(SurfaceId::Menu),
                revision: if edit_active {
                    1
                } else {
                    menu_layout.map_or(0, |layout| u64::from(layout.key.revision))
                },
            },
            Key {
                surface: Surface::MenuPanel,
                generation: generation(SurfaceId::MenuPanel),
                revision: menu_panel_layout.map_or(0, |layout| u64::from(layout.key.revision)),
            },
            Key {
                surface: Surface::Dialogue,
                generation: generation(SurfaceId::Dialogue),
                revision: if edit_active { 1 } else { placement_revision },
            },
            Key {
                surface: Surface::Reader,
                generation: generation(SurfaceId::Reader),
                revision: reader_revision,
            },
            Key {
                surface: Surface::Headset,
                generation: generation(SurfaceId::Headset),
                revision: 1,
            },
            Key {
                surface: Surface::EditToolbar,
                generation: generation(SurfaceId::EditToolbar),
                revision: 1,
            },
        ]
    }

    fn build_menu_views(
        &self,
        backend: &Backend,
        ctx: &TickContext,
        tick: &UiTick,
        active_menu_cfg: &vrcs_core::VrOverlayWristMenuConfig,
        players_open: bool,
    ) -> (Option<SurfaceView>, Option<SurfaceView>) {
        let (view, players, _, _) = ctx.snapshot.as_ref();
        let menu_view = if self.menu.visible && (tick.business || ctx.edit_active) {
            let mut menu_controls = view.clone();
            if backend.kind() == BackendKind::OpenXr {
                menu_controls
                    .labels
                    .insert("settings_available".into(), "1".into());
            }
            Some(SurfaceView::Menu {
                controls: menu_controls,
                players_open,
                players_title: players.labels.get("title").cloned().unwrap_or_default(),
                items: active_menu_cfg.items.clone(),
                hold_progress: None,
                edit_mode: if ctx.edit_active {
                    tick.menu_edit_overlay.clone()
                } else {
                    None
                },
            })
        } else {
            None
        };
        let menu_panel_view =
            (self.menu.visible && tick.business && players_open).then(|| SurfaceView::MenuPanel {
                dark: view.dark,
                players: players.clone(),
                ui: self.menu.ui.clone(),
            });
        (menu_view, menu_panel_view)
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_active_keys(
        &self,
        backend: &Backend,
        ctx: &TickContext,
        placement: &crate::vr_overlay::placement::Placement,
        menu_input_ready: bool,
        dialogue_input_ready: bool,
        players_open: bool,
        menu_key: Key,
        menu_panel_key: Key,
        dialogue_key: Key,
        reader_key: Key,
        headset_key: Key,
        toolbar_key: Key,
        menu_view: Option<&SurfaceView>,
        menu_panel_view: Option<&SurfaceView>,
        has_menu_layout: bool,
        has_menu_panel_layout: bool,
        has_dialogue_layout: bool,
        has_reader_layout: bool,
        has_headset_layout: bool,
        has_toolbar_layout: bool,
        content_owns_input: bool,
    ) -> Vec<Key> {
        let input_allowed =
            !ctx.dashboard && !content_owns_input && ctx.owner_active && ctx.tracking.is_some();
        if !input_allowed {
            return Vec::new();
        }
        let mut keys = Vec::new();
        if ctx.edit_active {
            if self.menu.visible && backend.visible(OverlayKind::WristMenu) && has_menu_layout {
                keys.push(menu_key);
            }
            if self.dialogue.visible && backend.visible(OverlayKind::Wrist) && has_dialogue_layout {
                keys.push(dialogue_key);
            }
            if ctx.edit_visible[0] && backend.visible(OverlayKind::Headset) && has_headset_layout {
                keys.push(headset_key);
            }
            if ctx.edit_toolbar_pose.is_some()
                && backend.visible(OverlayKind::EditToolbar)
                && has_toolbar_layout
            {
                keys.push(toolbar_key);
            }
        } else {
            if menu_input_ready
                && has_menu_layout
                && self
                    .menu
                    .frame
                    .as_ref()
                    .is_some_and(|frame| menu_view.is_none_or(|view| frame.same_layout(view)))
            {
                keys.push(menu_key);
            }
            if menu_input_ready
                && players_open
                && has_menu_panel_layout
                && self
                    .menu
                    .panel_frame
                    .as_ref()
                    .is_some_and(|frame| menu_panel_view.is_none_or(|view| frame.same_layout(view)))
            {
                keys.push(menu_panel_key);
            }
            if dialogue_input_ready
                && backend.visible(OverlayKind::Wrist)
                && self.dialogue.revision == Some(placement.revision())
                && (has_dialogue_layout || placement.dragging().is_some())
            {
                keys.push(dialogue_key);
            }
            if backend.visible(OverlayKind::OcrWrist) && has_reader_layout {
                keys.push(reader_key);
            }
        }
        keys
    }

    #[allow(clippy::too_many_arguments)]
    fn build_pointer_targets(
        backend: &Backend,
        edit_active: bool,
        input_allowed: bool,
        menu_input_ready: bool,
        dialogue_input_ready: bool,
        players_open: bool,
        placement: &crate::vr_overlay::placement::Placement,
        dialogue_revision: Option<u64>,
        vis: &VisibilitySnapshot,
        menu_key: Key,
        menu_panel_key: Key,
        dialogue_key: Key,
        reader_key: Key,
        headset_key: Key,
        toolbar_key: Key,
        pointer_layouts: &[Option<Arc<SurfaceLayout>>; 6],
    ) -> Vec<(OverlayKind, Key, Option<u32>)> {
        if edit_active {
            [
                (
                    OverlayKind::WristMenu,
                    menu_key,
                    vis.menu_device.map(|d| d.0),
                ),
                (
                    OverlayKind::Wrist,
                    dialogue_key,
                    vis.dialogue_device.map(|d| d.0),
                ),
                (OverlayKind::Headset, headset_key, None),
                (OverlayKind::EditToolbar, toolbar_key, None),
            ]
            .into_iter()
            .filter(|(kind, key, _)| {
                let idx = surface_index(key.surface);
                input_allowed && backend.visible(*kind) && pointer_layouts[idx].is_some()
            })
            .collect()
        } else {
            let pointer_visible = [
                menu_input_ready && backend.visible(OverlayKind::WristMenu),
                dialogue_input_ready
                    && backend.visible(OverlayKind::Wrist)
                    && dialogue_revision == Some(placement.revision()),
                backend.visible(OverlayKind::OcrWrist),
                menu_input_ready && players_open && backend.visible(OverlayKind::WristMenuPanel),
            ];
            [
                (
                    OverlayKind::WristMenu,
                    menu_key,
                    vis.menu_device.map(|device| device.0),
                ),
                (
                    OverlayKind::Wrist,
                    dialogue_key,
                    (placement.display_mode() == Mode::Wrist)
                        .then_some(vis.dialogue_device)
                        .flatten()
                        .map(|device| device.0),
                ),
                (OverlayKind::OcrWrist, reader_key, None),
                (
                    OverlayKind::WristMenuPanel,
                    menu_panel_key,
                    vis.menu_device.map(|device| device.0),
                ),
            ]
            .into_iter()
            .enumerate()
            .filter(|(index, (_, key, _))| {
                let layout_idx = surface_index(key.surface);
                input_allowed && pointer_visible[*index] && pointer_layouts[layout_idx].is_some()
            })
            .map(|(_, target)| target)
            .collect()
        }
    }

    pub(super) fn route_pointer_and_scroll(
        &mut self,
        app: &AppHandle,
        backend: &Backend,
        ctx: &TickContext,
        targets: &InteractionTargets,
        elapsed: Duration,
    ) -> RoutedPointer {
        let inputs = self.sample_pointer(backend, &targets.pointer_layouts);
        let pointer = self.pointer.active;
        let active_slider = if ctx.edit_active {
            None
        } else {
            self.menu.panel_pressed.filter(|&region| {
                targets.menu_panel_layout.as_ref().is_some_and(|layout| {
                    matches!(
                        layout.menu_command(region),
                        Some(wrist_menu::Command::Slider(_))
                    )
                })
            })
        };
        let samples =
            build_pointer_samples(&inputs, pointer, ctx.edit_active, active_slider, targets);
        let was_active = self.pointer.router.active();
        let mut output = self
            .pointer
            .router
            .step_mode(&samples, &targets.keys, ctx.edit_active);
        let now = Instant::now();
        if targets.can_recenter
            && let Some(event) = self.pointer.router.long_press(now)
        {
            output.events.push(event);
        }
        let hold_progress = targets
            .can_recenter
            .then(|| self.pointer.router.hold_progress(now))
            .flatten();
        let ui_focus = was_active || self.pointer.router.active() || pointer.is_some();
        let mut laser_events = Vec::new();
        let hovered = output
            .hover
            .filter(|(_, h)| h.key.surface == Surface::Menu)
            .map(|(_, h)| h.region);
        let menu_panel_hovered = output
            .hover
            .filter(|(_, h)| h.key.surface == Surface::MenuPanel)
            .map(|(_, h)| h.region);
        self.dialogue.hover = output
            .hover
            .filter(|(_, h)| h.key.surface == Surface::Dialogue)
            .map(|(_, h)| h.region);
        self.layout.headset_hover = output
            .hover
            .filter(|(_, h)| h.key.surface == Surface::Headset)
            .map(|(_, h)| h.region);
        self.layout.toolbar_hover = output
            .hover
            .filter(|(_, h)| h.key.surface == Surface::EditToolbar)
            .map(|(_, h)| h.region);
        self.pointer.last_input = now;
        if let Some(pointer) =
            pointer.filter(|p| p.key.surface == Surface::Reader && targets.keys.contains(&p.key))
        {
            laser_events.push(LaserEvent::Move {
                device: pointer.device,
                point: pointer.point.map(|v| v * SurfaceId::Reader.size().0 as f32),
            });
        } else {
            laser_events.push(LaserEvent::Leave);
        }
        if !ctx.edit_active && !was_active && !self.pointer.router.active() {
            let surfaces = app.state::<SurfaceHub>();
            if let Some(pointer) =
                pointer.filter(|p| targets.input_allowed && p.key.surface == Surface::Reader)
                && let Err(error) =
                    surfaces.scroll_reader(app, scroll_delta(pointer.scroll_y, elapsed))
            {
                tracing::debug!(%error, "VR reader scroll unavailable");
            }
            if let Some(pointer) =
                pointer.filter(|p| targets.input_allowed && p.key.surface == Surface::Dialogue)
                && let Err(error) = surfaces.scroll(
                    app,
                    SurfaceId::Dialogue,
                    scroll_delta(pointer.scroll_y, elapsed),
                )
            {
                tracing::debug!(%error, "VR dialogue scroll unavailable");
            }
        }
        RoutedPointer {
            inputs,
            events: output.events,
            laser_events,
            hovered,
            menu_panel_hovered,
            hold_progress,
            ui_focus,
        }
    }
}

fn build_pointer_samples(
    inputs: &[PointerInput],
    pointer: Option<Pointer>,
    edit_active: bool,
    active_slider: Option<u8>,
    targets: &InteractionTargets,
) -> Vec<Sample> {
    inputs
        .iter()
        .map(|input| {
            let hit = pointer
                .filter(|p| p.device == input.device.0)
                .and_then(|p| {
                    let region = if edit_active {
                        match p.key.surface {
                            Surface::Menu => match targets.menu_layout.as_ref()?.hit(p.point) {
                                Some(60) => 60,
                                _ => 0,
                            },
                            Surface::Dialogue => {
                                if targets.dialogue_layout.as_ref()?.hit(p.point) == Some(1) {
                                    1
                                } else {
                                    0
                                }
                            }
                            Surface::Headset => {
                                if targets.headset_layout.as_ref()?.hit(p.point) == Some(1) {
                                    1
                                } else {
                                    0
                                }
                            }
                            Surface::EditToolbar => {
                                targets.toolbar_layout.as_ref()?.hit(p.point).unwrap_or(0)
                            }
                            Surface::Reader | Surface::MenuPanel => return None,
                        }
                    } else {
                        match p.key.surface {
                            Surface::Menu => targets.menu_layout.as_ref()?.hit(p.point)?,
                            Surface::MenuPanel => active_slider
                                .or_else(|| targets.menu_panel_layout.as_ref()?.hit(p.point))?,
                            Surface::Dialogue => targets.dialogue_layout.as_ref()?.hit(p.point)?,
                            Surface::Reader => targets.reader_layout.as_ref()?.hit(p.point)?,
                            Surface::Headset | Surface::EditToolbar => return None,
                        }
                    };
                    Some(Hit {
                        key: p.key,
                        region,
                        point: p.point,
                        distance: p.distance,
                    })
                });
            Sample {
                device: input.device.0,
                trigger: input.trigger,
                grip: input.grip,
                hit,
            }
        })
        .collect()
}
