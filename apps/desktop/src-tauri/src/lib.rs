mod app_updates;
mod compact_lock;
mod core_runtime;
mod custom_font;
mod desktop_capture;
mod desktop_ocr;
mod desktop_vision;
mod diagnostics;
mod display_session;
mod external_commands;
mod memory_compression;
mod native_menu;
mod notifications;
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
        .manage(tray::TrayState::default())
        .manage(window_chrome::CompactWindowState::default())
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
            external_commands::write_conversation_export_file,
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
            custom_font::set_custom_font,
            notifications::send_system_notification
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

            tray::setup_tray(app, show_main_window)?;
            notifications::init(app.handle());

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
            app.manage(desktop_capture::portal_shortcuts::Manager::new(
                |app| {
                    (
                        app.state::<desktop_ocr::Manager>().shortcut_binding(),
                        app.state::<desktop_vision::Manager>().shortcut_binding(),
                    )
                },
                |app, action| match action {
                    desktop_capture::portal_shortcuts::ShortcutAction::Ocr => {
                        if let Err(error) = app.state::<desktop_ocr::Manager>().scan() {
                            tracing::warn!(%error, "Desktop OCR shortcut trigger failed");
                        }
                    }
                    desktop_capture::portal_shortcuts::ShortcutAction::Vision => {
                        if let Err(error) = app.state::<desktop_vision::Manager>().capture() {
                            tracing::warn!(%error, "Desktop vision shortcut trigger failed");
                        }
                    }
                },
            ));
            app.manage(vr_overlay::Manager::new(app.handle().clone()));
            #[cfg(any(windows, linux_vr))]
            app.manage(vr_overlay::surface::SurfaceHub::default());
            custom_font::restore_vr_overlay_font(app.handle());
            app.manage(desktop_ocr::Manager::new(app.handle().clone()));
            app.manage(desktop_vision::Manager::new(app.handle().clone()));
            #[cfg(any(windows, target_os = "macos"))]
            {
                let recording = app.state::<desktop_capture::ShortcutRecording>();
                recording.register_pause_hook(|app, paused| {
                    app.state::<desktop_ocr::Manager>()
                        .set_hotkey_paused(paused)
                });
                recording.register_pause_hook(|app, paused| {
                    app.state::<desktop_vision::Manager>()
                        .set_hotkey_paused(paused)
                });
            }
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

    #[test]
    fn top_level_modules_have_no_dependency_cycles() {
        use std::collections::{BTreeMap, BTreeSet};
        use std::fs;
        use std::path::{Path, PathBuf};

        fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).expect("read module dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    collect_rs_files(&path, out);
                } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                    out.push(path);
                }
            }
        }

        fn is_ident_char(byte: u8) -> bool {
            byte.is_ascii_alphanumeric() || byte == b'_'
        }

        fn strip_comments_and_strings(src: &str) -> String {
            let bytes = src.as_bytes();
            let mut out = String::with_capacity(src.len());
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    i += 2;
                    let mut depth = 1usize;
                    while i + 1 < bytes.len() && depth > 0 {
                        if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                            depth += 1;
                            i += 2;
                        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                            depth -= 1;
                            i += 2;
                        } else {
                            if bytes[i] == b'\n' {
                                out.push('\n');
                            }
                            i += 1;
                        }
                    }
                    out.push(' ');
                    continue;
                }
                // Raw string literals: r"...", r#"..."#, br#"..."#, cr#"..."#
                let raw_start = if bytes[i] == b'r' {
                    Some(i)
                } else if matches!(bytes[i], b'b' | b'c')
                    && i + 1 < bytes.len()
                    && bytes[i + 1] == b'r'
                {
                    Some(i + 1)
                } else {
                    None
                };
                if let Some(r_pos) = raw_start
                    && (i == 0 || !is_ident_char(bytes[i - 1]))
                {
                    let mut j = r_pos + 1;
                    let mut hashes = 0usize;
                    while j < bytes.len() && bytes[j] == b'#' {
                        hashes += 1;
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'"' {
                        j += 1;
                        while j < bytes.len() {
                            if bytes[j] == b'"' {
                                let mut matched = 0;
                                while matched < hashes
                                    && j + 1 + matched < bytes.len()
                                    && bytes[j + 1 + matched] == b'#'
                                {
                                    matched += 1;
                                }
                                if matched == hashes {
                                    j += 1 + hashes;
                                    break;
                                }
                            }
                            if bytes[j] == b'\n' {
                                out.push('\n');
                            }
                            j += 1;
                        }
                        out.push(' ');
                        i = j;
                        continue;
                    }
                }
                if bytes[i] == b'"' {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' {
                            i += 2;
                            continue;
                        }
                        if bytes[i] == b'"' {
                            i += 1;
                            break;
                        }
                        if bytes[i] == b'\n' {
                            out.push('\n');
                        }
                        i += 1;
                    }
                    out.push(' ');
                    continue;
                }
                out.push(bytes[i] as char);
                i += 1;
            }
            out
        }

        fn contains_word(haystack: &str, word: &str) -> bool {
            let bytes = haystack.as_bytes();
            let mut start = 0;
            while let Some(pos) = haystack[start..].find(word) {
                let abs = start + pos;
                let left_ok = abs == 0 || !is_ident_char(bytes[abs - 1]);
                let right = abs + word.len();
                let right_ok = right == bytes.len() || !is_ident_char(bytes[right]);
                if left_ok && right_ok {
                    return true;
                }
                start = abs + word.len();
            }
            false
        }

        fn strip_cfg_test_items(code: &str) -> String {
            let bytes = code.as_bytes();
            let mut out = String::with_capacity(code.len());
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'#' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                    let attr_start = i;
                    let mut depth = 0usize;
                    let mut j = i + 1;
                    while j < bytes.len() {
                        match bytes[j] {
                            b'[' => depth += 1,
                            b']' => {
                                depth -= 1;
                                if depth == 0 {
                                    j += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    let attr = &code[attr_start..j];
                    if attr.starts_with("#[cfg(") && contains_word(attr, "test") {
                        // Skip any following attributes on the same item, then skip the item itself.
                        while j < bytes.len() {
                            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                                j += 1;
                            }
                            if j + 1 < bytes.len() && bytes[j] == b'#' && bytes[j + 1] == b'[' {
                                let mut d = 0usize;
                                j += 1;
                                while j < bytes.len() {
                                    match bytes[j] {
                                        b'[' => d += 1,
                                        b']' => {
                                            d -= 1;
                                            if d == 0 {
                                                j += 1;
                                                break;
                                            }
                                        }
                                        _ => {}
                                    }
                                    j += 1;
                                }
                                continue;
                            }
                            break;
                        }
                        let mut brace_depth = 0usize;
                        let mut saw_brace = false;
                        while j < bytes.len() {
                            match bytes[j] {
                                b'{' => {
                                    brace_depth += 1;
                                    saw_brace = true;
                                }
                                b'}' => {
                                    brace_depth = brace_depth.saturating_sub(1);
                                    if saw_brace && brace_depth == 0 {
                                        j += 1;
                                        break;
                                    }
                                }
                                b';' if !saw_brace => {
                                    j += 1;
                                    break;
                                }
                                _ => {}
                            }
                            j += 1;
                        }
                        i = j;
                        continue;
                    }
                }
                out.push(bytes[i] as char);
                i += 1;
            }
            out
        }

        fn extract_crate_deps(
            code: &str,
            current_mod: &str,
            top_modules: &BTreeSet<String>,
            deps: &mut BTreeSet<String>,
        ) {
            let bytes = code.as_bytes();
            let mut search_from = 0;
            while let Some(rel_pos) = code[search_from..].find("crate::") {
                let pos = search_from + rel_pos;
                search_from = pos + "crate::".len();
                if pos > 0 && is_ident_char(bytes[pos - 1]) {
                    continue;
                }
                let mut i = pos + "crate::".len();
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= bytes.len() {
                    break;
                }
                if bytes[i] == b'{' {
                    i += 1;
                    let mut depth = 1usize;
                    let mut expect_ident = true;
                    while i < bytes.len() && depth > 0 {
                        match bytes[i] {
                            b'{' => {
                                depth += 1;
                                expect_ident = false;
                                i += 1;
                            }
                            b'}' => {
                                depth -= 1;
                                i += 1;
                            }
                            b',' if depth == 1 => {
                                expect_ident = true;
                                i += 1;
                            }
                            b if b.is_ascii_whitespace() => {
                                i += 1;
                            }
                            _ if depth == 1 && expect_ident && is_ident_char(bytes[i]) => {
                                let start = i;
                                while i < bytes.len() && is_ident_char(bytes[i]) {
                                    i += 1;
                                }
                                let ident = &code[start..i];
                                if ident != current_mod && top_modules.contains(ident) {
                                    deps.insert(ident.to_owned());
                                }
                                expect_ident = false;
                            }
                            _ => {
                                i += 1;
                            }
                        }
                    }
                } else if is_ident_char(bytes[i]) {
                    let start = i;
                    while i < bytes.len() && is_ident_char(bytes[i]) {
                        i += 1;
                    }
                    let ident = &code[start..i];
                    if ident != current_mod && top_modules.contains(ident) {
                        deps.insert(ident.to_owned());
                    }
                }
            }
        }

        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut top_modules = BTreeSet::new();
        for entry in fs::read_dir(&src_dir).expect("read src dir") {
            let path = entry.expect("src entry").path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .expect("utf-8 file name");
            if matches!(name, "lib.rs" | "main.rs" | "bin") {
                continue;
            }
            if path.is_dir() {
                top_modules.insert(name.to_owned());
            } else if let Some(stem) = name.strip_suffix(".rs") {
                top_modules.insert(stem.to_owned());
            }
        }

        let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for module in &top_modules {
            let mut files = Vec::new();
            let dir_path = src_dir.join(module);
            let file_path = src_dir.join(format!("{module}.rs"));
            if dir_path.is_dir() {
                collect_rs_files(&dir_path, &mut files);
            } else if file_path.is_file() {
                files.push(file_path);
            }
            let entry = edges.entry(module.clone()).or_default();
            for file in files {
                let raw = fs::read_to_string(&file).expect("read rust source");
                let cleaned = strip_comments_and_strings(&raw);
                let prod = strip_cfg_test_items(&cleaned);
                extract_crate_deps(&prod, module, &top_modules, entry);
            }
        }

        // Tarjan's strongly connected components algorithm.
        struct Tarjan<'a> {
            edges: &'a BTreeMap<String, BTreeSet<String>>,
            index: usize,
            indices: BTreeMap<String, usize>,
            lowlink: BTreeMap<String, usize>,
            stack: Vec<String>,
            on_stack: BTreeSet<String>,
            sccs: Vec<Vec<String>>,
        }

        impl Tarjan<'_> {
            fn visit(&mut self, v: &str) {
                let idx = self.index;
                self.index += 1;
                self.indices.insert(v.to_owned(), idx);
                self.lowlink.insert(v.to_owned(), idx);
                self.stack.push(v.to_owned());
                self.on_stack.insert(v.to_owned());

                if let Some(neighbors) = self.edges.get(v) {
                    for w in neighbors {
                        if !self.indices.contains_key(w) {
                            self.visit(w);
                            let low_w = self.lowlink[w];
                            let low_v = self.lowlink.get_mut(v).unwrap();
                            *low_v = (*low_v).min(low_w);
                        } else if self.on_stack.contains(w) {
                            let idx_w = self.indices[w];
                            let low_v = self.lowlink.get_mut(v).unwrap();
                            *low_v = (*low_v).min(idx_w);
                        }
                    }
                }

                if self.lowlink[v] == self.indices[v] {
                    let mut component = Vec::new();
                    while let Some(w) = self.stack.pop() {
                        self.on_stack.remove(&w);
                        let done = w == v;
                        component.push(w);
                        if done {
                            break;
                        }
                    }
                    if component.len() > 1 {
                        component.sort();
                        self.sccs.push(component);
                    }
                }
            }
        }

        let mut tarjan = Tarjan {
            edges: &edges,
            index: 0,
            indices: BTreeMap::new(),
            lowlink: BTreeMap::new(),
            stack: Vec::new(),
            on_stack: BTreeSet::new(),
            sccs: Vec::new(),
        };
        for module in &top_modules {
            if !tarjan.indices.contains_key(module) {
                tarjan.visit(module);
            }
        }

        assert!(
            tarjan.sccs.is_empty(),
            "top-level backend module dependency cycles detected: {:?}\nedges: {:#?}",
            tarjan.sccs,
            edges
        );
    }
}
