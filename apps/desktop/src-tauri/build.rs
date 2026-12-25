// Declaring the app commands makes Tauri check them against capabilities, so
// each window only reaches the commands granted in `capabilities/*.json`.
const COMMANDS: &[&str] = &[
    "core_connection",
    "core_startup",
    "platform_capabilities",
    "desktop_capture_register_shortcuts",
    "retry_core",
    "player_audio_pending_action",
    "player_audio_consume_action",
    "player_audio_ensure_privileges",
    "player_audio_memory_status",
    "player_audio_set_memory_compression",
    "write_conversation_export_file",
    "write_glossary_file",
    "open_vrcx_repository",
    "open_project_link",
    "diagnostic_status",
    "report_frontend_error",
    "open_log_directory",
    "export_error_report",
    "app_build_info",
    "check_for_update",
    "set_receive_nightly_updates",
    "download_and_install_update",
    "update_native_labels",
    "update_native_menu_state",
    "set_compact_window_topmost",
    "configure_compact_lock",
    "set_compact_lock",
    "resize_compact_window",
    "vr_overlay_status",
    "vr_overlay_retry",
    "vr_ocr_open_bindings",
    "vr_overlay_show_sample",
    "vr_overlay_hide_sample",
    "vr_dashboard_update_view",
    "vr_overlay_control_ready",
    "vr_overlay_control_update",
    "vr_overlay_player_audio_update",
    "vr_overlay_player_display_update",
    "vr_overlay_player_display_result",
    "vr_overlay_control_result",
    "vr_overlay_control_release",
    "vr_overlay_placement_result",
    "vr_overlay_layout_edit_result",
    "vr_overlay_place_dialogue",
    "set_shortcut_recording",
    "desktop_ocr_status",
    "desktop_ocr_scan",
    "desktop_ocr_close",
    "desktop_vision_status",
    "desktop_vision_open",
    "desktop_vision_capture",
    "desktop_vision_image",
    "desktop_vision_start_recording",
    "desktop_vision_finish_recording",
    "desktop_vision_ask",
    "desktop_vision_cancel",
    "desktop_vision_close",
    "list_system_fonts",
    "set_custom_font",
    "send_system_notification",
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    "vr_preview_open",
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    "vr_preview_update",
    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    "vr_preview_frame",
];

fn generate_embedded_locale_subsets() {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    let manifest_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"),
    );
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR must be set"));
    let locales_dir = manifest_dir.join("../src/i18n/locales");

    let mut selection_hints: BTreeMap<&'static str, BTreeMap<&'static str, String>> =
        BTreeMap::new();
    let mut en_us_root: Option<serde_json::Value> = None;

    for locale in ["en-US", "zh-CN", "zh-Hant", "ja-JP"] {
        let path = locales_dir.join(format!("{locale}.json"));
        println!("cargo::rerun-if-changed={}", path.display());
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let doc: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("failed to parse {}: {error}", path.display()));

        let mut windows = BTreeMap::new();
        for window in ["ocrWindow", "visionWindow"] {
            let pointer = format!("/translation/{window}/selectionHint");
            let text = doc
                .pointer(&pointer)
                .and_then(|value| value.as_str())
                .unwrap_or_else(|| panic!("missing string {pointer} in {}", path.display()));
            windows.insert(window, text.to_owned());
        }
        selection_hints.insert(locale, windows);

        if locale == "en-US" {
            en_us_root = Some(doc);
        }
    }

    let selection_json =
        serde_json::to_string(&selection_hints).expect("serialize selection_hints.json");
    std::fs::write(out_dir.join("selection_hints.json"), selection_json)
        .expect("write selection_hints.json");

    let en_us = en_us_root.expect("en-US locale loaded");
    let mut wrist_labels = BTreeMap::<String, String>::new();
    for pointer in [
        "/translation/settings/vrOcr/states",
        "/translation/wristReader",
    ] {
        let obj = en_us
            .pointer(pointer)
            .and_then(|value| value.as_object())
            .unwrap_or_else(|| panic!("missing object {pointer} in en-US.json"));
        for (key, value) in obj {
            let text = value
                .as_str()
                .unwrap_or_else(|| panic!("non-string {pointer}/{key} in en-US.json"));
            wrist_labels.insert(key.clone(), text.to_owned());
        }
    }
    let wrist_json = serde_json::to_string(&wrist_labels).expect("serialize wrist_labels_en.json");
    std::fs::write(out_dir.join("wrist_labels_en.json"), wrist_json)
        .expect("write wrist_labels_en.json");
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(linux_vr)");
    generate_embedded_locale_subsets();
    // Linux x86_64 enables VR subtitles, wrist overlays, dashboard, and
    // controller input by default. VR scene capture (VR OCR/VQA) stays disabled
    // on Linux, and `--features vr-preview` builds preview/prototype binaries.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
    {
        println!("cargo::rustc-cfg=linux_vr");
    }
    println!("cargo::rerun-if-env-changed=TAURI_UPDATER_PUBLIC_KEY");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri build script");
}
