use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

use super::super::qwen_models::AssetSpec;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::asr) enum ArchiveFormat {
    Zip,
    #[serde(rename = "tar.gz")]
    TarGz,
}

#[derive(Clone, Deserialize)]
pub(in crate::asr) struct OwnedAssetSpec {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

impl OwnedAssetSpec {
    pub(in crate::asr) fn as_spec(&'static self) -> AssetSpec {
        AssetSpec {
            name: &self.name,
            bytes: self.bytes,
            sha256: &self.sha256,
        }
    }
}

#[derive(Clone)]
pub(in crate::asr) struct RuntimeAsset {
    pub os: String,
    pub arch: String,
    pub backend: String,
    pub version: String,
    pub url: String,
    pub format: ArchiveFormat,
    pub archive: OwnedAssetSpec,
    pub archive_root: Option<String>,
    pub executable: String,
    pub required_files: Vec<String>,
    pub licenses: Vec<OwnedAssetSpec>,
}

#[derive(Deserialize)]
struct RawLicense {
    name: String,
    bytes: u64,
    sha256: String,
    url: String,
}

#[derive(Deserialize)]
struct RawAsset {
    os: String,
    arch: String,
    backend: String,
    url: String,
    format: ArchiveFormat,
    archive_name: String,
    bytes: u64,
    sha256: String,
    archive_root: Option<String>,
    executable: String,
    required_files: Vec<String>,
    extra_licenses: Vec<OwnedAssetSpec>,
}

#[derive(Deserialize)]
struct RawManifest {
    version: String,
    license: RawLicense,
    assets: Vec<RawAsset>,
}

struct LoadedManifest {
    license: OwnedAssetSpec,
    license_url: String,
    assets: Vec<RuntimeAsset>,
}

static MANIFEST: OnceLock<LoadedManifest> = OnceLock::new();

fn manifest() -> &'static LoadedManifest {
    MANIFEST.get_or_init(|| {
        let raw: RawManifest =
            serde_json::from_str(include_str!("../../assets/llama-runtime.json"))
                .expect("valid bundled llama-runtime.json");
        let base_license = OwnedAssetSpec {
            name: raw.license.name,
            bytes: raw.license.bytes,
            sha256: raw.license.sha256,
        };
        let assets = raw
            .assets
            .into_iter()
            .map(|entry| {
                let mut licenses = Vec::with_capacity(1 + entry.extra_licenses.len());
                licenses.push(base_license.clone());
                licenses.extend(entry.extra_licenses);
                RuntimeAsset {
                    os: entry.os,
                    arch: entry.arch,
                    backend: entry.backend,
                    version: raw.version.clone(),
                    url: entry.url,
                    format: entry.format,
                    archive: OwnedAssetSpec {
                        name: entry.archive_name,
                        bytes: entry.bytes,
                        sha256: entry.sha256,
                    },
                    archive_root: entry.archive_root,
                    executable: entry.executable,
                    required_files: entry.required_files,
                    licenses,
                }
            })
            .collect();
        LoadedManifest {
            license: base_license,
            license_url: raw.license.url,
            assets,
        }
    })
}

#[cfg(test)]
pub(in crate::asr) fn version() -> &'static str {
    &manifest().assets[0].version
}

pub(in crate::asr) fn license() -> AssetSpec {
    manifest().license.as_spec()
}

pub(in crate::asr) fn license_url() -> &'static str {
    &manifest().license_url
}

pub(crate) fn probe_url() -> &'static str {
    &select("windows", "x86_64", "vulkan")
        .expect("windows/x86_64/vulkan runtime asset exists in manifest")
        .url
}

fn is_versioned_runtime_so(name: &str) -> bool {
    const STEMS: &[&str] = &[
        "libllama",
        "libllama-common",
        "libmtmd",
        "libggml",
        "libggml-base",
        "libllama-server-impl",
        "libggml-vulkan",
    ];
    let Some((stem, version)) = name.split_once(".so.") else {
        return false;
    };
    STEMS.contains(&stem)
        && !version.is_empty()
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_versioned_runtime_dylib(name: &str) -> bool {
    const STEMS: &[&str] = &[
        "libllama",
        "libllama-common",
        "libmtmd",
        "libggml",
        "libggml-base",
        "libllama-server-impl",
        "libggml-cpu",
        "libggml-metal",
        "libggml-blas",
        "libggml-rpc",
    ];
    let Some(prefix) = name.strip_suffix(".dylib") else {
        return false;
    };
    let Some((stem, version)) = prefix.split_once('.') else {
        return false;
    };
    STEMS.contains(&stem)
        && !version.is_empty()
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

pub(in crate::asr) fn select(
    os: &str,
    arch: &str,
    backend: &str,
) -> Result<&'static RuntimeAsset, String> {
    manifest()
        .assets
        .iter()
        .find(|asset| asset.os == os && asset.arch == arch && asset.backend == backend)
        .ok_or_else(|| format!("No managed Qwen runtime for {os}/{arch}/{backend}"))
}

pub(in crate::asr) fn current() -> Result<&'static RuntimeAsset, String> {
    if cfg!(target_os = "linux") && !cfg!(target_env = "gnu") {
        return Err("Managed Linux Qwen runtime requires glibc".into());
    }
    select(
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            "metal"
        } else if cfg!(windows) || cfg!(feature = "vulkan") {
            "vulkan"
        } else {
            "cpu"
        },
    )
}

impl RuntimeAsset {
    pub(in crate::asr) fn directory(&self, root: &Path) -> PathBuf {
        // Keep the existing Windows installation layout and reuse its marker.
        if self.os == "windows" {
            root.join(&self.version)
        } else {
            root.join(&self.os)
                .join(&self.arch)
                .join(&self.backend)
                .join(&self.version)
        }
    }

    pub(in crate::asr) fn runtime_file(&self, name: &str) -> bool {
        if self.required_files().any(|file| file == name) {
            return true;
        }
        if name.contains(['/', '\\']) {
            return false;
        }
        if self.os == "windows" {
            (name.starts_with("ggml-cpu-") && name.ends_with(".dll")) || name == "ggml-rpc.dll"
        } else if self.os == "macos" {
            is_versioned_runtime_dylib(name) || name == "libggml-rpc.dylib"
        } else {
            if is_versioned_runtime_so(name) {
                return true;
            }
            let variants: &[&str] = match self.arch.as_str() {
                "x86_64" => &[
                    "x64",
                    "sse42",
                    "sandybridge",
                    "ivybridge",
                    "haswell",
                    "skylakex",
                    "cascadelake",
                    "cannonlake",
                    "icelake",
                    "cooperlake",
                    "alderlake",
                    "sapphirerapids",
                    "piledriver",
                    "zen4",
                ],
                "aarch64" => &[
                    "armv8.0_1",
                    "armv8.2_1",
                    "armv8.2_2",
                    "armv8.2_3",
                    "armv8.6_1",
                    "armv8.6_2",
                    "armv9.2_1",
                    "armv9.2_2",
                ],
                _ => return false,
            };
            name.strip_prefix("libggml-cpu-")
                .and_then(|n| n.strip_suffix(".so"))
                .is_some_and(|variant| variants.contains(&variant))
        }
    }

    pub(in crate::asr) fn required_files(&self) -> impl Iterator<Item = &str> + '_ {
        self.required_files.iter().map(String::as_str)
    }
}
