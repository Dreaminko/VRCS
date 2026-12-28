use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::asr::paths_equivalent;

pub const JA_SUDACHI_ASSET_ID: &str = "ja-sudachi";
const JA_SUDACHI_LANGUAGE: &str = "ja";
const WHL_URL: &str = crate::downloads::SUDACHIDICT_CORE_WHEEL_URL;
const WHL_BYTES: u64 = 76_937_301;
const WHL_SHA256: &str = "6d7774b518e64c88a0578975d569590b3dae3b3c834f166486aa611879ee9d98";
const DIC_ENTRY_NAME: &str = "sudachidict_core/resources/system.dic";
const DIC_FILENAME: &str = "system.dic";
const DIC_BYTES: u64 = 202_236_003;
const DIC_SHA256: &str = "e815659f6ad6f6118725103d47d317d660276ff3a15f668f8fc123ec3c4e6646";
const VERSION_FILENAME: &str = "version.txt";
const VERSION_MARKER: &str = "v1:e815659f6ad6f6118725103d47d317d660276ff3a15f668f8fc123ec3c4e6646";
const MAX_EXTRACTED_BYTES: u64 = 350 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RubyAssetState {
    Missing,
    Downloading,
    Ready,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RubyAssetStatus {
    pub id: String,
    pub language: String,
    pub state: RubyAssetState,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub disk_bytes: u64,
    pub error: Option<String>,
}

type VerifiedDicKey = (PathBuf, u64, SystemTime);
type StateHook = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct RubyAssets {
    root_dir: Arc<RwLock<PathBuf>>,
    status: Arc<RwLock<RubyAssetStatus>>,
    prepare_lock: Arc<tokio::sync::Mutex<()>>,
    download_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    sources: Arc<crate::downloads::DownloadSources>,
    verified_cache: Arc<Mutex<Option<VerifiedDicKey>>>,
    on_state_change: Option<StateHook>,
}

impl RubyAssets {
    pub(crate) fn new(
        root_dir: PathBuf,
        sources: Arc<crate::downloads::DownloadSources>,
        on_state_change: Option<StateHook>,
    ) -> Self {
        let initial_ready = fast_check_installed(&package_dir(&root_dir));
        let status = RubyAssetStatus {
            id: JA_SUDACHI_ASSET_ID.into(),
            language: JA_SUDACHI_LANGUAGE.into(),
            state: if initial_ready {
                RubyAssetState::Ready
            } else {
                RubyAssetState::Missing
            },
            downloaded_bytes: if initial_ready { WHL_BYTES } else { 0 },
            total_bytes: WHL_BYTES,
            disk_bytes: if initial_ready { DIC_BYTES } else { 0 },
            error: None,
        };
        Self {
            root_dir: Arc::new(RwLock::new(root_dir)),
            status: Arc::new(RwLock::new(status)),
            prepare_lock: Arc::new(tokio::sync::Mutex::new(())),
            download_task: Arc::new(Mutex::new(None)),
            sources,
            verified_cache: Arc::new(Mutex::new(None)),
            on_state_change,
        }
    }

    pub(crate) fn root_dir(&self) -> PathBuf {
        self.root_dir.read().expect("ruby root_dir lock").clone()
    }

    pub(crate) fn system_dic_path(&self) -> PathBuf {
        package_dir(&self.root_dir()).join(DIC_FILENAME)
    }

    pub(crate) fn is_ready_fast(&self) -> bool {
        fast_check_installed(&package_dir(&self.root_dir()))
    }

    pub(crate) fn snapshot(&self) -> RubyAssetStatus {
        self.status.read().expect("ruby status lock").clone()
    }

    pub(crate) async fn status(&self) -> Result<RubyAssetStatus, String> {
        let Ok(_guard) = self.prepare_lock.try_lock() else {
            return Ok(self.snapshot());
        };
        if matches!(
            self.snapshot().state,
            RubyAssetState::Missing | RubyAssetState::Error | RubyAssetState::Ready
        ) {
            let assets = self.clone();
            let verified = tokio::task::spawn_blocking(move || assets.verify_installed())
                .await
                .map_err(|error| {
                    format!("Ruby dictionary verification worker failed: {error}")
                })??;
            let mut status = self.status.write().expect("ruby status lock");
            if verified {
                status.state = RubyAssetState::Ready;
                status.downloaded_bytes = WHL_BYTES;
                status.disk_bytes = DIC_BYTES;
                status.error = None;
            } else if status.state == RubyAssetState::Ready {
                status.state = RubyAssetState::Missing;
                status.downloaded_bytes = 0;
                status.disk_bytes = 0;
            }
        }
        Ok(self.snapshot())
    }

    pub(crate) fn start_download(&self) -> Result<RubyAssetStatus, String> {
        let Ok(guard) = self.prepare_lock.clone().try_lock_owned() else {
            return Ok(self.snapshot());
        };
        {
            let mut status = self.status.write().expect("ruby status lock");
            if status.state == RubyAssetState::Ready && self.is_ready_fast() {
                return Ok(status.clone());
            }
            status.state = RubyAssetState::Downloading;
            status.downloaded_bytes = 0;
            status.error = None;
        }
        let assets = self.clone();
        let task = tokio::spawn(async move {
            struct PanicGuard<'a> {
                assets: &'a RubyAssets,
                disarmed: bool,
            }
            impl Drop for PanicGuard<'_> {
                fn drop(&mut self) {
                    if self.disarmed {
                        return;
                    }
                    let mut status = self
                        .assets
                        .status
                        .write()
                        .unwrap_or_else(|error| error.into_inner());
                    if status.state == RubyAssetState::Downloading {
                        status.state = RubyAssetState::Error;
                        status.error =
                            Some("Ruby dictionary download terminated unexpectedly".into());
                    }
                }
            }

            let _guard = guard;
            let mut panic_guard = PanicGuard {
                assets: &assets,
                disarmed: false,
            };
            let result = assets.download_and_install().await;
            let ready = result.is_ok();
            {
                let mut status = assets
                    .status
                    .write()
                    .unwrap_or_else(|error| error.into_inner());
                match result {
                    Ok(()) => {
                        status.state = RubyAssetState::Ready;
                        status.downloaded_bytes = WHL_BYTES;
                        status.disk_bytes = DIC_BYTES;
                        status.error = None;
                    }
                    Err(error) => {
                        status.state = RubyAssetState::Error;
                        status.error = Some(error);
                    }
                }
            }
            panic_guard.disarmed = true;
            if ready && let Some(hook) = &assets.on_state_change {
                hook(true);
            }
        });
        *self.download_task.lock().expect("ruby download lock") = Some(task);
        Ok(self.snapshot())
    }

    pub(crate) async fn cancel_download(&self) -> RubyAssetStatus {
        let task = self
            .download_task
            .lock()
            .expect("ruby download lock")
            .take();
        if let Some(task) = task.filter(|t| !t.is_finished()) {
            task.abort();
            let _ = task.await;
            let root = self.root_dir();
            let _ = tokio::fs::remove_file(download_tmp_path(&root)).await;
            let _ = tokio::fs::remove_dir_all(staging_dir(&root)).await;
            let ready = self.is_ready_fast();
            let mut status = self.status.write().expect("ruby status lock");
            status.state = if ready {
                RubyAssetState::Ready
            } else {
                RubyAssetState::Missing
            };
            status.downloaded_bytes = if ready { WHL_BYTES } else { 0 };
            status.disk_bytes = if ready { DIC_BYTES } else { 0 };
            status.error = None;
        }
        self.snapshot()
    }

    pub(crate) async fn delete<F>(&self, before_remove: F) -> Result<RubyAssetStatus, String>
    where
        F: FnOnce() -> Result<(), String> + Send + 'static,
    {
        let _guard = self
            .prepare_lock
            .try_lock()
            .map_err(|_| "Ruby dictionary is being downloaded or verified")?;
        let root = self.root_dir();
        let assets = self.clone();
        tokio::task::spawn_blocking(move || {
            before_remove()?;
            assets.clear_verified_cache();
            remove_if_exists(&download_tmp_path(&root))?;
            remove_dir_if_exists(&staging_dir(&root))?;
            remove_dir_if_exists(&package_dir(&root))?;
            Ok::<(), String>(())
        })
        .await
        .map_err(|error| format!("Ruby dictionary delete worker failed: {error}"))??;

        {
            let mut status = self.status.write().expect("ruby status lock");
            status.state = RubyAssetState::Missing;
            status.downloaded_bytes = 0;
            status.disk_bytes = 0;
            status.error = None;
        }
        if let Some(hook) = &self.on_state_change {
            hook(false);
        }
        Ok(self.snapshot())
    }

    pub(crate) async fn move_directory<F>(
        &self,
        destination: PathBuf,
        before_move: F,
    ) -> Result<(), String>
    where
        F: FnOnce() -> Result<(), String> + Send + 'static,
    {
        let _guard = self
            .prepare_lock
            .try_lock()
            .map_err(|_| "Ruby dictionary is being downloaded or verified")?;
        let current = self.root_dir();
        let assets = self.clone();
        let dest_clone = destination.clone();
        let ready = tokio::task::spawn_blocking(move || {
            before_move()?;
            if current != dest_clone {
                migrate_ruby_directory(&current, &dest_clone)?;
                *assets.root_dir.write().expect("ruby root_dir lock") = dest_clone;
            }
            assets.clear_verified_cache();
            assets.verify_installed()
        })
        .await
        .map_err(|error| format!("Ruby directory migration task failed: {error}"))??;

        {
            let mut status = self.status.write().expect("ruby status lock");
            status.state = if ready {
                RubyAssetState::Ready
            } else {
                RubyAssetState::Missing
            };
            status.downloaded_bytes = if ready { WHL_BYTES } else { 0 };
            status.disk_bytes = if ready { DIC_BYTES } else { 0 };
            status.error = None;
        }
        if let Some(hook) = &self.on_state_change {
            hook(ready);
        }
        Ok(())
    }

    fn clear_verified_cache(&self) {
        *self.verified_cache.lock().expect("ruby cache lock") = None;
    }

    pub(crate) fn verify_installed(&self) -> Result<bool, String> {
        let pkg = package_dir(&self.root_dir());
        if !fast_check_installed(&pkg) {
            return Ok(false);
        }
        let dic_path = pkg.join(DIC_FILENAME);
        let metadata = match dic_path.metadata() {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(format!("Could not inspect Sudachi system.dic: {error}")),
        };
        let modified = metadata.modified().ok();
        if let Some(modified) = modified
            && self
                .verified_cache
                .lock()
                .expect("ruby cache lock")
                .as_ref()
                .is_some_and(|(cached_path, bytes, cached_mod)| {
                    cached_path == &dic_path && *bytes == DIC_BYTES && *cached_mod == modified
                })
        {
            return Ok(true);
        }
        let valid = verify_sha256_and_size(&dic_path, DIC_BYTES, DIC_SHA256)?;
        if valid && let Some(modified) = modified {
            *self.verified_cache.lock().expect("ruby cache lock") =
                Some((dic_path, DIC_BYTES, modified));
        }
        Ok(valid)
    }

    async fn download_and_install(&self) -> Result<(), String> {
        let check_self = self.clone();
        if tokio::task::spawn_blocking(move || check_self.verify_installed())
            .await
            .map_err(|error| format!("Ruby dictionary verification failed: {error}"))??
        {
            return Ok(());
        }

        let root = self.root_dir();
        tokio::fs::create_dir_all(&root)
            .await
            .map_err(|error| format!("Could not create Ruby model directory: {error}"))?;

        let tmp_wheel = download_tmp_path(&root);
        let _ = tokio::fs::remove_file(&tmp_wheel).await;

        let client = crate::downloads::client_builder()
            .build()
            .map_err(|error| format!("Could not build Ruby dictionary download client: {error}"))?;
        let urls = self.sources.urls(WHL_URL).await;
        self.download_wheel_from_sources(&client, &urls, &tmp_wheel)
            .await?;

        let root_for_extract = root.clone();
        let wheel_for_extract = tmp_wheel.clone();
        let extract_res = tokio::task::spawn_blocking(move || {
            install_wheel_to_package_dir(&wheel_for_extract, &root_for_extract)
        })
        .await
        .map_err(|error| format!("Ruby dictionary extraction worker failed: {error}"))?;

        let _ = tokio::fs::remove_file(&tmp_wheel).await;
        extract_res?;

        if let Ok(meta) = self.system_dic_path().metadata()
            && let Ok(modified) = meta.modified()
        {
            *self.verified_cache.lock().expect("ruby cache lock") =
                Some((self.system_dic_path(), DIC_BYTES, modified));
        }
        Ok(())
    }

    async fn download_wheel_from_sources(
        &self,
        client: &reqwest::Client,
        urls: &[String],
        destination: &Path,
    ) -> Result<(), String> {
        let mut last_error = "No SudachiDict download source is available".to_owned();
        for url in urls {
            self.status
                .write()
                .expect("ruby status lock")
                .downloaded_bytes = 0;
            match self.download_single_wheel(client, url, destination).await {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let _ = tokio::fs::remove_file(destination).await;
                    tracing::warn!(%error, "SudachiDict download source failed");
                    last_error = error;
                }
            }
        }
        Err(last_error)
    }

    async fn download_single_wheel(
        &self,
        client: &reqwest::Client,
        url: &str,
        destination: &Path,
    ) -> Result<(), String> {
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|error| {
                format!(
                    "Could not download SudachiDict wheel: {}",
                    error.without_url()
                )
            })?
            .error_for_status()
            .map_err(|error| {
                format!(
                    "SudachiDict wheel download was rejected: {}",
                    error.without_url()
                )
            })?;
        if response
            .content_length()
            .is_some_and(|bytes| bytes != WHL_BYTES)
        {
            return Err("SudachiDict wheel has an unexpected file size".into());
        }

        let mut file = tokio::fs::File::create(destination)
            .await
            .map_err(|error| format!("Could not create temporary SudachiDict file: {error}"))?;
        let mut stream = response.bytes_stream();
        let mut received = 0u64;
        let mut digest = Sha256::new();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| {
                format!(
                    "SudachiDict download was interrupted: {}",
                    error.without_url()
                )
            })?;
            received += chunk.len() as u64;
            if received > WHL_BYTES {
                return Err("SudachiDict download exceeds expected wheel size".into());
            }
            digest.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|error| format!("Could not write SudachiDict wheel: {error}"))?;
            self.status
                .write()
                .expect("ruby status lock")
                .downloaded_bytes = received;
        }
        file.flush()
            .await
            .map_err(|error| format!("Could not flush SudachiDict wheel: {error}"))?;
        if received != WHL_BYTES || crate::hex_lower(digest.finalize()) != WHL_SHA256 {
            return Err("SudachiDict wheel failed SHA-256 integrity verification".into());
        }
        file.sync_all()
            .await
            .map_err(|error| format!("Could not sync SudachiDict wheel: {error}"))?;
        Ok(())
    }
}

