//! Loopback runtime session discovery and shared platform data-dir resolution.

use std::fs;
use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const RUNTIME_SESSION_FILENAME: &str = "runtime-session.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeSessionInfo {
    pub pid: u32,
    pub started_at: u64,
    pub version: String,
    pub host_kind: String,
    pub http_url: String,
    pub ws_url: String,
    pub session_token: String,
}

/// Default application data directory matching Tauri's `local_data_dir().join(".vrcs")`.
pub fn default_app_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(|base| PathBuf::from(base).join(".vrcs"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join(".vrcs")
            })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .map(|base| base.join(".vrcs"))
    }
}

/// Resolves `VRCS_CONFIG` if set, otherwise the desktop app's default `config.json`.
pub fn default_desktop_config_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("VRCS_CONFIG")
        && !explicit.trim().is_empty()
    {
        return PathBuf::from(explicit);
    }
    default_app_data_dir()
        .map(|dir| dir.join("config.json"))
        .unwrap_or_else(|| PathBuf::from("config.json"))
}

pub fn session_file_path(config_path: &Path) -> PathBuf {
    config_path.with_file_name(RUNTIME_SESSION_FILENAME)
}

fn local_client_host(ip: IpAddr) -> Option<String> {
    match ip {
        IpAddr::V4(v4) if v4.is_loopback() || v4.is_unspecified() => Some("127.0.0.1".into()),
        IpAddr::V6(v6) if v6.is_loopback() || v6.is_unspecified() => Some("[::1]".into()),
        _ => None,
    }
}

fn write_private_atomic(path: &Path, payload: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(parent).map_err(|error| error.to_string())?;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let temporary = path.with_extension(format!("json.{}.{nonce}.tmp", std::process::id()));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(payload).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        fs::rename(&temporary, path).map_err(|error| error.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(crate) struct RuntimeSessionGuard {
    path: PathBuf,
    pid: u32,
    session_token: String,
    removed: bool,
}

impl RuntimeSessionGuard {
    pub(crate) fn write(
        config_path: &Path,
        address: SocketAddr,
        session_token: &str,
        host_kind: &str,
    ) -> Option<Self> {
        let host = local_client_host(address.ip())?;
        let port = address.port();
        let pid = std::process::id();
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let info = RuntimeSessionInfo {
            pid,
            started_at,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            host_kind: host_kind.to_owned(),
            http_url: format!("http://{host}:{port}"),
            ws_url: format!("ws://{host}:{port}/ws"),
            session_token: session_token.to_owned(),
        };
        let path = session_file_path(config_path);
        let Ok(payload) = serde_json::to_vec_pretty(&info) else {
            return None;
        };
        if let Err(error) = write_private_atomic(&path, &payload) {
            tracing::warn!(%error, path = %path.display(), "Failed to write runtime session discovery file");
            return None;
        }
        Some(Self {
            path,
            pid,
            session_token: session_token.to_owned(),
            removed: false,
        })
    }

    pub(crate) fn remove(&mut self) {
        if self.removed {
            return;
        }
        self.removed = true;
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return;
        };
        let Ok(current) = serde_json::from_str::<RuntimeSessionInfo>(&raw) else {
            return;
        };
        if current.pid == self.pid && current.session_token == self.session_token {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Drop for RuntimeSessionGuard {
    fn drop(&mut self) {
        self.remove();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_session_guard_writes_reads_and_respects_newer_owner() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let addr: SocketAddr = "127.0.0.1:18766".parse().unwrap();

        let mut first = RuntimeSessionGuard::write(&config_path, addr, "tok-1", "desktop").unwrap();
        let path = session_file_path(&config_path);
        let raw = fs::read_to_string(&path).unwrap();
        let info: RuntimeSessionInfo = serde_json::from_str(&raw).unwrap();
        assert_eq!(info.http_url, "http://127.0.0.1:18766");
        assert_eq!(info.ws_url, "ws://127.0.0.1:18766/ws");
        assert_eq!(info.session_token, "tok-1");
        assert_eq!(info.host_kind, "desktop");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Overwrite with a newer guard; removing the first must not delete the second.
        let second = RuntimeSessionGuard::write(&config_path, addr, "tok-2", "cli").unwrap();
        first.remove();
        assert!(path.is_file());
        drop(second);
        assert!(!path.exists());
    }

    #[test]
    fn unspecified_bind_maps_to_loopback_client_url() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let addr: SocketAddr = "0.0.0.0:8766".parse().unwrap();
        let _guard = RuntimeSessionGuard::write(&config_path, addr, "tok-0", "core").unwrap();
        let raw = fs::read_to_string(session_file_path(&config_path)).unwrap();
        let info: RuntimeSessionInfo = serde_json::from_str(&raw).unwrap();
        assert_eq!(info.http_url, "http://127.0.0.1:8766");
    }
}
