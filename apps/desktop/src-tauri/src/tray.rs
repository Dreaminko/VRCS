use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::time::Duration;

use tauri::Manager;
#[cfg(target_os = "macos")]
use tauri::tray::TrayIconBuilder;
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri_plugin_store::StoreExt;

use crate::native_menu;
#[cfg(not(target_os = "macos"))]
use crate::window_chrome::show_main_window;

#[derive(Default)]
pub(crate) struct NativeUiState {
    pub(crate) tray_available: AtomicBool,
    pub(crate) compact_topmost: AtomicBool,
}

#[cfg(target_os = "linux")]
async fn tray_host_registered() -> bool {
    let check = async {
        let connection = ashpd::zbus::Connection::session().await.ok()?;
        let proxy = ashpd::zbus::Proxy::new(
            &connection,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        )
        .await
        .ok()?;
        proxy
            .get_property::<bool>("IsStatusNotifierHostRegistered")
            .await
            .ok()
    };
    tokio::time::timeout(Duration::from_millis(500), check)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

pub(crate) fn minimize_to_tray_enabled(app: &tauri::AppHandle) -> bool {
    if !app
        .state::<NativeUiState>()
        .tray_available
        .load(Ordering::Acquire)
    {
        return false;
    }
    app.store("preferences.json")
        .ok()
        .and_then(|store| store.get("minimizeToTray"))
        .and_then(|value| value.as_bool())
        .unwrap_or(true)
}

pub(crate) fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let tray_menu = native_menu::build_tray_menu(app.handle())?;
    #[cfg(not(target_os = "linux"))]
    let native_ui = app.state::<NativeUiState>();
    let mut tray = TrayIconBuilder::new()
        .tooltip("VRCS")
        .menu(&tray_menu)
        .on_menu_event(|app, event| {
            native_menu::handle_tray_menu_event(app, event.id().as_ref());
        });
    #[cfg(target_os = "macos")]
    {
        tray = tray
            .show_menu_on_left_click(true)
            .autosave_name("app.vrcs.desktop.tray")
            .icon_templated(tauri::include_image!("icons/tray-macos-template.png"));
    }
    #[cfg(not(target_os = "macos"))]
    {
        tray = tray
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show_main_window(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
    }
    match tray.build(app) {
        Ok(_) => {
            #[cfg(not(target_os = "linux"))]
            native_ui.tray_available.store(true, Ordering::Release);
            #[cfg(target_os = "linux")]
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if tray_host_registered().await {
                        handle
                            .state::<NativeUiState>()
                            .tray_available
                            .store(true, Ordering::Release);
                    } else {
                        tracing::info!(
                            "StatusNotifierHost not registered; closing the main window will exit VRCS"
                        );
                    }
                });
            }
        }
        Err(error) => {
            tracing::warn!(%error, "Tray unavailable; closing the main window will exit VRCS")
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn macos_tray_template_icon_meets_hig_constraints() {
        let icon = tauri::include_image!("icons/tray-macos-template.png");
        let width = icon.width();
        let height = icon.height();
        assert_eq!((width, height), (44, 44));

        let rgba = icon.rgba();
        assert_eq!(rgba.len(), (width * height * 4) as usize);

        let mut opaque_count = 0usize;
        let mut min_x = width;
        let mut max_x = 0u32;
        let mut min_y = height;
        let mut max_y = 0u32;

        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 4) as usize;
                let (r, g, b, a) = (rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]);
                assert_eq!(
                    (r, g, b),
                    (0, 0, 0),
                    "template icon pixel ({x}, {y}) must be pure black RGB"
                );
                if x < 2 || x >= width - 2 || y < 2 || y >= height - 2 {
                    assert_eq!(
                        a, 0,
                        "outer 2px margin pixel ({x}, {y}) must be transparent"
                    );
                }
                if a > 128 {
                    opaque_count += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }

        let total = (width * height) as usize;
        assert!(
            (total * 15 / 100..=total * 75 / 100).contains(&opaque_count),
            "unexpected opaque pixel coverage: {opaque_count}/{total}"
        );

        let bw = max_x - min_x;
        let bh = max_y - min_y;
        let inner_x0 = min_x + bw / 4;
        let inner_x1 = max_x - bw / 4;
        let inner_y0 = min_y + bh / 5;
        let inner_y1 = max_y - (bh * 2) / 5;
        let mut cutout_count = 0usize;
        for y in inner_y0..=inner_y1 {
            for x in inner_x0..=inner_x1 {
                let idx = ((y * width + x) * 4) as usize;
                if rgba[idx + 3] == 0 {
                    cutout_count += 1;
                }
            }
        }
        assert!(
            cutout_count > 0,
            "template icon must retain transparent interior cutouts for 文A"
        );
    }
}
