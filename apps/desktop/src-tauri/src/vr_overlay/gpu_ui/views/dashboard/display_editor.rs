//! Dashboard display position and rotation editor sub-view.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::single_line_style;
use super::super::widgets::BtnOpts;
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{DashboardAction, DashboardCommand, DisplayKind, PositionField};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    main: NodeId,
    ctx: &mut DashboardCtx<'_>,
    kind: DisplayKind,
) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;

    let card = ui.add_box(
        main,
        Style {
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(14.0),
            },
            padding: Rect {
                left: length(22.0),
                right: length(22.0),
                top: length(18.0),
                bottom: length(18.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(20.0),
    );
    let ehead = ui.add_box(
        card,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(12.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let (bbtn, bfg) = ctx.add_btn(
        ui,
        ehead,
        DashboardCommand::Close,
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(52.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(14.0),
                right: length(18.0),
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        BtnOpts::default(),
    );
    ui.add_icon(bbtn, IconId::ChevronLeft, 22.0, 1.9, bfg);
    ui.add_text(
        bbtn,
        if labels.back.is_empty() {
            &labels.close
        } else {
            &labels.back
        },
        Style::default(),
        single_line_style(20.0, 400, bfg, Align::Center),
    );
    let stitle = ui.add_box(
        ehead,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    ui.add_icon(
        stitle,
        if kind == DisplayKind::Wrist {
            IconId::Hand
        } else {
            IconId::Monitor
        },
        24.0,
        1.9,
        theme.primary_ink,
    );
    ui.add_text(
        stitle,
        format!(
            "{} · {}",
            if kind == DisplayKind::Wrist {
                &labels.wrist
            } else {
                &labels.headset
            },
            labels.position
        ),
        Style {
            flex_shrink: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(22.0, 600, theme.text, Align::Left),
    );
    let (preview_visible, pos_fields) = match kind {
        DisplayKind::Headset => (view.headset.preview_visible, &view.headset.position),
        DisplayKind::Wrist => (view.wrist.preview_visible, &view.wrist.position),
    };
    let enabled_disp = match kind {
        DisplayKind::Headset => view.headset.enabled,
        DisplayKind::Wrist => view.wrist.enabled,
    };
    let (pbtn, pfg) = ctx.add_btn(
        ui,
        ehead,
        DashboardCommand::Action(if kind == DisplayKind::Wrist {
            DashboardAction::PreviewWrist
        } else {
            DashboardAction::PreviewHeadset
        }),
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(52.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(18.0),
                right: length(18.0),
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        BtnOpts {
            active: preview_visible,
            disabled: !view.enabled || !enabled_disp,
            ..Default::default()
        },
    );
    ui.add_icon(pbtn, IconId::Eye, 22.0, 1.9, pfg);
    ui.add_text(
        pbtn,
        if preview_visible {
            &labels.hide_preview
        } else {
            &labels.preview
        },
        Style::default(),
        single_line_style(20.0, 400, pfg, Align::Center),
    );

    let is_rot = |f: PositionField| {
        matches!(
            f,
            PositionField::Pitch | PositionField::Yaw | PositionField::Roll
        )
    };
    for (rotation, heading, hint) in [
        (false, &labels.position, &labels.position_hint),
        (true, &labels.rotation, &labels.rotation_hint),
    ] {
        let sec = ui.add_box(
            card,
            Style {
                flex_direction: FlexDirection::Column,
                gap: Size {
                    width: length(0.0),
                    height: length(6.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        let hrow = ui.add_box(
            sec,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                ..Default::default()
            },
            BoxPaint::new(),
        );
        ui.add_text(
            hrow,
            heading,
            Style::default(),
            single_line_style(20.0, 600, theme.text, Align::Left),
        );
        ui.add_text(
            hrow,
            hint,
            Style::default(),
            single_line_style(18.0, 400, theme.text_secondary, Align::Right),
        );
        let grid = ui.add_box(
            sec,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 3],
                gap: Size {
                    width: length(12.0),
                    height: length(12.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        for item in pos_fields.iter().filter(|i| is_rot(i.field) == rotation) {
            ctx.add_stepper(
                ui,
                grid,
                &item.label,
                &item.value,
                DashboardAction::AdjustDisplayPosition {
                    kind,
                    field: item.field,
                    direction: -1,
                    coarse: false,
                },
                DashboardAction::AdjustDisplayPosition {
                    kind,
                    field: item.field,
                    direction: 1,
                    coarse: false,
                },
                item.can_decrease,
                item.can_increase,
                44.0,
            );
        }
    }

    if kind == DisplayKind::Wrist {
        let wrist_world = view.wrist.anchor_mode == "world";
        let bar = ui.add_box(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(12.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(14.0),
                    right: length(14.0),
                    top: length(10.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(theme.surface_subtle)
                .border(1.0, theme.border)
                .radius(14.0),
        );
        ui.add_text(
            bar,
            if labels.anchor_mode.is_empty() {
                &labels.position
            } else {
                &labels.anchor_mode
            },
            Style::default(),
            single_line_style(18.0, 400, theme.text_secondary, Align::Left),
        );
        let seg = ui.add_box(
            bar,
            Style {
                flex_grow: 1.0,
                max_size: Size {
                    width: length(420.0),
                    height: auto(),
                },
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
                ..Default::default()
            },
            BoxPaint::new()
                .bg(theme.surface)
                .border(1.0, theme.border)
                .radius(999.0),
        );
        for (act, lbl, active) in [
            (
                DashboardAction::AttachDialogue,
                labels.attach_dialogue.as_str(),
                !wrist_world,
            ),
            (
                DashboardAction::RecenterDialogue,
                if labels.anchor_world.is_empty() {
                    "World"
                } else {
                    labels.anchor_world.as_str()
                },
                wrist_world,
            ),
        ] {
            let (sb, sfg) = ctx.add_btn(
                ui,
                seg,
                DashboardCommand::Action(act),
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
                    pill: true,
                    transparent: !active,
                    ..Default::default()
                },
            );
            ui.add_text(
                sb,
                lbl,
                Style::default(),
                single_line_style(18.0, if active { 600 } else { 400 }, sfg, Align::Center),
            );
        }
        ctx.add_toggle_row(
            ui,
            bar,
            DashboardAction::ToggleWristFollowView,
            if labels.follow_view.is_empty() {
                "Follow view"
            } else {
                &labels.follow_view
            },
            view.wrist.follow_view,
            !wrist_world,
            None,
        );
        let (rcbtn, rcfg) = ctx.add_btn(
            ui,
            bar,
            DashboardCommand::Action(DashboardAction::RecenterDialogue),
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(44.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(16.0),
                    right: length(16.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            BtnOpts {
                disabled: !wrist_world,
                ..Default::default()
            },
        );
        ui.add_icon(rcbtn, IconId::Pin, 22.0, 1.9, rcfg);
        ui.add_text(
            rcbtn,
            &labels.recenter_dialogue,
            Style::default(),
            single_line_style(18.0, 400, rcfg, Align::Center),
        );
    }

    ui.add_box(
        card,
        Style {
            flex_grow: 1.0,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let rrow = ui.add_box(
        card,
        Style {
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let (rbtn, rfg) = ctx.add_btn(
        ui,
        rrow,
        DashboardCommand::Action(DashboardAction::ResetDisplayPosition(kind)),
        Style {
            min_size: Size {
                width: length(320.0),
                height: length(52.0),
            },
            max_size: Size {
                width: length(420.0),
                height: auto(),
            },
            flex_grow: 1.0,
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BtnOpts::default(),
    );
    ui.add_icon(rbtn, IconId::RotateCcw, 22.0, 1.9, rfg);
    ui.add_text(
        rbtn,
        &labels.reset_position,
        Style::default(),
        single_line_style(20.0, 400, rfg, Align::Center),
    );
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::DashboardUi;
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn display_editor_wrist_includes_anchor_and_reset_controls() {
        let mut view = fixture_dashboard();
        view.wrist.anchor_mode = "world".into();
        let dash_ui = DashboardUi {
            display_editor: Some(DisplayKind::Wrist),
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid wrist display editor");
        assert!(layout.regions.iter().any(|r| {
            r.dashboard
                == Some(DashboardCommand::Action(
                    DashboardAction::ToggleWristFollowView,
                ))
        }));
        assert!(layout.regions.iter().any(|r| {
            r.dashboard
                == Some(DashboardCommand::Action(
                    DashboardAction::ResetDisplayPosition(DisplayKind::Wrist),
                ))
        }));
    }
}
