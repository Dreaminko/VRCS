//! Unified GPU discovery, integrated/discrete classification, and device selection
//! shared across local inference runtimes (Vulkan llama-server and DirectML OCR).

use std::path::PathBuf;
use std::sync::{Mutex as StdMutex, RwLock as StdRwLock};

use serde::Serialize;
use tokio::sync::Mutex as AsyncMutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuKind {
    Integrated,
    Discrete,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GpuDevice {
    pub id: String,
    pub backend: &'static str,
    pub index: u32,
    pub name: String,
    pub kind: GpuKind,
    pub vram_total_mib: Option<u64>,
    pub vram_free_mib: Option<u64>,
    pub raw_label: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GpuInventory {
    pub vulkan: Vec<GpuDevice>,
    pub directml: Vec<GpuDevice>,
    pub vulkan_probed: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct DirectmlTarget {
    #[cfg(windows)]
    pub device_id: Option<i32>,
    #[cfg(windows)]
    pub preference: ort::ep::directml::PerformancePreference,
    pub gpu_name: Option<String>,
}

pub use crate::config::validate_gpu_preference;

const GPU_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

pub(crate) struct GpuCatalog {
    runtime_directory: PathBuf,
    global_preference: StdRwLock<String>,
    vulkan_cache: AsyncMutex<Option<(PathBuf, Vec<GpuDevice>)>>,
    directml_cache: StdMutex<Option<Vec<GpuDevice>>>,
}

impl Default for GpuCatalog {
    fn default() -> Self {
        Self::new(PathBuf::new(), "auto".to_owned())
    }
}

impl GpuCatalog {
    pub(crate) fn new(runtime_directory: PathBuf, global_preference: String) -> Self {
        Self {
            runtime_directory,
            global_preference: StdRwLock::new(global_preference),
            vulkan_cache: AsyncMutex::new(None),
            directml_cache: StdMutex::new(None),
        }
    }

    pub(crate) fn global_preference(&self) -> String {
        self.global_preference
            .read()
            .expect("GPU preference lock")
            .clone()
    }

    pub(crate) fn set_global_preference(&self, preference: &str) {
        *self.global_preference.write().expect("GPU preference lock") = preference.to_owned();
    }

    pub(crate) fn effective_preference(&self, override_pref: Option<&str>) -> String {
        override_pref
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.global_preference())
    }

    pub(crate) async fn invalidate_vulkan_cache(&self) {
        *self.vulkan_cache.lock().await = None;
    }

    pub(crate) async fn vulkan_devices(&self, refresh: bool) -> Vec<GpuDevice> {
        self.vulkan_devices_probed(refresh).await.0
    }

    pub(crate) async fn vulkan_devices_probed(&self, refresh: bool) -> (Vec<GpuDevice>, bool) {
        if !crate::platform_capabilities::qwen_vulkan_supported() {
            return (Vec::new(), true);
        }
        let runtime_directory = self.runtime_directory.clone();
        let executable = match tokio::task::spawn_blocking(move || {
            crate::asr::llama_server_executable_path(&runtime_directory)
                .ok()
                .filter(|path| path.is_file())
        })
        .await
        {
            Ok(Some(executable)) => executable,
            Ok(None) => {
                // Do not retain or cache devices while llama-server is not yet installed.
                *self.vulkan_cache.lock().await = None;
                return (Vec::new(), false);
            }
            Err(error) => {
                tracing::warn!(%error, "Vulkan runtime executable probe failed");
                return (Vec::new(), false);
            }
        };
        self.resolve_cached_vulkan(executable, refresh, move |exe| async move {
            let dxgi = self.directml_devices_async(false).await;
            enumerate_vulkan_devices(&exe, &dxgi).await
        })
        .await
    }

    async fn resolve_cached_vulkan<F, Fut>(
        &self,
        executable: PathBuf,
        refresh: bool,
        enumerate: F,
    ) -> (Vec<GpuDevice>, bool)
    where
        F: FnOnce(PathBuf) -> Fut,
        Fut: std::future::Future<Output = Result<Vec<GpuDevice>, String>>,
    {
        let mut cache = self.vulkan_cache.lock().await;
        if !refresh
            && let Some((cached_path, cached_devices)) = cache.as_ref()
            && *cached_path == executable
        {
            return (cached_devices.clone(), true);
        }
        match enumerate(executable.clone()).await {
            Ok(devices) => {
                *cache = Some((executable, devices.clone()));
                (devices, true)
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    executable = %executable.display(),
                    "GPU device enumeration via llama-server failed"
                );
                if let Some((cached_path, cached_devices)) = cache.as_ref()
                    && *cached_path == executable
                    && !cached_devices.is_empty()
                {
                    return (cached_devices.clone(), true);
                }
                *cache = None;
                (Vec::new(), false)
            }
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn directml_devices(&self, refresh: bool) -> Vec<GpuDevice> {
        if !cfg!(windows) {
            return Vec::new();
        }
        if !refresh && let Some(cached) = self.directml_cache.lock().expect("DXGI cache").as_ref() {
            return cached.clone();
        }
        let devices = enumerate_directml_devices();
        *self.directml_cache.lock().expect("DXGI cache") = Some(devices.clone());
        devices
    }

    pub(crate) async fn directml_devices_async(&self, refresh: bool) -> Vec<GpuDevice> {
        if !cfg!(windows) {
            return Vec::new();
        }
        self.resolve_cached_directml(refresh, enumerate_directml_devices)
            .await
    }

    async fn resolve_cached_directml<F>(&self, refresh: bool, enumerate: F) -> Vec<GpuDevice>
    where
        F: FnOnce() -> Vec<GpuDevice> + Send + 'static,
    {
        if !refresh {
            let cached = self.directml_cache.lock().expect("DXGI cache").clone();
            if let Some(cached) = cached {
                return cached;
            }
        }
        let devices = match tokio::task::spawn_blocking(enumerate).await {
            Ok(devices) => devices,
            Err(error) => {
                tracing::warn!(%error, "DirectML GPU enumeration task failed");
                return Vec::new();
            }
        };
        *self.directml_cache.lock().expect("DXGI cache") = Some(devices.clone());
        devices
    }

    pub(crate) async fn inventory(&self, refresh: bool) -> GpuInventory {
        let directml = self.directml_devices_async(refresh).await;
        let (vulkan, vulkan_probed) = self.vulkan_devices_probed(refresh).await;
        GpuInventory {
            vulkan,
            directml,
            vulkan_probed,
        }
    }

    pub(crate) async fn resolve_vulkan_device(
        &self,
        override_pref: Option<&str>,
    ) -> Result<GpuDevice, String> {
        if !crate::platform_capabilities::qwen_vulkan_supported() {
            return Err("This build does not include GPU acceleration".into());
        }
        let devices = self.vulkan_devices(false).await;
        if devices.is_empty() {
            return Err("No compatible GPU device is available".into());
        }
        let pref = self.effective_preference(override_pref);
        select_gpu(&pref, &devices)
    }

    #[cfg(windows)]
    pub(crate) fn resolve_directml_target(
        &self,
        override_pref: Option<&str>,
    ) -> Result<DirectmlTarget, String> {
        use ort::ep::directml::PerformancePreference;
        let pref = self.effective_preference(override_pref);
        let devices = self.directml_devices(false);
        if devices.is_empty() {
            return match pref.as_str() {
                other if other.starts_with("gpu:") => Err(format!(
                    "Selected DirectML GPU '{}' is not available",
                    &other[4..]
                )),
                _ => Ok(DirectmlTarget {
                    device_id: None,
                    preference: PerformancePreference::HighPerformance,
                    gpu_name: None,
                }),
            };
        }
        if pref == "auto" {
            let preferred = devices
                .iter()
                .find(|device| device.kind == GpuKind::Discrete)
                .or_else(|| devices.first());
            return Ok(DirectmlTarget {
                device_id: None,
                preference: PerformancePreference::HighPerformance,
                gpu_name: preferred.map(|device| device.name.clone()),
            });
        }
        let selected = select_gpu(&pref, &devices)?;
        let preference = match selected.kind {
            GpuKind::Integrated => PerformancePreference::MinimumPower,
            GpuKind::Discrete | GpuKind::Other => PerformancePreference::HighPerformance,
        };
        Ok(DirectmlTarget {
            device_id: Some(selected.index as i32),
            preference,
            gpu_name: Some(selected.name),
        })
    }

    #[cfg(not(windows))]
    pub(crate) fn resolve_directml_target(
        &self,
        _override_pref: Option<&str>,
    ) -> Result<DirectmlTarget, String> {
        Err("DirectML requires Windows".into())
    }
}

pub(crate) fn select_gpu(preference: &str, devices: &[GpuDevice]) -> Result<GpuDevice, String> {
    if devices.is_empty() {
        return Err("No GPU device is available".into());
    }
    match preference {
        "auto" => Ok(devices[0].clone()),
        other => {
            let target = other.strip_prefix("gpu:").unwrap_or(other).trim();
            let normalized_target = normalize_gpu_name(target);
            devices
                .iter()
                .find(|device| {
                    device.id.eq_ignore_ascii_case(target)
                        || device.name.eq_ignore_ascii_case(target)
                        || normalize_gpu_name(&device.name) == normalized_target
                })
                .cloned()
                .ok_or_else(|| format!("Selected GPU '{target}' is not available"))
        }
    }
}

async fn enumerate_vulkan_devices(
    executable: &std::path::Path,
    dxgi_devices: &[GpuDevice],
) -> Result<Vec<GpuDevice>, String> {
    let mut command = crate::llm::llama_server::runtime_command(executable);
    command.arg("--list-devices").kill_on_drop(true);
    let output = tokio::time::timeout(GPU_PROBE_TIMEOUT, command.output())
        .await
        .map_err(|_| {
            format!(
                "llama-server --list-devices timed out after {}s",
                GPU_PROBE_TIMEOUT.as_secs()
            )
        })?
        .map_err(|error| format!("Could not execute llama-server --list-devices: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("llama-server --list-devices exited with {}", output.status)
        } else {
            format!(
                "llama-server --list-devices exited with {}: {detail}",
                output.status
            )
        });
    }
    Ok(parse_vulkan_devices(
        &String::from_utf8_lossy(&output.stdout),
        dxgi_devices,
    ))
}

pub(crate) fn parse_vulkan_devices(stdout: &str, dxgi_devices: &[GpuDevice]) -> Vec<GpuDevice> {
    let mut devices = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        let (backend, prefix, rest) = if let Some(rest) = trimmed.strip_prefix("Vulkan") {
            ("vulkan", "Vulkan", rest)
        } else if let Some(rest) = trimmed.strip_prefix("MTL") {
            ("metal", "MTL", rest)
        } else {
            continue;
        };
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("llvmpipe")
            || lower.contains("lavapipe")
            || lower.contains("swiftshader")
            || lower.contains("microsoft basic render driver")
        {
            continue;
        }
        let Some((index_str, desc)) = rest.split_once(':') else {
            continue;
        };
        let Ok(index) = index_str.trim().parse::<u32>() else {
            continue;
        };
        let desc = desc.trim();
        let (name, vram_total_mib, vram_free_mib) = parse_vulkan_description(desc);
        let kind = match_dxgi_kind(&name, dxgi_devices)
            .unwrap_or_else(|| classify_gpu_kind(&name, None, None));
        devices.push(GpuDevice {
            id: format!("{prefix}{index}"),
            backend,
            index,
            name,
            kind,
            vram_total_mib,
            vram_free_mib,
            raw_label: trimmed.to_owned(),
        });
    }
    devices
}

fn parse_vulkan_description(desc: &str) -> (String, Option<u64>, Option<u64>) {
    // Format from llama-server: "Intel(R) Arc(TM) Graphics (18338 MiB, 17570 MiB free)"
    if let Some(open) = desc.rfind('(')
        && desc.ends_with(')')
    {
        let inside = &desc[open + 1..desc.len() - 1];
        if inside.contains("MiB") {
            let name = desc[..open].trim().to_owned();
            let mut total = None;
            let mut free = None;
            for part in inside.split(',') {
                let part = part.trim();
                if let Some(num) = part
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    if part.contains("free") {
                        free = Some(num);
                    } else if total.is_none() {
                        total = Some(num);
                    }
                }
            }
            if !name.is_empty() {
                return (name, total, free);
            }
        }
    }
    (desc.to_owned(), None, None)
}

