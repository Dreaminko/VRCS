const VRCX_REPOSITORY_URL: &str = "https://github.com/Map1en/VRCX-0";

pub(crate) fn sanitize_default_filename(name: &str, fallback: &str) -> String {
    let candidate = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = candidate
        .chars()
        .filter(|ch| !ch.is_control())
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']);
    let trimmed: String = cleaned.chars().take(128).collect();
    let trimmed = trimmed.trim_end_matches(['.', ' ']).to_string();
    let stem = trimmed.split('.').next().unwrap_or("").trim_end();
    let reserved = matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else if reserved {
        format!("_{trimmed}")
    } else {
        trimmed
    }
}

fn conversation_export_spec(format: &str) -> Result<(&'static str, &'static str, &'static str), String> {
    match format {
        "txt" => Ok(("Text", "txt", "conversation.txt")),
        "json" => Ok(("JSON", "json", "conversation.json")),
        _ => Err("Unsupported conversation export format".into()),
    }
}

fn sanitize_export_filename(name: &str, ext: &str, fallback: &str) -> String {
    let suffix = format!(".{ext}");
    let stripped = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    let without_ext = if stripped.len() > suffix.len()
        && stripped[stripped.len() - suffix.len()..].eq_ignore_ascii_case(&suffix)
    {
        &stripped[..stripped.len() - suffix.len()]
    } else {
        stripped
    };
    let stem = sanitize_default_filename(without_ext, "");
    if stem.is_empty() {
        return fallback.to_string();
    }
    let max_stem_chars = 128usize.saturating_sub(suffix.len());
    let truncated: String = stem.chars().take(max_stem_chars).collect();
    let truncated = truncated.trim_end_matches(['.', ' ']);
    if truncated.is_empty() || truncated == "." || truncated == ".." {
        fallback.to_string()
    } else {
        format!("{truncated}{suffix}")
    }
}

#[tauri::command]
pub(crate) async fn write_conversation_export_file(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    default_name: String,
    format: String,
    contents: String,
) -> Result<bool, String> {
    let (filter_name, ext, fallback) = conversation_export_spec(&format)?;
    let file_name = sanitize_export_filename(&default_name, ext, fallback);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt as _;
        let Some(selected) = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name(&file_name)
            .add_filter(filter_name, &[ext])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        std::fs::write(path, contents.as_bytes()).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(crate) async fn write_glossary_file(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    default_name: String,
    contents: String,
) -> Result<bool, String> {
    let file_name = sanitize_default_filename(&default_name, "glossary.json");
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt as _;
        let Some(selected) = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_file_name(&file_name)
            .add_filter("JSON", &["json"])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        std::fs::write(path, contents.as_bytes()).map_err(|error| error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(crate) fn open_vrcx_repository() -> Result<(), String> {
    open_browser(VRCX_REPOSITORY_URL)
}

fn project_link(target: &str) -> Result<String, String> {
    if let Some(login) = target.strip_prefix("contributor:") {
        if !login.is_empty()
            && login.len() <= 39
            && login.starts_with(|c: char| c.is_ascii_alphanumeric())
            && login.ends_with(|c: char| c.is_ascii_alphanumeric())
            && login
                .bytes()
                .all(|character| character.is_ascii_alphanumeric() || character == b'-')
        {
            return Ok(format!("https://github.com/{login}"));
        }
        return Err("Invalid GitHub username".into());
    }
    if let Ok(url) = tauri::Url::parse(target)
        && url.scheme() == "https"
        && url.host_str().is_some()
    {
        return Ok(url.to_string());
    }
    let links: serde_json::Value =
        serde_json::from_str(include_str!("../../src/about/project-links.json"))
            .map_err(|error| error.to_string())?;
    links
        .get(target)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "Unknown project link".into())
}

#[tauri::command]
pub(crate) fn open_project_link(target: String) -> Result<(), String> {
    open_browser(&project_link(&target)?)
}

pub(crate) fn open_external(target: &std::ffi::OsStr) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");

    #[cfg(all(unix, not(target_os = "macos")))]
    if std::env::var_os("APPIMAGE").is_some() {
        command
            .env_remove("LD_LIBRARY_PATH")
            .env_remove("LD_PRELOAD");
    }

    let mut child = command
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn open_browser(url: &str) -> Result<(), String> {
    open_external(url.as_ref()).map_err(|error| format!("Failed to open browser: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{
        conversation_export_spec, project_link, sanitize_default_filename,
        sanitize_export_filename,
    };

    #[test]
    fn project_links_accept_known_destinations_and_github_users_only() {
        assert_eq!(
            project_link("vrchat").unwrap(),
            "https://vrc.group/VRCS.0627"
        );
        assert_eq!(
            project_link("contributor:Dreaminko").unwrap(),
            "https://github.com/Dreaminko"
        );
        assert_eq!(
            project_link("https://plamo.preferredai.jp/info/plamo-community-license-en").unwrap(),
            "https://plamo.preferredai.jp/info/plamo-community-license-en"
        );
        for target in [
            "http://example.com",
            "javascript:alert(1)",
            "file:///C:/Windows/win.ini",
            "contributor:",
            "contributor:../settings",
        ] {
            assert!(project_link(target).is_err(), "accepted {target}");
        }
    }

    #[test]
    fn sanitize_default_filename_strips_paths_and_controls() {
        assert_eq!(
            sanitize_default_filename("../nested/my report?.json", "fallback.json"),
            "my report_.json"
        );
        assert_eq!(
            sanitize_default_filename("...///\\", "fallback.json"),
            "fallback.json"
        );
        assert_eq!(sanitize_default_filename("COM1", "fallback.txt"), "_COM1");
    }

    #[test]
    fn conversation_export_filename_and_format_validation() {
        assert_eq!(
            conversation_export_spec("txt").unwrap(),
            ("Text", "txt", "conversation.txt")
        );
        assert_eq!(
            conversation_export_spec("json").unwrap(),
            ("JSON", "json", "conversation.json")
        );
        assert!(conversation_export_spec("csv").is_err());

        assert_eq!(
            sanitize_export_filename("../VRChat: Cafe?.txt", "txt", "conversation.txt"),
            "VRChat_ Cafe_.txt"
        );
        assert_eq!(
            sanitize_export_filename("...", "json", "conversation.json"),
            "conversation.json"
        );
        let long_title = format!("{}.json", "a".repeat(200));
        let sanitized = sanitize_export_filename(&long_title, "json", "conversation.json");
        assert!(sanitized.ends_with(".json"));
        assert!(sanitized.chars().count() <= 128);
    }
}
