//! Separated PlayerDisplayMenu panel (`SurfaceId::MenuPanel`, `1280x1024`).

use std::collections::BTreeMap;
use std::time::Instant;

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::menu_btn;
use super::super::{single_line_style, surface_size};
use super::{languages_tab, players_tab, rules_tab};
use crate::vr_overlay::gpu_ui::SurfaceRuntimeState;
use crate::vr_overlay::gpu_ui::draw::DrawList;
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};
use crate::vr_overlay::gpu_ui::text::{TextEngine, TextStyle};
use crate::vr_overlay::gpu_ui::theme::Color;
use crate::vr_overlay::gpu_ui::theme::Theme;
use crate::vr_overlay::player_display;
use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceLayout, SurfaceState, SurfaceView};
use crate::vr_overlay::wrist_menu::{Command, Page, Ui};

pub fn render_menu_panel(
    text: &mut TextEngine,
    state: &SurfaceState,
    _runtime: &mut SurfaceRuntimeState,
    _now: Instant,
) -> (SurfaceLayout, DrawList) {
    let SurfaceView::MenuPanel {
        dark,
        players,
        ui: menu_ui,
    } = &state.view
    else {
        unreachable!();
    };

    let (w, h) = surface_size(SurfaceId::MenuPanel);
    let theme = Theme::of(*dark);
    let mut ui = UiBuilder::new(text, theme, w, h);
    let root = ui.root();

    build_player_display_panel(&mut ui, root, state, players, menu_ui);

    ui.compute_layout();
    ui.emit(SurfaceId::MenuPanel, state.key, 1)
}

pub(super) fn label<'a>(
    labels: &'a BTreeMap<String, String>,
    k: &str,
    fallback: &'a str,
) -> &'a str {
    labels
        .get(k)
        .filter(|v| !v.is_empty())
        .map(String::as_str)
        .unwrap_or(fallback)
}

