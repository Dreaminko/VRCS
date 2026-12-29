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

    #[test]
    fn rules_tab_sliders_stay_within_track_and_card_bounds() {
        use crate::vr_overlay::gpu_ui::draw::InstanceKind;

        let (surf_w, surf_h) = crate::vr_overlay::gpu_ui::views::surface_size(SurfaceId::MenuPanel);
        let surf_w = surf_w as f32;
        let surf_h = surf_h as f32;
        let card_left = 36.0_f32;
        let card_right = 1244.0_f32;

        for (radius_m, fov_deg, pressed) in [
            (0.0_f32, 30.0_f32, Some(32u8)),
            (4.5, 120.0, None),
            (10.0, 180.0, Some(32u8)),
        ] {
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
                    radius_m,
                }),
                view_priority: Some(player_display::ViewPriority {
                    enabled: true,
                    horizontal_fov_deg: fov_deg,
                    local_view: true,
                }),
                ..Default::default()
            };
            let menu_ui = Ui {
                page: Page::Rules,
                ..Default::default()
            };
            let state = panel_state(view, menu_ui, pressed, pressed, None);
            let (layout, draw) = render_menu_panel(&mut text, &state, &mut runtime, Instant::now());
            layout
                .validate(SurfaceId::MenuPanel)
                .expect("valid rules layout");

            for (region_id, progress) in [
                (32u8, radius_m / 10.0),
                (51u8, (fov_deg - 30.0) / (180.0 - 30.0)),
            ] {
                let region = layout
                    .regions
                    .iter()
                    .find(|r| r.id == region_id)
                    .expect("slider track region");
                let track_l = region.bounds[0] * surf_w;
                let track_t = region.bounds[1] * surf_h;
                let track_r = region.bounds[2] * surf_w;
                let track_b = region.bounds[3] * surf_h;
                let track_w = track_r - track_l;
                assert!(
                    track_l > card_left && track_r < card_right,
                    "track {region_id} out of card bounds: [{track_l}, {track_r}]"
                );

                // Rail and optional fill share the track's vertical band (y = track_t + 24, h = 12).
                let rail_rects: Vec<[f32; 4]> = draw
                    .instances
                    .iter()
                    .filter(|i| {
                        i.kind == InstanceKind::Rect as u32
                            && (i.rect[3] - 12.0).abs() < 0.5
                            && (i.rect[1] - (track_t + 24.0)).abs() < 1.5
                    })
                    .map(|i| i.rect)
                    .collect();
                assert!(
                    !rail_rects.is_empty(),
                    "missing rail rect for slider {region_id}"
                );
                let rail = rail_rects[0];
                assert!(
                    (rail[0] - track_l).abs() <= 1.0 && (rail[2] - track_w).abs() <= 1.0,
                    "slider {region_id} rail {rail:?} does not match track [{track_l}, {track_r}]"
                );
                if progress > 0.0 {
                    assert_eq!(rail_rects.len(), 2, "expected rail + fill for {region_id}");
                    let fill = rail_rects[1];
                    assert!(
                        (fill[0] - track_l).abs() <= 1.0
                            && (fill[2] - track_w * progress).abs() <= 1.5
                            && fill[0] + fill[2] <= track_r + 1.0,
                        "slider {region_id} fill {fill:?} overflows or mismatches progress {progress}"
                    );
                }

                // Thumb has a 3px border and stays inside card bounds with center at progress.
                let expected_cx = track_l + track_w * progress;
                let thumb = draw
                    .instances
                    .iter()
                    .find(|i| {
                        i.kind == InstanceKind::Rect as u32
                            && (i.border_width - 3.0).abs() < 0.1
                            && i.rect[1] >= track_t
                            && i.rect[1] + i.rect[3] <= track_b
                    })
                    .expect("slider thumb rect");
                let thumb_cx = thumb.rect[0] + thumb.rect[2] * 0.5;
                assert!(
                    (thumb_cx - expected_cx).abs() <= 1.5,
                    "slider {region_id} thumb center {thumb_cx} != expected {expected_cx}"
                );
                assert!(
                    thumb.rect[0] >= card_left && thumb.rect[0] + thumb.rect[2] <= card_right,
                    "slider {region_id} thumb {:?} exceeds card [{card_left}, {card_right}]",
                    thumb.rect
                );

                // Scale labels at bottom of track must stay within the track's bounds.
                let scale_glyphs: Vec<[f32; 4]> = draw
                    .instances
                    .iter()
                    .filter(|i| {
                        i.kind == InstanceKind::MaskR8 as u32
                            && i.rect[1] >= track_t + 45.0
                            && i.rect[1] + i.rect[3] <= track_b + 1.0
                    })
                    .map(|i| i.rect)
                    .collect();
                assert!(
                    scale_glyphs.len() >= 2,
                    "expected scale label glyphs inside track {region_id} vertical band"
                );
                for g in scale_glyphs {
                    assert!(
                        g[0] >= track_l - 2.0 && g[0] + g[2] <= track_r + 2.0,
                        "slider {region_id} scale glyph {g:?} outside track [{track_l}, {track_r}]"
                    );
                }
            }
        }
    }
}
