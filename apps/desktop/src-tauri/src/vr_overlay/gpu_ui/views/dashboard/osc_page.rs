//! Dashboard OSC & UniText settings page (`DashboardPage::Osc`).

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::BoxPaintExt;
use super::super::{single_line_style, text_style};
use super::DashboardCtx;
use crate::vr_overlay::dashboard::DashboardAction;
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::text::TextStyle;

pub(super) fn build(ui: &mut UiBuilder<'_>, main: NodeId, ctx: &mut DashboardCtx<'_>) {
    let view = ctx.view;
    let labels = &view.labels;
    let theme = ctx.theme;

    let card = ui.add_box(
        main,
        Style {
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(10.0),
            },
            padding: Rect {
                left: length(22.0),
                right: length(22.0),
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
    ui.add_icon(chead, IconId::Radio, 24.0, 1.9, theme.primary_ink);
    ui.add_text(
        chead,
        if labels.osc_title.is_empty() {
            &labels.osc_tab
        } else {
            &labels.osc_title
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
    let ep = ui.add_box(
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
        ep,
        &view.osc.endpoint,
        Style::default(),
        TextStyle {
            mono: true,
            ..single_line_style(15.0, 600, theme.text_secondary, Align::Center)
        },
    );
    ctx.add_toggle_row(
        ui,
        chead,
        DashboardAction::ToggleOsc,
        "",
        view.osc.enabled,
        false,
        None,
    );

    let obody = ui.add_box(
        card,
        Style {
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(10.0),
            },
            ..Default::default()
        },
        BoxPaint::new().tap_opacity(if view.osc.enabled { 1.0 } else { 0.68 }),
    );
    let otoggles = ui.add_box(
        obody,
        Style {
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 2],
            gap: Size {
                width: length(14.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    ctx.add_toggle_row(
        ui,
        otoggles,
        DashboardAction::ToggleOscOriginal,
        &labels.osc_original,
        view.osc.original,
        false,
        None,
    );
    ctx.add_toggle_row(
        ui,
        otoggles,
        DashboardAction::ToggleOscMuteSync,
        &labels.osc_mute_sync,
        view.osc.mute_sync,
        false,
        None,
    );
    ui.add_text(
        obody,
        &labels.osc_strategy,
        Style::default(),
        single_line_style(18.0, 600, theme.text, Align::Left),
    );
    ctx.add_segments(
        ui,
        obody,
        &view.osc.strategy,
        &|v| DashboardAction::SetOscStrategy(v.to_owned()),
        false,
        Style::default(),
        theme.surface_subtle,
    );
    let hint = ui.add_box(
        obody,
        Style {
            padding: Rect {
                left: length(14.0),
                right: length(14.0),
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
        hint,
        &labels.osc_hint,
        Style {
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        text_style(16.0, 400, theme.text_secondary),
    );

    if !view.unitext_available {
        return;
    }

    // UniText card.
    let ucard = ui.add_box(
        main,
        Style {
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(10.0),
            },
            padding: Rect {
                left: length(22.0),
                right: length(22.0),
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
    let uhead = ui.add_box(
        ucard,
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
    ui.add_icon(uhead, IconId::UniText, 24.0, 1.9, theme.primary_ink);
    ui.add_text(
        uhead,
        if labels.unitext_title.is_empty() {
            "UniText"
        } else {
            &labels.unitext_title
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
    if !view.unitext.endpoint.is_empty() {
        let uep = ui.add_box(
            uhead,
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
            uep,
            &view.unitext.endpoint,
            Style::default(),
            TextStyle {
                mono: true,
                ..single_line_style(15.0, 600, theme.text_secondary, Align::Center)
            },
        );
    }
    ctx.add_toggle_row(
        ui,
        uhead,
        DashboardAction::ToggleUnitext,
        "",
        view.unitext.enabled,
        !view.unitext.enabled && view.unitext.port_conflict,
        None,
    );

    if view.unitext.port_conflict && !labels.unitext_port_conflict.is_empty() {
        let conflict = ui.add_box(
            ucard,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(40.0),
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
                    top: length(6.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(theme.error_soft)
                .border(1.0, theme.error_border)
                .radius(14.0),
        );
        ui.add_icon(conflict, IconId::TriangleAlert, 20.0, 1.9, theme.error);
        ui.add_text(
            conflict,
            &labels.unitext_port_conflict,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(16.0, 400, theme.error, Align::Left),
        );
    }

    let ubody = ui.add_box(
        ucard,
        Style {
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
        BoxPaint::new().tap_opacity(if view.unitext.enabled { 1.0 } else { 0.68 }),
    );
    let utoggles = ui.add_box(
        ubody,
        Style {
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 2],
            gap: Size {
                width: length(14.0),
                height: length(10.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    ctx.add_toggle_row(
        ui,
        utoggles,
        DashboardAction::ToggleUnitextIncludeMicrophone,
        if labels.unitext_include_microphone.is_empty() {
            "Send my microphone subtitles"
        } else {
            &labels.unitext_include_microphone
        },
        view.unitext.include_microphone,
        false,
        None,
    );
    ctx.add_toggle_row(
        ui,
        utoggles,
        DashboardAction::ToggleUnitextMuteSync,
        if labels.unitext_mute_sync.is_empty() {
            "Sync VRChat microphone mute"
        } else {
            &labels.unitext_mute_sync
        },
        view.unitext.mute_sync,
        false,
        None,
    );
    ctx.add_toggle_row(
        ui,
        utoggles,
        DashboardAction::ToggleUnitextIncludeSpeaker,
        if labels.unitext_include_speaker.is_empty() {
            "Share others' subtitles"
        } else {
            &labels.unitext_include_speaker
        },
        view.unitext.include_speaker,
        false,
        None,
    );
    ctx.add_toggle_row(
        ui,
        utoggles,
        DashboardAction::ToggleUnitextPreserveOriginal,
        if labels.unitext_preserve_original.is_empty() {
            "Keep original text in output"
        } else {
            &labels.unitext_preserve_original
        },
        view.unitext.preserve_original,
        false,
        None,
    );
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::{DashboardCommand, DashboardPage, DashboardUi};
    use crate::vr_overlay::surface_protocol::SurfaceId;

    #[test]
    fn osc_page_disables_unitext_toggle_when_port_conflicts() {
        let mut view = fixture_dashboard();
        view.unitext.enabled = false;
        view.unitext.port_conflict = true;
        let dash_ui = DashboardUi {
            page: DashboardPage::Osc,
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid osc page");
        assert!(layout.regions.iter().any(|r| {
            r.dashboard == Some(DashboardCommand::Action(DashboardAction::ToggleOsc))
        }));
        assert!(!layout.regions.iter().any(|r| {
            r.dashboard == Some(DashboardCommand::Action(DashboardAction::ToggleUnitext))
        }));
    }

    #[test]
    fn osc_page_hides_unitext_card_when_unitext_feature_disabled() {
        let mut view = fixture_dashboard();
        view.unitext_available = false;
        view.unitext.enabled = true;
        let dash_ui = DashboardUi {
            page: DashboardPage::Osc,
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid osc page without unitext");
        assert!(layout.regions.iter().any(|r| {
            r.dashboard == Some(DashboardCommand::Action(DashboardAction::ToggleOsc))
        }));
        assert!(!layout.regions.iter().any(|r| {
            matches!(
                r.dashboard,
                Some(DashboardCommand::Action(
                    DashboardAction::ToggleUnitext
                        | DashboardAction::ToggleUnitextIncludeMicrophone
                        | DashboardAction::ToggleUnitextMuteSync
                        | DashboardAction::ToggleUnitextIncludeSpeaker
                        | DashboardAction::ToggleUnitextPreserveOriginal
                ))
            )
        }));
    }
}