pub(super) fn add_source_segments(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    view: &player_display::View,
    locked: bool,
    flex_grow: f32,
) {
    let t = ui.theme;
    let seg = ui.add_box(
        parent,
        Style {
            flex_grow,
            flex_basis: if flex_grow > 0.0 {
                length(0.0)
            } else {
                length(460.0)
            },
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
    for (idx, (mode_val, key, fb)) in [
        ("everyone", "sourceModeEveryone", "Everyone"),
        ("allowlist", "sourceModeAllowlist", "Allowlist"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = view.source_mode == mode_val;
        let (btn, fg) = menu_btn(
            ui,
            seg,
            state,
            48 + idx as u8,
            Command::Display(player_display::Action::SetSourceMode(mode_val.to_owned())),
            active,
            locked,
            Style {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: Size {
                    width: length(0.0),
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
        let txt_color = if active { fg } else { t.text_secondary };
        ui.add_text(
            btn,
            label(&view.labels, key, fb),
            Style {
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(24.0, 400, txt_color, Align::Center),
        );
    }
}

pub(super) fn add_pagination(
    ui: &mut UiBuilder<'_>,
    parent: NodeId,
    state: &SurfaceState,
    page: usize,
    count: usize,
    is_players: bool,
) {
    let t = ui.theme;
    let row = ui.add_box(
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            margin: Rect {
                left: auto(),
                right: length(0.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let mk_cmd = |p: usize| {
        if is_players {
            Command::PlayerPage(p)
        } else {
            Command::LanguagePage(p)
        }
    };
    let (prev, pfg) = menu_btn(
        ui,
        row,
        state,
        15,
        mk_cmd(page.saturating_sub(1)),
        false,
        page == 0,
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
        None,
        None,
    );
    ui.add_icon(prev, IconId::ChevronLeft, 32.0, 1.8, pfg);
    ui.add_text(
        row,
        format!("{} / {}", page + 1, count),
        Style {
            min_size: Size {
                width: length(80.0),
                height: auto(),
            },
            ..Default::default()
        },
        single_line_style(24.0, 400, t.text_secondary, Align::Center),
    );
    let (next, nfg) = menu_btn(
        ui,
        row,
        state,
        16,
        mk_cmd((page + 1).min(count.saturating_sub(1))),
        false,
        page + 1 >= count,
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
        None,
        None,
    );
    ui.add_icon(next, IconId::ChevronRight, 32.0, 1.8, nfg);
}

fn build_player_display_panel(
    ui: &mut UiBuilder<'_>,
    root: NodeId,
    state: &SurfaceState,
    view: &player_display::View,
    menu_ui: &Ui,
) {
    let t = ui.theme;
    let locked = !view.available;

    let panel = ui.add_box(
        root,
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: length(16.0),
                top: length(16.0),
                right: length(16.0),
                bottom: length(16.0),
            },
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(10.0),
            },
            padding: Rect {
                left: length(20.0),
                right: length(20.0),
                top: length(20.0),
                bottom: length(20.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(t.surface)
            .border(2.0, t.border)
            .radius(32.0),
    );
    ui.mark_panel(panel);
    ui.mark_clip(panel);

    // Heading.
    let heading = ui.add_box(
        panel,
        Style {
            min_size: Size {
                width: length(0.0),
                height: length(72.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::SPACE_BETWEEN,
            gap: Size {
                width: length(20.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let head_copy = ui.add_box(
        heading,
        Style {
            flex_grow: 1.0,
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
        head_copy,
        label(&view.labels, "title", "Capture management"),
        Style::default(),
        single_line_style(32.0, 650, t.text, Align::Left),
    );
    let status_msg = view.error.as_deref().unwrap_or(if !view.available {
        label(
            &view.labels,
            "unavailable",
            "Player settings are unavailable",
        )
    } else {
        ""
    });
    if !status_msg.is_empty() {
        ui.add_text(
            head_copy,
            status_msg,
            Style {
                margin: Rect {
                    top: length(4.0),
                    left: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            TextStyle {
                font_size: 22.0,
                line_height: 26.0,
                max_lines: Some(2),
                color: if view.error.is_some() {
                    t.error
                } else {
                    t.text_secondary
                },
                ..Default::default()
            },
        );
    }
    let (close_btn, close_fg) = menu_btn(
        ui,
        heading,
        state,
        5,
        Command::Page(Page::Home),
        false,
        false,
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
        None,
        None,
    );
    ui.add_icon(close_btn, IconId::X, 32.0, 1.8, close_fg);

    // Tabs (`6`: players, `52`: rules, `7`: languages).
    let tabs = ui.add_box(
        panel,
        Style {
            size: Size {
                width: auto(),
                height: length(72.0),
            },
            flex_direction: FlexDirection::Row,
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    let hidden_lang_count = view.languages.iter().filter(|l| l.hidden).count();
    for (id, pg, icon, title, count) in [
        (
            6u8,
            Page::Players,
            IconId::UsersRound,
            label(&view.labels, "playersTab", "People"),
            0usize,
        ),
        (
            52,
            Page::Rules,
            IconId::SlidersHorizontal,
            label(&view.labels, "rulesTab", "Rules"),
            0,
        ),
        (
            7,
            Page::Languages,
            IconId::Languages,
            label(&view.labels, "languagesTab", "Languages"),
            hidden_lang_count,
        ),
    ] {
        let active = menu_ui.page == pg;
        let (btn, fg) = menu_btn(
            ui,
            tabs,
            state,
            id,
            Command::Page(pg),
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
                    left: length(14.0),
                    right: length(14.0),
                    top: length(8.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            36.0,
            None,
            None,
        );
        ui.add_icon(btn, icon, 32.0, 1.8, fg);
        ui.add_text(
            btn,
            title,
            Style {
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            single_line_style(24.0, 400, fg, Align::Center),
        );
        if count > 0 {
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
                count.to_string(),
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
    }

    match menu_ui.page {
        Page::Players => players_tab::build(ui, panel, state, view, menu_ui, locked),
        Page::Rules => rules_tab::build(ui, panel, state, view, locked),
        Page::Languages => {
            languages_tab::build(ui, panel, state, view, menu_ui, locked, hidden_lang_count)
        }
        Page::Home => {}
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::super::test_support::panel_state;
    use super::*;

    #[test]
    fn panel_emits_close_and_three_tab_regions() {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let view = player_display::View {
            available: true,
            ..Default::default()
        };
        let state = panel_state(view, Ui::default(), None, None, None);
        let (layout, _) = render_menu_panel(&mut text, &state, &mut runtime, Instant::now());
        layout
            .validate(SurfaceId::MenuPanel)
            .expect("valid panel layout");
        assert!(!layout.panels.is_empty());
        for (expected_id, expected_page) in [
            (5u8, Page::Home),
            (6, Page::Players),
            (52, Page::Rules),
            (7, Page::Languages),
        ] {
            assert!(
                layout.regions.iter().any(|r| {
                    r.id == expected_id && !r.circle && r.menu == Some(Command::Page(expected_page))
                }),
                "missing tab/close region {expected_id}"
            );
        }
    }
}