fn package_dir(root: &Path) -> PathBuf {
    root.join(JA_SUDACHI_ASSET_ID)
}

fn staging_dir(root: &Path) -> PathBuf {
    root.join(format!("{JA_SUDACHI_ASSET_ID}.staging"))
}

fn download_tmp_path(root: &Path) -> PathBuf {
    root.join(format!("{JA_SUDACHI_ASSET_ID}.download.tmp"))
}

fn fast_check_installed(pkg_dir: &Path) -> bool {
    let Ok(version) = std::fs::read_to_string(pkg_dir.join(VERSION_FILENAME)) else {
        return false;
    };
    if version.trim() != VERSION_MARKER {
        return false;
    }
    pkg_dir
        .join(DIC_FILENAME)
        .metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() == DIC_BYTES)
}

fn verify_sha256_and_size(
    path: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
) -> Result<bool, String> {
    let metadata = match path.metadata() {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Could not inspect {}: {error}", path.display())),
    };
    if !metadata.is_file() || metadata.len() != expected_bytes {
        return Ok(false);
    }
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not hash {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(crate::hex_lower(digest.finalize()) == expected_sha256)
}

pub(crate) fn install_wheel_to_package_dir(wheel_path: &Path, root: &Path) -> Result<(), String> {
    install_wheel_with_limits(
        wheel_path,
        root,
        DIC_BYTES,
        DIC_SHA256,
        VERSION_MARKER,
        MAX_EXTRACTED_BYTES,
    )
}

fn install_wheel_with_limits(
    wheel_path: &Path,
    root: &Path,
    expected_dic_bytes: u64,
    expected_dic_sha256: &str,
    version_marker: &str,
    max_extracted_bytes: u64,
) -> Result<(), String> {
    let staging = staging_dir(root);
    remove_dir_if_exists(&staging)?;
    std::fs::create_dir_all(&staging)
        .map_err(|error| format!("Could not create SudachiDict staging directory: {error}"))?;

    let result = (|| -> Result<(), String> {
        let file = std::fs::File::open(wheel_path)
            .map_err(|error| format!("Could not open SudachiDict wheel: {error}"))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("Could not read SudachiDict wheel zip: {error}"))?;

        let mut total_extracted = 0u64;
        let mut found_dic = false;

        for idx in 0..archive.len() {
            let mut entry = archive
                .by_index(idx)
                .map_err(|error| format!("Invalid zip entry in SudachiDict wheel: {error}"))?;
            if entry.is_dir() {
                continue;
            }
            let entry_name = entry
                .name()
                .map_err(|error| format!("Invalid zip entry name in SudachiDict wheel: {error}"))?
                .replace('\\', "/");
            let target_filename = if entry_name == DIC_ENTRY_NAME {
                found_dic = true;
                DIC_FILENAME.to_owned()
            } else if let Some(base) = entry_name.rsplit('/').next()
                && (base.starts_with("LICENSE") || base == "LEGAL")
                && !base.contains("..")
            {
                base.to_owned()
            } else {
                continue;
            };

            let is_dic = target_filename == DIC_FILENAME;
            let dest_path = staging.join(&target_filename);
            let mut out = std::fs::File::create(&dest_path)
                .map_err(|error| format!("Could not create {target_filename}: {error}"))?;
            let mut digest = Sha256::new();
            let mut entry_bytes = 0u64;
            let mut buffer = [0u8; 64 * 1024];

            loop {
                let count = entry
                    .read(&mut buffer)
                    .map_err(|error| format!("Could not extract {entry_name}: {error}"))?;
                if count == 0 {
                    break;
                }
                entry_bytes += count as u64;
                total_extracted += count as u64;
                if total_extracted > max_extracted_bytes {
                    return Err("SudachiDict wheel exceeded extraction size limit".into());
                }
                if is_dic && entry_bytes > expected_dic_bytes {
                    return Err("SudachiDict system.dic exceeded expected size".into());
                }
                if is_dic {
                    digest.update(&buffer[..count]);
                }
                out.write_all(&buffer[..count])
                    .map_err(|error| format!("Could not write {target_filename}: {error}"))?;
            }
            out.sync_all()
                .map_err(|error| format!("Could not sync {target_filename}: {error}"))?;
            if is_dic
                && (entry_bytes != expected_dic_bytes
                    || crate::hex_lower(digest.finalize()) != expected_dic_sha256)
            {
                return Err("SudachiDict system.dic failed SHA-256 verification".into());
            }
        }

        if !found_dic {
            return Err("SudachiDict wheel does not contain system.dic".into());
        }

        std::fs::write(staging.join(VERSION_FILENAME), version_marker)
            .map_err(|error| format!("Could not write SudachiDict version marker: {error}"))?;

        let final_dir = package_dir(root);
        remove_dir_if_exists(&final_dir)?;
        std::fs::rename(&staging, &final_dir)
            .map_err(|error| format!("Could not activate SudachiDict package: {error}"))?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

fn migrate_ruby_directory(source: &Path, destination: &Path) -> Result<(), String> {
    if source == destination || !source.exists() {
        return Ok(());
    }
    let source_meta = std::fs::symlink_metadata(source).map_err(|error| error.to_string())?;
    if !source_meta.is_dir() || source_meta.file_type().is_symlink() {
        return Err("Ruby model source is not a managed directory".into());
    }
    if destination.exists() && paths_equivalent(source, destination) {
        return Ok(());
    }

    let src_pkg = package_dir(source);
    let dst_pkg = package_dir(destination);
    if !src_pkg.exists() {
        let _ = remove_if_exists(&download_tmp_path(source));
        let _ = remove_dir_if_exists(&staging_dir(source));
        remove_empty_directory(source);
        return Ok(());
    }

    if destination.exists() {
        let dst_meta = std::fs::symlink_metadata(destination).map_err(|error| error.to_string())?;
        if !dst_meta.is_dir() || dst_meta.file_type().is_symlink() {
            return Err("Ruby model destination is not a managed directory".into());
        }
        if dst_pkg.exists() {
            if fast_check_installed(&dst_pkg)
                && verify_sha256_and_size(&dst_pkg.join(DIC_FILENAME), DIC_BYTES, DIC_SHA256)?
            {
                remove_dir_if_exists(&src_pkg)?;
                remove_if_exists(&download_tmp_path(source))?;
                remove_dir_if_exists(&staging_dir(source))?;
                remove_empty_directory(source);
                return Ok(());
            }
            return Err("Ruby model destination contains incomplete ja-sudachi files".into());
        }
    }

    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    move_directory_with_fallback(&src_pkg, &dst_pkg)?;
    let _ = remove_if_exists(&download_tmp_path(source));
    let _ = remove_dir_if_exists(&staging_dir(source));
    remove_empty_directory(source);
    Ok(())
}

fn move_directory_with_fallback(source: &Path, destination: &Path) -> Result<(), String> {
    match std::fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::CrossesDevices | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            std::fs::create_dir_all(destination).map_err(|e| e.to_string())?;
            for entry in std::fs::read_dir(source).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let src_file = entry.path();
                if src_file.is_file() {
                    let dst_file = destination.join(entry.file_name());
                    if let Err(copy_err) = std::fs::copy(&src_file, &dst_file) {
                        let _ = std::fs::remove_dir_all(destination);
                        return Err(format!(
                            "Could not copy Ruby dictionary file {}: {copy_err}",
                            src_file.display()
                        ));
                    }
                }
            }
            std::fs::remove_dir_all(source).map_err(|e| {
                format!(
                    "Could not remove old Ruby dictionary directory {}: {e}",
                    source.display()
                )
            })
        }
        Err(error) => Err(format!(
            "Could not move Ruby dictionary from {} to {}: {error}",
            source.display(),
            destination.display()
        )),
    }
}

