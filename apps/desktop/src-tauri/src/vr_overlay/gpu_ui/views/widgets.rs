//! Shared GPU UI widget builders used by dashboard and wrist menu views.

use cosmic_text::Align;
use taffy::prelude::*;

use super::single_line_style;
use crate::vr_overlay::dashboard::{DashboardAction, DashboardChoice, DashboardCommand};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, RegionPayload, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::theme::Color;
use crate::vr_overlay::surface_protocol::SurfaceState;
use crate::vr_overlay::wrist_menu::Command;

#[derive(Default, Clone, Copy)]
pub(super) struct BtnOpts {
    pub(super) active: bool,
    pub(super) disabled: bool,
    pub(super) icon: bool,
    pub(super) primary: bool,
    pub(super) danger: bool,
    pub(super) recording: bool,
    pub(super) pill: bool,
    pub(super) transparent: bool,
    pub(super) borderless: bool,
}

pub(super) trait BoxPaintExt {
    fn tap_opacity(self, o: f32) -> Self;
}

impl BoxPaintExt for BoxPaint {
    fn tap_opacity(mut self, o: f32) -> Self {
        self.opacity = o;
        self
    }
}

pub(super) fn add_btn(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    cmd: DashboardCommand,
    style: Style,
    opts: BtnOpts,
    region_seq: &mut u8,
) -> (NodeId, Color) {
    let theme = ui.theme;
    let id = *region_seq;
    *region_seq = region_seq.saturating_add(1);
    let hovered = !opts.disabled && state.hovered == Some(id);
    let pressed = !opts.disabled && state.pressed == Some(id);
    let radius = if opts.pill {
        999.0
    } else if opts.icon {
        12.0
    } else {
        14.0
    };
    let (bg, border, fg) = if opts.primary {
        (
            if hovered || pressed {
                theme.primary_hover
            } else {
                theme.primary
            },
            if hovered || pressed {
                theme.primary_ink
            } else {
                theme.primary
            },
            theme.on_primary,
        )
    } else if opts.recording {
        (
            if hovered || pressed {
                theme.error.mix(theme.surface, 0.22)
            } else {
                theme.error_soft
            },
            theme.error,
            theme.error,
        )
    } else if opts.danger {
        (
            if hovered || pressed {
                theme.error_soft
            } else {
                theme.surface_elevated
            },
            if hovered || pressed {
                theme.error
            } else {
                theme.error.mix(theme.border_strong, 0.45)
            },
            theme.error,
        )
    } else if opts.active {
        (
            theme.primary_soft,
            if hovered || pressed {
                theme.primary_ink
            } else {
                theme.primary_ink.mix(theme.border_strong, 0.50)
            },
            theme.primary_ink,
        )
    } else if opts.transparent {
        (
            if pressed {
                theme.primary_soft
            } else if hovered {
                theme.primary_softer
            } else {
                Color::TRANSPARENT
            },
            if hovered || pressed {
                theme.primary_ink
            } else {
                Color::TRANSPARENT
            },
            if hovered || pressed {
                theme.primary_ink
            } else {
                theme.text_secondary
            },
        )
    } else {
        (
            if pressed {
                theme.primary_soft
            } else if hovered {
                theme.primary_softer
            } else {
                theme.surface_elevated
            },
            if hovered || pressed {
                theme.primary_ink
            } else if opts.borderless {
                Color::TRANSPARENT
            } else {
                theme.border_strong
            },
            theme.text,
        )
    };
    let mut paint = BoxPaint::new().bg(bg).border(2.0, border).radius(radius);
    if hovered || pressed {
        let oc = if opts.recording || opts.danger {
            theme.error
        } else {
            theme.primary_ink
        };
        paint = paint.outline(3.0, -3.0, oc, 0);
    }
    if opts.disabled {
        paint.opacity = 0.42;
    }
    if pressed && !opts.disabled {
        paint.scale = 0.985;
    }
    let node = ui.add_box(parent, style, paint);
    if !opts.disabled {
        ui.set_region(node, RegionPayload::Dashboard(id, cmd));
    }
    (node, fg)
}

