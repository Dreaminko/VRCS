use std::sync::Mutex;

use serde::Deserialize;
#[cfg(target_os = "macos")]
use tauri::menu::{CheckMenuItem, MenuBuilder, SubmenuBuilder};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, State, Wry};

pub(crate) const NATIVE_MENU_ACTION_EVENT: &str = "native-menu-action";

const TRAY_SHOW_ID: &str = "tray.show";
const TRAY_CAPTURE_ID: &str = "tray.capture";
const TRAY_COMPACT_ID: &str = "tray.compact";
const TRAY_SETTINGS_ID: &str = "tray.settings";
const TRAY_QUIT_ID: &str = "tray.quit";

#[cfg(any(target_os = "macos", test))]
const MENU_APP_ABOUT_ID: &str = "menu.app.about";
#[cfg(any(target_os = "macos", test))]
const MENU_APP_CHECK_FOR_UPDATES_ID: &str = "menu.app.check_for_updates";
#[cfg(any(target_os = "macos", test))]
const MENU_APP_SETTINGS_ID: &str = "menu.app.settings";

#[cfg(any(target_os = "macos", test))]
const MENU_FILE_NEW_CONVERSATION_ID: &str = "menu.file.new_conversation";
#[cfg(any(target_os = "macos", test))]
const MENU_FILE_CAPTURE_ID: &str = "menu.file.capture";
#[cfg(any(target_os = "macos", test))]
const MENU_FILE_DESKTOP_OCR_ID: &str = "menu.file.desktop_ocr";
#[cfg(any(target_os = "macos", test))]
const MENU_FILE_DESKTOP_VISION_ID: &str = "menu.file.desktop_vision";
#[cfg(any(target_os = "macos", test))]
const MENU_FILE_EXPORT_ERROR_REPORT_ID: &str = "menu.file.export_error_report";
#[cfg(any(target_os = "macos", test))]
const MENU_FILE_OPEN_LOG_DIRECTORY_ID: &str = "menu.file.open_log_directory";

#[cfg(any(target_os = "macos", test))]
const MENU_EDIT_FIND_ID: &str = "menu.edit.find";
#[cfg(any(target_os = "macos", test))]
const MENU_EDIT_GLOBAL_SEARCH_ID: &str = "menu.edit.global_search";

#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_LIVE_ID: &str = "menu.view.live";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_LEARNING_ID: &str = "menu.view.learning";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_AUTOMATION_ID: &str = "menu.view.automation";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_TOGGLE_SIDEBAR_ID: &str = "menu.view.toggle_sidebar";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_TOGGLE_CHATBOX_ID: &str = "menu.view.toggle_chatbox";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_COMPACT_MODE_ID: &str = "menu.view.compact_mode";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_ZOOM_IN_ID: &str = "menu.view.zoom_in";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_ZOOM_OUT_ID: &str = "menu.view.zoom_out";
#[cfg(any(target_os = "macos", test))]
const MENU_VIEW_ZOOM_RESET_ID: &str = "menu.view.zoom_reset";

#[cfg(any(target_os = "macos", test))]
const MENU_WINDOW_SHOW_MAIN_WINDOW_ID: &str = "menu.window.show_main_window";

#[cfg(any(target_os = "macos", test))]
const MENU_HELP_GITHUB_ID: &str = "menu.help.github";
#[cfg(any(target_os = "macos", test))]
const MENU_HELP_DISCORD_ID: &str = "menu.help.discord";
#[cfg(any(target_os = "macos", test))]
const MENU_HELP_QQ_ID: &str = "menu.help.qq";
#[cfg(any(target_os = "macos", test))]
const MENU_HELP_VRCHAT_ID: &str = "menu.help.vrchat";
#[cfg(any(target_os = "macos", test))]
const MENU_HELP_RESTART_ONBOARDING_ID: &str = "menu.help.restart_onboarding";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrayLabels {
    show: String,
    start_capture: String,
    stop_capture: String,
    enter_compact: String,
    exit_compact: String,
    settings: String,
    quit: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            show: "Show VRCS".into(),
            start_capture: "Start Transcription".into(),
            stop_capture: "Stop Transcription".into(),
            enter_compact: "Floating Subtitles".into(),
            exit_compact: "Exit Floating Subtitles".into(),
            settings: "Settings…".into(),
            quit: "Quit VRCS".into(),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) struct MacosMenuLabels {
    file: String,
    edit: String,
    view: String,
    window: String,
    help: String,
    about: String,
    check_for_updates: String,
    settings: String,
    services: String,
    hide: String,
    hide_others: String,
    show_all: String,
    quit: String,
    new_conversation: String,
    start_capture: String,
    stop_capture: String,
    desktop_ocr: String,
    desktop_vision: String,
    export_error_report: String,
    open_log_directory: String,
    close_window: String,
    undo: String,
    redo: String,
    cut: String,
    copy: String,
    paste: String,
    select_all: String,
    find: String,
    global_search: String,
    live: String,
    learning: String,
    #[serde(default = "default_automation_label")]
    automation: String,
    toggle_sidebar: String,
    toggle_chatbox: String,
    compact_mode: String,
    zoom_in: String,
    zoom_out: String,
    zoom_reset: String,
    minimize: String,
    zoom: String,
    show_main_window: String,
    bring_all_to_front: String,
    github: String,
    discord: String,
    qq: String,
    vrchat: String,
    restart_onboarding: String,
}

