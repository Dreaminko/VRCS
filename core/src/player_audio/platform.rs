use std::path::Path;

#[cfg(target_os = "linux")]
pub(super) use super::linux::{Network, PendingScan};
#[cfg(target_os = "macos")]
pub(super) use super::macos::{Network, PendingScan};
#[cfg(windows)]
pub(super) use super::windows::Network;

pub(super) fn opus_path(game: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        game.parent()
            .unwrap_or_else(|| Path::new(""))
            .join("VRChat_Data/Plugins/x86_64/opus.dll")
    }
    #[cfg(target_os = "linux")]
    {
        let _ = game;
        Path::new("libopus.so.0").to_path_buf()
    }
    #[cfg(target_os = "macos")]
    {
        let _ = game;
        Path::new("/opt/homebrew/lib/libopus.0.dylib").to_path_buf()
    }
}
