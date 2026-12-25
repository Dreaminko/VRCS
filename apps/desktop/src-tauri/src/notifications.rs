use std::path::PathBuf;

use serde::Deserialize;
use tauri::Manager;

#[cfg(any(windows, target_os = "linux"))]
const APP_USER_MODEL_ID: &str = "app.vrcs.desktop";
const APP_DISPLAY_NAME: &str = "VRCS";
const MAX_TITLE_CHARS: usize = 160;
const MAX_BODY_CHARS: usize = 500;
const NOTIFICATION_ICON_BYTES: &[u8] = include_bytes!("../icons/icon.png");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NotificationTone {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SystemNotificationRequest {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub tone: NotificationTone,
    #[serde(default)]
    pub silent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SanitizedNotification {
    title: String,
    body: String,
    tone: NotificationTone,
    silent: bool,
}

fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect()
}

fn sanitize_multiline(raw: &str, max_chars: usize) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .map(|ch| if ch == '\t' { ' ' } else { ch })
        .collect();
    cleaned.trim().chars().take(max_chars).collect()
}

fn sanitize_request(request: &SystemNotificationRequest) -> Result<SanitizedNotification, String> {
    let mut title = sanitize_single_line(&request.title, MAX_TITLE_CHARS);
    let body = sanitize_multiline(&request.body, MAX_BODY_CHARS);
    if title.is_empty() && body.is_empty() {
        return Err("Notification title and body cannot both be empty".into());
    }
    if title.is_empty() {
        title = APP_DISPLAY_NAME.to_owned();
    }
    Ok(SanitizedNotification {
        title,
        body,
        tone: request.tone,
        silent: request.silent,
    })
}

fn ensure_notification_icon_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    let base_dir = app.path().local_data_dir().ok()?.join(".vrcs");
    if std::fs::create_dir_all(&base_dir).is_err() {
        return None;
    }
    let icon_path = base_dir.join("vrcs-notification-icon.png");
    let needs_write = match std::fs::metadata(&icon_path) {
        Ok(meta) => meta.len() != NOTIFICATION_ICON_BYTES.len() as u64,
        Err(_) => true,
    };
    if needs_write && let Err(error) = std::fs::write(&icon_path, NOTIFICATION_ICON_BYTES) {
        tracing::warn!(%error, "Failed to write cached notification icon");
        return None;
    }
    Some(icon_path)
}

#[cfg(any(windows, test))]
fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(any(windows, test))]
fn build_windows_toast_xml(notification: &SanitizedNotification) -> String {
    let title = xml_escape(&notification.title);
    let body_node = if notification.body.is_empty() {
        String::new()
    } else {
        format!("<text>{}</text>", xml_escape(&notification.body))
    };
    let audio_node = if notification.silent {
        r#"<audio silent="true"/>"#
    } else {
        ""
    };
    format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{title}</text>{body_node}</binding></visual>{audio_node}</toast>"#
    )
}

pub(crate) fn init(app: &tauri::AppHandle) {
    #[cfg(windows)]
    windows_impl::init(app);
    #[cfg(not(windows))]
    let _ = app;
}

