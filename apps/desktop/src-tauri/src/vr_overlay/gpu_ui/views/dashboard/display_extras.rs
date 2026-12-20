//! Wrist quick menu and OCR/Vision tools cards on the Dashboard Display page.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::single_line_style;
use super::super::widgets::{BoxPaintExt, BtnOpts};
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{DashboardAction, DashboardCommand};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};

pub(super) fn build_wrist_menu_card(
    ui: &mut UiBuilder<'_>,
    main: NodeId,
    ctx: &mut DashboardCtx<'_>,
) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;

    let wm_card = ui.add_box(
        main,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(12.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(20.0),
                right: length(20.0),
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
    ui.add_icon(
        wm_card,
        IconId::SlidersHorizontal,
        24.0,
        1.9,
        theme.primary_ink,
    );
    ui.add_text(
        wm_card,
        if labels.wrist_menu.is_empty() {
            "Wrist quick menu"
        } else {
            &labels.wrist_menu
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
    let wm_opacity = ui.add_box(
        wm_card,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            flex_shrink: 0.0,
            gap: Size {
                width: length(8.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(14.0),
                right: length(6.0),
                top: length(4.0),
                bottom: length(4.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface_subtle)
            .border(1.0, theme.border)
            .radius(14.0)
            .tap_opacity(if view.wrist_menu.enabled { 1.0 } else { 0.68 }),
    );
    ui.add_text(
        wm_opacity,
        if labels.opacity.is_empty() {
            "Opacity"
        } else {
            &labels.opacity
        },
        Style::default(),
        single_line_style(18.0, 400, theme.text_secondary, Align::Left),
    );
    let (wmdb, wmdfg) = ctx.add_btn(
        ui,
        wm_opacity,
        DashboardCommand::Action(DashboardAction::AdjustWristMenuOpacity {
            direction: -1,
            coarse: false,
        }),
        Style {
            size: Size {
                width: length(38.0),
                height: length(38.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts {
            icon: true,
            disabled: !view.wrist_menu.can_decrease_opacity,
            ..Default::default()
        },
    );
    ui.add_icon(wmdb, IconId::Minus, 20.0, 1.9, wmdfg);
    ui.add_text(
        wm_opacity,
        if view.wrist_menu.opacity.is_empty() {
            "100%"
        } else {
            &view.wrist_menu.opacity
        },
        Style {
            min_size: Size {
                width: length(58.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(18.0, 600, theme.text, Align::Center),
    );
    let (wmub, wmufg) = ctx.add_btn(
        ui,
        wm_opacity,
        DashboardCommand::Action(DashboardAction::AdjustWristMenuOpacity {
            direction: 1,
            coarse: false,
        }),
        Style {
            size: Size {
                width: length(38.0),
                height: length(38.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts {
            icon: true,
            disabled: !view.wrist_menu.can_increase_opacity,
            ..Default::default()
        },
    );
    ui.add_icon(wmub, IconId::Plus, 20.0, 1.9, wmufg);
    ctx.add_toggle_row(
        ui,
        wm_card,
        DashboardAction::ToggleWristMenu,
        "",
        view.wrist_menu.enabled,
        false,
        None,
    );
}

pub(super) fn build_tools_card(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;

    if !view.ocr_available && !view.vision_available {
        return;
    }
    let tools = ui.add_box(
        main,
        Style {
            flex_direction: FlexDirection::Column,
            padding: Rect {
                left: length(20.0),
                right: length(20.0),
                top: length(16.0),
                bottom: length(16.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(20.0),
    );
    let thead = ui.add_box(
        tools,
        Style {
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
    ui.add_icon(thead, IconId::ScanEye, 24.0, 1.9, theme.primary_ink);
    ui.add_text(
        thead,
        &labels.tools,
        Style::default(),
        single_line_style(22.0, 600, theme.text, Align::Left),
    );
    let tgrid = ui.add_box(
        tools,
        Style {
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
    if view.ocr_available {
        ctx.add_toggle_row(
            ui,
            tgrid,
            DashboardAction::ToggleOcr,
            &labels.ocr,
            view.ocr.enabled,
            !view.ocr.available,
            (!view.ocr.available).then_some(labels.ocr_unavailable.as_str()),
        );
        ctx.add_toggle_row(
            ui,
            tgrid,
            DashboardAction::ToggleOcrGesture,
            &labels.gesture,
            view.ocr.gesture,
            !view.ocr.available,
            None,
        );
    }
    if view.vision_available {
        let sub = (!view.vision.enabled && !view.vision.configured)
            .then_some(labels.vision_unconfigured.as_str());
        ctx.add_toggle_row(
            ui,
            tgrid,
            DashboardAction::ToggleVision,
            &labels.vision,
            view.vision.enabled,
            !view.vision.enabled && !view.vision.configured,
            sub,
        );
    }
    ui.add_box(
        tgrid,
        Style {
            flex_grow: 1.0,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let (bbtn, bfg) = ctx.add_btn(
        ui,
        tgrid,
        DashboardCommand::Action(DashboardAction::OpenOcrBindings),
        Style {
            size: Size {
                width: auto(),
                height: length(52.0),
            },
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            gap: Size {
                width: length(8.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(16.0),
                right: length(14.0),
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        BtnOpts {
            disabled: !view.vision_available && (!view.ocr_available || !view.ocr.available),
            ..Default::default()
        },
    );
    ui.add_icon(bbtn, IconId::Settings2, 20.0, 1.9, bfg);
    ui.add_text(
        bbtn,
        &labels.bindings,
        Style::default(),
        single_line_style(18.0, 400, bfg, Align::Left),
    );
    ui.add_icon(bbtn, IconId::ChevronRight, 20.0, 1.9, bfg);
}
