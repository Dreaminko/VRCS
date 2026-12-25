//! Wrist menu forearm capsule (`SurfaceId::Menu`, `1920x384`).

use std::time::Instant;

use taffy::prelude::*;
use vrcs_core::{DEFAULT_WRIST_MENU_ITEMS, WristMenuItemId};

use super::super::{CornerHandleSpec, add_edit_chrome, surface_size};
use crate::vr_overlay::control_protocol::ControlAction;
use crate::vr_overlay::gpu_ui::SurfaceRuntimeState;
use crate::vr_overlay::gpu_ui::draw::{DrawList, Instance};
use crate::vr_overlay::gpu_ui::icons::IconId;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, RegionPayload, UiBuilder, length};
use crate::vr_overlay::gpu_ui::text::TextEngine;
use crate::vr_overlay::gpu_ui::theme::{Color, Theme};
use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceLayout, SurfaceState, SurfaceView};
use crate::vr_overlay::wrist_menu::{Command, Page};

pub fn render_menu(
    text: &mut TextEngine,
    state: &SurfaceState,
    _runtime: &mut SurfaceRuntimeState,
    _now: Instant,
) -> (SurfaceLayout, DrawList) {
    let SurfaceView::Menu {
        controls,
        players_open,
        players_title,
        items,
        hold_progress,
        edit_mode,
    } = &state.view
    else {
        unreachable!();
    };

    let (w, h) = surface_size(SurfaceId::Menu);
    let theme = Theme::of(controls.dark);
    let mut ui = UiBuilder::new(text, theme, w, h);
    let root = ui.root();

    let source_items = if items.is_empty() {
        &DEFAULT_WRIST_MENU_ITEMS[..]
    } else {
        items.as_slice()
    };
    let visible: Vec<WristMenuItemId> = source_items
        .iter()
        .filter(|id| match id {
            WristMenuItemId::Wrist => !controls.items[0].hidden,
            WristMenuItemId::Headset => !controls.items[1].hidden,
            WristMenuItemId::Osc => !controls.items[2].hidden,
            WristMenuItemId::Capture => !controls.items[3].hidden,
            WristMenuItemId::OcrGesture => !controls.items[4].hidden,
            WristMenuItemId::NetworkCapture => !controls.items[5].hidden,
            WristMenuItemId::Unitext => !controls.items[6].hidden,
            WristMenuItemId::OscMuteSync => !controls.items[7].hidden,
            WristMenuItemId::Translation => !controls.items[8].hidden,
            WristMenuItemId::Ocr => !controls.items[9].hidden,
            WristMenuItemId::Vision => !controls.items[10].hidden,
            WristMenuItemId::Players | WristMenuItemId::LayoutEdit => true,
            WristMenuItemId::Settings => controls.labels.contains_key("settings_available"),
            WristMenuItemId::Automation(auto_id) => controls
                .automations
                .iter()
                .any(|item| item.id == *auto_id && !item.hidden),
        })
        .cloned()
        .collect();

    let (btn_size, icon_size) = (160.0_f32, 80.0_f32);
    let gap = 12.0_f32;
    let side_pad = 40.0_f32;
    let max_w = if edit_mode.is_some() {
        w as f32 - 52.0
    } else {
        w as f32 - 32.0
    };
    let count = visible.len().max(1) as f32;
    let capsule_w = (count * btn_size + (count - 1.0) * gap + side_pad * 2.0).clamp(240.0, max_w);
    let capsule_left = ((w as f32 - capsule_w) * 0.5).round();

    // Bottom forearm capsule (`bottom: 8, height: 240`, centered horizontally).
    let capsule_border = match edit_mode {
        Some(ov) if ov.selected || ov.active_grab || ov.active_resize => theme.primary,
        Some(_) => theme.primary.with_alpha(0.65),
        None => theme.border,
    };
    let capsule = ui.add_box(
        root,
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: length(capsule_left),
                right: auto(),
                bottom: length(8.0),
                top: auto(),
            },
            size: Size {
                width: length(capsule_w),
                height: length(240.0),
            },
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            gap: Size {
                width: length(gap),
                height: length(0.0),
            },
            padding: Rect {
                left: length(side_pad),
                right: length(side_pad),
                top: length(16.0),
                bottom: length(16.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.surface)
            .border(if edit_mode.is_some() { 3.0 } else { 2.0 }, capsule_border)
            .radius(120.0),
    );
    ui.mark_menu_capsule(capsule);

    let actions = [
        ControlAction::SetWristEnabled(!controls.items[0].requested),
        ControlAction::SetHeadsetEnabled(!controls.items[1].requested),
        ControlAction::SetOscEnabled(!controls.items[2].requested),
        ControlAction::SetCaptureRunning(!controls.items[3].requested),
        ControlAction::SetOcrGestureEnabled(!controls.items[4].requested),
        ControlAction::SetNetworkCaptureRunning(!controls.items[5].requested),
        ControlAction::SetUniTextEnabled(!controls.items[6].requested),
        ControlAction::SetOscMuteSyncEnabled(!controls.items[7].requested),
        ControlAction::SetAutoTranslationEnabled(!controls.items[8].requested),
        ControlAction::SetOcrEnabled(!controls.items[9].requested),
        ControlAction::SetVisionEnabled(!controls.items[10].requested),
    ];
    let icons = [
        IconId::MessageSquare,
        IconId::Captions,
        IconId::Radio,
        if controls.items[3].requested {
            IconId::Square
        } else {
            IconId::Mic
        },
        IconId::Crop,
        IconId::Radar,
        IconId::UniText,
        IconId::VolumeX,
        IconId::Languages,
        IconId::ScanText,
        IconId::ScanEye,
    ];

    let mut automation_slot: u8 = 0;

    for item_id in visible {
        if let WristMenuItemId::Automation(auto_id) = item_id {
            let Some(item) = controls
                .automations
                .iter()
                .find(|entry| entry.id == auto_id)
            else {
                continue;
            };
            let region_id = 64u8.saturating_add(automation_slot);
            automation_slot = automation_slot.saturating_add(1);
            let disabled = !item.available || item.busy;
            let hovered = !disabled && state.hovered == Some(region_id);
            let pressed = !disabled && state.pressed == Some(region_id);
            let status = if item.busy {
                "busy"
            } else if item.reason.is_some() || !item.available {
                "unavailable"
            } else {
                "idle"
            };
            let detail = if status == "busy" {
                Some(
                    controls
                        .labels
                        .get("controlBusy")
                        .filter(|s| !s.is_empty())
                        .map(String::as_str)
                        .unwrap_or("Working"),
                )
            } else {
                item.reason.as_deref()
            };
            let bg = if hovered {
                theme.primary_softer
            } else {
                Color::TRANSPARENT
            };
            let fg = if hovered {
                theme.primary_ink
            } else {
                theme.text_secondary
            };
            let mut paint = BoxPaint::new().bg(bg).radius(btn_size * 0.5);
            if disabled {
                paint.opacity = 0.5;
            }
            if status == "busy" {
                paint = paint.outline(3.0, 5.0, fg, Instance::FLAG_DOTTED);
            }
            let btn = ui.add_box(
                capsule,
                Style {
                    size: Size {
                        width: length(btn_size),
                        height: length(btn_size),
                    },
                    flex_shrink: 0.0,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
                paint,
            );
            if !disabled && edit_mode.is_none() {
                ui.set_region(
                    btn,
                    RegionPayload::Menu(
                        region_id,
                        true,
                        Command::Control(ControlAction::RunAutomation(auto_id)),
                    ),
                );
            }
            if hovered {
                let tip = match detail {
                    Some(d) => format!("{} · {d}", item.label),
                    None => item.label.clone(),
                };
                ui.set_tooltip(btn, tip, false);
            }
            let ic = ui.add_icon(
                btn,
                IconId::from_automation_icon(&item.icon),
                icon_size,
                1.8,
                fg,
            );
            if pressed && let Some(meta) = ui.tree.get_node_context_mut(ic) {
                meta.paint.scale = 0.95;
            }
            if status == "unavailable" {
                ui.add_box(
                    btn,
                    Style {
                        position: Position::Absolute,
                        inset: Rect {
                            top: length(4.0),
                            right: length(4.0),
                            left: auto(),
                            bottom: auto(),
                        },
                        size: Size {
                            width: length(12.0),
                            height: length(12.0),
                        },
                        ..Default::default()
                    },
                    BoxPaint::new()
                        .bg(theme.error)
                        .border(2.0, theme.surface)
                        .radius(6.0),
                );
            }
            continue;
        }

        if item_id == WristMenuItemId::Players {
            let active = *players_open;
            let hovered = state.hovered == Some(4);
            let pressed = state.pressed == Some(4);
            let bg = if active {
                theme.primary_soft
            } else if hovered {
                theme.primary_softer
            } else {
                Color::TRANSPARENT
            };
            let fg = if active || hovered {
                theme.primary_ink
            } else {
                theme.text_secondary
            };
            let btn = ui.add_box(
                capsule,
                Style {
                    size: Size {
                        width: length(btn_size),
                        height: length(btn_size),
                    },
                    flex_shrink: 0.0,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
                BoxPaint::new().bg(bg).radius(btn_size * 0.5),
            );
            if edit_mode.is_none() {
                ui.set_region(
                    btn,
                    RegionPayload::Menu(
                        4,
                        true,
                        Command::Page(if *players_open {
                            Page::Home
                        } else {
                            Page::Players
                        }),
                    ),
                );
            }
            if hovered {
                let tip = if players_title.is_empty() {
                    "Capture management"
                } else {
                    players_title.as_str()
                };
                ui.set_tooltip(btn, tip, false);
            }
            let ic = ui.add_icon(btn, IconId::UsersRound, icon_size, 1.8, fg);
            if pressed && let Some(meta) = ui.tree.get_node_context_mut(ic) {
                meta.paint.scale = 0.95;
            }
            continue;
        }

        if item_id == WristMenuItemId::Settings || item_id == WristMenuItemId::LayoutEdit {
            let is_settings = item_id == WristMenuItemId::Settings;
            let region_id = if is_settings { 31 } else { 62 };
            let hovered = state.hovered == Some(region_id);
            let pressed = state.pressed == Some(region_id);
            let bg = if hovered {
                theme.primary_softer
            } else {
                Color::TRANSPARENT
            };
            let fg = if hovered {
                theme.primary_ink
            } else {
                theme.text_secondary
            };
            let btn = ui.add_box(
                capsule,
                Style {
                    size: Size {
                        width: length(btn_size),
                        height: length(btn_size),
                    },
                    flex_shrink: 0.0,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
                BoxPaint::new().bg(bg).radius(btn_size * 0.5),
            );
            if edit_mode.is_none() {
                ui.set_region(
                    btn,
                    RegionPayload::Menu(
                        region_id,
                        true,
                        if is_settings {
                            Command::Dashboard
                        } else {
                            Command::LayoutEdit
                        },
                    ),
                );
            }
            if hovered {
                let (key, fallback) = if is_settings {
                    ("settings", "Settings")
                } else {
                    ("layoutEdit", "Layout edit")
                };
                let tip = controls
                    .labels
                    .get(key)
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .unwrap_or(fallback);
                ui.set_tooltip(btn, tip, false);
            }
            let ic = ui.add_icon(
                btn,
                if is_settings {
                    IconId::Settings2
                } else {
                    IconId::Maximize2
                },
                icon_size,
                1.8,
                fg,
            );
            if pressed && let Some(meta) = ui.tree.get_node_context_mut(ic) {
                meta.paint.scale = 0.95;
            }
            continue;
        }

        let (id, index) = match item_id {
            WristMenuItemId::Wrist => (0u8, 0usize),
            WristMenuItemId::Headset => (1, 1),
            WristMenuItemId::Osc => (2, 2),
            WristMenuItemId::Capture => (3, 3),
            WristMenuItemId::OcrGesture => (30, 4),
            WristMenuItemId::NetworkCapture => (55, 5),
            WristMenuItemId::Unitext => (56, 6),
            WristMenuItemId::OscMuteSync => (57, 7),
            WristMenuItemId::Translation => (58, 8),
            WristMenuItemId::Ocr => (59, 9),
            WristMenuItemId::Vision => (61, 10),
            WristMenuItemId::Players
            | WristMenuItemId::Settings
            | WristMenuItemId::LayoutEdit
            | WristMenuItemId::Automation(_) => {
                unreachable!()
            }
        };
        let item = &controls.items[index];
        let disabled = !item.available || item.busy;
        let active = item.requested;
        let primary = index == 3;
        let hovered = !disabled && state.hovered == Some(id);
        let pressed = !disabled && state.pressed == Some(id);

        let status = if item.busy {
            "busy"
        } else if item.reason.is_some() || !item.available {
            "unavailable"
        } else if item.requested && !item.effective {
            "waiting"
        } else {
            "idle"
        };
        let detail = if status == "busy" {
            Some(
                controls
                    .labels
                    .get("controlBusy")
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .unwrap_or("Working"),
            )
        } else if status == "waiting" {
            Some(
                controls
                    .labels
                    .get("waitingContent")
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .unwrap_or("Enabled, waiting for content"),
            )
        } else {
            item.reason.as_deref()
        };

        let bg = if primary {
            if hovered || pressed {
                theme.primary_hover
            } else {
                theme.primary
            }
        } else if active {
            theme.primary_soft
        } else if hovered {
            theme.primary_softer
        } else {
            Color::TRANSPARENT
        };
        let fg = if primary {
            Color::WHITE
        } else if active || hovered {
            theme.primary_ink
        } else {
            theme.text_secondary
        };

        let mut paint = BoxPaint::new().bg(bg).radius(btn_size * 0.5);
        if disabled {
            paint.opacity = 0.5;
        }
        if status == "waiting" {
            paint = paint.outline(2.0, -3.0, fg, Instance::FLAG_DASHED);
        } else if status == "busy" {
            paint = paint.outline(3.0, 5.0, fg, Instance::FLAG_DOTTED);
        }

        let btn = ui.add_box(
            capsule,
            Style {
                size: Size {
                    width: length(btn_size),
                    height: length(btn_size),
                },
                flex_shrink: 0.0,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            paint,
        );
        if !disabled && edit_mode.is_none() {
            ui.set_region(
                btn,
                RegionPayload::Menu(id, true, Command::Control(actions[index].clone())),
            );
        }
        if hovered {
            let tip = match detail {
                Some(d) => format!("{} · {d}", item.label),
                None => item.label.clone(),
            };
            ui.set_tooltip(btn, tip, false);
        }
        let ic = ui.add_icon(btn, icons[index], icon_size, 1.8, fg);
        if pressed && let Some(meta) = ui.tree.get_node_context_mut(ic) {
            meta.paint.scale = 0.95;
        }
        if status == "unavailable" {
            ui.add_box(
                btn,
                Style {
                    position: Position::Absolute,
                    inset: Rect {
                        top: length(4.0),
                        right: length(4.0),
                        left: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(12.0),
                        height: length(12.0),
                    },
                    ..Default::default()
                },
                BoxPaint::new()
                    .bg(theme.error)
                    .border(2.0, theme.surface)
                    .radius(6.0),
            );
        }
        if index == 0
            && state.pressed == Some(0)
            && let Some(prog) = hold_progress
        {
            // Track circle + progress arc.
            ui.add_arc(
                btn,
                btn_size,
                0.0,
                std::f32::consts::TAU,
                6.0,
                theme.primary_ink.with_alpha(0.2),
            );
            ui.add_arc(
                btn,
                btn_size,
                -std::f32::consts::FRAC_PI_2,
                prog.clamp(0.0, 1.0) * std::f32::consts::TAU,
                6.0,
                theme.primary_ink,
            );
        }
    }

    if let Some(ov) = edit_mode {
        add_edit_chrome(
            &mut ui,
            capsule,
            state,
            ov,
            60,
            RegionPayload::Menu(60, false, Command::EditResize),
            CornerHandleSpec {
                panel_radius: 120.0,
                gap: 12.0,
                stroke_idle: 7.0,
                stroke_active: 10.0,
                start_rad: -std::f32::consts::FRAC_PI_2 + 0.14,
                sweep_rad: 0.92,
                hit_size: 118.0,
            },
        );
    }

    ui.compute_layout();
    ui.emit(SurfaceId::Menu, state.key, 1)
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::*;
    use crate::vr_overlay::control_protocol::ControlSnapshot;
    use crate::vr_overlay::surface_protocol::{EditSurfaceOverlay, SurfaceKey};

    fn menu_state(
        items: Vec<WristMenuItemId>,
        players_open: bool,
        edit_mode: Option<EditSurfaceOverlay>,
    ) -> SurfaceState {
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        let mut controls = ControlSnapshot::default();
        controls
            .labels
            .insert("settings_available".into(), "1".into());
        for item in &mut controls.items {
            item.available = true;
        }
        SurfaceState {
            key,
            scroll_key: key,
            view: SurfaceView::Menu {
                controls,
                players_open,
                players_title: "People".into(),
                items,
                hold_progress: None,
                edit_mode,
            },
            hovered: None,
            pressed: None,
            pointer: None,
        }
    }

    #[test]
    fn capsule_emits_toggle_and_settings_regions() {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let state = menu_state(
            vec![
                WristMenuItemId::Wrist,
                WristMenuItemId::Players,
                WristMenuItemId::Settings,
                WristMenuItemId::LayoutEdit,
            ],
            true,
            None,
        );
        let (layout, _) = render_menu(&mut text, &state, &mut runtime, Instant::now());
        layout.validate(SurfaceId::Menu).expect("valid menu layout");
        assert!(layout.menu_bounds.is_some());
        assert!(
            layout
                .regions
                .iter()
                .any(|r| { r.id == 4 && r.circle && r.menu == Some(Command::Page(Page::Home)) })
        );
        assert!(
            layout
                .regions
                .iter()
                .any(|r| { r.id == 31 && r.circle && r.menu == Some(Command::Dashboard) })
        );
        assert!(
            layout
                .regions
                .iter()
                .any(|r| { r.id == 62 && r.circle && r.menu == Some(Command::LayoutEdit) })
        );
    }

    #[test]
    fn capsule_edit_mode_replaces_button_regions_with_resize_handle() {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let state = menu_state(
            vec![WristMenuItemId::Wrist, WristMenuItemId::Players],
            false,
            Some(EditSurfaceOverlay {
                title: "Menu".into(),
                scale_label: "100%".into(),
                shared_hint: None,
                selected: true,
                active_grab: false,
                active_resize: false,
            }),
        );
        let (layout, _) = render_menu(&mut text, &state, &mut runtime, Instant::now());
        layout.validate(SurfaceId::Menu).expect("valid edit layout");
        assert_eq!(layout.regions.len(), 1);
        assert_eq!(layout.regions[0].id, 60);
        assert!(!layout.regions[0].circle);
        assert_eq!(layout.regions[0].menu, Some(Command::EditResize));
    }
}
