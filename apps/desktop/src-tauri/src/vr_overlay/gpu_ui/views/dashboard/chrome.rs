//! Dashboard chrome: header bar, navigation capsule, and status/edit banners.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::single_line_style;
use super::super::widgets::BtnOpts;
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{
    DashboardAction, DashboardCommand, DashboardPage, DashboardSaveState,
};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};

pub(super) fn build_header(ui: &mut UiBuilder<'_>, panel: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;
    let confirming = ctx.dash_ui.confirmation.is_some();

    let header = ui.add_box(
        panel,
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(58.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(16.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    ui.add_logo(header, 44.0);
    let title_box = ui.add_box(
        header,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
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
    ui.add_text(
        title_box,
        &labels.title,
        Style {
            flex_shrink: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(28.0, 650, theme.text, Align::Left),
    );
    let (st_bg, st_bc, st_fg, st_dot) = if view.error.is_some() {
        (
            theme.error_soft,
            theme.error_border,
            theme.error,
            theme.error,
        )
    } else if view.enabled {
        (
            theme.primary_softer,
            theme.primary_ink.mix(theme.border, 0.35),
            theme.primary_ink,
            theme.primary_ink,
        )
    } else {
        (
            theme.surface,
            theme.border_strong,
            theme.text_secondary,
            theme.text_quiet,
        )
    };
    let status_pill = ui.add_box(
        title_box,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(8.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(14.0),
                right: length(14.0),
                top: length(5.0),
                bottom: length(5.0),
            },
            ..Default::default()
        },
        BoxPaint::new().bg(st_bg).border(1.0, st_bc).radius(999.0),
    );
    ui.add_dot(
        status_pill,
        Style {
            size: Size {
                width: length(9.0),
                height: length(9.0),
            },
            ..Default::default()
        },
        st_dot,
    );
    ui.add_text(
        status_pill,
        &view.status,
        Style::default(),
        single_line_style(15.0, 600, st_fg, Align::Left),
    );
    if matches!(
        view.save_state,
        DashboardSaveState::Saving | DashboardSaveState::Saved
    ) {
        let saving = view.save_state == DashboardSaveState::Saving;
        let sb = ui.add_box(
            title_box,
            Style {
                padding: Rect {
                    left: length(12.0),
                    right: length(12.0),
                    top: length(5.0),
                    bottom: length(5.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(if saving {
                    theme.primary_softer
                } else {
                    theme.primary_soft
                })
                .radius(999.0),
        );
        ui.add_text(
            sb,
            if saving {
                &labels.saving
            } else {
                &labels.saved
            },
            Style::default(),
            single_line_style(15.0, 600, theme.primary_ink, Align::Left),
        );
    }

    let global_bar = ui.add_box(
        header,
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
    let (mbtn, mfg) = ctx.add_btn(
        ui,
        global_bar,
        DashboardCommand::Action(DashboardAction::ToggleMaster),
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
            active: view.enabled,
            disabled: confirming,
            pill: true,
            ..Default::default()
        },
    );
    ui.add_icon(mbtn, IconId::Power, 22.0, 1.9, mfg);
    ui.add_text(
        mbtn,
        &labels.master,
        Style::default(),
        single_line_style(20.0, 400, mfg, Align::Center),
    );
    ctx.add_toggle_pill(ui, mbtn, view.enabled);

    if view.network_capture.visible {
        let running = view.network_capture.running;
        let (nbtn, nfg) = ctx.add_btn(
            ui,
            global_bar,
            DashboardCommand::Action(DashboardAction::ToggleNetworkCapture),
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
                active: running,
                disabled: !view.network_capture.available || confirming,
                pill: true,
                ..Default::default()
            },
        );
        ui.add_icon(nbtn, IconId::Radar, 22.0, 1.9, nfg);
        let lbl = if running {
            if labels.network_capture_stop.is_empty() {
                &labels.capture_stop
            } else {
                &labels.network_capture_stop
            }
        } else if labels.network_capture_start.is_empty() {
            &labels.capture_start
        } else {
            &labels.network_capture_start
        };
        ui.add_text(
            nbtn,
            lbl,
            Style::default(),
            single_line_style(20.0, 400, nfg, Align::Center),
        );
    }

    let cap_run = view.capture.running;
    let (cbtn, cfg) = ctx.add_btn(
        ui,
        global_bar,
        DashboardCommand::Action(DashboardAction::ToggleCapture),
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
            primary: !cap_run,
            recording: cap_run,
            active: cap_run,
            disabled: !view.capture.available || confirming,
            pill: true,
            ..Default::default()
        },
    );
    ui.add_icon(
        cbtn,
        if cap_run { IconId::Square } else { IconId::Mic },
        22.0,
        1.9,
        cfg,
    );
    ui.add_text(
        cbtn,
        if cap_run {
            &labels.capture_stop
        } else {
            &labels.capture_start
        },
        Style::default(),
        single_line_style(20.0, 600, cfg, Align::Center),
    );

    let (xbtn, xfg) = ctx.add_btn(
        ui,
        global_bar,
        DashboardCommand::Close,
        Style {
            size: Size {
                width: length(52.0),
                height: length(52.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts {
            icon: true,
            ..Default::default()
        },
    );
    ui.add_icon(xbtn, IconId::X, 22.0, 1.9, xfg);
}

pub(super) fn build_nav(ui: &mut UiBuilder<'_>, panel: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;
    let confirming = ctx.dash_ui.confirmation.is_some();

    let nav = ui.add_box(
        panel,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(8.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(6.0),
                right: length(6.0),
                top: length(6.0),
                bottom: length(6.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(999.0),
    );
    for (pg, icon, lbl, shown) in [
        (
            DashboardPage::Display,
            IconId::Monitor,
            &labels.display_tab,
            true,
        ),
        (
            DashboardPage::Language,
            IconId::Languages,
            &labels.language_tab,
            true,
        ),
        (
            DashboardPage::Osc,
            IconId::Radio,
            &labels.osc_tab,
            view.osc_available,
        ),
    ] {
        if !shown {
            continue;
        }
        let active = ctx.dash_ui.page == pg;
        let (tbtn, tfg) = ctx.add_btn(
            ui,
            nav,
            DashboardCommand::Page(pg),
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
                    height: length(48.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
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
                active,
                disabled: confirming,
                pill: true,
                transparent: !active,
                ..Default::default()
            },
        );
        ui.add_icon(tbtn, icon, 22.0, 1.9, tfg);
        ui.add_text(
            tbtn,
            lbl,
            Style::default(),
            single_line_style(20.0, 600, tfg, Align::Center),
        );
    }
}

pub(super) fn build_banners(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let dash_ui = ctx.dash_ui;
    let labels = &view.labels;
    let theme = ctx.theme;

    if let Some(err) = view.error.as_deref().filter(|s| !s.is_empty()) {
        let b = ui.add_box(
            main,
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
                padding: Rect {
                    left: length(16.0),
                    right: length(16.0),
                    top: length(8.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(theme.error_soft)
                .border(1.0, theme.error_border)
                .radius(14.0),
        );
        ui.add_icon(b, IconId::TriangleAlert, 22.0, 1.9, theme.error);
        ui.add_text(
            b,
            err,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(18.0, 400, theme.error, Align::Left),
        );
    }

    if dash_ui.edit_active || dash_ui.edit_waiting_close {
        let banner_bg = if dash_ui.edit_active {
            theme.primary_soft
        } else {
            theme.warning_soft
        };
        let banner_border = if dash_ui.edit_active {
            theme.primary
        } else {
            theme.warning_border
        };
        let banner_fg = if dash_ui.edit_active {
            theme.primary_ink
        } else {
            theme.warning
        };
        let b = ui.add_box(
            main,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(56.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(16.0),
                    right: length(12.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(banner_bg)
                .border(1.5, banner_border)
                .radius(16.0),
        );
        ui.add_icon(b, IconId::Maximize2, 22.0, 1.9, banner_fg);
        let msg = if let Some(err) = dash_ui.edit_error.as_deref().filter(|s| !s.is_empty()) {
            err
        } else if dash_ui.edit_waiting_close {
            if labels.layout_edit_waiting.is_empty() {
                "Close the VR dashboard to grab and arrange overlays"
            } else {
                &labels.layout_edit_waiting
            }
        } else if labels.layout_edit.is_empty() {
            "Layout edit mode active"
        } else {
            &labels.layout_edit
        };
        let msg_color = if dash_ui.edit_error.as_deref().is_some_and(|s| !s.is_empty()) {
            theme.error
        } else {
            banner_fg
        };
        ui.add_text(
            b,
            msg,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(18.0, 600, msg_color, Align::Left),
        );
        let btn_style = Style {
            min_size: Size {
                width: length(96.0),
                height: length(40.0),
            },
            padding: Rect {
                left: length(14.0),
                right: length(14.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        };
        let (cbtn, cfg) = ctx.add_btn(
            ui,
            b,
            DashboardCommand::Action(DashboardAction::CancelLayoutEdit),
            btn_style.clone(),
            BtnOpts::default(),
        );
        ui.add_text(
            cbtn,
            if labels.layout_edit_cancel.is_empty() {
                &labels.cancel
            } else {
                &labels.layout_edit_cancel
            },
            Style::default(),
            single_line_style(18.0, 600, cfg, Align::Center),
        );
        if dash_ui.edit_active {
            let (rbtn, rfg) = ctx.add_btn(
                ui,
                b,
                DashboardCommand::Action(DashboardAction::ResetLayoutEdit),
                btn_style.clone(),
                BtnOpts::default(),
            );
            ui.add_text(
                rbtn,
                if labels.layout_edit_reset.is_empty() {
                    &labels.reset_position
                } else {
                    &labels.layout_edit_reset
                },
                Style::default(),
                single_line_style(18.0, 600, rfg, Align::Center),
            );
            let (sbtn, sfg) = ctx.add_btn(
                ui,
                b,
                DashboardCommand::Action(DashboardAction::CommitLayoutEdit),
                btn_style,
                BtnOpts {
                    primary: true,
                    disabled: dash_ui.edit_saving,
                    ..Default::default()
                },
            );
            ui.add_text(
                sbtn,
                if dash_ui.edit_saving {
                    &labels.saving
                } else if labels.layout_edit_save.is_empty() {
                    &labels.saved
                } else {
                    &labels.layout_edit_save
                },
                Style::default(),
                single_line_style(18.0, 600, sfg, Align::Center),
            );
        }
    }

    let show_master_off = view.error.is_none()
        && dash_ui.page == DashboardPage::Display
        && !view.enabled
        && dash_ui.display_editor.is_none()
        && dash_ui.picker.is_none()
        && dash_ui.confirmation.is_none();
    if show_master_off {
        let b = ui.add_box(
            main,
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
                padding: Rect {
                    left: length(16.0),
                    right: length(16.0),
                    top: length(8.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(theme.warning_soft)
                .border(1.0, theme.warning_border)
                .radius(14.0),
        );
        ui.add_icon(b, IconId::TriangleAlert, 22.0, 1.9, theme.warning);
        let msg = if labels.master_off_banner.is_empty() {
            &labels.subtitle
        } else {
            &labels.master_off_banner
        };
        ui.add_text(
            b,
            msg,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(18.0, 400, theme.warning, Align::Left),
        );
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::DashboardUi;
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn chrome_emits_layout_edit_banner_actions_when_active() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            edit_active: true,
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid layout-edit chrome");
        for action in [
            DashboardAction::CancelLayoutEdit,
            DashboardAction::ResetLayoutEdit,
            DashboardAction::CommitLayoutEdit,
        ] {
            assert!(
                layout
                    .regions
                    .iter()
                    .any(|r| r.dashboard == Some(DashboardCommand::Action(action.clone()))),
                "missing layout edit banner action {action:?}"
            );
        }
    }

    #[test]
    fn chrome_hides_osc_tab_when_osc_unavailable() {
        let mut view = fixture_dashboard();
        view.osc_available = false;
        let dash_ui = DashboardUi::default();
        let (layout, _) = render_with(&view, &dash_ui, false);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid chrome without osc");
        assert!(
            !layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Page(DashboardPage::Osc)))
        );
    }
}