fn remove_if_exists(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not delete {}: {error}", path.display())),
    }
}

fn remove_dir_if_exists(path: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not remove {}: {error}", path.display())),
    }
}

fn remove_empty_directory(path: &Path) {
    if std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none()) {
        let _ = std::fs::remove_dir(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_whitelist_extraction_installs_dic_license_and_version_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let wheel_path = dir.path().join("mock.whl");
        let dic_bytes = b"fake-sudachi-v1-dic-payload";
        let dic_hash = crate::hex_lower(Sha256::digest(dic_bytes));

        {
            let file = std::fs::File::create(&wheel_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("sudachidict_core/__init__.py", opts)
                .unwrap();
            zip.write_all(b"# ignored python code").unwrap();
            zip.start_file(DIC_ENTRY_NAME, opts).unwrap();
            zip.write_all(dic_bytes).unwrap();
            zip.start_file(
                "sudachidict_core-20261015.dist-info/licenses/LICENSE-2.0.txt",
                opts,
            )
            .unwrap();
            zip.write_all(b"Apache-2.0").unwrap();
            zip.finish().unwrap();
        }

        let root = dir.path().join("ruby");
        let marker = format!("v1:{dic_hash}");
        install_wheel_with_limits(
            &wheel_path,
            &root,
            dic_bytes.len() as u64,
            &dic_hash,
            &marker,
            1024,
        )
        .unwrap();

        let pkg = package_dir(&root);
        assert_eq!(std::fs::read(pkg.join(DIC_FILENAME)).unwrap(), dic_bytes);
        assert_eq!(
            std::fs::read_to_string(pkg.join("LICENSE-2.0.txt")).unwrap(),
            "Apache-2.0"
        );
        assert_eq!(
            std::fs::read_to_string(pkg.join(VERSION_FILENAME)).unwrap(),
            marker
        );
        assert!(!pkg.join("__init__.py").exists());

        // Extraction cap rejection cleans up staging without touching installed files.
        let err = install_wheel_with_limits(
            &wheel_path,
            &root,
            dic_bytes.len() as u64,
            &dic_hash,
            &marker,
            10,
        )
        .unwrap_err();
        assert!(err.contains("size limit"));
        assert!(!staging_dir(&root).exists());
        assert!(pkg.join(DIC_FILENAME).is_file());
    }

    #[tokio::test]
    async fn delete_unmaps_windows_file_handle_before_removing_files() {
        use memmap2::Mmap;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ruby");
        let pkg = package_dir(&root);
        std::fs::create_dir_all(&pkg).unwrap();
        let dic_path = pkg.join(DIC_FILENAME);
        std::fs::write(&dic_path, b"mapped-dictionary-bytes").unwrap();
        std::fs::write(pkg.join(VERSION_FILENAME), "v1:test").unwrap();

        let file = std::fs::File::open(&dic_path).unwrap();
        let mmap = Arc::new(Mutex::new(Some(unsafe { Mmap::map(&file) }.unwrap())));
        drop(file);

        let assets = RubyAssets::new(
            root.clone(),
            Arc::new(crate::downloads::DownloadSources::default()),
            None,
        );
        let mmap_for_drop = Arc::clone(&mmap);
        let status = assets
            .delete(move || {
                let _ = mmap_for_drop.lock().unwrap().take();
                Ok(())
            })
            .await
            .unwrap();

        assert_eq!(status.state, RubyAssetState::Missing);
        assert!(!pkg.exists());
    }

    #[tokio::test]
    async fn move_directory_unmaps_handle_and_migrates_files() {
        use memmap2::Mmap;

        let dir = tempfile::tempdir().unwrap();
        let old_root = dir.path().join("old_ruby");
        let new_root = dir.path().join("new_ruby");
        let old_pkg = package_dir(&old_root);
        std::fs::create_dir_all(&old_pkg).unwrap();
        let dic_path = old_pkg.join(DIC_FILENAME);
        std::fs::write(&dic_path, b"mapped-dictionary-bytes").unwrap();
        std::fs::write(old_pkg.join(VERSION_FILENAME), "v1:test").unwrap();

        let file = std::fs::File::open(&dic_path).unwrap();
        let mmap = Arc::new(Mutex::new(Some(unsafe { Mmap::map(&file) }.unwrap())));
        drop(file);

        let assets = RubyAssets::new(
            old_root.clone(),
            Arc::new(crate::downloads::DownloadSources::default()),
            None,
        );
        let mmap_for_drop = Arc::clone(&mmap);
        assets
            .move_directory(new_root.clone(), move || {
                let _ = mmap_for_drop.lock().unwrap().take();
                Ok(())
            })
            .await
            .unwrap();

        assert!(!old_pkg.exists());
        assert_eq!(
            std::fs::read(package_dir(&new_root).join(DIC_FILENAME)).unwrap(),
            b"mapped-dictionary-bytes"
        );
        assert_eq!(assets.root_dir(), new_root);
    }
}
