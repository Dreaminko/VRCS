//! Rules tab of the wrist menu panel (`Page::Rules`).

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::{single_line_style, text_style};
use super::panel::{add_source_segments, label};
use super::slider_card::build_rule_slider_card;
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};
use crate::vr_overlay::player_display;
use crate::vr_overlay::surface_protocol::SurfaceState;
use crate::vr_overlay::wrist_menu::{Command, Slider, SliderAction};

const PROXIMITY_SLIDER: Slider = Slider {
    action: SliderAction::ProximityRadius,
    min: 0.0,
    max: 10.0,
    step: 0.5,
};
const VIEW_ANGLE_SLIDER: Slider = Slider {
    action: SliderAction::ViewHorizontalFov,
    min: 30.0,
    max: 180.0,
    step: 5.0,
};

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    panel: NodeId,
    state: &SurfaceState,
    view: &player_display::View,
    locked: bool,
) {
    let t = ui.theme;
    let rules = ui.add_box(
        panel,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(16.0),
            },
            padding: Rect {
                top: length(4.0),
                left: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );

    let card_border = if t.dark { t.border_strong } else { t.border };
    let inline_card = ui.add_box(
        rules,
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(118.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::SPACE_BETWEEN,
            gap: Size {
                width: length(20.0),
                height: length(0.0),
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
            .border(1.0, card_border)
            .radius(22.0),
    );
    let title_row = ui.add_box(
        inline_card,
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
        title_row,
        IconId::UsersRound,
        28.0,
        1.8,
        if locked { t.text_quiet } else { t.primary_ink },
    );
    ui.add_text(
        title_row,
        label(&view.labels, "sourceMode", "Player sources"),
        Style {
            flex_shrink: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(
            25.0,
            600,
            if locked { t.text_secondary } else { t.text },
            Align::Left,
        ),
    );
    add_source_segments(ui, inline_card, state, view, locked, 0.0);

    if view.available && (!view.processing_available || !view.player_mode) {
        let banner = ui.add_box(
            rules,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: length(52.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(12.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(18.0),
                    right: length(18.0),
                    top: length(10.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            BoxPaint::new()
                .bg(t.warning_soft)
                .border(1.0, t.warning_border)
                .radius(16.0),
        );
        ui.add_icon(banner, IconId::TriangleAlert, 24.0, 1.8, t.warning);
        ui.add_text(
            banner,
            label(
                &view.labels,
                "processingUnavailable",
                "Distance filtering requires per-player audio or Chatbox capture; view priority requires per-player audio and a connected Core.",
            ),
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            text_style(20.0, 400, t.warning),
        );
    }

    if let Some(prox) = &view.proximity {
        let prox_avail = view.proximity_available || view.player_mode;
        let restore = if prox.radius_m > 0.0 {
            (prox.radius_m.clamp(0.5, 10.0) * 2.0).round() / 2.0
        } else {
            5.0
        };
        let val = if prox.enabled { prox.radius_m } else { 0.0 };
        build_rule_slider_card(
            ui,
            rules,
            state,
            IconId::Radar,
            label(&view.labels, "proximityRadius", "Recognition distance"),
            None,
            val,
            locked || !prox_avail,
            locked || !prox_avail,
            54,
            Command::Display(player_display::Action::SetProximityRadius(
                if prox.enabled { 0.0 } else { restore },
            )),
            prox.enabled,
            32,
            PROXIMITY_SLIDER,
            [label(&view.labels, "proximityOff", "Off"), "10 m"],
            &|v| {
                if v > 0.0 {
                    format!("{v:.1} m")
                } else {
                    label(&view.labels, "proximityOff", "Off").to_owned()
                }
            },
            locked || !prox_avail || val <= 0.0,
            None,
        );
    }

    if let Some(vp) = &view.view_priority {
        let note = (view.available
            && view.player_mode
            && view.processing_available
            && vp.enabled
            && !vp.local_view)
            .then(|| {
                label(
                    &view.labels,
                    "viewWaiting",
                    "Waiting for view data; players currently run at normal priority.",
                )
            });
        build_rule_slider_card(
            ui,
            rules,
            state,
            IconId::Eye,
            label(&view.labels, "viewPriority", "Prioritize players in view"),
            Some(label(&view.labels, "viewAngle", "Horizontal view")),
            vp.horizontal_fov_deg,
            locked || !view.player_mode,
            locked || !view.player_mode || !vp.enabled,
            50,
            Command::Display(player_display::Action::SetViewPriority {
                enabled: !vp.enabled,
                horizontal_fov_deg: vp.horizontal_fov_deg,
            }),
            vp.enabled,
            51,
            VIEW_ANGLE_SLIDER,
            ["30°", "180°"],
            &|v| format!("{}°", v.round() as i32),
            locked || !view.player_mode || !vp.enabled,
            note,
        );
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use std::time::Instant;

    use super::super::panel::render_menu_panel;
    use super::super::test_support::panel_state;
    use super::*;
    use crate::vr_overlay::gpu_ui::SurfaceRuntimeState;
    use crate::vr_overlay::gpu_ui::text::TextEngine;
    use crate::vr_overlay::surface_protocol::SurfaceId;
    use crate::vr_overlay::wrist_menu::{Page, Ui};

    #[test]
    fn rules_tab_emits_source_mode_and_slider_regions() {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let view = player_display::View {
            available: true,
            player_mode: true,
            processing_available: true,
            proximity_available: true,
            source_mode: "everyone".into(),
            proximity: Some(player_display::Proximity {
                enabled: true,
                radius_m: 4.5,
            }),
            view_priority: Some(player_display::ViewPriority {
                enabled: true,
                horizontal_fov_deg: 90.0,
                local_view: false,
            }),
            ..Default::default()
        };
        let menu_ui = Ui {
            page: Page::Rules,
            ..Default::default()
        };
        let state = panel_state(view, menu_ui, None, None, None);
        let (layout, _) = render_menu_panel(&mut text, &state, &mut runtime, Instant::now());
        layout
            .validate(SurfaceId::MenuPanel)
            .expect("valid rules layout");

        // Source mode buttons (48, 49) + proximity toggle (54) & slider (32) + view toggle (50) & slider (51).
        for id in [48u8, 49, 54, 32, 50, 51] {
            assert!(
                layout
                    .regions
                    .iter()
                    .any(|r| r.id == id && r.menu.is_some()),
                "expected rules region {id}"
            );
        }
    }
}
