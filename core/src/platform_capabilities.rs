//! Platform support is separate from resource readiness. Model readiness reflects
//! the existing runtime snapshots, not merely an installed file or compiled feature.

use serde::Serialize;

pub const AUDIO_UNAVAILABLE: &str = "platform.audio_unavailable";
pub const CREDENTIALS_UNAVAILABLE: &str = "platform.credentials_unavailable";
pub const QWEN_UNAVAILABLE: &str = "platform.qwen_unavailable";
pub const LOCAL_TRANSLATION_UNAVAILABLE: &str = "platform.local_translation_unavailable";
pub const LOCAL_LLAMA_UNAVAILABLE: &str = "platform.local_llama_unavailable";
pub const NETWORK_CAPTURE_UNSUPPORTED: &str = "platform.network_capture_unsupported";
pub const NETWORK_HELPER_MISSING: &str = "platform.network_helper_missing";
pub const DIRECTML_UNSUPPORTED: &str = "platform.directml_unsupported";
pub const DEVICE_KEY_UNSUPPORTED: &str = "audio.device_reselection_required";

#[cfg(any(target_os = "linux", target_os = "macos", test))]
pub(crate) const NETWORK_HELPER_PROTOCOL_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Capability {
    pub supported: bool,
    pub available: bool,
    pub reason_code: Option<&'static str>,
}

impl Capability {
    pub const fn runtime(supported: bool, available: bool, reason: &'static str) -> Self {
        Self {
            supported,
            available: supported && available,
            reason_code: if supported && available {
                None
            } else {
                Some(reason)
            },
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PlatformCapabilities {
    pub os: &'static str,
    pub arch: &'static str,
    pub audio: AudioCapabilities,
    pub credentials: Capability,
    pub inference: InferenceCapabilities,
    pub chatbox: ChatboxCapabilities,
}

#[derive(Debug, Serialize)]
pub struct AudioCapabilities {
    pub microphone: Capability,
    pub system_output: Capability,
    pub application_output: Capability,
    pub player_audio: Capability,
}

#[derive(Debug, Serialize)]
pub struct InferenceCapabilities {
    pub vad_cpu: Capability,
    pub qwen_cpu: Capability,
    pub qwen_vulkan: Capability,
    pub local_translation: Capability,
    pub local_llama: Capability,
    pub ocr_cpu: Capability,
    pub ocr_directml: Capability,
}

#[derive(Debug, Serialize)]
pub struct ChatboxCapabilities {
    pub osc_send: Capability,
    pub network_receive: Capability,
}

pub(crate) const fn managed_inference_supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
        || cfg!(all(
            target_os = "linux",
            target_env = "gnu",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))
        || cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

pub(crate) const fn qwen_vulkan_supported() -> bool {
    (cfg!(feature = "vulkan") || cfg!(all(target_os = "macos", target_arch = "aarch64")))
        && managed_inference_supported()
}

pub(crate) const fn local_translation_supported() -> bool {
    managed_inference_supported()
        && (cfg!(target_arch = "x86_64") || cfg!(all(target_os = "macos", target_arch = "aarch64")))
}

pub(crate) fn require_local_translation() -> Result<(), &'static str> {
    if local_translation_supported() {
        Ok(())
    } else {
        Err(LOCAL_TRANSLATION_UNAVAILABLE)
    }
}

pub(crate) const fn network_capture_supported() -> bool {
    cfg!(windows)
        || cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))
        || cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn current_executable() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::canonicalize(exe).ok())
}

#[cfg(target_os = "linux")]
mod linux_network_helper {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::{NETWORK_HELPER_PROTOCOL_VERSION, current_executable};

    const HELPER_PATHS: [&str; 2] = ["/usr/bin/vrcs-desktop", "/usr/local/bin/vrcs-desktop"];
    const AVAILABILITY_CACHE_TTL: Duration = Duration::from_secs(5);

    static AVAILABILITY_CACHE: Mutex<Option<(Instant, PathBuf, bool)>> = Mutex::new(None);

    pub(crate) fn clean_helper_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .env_remove("LD_LIBRARY_PATH")
            .env_remove("LD_PRELOAD")
            .env_remove("APPIMAGE");
        command
    }

    pub(crate) fn parse_helper_version(stdout: &str) -> Result<(), String> {
        let expected_protocol = format!("(protocol {NETWORK_HELPER_PROTOCOL_VERSION})");
        if stdout.contains(&expected_protocol) {
            Ok(())
        } else {
            Err("The installed network helper is incompatible with this VRCS build".into())
        }
    }

    pub(crate) fn probe_helper(path: &Path) -> Result<(), String> {
        if current_executable().is_some_and(|exe| exe == path) {
            return Ok(());
        }
        let version = clean_helper_command(path)
            .args(["--network-helper", "--version"])
            .output()
            .map_err(|error| format!("Cannot run the network helper: {error}"))?;
        if !version.status.success() {
            return Err("The installed network helper is incompatible with this VRCS build".into());
        }
        parse_helper_version(&String::from_utf8_lossy(&version.stdout))
    }

    pub(crate) fn helper_path() -> Option<PathBuf> {
        current_executable()
            .into_iter()
            .chain(HELPER_PATHS.iter().map(PathBuf::from))
            .find(|path| trusted_helper(path))
    }

    fn trusted_helper(path: &Path) -> bool {
        let Ok(metadata) = fs::metadata(path) else {
            return false;
        };
        let Some(parent) = path.parent().and_then(|parent| fs::metadata(parent).ok()) else {
            return false;
        };
        metadata.is_file()
            && metadata.uid() == 0
            && metadata.mode() & 0o111 != 0
            && metadata.mode() & 0o022 == 0
            && parent.is_dir()
            && parent.uid() == 0
            && parent.mode() & 0o022 == 0
    }

    pub(super) fn network_available() -> bool {
        if !Path::new("/usr/bin/pkexec").is_file() {
            return false;
        }
        let Some(helper) = helper_path() else {
            return false;
        };
        if let Ok(guard) = AVAILABILITY_CACHE.lock()
            && let Some((checked_at, cached_path, available)) = &*guard
            && checked_at.elapsed() < AVAILABILITY_CACHE_TTL
            && cached_path == &helper
        {
            return *available;
        }
        let available = probe_helper(&helper).is_ok();
        if let Ok(mut guard) = AVAILABILITY_CACHE.lock() {
            *guard = Some((Instant::now(), helper, available));
        }
        available
    }
}

#[cfg(all(target_os = "linux", test))]
pub(crate) use linux_network_helper::parse_helper_version;
#[cfg(target_os = "linux")]
pub(crate) use linux_network_helper::{clean_helper_command, helper_path, probe_helper};

pub(crate) fn network_capture_available() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        linux_network_helper::network_available()
    }
    #[cfg(target_os = "macos")]
    {
        std::path::Path::new("/usr/bin/osascript").is_file() && current_executable().is_some()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

pub(crate) fn require_network_capture_supported() -> Result<(), &'static str> {
    if network_capture_supported() {
        Ok(())
    } else {
        Err(NETWORK_CAPTURE_UNSUPPORTED)
    }
}

pub(crate) fn require_network_capture() -> Result<(), &'static str> {
    require_network_capture_supported()?;
    if network_capture_available() {
        Ok(())
    } else {
        Err(NETWORK_HELPER_MISSING)
    }
}

pub(crate) fn require_audio() -> Result<(), &'static str> {
    if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
        Ok(())
    } else {
        Err(AUDIO_UNAVAILABLE)
    }
}
