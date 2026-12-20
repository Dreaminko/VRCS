//! SteamVR / OpenXR Dashboard settings surface (`1440x900`).

mod chrome;
mod confirm_modal;
mod display_editor;
mod display_extras;
mod display_page;
mod language_page;
mod osc_page;
mod picker_modal;
mod recognition_editor;

use taffy::prelude::*;

use super::reader::build_player_audio_prompt;
use super::surface_size;
use super::widgets::{
    BtnOpts, add_btn, add_segments, add_stepper, add_toggle_pill, add_toggle_row,
};
use crate::vr_overlay::dashboard::{
    DashboardAction, DashboardChoice, DashboardCommand, DashboardPage, DashboardUi,
    DashboardViewModel,
};
use crate::vr_overlay::gpu_ui::SurfaceRuntimeState;
use crate::vr_overlay::gpu_ui::draw::DrawList;
use crate::vr_overlay::gpu_ui::layout::{BoxPaint, UiBuilder, length};
use crate::vr_overlay::gpu_ui::text::TextEngine;
use crate::vr_overlay::gpu_ui::theme::{Color, Theme};
use crate::vr_overlay::surface_protocol::{SurfaceId, SurfaceLayout, SurfaceState};

struct DashboardCtx<'a> {
    state: &'a SurfaceState,
    view: &'a DashboardViewModel,
    dash_ui: &'a DashboardUi,
    theme: Theme,
    region_seq: u8,
}

impl DashboardCtx<'_> {
    fn add_btn(
        &mut self,
        ui: &mut UiBuilder<'_>,
        parent: NodeId,
        cmd: DashboardCommand,
        style: Style,
        opts: BtnOpts,
    ) -> (NodeId, Color) {
        add_btn(
            ui,
            parent,
            self.state,
            cmd,
            style,
            opts,
            &mut self.region_seq,
        )
    }

    fn add_toggle_pill(&self, ui: &mut UiBuilder<'_>, parent: NodeId, enabled: bool) {
        add_toggle_pill(ui, parent, enabled);
    }

    #[allow(clippy::too_many_arguments)]
    fn add_toggle_row(
        &mut self,
        ui: &mut UiBuilder<'_>,
        parent: NodeId,
        action: DashboardAction,
        label: &str,
        enabled: bool,
        disabled: bool,
        sublabel: Option<&str>,
    ) {
        add_toggle_row(
            ui,
            parent,
            self.state,
            action,
            label,
            enabled,
            disabled,
            sublabel,
            &mut self.region_seq,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn add_segments(
        &mut self,
        ui: &mut UiBuilder<'_>,
        parent: NodeId,
        choice: &DashboardChoice,
        to_action: &dyn Fn(&str) -> DashboardAction,
        disabled: bool,
        style: Style,
        seg_bg: Color,
    ) {
        add_segments(
            ui,
            parent,
            self.state,
            choice,
            to_action,
            disabled,
            style,
            seg_bg,
            &mut self.region_seq,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn add_stepper(
        &mut self,
        ui: &mut UiBuilder<'_>,
        parent: NodeId,
        title: &str,
        value: &str,
        down: DashboardAction,
        up: DashboardAction,
        can_dec: bool,
        can_inc: bool,
        icon_size: f32,
    ) {
        add_stepper(
            ui,
            parent,
            self.state,
            title,
            value,
            down,
            up,
            can_dec,
            can_inc,
            icon_size,
            &mut self.region_seq,
        );
    }
}

pub fn render_dashboard(
    text: &mut TextEngine,
    state: &SurfaceState,
    dark: bool,
    view: &DashboardViewModel,
    dash_ui: &DashboardUi,
    runtime: &mut SurfaceRuntimeState,
) -> (SurfaceLayout, DrawList) {
    let (w, h) = surface_size(SurfaceId::Dashboard);
    let theme = Theme::of(dark);
    let mut ui_buf = UiBuilder::new(text, theme, w, h);
    let ui = &mut ui_buf;
    let root = ui.root();

    if let Some(notice) = &view.player_audio_notice {
        build_player_audio_prompt(ui, root, state, notice, true, runtime);
        ui.compute_layout();
        if let Some(m) = ui.scroll_measurement() {
            runtime.client_height = m.client_height;
            runtime.scroll_height = m.scroll_height;
            let max_scroll = (m.scroll_height - m.client_height).max(0.0);
            runtime.scroll_y = runtime.scroll_y.clamp(0.0, max_scroll);
            ui.set_scroll_y(runtime.scroll_y);
        }
        return ui.emit(SurfaceId::Dashboard, state.key, 1);
    }

    let panel = ui.add_box(
        root,
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: length(16.0),
                right: length(16.0),
                top: length(14.0),
                bottom: length(14.0),
            },
            flex_direction: FlexDirection::Column,
            gap: Size {
                width: length(0.0),
                height: length(14.0),
            },
            padding: Rect {
                left: length(24.0),
                right: length(24.0),
                top: length(20.0),
                bottom: length(20.0),
            },
            ..Default::default()
        },
        BoxPaint::new()
            .bg(theme.vr_shell)
            .border(2.0, theme.border)
            .radius(26.0),
    );
    ui.mark_clip(panel);

    let mut ctx = DashboardCtx {
        state,
        view,
        dash_ui,
        theme,
        region_seq: 0,
    };

    chrome::build_header(ui, panel, &mut ctx);
    chrome::build_nav(ui, panel, &mut ctx);

    // Main body.
    let main = ui.add_box(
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
                height: length(14.0),
            },
            ..Default::default()
        },
        BoxPaint::new(),
    );

    chrome::build_banners(ui, main, &mut ctx);

    if let Some(confirm) = &dash_ui.confirmation {
        confirm_modal::build(ui, main, &mut ctx, confirm);
    } else if let Some(picker) = dash_ui.picker.as_ref()
        && let Some(choice) = picker.choice(view)
    {
        picker_modal::build(ui, main, &mut ctx, picker, choice);
    } else if let Some(group) = dash_ui.recognition_editor {
        recognition_editor::build(ui, main, &mut ctx, group);
    } else if let Some(kind) = dash_ui.display_editor {
        display_editor::build(ui, main, &mut ctx, kind);
    } else {
        match dash_ui.page {
            DashboardPage::Display => display_page::build(ui, main, &mut ctx),
            DashboardPage::Language => language_page::build(ui, main, &mut ctx),
            DashboardPage::Osc => osc_page::build(ui, main, &mut ctx),
        }
    }

    ui.compute_layout();
    ui.emit(SurfaceId::Dashboard, state.key, 1)
}

