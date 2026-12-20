//! Shared supervision for managed local llama-server processes.

#[cfg(target_os = "macos")]
use std::collections::HashMap;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;
#[cfg(target_os = "macos")]
use std::sync::OnceLock;

use serde::Deserialize;
use tokio::process::{Child, Command};

#[cfg(target_os = "macos")]
struct OrphanWatchdog {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
}

#[cfg(target_os = "macos")]
static ORPHAN_GUARDS: OnceLock<Mutex<HashMap<u32, OrphanWatchdog>>> = OnceLock::new();

#[cfg(target_os = "macos")]
fn orphan_guards() -> &'static Mutex<HashMap<u32, OrphanWatchdog>> {
    ORPHAN_GUARDS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(target_os = "macos")]
fn cleanup_watchdog(mut guard: OrphanWatchdog) {
    if let Some(mut stdin) = guard.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(b"done\n");
        let _ = stdin.flush();
    }
    let _ = guard.child.wait();
}

pub(crate) fn arm_orphan_guard(child: &Child) {
    #[cfg(target_os = "macos")]
    {
        let Some(target_pid) = child.id() else {
            return;
        };
        let mut command = std::process::Command::new("/bin/sh");
        command
            .args([
                "-c",
                "IFS= read -r msg; [ \"$msg\" = \"done\" ] && exit 0; kill -TERM \"$1\" 2>/dev/null || exit 0; sleep 1; kill -KILL \"$1\" 2>/dev/null || true",
                "_",
                &target_pid.to_string(),
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let Ok(mut watchdog) = command.spawn() else {
            return;
        };
        let stdin = watchdog.stdin.take();

        let mut stale = Vec::new();
        {
            let mut map = orphan_guards().lock().expect("orphan guard lock");
            let dead_pids: Vec<u32> = map
                .keys()
                .copied()
                .filter(|&pid| i32::try_from(pid).is_ok_and(|p| unsafe { libc::kill(p, 0) != 0 }))
                .collect();
            for pid in dead_pids {
                if let Some(old) = map.remove(&pid) {
                    stale.push(old);
                }
            }
            if let Some(prev) = map.insert(
                target_pid,
                OrphanWatchdog {
                    child: watchdog,
                    stdin,
                },
            ) {
                stale.push(prev);
            }
        }
        for old in stale {
            cleanup_watchdog(old);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = child;
}

pub(crate) fn disarm_orphan_guard(pid: u32) {
    #[cfg(target_os = "macos")]
    {
        let removed = orphan_guards()
            .lock()
            .expect("orphan guard lock")
            .remove(&pid);
        if let Some(watchdog) = removed {
            cleanup_watchdog(watchdog);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = pid;
}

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
    #[cfg(target_os = "macos")]
    {
        // Lower CPU scheduling priority on the child llama-server before exec.
        unsafe {
            command.pre_exec(|| {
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
    if let Some(mut child) = child.take() {
        let tracked_pid = child.id();
        if child
            .try_wait()
            .map_err(|error| error.to_string())?
            .is_none()
        {
            #[cfg(unix)]
            {
                if let Some(pid) = tracked_pid
                    && let Ok(pid) = libc::pid_t::try_from(pid)
                {
                    unsafe { libc::kill(pid, libc::SIGTERM) };
                }
                let exited =
                    tokio::time::timeout(std::time::Duration::from_millis(1500), child.wait())
                        .await;
                if matches!(exited, Ok(Ok(_))) {
                    if let Some(pid) = tracked_pid {
                        disarm_orphan_guard(pid);
                    }
                    return Ok(());
                }
            }
            let res = child
                .kill()
                .await
                .map_err(|error| format!("Could not stop {label} runtime: {error}"));
            if let Some(pid) = tracked_pid {
                disarm_orphan_guard(pid);
            }
            return res;
        }
        if let Some(pid) = tracked_pid {
            disarm_orphan_guard(pid);
        }
    }
    Ok(())
}

pub(crate) fn append_gpu_args(
    args: &mut Vec<OsString>,
    vulkan_device: Option<&str>,
    gpu_layers: i32,
    has_mmproj: bool,
) {
    if !crate::platform_capabilities::qwen_vulkan_supported() || gpu_layers == 0 {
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

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;

    #[tokio::test]
    async fn orphan_guard_disarms_cleanly_and_terminates_child_when_parent_pipe_closes() {
        let child = Command::new("/bin/sleep")
            .arg("30")
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap();
        arm_orphan_guard(&child);
        assert!(orphan_guards().lock().unwrap().contains_key(&pid));
        let mut slot = Some(child);
        stop_child(&mut slot, "test-clean-stop").await.unwrap();
        assert!(!orphan_guards().lock().unwrap().contains_key(&pid));

        let mut victim = Command::new("/bin/sleep")
            .arg("30")
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let victim_pid = victim.id().unwrap();
        arm_orphan_guard(&victim);
        let mut watchdog = orphan_guards().lock().unwrap().remove(&victim_pid).unwrap();
        // Drop stdin without writing "done\n" to simulate parent SIGKILL / crash.
        drop(watchdog.stdin.take());
        let status = tokio::time::timeout(std::time::Duration::from_secs(3), victim.wait())
            .await
            .expect("watchdog should terminate orphaned child promptly")
            .unwrap();
        assert!(!status.success());
        let _ = watchdog.child.wait();
    }
}
