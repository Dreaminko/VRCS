//! Dashboard delete confirmation modal.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::BtnOpts;
use super::super::{single_line_style, text_style};
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{DashboardAction, DashboardCommand, DashboardConfirmation};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::text::TextStyle;

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    main: NodeId,
    ctx: &mut DashboardCtx<'_>,
    confirm: &DashboardConfirmation,
) {
    let labels = &ctx.view.labels;
    let theme = ctx.theme;

    let card = ui.add_box(
        main,
        Style {
            size: Size {
                width: length(620.0),
                height: auto(),
            },
            margin: Rect {
                top: auto(),
                bottom: auto(),
                left: auto(),
                right: auto(),
            },
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            gap: Size {
                width: length(0.0),
                height: length(16.0),
            },
            padding: Rect {
                left: length(40.0),
                right: length(40.0),
                top: length(36.0),
                bottom: length(36.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(20.0),
    );
    let icon_circle = ui.add_box(
        card,
        Style {
            size: Size {
                width: length(72.0),
                height: length(72.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BoxPaint::new().bg(theme.error_soft).radius(36.0),
    );
    ui.add_icon(icon_circle, IconId::Trash2, 34.0, 1.9, theme.error);
    let title = if matches!(confirm.action, DashboardAction::DeleteLanguagePreset(_))
        && !labels.delete_preset_title.is_empty()
    {
        &labels.delete_preset_title
    } else {
        &labels.confirm_delete
    };
    ui.add_text(
        card,
        title,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        text_style(22.0, 600, theme.text),
    );
    ui.add_text(
        card,
        &confirm.label,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(28.0, 700, theme.text, Align::Center),
    );
    ui.add_text(
        card,
        &labels.delete_hint,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        TextStyle {
            font_size: 18.0,
            line_height: 24.0,
            align: Align::Center,
            color: theme.text_secondary,
            ..Default::default()
        },
    );
    let actions = ui.add_box(
        card,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            flex_direction: FlexDirection::Row,
            gap: Size {
                width: length(18.0),
                height: length(0.0),
            },
            margin: Rect {
                top: length(12.0),
                left: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let (cbtn, cfg) = ctx.add_btn(
        ui,
        actions,
        DashboardCommand::Cancel,
        Style {
            flex_grow: 1.0,
            flex_basis: length(0.0),
            min_size: Size {
                width: length(0.0),
                height: length(56.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts::default(),
    );
    ui.add_text(
        cbtn,
        &labels.cancel,
        Style::default(),
        single_line_style(20.0, 400, cfg, Align::Center),
    );
    let (dbtn, dfg) = ctx.add_btn(
        ui,
        actions,
        DashboardCommand::Confirm,
        Style {
            flex_grow: 1.0,
            flex_basis: length(0.0),
            min_size: Size {
                width: length(0.0),
                height: length(56.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BtnOpts {
            danger: true,
            ..Default::default()
        },
    );
    ui.add_text(
        dbtn,
        &labels.delete,
        Style::default(),
        single_line_style(20.0, 400, dfg, Align::Center),
    );
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::{DashboardUi, TargetGroup};
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn confirm_modal_emits_cancel_and_confirm_regions() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            confirmation: Some(DashboardConfirmation {
                label: "Japanese".into(),
                action: DashboardAction::DeleteTarget {
                    group: TargetGroup::Microphone,
                    index: 1,
                },
            }),
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid confirm modal");
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Cancel))
        );
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Confirm))
        );
    }
}
