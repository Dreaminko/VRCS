mod app_updates;
mod compact_lock;
mod core_runtime;
mod custom_font;
mod desktop_capture;
mod desktop_ocr;
mod desktop_vision;
mod diagnostics;
mod external_commands;
mod memory_compression;
mod native_menu;
pub mod platform_capabilities;
mod player_audio_elevation;
mod tray;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod vision_image;
mod vr_overlay;
mod webview_memory;
mod window_chrome;

use std::sync::Mutex;

use tauri::{Manager, RunEvent};
use tauri_plugin_store::StoreExt;

pub use core_runtime::release_self_test;
pub(crate) use core_runtime::{CoreRuntime, prepare_for_exit};
pub(crate) use external_commands::{open_external, sanitize_default_filename};
pub(crate) use window_chrome::show_main_window;
#[cfg(target_os = "macos")]
pub(crate) use window_chrome::{apply_macos_overlay_window_behavior, run_on_main_thread_sync};

#[cfg(windows)]
fn launch_as_administrator_enabled() -> bool {
    let Some(app_data) = std::env::var_os("APPDATA") else {
        return false;
    };
    let path = std::path::PathBuf::from(app_data)
        .join("app.vrcs.desktop")
        .join("preferences.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|value| {
            value
                .get("runAsAdministrator")
                .and_then(serde_json::Value::as_bool)
        })
        .unwrap_or(false)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let resume_player_audio = match player_audio_elevation::startup() {
        Ok(resume) => resume,
        Err(error) => {
            eprintln!("{error}");
            return;
        }
    };
    let log_dir = diagnostics::desktop_log_dir();
    let _logging_guard = match vrcs_core::init_tracing(Some(&log_dir)) {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("VRCS file logging is unavailable: {error}");
            vrcs_core::init_tracing(None).ok()
        }
    };
    let diagnostic_state = diagnostics::DiagnosticState::new(log_dir.clone());
    diagnostics::install_panic_hook(diagnostic_state.clone());

    #[cfg(windows)]
    if launch_as_administrator_enabled() {
        match player_audio_elevation::relaunch_for_startup() {
            Ok(player_audio_elevation::Outcome::Relaunching) => return,
            Ok(_) => {}
            Err(error) => tracing::warn!(
                %error,
                "Default administrator launch failed; continuing without elevation"
            ),
        }
    }

    let connection = core_runtime::core_connection_config();
    diagnostics::register_redacted_secret(&connection.token);
    let setup_connection = connection.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .manage(Mutex::new(connection))
        .manage(diagnostic_state)
        .manage(app_updates::UpdateState::new())
        .manage(player_audio_elevation::ElevationState::new(
            resume_player_audio,
        ))
        .manage(memory_compression::MemoryCompressionState::default())
        .manage(desktop_capture::ShortcutRecording::default())
        .manage(native_menu::NativeMenuManager::default())
        .manage(tray::NativeUiState::default())
        .on_menu_event(|app, event| {
            #[cfg(target_os = "macos")]
            native_menu::handle_app_menu_event(app, event.id().as_ref());
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        })
        .invoke_handler(tauri::generate_handler![
            core_runtime::core_connection,
            #[cfg(target_os = "linux")]
            desktop_capture::portal_shortcuts::desktop_capture_register_shortcuts,
            core_runtime::core_startup,
            platform_capabilities::platform_capabilities,
            core_runtime::retry_core,
            player_audio_elevation::player_audio_pending_action,
            player_audio_elevation::player_audio_consume_action,
            player_audio_elevation::player_audio_ensure_privileges,
            memory_compression::player_audio_memory_status,
            memory_compression::player_audio_set_memory_compression,
            external_commands::write_glossary_file,
            external_commands::open_vrcx_repository,
            external_commands::open_project_link,
            diagnostics::diagnostic_status,
            diagnostics::report_frontend_error,
            diagnostics::open_log_directory,
            diagnostics::export_error_report,
            app_updates::app_build_info,
            app_updates::check_for_update,
            app_updates::set_receive_nightly_updates,
            app_updates::download_and_install_update,
            native_menu::update_native_labels,
            native_menu::update_native_menu_state,
            window_chrome::set_compact_window_topmost,
            compact_lock::configure_compact_lock,
            compact_lock::set_compact_lock,
            window_chrome::resize_compact_window,
            vr_overlay::vr_overlay_status,
            vr_overlay::vr_overlay_retry,
            vr_overlay::vr_ocr_open_bindings,
            vr_overlay::vr_overlay_show_sample,
            vr_overlay::vr_overlay_hide_sample,
            vr_overlay::vr_dashboard_update_view,
            vr_overlay::vr_overlay_control_ready,
            vr_overlay::vr_overlay_control_update,
            vr_overlay::vr_overlay_player_audio_update,
            vr_overlay::vr_overlay_player_display_update,
            vr_overlay::vr_overlay_player_display_result,
            vr_overlay::vr_overlay_control_result,
            vr_overlay::vr_overlay_control_release,
            vr_overlay::vr_overlay_placement_result,
            vr_overlay::vr_overlay_layout_edit_result,
            vr_overlay::vr_overlay_place_dialogue,
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            vr_overlay::preview::vr_preview_open,
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            vr_overlay::preview::vr_preview_update,
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            vr_overlay::preview::vr_preview_frame,
            desktop_capture::set_shortcut_recording,
            desktop_ocr::desktop_ocr_status,
            desktop_ocr::desktop_ocr_scan,
            desktop_ocr::desktop_ocr_close,
            desktop_vision::desktop_vision_status,
            desktop_vision::desktop_vision_open,
            desktop_vision::desktop_vision_capture,
            desktop_vision::desktop_vision_image,
            desktop_vision::desktop_vision_start_recording,
            desktop_vision::desktop_vision_finish_recording,
            desktop_vision::desktop_vision_ask,
            desktop_vision::desktop_vision_cancel,
            desktop_vision::desktop_vision_close,
            custom_font::list_system_fonts,
            custom_font::set_custom_font
        ])
        .setup(move |app| {
            #[cfg(any(windows, target_os = "macos"))]
            app.manage(compact_lock::State::default());
            tracing::info!(
                session_id = %app.state::<diagnostics::DiagnosticState>().session_id(),
                version = %app.package_info().version,
                "VRCS desktop starting"
            );
            app_updates::register_plugin(app)?;
            #[cfg(target_os = "macos")]
            native_menu::install_macos_menu(app.handle())?;
            // Preference writers save explicitly so a failed Nightly save can roll back.
            app.store_builder("preferences.json")
                .disable_auto_save()
                .build()?;

            tray::setup_tray(app)?;

            let data_dir = app.path().local_data_dir()?.join(".vrcs");
            #[cfg(unix)]
            {
                use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(&data_dir)?;
                std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700))?;
            }
            std::fs::create_dir_all(data_dir.join("models"))?;

            let port = setup_connection.port()?;
            #[cfg(target_os = "linux")]
            app.manage(desktop_capture::portal_shortcuts::Manager::default());
            app.manage(vr_overlay::Manager::new(app.handle().clone()));
            #[cfg(any(windows, linux_vr))]
            app.manage(vr_overlay::surface::SurfaceHub::default());
            custom_font::restore_vr_overlay_font(app.handle());
            app.manage(desktop_ocr::Manager::new(app.handle().clone()));
            app.manage(desktop_vision::Manager::new(app.handle().clone()));
            app.manage(CoreRuntime::new(
                data_dir.join("config.json"),
                port,
                setup_connection.token.clone(),
            ));
            #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
            if let Some(live) = vr_overlay::preview::mode() {
                vr_overlay::preview::setup(app.handle(), live)?;
                if !live {
                    return Ok(());
                }
            }
            core_runtime::launch_core(app.handle()).map_err(std::io::Error::other)?;
            Ok(())
        })
        .on_page_load(window_chrome::handle_page_load)
        .on_window_event(window_chrome::handle_window_event)
        .build(tauri::generate_context!())
        .expect("error while building VRCS");

    app.run(|app_handle, event| {
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } = event
        {
            show_main_window(app_handle);
        }
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            prepare_for_exit(app_handle);
        }
    });
}

