#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
fn configure_openvr_env() {
    if std::env::var_os("VR_OVERRIDE").is_none_or(|value| value.is_empty()) {
        return;
    }
    let config_root = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| std::path::PathBuf::from(home).join(".config"))
        });
    let registry_path = std::env::var_os("VR_PATHREG_OVERRIDE")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            config_root
                .as_ref()
                .map(|root| root.join("openvr/openvrpaths.vrpath"))
        });
    if registry_path.as_ref().is_some_and(|path| path.is_file()) {
        return;
    }
    if std::env::var_os("VR_CONFIG_PATH")
        .filter(|value| !value.is_empty())
        .is_none()
        && let Some(config_dir) = config_root.as_ref().map(|root| root.join("openvr"))
    {
        // SAFETY: Called once at the start of `main` before spawning background threads.
        unsafe { std::env::set_var("VR_CONFIG_PATH", config_dir) };
    }
    if std::env::var_os("VR_LOG_PATH")
        .filter(|value| !value.is_empty())
        .is_none()
    {
        let log_dir = std::env::var_os("XDG_CACHE_HOME")
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| std::path::PathBuf::from(home).join(".cache"))
            })
            .unwrap_or_else(|| std::path::PathBuf::from("/tmp"))
            .join("openvr");
        // SAFETY: Called once at the start of `main` before spawning background threads.
        unsafe { std::env::set_var("VR_LOG_PATH", log_dir) };
    }
}

#[cfg(all(target_os = "macos", debug_assertions))]
fn ensure_macos_dev_dock_name() {
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::process::CommandExt;

    if std::env::var_os("VRCS_DEV_REEXEC").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if exe.file_name().and_then(|name| name.to_str()) == Some("VRCS")
        || exe.to_string_lossy().contains(".app/Contents/MacOS/")
    {
        return;
    }
    let Some(dir) = exe.parent() else {
        return;
    };
    let target = dir.join("VRCS");
    let needs_link = match (std::fs::metadata(&exe), std::fs::metadata(&target)) {
        (Ok(src), Ok(dst)) => src.dev() != dst.dev() || src.ino() != dst.ino(),
        (Ok(_), Err(_)) => true,
        _ => return,
    };
    if needs_link {
        let _ = std::fs::remove_file(&target);
        if std::fs::hard_link(&exe, &target).is_err() {
            return;
        }
    }
    let _ = std::process::Command::new(&target)
        .args(std::env::args_os().skip(1))
        .env("VRCS_DEV_REEXEC", "1")
        .exec();
}

fn main() -> std::process::ExitCode {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if std::env::args().nth(1).as_deref() == Some("--network-helper") {
        if let Err(error) = vrcs_core::run_network_helper(std::env::args().skip(2)) {
            eprintln!("vrcs-network-helper: {error}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("PKEXEC_UID").is_some() {
        eprintln!(
            "Refusing to run the desktop UI under pkexec; only --network-helper is permitted."
        );
        return std::process::ExitCode::FAILURE;
    }
    if std::env::args().nth(1).as_deref() == Some("--mcp-stdio") {
        if let Err(error) = vrcs_core::run_mcp_stdio(std::env::args().skip(2)) {
            eprintln!("vrcs-mcp-stdio: {error}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--headless-core") {
        if let Err(error) = vrcs_desktop_lib::cli_host::run_headless_core(std::env::args().skip(2))
        {
            eprintln!("vrcs-headless-core: {error}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    #[cfg(unix)]
    {
        let args: Vec<String> = std::env::args().collect();
        if vrcs_desktop_lib::cli_host::is_cli_invocation(&args) {
            return vrcs_desktop_lib::cli_host::run_unix_cli(args);
        }
    }
    #[cfg(target_os = "linux")]
    configure_openvr_env();
    if std::env::args().any(|argument| argument == "--release-self-test") {
        if let Err(error) = vrcs_desktop_lib::release_self_test() {
            eprintln!("{error}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    #[cfg(all(target_os = "macos", debug_assertions))]
    ensure_macos_dev_dock_name();
    vrcs_desktop_lib::run();
    std::process::ExitCode::SUCCESS
}
