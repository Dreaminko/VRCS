//! Languages tab of the wrist menu panel (`Page::Languages`).

use cosmic_text::Align;
use taffy::prelude::*;

use super::super::widgets::menu_btn;
use super::super::{single_line_style, text_style};
use super::panel::{add_pagination, label};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length, percent};
use crate::vr_overlay::player_display;
use crate::vr_overlay::surface_protocol::SurfaceState;
use crate::vr_overlay::wrist_menu::{Command, LANGUAGES_PER_PAGE, Ui};

pub(super) fn build(
    ui: &mut UiBuilder<'_>,
    panel: NodeId,
    state: &SurfaceState,
    view: &player_display::View,
    menu_ui: &Ui,
    locked: bool,
    hidden_lang_count: usize,
) {
    let t = ui.theme;
    let page_count = (view.languages.len().div_ceil(LANGUAGES_PER_PAGE)).max(1);
    let page = menu_ui.language_page.min(page_count - 1);
    let slice = &view.languages
        [page * LANGUAGES_PER_PAGE..((page + 1) * LANGUAGES_PER_PAGE).min(view.languages.len())];

    let grid = ui.add_box(
        panel,
        Style {
            flex_grow: 1.0,
            min_size: Size {
                width: length(0.0),
                height: length(0.0),
            },
            display: Display::Grid,
            grid_template_columns: vec![minmax(length(0.0), fr(1.0_f32)); 2],
            grid_template_rows: vec![minmax(length(0.0), fr(1.0_f32)); 6],
            gap: Size {
                width: length(10.0),
                height: length(10.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );
    if slice.is_empty() {
        ui.add_text(
            grid,
            label(&view.labels, "noHiddenLanguages", "No languages hidden"),
            Style {
                grid_column: taffy::Line {
                    start: line(1),
                    end: span(2),
                },
                grid_row: taffy::Line {
                    start: line(1),
                    end: span(6),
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
        for (index, lang) in slice.iter().enumerate() {
            let (btn, fg) = menu_btn(
                ui,
                grid,
                state,
                17 + index as u8,
                Command::Display(player_display::Action::SetSourceLanguageHidden {
                    language: lang.code.clone(),
                    hidden: !lang.hidden,
                }),
                lang.hidden,
                locked,
                Style {
                    min_size: Size {
                        width: length(0.0),
                        height: length(72.0),
                    },
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::FLEX_START,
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
                16.0,
                None,
                None,
            );
            let chk = ui.add_box(
                btn,
                Style {
                    size: Size {
                        width: length(30.0),
                        height: length(30.0),
                    },
                    flex_shrink: 0.0,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
                BoxPaint::new().border(2.0, fg).radius(7.0),
            );
            if lang.hidden {
                ui.add_icon(chk, IconId::Check, 24.0, 2.0, fg);
            }
            ui.add_text(
                btn,
                &lang.label,
                Style {
                    flex_grow: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                single_line_style(26.0, 400, fg, Align::Left),
            );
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
    let left = ui.add_box(
        footer,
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
    let (clr, cfg) = menu_btn(
        ui,
        left,
        state,
        9,
        Command::Display(player_display::Action::ClearHiddenLanguages(())),
        false,
        locked || hidden_lang_count == 0,
        Style {
            min_size: Size {
                width: length(72.0),
                height: length(72.0),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            padding: Rect {
                left: length(16.0),
                right: length(16.0),
                top: length(8.0),
                bottom: length(8.0),
            },
            ..Default::default()
        },
        16.0,
        None,
        None,
    );
    ui.add_text(
        clr,
        label(&view.labels, "clearHiddenLanguages", "Show all languages"),
        Style::default(),
        single_line_style(24.0, 400, cfg, Align::Center),
    );
    if hidden_lang_count > 0 {
        let note = label(&view.labels, "hiddenLanguagesCount", "{{count}} hidden")
            .replace("{{count}}", &hidden_lang_count.to_string());
        ui.add_text(
            left,
            note,
            Style::default(),
            single_line_style(22.0, 400, t.text_secondary, Align::Left),
        );
    }
    add_pagination(ui, footer, state, page, page_count, false);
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
    use crate::vr_overlay::wrist_menu::Page;

    #[test]
    fn languages_tab_clamps_page_and_enables_clear_when_hidden() {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let languages = (0..(LANGUAGES_PER_PAGE + 1))
            .map(|i| player_display::Language {
                code: format!("lang_{i}"),
                label: format!("Language {i}"),
                hidden: i == LANGUAGES_PER_PAGE,
            })
            .collect();
        let view = player_display::View {
            available: true,
            languages,
            ..Default::default()
        };
        let menu_ui = Ui {
            page: Page::Languages,
            language_page: 50,
            ..Default::default()
        };
        let state = panel_state(view, menu_ui, None, None, None);
        let (layout, _) = render_menu_panel(&mut text, &state, &mut runtime, Instant::now());
        layout
            .validate(SurfaceId::MenuPanel)
            .expect("valid languages layout");

        // Clamped to page 1: prev (15) goes to 0, clear (9) is enabled, item 17 toggles lang_{LANGUAGES_PER_PAGE}.
        assert!(
            layout
                .regions
                .iter()
                .any(|r| { r.id == 15 && r.menu == Some(Command::LanguagePage(0)) })
        );
        assert!(layout.regions.iter().any(|r| {
            r.id == 9
                && r.menu
                    == Some(Command::Display(
                        player_display::Action::ClearHiddenLanguages(()),
                    ))
        }));
        let expected_code = format!("lang_{LANGUAGES_PER_PAGE}");
        assert!(layout.regions.iter().any(|r| {
            r.id == 17
                && r.menu
                    == Some(Command::Display(
                        player_display::Action::SetSourceLanguageHidden {
                            language: expected_code.clone(),
                            hidden: false,
                        },
                    ))
        }));
    }
}
