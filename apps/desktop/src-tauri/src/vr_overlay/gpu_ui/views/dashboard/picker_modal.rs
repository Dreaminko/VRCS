//! Dashboard paginated option picker modal.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::single_line_style;
use super::super::widgets::BtnOpts;
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{
    DashboardChoice, DashboardCommand, DashboardPicker, PICKER_PAGE_SIZE, TargetGroup,
};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::text::TextStyle;

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    main: NodeId,
    ctx: &mut DashboardCtx<'_>,
    picker: &DashboardPicker,
    choice: &DashboardChoice,
) {
    let labels = &ctx.view.labels;
    let theme = ctx.theme;
    let dash_ui = ctx.dash_ui;

    let card = ui.add_box(
        main,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            flex_direction: FlexDirection::Column,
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
    let phead = ui.add_box(
        card,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(12.0),
                height: length(0.0),
            },
            margin: Rect {
                bottom: length(16.0),
                left: length(0.0),
                right: length(0.0),
                top: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let (bbtn, bfg) = ctx.add_btn(
        ui,
        phead,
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
    let ptitle_box = ui.add_box(
        phead,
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
    let picon = match picker {
        DashboardPicker::DeletePreset => IconId::Trash2,
        DashboardPicker::ApplyPreset => IconId::Bookmark,
        DashboardPicker::Mode => IconId::SlidersHorizontal,
        _ => IconId::Languages,
    };
    ui.add_icon(
        ptitle_box,
        picon,
        24.0,
        1.9,
        if matches!(picker, DashboardPicker::DeletePreset) {
            theme.error
        } else {
            theme.primary_ink
        },
    );
    let ptitle = match picker {
        DashboardPicker::Mode => labels.translation_mode.clone(),
        DashboardPicker::Target { group, index } => format!(
            "{} · #{}",
            match group {
                TargetGroup::Microphone => &labels.microphone_language,
                TargetGroup::Speaker => &labels.speaker_language,
            },
            index + 1
        ),
        DashboardPicker::DeletePreset => {
            if labels.delete_preset_title.is_empty() {
                labels.delete.clone()
            } else {
                labels.delete_preset_title.clone()
            }
        }
        DashboardPicker::ApplyPreset => labels.apply_preset.clone(),
    };
    ui.add_text(
        ptitle_box,
        ptitle,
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

    let total_pages = choice.options.len().div_ceil(PICKER_PAGE_SIZE).max(1);
    let page = dash_ui.picker_page.min(total_pages - 1);
    if total_pages > 1 {
        let pager = ui.add_box(
            phead,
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
        ui.add_text(
            pager,
            format!("{} / {}", page + 1, total_pages),
            Style {
                min_size: Size {
                    width: length(72.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(20.0, 400, theme.text_secondary, Align::Center),
        );
        let (pb, pfg) = ctx.add_btn(
            ui,
            pager,
            DashboardCommand::PickerPage(-1),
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
                disabled: page == 0,
                ..Default::default()
            },
        );
        ui.add_icon(pb, IconId::ChevronLeft, 22.0, 1.9, pfg);
        let (nb, nfg) = ctx.add_btn(
            ui,
            pager,
            DashboardCommand::PickerPage(1),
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
                disabled: page + 1 >= total_pages,
                ..Default::default()
            },
        );
        ui.add_icon(nb, IconId::ChevronRight, 22.0, 1.9, nfg);
    }

    let compact = choice.options.len() <= 6;
    let single_col = compact && choice.options.len() <= 3;
    let cols = if single_col {
        1
    } else if compact {
        2
    } else {
        3
    };
    let grid_style = if compact {
        Style {
            flex_grow: 1.0,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            max_size: Size {
                width: length(if single_col { 620.0 } else { 920.0 }),
                height: auto(),
            },
            align_self: Some(AlignSelf::CENTER),
            justify_content: JustifyContent::CENTER,
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); cols],
            gap: Size {
                width: length(16.0),
                height: length(12.0),
            },
            ..Default::default()
        }
    } else {
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 3],
            grid_template_rows: vec![minmax(length(0.0), fr(1.0_f32)); 5],
            gap: Size {
                width: length(16.0),
                height: length(12.0),
            },
            ..Default::default()
        }
    };
    let grid = ui.add_box(card, grid_style, BoxPaint::new());
    let start = page * PICKER_PAGE_SIZE;
    let end = (start + PICKER_PAGE_SIZE).min(choice.options.len());
    let deleting = matches!(picker, DashboardPicker::DeletePreset);
    for (idx, opt) in choice.options[start..end].iter().enumerate() {
        let selected = !deleting && (choice.value == opt.value || choice.value == opt.label);
        let (btn, fg) = ctx.add_btn(
            ui,
            grid,
            DashboardCommand::Select(start + idx),
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(if compact { 76.0 } else { 0.0 }),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                padding: Rect {
                    left: length(18.0),
                    right: length(18.0),
                    top: length(10.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            BtnOpts {
                active: selected,
                danger: deleting,
                ..Default::default()
            },
        );
        let fsz = if compact { 22.0 } else { 20.0 };
        ui.add_text(
            btn,
            &opt.label,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            TextStyle {
                font_size: fsz,
                line_height: (fsz * 1.25f32).round(),
                max_lines: Some(2),
                color: fg,
                ..Default::default()
            },
        );
        if selected {
            ui.add_icon(btn, IconId::Check, 22.0, 1.9, fg);
        }
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::{DashboardOption, DashboardUi};
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn picker_clamps_page_and_disables_next_on_last_page() {
        let mut view = fixture_dashboard();
        view.language.mode.options = (0..(PICKER_PAGE_SIZE + 2))
            .map(|i| DashboardOption {
                value: format!("m{i}"),
                label: format!("Mode {i}"),
            })
            .collect();
        let dash_ui = DashboardUi {
            picker: Some(DashboardPicker::Mode),
            picker_page: 99,
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid paginated picker");
        // Clamped to page 1: PickerPage(-1) is enabled, PickerPage(1) is disabled, Select(PICKER_PAGE_SIZE) is present.
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::PickerPage(-1)))
        );
        assert!(
            !layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::PickerPage(1)))
        );
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Select(PICKER_PAGE_SIZE)))
        );
    }
}