fn default_automation_label() -> String {
    "Automation".into()
}

impl Default for MacosMenuLabels {
    fn default() -> Self {
        Self {
            file: "File".into(),
            edit: "Edit".into(),
            view: "View".into(),
            window: "Window".into(),
            help: "Help".into(),
            about: "About VRCS".into(),
            check_for_updates: "Check for Updates…".into(),
            settings: "Settings…".into(),
            services: "Services".into(),
            hide: "Hide VRCS".into(),
            hide_others: "Hide Others".into(),
            show_all: "Show All".into(),
            quit: "Quit VRCS".into(),
            new_conversation: "New Conversation".into(),
            start_capture: "Start Transcription".into(),
            stop_capture: "Stop Transcription".into(),
            desktop_ocr: "Desktop OCR Scan".into(),
            desktop_vision: "Visual Q&A".into(),
            export_error_report: "Export Error Report…".into(),
            open_log_directory: "Open Log Directory".into(),
            close_window: "Close Window".into(),
            undo: "Undo".into(),
            redo: "Redo".into(),
            cut: "Cut".into(),
            copy: "Copy".into(),
            paste: "Paste".into(),
            select_all: "Select All".into(),
            find: "Find…".into(),
            global_search: "Global Search…".into(),
            live: "Live Subtitles".into(),
            learning: "Learning".into(),
            automation: default_automation_label(),
            toggle_sidebar: "Show Conversation Sidebar".into(),
            toggle_chatbox: "Chatbox".into(),
            compact_mode: "Floating Subtitles".into(),
            zoom_in: "Zoom In".into(),
            zoom_out: "Zoom Out".into(),
            zoom_reset: "Actual Size".into(),
            minimize: "Minimize".into(),
            zoom: "Zoom".into(),
            show_main_window: "Show Main Window".into(),
            bring_all_to_front: "Bring All to Front".into(),
            github: "GitHub Repository".into(),
            discord: "Discord Community".into(),
            qq: "QQ Group".into(),
            vrchat: "VRChat Group".into(),
            restart_onboarding: "Rerun Setup Guide".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NativeLabels {
    tray: TrayLabels,
    #[serde(default)]
    menu: Option<MacosMenuLabels>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) struct NativeMenuState {
    onboarding_complete: bool,
    core_ready: bool,
    page: String,
    capture_running: bool,
    capture_available: bool,
    ocr_available: bool,
    vision_available: bool,
    learning_available: bool,
    #[serde(default)]
    automation_available: bool,
    chatbox_available: bool,
    chatbox_open: bool,
    sidebar_open: bool,
    compact_active: bool,
    compact_locked: bool,
    interface_scale: u16,
}

impl Default for NativeMenuState {
    fn default() -> Self {
        Self {
            onboarding_complete: false,
            core_ready: false,
            page: "live".into(),
            capture_running: false,
            capture_available: false,
            ocr_available: false,
            vision_available: false,
            learning_available: false,
            automation_available: false,
            chatbox_available: false,
            chatbox_open: false,
            sidebar_open: false,
            compact_active: false,
            compact_locked: false,
            interface_scale: 100,
        }
    }
}

#[derive(Clone)]
struct TrayItems {
    show: MenuItem<Wry>,
    capture: MenuItem<Wry>,
    compact: MenuItem<Wry>,
    settings: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

#[cfg(target_os = "macos")]
#[derive(Clone)]
struct MacosMenuItems {
    about: MenuItem<Wry>,
    check_for_updates: MenuItem<Wry>,
    settings: MenuItem<Wry>,
    new_conversation: MenuItem<Wry>,
    capture: MenuItem<Wry>,
    desktop_ocr: MenuItem<Wry>,
    desktop_vision: MenuItem<Wry>,
    find: MenuItem<Wry>,
    global_search: MenuItem<Wry>,
    live: MenuItem<Wry>,
    learning: MenuItem<Wry>,
    automation: MenuItem<Wry>,
    toggle_sidebar: CheckMenuItem<Wry>,
    toggle_chatbox: CheckMenuItem<Wry>,
    compact_mode: CheckMenuItem<Wry>,
    zoom_in: MenuItem<Wry>,
    zoom_out: MenuItem<Wry>,
    zoom_reset: MenuItem<Wry>,
    restart_onboarding: MenuItem<Wry>,
}

#[derive(Default)]
struct Inner {
    tray_labels: TrayLabels,
    #[cfg(target_os = "macos")]
    menu_labels: MacosMenuLabels,
    state: NativeMenuState,
    tray_items: Option<TrayItems>,
    #[cfg(target_os = "macos")]
    macos_items: Option<MacosMenuItems>,
}

#[derive(Default)]
pub(crate) struct NativeMenuManager {
    inner: Mutex<Inner>,
}

fn lock_inner(manager: &NativeMenuManager) -> std::sync::MutexGuard<'_, Inner> {
    manager
        .inner
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn capture_label<'a>(start: &'a str, stop: &'a str, running: bool) -> &'a str {
    if running { stop } else { start }
}

fn apply_tray_state(
    items: &TrayItems,
    labels: &TrayLabels,
    state: &NativeMenuState,
) -> Result<(), String> {
    items
        .show
        .set_text(&labels.show)
        .map_err(|error| error.to_string())?;
    items
        .quit
        .set_text(&labels.quit)
        .map_err(|error| error.to_string())?;
    items
        .settings
        .set_text(&labels.settings)
        .map_err(|error| error.to_string())?;
    items
        .settings
        .set_enabled(state.onboarding_complete && !state.compact_locked)
        .map_err(|error| error.to_string())?;
    items
        .capture
        .set_text(capture_label(
            &labels.start_capture,
            &labels.stop_capture,
            state.capture_running,
        ))
        .map_err(|error| error.to_string())?;
    items
        .capture
        .set_enabled(
            state.onboarding_complete
                && state.core_ready
                && (state.capture_running || state.capture_available),
        )
        .map_err(|error| error.to_string())?;
    items
        .compact
        .set_text(if state.compact_active {
            &labels.exit_compact
        } else {
            &labels.enter_compact
        })
        .map_err(|error| error.to_string())?;
    items
        .compact
        .set_enabled(state.onboarding_complete && !state.compact_locked)
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn apply_macos_state(
    items: &MacosMenuItems,
    labels: &MacosMenuLabels,
    state: &NativeMenuState,
) -> Result<(), String> {
    let ready_full = state.onboarding_complete && !state.compact_locked;
    let can_capture = state.onboarding_complete
        && state.core_ready
        && (state.capture_running || state.capture_available);
    let can_zoom = ready_full && !state.compact_active;

    items
        .about
        .set_enabled(ready_full)
        .map_err(|error| error.to_string())?;
    items
        .check_for_updates
        .set_enabled(ready_full)
        .map_err(|error| error.to_string())?;
    items
        .settings
        .set_enabled(ready_full)
        .map_err(|error| error.to_string())?;
    items
        .new_conversation
        .set_enabled(ready_full && state.core_ready)
        .map_err(|error| error.to_string())?;
    items
        .capture
        .set_text(capture_label(
            &labels.start_capture,
            &labels.stop_capture,
            state.capture_running,
        ))
        .map_err(|error| error.to_string())?;
    items
        .capture
        .set_enabled(can_capture)
        .map_err(|error| error.to_string())?;
    items
        .desktop_ocr
        .set_enabled(state.onboarding_complete && state.core_ready && state.ocr_available)
        .map_err(|error| error.to_string())?;
    items
        .desktop_vision
        .set_enabled(state.onboarding_complete && state.core_ready && state.vision_available)
        .map_err(|error| error.to_string())?;
    items
        .find
        .set_enabled(ready_full && state.core_ready)
        .map_err(|error| error.to_string())?;
    items
        .global_search
        .set_enabled(ready_full && state.core_ready)
        .map_err(|error| error.to_string())?;
    items
        .live
        .set_enabled(ready_full && state.core_ready)
        .map_err(|error| error.to_string())?;
    items
        .learning
        .set_enabled(ready_full && state.core_ready && state.learning_available)
        .map_err(|error| error.to_string())?;
    items
        .automation
        .set_enabled(ready_full && state.core_ready && state.automation_available)
        .map_err(|error| error.to_string())?;
    items
        .toggle_sidebar
        .set_enabled(ready_full && !state.compact_active)
        .map_err(|error| error.to_string())?;
    items
        .toggle_sidebar
        .set_checked(!state.compact_active && state.page == "live" && state.sidebar_open)
        .map_err(|error| error.to_string())?;
    items
        .toggle_chatbox
        .set_enabled(
            state.onboarding_complete
                && state.core_ready
                && state.chatbox_available
                && !state.compact_locked,
        )
        .map_err(|error| error.to_string())?;
    items
        .toggle_chatbox
        .set_checked(state.chatbox_open)
        .map_err(|error| error.to_string())?;
    items
        .compact_mode
        .set_enabled(state.onboarding_complete && !state.compact_locked)
        .map_err(|error| error.to_string())?;
    items
        .compact_mode
        .set_checked(state.compact_active)
        .map_err(|error| error.to_string())?;
    items
        .zoom_in
        .set_enabled(can_zoom && state.interface_scale < 150)
        .map_err(|error| error.to_string())?;
    items
        .zoom_out
        .set_enabled(can_zoom && state.interface_scale > 75)
        .map_err(|error| error.to_string())?;
    items
        .zoom_reset
        .set_enabled(can_zoom && state.interface_scale != 100)
        .map_err(|error| error.to_string())?;
    items
        .restart_onboarding
        .set_enabled(ready_full && !state.capture_running)
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub(crate) fn build_tray_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let (labels, state) = {
        let manager = app.state::<NativeMenuManager>();
        let inner = lock_inner(&manager);
        (inner.tray_labels.clone(), inner.state.clone())
    };
    let show = MenuItem::with_id(app, TRAY_SHOW_ID, &labels.show, true, None::<&str>)?;
    let capture = MenuItem::with_id(
        app,
        TRAY_CAPTURE_ID,
        capture_label(
            &labels.start_capture,
            &labels.stop_capture,
            state.capture_running,
        ),
        false,
        None::<&str>,
    )?;
    let compact = MenuItem::with_id(
        app,
        TRAY_COMPACT_ID,
        if state.compact_active {
            &labels.exit_compact
        } else {
            &labels.enter_compact
        },
        false,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, TRAY_SETTINGS_ID, &labels.settings, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, TRAY_QUIT_ID, &labels.quit, true, None::<&str>)?;

    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &show, &sep1, &capture, &compact, &sep2, &settings, &sep3, &quit,
        ],
    )?;
    let items = TrayItems {
        show,
        capture,
        compact,
        settings,
        quit,
    };
    if let Err(error) = apply_tray_state(&items, &labels, &state) {
        tracing::warn!(%error, "Failed to apply initial tray menu state");
    }
    lock_inner(&app.state::<NativeMenuManager>()).tray_items = Some(items);
    Ok(menu)
}

#[cfg(target_os = "macos")]
type MacosMenuBuild = (
    Menu<Wry>,
    tauri::menu::Submenu<Wry>,
    tauri::menu::Submenu<Wry>,
    MacosMenuItems,
);

#[cfg(target_os = "macos")]
fn build_macos_menu(
    app: &AppHandle,
    labels: &MacosMenuLabels,
    state: &NativeMenuState,
) -> tauri::Result<MacosMenuBuild> {
    let about = MenuItem::with_id(app, MENU_APP_ABOUT_ID, &labels.about, true, None::<&str>)?;
    let check_for_updates = MenuItem::with_id(
        app,
        MENU_APP_CHECK_FOR_UPDATES_ID,
        &labels.check_for_updates,
        true,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(
        app,
        MENU_APP_SETTINGS_ID,
        &labels.settings,
        true,
        Some("CmdOrCtrl+,"),
    )?;
    let app_submenu = SubmenuBuilder::new(app, "VRCS")
        .item(&about)
        .item(&check_for_updates)
        .separator()
        .item(&settings)
        .separator()
        .item(&PredefinedMenuItem::services(app, Some(&labels.services))?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some(&labels.hide))?)
        .item(&PredefinedMenuItem::hide_others(
            app,
            Some(&labels.hide_others),
        )?)
        .item(&PredefinedMenuItem::show_all(app, Some(&labels.show_all))?)
        .separator()
        .item(&PredefinedMenuItem::quit(app, Some(&labels.quit))?)
        .build()?;

    let new_conversation = MenuItem::with_id(
        app,
        MENU_FILE_NEW_CONVERSATION_ID,
        &labels.new_conversation,
        false,
        Some("CmdOrCtrl+N"),
    )?;
    let capture = MenuItem::with_id(
        app,
        MENU_FILE_CAPTURE_ID,
        capture_label(
            &labels.start_capture,
            &labels.stop_capture,
            state.capture_running,
        ),
        false,
        Some("CmdOrCtrl+Shift+R"),
    )?;
    let desktop_ocr = MenuItem::with_id(
        app,
        MENU_FILE_DESKTOP_OCR_ID,
        &labels.desktop_ocr,
        false,
        None::<&str>,
    )?;
    let desktop_vision = MenuItem::with_id(
        app,
        MENU_FILE_DESKTOP_VISION_ID,
        &labels.desktop_vision,
        false,
        None::<&str>,
    )?;
    let export_error_report = MenuItem::with_id(
        app,
        MENU_FILE_EXPORT_ERROR_REPORT_ID,
        &labels.export_error_report,
        true,
        None::<&str>,
    )?;
    let open_log_directory = MenuItem::with_id(
        app,
        MENU_FILE_OPEN_LOG_DIRECTORY_ID,
        &labels.open_log_directory,
        true,
        None::<&str>,
    )?;
    let file_submenu = SubmenuBuilder::new(app, &labels.file)
        .item(&new_conversation)
        .separator()
        .item(&capture)
        .item(&desktop_ocr)
        .item(&desktop_vision)
        .separator()
        .item(&export_error_report)
        .item(&open_log_directory)
        .separator()
        .item(&PredefinedMenuItem::close_window(
            app,
            Some(&labels.close_window),
        )?)
        .build()?;

    let find = MenuItem::with_id(
        app,
        MENU_EDIT_FIND_ID,
        &labels.find,
        false,
        Some("CmdOrCtrl+F"),
    )?;
    let global_search = MenuItem::with_id(
        app,
        MENU_EDIT_GLOBAL_SEARCH_ID,
        &labels.global_search,
        false,
        Some("CmdOrCtrl+K"),
    )?;
    let edit_submenu = SubmenuBuilder::new(app, &labels.edit)
        .item(&PredefinedMenuItem::undo(app, Some(&labels.undo))?)
        .item(&PredefinedMenuItem::redo(app, Some(&labels.redo))?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some(&labels.cut))?)
        .item(&PredefinedMenuItem::copy(app, Some(&labels.copy))?)
        .item(&PredefinedMenuItem::paste(app, Some(&labels.paste))?)
        .item(&PredefinedMenuItem::select_all(
            app,
            Some(&labels.select_all),
        )?)
        .separator()
        .item(&find)
        .item(&global_search)
        .build()?;

    let live = MenuItem::with_id(
        app,
        MENU_VIEW_LIVE_ID,
        &labels.live,
        false,
        Some("CmdOrCtrl+1"),
    )?;
    let learning = MenuItem::with_id(
        app,
        MENU_VIEW_LEARNING_ID,
        &labels.learning,
        false,
        Some("CmdOrCtrl+2"),
    )?;
    let automation = MenuItem::with_id(
        app,
        MENU_VIEW_AUTOMATION_ID,
        &labels.automation,
        false,
        Some("CmdOrCtrl+3"),
    )?;
    let toggle_sidebar = CheckMenuItem::with_id(
        app,
        MENU_VIEW_TOGGLE_SIDEBAR_ID,
        &labels.toggle_sidebar,
        false,
        false,
        Some("CmdOrCtrl+Alt+S"),
    )?;
    let toggle_chatbox = CheckMenuItem::with_id(
        app,
        MENU_VIEW_TOGGLE_CHATBOX_ID,
        &labels.toggle_chatbox,
        false,
        false,
        Some("CmdOrCtrl+Shift+C"),
    )?;
    let compact_mode = CheckMenuItem::with_id(
        app,
        MENU_VIEW_COMPACT_MODE_ID,
        &labels.compact_mode,
        false,
        false,
        Some("CmdOrCtrl+Shift+M"),
    )?;
    let zoom_in = MenuItem::with_id(
        app,
        MENU_VIEW_ZOOM_IN_ID,
        &labels.zoom_in,
        false,
        Some("CmdOrCtrl+="),
    )?;
    let zoom_out = MenuItem::with_id(
        app,
        MENU_VIEW_ZOOM_OUT_ID,
        &labels.zoom_out,
        false,
        Some("CmdOrCtrl+-"),
    )?;
    let zoom_reset = MenuItem::with_id(
        app,
        MENU_VIEW_ZOOM_RESET_ID,
        &labels.zoom_reset,
        false,
        Some("CmdOrCtrl+0"),
    )?;
    let view_submenu = SubmenuBuilder::new(app, &labels.view)
        .item(&live)
        .item(&learning)
        .item(&automation)
        .separator()
        .item(&toggle_sidebar)
        .item(&toggle_chatbox)
        .item(&compact_mode)
        .separator()
        .item(&zoom_in)
        .item(&zoom_out)
        .item(&zoom_reset)
        .build()?;

    let show_main_window = MenuItem::with_id(
        app,
        MENU_WINDOW_SHOW_MAIN_WINDOW_ID,
        &labels.show_main_window,
        true,
        None::<&str>,
    )?;
    let window_submenu = SubmenuBuilder::new(app, &labels.window)
        .item(&PredefinedMenuItem::minimize(app, Some(&labels.minimize))?)
        .item(&PredefinedMenuItem::zoom(app, Some(&labels.zoom))?)
        .separator()
        .item(&show_main_window)
        .item(&PredefinedMenuItem::bring_all_to_front(
            app,
            Some(&labels.bring_all_to_front),
        )?)
        .build()?;

    let github = MenuItem::with_id(app, MENU_HELP_GITHUB_ID, &labels.github, true, None::<&str>)?;
    let discord = MenuItem::with_id(
        app,
        MENU_HELP_DISCORD_ID,
        &labels.discord,
        true,
        None::<&str>,
    )?;
    let qq = MenuItem::with_id(app, MENU_HELP_QQ_ID, &labels.qq, true, None::<&str>)?;
    let vrchat = MenuItem::with_id(app, MENU_HELP_VRCHAT_ID, &labels.vrchat, true, None::<&str>)?;
    let restart_onboarding = MenuItem::with_id(
        app,
        MENU_HELP_RESTART_ONBOARDING_ID,
        &labels.restart_onboarding,
        false,
        None::<&str>,
    )?;
    let help_submenu = SubmenuBuilder::new(app, &labels.help)
        .item(&github)
        .item(&discord)
        .item(&qq)
        .item(&vrchat)
        .separator()
        .item(&restart_onboarding)
        .build()?;

    let menu = MenuBuilder::new(app)
        .items(&[
            &app_submenu,
            &file_submenu,
            &edit_submenu,
            &view_submenu,
            &window_submenu,
            &help_submenu,
        ])
        .build()?;

    let items = MacosMenuItems {
        about,
        check_for_updates,
        settings,
        new_conversation,
        capture,
        desktop_ocr,
        desktop_vision,
        find,
        global_search,
        live,
        learning,
        automation,
        toggle_sidebar,
        toggle_chatbox,
        compact_mode,
        zoom_in,
        zoom_out,
        zoom_reset,
        restart_onboarding,
    };
    Ok((menu, window_submenu, help_submenu, items))
}

#[cfg(target_os = "macos")]
pub(crate) fn install_macos_menu(app: &AppHandle) -> tauri::Result<()> {
    let (labels, state) = {
        let manager = app.state::<NativeMenuManager>();
        let inner = lock_inner(&manager);
        (inner.menu_labels.clone(), inner.state.clone())
    };
    let (menu, window_submenu, help_submenu, items) = build_macos_menu(app, &labels, &state)?;
    if let Err(error) = apply_macos_state(&items, &labels, &state) {
        tracing::warn!(%error, "Failed to apply initial macOS menu state");
    }
    app.set_menu(menu)?;
    window_submenu.set_as_windows_menu_for_nsapp()?;
    help_submenu.set_as_help_menu_for_nsapp()?;
    lock_inner(&app.state::<NativeMenuManager>()).macos_items = Some(items);
    Ok(())
}

pub(crate) fn handle_tray_menu_event(app: &AppHandle, id: &str) {
    if !id.starts_with("tray.") {
        return;
    }
    match id {
        TRAY_SHOW_ID => crate::show_main_window(app),
        TRAY_CAPTURE_ID => {
            let _ = app.emit_to("main", NATIVE_MENU_ACTION_EVENT, "toggle_capture");
        }
        TRAY_COMPACT_ID => {
            let _ = app.emit_to("main", NATIVE_MENU_ACTION_EVENT, "toggle_compact");
        }
        TRAY_SETTINGS_ID => {
            crate::show_main_window(app);
            let _ = app.emit_to("main", NATIVE_MENU_ACTION_EVENT, "settings");
        }
        TRAY_QUIT_ID => app.exit(0),
        _ => {}
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn handle_app_menu_event(app: &AppHandle, id: &str) {
    if !id.starts_with("menu.") {
        return;
    }
    if app
        .state::<crate::desktop_capture::ShortcutRecording>()
        .is_active()
    {
        return;
    }
    match id {
        MENU_FILE_OPEN_LOG_DIRECTORY_ID => {
            if let Err(error) = crate::diagnostics::open_log_directory_for_app(app) {
                tracing::warn!(%error, "Failed to open log directory from menu");
            }
        }
        MENU_FILE_DESKTOP_OCR_ID => {
            if let Err(error) = app.state::<crate::desktop_ocr::Manager>().scan() {
                tracing::warn!(%error, "Failed to trigger Desktop OCR from menu");
            }
        }
        MENU_FILE_DESKTOP_VISION_ID => {
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = app_handle
                    .state::<crate::desktop_vision::Manager>()
                    .open()
                    .await
                {
                    tracing::warn!(%error, "Failed to open Visual Q&A from menu");
                }
            });
        }
        MENU_WINDOW_SHOW_MAIN_WINDOW_ID => crate::show_main_window(app),
        MENU_HELP_GITHUB_ID => {
            let _ = crate::external_commands::open_project_link("github".into());
        }
        MENU_HELP_DISCORD_ID => {
            let _ = crate::external_commands::open_project_link("discord".into());
        }
        MENU_HELP_QQ_ID => {
            let _ = crate::external_commands::open_project_link("qq".into());
        }
        MENU_HELP_VRCHAT_ID => {
            let _ = crate::external_commands::open_project_link("vrchat".into());
        }
        MENU_FILE_CAPTURE_ID => {
            let _ = app.emit_to("main", NATIVE_MENU_ACTION_EVENT, "toggle_capture");
        }
        MENU_VIEW_COMPACT_MODE_ID => {
            let _ = app.emit_to("main", NATIVE_MENU_ACTION_EVENT, "toggle_compact");
        }
        _ => {
            let action = match id {
                MENU_APP_ABOUT_ID => "about",
                MENU_APP_CHECK_FOR_UPDATES_ID => "check_for_updates",
                MENU_APP_SETTINGS_ID => "settings",
                MENU_FILE_NEW_CONVERSATION_ID => "new_conversation",
                MENU_FILE_EXPORT_ERROR_REPORT_ID => "export_error_report",
                MENU_EDIT_FIND_ID => "find",
                MENU_EDIT_GLOBAL_SEARCH_ID => "global_search",
                MENU_VIEW_LIVE_ID => "page_live",
                MENU_VIEW_LEARNING_ID => "page_learning",
                MENU_VIEW_AUTOMATION_ID => "page_automation",
                MENU_VIEW_TOGGLE_SIDEBAR_ID => "toggle_sidebar",
                MENU_VIEW_TOGGLE_CHATBOX_ID => "toggle_chatbox",
                MENU_VIEW_ZOOM_IN_ID => "zoom_in",
                MENU_VIEW_ZOOM_OUT_ID => "zoom_out",
                MENU_VIEW_ZOOM_RESET_ID => "zoom_reset",
                MENU_HELP_RESTART_ONBOARDING_ID => "restart_onboarding",
                _ => return,
            };
            crate::show_main_window(app);
            let _ = app.emit_to("main", NATIVE_MENU_ACTION_EVENT, action);
        }
    }
}

#[tauri::command]
pub(crate) fn update_native_labels(
    app: AppHandle,
    labels: NativeLabels,
    manager: State<'_, NativeMenuManager>,
) -> Result<(), String> {
    let (tray_items, tray_labels, state) = {
        let mut inner = lock_inner(&manager);
        inner.tray_labels = labels.tray;
        #[cfg(target_os = "macos")]
        if let Some(menu_labels) = labels.menu {
            inner.menu_labels = menu_labels;
        }
        (
            inner.tray_items.clone(),
            inner.tray_labels.clone(),
            inner.state.clone(),
        )
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (&app, labels.menu);
    if let Some(items) = tray_items.as_ref() {
        apply_tray_state(items, &tray_labels, &state)?;
    }
    #[cfg(target_os = "macos")]
    install_macos_menu(&app).map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub(crate) fn update_native_menu_state(
    state: NativeMenuState,
    manager: State<'_, NativeMenuManager>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let (tray_items, tray_labels, macos_items, menu_labels, next_state) = {
        let mut inner = lock_inner(&manager);
        inner.state = state;
        (
            inner.tray_items.clone(),
            inner.tray_labels.clone(),
            inner.macos_items.clone(),
            inner.menu_labels.clone(),
            inner.state.clone(),
        )
    };
    #[cfg(not(target_os = "macos"))]
    let (tray_items, tray_labels, next_state) = {
        let mut inner = lock_inner(&manager);
        inner.state = state;
        (
            inner.tray_items.clone(),
            inner.tray_labels.clone(),
            inner.state.clone(),
        )
    };
    if let Some(items) = tray_items.as_ref() {
        apply_tray_state(items, &tray_labels, &next_state)?;
    }
    #[cfg(target_os = "macos")]
    if let Some(items) = macos_items.as_ref() {
        apply_macos_state(items, &menu_labels, &next_state)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn default_labels_use_vrcs_brand_name() {
        let tray = TrayLabels::default();
        for text in [
            &tray.show,
            &tray.start_capture,
            &tray.stop_capture,
            &tray.enter_compact,
            &tray.exit_compact,
            &tray.settings,
            &tray.quit,
        ] {
            assert!(
                !text.contains("vrcs-desktop"),
                "unexpected crate name in {text}"
            );
        }
        assert!(tray.show.contains("VRCS"));
        assert!(tray.quit.contains("VRCS"));

        let menu = MacosMenuLabels::default();
        for text in [&menu.about, &menu.hide, &menu.quit] {
            assert!(text.contains("VRCS"), "expected VRCS in {text}");
            assert!(
                !text.contains("vrcs-desktop"),
                "unexpected crate name in {text}"
            );
        }
    }

    #[test]
    fn menu_ids_are_namespaced_and_unique() {
        let tray_ids = [
            TRAY_SHOW_ID,
            TRAY_CAPTURE_ID,
            TRAY_COMPACT_ID,
            TRAY_SETTINGS_ID,
            TRAY_QUIT_ID,
        ];
        let menu_ids = [
            MENU_APP_ABOUT_ID,
            MENU_APP_CHECK_FOR_UPDATES_ID,
            MENU_APP_SETTINGS_ID,
            MENU_FILE_NEW_CONVERSATION_ID,
            MENU_FILE_CAPTURE_ID,
            MENU_FILE_DESKTOP_OCR_ID,
            MENU_FILE_DESKTOP_VISION_ID,
            MENU_FILE_EXPORT_ERROR_REPORT_ID,
            MENU_FILE_OPEN_LOG_DIRECTORY_ID,
            MENU_EDIT_FIND_ID,
            MENU_EDIT_GLOBAL_SEARCH_ID,
            MENU_VIEW_LIVE_ID,
            MENU_VIEW_LEARNING_ID,
            MENU_VIEW_AUTOMATION_ID,
            MENU_VIEW_TOGGLE_SIDEBAR_ID,
            MENU_VIEW_TOGGLE_CHATBOX_ID,
            MENU_VIEW_COMPACT_MODE_ID,
            MENU_VIEW_ZOOM_IN_ID,
            MENU_VIEW_ZOOM_OUT_ID,
            MENU_VIEW_ZOOM_RESET_ID,
            MENU_WINDOW_SHOW_MAIN_WINDOW_ID,
            MENU_HELP_GITHUB_ID,
            MENU_HELP_DISCORD_ID,
            MENU_HELP_QQ_ID,
            MENU_HELP_VRCHAT_ID,
            MENU_HELP_RESTART_ONBOARDING_ID,
        ];
        let mut seen = HashSet::new();
        for id in tray_ids {
            assert!(id.starts_with("tray."), "invalid tray id {id}");
            assert!(seen.insert(id), "duplicate id {id}");
        }
        for id in menu_ids {
            assert!(id.starts_with("menu."), "invalid menu id {id}");
            assert!(seen.insert(id), "duplicate id {id}");
        }
    }
}
