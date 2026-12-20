use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const ORT_VERSION: &str = "1.24.4";
const WIN_X64_WHEEL_URL: &str = "https://files.pythonhosted.org/packages/88/ea/33814eb0ec96775eda4c1d30b0d86e91d7d2cd0d84c66d3915aef0e06fa3/onnxruntime_directml-1.24.4-cp312-cp312-win_amd64.whl";
const LINUX_X64_WHEEL_URL: &str = "https://files.pythonhosted.org/packages/6d/ab/5b68110e0460d73fad814d5bd11c7b1ddcce5c37b10177eb264d6a36e331/onnxruntime-1.24.4-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl";
const LINUX_AARCH64_WHEEL_URL: &str = "https://files.pythonhosted.org/packages/aa/60/c4d1c8043eb42f8a9aa9e931c8c293d289c48ff463267130eca97d13357f/onnxruntime-1.24.4-cp312-cp312-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl";
const MACOS_AARCH64_WHEEL_URL: &str = "https://files.pythonhosted.org/packages/d7/38/31db1b232b4ba960065a90c1506ad7a56995cd8482033184e97fadca17cc/onnxruntime-1.24.4-cp312-cp312-macosx_14_0_arm64.whl";

pub(crate) const PINNED_WHEEL_URLS: [&str; 4] = [
    WIN_X64_WHEEL_URL,
    LINUX_X64_WHEEL_URL,
    LINUX_AARCH64_WHEEL_URL,
    MACOS_AARCH64_WHEEL_URL,
];

pub(crate) fn probe_wheel_url() -> &'static str {
    CURRENT_SPEC
        .as_ref()
        .map(|spec| spec.url)
        .unwrap_or(WIN_X64_WHEEL_URL)
}

struct OrtAssetSpec {
    url: &'static str,
    sha256: &'static str,
    main_lib: &'static str,
    files: &'static [(&'static str, &'static str)],
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const CURRENT_SPEC: Option<OrtAssetSpec> = Some(OrtAssetSpec {
    url: WIN_X64_WHEEL_URL,
    sha256: "f2ecb68b7b7b259d2ef3112ae760149f9b5a1e7c0fbb73d539da6250a648a614",
    main_lib: "onnxruntime.dll",
    files: &[
        ("onnxruntime/capi/onnxruntime.dll", "onnxruntime.dll"),
        ("onnxruntime/capi/DirectML.dll", "DirectML.dll"),
        (
            "onnxruntime/capi/onnxruntime_providers_shared.dll",
            "onnxruntime_providers_shared.dll",
        ),
        ("onnxruntime/LICENSE", "LICENSE"),
    ],
});

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const CURRENT_SPEC: Option<OrtAssetSpec> = Some(OrtAssetSpec {
    url: LINUX_X64_WHEEL_URL,
    sha256: "0d640eb9f3782689b55cfa715094474cd5662f2f137be6a6f847a594b6e9705c",
    main_lib: "libonnxruntime.so.1.24.4",
    files: &[
        (
            "onnxruntime/capi/libonnxruntime.so.1.24.4",
            "libonnxruntime.so.1.24.4",
        ),
        (
            "onnxruntime/capi/libonnxruntime_providers_shared.so",
            "libonnxruntime_providers_shared.so",
        ),
        ("onnxruntime/LICENSE", "LICENSE"),
    ],
});

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const CURRENT_SPEC: Option<OrtAssetSpec> = Some(OrtAssetSpec {
    url: LINUX_AARCH64_WHEEL_URL,
    sha256: "1a5c5a544b22f90859c88617ecb30e161ee3349fcc73878854f43d77f00558b5",
    main_lib: "libonnxruntime.so.1.24.4",
    files: &[
        (
            "onnxruntime/capi/libonnxruntime.so.1.24.4",
            "libonnxruntime.so.1.24.4",
        ),
        (
            "onnxruntime/capi/libonnxruntime_providers_shared.so",
            "libonnxruntime_providers_shared.so",
        ),
        ("onnxruntime/LICENSE", "LICENSE"),
    ],
});

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const CURRENT_SPEC: Option<OrtAssetSpec> = Some(OrtAssetSpec {
    url: MACOS_AARCH64_WHEEL_URL,
    sha256: "cad1c2b3f455c55678ab2a8caa51fb420c25e6e3cf10f4c23653cdabedc8de78",
    main_lib: "libonnxruntime.1.24.4.dylib",
    files: &[
        (
            "onnxruntime/capi/libonnxruntime.1.24.4.dylib",
            "libonnxruntime.1.24.4.dylib",
        ),
        ("onnxruntime/LICENSE", "LICENSE"),
    ],
});

#[cfg(not(any(
    all(target_os = "windows", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "aarch64"),
    all(target_os = "macos", target_arch = "aarch64")
)))]
const CURRENT_SPEC: Option<OrtAssetSpec> = None;

