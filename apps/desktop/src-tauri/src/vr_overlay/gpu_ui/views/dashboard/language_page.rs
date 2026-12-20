//! Dashboard Language settings page (`DashboardPage::Language`).

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::single_line_style;
use super::super::widgets::{BoxPaintExt, BtnOpts};
use super::DashboardCtx;
use crate::vr_overlay::dashboard::{
    DashboardAction, DashboardCommand, DashboardPicker, TargetGroup,
};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};

pub(super) fn build(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;

    let lhead = ui.add_box(
        main,
        Style {
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 3],
            gap: Size {
                width: length(14.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let locked_note =
        (!labels.recognition_locked.is_empty()).then_some(labels.recognition_locked.as_str());
    let mic_rec_lbl = if labels.microphone_recognition_language.is_empty() {
        &labels.recognition_language
    } else {
        &labels.microphone_recognition_language
    };
    let spk_rec_lbl = if labels.speaker_recognition_language.is_empty() {
        &labels.recognition_language
    } else {
        &labels.speaker_recognition_language
    };
    for (cmd, icon, lbl, val, disabled, note) in [
        (
            DashboardCommand::Recognition(TargetGroup::Microphone),
            IconId::Mic,
            mic_rec_lbl,
            &view.language.microphone_recognition.summary,
            view.language.microphone_recognition.options.is_empty(),
            view.language
                .microphone_recognition
                .options
                .is_empty()
                .then_some(locked_note)
                .flatten(),
        ),
        (
            DashboardCommand::Recognition(TargetGroup::Speaker),
            IconId::Volume2,
            spk_rec_lbl,
            &view.language.speaker_recognition.summary,
            view.language.speaker_recognition.options.is_empty(),
            view.language
                .speaker_recognition
                .options
                .is_empty()
                .then_some(locked_note)
                .flatten(),
        ),
        (
            DashboardCommand::Picker(DashboardPicker::Mode),
            IconId::SlidersHorizontal,
            &labels.translation_mode,
            &view.language.mode.value,
            view.language.mode.options.is_empty(),
            None,
        ),
    ] {
        let (btn, fg) = ctx.add_btn(
            ui,
            lhead,
            cmd,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(74.0),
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
                    top: length(10.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            BtnOpts {
                disabled,
                ..Default::default()
            },
        );
        ui.add_icon(btn, icon, 22.0, 1.9, theme.primary_ink);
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
            lbl,
            Style::default(),
            single_line_style(15.0, 400, theme.text_secondary, Align::Left),
        );
        ui.add_text(
            copy,
            val,
            Style::default(),
            single_line_style(19.0, 600, fg, Align::Left),
        );
        if let Some(n) = note {
            ui.add_text(
                copy,
                n,
                Style::default(),
                single_line_style(13.0, 400, theme.text_secondary, Align::Left),
            );
        }
        ui.add_icon(btn, IconId::ChevronRight, 20.0, 1.9, fg);
    }

    let trans_off = view.language.mode.options.iter().any(|o| {
        o.value == "disabled"
            && (view.language.mode.value == o.label || view.language.mode.value == o.value)
    });
    if trans_off {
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
                .bg(theme.surface)
                .border(1.0, theme.border)
                .radius(14.0),
        );
        ui.add_icon(b, IconId::TriangleAlert, 22.0, 1.9, theme.text_secondary);
        ui.add_text(
            b,
            &labels.translation_off_hint,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(18.0, 400, theme.text_secondary, Align::Left),
        );
    }

    let cols = ui.add_box(
        main,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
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
    for (group, icon, heading, targets) in [
        (
            TargetGroup::Microphone,
            IconId::Mic,
            &labels.microphone_language,
            &view.language.microphone_targets,
        ),
        (
            TargetGroup::Speaker,
            IconId::Volume2,
            &labels.speaker_language,
            &view.language.speaker_targets,
        ),
    ] {
        let card = ui.add_box(
            cols,
            Style {
                flex_direction: FlexDirection::Column,
                gap: Size {
                    width: length(0.0),
                    height: length(12.0),
                },
                padding: Rect {
                    left: length(20.0),
                    right: length(20.0),
                    top: length(18.0),
                    bottom: length(18.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(theme.surface)
                .border(2.0, theme.border)
                .radius(20.0)
                .tap_opacity(if trans_off { 0.68 } else { 1.0 }),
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
                ..Default::default()
            },
            BoxPaint::new(),
        );
        ui.add_icon(chead, icon, 24.0, 1.9, theme.primary_ink);
        ui.add_text(
            chead,
            heading,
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
        let list = ui.add_box(
            card,
            Style {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                gap: Size {
                    width: length(0.0),
                    height: length(12.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        for (index, choice) in targets.iter().enumerate() {
            let trow = ui.add_box(
                list,
                Style {
                    flex_direction: FlexDirection::Row,
                    gap: Size {
                        width: length(8.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new(),
            );
            let (tbtn, tfg) = ctx.add_btn(
                ui,
                trow,
                DashboardCommand::Picker(DashboardPicker::Target { group, index }),
                Style {
                    flex_grow: 1.0,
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
                        right: length(14.0),
                        top: length(8.0),
                        bottom: length(8.0),
                    },
                    ..Default::default()
                },
                BtnOpts {
                    disabled: choice.options.is_empty(),
                    ..Default::default()
                },
            );
            if index == 0 {
                let badge = ui.add_box(
                    tbtn,
                    Style {
                        padding: Rect {
                            left: length(10.0),
                            right: length(10.0),
                            top: length(3.0),
                            bottom: length(3.0),
                        },
                        ..Default::default()
                    },
                    BoxPaint::new().bg(theme.primary_soft).radius(999.0),
                );
                ui.add_text(
                    badge,
                    if labels.preferred.is_empty() {
                        "Primary"
                    } else {
                        &labels.preferred
                    },
                    Style::default(),
                    single_line_style(15.0, 600, theme.primary_ink, Align::Center),
                );
            } else {
                let badge = ui.add_box(
                    tbtn,
                    Style {
                        min_size: Size {
                            width: length(32.0),
                            height: auto(),
                        },
                        padding: Rect {
                            left: length(10.0),
                            right: length(10.0),
                            top: length(3.0),
                            bottom: length(3.0),
                        },
                        ..Default::default()
                    },
                    BoxPaint::new()
                        .bg(theme.surface_subtle)
                        .border(1.0, theme.border)
                        .radius(999.0),
                );
                ui.add_text(
                    badge,
                    (index + 1).to_string(),
                    Style::default(),
                    single_line_style(15.0, 600, theme.text_secondary, Align::Center),
                );
            }
            ui.add_text(
                tbtn,
                &choice.value,
                Style {
                    flex_grow: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                single_line_style(20.0, 600, tfg, Align::Right),
            );
            ui.add_icon(tbtn, IconId::ChevronRight, 22.0, 1.9, tfg);

            if targets.len() > 1 {
                let (ub, ufg) = ctx.add_btn(
                    ui,
                    trow,
                    DashboardCommand::Action(DashboardAction::MoveTarget {
                        group,
                        index,
                        offset: -1,
                    }),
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
                        disabled: index == 0,
                        ..Default::default()
                    },
                );
                ui.add_icon(ub, IconId::ArrowUp, 22.0, 1.9, ufg);
                let (db, dfg) = ctx.add_btn(
                    ui,
                    trow,
                    DashboardCommand::Action(DashboardAction::MoveTarget {
                        group,
                        index,
                        offset: 1,
                    }),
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
                        disabled: index + 1 >= targets.len(),
                        ..Default::default()
                    },
                );
                ui.add_icon(db, IconId::ArrowDown, 22.0, 1.9, dfg);
                let (delb, delfg) = ctx.add_btn(
                    ui,
                    trow,
                    DashboardCommand::Action(DashboardAction::DeleteTarget { group, index }),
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
                        danger: true,
                        ..Default::default()
                    },
                );
                ui.add_icon(delb, IconId::Trash2, 22.0, 1.9, delfg);
            }
        }
        let (abtn, afg) = ctx.add_btn(
            ui,
            card,
            DashboardCommand::Action(DashboardAction::AddTarget(group)),
            Style {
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
                disabled: !view.language.can_add || targets.len() >= 3,
                ..Default::default()
            },
        );
        ui.add_icon(abtn, IconId::Plus, 22.0, 1.9, afg);
        ui.add_text(
            abtn,
            &labels.add_target,
            Style::default(),
            single_line_style(20.0, 400, afg, Align::Center),
        );
    }

    // Presets bar.
    let presets = ui.add_box(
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
                top: length(14.0),
                bottom: length(14.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface)
            .border(2.0, theme.border)
            .radius(20.0),
    );
    ui.add_icon(presets, IconId::Bookmark, 24.0, 1.9, theme.primary_ink);
    ui.add_text(
        presets,
        &labels.presets,
        Style::default(),
        single_line_style(22.0, 600, theme.text, Align::Left),
    );
    let pill = ui.add_box(
        presets,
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
        pill,
        format!("{} / 5", view.language.presets.options.len()),
        Style::default(),
        single_line_style(15.0, 600, theme.text_secondary, Align::Center),
    );
    ui.add_box(
        presets,
        Style {
            flex_grow: 1.0,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    if view.language.presets.options.is_empty() {
        ui.add_text(
            presets,
            &labels.no_presets,
            Style::default(),
            single_line_style(18.0, 400, theme.text_secondary, Align::Left),
        );
    } else {
        let (abtn, afg) = ctx.add_btn(
            ui,
            presets,
            DashboardCommand::Picker(DashboardPicker::ApplyPreset),
            Style {
                size: Size {
                    width: auto(),
                    height: length(52.0),
                },
                flex_shrink: 0.0,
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
            BtnOpts::default(),
        );
        ui.add_icon(abtn, IconId::Check, 22.0, 1.9, afg);
        ui.add_text(
            abtn,
            &labels.apply_preset,
            Style::default(),
            single_line_style(20.0, 400, afg, Align::Center),
        );
    }
    let (sbtn, sfg) = ctx.add_btn(
        ui,
        presets,
        DashboardCommand::Action(DashboardAction::SaveLanguagePreset(String::new())),
        Style {
            size: Size {
                width: auto(),
                height: length(52.0),
            },
            flex_shrink: 0.0,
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
            disabled: !view.language.can_save_preset,
            ..Default::default()
        },
    );
    ui.add_icon(sbtn, IconId::Plus, 22.0, 1.9, sfg);
    ui.add_text(
        sbtn,
        &labels.save_preset,
        Style::default(),
        single_line_style(20.0, 400, sfg, Align::Center),
    );
    if !view.language.presets.options.is_empty() {
        let (dbtn, dfg) = ctx.add_btn(
            ui,
            presets,
            DashboardCommand::Picker(DashboardPicker::DeletePreset),
            Style {
                size: Size {
                    width: auto(),
                    height: length(52.0),
                },
                flex_shrink: 0.0,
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
                danger: true,
                ..Default::default()
            },
        );
        ui.add_icon(dbtn, IconId::Trash2, 22.0, 1.9, dfg);
        ui.add_text(
            dbtn,
            &labels.delete,
            Style::default(),
            single_line_style(20.0, 400, dfg, Align::Center),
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
    fn language_page_emits_recognition_mode_and_preset_regions() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            page: DashboardPage::Language,
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, false);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid language page");
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Picker(DashboardPicker::Mode)))
        );
        assert!(layout.regions.iter().any(|r| {
            r.dashboard == Some(DashboardCommand::Recognition(TargetGroup::Microphone))
        }));
    }
}