fn match_dxgi_kind(name: &str, dxgi_devices: &[GpuDevice]) -> Option<GpuKind> {
    let norm = normalize_gpu_name(name);
    dxgi_devices
        .iter()
        .find(|dxgi| normalize_gpu_name(&dxgi.name) == norm)
        .or_else(|| {
            dxgi_devices.iter().find(|dxgi| {
                let dxgi_norm = normalize_gpu_name(&dxgi.name);
                !norm.is_empty() && (dxgi_norm.contains(&norm) || norm.contains(&dxgi_norm))
            })
        })
        .map(|dxgi| dxgi.kind)
}

fn normalize_gpu_name(name: &str) -> String {
    name.to_ascii_lowercase()
        .replace("(r)", "")
        .replace("(tm)", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn classify_gpu_kind(
    name: &str,
    vendor_id: Option<u32>,
    dedicated_vram_bytes: Option<u64>,
) -> GpuKind {
    let lower = name.to_ascii_lowercase();
    if lower.contains("nvidia")
        || lower.contains("geforce")
        || lower.contains("quadro")
        || lower.contains("rtx")
        || vendor_id == Some(0x10DE)
    {
        return GpuKind::Discrete;
    }
    if vendor_id == Some(0x8086) || lower.contains("intel") {
        // Intel Arc A-series / B-series are discrete GPUs; Core Ultra / Iris / UHD / "Arc(TM) Graphics" are integrated.
        let is_discrete_intel_arc = [
            "arc a", "arc b", "a310", "a350", "a380", "a580", "a750", "a770", "b570", "b580",
            "pro a", "pro b",
        ]
        .iter()
        .any(|token| lower.contains(token));
        if is_discrete_intel_arc
            || dedicated_vram_bytes.is_some_and(|vram| vram >= 2 * 1024 * 1024 * 1024)
        {
            return GpuKind::Discrete;
        }
        return GpuKind::Integrated;
    }
    if vendor_id == Some(0x1002) || lower.contains("amd") || lower.contains("radeon") {
        let is_discrete_amd = lower.contains("rx ")
            || lower.contains("radeon pro")
            || lower.contains("firepro")
            || lower.contains("instinct");
        if is_discrete_amd
            || dedicated_vram_bytes.is_some_and(|vram| vram >= 2 * 1024 * 1024 * 1024)
        {
            return GpuKind::Discrete;
        }
        if lower.contains("radeon(tm) graphics")
            || lower.contains("radeon graphics")
            || lower.contains("vega")
            || [
                "610m", "660m", "680m", "740m", "760m", "780m", "880m", "890m",
            ]
            .iter()
            .any(|token| lower.contains(token))
        {
            return GpuKind::Integrated;
        }
    }
    if lower.contains("apple") || lower.contains("adreno") || lower.contains("mali") {
        return GpuKind::Integrated;
    }
    GpuKind::Other
}

#[cfg(windows)]
fn enumerate_directml_devices() -> Vec<GpuDevice> {
    use windows::Win32::Foundation::LUID;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE,
        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, DXGI_GPU_PREFERENCE_MINIMUM_POWER, IDXGIAdapter1,
        IDXGIFactory1, IDXGIFactory6,
    };
    use windows::core::Interface;

    let Ok(factory1) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    let factory6 = factory1.cast::<IDXGIFactory6>().ok();
    let min_power_luid: Option<LUID> = factory6.as_ref().and_then(|f6| unsafe {
        f6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)
            .ok()
            .and_then(|adapter| adapter.GetDesc1().ok())
            .filter(|desc| (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0)
            .map(|desc| desc.AdapterLuid)
    });
    let high_perf_luid: Option<LUID> = factory6.as_ref().and_then(|f6| unsafe {
        f6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(0, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)
            .ok()
            .and_then(|adapter| adapter.GetDesc1().ok())
            .filter(|desc| (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0)
            .map(|desc| desc.AdapterLuid)
    });
    let distinct_power_tiers = matches!(
        (min_power_luid, high_perf_luid),
        (Some(min_luid), Some(high_luid))
            if min_luid.LowPart != high_luid.LowPart || min_luid.HighPart != high_luid.HighPart
    );

    let mut devices = Vec::new();
    let mut index = 0u32;
    while let Ok(adapter) = unsafe { factory1.EnumAdapters1(index) } {
        let current_index = index;
        index += 1;
        let Ok(desc): Result<DXGI_ADAPTER_DESC1, _> = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let end = desc
            .Description
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..end])
            .trim()
            .to_owned();
        if name.is_empty()
            || name
                .to_ascii_lowercase()
                .contains("microsoft basic render driver")
        {
            continue;
        }
        let luid = desc.AdapterLuid;
        let same_luid = |other: Option<LUID>| {
            other.is_some_and(|o| o.LowPart == luid.LowPart && o.HighPart == luid.HighPart)
        };
        let dedicated = desc.DedicatedVideoMemory as u64;
        let kind = if distinct_power_tiers && same_luid(min_power_luid) {
            GpuKind::Integrated
        } else if distinct_power_tiers && same_luid(high_perf_luid) {
            GpuKind::Discrete
        } else {
            classify_gpu_kind(&name, Some(desc.VendorId), Some(dedicated))
        };
        let vram_bytes = if dedicated > 512 * 1024 * 1024 {
            dedicated
        } else {
            (desc.SharedSystemMemory as u64).max(dedicated)
        };
        let vram_total_mib = (vram_bytes > 0).then_some(vram_bytes / (1024 * 1024));
        devices.push(GpuDevice {
            id: format!("dml:{current_index}"),
            backend: "directml",
            index: current_index,
            raw_label: format!("DirectML{current_index}: {name}"),
            name,
            kind,
            vram_total_mib,
            vram_free_mib: None,
        });
    }
    devices
}