pub(super) fn add_toggle_pill(ui: &mut UiBuilder<'_>, parent: NodeId, enabled: bool) {
    let theme = ui.theme;
    let track = ui.add_box(
        parent,
        Style {
            size: Size {
                width: length(52.0),
                height: length(30.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
        BoxPaint::new()
            .bg(if enabled {
                theme.primary
            } else {
                theme.border_strong
            })
            .radius(15.0),
    );
    ui.add_box(
        track,
        Style {
            position: Position::Absolute,
            inset: Rect {
                top: length(4.0),
                left: length(if enabled { 26.0 } else { 4.0 }),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(22.0),
                height: length(22.0),
            },
            ..Default::default()
        },
        BoxPaint::new().bg(Color::WHITE).radius(11.0),
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_toggle_row(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    action: DashboardAction,
    label: &str,
    enabled: bool,
    disabled: bool,
    sublabel: Option<&str>,
    region_seq: &mut u8,
) {
    let theme = ui.theme;
    let switch_only = label.is_empty();
    let (btn, fg) = add_btn(
        ui,
        parent,
        state,
        DashboardCommand::Action(action),
        Style {
            min_size: Size {
                width: length(if switch_only { 64.0 } else { 0.0 }),
                height: length(if switch_only { 44.0 } else { 52.0 }),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: if switch_only {
                JustifyContent::CENTER
            } else {
                JustifyContent::SPACE_BETWEEN
            },
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(if switch_only { 6.0 } else { 18.0 }),
                right: length(if switch_only { 6.0 } else { 18.0 }),
                top: length(if switch_only { 6.0 } else { 8.0 }),
                bottom: length(if switch_only { 6.0 } else { 8.0 }),
            },
            ..Default::default()
        },
        BtnOpts {
            active: !switch_only && enabled,
            disabled,
            pill: switch_only,
            transparent: switch_only,
            ..Default::default()
        },
        region_seq,
    );
    if !switch_only {
        let copy = ui.add_box(
            btn,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                flex_direction: FlexDirection::Column,
                gap: Size {
                    width: length(0.0),
                    height: length(2.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        ui.add_text(
            copy,
            label,
            Style::default(),
            single_line_style(20.0, 400, fg, Align::Left),
        );
        if let Some(sub) = sublabel.filter(|s| !s.is_empty()) {
            ui.add_text(
                copy,
                sub,
                Style::default(),
                single_line_style(15.0, 400, theme.text_secondary, Align::Left),
            );
        }
    }
    add_toggle_pill(ui, btn, enabled);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_segments(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    choice: &DashboardChoice,
    to_action: &dyn Fn(&str) -> DashboardAction,
    disabled: bool,
    style: Style,
    seg_bg: Color,
    region_seq: &mut u8,
) {
    let theme = ui.theme;
    let seg = ui.add_box(
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            gap: Size {
                width: length(6.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(4.0),
                right: length(4.0),
                top: length(4.0),
                bottom: length(4.0),
            },
            ..style
        },
        BoxPaint::new()
            .bg(seg_bg)
            .border(1.0, theme.border)
            .radius(999.0),
    );
    for opt in &choice.options {
        let active = choice.value == opt.value || choice.value == opt.label;
        let (btn, fg) = add_btn(
            ui,
            seg,
            state,
            DashboardCommand::Action(to_action(&opt.value)),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
                    height: length(44.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                padding: Rect {
                    left: length(12.0),
                    right: length(12.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            BtnOpts {
                active,
                disabled,
                pill: true,
                transparent: !active,
                ..Default::default()
            },
            region_seq,
        );
        ui.add_text(
            btn,
            &opt.label,
            Style {
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(18.0, if active { 600 } else { 400 }, fg, Align::Center),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_stepper(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    title: &str,
    value: &str,
    down: DashboardAction,
    up: DashboardAction,
    can_dec: bool,
    can_inc: bool,
    icon_size: f32,
    region_seq: &mut u8,
) {
    let theme = ui.theme;
    let box_node = ui.add_box(
        parent,
        Style {
            flex_grow: 1.0,
            flex_basis: length(0.0),
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            flex_direction: FlexDirection::Column,
            padding: Rect {
                left: length(10.0),
                right: length(10.0),
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface_subtle)
            .border(1.0, theme.border)
            .radius(14.0),
    );
    ui.add_text(
        box_node,
        title,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            margin: Rect {
                bottom: length(6.0),
                left: length(0.0),
                right: length(0.0),
                top: length(0.0),
            },
            ..Default::default()
        },
        single_line_style(18.0, 400, theme.text_secondary, Align::Left),
    );
    let row = ui.add_box(
        box_node,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(4.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let (db, dfg) = add_btn(
        ui,
        row,
        state,
        DashboardCommand::Action(down),
        Style {
            size: Size {
                width: length(icon_size),
                height: length(icon_size),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts {
            icon: true,
            disabled: !can_dec,
            ..Default::default()
        },
        region_seq,
    );
    ui.add_icon(db, IconId::Minus, 22.0, 1.9, dfg);
    ui.add_text(
        row,
        value,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(18.0, 600, theme.text, Align::Center),
    );
    let (ub, ufg) = add_btn(
        ui,
        row,
        state,
        DashboardCommand::Action(up),
        Style {
            size: Size {
                width: length(icon_size),
                height: length(icon_size),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts {
            icon: true,
            disabled: !can_inc,
            ..Default::default()
        },
        region_seq,
    );
    ui.add_icon(ub, IconId::Plus, 22.0, 1.9, ufg);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn menu_btn(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    id: u8,
    cmd: Command,
    active: bool,
    disabled: bool,
    style: Style,
    radius: f32,
    extra_bg: Option<Color>,
    extra_border: Option<Color>,
) -> (NodeId, Color) {
    let t = ui.theme;
    let hovered = !disabled && state.hovered == Some(id);
    let pressed = !disabled && state.pressed == Some(id);
    let bg = extra_bg.unwrap_or(if active || pressed {
        t.primary_soft
    } else {
        t.surface_subtle
    });
    let border = extra_border.unwrap_or(if active {
        t.primary_ink
    } else {
        t.border_strong
    });
    let fg = if active { t.primary_ink } else { t.text };
    let mut paint = BoxPaint::new().bg(bg).border(2.0, border).radius(radius);
    if hovered || pressed {
        paint = paint.outline(3.0, -5.0, t.primary_ink, 0);
    }
    if disabled {
        paint.opacity = 0.42;
    }
    let node = ui.add_box(parent, style, paint);
    if !disabled {
        ui.set_region(node, RegionPayload::Menu(id, false, cmd));
    }
    (node, fg)
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::*;
    use crate::vr_overlay::dashboard::DashboardOption;
    use crate::vr_overlay::gpu_ui::text::TextEngine;
    use crate::vr_overlay::gpu_ui::theme::Theme;
    use crate::vr_overlay::player_display;
    use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceKey, SurfaceView};
    use crate::vr_overlay::wrist_menu::{Page, Ui};

    fn dummy_state(hovered: Option<u8>, pressed: Option<u8>) -> SurfaceState {
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        SurfaceState {
            key,
            scroll_key: key,
            view: SurfaceView::MenuPanel {
                dark: true,
                players: player_display::View::default(),
                ui: Ui::default(),
            },
            hovered,
            pressed,
            pointer: None,
        }
    }

    #[test]
    fn add_btn_increments_seq_and_skips_region_when_disabled() {
        let mut text = TextEngine::new();
        let state = dummy_state(Some(0), Some(0));
        let mut ui = UiBuilder::new(&mut text, Theme::of(true), 400, 200);
        let root = ui.root();
        let mut seq = 0u8;

        let (enabled_node, _) = add_btn(
            &mut ui,
            root,
            &state,
            DashboardCommand::Close,
            Style {
                size: Size {
                    width: length(100.0),
                    height: length(40.0),
                },
                ..Default::default()
            },
            BtnOpts {
                primary: true,
                ..Default::default()
            },
            &mut seq,
        );
        assert_eq!(seq, 1);
        let meta = ui.tree.get_node_context(enabled_node).expect("node meta");
        assert!((meta.paint.scale - 0.985).abs() < 1e-6);

        let (disabled_node, _) = add_btn(
            &mut ui,
            root,
            &state,
            DashboardCommand::Cancel,
            Style {
                size: Size {
                    width: length(100.0),
                    height: length(40.0),
                },
                ..Default::default()
            },
            BtnOpts {
                disabled: true,
                ..Default::default()
            },
            &mut seq,
        );
        assert_eq!(seq, 2);
        let disabled_meta = ui.tree.get_node_context(disabled_node).expect("node meta");
        assert!((disabled_meta.paint.opacity - 0.42).abs() < 1e-6);

        ui.compute_layout();
        let (layout, _) = ui.emit(SurfaceId::Dashboard, state.key, 1);
        assert_eq!(layout.regions.len(), 1);
        assert_eq!(layout.regions[0].id, 0);
        assert_eq!(layout.regions[0].dashboard, Some(DashboardCommand::Close));
    }

    #[test]
    fn add_toggle_row_and_segments_emit_expected_regions() {
        let mut text = TextEngine::new();
        let state = dummy_state(None, None);
        let mut ui = UiBuilder::new(&mut text, Theme::of(false), 600, 300);
        let root = ui.root();
        let mut seq = 0u8;

        add_toggle_row(
            &mut ui,
            root,
            &state,
            DashboardAction::ToggleMaster,
            "Captions",
            true,
            false,
            Some("Sublabel"),
            &mut seq,
        );
        assert_eq!(seq, 1);

        let choice = DashboardChoice {
            value: "both".into(),
            options: vec![
                DashboardOption {
                    value: "self".into(),
                    label: "Self".into(),
                },
                DashboardOption {
                    value: "both".into(),
                    label: "Both".into(),
                },
            ],
        };
        let seg_bg = ui.theme.surface_subtle;
        add_segments(
            &mut ui,
            root,
            &state,
            &choice,
            &|v| DashboardAction::SetDisplayContent(v.to_owned()),
            false,
            Style::default(),
            seg_bg,
            &mut seq,
        );
        assert_eq!(seq, 3);

        ui.compute_layout();
        let (layout, _) = ui.emit(SurfaceId::Dashboard, state.key, 1);
        assert_eq!(layout.regions.len(), 3);
        assert_eq!(layout.regions[0].id, 0);
        assert_eq!(
            layout.regions[0].dashboard,
            Some(DashboardCommand::Action(DashboardAction::ToggleMaster))
        );
        assert_eq!(layout.regions[2].id, 2);
        assert_eq!(
            layout.regions[2].dashboard,
            Some(DashboardCommand::Action(
                DashboardAction::SetDisplayContent("both".into())
            ))
        );
    }

    #[test]
    fn add_stepper_respects_bounds_while_advancing_region_seq() {
        let mut text = TextEngine::new();
        let state = dummy_state(None, None);
        let mut ui = UiBuilder::new(&mut text, Theme::of(true), 400, 200);
        let root = ui.root();
        let mut seq = 5u8;

        add_stepper(
            &mut ui,
            root,
            &state,
            "Width",
            "1.0m",
            DashboardAction::WristWidthDown,
            DashboardAction::WristWidthUp,
            false,
            true,
            42.0,
            &mut seq,
        );
        assert_eq!(seq, 7);

        ui.compute_layout();
        let (layout, _) = ui.emit(SurfaceId::Dashboard, state.key, 1);
        assert_eq!(layout.regions.len(), 1);
        assert_eq!(layout.regions[0].id, 6);
        assert_eq!(
            layout.regions[0].dashboard,
            Some(DashboardCommand::Action(DashboardAction::WristWidthUp))
        );
    }

    #[test]
    fn menu_btn_emits_panel_region_and_respects_disabled() {
        let mut text = TextEngine::new();
        let state = dummy_state(Some(5), None);
        let mut ui = UiBuilder::new(&mut text, Theme::of(true), 400, 200);
        let root = ui.root();

        menu_btn(
            &mut ui,
            root,
            &state,
            5,
            Command::Page(Page::Home),
            true,
            false,
            Style {
                size: Size {
                    width: length(72.0),
                    height: length(72.0),
                },
                ..Default::default()
            },
            16.0,
            None,
            None,
        );
        menu_btn(
            &mut ui,
            root,
            &state,
            6,
            Command::Page(Page::Players),
            false,
            true,
            Style {
                size: Size {
                    width: length(72.0),
                    height: length(72.0),
                },
                ..Default::default()
            },
            16.0,
            None,
            None,
        );

        ui.compute_layout();
        let (layout, _) = ui.emit(SurfaceId::MenuPanel, state.key, 1);
        assert_eq!(layout.regions.len(), 1);
        assert_eq!(layout.regions[0].id, 5);
        assert!(!layout.regions[0].circle);
        assert_eq!(layout.regions[0].menu, Some(Command::Page(Page::Home)));
    }

    #[test]
    fn box_paint_ext_sets_opacity() {
        let paint = BoxPaint::new().tap_opacity(0.68);
        assert!((paint.opacity - 0.68).abs() < 1e-6);
    }
}
