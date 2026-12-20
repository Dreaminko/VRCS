use std::backtrace::Backtrace;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use uuid::Uuid;

const MAX_ERROR_TEXT: usize = 4_000;
const MAX_STACK_TEXT: usize = 16_000;
const MAX_EXPORTED_LOG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct DiagnosticState {
    log_dir: PathBuf,
    session_id: String,
    latest_report_id: Arc<Mutex<Option<String>>>,
}

impl DiagnosticState {
    pub(crate) fn new(log_dir: PathBuf) -> Self {
        Self {
            log_dir,
            session_id: Uuid::new_v4().simple().to_string(),
            latest_report_id: Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) fn session_id(&self) -> &str {
        &self.session_id
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiagnosticStatus {
    log_directory: String,
    session_id: String,
    latest_report_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FrontendErrorReport {
    kind: String,
    operation: String,
    message: String,
    stack: Option<String>,
    component_stack: Option<String>,
}

pub(crate) fn desktop_log_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        vrcs_core::macos_log_directory()
    }
    #[cfg(target_os = "linux")]
    {
        vrcs_core::linux_log_directory()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("VRCS"))
        .join(".vrcs")
        .join("logs")
}

fn report_id() -> String {
    Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn clean_identifier(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "unknown".into()
    } else {
        cleaned
    }
}

static REDACTED_SECRETS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

pub(crate) fn register_redacted_secret(secret: &str) {
    if secret.is_empty() {
        return;
    }
    let secrets = REDACTED_SECRETS.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = secrets.lock().unwrap_or_else(|error| error.into_inner());
    if !guard.iter().any(|existing| existing == secret) {
        guard.push(secret.to_owned());
    }
}

fn redaction_prefixes() -> &'static [(String, &'static str)] {
    static PREFIXES: OnceLock<Vec<(String, &'static str)>> = OnceLock::new();
    PREFIXES.get_or_init(|| {
        let mut prefixes = Vec::new();
        for (variable, replacement) in [
            ("LOCALAPPDATA", "%LOCALAPPDATA%"),
            ("APPDATA", "%APPDATA%"),
            ("USERPROFILE", "%USERPROFILE%"),
            ("XDG_DATA_HOME", "$XDG_DATA_HOME"),
            ("XDG_STATE_HOME", "$XDG_STATE_HOME"),
            ("HOME", "$HOME"),
        ] {
            if let Ok(prefix) = std::env::var(variable)
                && !prefix.is_empty()
            {
                if prefix.contains('\\') {
                    prefixes.push((prefix.replace('\\', "/"), replacement));
                }
                prefixes.push((prefix, replacement));
            }
        }
        prefixes.sort_by_key(|left| std::cmp::Reverse(left.0.len()));
        prefixes
    })
}

#[cfg(windows)]
fn replace_path_prefix(text: &str, prefix: &str, replacement: &str) -> String {
    if prefix.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut idx = 0;
    while idx < text.len() {
        if let Some(candidate) = text.get(idx..idx + prefix.len())
            && candidate.eq_ignore_ascii_case(prefix)
        {
            out.push_str(replacement);
            idx += prefix.len();
            continue;
        }
        let ch = text[idx..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        idx += ch.len_utf8();
    }
    out
}

#[cfg(not(windows))]
fn replace_path_prefix(text: &str, prefix: &str, replacement: &str) -> String {
    text.replace(prefix, replacement)
}

fn contains_sensitive_text(value: &str) -> bool {
    if let Some(secrets) = REDACTED_SECRETS.get() {
        let guard = secrets.lock().unwrap_or_else(|error| error.into_inner());
        if guard.iter().any(|secret| value.contains(secret.as_str())) {
            return true;
        }
    }
    let lower = value.to_ascii_lowercase();
    [
        "authorization",
        "bearer ",
        "api_key",
        "api key",
        "apikey",
        "x-api-key",
        "x-goog-api-key",
        "x-vrcs-token",
        "session_token",
        "access_token",
        "refresh_token",
        "client_secret",
        "secret=",
        "secret:",
        "password=",
        "password:",
        "cookie=",
        "cookie:",
        "key=",
        "token=",
        "sk-proj-",
        "sk-ant-",
        "aizasy",
        "ghp_",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn clean_log_text(value: &str, max_chars: usize) -> String {
    if contains_sensitive_text(value) {
        return "[redacted potentially sensitive text]".into();
    }

    let mut cleaned = value
        .replace('\r', "")
        .replace('\n', " | ")
        .replace('\t', " ");
    for (prefix, replacement) in redaction_prefixes() {
        cleaned = replace_path_prefix(&cleaned, prefix.as_str(), replacement);
    }

    let mut chars = cleaned.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

fn remember_report(state: &DiagnosticState, report_id: &str) {
    if let Ok(mut latest) = state.latest_report_id.lock() {
        *latest = Some(report_id.to_string());
    }
}

pub(crate) fn record_error(
    state: &DiagnosticState,
    component: &str,
    operation: &str,
    code: &str,
    error: &str,
    stack: Option<&str>,
) -> String {
    let report_id = report_id();
    remember_report(state, &report_id);
    let operation = clean_identifier(operation);
    let code = clean_identifier(code);
    let error = clean_log_text(error, MAX_ERROR_TEXT);
    let stack = stack.map(|value| clean_log_text(value, MAX_STACK_TEXT));
    tracing::error!(
        session_id = %state.session_id,
        report_id = %report_id,
        component,
        operation = %operation,
        code = %code,
        error = %error,
        stack = stack.as_deref().unwrap_or(""),
        "application error reported"
    );
    report_id
}

pub(crate) fn install_panic_hook(state: DiagnosticState) {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".into());
        let backtrace = Backtrace::force_capture().to_string();
        record_error(
            &state,
            "desktop",
            "panic",
            "desktop.panic",
            &format!("{message} at {location}"),
            Some(&backtrace),
        );
        original_hook(info);
    }));
}

#[tauri::command]
pub(crate) fn diagnostic_status(
    state: State<'_, DiagnosticState>,
) -> Result<DiagnosticStatus, String> {
    let latest_report_id = state
        .latest_report_id
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    Ok(DiagnosticStatus {
        log_directory: state.log_dir.display().to_string(),
        session_id: state.session_id.clone(),
        latest_report_id,
    })
}

#[tauri::command]
pub(crate) fn report_frontend_error(
    report: FrontendErrorReport,
    state: State<'_, DiagnosticState>,
) -> String {
    let kind = clean_identifier(&report.kind);
    let stack = [report.stack.as_deref(), report.component_stack.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | component stack: ");
    record_error(
        state.inner(),
        "frontend",
        &report.operation,
        &format!("frontend.{kind}"),
        &report.message,
        (!stack.is_empty()).then_some(stack.as_str()),
    )
}

fn open_directory(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|error| error.to_string())?;
    crate::open_external(path.as_os_str())
        .map_err(|error| format!("Failed to open log directory: {error}"))
}

#[cfg(target_os = "macos")]
pub(crate) fn open_log_directory_for_app(app: &AppHandle) -> Result<(), String> {
    use tauri::Manager as _;
    open_directory(&app.state::<DiagnosticState>().log_dir)
}

#[tauri::command]
pub(crate) fn open_log_directory(state: State<'_, DiagnosticState>) -> Result<(), String> {
    open_directory(&state.log_dir)
}

fn recent_log_files(log_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match std::fs::read_dir(log_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut files = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    (name.starts_with("errorlog.") || name.starts_with("vrcs-core."))
                        && name.ends_with(".log")
                })
        })
        .collect::<Vec<_>>();
    files.sort_by_key(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.split_once('.'))
            .map(|(_, suffix)| suffix.to_string())
            .unwrap_or_default()
    });
    if files.len() > 3 {
        files.drain(..files.len() - 3);
    }
    files.reverse();
    Ok(files)
}