#[tauri::command]
pub(crate) async fn send_system_notification(
    app: tauri::AppHandle,
    request: SystemNotificationRequest,
) -> Result<(), String> {
    let sanitized = sanitize_request(&request)?;
    let icon_path = ensure_notification_icon_path(&app);

    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            windows_impl::send(&sanitized, icon_path.as_deref())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    #[cfg(target_os = "macos")]
    {
        let _ = icon_path;
        tauri::async_runtime::spawn_blocking(move || macos_impl::send(&sanitized))
            .await
            .map_err(|error| error.to_string())?
    }

    #[cfg(target_os = "linux")]
    {
        linux_impl::send(&sanitized, icon_path.as_deref()).await
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (sanitized, icon_path);
        Err("System notifications are not supported on this platform".into())
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::path::Path;

    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows::core::{HSTRING, PCWSTR};

    use super::{
        APP_DISPLAY_NAME, APP_USER_MODEL_ID, SanitizedNotification, build_windows_toast_xml,
        ensure_notification_icon_path,
    };

    struct WinRtInitGuard {
        should_uninit: bool,
    }

    impl WinRtInitGuard {
        fn enter() -> Result<Self, String> {
            let hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            match hr {
                Ok(()) => Ok(Self {
                    should_uninit: true,
                }),
                Err(err) if err.code() == S_OK || err.code() == S_FALSE => Ok(Self {
                    should_uninit: true,
                }),
                Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self {
                    should_uninit: false,
                }),
                Err(err) => Err(format!("Failed to initialize Windows Runtime: {err}")),
            }
        }
    }

    impl Drop for WinRtInitGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe { RoUninitialize() };
            }
        }
    }

    fn to_wide_null(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set_reg_sz(key: HKEY, name: &str, value: &str) {
        let wide_name = to_wide_null(name);
        let wide_value = to_wide_null(value);
        let byte_len = wide_value.len() * std::mem::size_of::<u16>();
        let bytes =
            unsafe { std::slice::from_raw_parts(wide_value.as_ptr().cast::<u8>(), byte_len) };
        let _ = unsafe {
            RegSetValueExW(
                key,
                PCWSTR(wide_name.as_ptr()),
                Some(0),
                REG_SZ,
                Some(bytes),
            )
        };
    }

    fn register_aumid(icon_path: Option<&Path>) {
        let subkey = to_wide_null(&format!(
            r"Software\Classes\AppUserModelId\{APP_USER_MODEL_ID}"
        ));
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if status.is_err() {
            tracing::warn!(?status, "Failed to register notification AppUserModelId");
            return;
        }
        set_reg_sz(hkey, "DisplayName", APP_DISPLAY_NAME);
        if let Some(path) = icon_path
            && let Some(path_str) = path.to_str()
        {
            set_reg_sz(hkey, "IconUri", path_str);
        }
        let _ = unsafe { RegCloseKey(hkey) };
    }

    pub(super) fn init(app: &tauri::AppHandle) {
        let aumid_wide = to_wide_null(APP_USER_MODEL_ID);
        if let Err(error) =
            unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(aumid_wide.as_ptr())) }
        {
            tracing::warn!(%error, "Failed to set explicit AppUserModelId");
        }
        let icon_path = ensure_notification_icon_path(app);
        register_aumid(icon_path.as_deref());
    }

    pub(super) fn send(
        notification: &SanitizedNotification,
        icon_path: Option<&Path>,
    ) -> Result<(), String> {
        register_aumid(icon_path);
        let _rt = WinRtInitGuard::enter()?;
        let xml_str = build_windows_toast_xml(notification);
        let doc = XmlDocument::new().map_err(|err| format!("Failed to create toast XML: {err}"))?;
        doc.LoadXml(&HSTRING::from(xml_str))
            .map_err(|err| format!("Failed to parse toast XML: {err}"))?;
        let toast = ToastNotification::CreateToastNotification(&doc)
            .map_err(|err| format!("Failed to create toast notification: {err}"))?;
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))
                .map_err(|err| format!("Failed to create Windows toast notifier: {err}"))?;
        notifier
            .Show(&toast)
            .map_err(|err| format!("Failed to show Windows toast notification: {err}"))?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use std::process::Command;

    use super::SanitizedNotification;

    pub(super) fn send(notification: &SanitizedNotification) -> Result<(), String> {
        let script = if notification.silent {
            "on run argv\n  display notification (item 2 of argv) with title (item 1 of argv)\nend run"
        } else {
            "on run argv\n  display notification (item 2 of argv) with title (item 1 of argv) sound name \"default\"\nend run"
        };
        let status = Command::new("osascript")
            .arg("-e")
            .arg(script)
            .arg("--")
            .arg(&notification.title)
            .arg(&notification.body)
            .status()
            .map_err(|err| format!("Failed to launch osascript: {err}"))?;
        if !status.success() {
            return Err(format!(
                "macOS notification failed with exit code {:?}",
                status.code()
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use std::collections::HashMap;
    use std::path::Path;

    use ashpd::zbus::Variant;

    use super::{APP_DISPLAY_NAME, APP_USER_MODEL_ID, NotificationTone, SanitizedNotification};

    pub(super) async fn send(
        notification: &SanitizedNotification,
        icon_path: Option<&Path>,
    ) -> Result<(), String> {
        let connection = ashpd::zbus::Connection::session()
            .await
            .map_err(|err| format!("Failed to connect to D-Bus session bus: {err}"))?;
        let proxy = ashpd::zbus::Proxy::new(
            &connection,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await
        .map_err(|err| format!("Failed to open desktop notifications proxy: {err}"))?;

        let app_icon = icon_path
            .and_then(|path| path.to_str())
            .unwrap_or(APP_USER_MODEL_ID);
        let actions: Vec<&str> = Vec::new();
        let mut hints: HashMap<&str, Variant<'_>> = HashMap::new();
        let urgency: u8 = match notification.tone {
            NotificationTone::Warning | NotificationTone::Error => 2,
            NotificationTone::Info | NotificationTone::Success => 1,
        };
        hints.insert("urgency", Variant::U8(urgency));
        hints.insert("desktop-entry", Variant::from(APP_USER_MODEL_ID));
        if notification.silent {
            hints.insert("suppress-sound", Variant::Bool(true));
        }

        let _id: u32 = proxy
            .call(
                "Notify",
                &(
                    APP_DISPLAY_NAME,
                    0u32,
                    app_icon,
                    notification.title.as_str(),
                    notification.body.as_str(),
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .await
            .map_err(|err| format!("Failed to send Linux notification: {err}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        APP_DISPLAY_NAME, NotificationTone, SystemNotificationRequest, build_windows_toast_xml,
        sanitize_request, xml_escape,
    };

    #[test]
    fn sanitizes_title_and_body_and_falls_back_title() {
        let req = SystemNotificationRequest {
            title: "  \n\t ".into(),
            body: "Entered JP World\x07\nSwitched to Japanese".into(),
            tone: NotificationTone::Success,
            silent: false,
        };
        let sanitized = sanitize_request(&req).unwrap();
        assert_eq!(sanitized.title, APP_DISPLAY_NAME);
        assert_eq!(sanitized.body, "Entered JP World\nSwitched to Japanese");
        assert!(!sanitized.silent);
    }

    #[test]
    fn rejects_completely_empty_notifications() {
        let req = SystemNotificationRequest {
            title: "   ".into(),
            body: "\r\n  ".into(),
            tone: NotificationTone::Info,
            silent: false,
        };
        assert!(sanitize_request(&req).is_err());
    }

    #[test]
    fn escapes_xml_and_marks_silent_audio() {
        assert_eq!(
            xml_escape(r#"A & B <tag> "q" 's'"#),
            "A &amp; B &lt;tag&gt; &quot;q&quot; &apos;s&apos;"
        );
        let req = SystemNotificationRequest {
            title: "Rule <JP> & Co".into(),
            body: "World \"Test\"".into(),
            tone: NotificationTone::Info,
            silent: true,
        };
        let xml = build_windows_toast_xml(&sanitize_request(&req).unwrap());
        assert!(xml.contains("<text>Rule &lt;JP&gt; &amp; Co</text>"));
        assert!(xml.contains("<text>World &quot;Test&quot;</text>"));
        assert!(xml.contains(r#"<audio silent="true"/>"#));
    }
}
