//! Rule slider card widget for the wrist menu Rules tab.

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::{single_line_style, surface_size, text_style};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, RegionPayload, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::theme::Color;
use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceState};
use crate::vr_overlay::wrist_menu::{Command, Slider};

#[allow(clippy::too_many_arguments)]
pub(super) fn build_rule_slider_card(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    icon: IconId,
    title: &str,
    subtitle: Option<&str>,
    value: f32,
    card_disabled: bool,
    slider_disabled: bool,
    toggle_id: u8,
    toggle_command: Command,
    toggle_checked: bool,
    slider_id: u8,
    slider_command: Slider,
    scale: [&str; 2],
    format_value: &dyn Fn(f32) -> String,
    value_muted: bool,
    note: Option<&str>,
) {
    let t = ui.theme;
    // Live pointer preview while dragging the slider track (`vr-menu-slider-track` is centered inside `1248px` card).
    let shown = if !slider_disabled
        && state.pressed == Some(slider_id)
        && let Some([px, _]) = state.pointer
    {
        // Card inner width = 1248 - 40(panel pad) - 48(card pad) = 1160; track width = 1120 (`calc(100% - 40px)`).
        let surface_w = surface_size(SurfaceId::MenuPanel).0 as f32;
        let track_left = (surface_w - 1120.0) * 0.5;
        let fraction = ((px * surface_w - track_left) / 1120.0).clamp(0.0, 1.0) as f64;
        let raw = slider_command.min + fraction * (slider_command.max - slider_command.min);
        let q = slider_command.min
            + ((raw - slider_command.min) / slider_command.step).round() * slider_command.step;
        (((q.clamp(slider_command.min, slider_command.max)) * 10.0).round() / 10.0) as f32
    } else {
        value.clamp(slider_command.min as f32, slider_command.max as f32)
    };
    let progress = ((f64::from(shown) - slider_command.min)
        / (slider_command.max - slider_command.min))
        .clamp(0.0, 1.0) as f32;

    let card = ui.add_box(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(12.0),
            },
            padding: Rect {
                left: length(24.0),
                right: length(24.0),
                top: length(18.0),
                bottom: length(18.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(t.surface_elevated)
            .border(1.0, if t.dark { t.border_strong } else { t.border })
            .radius(22.0),
    );

    let head = ui.add_box(
        card,
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(72.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::SPACE_BETWEEN,
            gap: Size {
                width: length(16.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let title_box = ui.add_box(
        head,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(14.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    ui.add_icon(
        title_box,
        icon,
        28.0,
        1.8,
        if card_disabled {
            t.text_quiet
        } else {
            t.primary_ink
        },
    );
    let title_col = ui.add_box(
        title_box,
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
        title_col,
        title,
        Style::default(),
        single_line_style(
            25.0,
            600,
            if card_disabled {
                t.text_secondary
            } else {
                t.text
            },
            Align::Left,
        ),
    );
    if let Some(sub) = subtitle {
        ui.add_text(
            title_col,
            sub,
            Style::default(),
            single_line_style(19.0, 400, t.text_secondary, Align::Left),
        );
    }

    let ctrls = ui.add_box(
        head,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(14.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let pill = ui.add_box(
        ctrls,
        Style {
            min_size: Size {
                width: length(112.0),
                height: length(42.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            padding: Rect {
                left: length(16.0),
                right: length(16.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(if value_muted {
                t.surface_subtle
            } else {
                t.primary_soft
            })
            .border(
                1.0,
                if value_muted {
                    t.border
                } else {
                    t.primary_ink.with_alpha(0.32)
                },
            )
            .radius(21.0),
    );
    ui.add_text(
        pill,
        format_value(shown),
        Style::default(),
        single_line_style(
            23.0,
            650,
            if value_muted {
                t.text_quiet
            } else {
                t.primary_ink
            },
            Align::Center,
        ),
    );

    let thov = !card_disabled && state.hovered == Some(toggle_id);
    let tpress = !card_disabled && state.pressed == Some(toggle_id);
    let mut tpaint = BoxPaint::new()
        .bg(if tpress {
            t.primary_soft
        } else if thov {
            t.primary_softer
        } else {
            Color::TRANSPARENT
        })
        .border(
            2.0,
            if thov || tpress {
                t.primary_ink
            } else {
                Color::TRANSPARENT
            },
        )
        .radius(36.0);
    if card_disabled {
        tpaint.opacity = 0.42;
    }
    let tbtn = ui.add_box(
        ctrls,
        Style {
            min_size: Size {
                width: length(88.0),
                height: length(72.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            padding: Rect {
                left: length(12.0),
                right: length(12.0),
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        tpaint,
    );
    if !card_disabled {
        ui.set_region(tbtn, RegionPayload::Menu(toggle_id, false, toggle_command));
    }
    let track_sw = ui.add_box(
        tbtn,
        Style {
            size: Size {
                width: length(64.0),
                height: length(36.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(if toggle_checked {
                t.primary
            } else {
                t.border_strong
            })
            .radius(18.0),
    );
    ui.add_box(
        track_sw,
        Style {
            position: Position::Absolute,
            inset: Rect {
                top: length(4.0),
                left: length(if toggle_checked { 32.0 } else { 4.0 }),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(28.0),
                height: length(28.0),
            },
            ..Default::default()
        },
        BoxPaint::new().bg(Color::WHITE).radius(14.0),
    );

    // Slider row.
    let slider_wrap = ui.add_box(
        card,
        Style {
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let shov = !slider_disabled && state.hovered == Some(slider_id);
    let spress = !slider_disabled && state.pressed == Some(slider_id);
    let mut spaint = BoxPaint::new().radius(16.0);
    if slider_disabled {
        spaint.opacity = 0.42;
    }
    let track = ui.add_box(
        slider_wrap,
        Style {
            position: Position::Relative,
            size: Size {
                width: percent(0.965),
                height: length(80.0),
            },
            ..Default::default()
        },
        spaint,
    );
    if !slider_disabled {
        ui.set_region(
            track,
            RegionPayload::Menu(slider_id, false, Command::Slider(slider_command)),
        );
    }
    let rail = ui.add_box(
        track,
        Style {
            position: Position::Absolute,
            inset: Rect {
                top: length(24.0),
                left: length(0.0),
                right: length(0.0),
                bottom: auto(),
            },
            size: Size {
                width: auto(),
                height: length(12.0),
            },
            ..Default::default()
        },
        BoxPaint::new().bg(t.border_strong).radius(6.0),
    );
    if progress > 0.0 {
        ui.add_box(
            rail,
            Style {
                size: Size {
                    width: percent(progress),
                    height: percent(1.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(if slider_disabled {
                    t.text_quiet
                } else {
                    t.primary_ink
                })
                .radius(6.0),
        );
    }
    let thumb_size = if spress { 42.4 } else { 40.0 };
    let thumb_border = if slider_disabled {
        t.text_quiet
    } else if shown <= 0.0 && !shov && !spress {
        t.text_secondary
    } else {
        t.primary_ink
    };
    let mut thumb_paint = BoxPaint::new()
        .bg(if spress { t.primary_soft } else { t.surface })
        .border(3.0, thumb_border)
        .radius(thumb_size * 0.5);
    if shov || spress {
        thumb_paint = thumb_paint.outline(if spress { 8.0 } else { 6.0 }, 0.0, t.primary_soft, 0);
    }
    ui.add_box(
        track,
        Style {
            position: Position::Absolute,
            inset: Rect {
                top: length(30.0 - thumb_size * 0.5),
                left: percent(progress),
                right: auto(),
                bottom: auto(),
            },
            margin: Rect {
                left: length(-thumb_size * 0.5),
                right: length(0.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            size: Size {
                width: length(thumb_size),
                height: length(thumb_size),
            },
            ..Default::default()
        },
        thumb_paint,
    );
    let scale_row = ui.add_box(
        track,
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: length(0.0),
                right: length(0.0),
                bottom: length(2.0),
                top: auto(),
            },
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SPACE_BETWEEN,
            ..Default::default()
        },
        BoxPaint::new(),
    );
    ui.add_text(
        scale_row,
        scale[0],
        Style::default(),
        single_line_style(18.0, 400, t.text_secondary, Align::Left),
    );
    ui.add_text(
        scale_row,
        scale[1],
        Style::default(),
        single_line_style(18.0, 400, t.text_secondary, Align::Right),
    );

    if let Some(n) = note {
        let note_box = ui.add_box(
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
                    top: length(10.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            BoxPaint::new().bg(t.surface_subtle).radius(12.0),
        );
        ui.add_icon(note_box, IconId::Info, 20.0, 1.8, t.text_secondary);
        ui.add_text(
            note_box,
            n,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            text_style(19.0, 400, t.text_secondary),
        );
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use std::cell::RefCell;

    use super::super::test_support::panel_state;
    use super::*;
    use crate::vr_overlay::gpu_ui::text::TextEngine;
    use crate::vr_overlay::gpu_ui::theme::Theme;
    use crate::vr_overlay::player_display;
    use crate::vr_overlay::wrist_menu::{SliderAction, Ui};

    const TEST_SLIDER: Slider = Slider {
        action: SliderAction::ProximityRadius,
        min: 0.0,
        max: 10.0,
        step: 0.5,
    };

    #[test]
    fn slider_card_uses_live_drag_preview_when_pressed() {
        let mut text = TextEngine::new();
        let state = panel_state(
            player_display::View::default(),
            Ui::default(),
            None,
            Some(32),
            Some([0.5, 0.5]),
        );
        let (w, h) = surface_size(SurfaceId::MenuPanel);
        let mut ui = UiBuilder::new(&mut text, Theme::of(true), w, h);
        let root = ui.root();
        let seen = RefCell::new(None);

        build_rule_slider_card(
            &mut ui,
            root,
            &state,
            IconId::Radar,
            "Distance",
            None,
            2.0,
            false,
            false,
            54,
            Command::Display(player_display::Action::SetProximityRadius(0.0)),
            true,
            32,
            TEST_SLIDER,
            ["Off", "10 m"],
            &|v| {
                *seen.borrow_mut() = Some(v);
                format!("{v:.1} m")
            },
            false,
            None,
        );

        // Pointer at x=0.5 is the horizontal center of the symmetric track -> 5.0m preview.
        assert_eq!(*seen.borrow(), Some(5.0));

        ui.compute_layout();
        let (layout, _) = ui.emit(SurfaceId::MenuPanel, state.key, 1);
        assert!(layout.regions.iter().any(|r| r.id == 54 && !r.circle));
        assert!(
            layout.regions.iter().any(|r| {
                r.id == 32 && !r.circle && r.menu == Some(Command::Slider(TEST_SLIDER))
            })
        );
    }

    #[test]
    fn slider_card_ignores_drag_preview_and_omits_region_when_disabled() {
        let mut text = TextEngine::new();
        let state = panel_state(
            player_display::View::default(),
            Ui::default(),
            None,
            Some(32),
            Some([0.9, 0.5]),
        );
        let (w, h) = surface_size(SurfaceId::MenuPanel);
        let mut ui = UiBuilder::new(&mut text, Theme::of(true), w, h);
        let root = ui.root();
        let seen = RefCell::new(None);

        build_rule_slider_card(
            &mut ui,
            root,
            &state,
            IconId::Radar,
            "Distance",
            None,
            2.5,
            false,
            true,
            54,
            Command::Display(player_display::Action::SetProximityRadius(0.0)),
            false,
            32,
            TEST_SLIDER,
            ["Off", "10 m"],
            &|v| {
                *seen.borrow_mut() = Some(v);
                format!("{v:.1} m")
            },
            true,
            None,
        );

        assert_eq!(*seen.borrow(), Some(2.5));
        ui.compute_layout();
        let (layout, _) = ui.emit(SurfaceId::MenuPanel, state.key, 1);
        assert!(layout.regions.iter().any(|r| r.id == 54));
        assert!(!layout.regions.iter().any(|r| r.id == 32));
    }
}