static RUNTIME_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);
static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) fn set_runtime_dir(directory: PathBuf) {
    *RUNTIME_DIR.write().expect("ORT runtime dir lock") = Some(directory);
}

fn runtime_dir() -> PathBuf {
    RUNTIME_DIR
        .read()
        .expect("ORT runtime dir lock")
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("vrcs-onnxruntime"))
}

fn current_spec() -> Result<&'static OrtAssetSpec, String> {
    CURRENT_SPEC
        .as_ref()
        .ok_or_else(|| "ONNX Runtime download is unsupported on this platform".to_owned())
}

fn is_installed(directory: &Path, spec: &OrtAssetSpec) -> bool {
    let version = std::fs::read_to_string(directory.join(".version"));
    if version.as_deref().ok().map(str::trim) != Some(ORT_VERSION) {
        return false;
    }
    spec.files
        .iter()
        .all(|(_, target)| directory.join(target).is_file())
}

pub(crate) fn is_available() -> bool {
    resolve_existing_dylib().is_some()
}

fn resolve_existing_dylib() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return Some(path);
    }
    let spec = CURRENT_SPEC.as_ref()?;
    let managed = runtime_dir();
    if is_installed(&managed, spec) {
        return Some(managed.join(spec.main_lib));
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(spec.main_lib)))
        .filter(|path| path.is_file())
}

pub(crate) async fn ensure_installed(
    sources: &crate::downloads::DownloadSources,
) -> Result<PathBuf, String> {
    let _guard = INSTALL_LOCK.lock().await;
    if let Some(existing) = resolve_existing_dylib() {
        return Ok(existing);
    }
    let spec = current_spec()?;
    let directory = runtime_dir();
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|error| format!("Could not create ONNX Runtime directory: {error}"))?;

    let archive = directory.join("onnxruntime.whl.part");
    let _ = tokio::fs::remove_file(&archive).await;
    let client = crate::downloads::client_builder()
        .build()
        .map_err(|error| format!("Could not create ONNX Runtime download client: {error}"))?;
    let urls = sources.urls(spec.url).await;
    tracing::info!(version = ORT_VERSION, "downloading ONNX Runtime");
    let mut last_error = "No ONNX Runtime download source is available".to_string();
    let mut downloaded = false;
    for url in urls {
        match download_wheel(&client, &url, &archive, spec.sha256).await {
            Ok(()) => {
                downloaded = true;
                break;
            }
            Err(error) => {
                let _ = tokio::fs::remove_file(&archive).await;
                tracing::warn!(%error, "ONNX Runtime download source failed");
                last_error = error;
            }
        }
    }
    if !downloaded {
        return Err(last_error);
    }

    let extract_dir = directory.clone();
    let extract_archive = archive.clone();
    let result = tokio::task::spawn_blocking(move || {
        extract_wheel(&extract_archive, &extract_dir, spec)?;
        std::fs::write(extract_dir.join(".version"), ORT_VERSION)
            .map_err(|error| format!("Could not record ONNX Runtime version: {error}"))
    })
    .await
    .map_err(|error| format!("ONNX Runtime extraction failed: {error}"))?;
    let _ = tokio::fs::remove_file(&archive).await;
    result?;

    tracing::info!(version = ORT_VERSION, "ONNX Runtime ready");
    Ok(directory.join(spec.main_lib))
}

async fn download_wheel(
    client: &reqwest::Client,
    url: &str,
    archive: &Path,
    expected_sha256: &str,
) -> Result<(), String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Could not download ONNX Runtime: {}", error.without_url()))?
        .error_for_status()
        .map_err(|error| {
            format!(
                "ONNX Runtime download was rejected: {}",
                error.without_url()
            )
        })?;

    let mut file = tokio::fs::File::create(archive)
        .await
        .map_err(|error| format!("Could not create ONNX Runtime archive file: {error}"))?;
    let mut stream = response.bytes_stream();
    let mut digest = Sha256::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            format!(
                "ONNX Runtime download was interrupted: {}",
                error.without_url()
            )
        })?;
        digest.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("Could not write ONNX Runtime archive: {error}"))?;
    }
    file.sync_all()
        .await
        .map_err(|error| format!("Could not save ONNX Runtime archive: {error}"))?;
    drop(file);

    if crate::hex_lower(digest.finalize()) != expected_sha256 {
        return Err("ONNX Runtime archive failed SHA-256 verification".into());
    }
    Ok(())
}

