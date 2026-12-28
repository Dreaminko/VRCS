//! Dashboard Display settings page (`DashboardPage::Display`).

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::BtnOpts;
use super::super::{single_line_style, text_style};
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{
    AppearanceField, DashboardAction, DashboardCommand, DisplayKind,
};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};

pub(super) fn build(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    build_content_bar(ui, main, ctx);
    build_display_cards(ui, main, ctx);
    super::display_extras::build_wrist_menu_card(ui, main, ctx);
    super::display_extras::build_tools_card(ui, main, ctx);
}

fn build_content_bar(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let dash_ui = ctx.dash_ui;
    let labels = &view.labels;
    let theme = ctx.theme;

    let cbox = ui.add_box(
        main,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(16.0),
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
        BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(20.0),
    );
    ui.add_text(
        cbox,
        &labels.content,
        Style::default(),
        single_line_style(20.0, 600, theme.text, Align::Left),
    );
    ctx.add_segments(
        ui,
        cbox,
        &view.content,
        &|v| DashboardAction::SetDisplayContent(v.to_owned()),
        false,
        Style {
            flex_grow: 1000.0,
            max_size: Size {
                width: length(660.0),
                height: auto(),
            },
            ..Default::default()
        },
        theme.surface_subtle,
    );
    ui.add_box(
        cbox,
        Style {
            flex_grow: 1.0,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    if !dash_ui.edit_active && !dash_ui.edit_waiting_close {
        let (ebtn, efg) = ctx.add_btn(
            ui,
            cbox,
            DashboardCommand::Action(DashboardAction::EnterLayoutEdit),
            Style {
                min_size: Size {
                    width: length(148.0),
                    height: length(42.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(14.0),
                    right: length(14.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            BtnOpts {
                primary: true,
                ..Default::default()
            },
        );
        ui.add_icon(ebtn, IconId::Maximize2, 18.0, 1.9, efg);
        ui.add_text(
            ebtn,
            if labels.layout_edit_enter.is_empty() {
                "Edit Layout"
            } else {
                &labels.layout_edit_enter
            },
            Style::default(),
            single_line_style(18.0, 600, efg, Align::Center),
        );
    }
}

fn build_display_cards(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;

    let cols = ui.add_box(
        main,
        Style {
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 2],
            gap: Size {
                width: length(16.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    for kind in [DisplayKind::Headset, DisplayKind::Wrist] {
        let wrist = kind == DisplayKind::Wrist;
        let (disp_en, disp_w, disp_op, disp_prev, disp_ruby, appearance) = if wrist {
            (
                view.wrist.enabled,
                &view.wrist.width,
                &view.wrist.opacity,
                view.wrist.preview_visible,
                view.wrist.ruby_enabled,
                &view.wrist.appearance,
            )
        } else {
            (
                view.headset.enabled,
                &view.headset.width,
                &view.headset.opacity,
                view.headset.preview_visible,
                view.headset.ruby_enabled,
                &view.headset.appearance,
            )
        };
        let mut card_paint = BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(20.0);
        let card = ui.add_box(
            cols,
            Style {
                flex_direction: FlexDirection::Column,
                padding: Rect {
                    left: length(20.0),
                    right: length(20.0),
                    top: length(18.0),
                    bottom: length(18.0),
                },
                ..Default::default()
            },
            card_paint.clone(),
        );
        let chead = ui.add_box(
            card,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(44.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(12.0),
                    height: length(0.0),
                },
                margin: Rect {
                    bottom: length(10.0),
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        ui.add_icon(
            chead,
            if wrist { IconId::Hand } else { IconId::Monitor },
            24.0,
            1.9,
            theme.primary_ink,
        );
        ui.add_text(
            chead,
            if wrist {
                &labels.wrist
            } else {
                &labels.headset
            },
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(22.0, 600, theme.text, Align::Left),
        );
        if wrist && view.wrist.anchor_mode == "world" {
            let p = ui.add_box(
                chead,
                Style {
                    padding: Rect {
                        left: length(12.0),
                        right: length(12.0),
                        top: length(4.0),
                        bottom: length(4.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new()
                    .bg(theme.surface_subtle)
                    .border(1.0, theme.border)
                    .radius(999.0),
            );
            ui.add_text(
                p,
                if labels.anchor_world.is_empty() {
                    "World"
                } else {
                    &labels.anchor_world
                },
                Style::default(),
                single_line_style(15.0, 600, theme.text_secondary, Align::Center),
            );
        }
        ctx.add_toggle_row(
            ui,
            chead,
            if wrist {
                DashboardAction::ToggleWrist
            } else {
                DashboardAction::ToggleHeadset
            },
            "",
            disp_en,
            false,
            None,
        );

        card_paint.opacity = if !view.enabled || !disp_en { 0.68 } else { 1.0 };
        let body = ui.add_box(
            card,
            Style {
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            BoxPaint {
                opacity: card_paint.opacity,
                ..BoxPaint::new()
            },
        );
        let opts_row = ui.add_box(
            body,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(52.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(14.0),
                    height: length(0.0),
                },
                margin: Rect {
                    bottom: length(10.0),
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        if wrist {
            ui.add_text(
                opts_row,
                &labels.hand,
                Style::default(),
                single_line_style(18.0, 400, theme.text_secondary, Align::Left),
            );
            ctx.add_segments(
                ui,
                opts_row,
                &view.wrist.hand,
                &|v| DashboardAction::SetWristHand(v.to_owned()),
                false,
                Style {
                    flex_grow: 1.0,
                    ..Default::default()
                },
                theme.surface_subtle,
            );
        } else {
            ui.add_text(
                opts_row,
                &labels.headset_hint,
                Style {
                    flex_grow: 1.0,
                    ..Default::default()
                },
                text_style(18.0, 400, theme.text_secondary),
            );
        }

        let steppers = ui.add_box(
            body,
            Style {
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                margin: Rect {
                    bottom: length(12.0),
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        let find_app = |f: AppearanceField| appearance.iter().find(|a| a.field == f);
        if let Some(wf) = find_app(AppearanceField::Width) {
            ctx.add_stepper(
                ui,
                steppers,
                &labels.width,
                &wf.value,
                DashboardAction::AdjustDisplayAppearance {
                    kind,
                    field: AppearanceField::Width,
                    direction: -1,
                    coarse: false,
                },
                DashboardAction::AdjustDisplayAppearance {
                    kind,
                    field: AppearanceField::Width,
                    direction: 1,
                    coarse: false,
                },
                wf.can_decrease,
                wf.can_increase,
                42.0,
            );
        } else {
            ctx.add_stepper(
                ui,
                steppers,
                &labels.width,
                disp_w,
                if wrist {
                    DashboardAction::WristWidthDown
                } else {
                    DashboardAction::HeadsetWidthDown
                },
                if wrist {
                    DashboardAction::WristWidthUp
                } else {
                    DashboardAction::HeadsetWidthUp
                },
                true,
                true,
                42.0,
            );
        }
        if let Some(of) = find_app(AppearanceField::Opacity) {
            ctx.add_stepper(
                ui,
                steppers,
                &labels.opacity,
                &of.value,
                DashboardAction::AdjustDisplayAppearance {
                    kind,
                    field: AppearanceField::Opacity,
                    direction: -1,
                    coarse: false,
                },
                DashboardAction::AdjustDisplayAppearance {
                    kind,
                    field: AppearanceField::Opacity,
                    direction: 1,
                    coarse: false,
                },
                of.can_decrease,
                of.can_increase,
                42.0,
            );
        } else {
            ctx.add_stepper(
                ui,
                steppers,
                &labels.opacity,
                disp_op,
                if wrist {
                    DashboardAction::WristOpacityDown
                } else {
                    DashboardAction::HeadsetOpacityDown
                },
                if wrist {
                    DashboardAction::WristOpacityUp
                } else {
                    DashboardAction::HeadsetOpacityUp
                },
                true,
                true,
                42.0,
            );
        }
        if let Some(ff) = find_app(AppearanceField::FontSize) {
            ctx.add_stepper(
                ui,
                steppers,
                &ff.label,
                &ff.value,
                DashboardAction::AdjustDisplayAppearance {
                    kind,
                    field: AppearanceField::FontSize,
                    direction: -1,
                    coarse: false,
                },
                DashboardAction::AdjustDisplayAppearance {
                    kind,
                    field: AppearanceField::FontSize,
                    direction: 1,
                    coarse: false,
                },
                ff.can_decrease,
                ff.can_increase,
                42.0,
            );
        }

        let actions = ui.add_box(
            body,
            Style {
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(12.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        let (pos_btn, pos_fg) = ctx.add_btn(
            ui,
            actions,
            DashboardCommand::Position(kind),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
                    height: length(52.0),
                },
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
        ui.add_icon(pos_btn, IconId::Settings2, 22.0, 1.9, pos_fg);
        ui.add_text(
            pos_btn,
            &labels.position,
            Style::default(),
            single_line_style(20.0, 400, pos_fg, Align::Center),
        );
        let (prev_btn, prev_fg) = ctx.add_btn(
            ui,
            actions,
            DashboardCommand::Action(if wrist {
                DashboardAction::PreviewWrist
            } else {
                DashboardAction::PreviewHeadset
            }),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
                    height: length(52.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            BtnOpts {
                active: disp_prev,
                disabled: !view.enabled || !disp_en,
                ..Default::default()
            },
        );
        ui.add_icon(prev_btn, IconId::Eye, 22.0, 1.9, prev_fg);
        ui.add_text(
            prev_btn,
            if disp_prev {
                &labels.hide_preview
            } else {
                &labels.preview
            },
            Style::default(),
            single_line_style(20.0, 400, prev_fg, Align::Center),
        );
        let (ruby_btn, ruby_fg) = ctx.add_btn(
            ui,
            actions,
            DashboardCommand::Action(if wrist {
                DashboardAction::ToggleWristRuby
            } else {
                DashboardAction::ToggleHeadsetRuby
            }),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
                    height: length(52.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            BtnOpts {
                active: disp_ruby,
                disabled: !view.enabled || !disp_en,
                ..Default::default()
            },
        );
        ui.add_icon(ruby_btn, IconId::Languages, 22.0, 1.9, ruby_fg);
        ui.add_text(
            ruby_btn,
            if labels.ruby.is_empty() {
                "Ruby"
            } else {
                &labels.ruby
            },
            Style::default(),
            single_line_style(20.0, 400, ruby_fg, Align::Center),
        );
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::{DashboardPage, DashboardUi};
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn display_page_emits_layout_edit_position_and_wrist_menu_regions() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            page: DashboardPage::Display,
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid display page");
        for cmd in [
            DashboardCommand::Action(DashboardAction::EnterLayoutEdit),
            DashboardCommand::Position(DisplayKind::Headset),
            DashboardCommand::Position(DisplayKind::Wrist),
            DashboardCommand::Action(DashboardAction::ToggleHeadsetRuby),
            DashboardCommand::Action(DashboardAction::ToggleWristRuby),
            DashboardCommand::Action(DashboardAction::ToggleWristMenu),
        ] {
            assert!(
                layout
                    .regions
                    .iter()
                    .any(|r| r.dashboard == Some(cmd.clone())),
                "missing display page command {cmd:?}"
            );
        }
    }
}