#[cfg(test)]
mod tests {
    const CAPABILITIES: &str = include_str!("../capabilities/default.json");

    #[test]
    fn custom_window_actions_are_allowed() {
        for permission in [
            "core:window:allow-start-dragging",
            "core:window:allow-minimize",
            "core:window:allow-toggle-maximize",
            "core:window:allow-close",
            "core:window:allow-set-resizable",
            "autostart:allow-enable",
            "autostart:allow-disable",
            "autostart:allow-is-enabled",
            "dialog:allow-open",
            "dialog:allow-save",
            "store:default",
        ] {
            assert!(CAPABILITIES.contains(permission), "missing {permission}");
        }
    }

    #[test]
    fn content_windows_cannot_reach_privileged_commands() {
        for capabilities in [
            include_str!("../capabilities/ocr.json"),
            include_str!("../capabilities/vision.json"),
        ] {
            for permission in [
                "allow-core-connection",
                "allow-player-audio-ensure-privileges",
                "allow-player-audio-consume-action",
                "allow-player-audio-pending-action",
                "allow-player-audio-memory-status",
                "allow-player-audio-set-memory-compression",
                "allow-write-glossary-file",
                "allow-open-project-link",
                "allow-export-error-report",
                "allow-download-and-install-update",
            ] {
                assert!(
                    !capabilities.contains(permission),
                    "unexpected {permission}"
                );
            }
        }
    }
}