fn extract_wheel(archive_path: &Path, directory: &Path, spec: &OrtAssetSpec) -> Result<(), String> {
    let file = std::fs::File::open(archive_path)
        .map_err(|error| format!("Could not open ONNX Runtime archive: {error}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("Could not read ONNX Runtime archive: {error}"))?;

    for (entry_name, target_name) in spec.files {
        let mut entry = archive
            .by_name(entry_name)
            .map_err(|error| format!("Missing {entry_name} in ONNX Runtime archive: {error}"))?;
        let target = directory.join(target_name);
        let temp = directory.join(format!("{target_name}.tmp"));
        let mut out = std::fs::File::create(&temp)
            .map_err(|error| format!("Could not create {target_name}: {error}"))?;
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let read = entry
                .read(&mut buffer)
                .map_err(|error| format!("Could not read {entry_name}: {error}"))?;
            if read == 0 {
                break;
            }
            use std::io::Write;
            out.write_all(&buffer[..read])
                .map_err(|error| format!("Could not write {target_name}: {error}"))?;
        }
        out.sync_all()
            .map_err(|error| format!("Could not flush {target_name}: {error}"))?;
        drop(out);
        #[cfg(unix)]
        if target_name.contains(".so") || target_name.ends_with(".dylib") {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755));
        }
        std::fs::rename(&temp, &target)
            .map_err(|error| format!("Could not install {target_name}: {error}"))?;
    }
    Ok(())
}

pub(crate) fn environment() -> ort::Result<ort::environment::Environment> {
    static ENV: Mutex<Option<ort::environment::Environment>> = Mutex::new(None);
    let mut guard = ENV
        .lock()
        .map_err(|_| ort::Error::new("ONNX Runtime environment lock poisoned"))?;
    if let Some(env) = guard.as_ref() {
        return Ok(env.clone());
    }
    let dylib_path =
        resolve_existing_dylib().ok_or_else(|| ort::Error::new("ONNX Runtime is not installed"))?;
    #[cfg(windows)]
    {
        use std::sync::OnceLock;
        static PRELOADED_DML: OnceLock<libloading::Library> = OnceLock::new();
        if PRELOADED_DML.get().is_none()
            && let Some(dml_path) = dylib_path
                .parent()
                .map(|dir| dir.join("DirectML.dll"))
                .filter(|path| path.is_file())
        {
            match unsafe { libloading::Library::new(&dml_path) } {
                Ok(lib) => {
                    let _ = PRELOADED_DML.set(lib);
                }
                Err(error) => {
                    tracing::warn!("Failed to preload {}: {error}", dml_path.display());
                }
            }
        }
    }
    let builder =
        ort::init_from(&dylib_path).map_err(|error| ort::Error::new(error.to_string()))?;
    let env = builder.with_name("vrcs").build()?;
    *guard = Some(env.clone());
    Ok(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_check_requires_matching_version_and_files() {
        const FALLBACK_SPEC: OrtAssetSpec = OrtAssetSpec {
            url: "",
            sha256: "",
            main_lib: "libonnxruntime.dylib",
            files: &[
                (
                    "onnxruntime/capi/libonnxruntime.dylib",
                    "libonnxruntime.dylib",
                ),
                ("onnxruntime/LICENSE", "LICENSE"),
            ],
        };
        let spec = CURRENT_SPEC.as_ref().unwrap_or(&FALLBACK_SPEC);
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_installed(dir.path(), spec));

        std::fs::write(dir.path().join(".version"), ORT_VERSION).unwrap();
        assert!(!is_installed(dir.path(), spec));

        for (_, name) in spec.files {
            std::fs::write(dir.path().join(name), b"stub").unwrap();
        }
        assert!(is_installed(dir.path(), spec));
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[tokio::test]
    #[ignore = "downloads pinned ONNX Runtime wheel and initializes ort environment"]
    async fn real_ort_runtime_installs_and_initializes() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let previous = RUNTIME_DIR.read().expect("ORT runtime dir lock").clone();
        set_runtime_dir(dir.path().to_path_buf());
        let sources = crate::downloads::DownloadSources::default();
        let dylib_path = ensure_installed(&sources).await.unwrap();
        assert!(dylib_path.is_file());
        assert_eq!(
            std::fs::metadata(&dylib_path).unwrap().permissions().mode() & 0o777,
            0o755
        );
        let env = ort::init_from(&dylib_path)
            .unwrap()
            .with_name("vrcs-ort-smoke")
            .build()
            .unwrap();
        drop(env);
        *RUNTIME_DIR.write().expect("ORT runtime dir lock") = previous;
    }
}