#[tauri::command]
pub(crate) async fn export_error_report(
    app: AppHandle,
    window: tauri::WebviewWindow,
    default_name: String,
    state: State<'_, DiagnosticState>,
) -> Result<bool, String> {
    let file_name = crate::sanitize_default_filename(&default_name, "VRCS-error-report.txt");
    let log_dir = state.log_dir.clone();
    let session_id = state.session_id.clone();
    let version = app.package_info().version.to_string();
    let latest_report_id = state
        .latest_report_id
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
        .unwrap_or_else(|| "none".into());
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt as _;
        let Some(selected) = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name(&file_name)
            .add_filter("Text", &["txt"])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        let files = recent_log_files(&log_dir)?;
        let generated_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_secs();
        let mut output = format!(
            "VRCS error report\nGenerated: {generated_at}\nVersion: {version}\nSession: {session_id}\nLatest report: {latest_report_id}\n\nThis report was generated locally and is not uploaded automatically.\n",
        );
        let mut remaining = MAX_EXPORTED_LOG_BYTES;
        for log_path in files {
            if remaining == 0 {
                break;
            }
            let bytes = std::fs::read(&log_path).map_err(|error| error.to_string())?;
            let mut start = bytes.len().saturating_sub(remaining);
            if start > 0 {
                start = bytes[start..]
                    .iter()
                    .position(|&byte| byte == b'\n')
                    .map_or(bytes.len(), |offset| start + offset + 1);
            }
            let text = String::from_utf8_lossy(&bytes[start..]);
            output.push_str("\n\n===== ");
            output.push_str(
                log_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("errorlog"),
            );
            output.push_str(" =====\n");
            for line in text.lines() {
                output.push_str(&clean_log_text(line, MAX_STACK_TEXT));
                output.push('\n');
            }
            remaining = remaining.saturating_sub(bytes.len() - start);
        }
        std::fs::write(path, output).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{clean_identifier, clean_log_text, recent_log_files};

    #[test]
    fn diagnostic_text_is_bounded_and_sensitive_values_are_rejected() {
        assert_eq!(clean_identifier("react render/error"), "reactrendererror");
        assert_eq!(clean_log_text("abcdef", 3), "abc…");
        assert_eq!(
            clean_log_text("Authorization: Bearer secret", 100),
            "[redacted potentially sensitive text]"
        );
    }

    #[test]
    fn diagnostic_export_selects_the_three_newest_logs() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "vrcs-diagnostic-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        for name in [
            "errorlog.2026-01-01.log",
            "errorlog.2026-01-02.log",
            "vrcs-core.2026-01-03.log",
            "errorlog.2026-01-04.log",
            "unrelated.log",
        ] {
            std::fs::write(directory.join(name), name).unwrap();
        }

        let names = recent_log_files(&directory)
            .unwrap()
            .into_iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "errorlog.2026-01-04.log",
                "vrcs-core.2026-01-03.log",
                "errorlog.2026-01-02.log",
            ]
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_desktop_log_dir_uses_library_logs() {
        if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
            let expected = std::path::PathBuf::from(home).join("Library/Logs/VRCS");
            if expected.is_absolute() {
                assert_eq!(super::desktop_log_dir(), expected);
                return;
            }
        }
        assert!(super::desktop_log_dir().ends_with("VRCS/logs"));
    }
}