#[cfg(all(test, any(windows, linux_vr)))]
pub(super) mod test_support {
    use super::*;
    use crate::vr_overlay::surface_protocol::{SurfaceKey, SurfaceView};

    pub(super) fn fixture_dashboard() -> DashboardViewModel {
        serde_json::from_str(include_str!("../../../preview-fixture.json")).expect("valid fixture")
    }

    pub(super) fn render_with(
        view: &DashboardViewModel,
        dash_ui: &DashboardUi,
        dark: bool,
    ) -> (SurfaceLayout, DrawList) {
        let mut text = TextEngine::new();
        let mut runtime = SurfaceRuntimeState::default();
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        let state = SurfaceState {
            key,
            scroll_key: key,
            view: SurfaceView::Dashboard {
                dark,
                dashboard: view.clone().into(),
                ui: dash_ui.clone(),
            },
            hovered: None,
            pressed: None,
            pointer: None,
        };
        render_dashboard(&mut text, &state, dark, view, dash_ui, &mut runtime)
    }
}

#[cfg(all(test, any(windows, linux_vr)))]
mod tests {
    use super::test_support::{fixture_dashboard, render_with};
    use super::*;
    use crate::vr_overlay::dashboard::{
        DashboardConfirmation, DashboardPicker, DisplayKind, TargetGroup,
    };

    #[test]
    fn modal_precedence_prefers_confirmation_over_picker_and_editors() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            page: DashboardPage::Display,
            confirmation: Some(DashboardConfirmation {
                label: "Preset 1".into(),
                action: DashboardAction::DeleteLanguagePreset("p1".into()),
            }),
            picker: Some(DashboardPicker::Mode),
            recognition_editor: Some(TargetGroup::Microphone),
            display_editor: Some(DisplayKind::Wrist),
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, true);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid confirmation layout");
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Confirm))
        );
        assert!(
            layout
                .regions
                .iter()
                .any(|r| r.dashboard == Some(DashboardCommand::Cancel))
        );
        // Header tabs and toggles are disabled while confirming, so only Close + Cancel + Confirm remain.
        assert!(
            !layout
                .regions
                .iter()
                .any(|r| matches!(r.dashboard, Some(DashboardCommand::Page(_))))
        );
    }

    #[test]
    fn modal_precedence_prefers_picker_over_recognition_and_display_editors() {
        let view = fixture_dashboard();
        let dash_ui = DashboardUi {
            picker: Some(DashboardPicker::Mode),
            recognition_editor: Some(TargetGroup::Microphone),
            display_editor: Some(DisplayKind::Headset),
            ..Default::default()
        };
        let (layout, _) = render_with(&view, &dash_ui, false);
        layout
            .validate(SurfaceId::Dashboard)
            .expect("valid picker layout");
        assert!(
            layout
                .regions
                .iter()
                .any(|r| matches!(r.dashboard, Some(DashboardCommand::Select(0))))
        );
    }
}
