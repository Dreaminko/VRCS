//! Wrist menu capsule (`1920x384`) & PlayerDisplayMenu (`1280x1024`).

mod capsule;
mod languages_tab;
mod panel;
mod players_tab;
mod rules_tab;
mod slider_card;

pub use capsule::render_menu;
pub use panel::render_menu_panel;

#[cfg(all(test, any(windows, linux_vr)))]
pub(super) mod test_support {
    use crate::vr_overlay::player_display;
    use crate::vr_overlay::surface_protocol::{SurfaceKey, SurfaceState, SurfaceView};
    use crate::vr_overlay::wrist_menu::Ui;

    pub(super) fn panel_state(
        players: player_display::View,
        ui: Ui,
        hovered: Option<u8>,
        pressed: Option<u8>,
        pointer: Option<[f32; 2]>,
    ) -> SurfaceState {
        let key = SurfaceKey {
            generation: 1,
            revision: 1,
        };
        SurfaceState {
            key,
            scroll_key: key,
            view: SurfaceView::MenuPanel {
                dark: true,
                players,
                ui,
            },
            hovered,
            pressed,
            pointer,
        }
    }
}
