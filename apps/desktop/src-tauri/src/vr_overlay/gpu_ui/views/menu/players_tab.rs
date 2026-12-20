//! Players tab of the wrist menu panel (`Page::Players`).

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::menu_btn;
use super::super::{single_line_style, text_style};
use super::panel::{add_pagination, add_source_segments, label};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length, percent};
use crate::vr_overlay::gpu_ui::text::TextStyle;
use crate::vr_overlay::gpu_ui::theme::Color;
use crate::vr_overlay::player_display;
use crate::vr_overlay::surface_protocol::SurfaceState;
use crate::vr_overlay::wrist_menu::{Command, Group, PLAYERS_PER_PAGE, Page, Ui};

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    panel: NodeId,
    state: &SurfaceState,
    view: &player_display::View,
    menu_ui: &Ui,
    locked: bool,
) {
    let t = ui.theme;
    let current: Vec<_> = view.players.iter().filter(|p| p.current).collect();
    let history: Vec<_> = view.players.iter().filter(|p| !p.current).collect();
    let active_list = if menu_ui.group == Group::Current {
        &current
    } else {
        &history
    };
    let page_count = (active_list.len().div_ceil(PLAYERS_PER_PAGE)).max(1);
    let page = menu_ui.player_page.min(page_count - 1);
    let slice = &active_list
        [page * PLAYERS_PER_PAGE..((page + 1) * PLAYERS_PER_PAGE).min(active_list.len())];

    let toolbar = ui.add_box(
        panel,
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
    let group_seg = ui.add_box(
        toolbar,
        Style {
            flex_grow: 1.35,
            flex_basis: length(0.0),
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            flex_direction: FlexDirection::Row,
            gap: Size {
                width: length(6.0),
                height: length(0.0),
            },
            padding: Rect {
                left: length(4.0),
                right: length(4.0),
                top: length(4.0),
                bottom: length(4.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(t.surface_subtle)
            .border(1.0, t.border)
            .radius(20.0),
    );
    for (id, grp, k, fb, cnt) in [
        (
            12u8,
            Group::Current,
            "current",
            "Current world",
            current.len(),
        ),
        (
            13u8,
            Group::History,
            "historySaved",
            "History",
            history.len(),
        ),
    ] {
        let active = menu_ui.group == grp;
        let (btn, fg) = menu_btn(
            ui,
            group_seg,
            state,
            id,
            Command::Group(grp),
            active,
            false,
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
                    height: length(72.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(12.0),
                    right: length(12.0),
                    top: length(8.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            16.0,
            Some(if active {
                t.primary_soft
            } else {
                Color::TRANSPARENT
            }),
            Some(if active {
                t.primary_ink
            } else {
                Color::TRANSPARENT
            }),
        );
        let txt_c = if active { fg } else { t.text_secondary };
        ui.add_text(
            btn,
            label(&view.labels, k, fb),
            Style {
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(24.0, 400, txt_c, Align::Center),
        );
        let badge = ui.add_box(
            btn,
            Style {
                min_size: Size {
                    width: length(30.0),
                    height: length(30.0),
                },
                padding: Rect {
                    left: length(8.0),
                    right: length(8.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            BoxPaint::new()
                .bg(if active {
                    t.primary_ink.with_alpha(0.18)
                } else {
                    t.text.with_alpha(0.10)
                })
                .radius(15.0),
        );
        ui.add_text(
            badge,
            cnt.to_string(),
            Style::default(),
            single_line_style(
                18.0,
                600,
                if active {
                    t.primary_ink
                } else {
                    t.text_secondary
                },
                Align::Center,
            ),
        );
    }
    add_source_segments(ui, toolbar, state, view, locked, 0.9);

    if !slice.is_empty() {
        let cols = ui.add_box(
            panel,
            Style {
                display: Display::Grid,
                grid_template_columns: vec![
                    minmax(length(0.0), fr(1.0_f32)),
                    length(72.0),
                    length(72.0),
                ],
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(14.0),
                    height: length(0.0),
                },
                padding: Rect {
                    left: length(17.0),
                    right: length(17.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            BoxPaint::new(),
        );
        ui.add_box(cols, Style::default(), BoxPaint::new());
        ui.add_text(
            cols,
            label(&view.labels, "chatboxLabel", "Chatbox"),
            Style::default(),
            single_line_style(18.0, 400, t.text_quiet, Align::Center),
        );
        ui.add_text(
            cols,
            label(&view.labels, "voiceLabel", "Voice"),
            Style::default(),
            single_line_style(18.0, 400, t.text_quiet, Align::Center),
        );
    }

    let list = ui.add_box(
        panel,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            display: Display::Grid,
            grid_template_rows: vec![minmax(length(0.0), fr(1.0_f32)); PLAYERS_PER_PAGE],
            gap: Size {
                width: length(0.0),
                height: length(8.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    if slice.is_empty() {
        let empty_text = if menu_ui.group == Group::Current {
            label(
                &view.labels,
                "currentEmpty",
                label(
                    &view.labels,
                    "empty",
                    "Waiting for tracks or loading history.",
                ),
            )
        } else {
            label(
                &view.labels,
                "historyEmpty",
                label(
                    &view.labels,
                    "empty",
                    "Waiting for tracks or loading history.",
                ),
            )
        };
        ui.add_text(
            list,
            empty_text,
            Style {
                grid_row: taffy::Line {
                    start: line(1),
                    end: span(PLAYERS_PER_PAGE as u16),
                },
                align_self: Some(AlignSelf::CENTER),
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            text_style(24.0, 400, t.text_secondary),
        );
    } else {
        for (index, player) in slice.iter().enumerate() {
            let row = ui.add_box(
                list,
                Style {
                    display: Display::Grid,
                    grid_template_columns: vec![
                        minmax(length(0.0), fr(1.0_f32)),
                        length(72.0),
                        length(72.0),
                    ],
                    align_items: AlignItems::CENTER,
                    gap: Size {
                        width: length(14.0),
                        height: length(0.0),
                    },
                    padding: Rect {
                        left: length(16.0),
                        right: length(16.0),
                        top: length(6.0),
                        bottom: length(6.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new()
                    .bg(if player.hidden {
                        t.surface_subtle
                    } else {
                        t.surface
                    })
                    .border(1.0, t.border)
                    .radius(18.0),
            );
            let info = ui.add_box(
                row,
                Style {
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    flex_direction: FlexDirection::Column,
                    ..Default::default()
                },
                BoxPaint::new(),
            );
            ui.add_text(
                info,
                &player.name,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                TextStyle {
                    font_size: 28.0,
                    line_height: 31.0,
                    weight: 600,
                    max_lines: Some(2),
                    color: t.text,
                    ..Default::default()
                },
            );
            let detail = if player.user_id.is_none() {
                label(
                    &view.labels,
                    "userIdPending",
                    "Waiting for player user ID before selection",
                )
                .to_owned()
            } else if player.voice_locked {
                format!(
                    "{} · {}",
                    player.detail,
                    label(&view.labels, "voiceLocked", "Hidden record · voice locked")
                )
            } else {
                player.detail.clone()
            };
            ui.add_text(
                info,
                detail,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    margin: Rect {
                        top: length(2.0),
                        left: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                single_line_style(20.0, 400, t.text_secondary, Align::Left),
            );

            for (offset, (src, is_disabled, icon)) in [
                (
                    "vrchat_chatbox",
                    player.chatbox_disabled,
                    if player.chatbox_disabled {
                        IconId::MessageSquareOff
                    } else {
                        IconId::MessageSquare
                    },
                ),
                (
                    "speaker",
                    player.voice_disabled,
                    if player.voice_disabled {
                        IconId::VolumeX
                    } else {
                        IconId::Volume2
                    },
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let btn_id = 33 + index as u8 * 3 + offset as u8;
                let btn_disabled =
                    locked || player.user_id.is_none() || (src == "speaker" && player.voice_locked);
                let (btn, fg) = menu_btn(
                    ui,
                    row,
                    state,
                    btn_id,
                    Command::Display(player_display::Action::SetUserSourceDisabled {
                        user_id: player.user_id.clone().unwrap_or_default(),
                        source: src.to_owned(),
                        disabled: !is_disabled,
                    }),
                    !is_disabled,
                    btn_disabled,
                    Style {
                        size: Size {
                            width: length(72.0),
                            height: length(72.0),
                        },
                        align_items: AlignItems::CENTER,
                        justify_content: JustifyContent::CENTER,
                        ..Default::default()
                    },
                    16.0,
                    is_disabled.then_some(t.surface_subtle),
                    is_disabled.then_some(t.border),
                );
                ui.add_icon(
                    btn,
                    icon,
                    32.0,
                    1.8,
                    if is_disabled { t.text_quiet } else { fg },
                );
            }
        }
    }

    let footer = ui.add_box(
        panel,
        Style {
            size: Size {
                width: auto(),
                height: length(72.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::SPACE_BETWEEN,
            gap: Size {
                width: length(14.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let mut summary_parts = Vec::new();
    if let Some(prox) = &view.proximity {
        let val = if prox.enabled {
            format!("{:.1} m", prox.radius_m)
        } else {
            label(&view.labels, "proximityOff", "Off").to_owned()
        };
        summary_parts.push(format!(
            "{} {val}",
            label(&view.labels, "proximityRadius", "Recognition distance")
        ));
    }
    if let Some(vp) = &view.view_priority {
        let val = if vp.enabled {
            format!("{}°", vp.horizontal_fov_deg.round() as i32)
        } else {
            label(&view.labels, "proximityOff", "Off").to_owned()
        };
        summary_parts.push(format!(
            "{} {val}",
            label(&view.labels, "viewAngle", "Horizontal view")
        ));
    }
    if !summary_parts.is_empty() {
        let (btn, _) = menu_btn(
            ui,
            footer,
            state,
            53,
            Command::Page(Page::Rules),
            false,
            false,
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: length(72.0),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                gap: Size {
                    width: length(12.0),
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
            16.0,
            Some(t.surface),
            Some(t.border),
        );
        ui.add_icon(btn, IconId::SlidersHorizontal, 32.0, 1.8, t.text_secondary);
        ui.add_text(
            btn,
            summary_parts.join(" · "),
            Style {
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(22.0, 400, t.text_secondary, Align::Left),
        );
        ui.add_icon(btn, IconId::ChevronRight, 32.0, 1.8, t.text_secondary);
    }
    add_pagination(ui, footer, state, page, page_count, true);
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

    fn sample_player(idx: usize, current: bool) -> player_display::Player {
        player_display::Player {
            track_id: Some(format!("k{idx}")),
            user_id: Some(format!("usr_{idx}")),
            name: format!("Player {idx}"),
            detail: "Active".into(),
            current,
            hidden: false,
            chatbox_disabled: false,
            voice_disabled: false,
            voice_locked: false,
        }
    }

    #[test]
    fn players_tab_clamps_out_of_range_page_and_emits_row_actions() {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let players = (0..(PLAYERS_PER_PAGE + 2))
            .map(|i| sample_player(i, true))
            .collect();
        let view = player_display::View {
            available: true,
            players,
            ..Default::default()
        };
        let menu_ui = Ui {
            page: Page::Players,
            group: Group::Current,
            player_page: 99,
            language_page: 0,
        };
        let state = panel_state(view, menu_ui, None, None, None);
        let (layout, _) = render_menu_panel(&mut text, &state, &mut runtime, Instant::now());
        layout
            .validate(SurfaceId::MenuPanel)
            .expect("valid players layout");

        // Page 99 clamps to page 1 (second page), so prev (15) is enabled and next (16) is disabled.
        assert!(
            layout
                .regions
                .iter()
                .any(|r| { r.id == 15 && r.menu == Some(Command::PlayerPage(0)) })
        );
        assert!(!layout.regions.iter().any(|r| r.id == 16));
        // First item on clamped page 1 should have chatbox button id 33 for usr_{PLAYERS_PER_PAGE}.
        let expected_uid = format!("usr_{PLAYERS_PER_PAGE}");
        assert!(layout.regions.iter().any(|r| {
            r.id == 33
                && r.menu
                    == Some(Command::Display(
                        player_display::Action::SetUserSourceDisabled {
                            user_id: expected_uid.clone(),
                            source: "vrchat_chatbox".into(),
                            disabled: true,
                        },
                    ))
        }));
    }
}
