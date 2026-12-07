//! Shared supervision for managed local llama-server processes.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;

use serde::Deserialize;
use tokio::process::{Child, Command};

pub(crate) fn runtime_command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    if let Some(parent) = executable.parent() {
        command.current_dir(parent);
    }
    // Clear loader overrides only inside AppImage where bundled libraries would
    // otherwise shadow or conflict with the managed inference subprocess's $ORIGIN RUNPATH.
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("APPIMAGE").is_some() {
            command
                .env_remove("LD_LIBRARY_PATH")
                .env_remove("LD_PRELOAD");
        }
        let parent_pid = unsafe { libc::getpid() };
        // Ensure a crashed or force-killed parent never leaves multi-GB inference servers orphaned.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() != parent_pid {
                    libc::_exit(1);
                }
                let _ = libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command
            .as_std_mut()
            .creation_flags(0x0800_0000 | 0x0000_4000);
        // The installer keeps its Vulkan loader beside the desktop executable.
        if let Ok(current) = std::env::current_exe()
            && let Some(parent) = current.parent()
        {
            let mut paths = vec![parent.to_path_buf()];
            if let Some(path) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&path));
            }
            if let Ok(path) = std::env::join_paths(paths) {
                command.env("PATH", path);
            }
        }
    }
    command
}

#[derive(Deserialize)]
struct Health {
    status: String,
}

#[derive(Deserialize)]
struct Models {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

pub(crate) async fn probe_ready(
    http: &reqwest::Client,
    origin: &str,
    token: &str,
    alias: &str,
    label: &str,
) -> Result<bool, String> {
    let health = match http.get(format!("{origin}/health")).send().await {
        Ok(response) => response,
        Err(error) if error.is_connect() || error.is_timeout() => return Ok(false),
        Err(error) => return Err(format!("{label} health check failed: {error}")),
    };
    if health.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
        return Ok(false);
    }
    if !health.status().is_success() {
        return Err(format!("{label} health check returned {}", health.status()));
    }
    let health: Health = health
        .json()
        .await
        .map_err(|error| format!("Invalid {label} health response: {error}"))?;
    if health.status != "ok" {
        return Ok(false);
    }
    let models = match http
        .get(format!("{origin}/v1/models"))
        .bearer_auth(token)
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) if error.is_connect() || error.is_timeout() => return Ok(false),
        Err(error) => return Err(format!("{label} model check failed: {error}")),
    };
    if models.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
        return Ok(false);
    }
    if !models.status().is_success() {
        return Err(format!("{label} model check returned {}", models.status()));
    }
    let models: Models = models
        .json()
        .await
        .map_err(|error| format!("Invalid {label} model response: {error}"))?;
    Ok(models.data.iter().any(|model| model.id == alias))
}

/// Stop a managed child gracefully first on Unix, then escalate to SIGKILL on timeout.
pub(crate) async fn stop_child(child: &mut Option<Child>, label: &str) -> Result<(), String> {
    if let Some(mut child) = child.take()
        && child
            .try_wait()
            .map_err(|error| error.to_string())?
            .is_none()
    {
        #[cfg(unix)]
        {
            if let Some(pid) = child.id()
                && let Ok(pid) = libc::pid_t::try_from(pid)
            {
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
            let exited =
                tokio::time::timeout(std::time::Duration::from_millis(1500), child.wait()).await;
            if matches!(exited, Ok(Ok(_))) {
                return Ok(());
            }
        }
        child
            .kill()
            .await
            .map_err(|error| format!("Could not stop {label} runtime: {error}"))?;
    }
    Ok(())
}

pub(crate) fn append_gpu_args(
    args: &mut Vec<OsString>,
    vulkan_device: Option<&str>,
    gpu_layers: i32,
    has_mmproj: bool,
) {
    if !cfg!(feature = "vulkan") || gpu_layers == 0 {
        args.extend([
            "--device".into(),
            "none".into(),
            "--gpu-layers".into(),
            "0".into(),
            "--no-op-offload".into(),
        ]);
        if has_mmproj {
            args.push("--no-mmproj-offload".into());
        }
        return;
    }
    let Some(vulkan_device) = vulkan_device else {
        args.extend([
            "--device".into(),
            "none".into(),
            "--gpu-layers".into(),
            "0".into(),
            "--no-op-offload".into(),
        ]);
        if has_mmproj {
            args.push("--no-mmproj-offload".into());
        }
        return;
    };
    args.extend([
        "--device".into(),
        vulkan_device.into(),
        "--split-mode".into(),
        "none".into(),
    ]);
    if has_mmproj {
        args.extend(["--mmproj-device".into(), vulkan_device.into()]);
    }
    if gpu_layers < 0 {
        args.extend(["--gpu-layers".into(), "all".into()]);
    } else {
        args.extend(["--gpu-layers".into(), gpu_layers.to_string().into()]);
    }
}

pub(crate) fn is_address_in_use_diagnostic(diagnostics: &Mutex<VecDeque<String>>) -> bool {
    let tail = diagnostics.lock().expect("runtime diagnostics lock");
    tail.iter().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("address already in use")
            || lower.contains("only one usage of each socket address")
            || lower.contains("eaddrinuse")
            || lower.contains("couldn't bind")
            || lower.contains("failed to bind")
            || lower.contains("failed to listen")
            || lower.contains("10048")
    })
}

pub(crate) fn with_diagnostics(error: String, tail: &Mutex<VecDeque<String>>) -> String {
    let lines = tail
        .lock()
        .expect("runtime diagnostics lock")
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    if lines.is_empty() {
        error
    } else {
        format!("{error}\n{lines}")
    }
}
