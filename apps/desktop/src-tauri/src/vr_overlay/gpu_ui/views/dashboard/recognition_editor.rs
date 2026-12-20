//! Dashboard ASR recognition language editor sub-view.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::BtnOpts;
use super::super::{single_line_style, text_style};
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{DashboardAction, DashboardCommand, TargetGroup};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::text::TextStyle;

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    main: NodeId,
    ctx: &mut DashboardCtx<'_>,
    group: TargetGroup,
) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;
    let choice = view.language.recognition(group);

    let card = ui.add_box(
        main,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(12.0),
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
    let rhead = ui.add_box(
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
        rhead,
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
    let rtitle_box = ui.add_box(
        rhead,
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
        rtitle_box,
        if group == TargetGroup::Microphone {
            IconId::Mic
        } else {
            IconId::Volume2
        },
        24.0,
        1.9,
        theme.primary_ink,
    );
    let rtitle = match group {
        TargetGroup::Microphone if !labels.microphone_recognition_language.is_empty() => {
            &labels.microphone_recognition_language
        }
        TargetGroup::Speaker if !labels.speaker_recognition_language.is_empty() => {
            &labels.speaker_recognition_language
        }
        _ => &labels.recognition_language,
    };
    ui.add_text(
        rtitle_box,
        rtitle,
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
    let count_pill = ui.add_box(
        rtitle_box,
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
        count_pill,
        format!("{} / {}", choice.selected.len(), choice.max_selected),
        Style::default(),
        single_line_style(15.0, 600, theme.text_secondary, Align::Center),
    );
    let auto_lbl = if labels.recognition_auto.is_empty() {
        "Auto"
    } else {
        &labels.recognition_auto
    };
    let (abtn, afg) = ctx.add_btn(
        ui,
        rhead,
        DashboardCommand::Action(DashboardAction::ClearRecognitionLanguages(group)),
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(52.0),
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
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        BtnOpts {
            active: choice.selected.is_empty(),
            disabled: choice.selected.is_empty() || choice.options.is_empty(),
            ..Default::default()
        },
    );
    ui.add_icon(abtn, IconId::RotateCcw, 20.0, 1.9, afg);
    ui.add_text(
        abtn,
        auto_lbl,
        Style::default(),
        single_line_style(18.0, 600, afg, Align::Center),
    );

    let selected_strip = ui.add_box(
        card,
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(64.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            padding: Rect {
                left: length(12.0),
                right: length(12.0),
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
    if choice.selected.is_empty() {
        ui.add_text(
            selected_strip,
            auto_lbl,
            Style {
                flex_grow: 1.0,
                ..Default::default()
            },
            single_line_style(18.0, 400, theme.text_secondary, Align::Left),
        );
    } else {
        let chip_grid = ui.add_box(
            selected_strip,
            Style {
                flex_grow: 1.0,
                display: Display::Grid,
                grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 4],
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        for (index, item) in choice.selected.iter().enumerate() {
            let chip = ui.add_box(
                chip_grid,
                Style {
                    min_size: Size {
                        width: length(0.0),
                        height: length(46.0),
                    },
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    gap: Size {
                        width: length(6.0),
                        height: length(0.0),
                    },
                    padding: Rect {
                        left: length(8.0),
                        right: length(6.0),
                        top: length(4.0),
                        bottom: length(4.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new()
                    .bg(theme.surface)
                    .border(1.0, theme.border)
                    .radius(12.0),
            );
            let rank = ui.add_box(
                chip,
                Style {
                    min_size: Size {
                        width: length(24.0),
                        height: auto(),
                    },
                    padding: Rect {
                        left: length(7.0),
                        right: length(7.0),
                        top: length(2.0),
                        bottom: length(2.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new()
                    .bg(if index == 0 {
                        theme.primary_soft
                    } else {
                        theme.surface_subtle
                    })
                    .radius(999.0),
            );
            ui.add_text(
                rank,
                (index + 1).to_string(),
                Style::default(),
                single_line_style(
                    14.0,
                    600,
                    if index == 0 {
                        theme.primary_ink
                    } else {
                        theme.text_secondary
                    },
                    Align::Center,
                ),
            );
            ui.add_text(
                chip,
                &item.label,
                Style {
                    flex_grow: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                single_line_style(17.0, 600, theme.text, Align::Left),
            );
            if index > 0 {
                let can_prio =
                    item.can_prioritize || choice.options.iter().any(|opt| opt.value == item.value);
                let (pb, pfg) = ctx.add_btn(
                    ui,
                    chip,
                    DashboardCommand::Action(DashboardAction::PrioritizeRecognitionLanguage {
                        group,
                        index,
                    }),
                    Style {
                        size: Size {
                            width: length(34.0),
                            height: length(34.0),
                        },
                        align_items: AlignItems::CENTER,
                        justify_content: JustifyContent::CENTER,
                        ..Default::default()
                    },
                    BtnOpts {
                        icon: true,
                        disabled: !can_prio,
                        ..Default::default()
                    },
                );
                ui.add_icon(pb, IconId::ArrowUp, 18.0, 1.9, pfg);
            }
            let (rb, rfg) = ctx.add_btn(
                ui,
                chip,
                DashboardCommand::Action(DashboardAction::ToggleRecognitionLanguage {
                    group,
                    value: item.value.clone(),
                }),
                Style {
                    size: Size {
                        width: length(34.0),
                        height: length(34.0),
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
            ui.add_icon(rb, IconId::X, 18.0, 1.9, rfg);
        }
    }

    if let Some(note) = choice.note.as_deref().filter(|s| !s.is_empty()) {
        let warn = choice.note_is_warning;
        let nbox = ui.add_box(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(14.0),
                    right: length(14.0),
                    top: length(8.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(if warn {
                    theme.error_soft
                } else {
                    theme.surface_subtle
                })
                .border(
                    1.0,
                    if warn {
                        theme.error_border
                    } else {
                        theme.border
                    },
                )
                .radius(14.0),
        );
        ui.add_icon(
            nbox,
            if warn {
                IconId::TriangleAlert
            } else {
                IconId::Info
            },
            20.0,
            1.9,
            if warn {
                theme.error
            } else {
                theme.text_secondary
            },
        );
        ui.add_text(
            nbox,
            note,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            text_style(
                16.0,
                400,
                if warn {
                    theme.error
                } else {
                    theme.text_secondary
                },
            ),
        );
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
        let rows = choice.options.len().div_ceil(3).max(1);
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 3],
            grid_template_rows: vec![minmax(length(0.0), fr(1.0_f32)); rows],
            gap: Size {
                width: length(16.0),
                height: length(10.0),
            },
            ..Default::default()
        }
    };
    let grid = ui.add_box(card, grid_style, BoxPaint::new());
    let at_limit = choice.selected.len() >= choice.max_selected;
    for opt in &choice.options {
        let selected_pos = choice.selected.iter().position(|s| s.value == opt.value);
        let selected = selected_pos.is_some();
        let (btn, fg) = ctx.add_btn(
            ui,
            grid,
            DashboardCommand::Action(DashboardAction::ToggleRecognitionLanguage {
                group,
                value: opt.value.clone(),
            }),
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(if compact { 76.0 } else { 0.0 }),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(10.0),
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
            BtnOpts {
                active: selected,
                disabled: !selected && at_limit,
                ..Default::default()
            },
        );
        if let Some(pos) = selected_pos {
            let badge = ui.add_box(
                btn,
                Style {
                    min_size: Size {
                        width: length(26.0),
                        height: auto(),
                    },
                    padding: Rect {
                        left: length(8.0),
                        right: length(8.0),
                        top: length(2.0),
                        bottom: length(2.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new().bg(theme.surface).radius(999.0),
            );
            ui.add_text(
                badge,
                (pos + 1).to_string(),
                Style::default(),
                single_line_style(14.0, 600, theme.primary_ink, Align::Center),
            );
        }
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
    use crate::vr_overlay::dashboard::DashboardUi;
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn recognition_editor_emits_clear_and_toggle_regions() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            recognition_editor: Some(TargetGroup::Microphone),
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid recognition editor");
        assert!(layout.regions.iter().any(|r| {
            matches!(
                r.dashboard,
                Some(DashboardCommand::Action(
                    DashboardAction::ToggleRecognitionLanguage {
                        group: TargetGroup::Microphone,
                        ..
                    }
                ))
            )
        }));
    }
}