#[cfg(not(windows))]
fn enumerate_directml_devices() -> Vec<GpuDevice> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vulkan_devices_filters_software_and_classifies_igpu() {
        let dxgi = vec![
            GpuDevice {
                id: "dml:0".into(),
                backend: "directml",
                index: 0,
                name: "NVIDIA GeForce RTX 4070 Laptop GPU".into(),
                kind: GpuKind::Discrete,
                vram_total_mib: Some(7948),
                vram_free_mib: None,
                raw_label: String::new(),
            },
            GpuDevice {
                id: "dml:1".into(),
                backend: "directml",
                index: 1,
                name: "Intel(R) Arc(TM) Graphics".into(),
                kind: GpuKind::Integrated,
                vram_total_mib: Some(18338),
                vram_free_mib: None,
                raw_label: String::new(),
            },
        ];
        let stdout = "\
Available devices:
  Vulkan0: NVIDIA GeForce RTX 4070 Laptop GPU (7948 MiB, 7180 MiB free)
  Vulkan1: Intel(R) Arc(TM) Graphics (18338 MiB, 17570 MiB free)
  Vulkan2: llvmpipe (LLVM 17.0.6, 256 bits) (16000 MiB, 16000 MiB free)
";
        let parsed = parse_vulkan_devices(stdout, &dxgi);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "Vulkan0");
        assert_eq!(parsed[0].kind, GpuKind::Discrete);
        assert_eq!(parsed[0].vram_total_mib, Some(7948));
        assert_eq!(parsed[1].id, "Vulkan1");
        assert_eq!(parsed[1].name, "Intel(R) Arc(TM) Graphics");
        assert_eq!(parsed[1].kind, GpuKind::Integrated);
        assert_eq!(parsed[1].vram_free_mib, Some(17570));

        assert_eq!(select_gpu("auto", &parsed).unwrap().id, "Vulkan0");
        assert_eq!(
            select_gpu("gpu:Intel(R) Arc(TM) Graphics", &parsed)
                .unwrap()
                .id,
            "Vulkan1"
        );
        assert!(select_gpu("gpu:Missing GPU", &parsed).is_err());
    }

    #[test]
    fn parses_metal_devices_and_ignores_blas_accelerate() {
        let stdout = "\
Available devices:
  MTL0: Apple M4 (12124 MiB, 12123 MiB free)
  BLAS: Accelerate (0 MiB, 0 MiB free)
";
        let parsed = parse_vulkan_devices(stdout, &[]);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "MTL0");
        assert_eq!(parsed[0].backend, "metal");
        assert_eq!(parsed[0].index, 0);
        assert_eq!(parsed[0].name, "Apple M4");
        assert_eq!(parsed[0].kind, GpuKind::Integrated);
        assert_eq!(parsed[0].vram_total_mib, Some(12124));
        assert_eq!(parsed[0].vram_free_mib, Some(12123));
        assert_eq!(select_gpu("auto", &parsed).unwrap().id, "MTL0");
        assert_eq!(select_gpu("gpu:Apple M4", &parsed).unwrap().id, "MTL0");
    }

    #[test]
    fn validates_gpu_preferences() {
        for valid in ["auto", "gpu:Intel(R) Arc(TM) Graphics"] {
            assert!(validate_gpu_preference(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "integrated",
            "discrete",
            "gpu:",
            "gpu: trailing ",
            "gpu:\nline",
            "unknown",
        ] {
            assert!(validate_gpu_preference(invalid).is_err(), "{invalid}");
        }
    }

    #[tokio::test]
    async fn directml_async_caches_results_and_runs_enumeration_off_worker() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let catalog = GpuCatalog::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let worker_thread = std::thread::current().id();

        let calls_first = Arc::clone(&calls);
        let first = catalog
            .resolve_cached_directml(false, move || {
                assert_ne!(
                    std::thread::current().id(),
                    worker_thread,
                    "DirectML enumeration should run on a blocking thread"
                );
                calls_first.fetch_add(1, Ordering::SeqCst);
                vec![GpuDevice {
                    id: "dml:0".into(),
                    backend: "directml",
                    index: 0,
                    name: "Mock GPU".into(),
                    kind: GpuKind::Discrete,
                    vram_total_mib: Some(8192),
                    vram_free_mib: None,
                    raw_label: "DirectML0: Mock GPU".into(),
                }]
            })
            .await;
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, "dml:0");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Cache hit must return cached results without re-invoking enumerate.
        let calls_hit = Arc::clone(&calls);
        let second = catalog
            .resolve_cached_directml(false, move || {
                calls_hit.fetch_add(1, Ordering::SeqCst);
                Vec::new()
            })
            .await;
        assert_eq!(second, first);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Refresh bypasses cache and updates stored value.
        let calls_refresh = Arc::clone(&calls);
        let refreshed = catalog
            .resolve_cached_directml(true, move || {
                calls_refresh.fetch_add(1, Ordering::SeqCst);
                vec![GpuDevice {
                    id: "dml:1".into(),
                    backend: "directml",
                    index: 1,
                    name: "Refreshed GPU".into(),
                    kind: GpuKind::Integrated,
                    vram_total_mib: Some(4096),
                    vram_free_mib: None,
                    raw_label: "DirectML1: Refreshed GPU".into(),
                }]
            })
            .await;
        assert_eq!(refreshed.len(), 1);
        assert_eq!(refreshed[0].id, "dml:1");
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Blocking task panic falls back to empty without overwriting cached devices.
        let panicked = catalog
            .resolve_cached_directml(true, || -> Vec<GpuDevice> {
                panic!("simulated DXGI panic");
            })
            .await;
        assert!(panicked.is_empty());

        let still_cached = catalog
            .resolve_cached_directml(false, || -> Vec<GpuDevice> {
                panic!("cache should still be intact after refresh panic");
            })
            .await;
        assert_eq!(still_cached, refreshed);
    }

    #[tokio::test]
    async fn vulkan_cache_serializes_probes_caches_empty_ok_and_handles_invalidation_and_errors() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let catalog = Arc::new(GpuCatalog::default());
        let calls = Arc::new(AtomicUsize::new(0));
        let mock_gpu = |id: &str, name: &str| GpuDevice {
            id: id.into(),
            backend: "metal",
            index: 0,
            name: name.into(),
            kind: GpuKind::Integrated,
            vram_total_mib: Some(12124),
            vram_free_mib: Some(12123),
            raw_label: format!("{id}: {name}"),
        };

        let old_exe = PathBuf::from("/runtimes/b13368/llama-server");
        let new_exe = PathBuf::from("/runtimes/b13801/llama-server");

        // Concurrent initial misses serialize so only one probe subprocess runs.
        let (notify_tx, notify_rx) = tokio::sync::oneshot::channel::<()>();
        let cat_a = Arc::clone(&catalog);
        let calls_a = Arc::clone(&calls);
        let exe_a = old_exe.clone();
        let first_task = tokio::spawn(async move {
            cat_a
                .resolve_cached_vulkan(exe_a, false, move |_| async move {
                    calls_a.fetch_add(1, Ordering::SeqCst);
                    let _ = notify_rx.await;
                    Ok(vec![mock_gpu("MTL0", "Apple M4")])
                })
                .await
        });
        tokio::task::yield_now().await;
        let cat_b = Arc::clone(&catalog);
        let calls_b = Arc::clone(&calls);
        let exe_b = old_exe.clone();
        let second_task = tokio::spawn(async move {
            cat_b
                .resolve_cached_vulkan(exe_b, false, move |_| async move {
                    calls_b.fetch_add(1, Ordering::SeqCst);
                    Ok(vec![mock_gpu("MTL0", "Apple M4")])
                })
                .await
        });
        let _ = notify_tx.send(());
        let (res_a, res_b) = tokio::join!(first_task, second_task);
        let (devices_a, probed_a) = res_a.unwrap();
        let (devices_b, probed_b) = res_b.unwrap();
        assert!(probed_a && probed_b);
        assert_eq!(devices_a.len(), 1);
        assert_eq!(devices_b, devices_a);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Switching to a new runtime executable path invalidates the old cache.
        // A cold-start probe error returns probed=false and does not pin empty.
        let (failed, failed_probed) = catalog
            .resolve_cached_vulkan(new_exe.clone(), false, |_| async {
                Err("cold start timed out".into())
            })
            .await;
        assert!(failed.is_empty());
        assert!(!failed_probed);

        let c = Arc::clone(&calls);
        let (recovered, recovered_probed) = catalog
            .resolve_cached_vulkan(new_exe.clone(), false, move |_| async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(vec![mock_gpu("MTL0", "Apple M4")])
            })
            .await;
        assert!(recovered_probed);
        assert_eq!(recovered.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Transient refresh failure preserves the known-good cache for the same executable.
        let (preserved, preserved_probed) = catalog
            .resolve_cached_vulkan(new_exe.clone(), true, |_| async {
                Err("transient timeout".into())
            })
            .await;
        assert!(preserved_probed);
        assert_eq!(preserved.len(), 1);

        // Explicit invalidation + clean empty Ok(vec![]) caches the 0-GPU result (probed=true).
        catalog.invalidate_vulkan_cache().await;
        let c = Arc::clone(&calls);
        let (empty_ok, empty_probed) = catalog
            .resolve_cached_vulkan(new_exe.clone(), false, move |_| async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(Vec::new())
            })
            .await;
        assert!(empty_ok.is_empty());
        assert!(empty_probed);
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        let (empty_hit, empty_hit_probed) = catalog
            .resolve_cached_vulkan(new_exe, false, |_| async {
                panic!("clean 0-GPU probe result should be cached");
            })
            .await;
        assert!(empty_hit.is_empty());
        assert!(empty_hit_probed);
    }
}
