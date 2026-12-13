use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;
use tokio::io::AsyncWriteExt;

use crate::asr::paths_equivalent;

struct Asset {
    name: &'static str,
    url: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const ASSETS: [Asset; 3] = [
    Asset {
        name: "det.onnx",
        url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx",
        bytes: 9_880_512,
        sha256: "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
    },
    Asset {
        name: "rec.onnx",
        url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx",
        bytes: 21_159_378,
        sha256: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
    },
    Asset {
        name: "dict.txt",
        url: "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/b03f46425e8ff4442b268ce449e3eef758146cd4/ppocr/utils/dict/ppocrv6_dict.txt",
        bytes: 74_947,
        sha256: "b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelState {
    Missing,
    Downloading,
    Ready,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelStatus {
    pub state: ModelState,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
}

type VerifiedAssetKey = (PathBuf, u64, SystemTime);

#[derive(Clone)]
pub(super) struct ModelAssets {
    directory: Arc<RwLock<PathBuf>>,
    status: Arc<RwLock<ModelStatus>>,
    prepare_lock: Arc<tokio::sync::Mutex<()>>,
    download_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    sources: Arc<crate::downloads::DownloadSources>,
    verified_cache: Arc<Mutex<HashMap<&'static str, VerifiedAssetKey>>>,
}

impl ModelAssets {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory: Arc::new(RwLock::new(directory)),
            status: Arc::new(RwLock::new(ModelStatus {
                state: ModelState::Missing,
                downloaded_bytes: 0,
                total_bytes: ASSETS.iter().map(|asset| asset.bytes).sum(),
                error: None,
            })),
            prepare_lock: Arc::new(tokio::sync::Mutex::new(())),
            download_task: Default::default(),
            sources: Arc::new(crate::downloads::DownloadSources::new(Default::default())),
            verified_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_download_sources(
        mut self,
        sources: Arc<crate::downloads::DownloadSources>,
    ) -> Self {
        self.sources = sources;
        self
    }

    pub(super) fn download_sources(&self) -> &crate::downloads::DownloadSources {
        &self.sources
    }

    pub fn snapshot(&self) -> ModelStatus {
        self.status.read().expect("OCR status lock").clone()
    }

    pub(super) fn directory(&self) -> PathBuf {
        self.directory.read().expect("OCR directory lock").clone()
    }

    pub(super) fn move_directory(&self, directory: PathBuf) -> Result<(), String> {
        let _guard = self
            .prepare_lock
            .try_lock()
            .map_err(|_| "OCR models are being downloaded or verified")?;
        let current = self.directory();
        if current != directory {
            migrate_managed_directory(&current, &directory)?;
            *self.directory.write().expect("OCR directory lock") = directory;
        }
        self.clear_verified_cache();
        let bytes = self.verified_bytes()?;
        let mut status = self.status.write().expect("OCR status lock");
        status.downloaded_bytes = bytes;
        status.state = if bytes == status.total_bytes {
            ModelState::Ready
        } else {
            ModelState::Missing
        };
        status.error = None;
        Ok(())
    }

    pub async fn status(&self) -> Result<ModelStatus, String> {
        let Ok(_guard) = self.prepare_lock.try_lock() else {
            return Ok(self.snapshot());
        };
        if matches!(
            self.snapshot().state,
            ModelState::Missing | ModelState::Error
        ) {
            let assets = self.clone();
            let bytes = tokio::task::spawn_blocking(move || assets.verified_bytes())
                .await
                .map_err(|error| format!("OCR model verification worker failed: {error}"))??;
            let mut status = self.status.write().expect("OCR status lock");
            status.downloaded_bytes = bytes;
            if bytes == status.total_bytes {
                status.state = ModelState::Ready;
                status.error = None;
            }
        }
        Ok(self.snapshot())
    }

    pub fn start_download(&self) -> Result<ModelStatus, String> {
        let Ok(guard) = self.prepare_lock.clone().try_lock_owned() else {
            return Ok(self.snapshot());
        };
        {
            let mut status = self.status.write().expect("OCR status lock");
            status.state = ModelState::Downloading;
            status.downloaded_bytes = 0;
            status.error = None;
        }
        let assets = self.clone();
        let task = tokio::spawn(async move {
            struct PanicGuard<'a> {
                assets: &'a ModelAssets,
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
                    if status.state == ModelState::Downloading {
                        status.state = ModelState::Error;
                        status.error = Some("OCR download task terminated unexpectedly".into());
                    }
                }
            }

            let _guard = guard;
            let mut panic_guard = PanicGuard {
                assets: &assets,
                disarmed: false,
            };
            let result = assets.download().await;
            let mut status = assets
                .status
                .write()
                .unwrap_or_else(|error| error.into_inner());
            match result {
                Ok(()) => {
                    status.state = ModelState::Ready;
                    status.downloaded_bytes = status.total_bytes;
                }
                Err(error) => {
                    status.state = ModelState::Error;
                    status.error = Some(error);
                }
            }
            panic_guard.disarmed = true;
        });
        *self.download_task.lock().expect("OCR download lock") = Some(task);
        Ok(self.snapshot())
    }

    pub async fn cancel_download(&self) {
        let task = self.download_task.lock().expect("OCR download lock").take();
        if let Some(task) = task.filter(|task| !task.is_finished()) {
            task.abort();
            let _ = task.await;
            let mut status = self.status.write().expect("OCR status lock");
            status.state = ModelState::Missing;
            status.error = None;
        }
    }

    pub fn delete(&self) -> Result<ModelStatus, String> {
        let _guard = self
            .prepare_lock
            .try_lock()
            .map_err(|_| "OCR models are being downloaded or verified")?;
        self.clear_verified_cache();
        {
            let mut status = self.status.write().expect("OCR status lock");
            status.state = ModelState::Missing;
            status.downloaded_bytes = 0;
            status.error = None;
        }
        let directory = self.directory();
        for asset in &ASSETS {
            let path = directory.join(asset.name);
            for file in [&path, &path.with_extension("download.tmp")] {
                match std::fs::remove_file(file) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(format!(
                            "Could not delete OCR asset {}: {error}",
                            asset.name
                        ));
                    }
                }
            }
        }
        Ok(self.snapshot())
    }

    fn clear_verified_cache(&self) {
        self.verified_cache.lock().expect("OCR cache lock").clear();
    }

    fn verify_asset(&self, path: &Path, asset: &Asset) -> Result<bool, String> {
        let metadata = match path.metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => {
                return Err(format!(
                    "Could not inspect OCR asset {}: {error}",
                    asset.name
                ));
            }
        };
        if !metadata.is_file() || metadata.len() != asset.bytes {
            return Ok(false);
        }
        let modified = metadata.modified().ok();
        if let Some(modified) = modified {
            let cache = self.verified_cache.lock().expect("OCR cache lock");
            if cache
                .get(asset.name)
                .is_some_and(|(cached_path, bytes, cached_modified)| {
                    cached_path == path && *bytes == asset.bytes && *cached_modified == modified
                })
            {
                return Ok(true);
            }
        }
        let verified = verify_file(path, asset)?;
        if verified && let Some(modified) = modified {
            self.verified_cache
                .lock()
                .expect("OCR cache lock")
                .insert(asset.name, (path.to_path_buf(), asset.bytes, modified));
        }
        Ok(verified)
    }

    fn verified_bytes(&self) -> Result<u64, String> {
        let mut bytes = 0;
        let directory = self.directory();
        for asset in &ASSETS {
            if self.verify_asset(&directory.join(asset.name), asset)? {
                bytes += asset.bytes;
            }
        }
        Ok(bytes)
    }

    pub fn verify(&self) -> Result<(), String> {
        if self.verified_bytes()? != ASSETS.iter().map(|asset| asset.bytes).sum::<u64>() {
            return Err(
                "OCR models are missing or invalid; download the local models in settings".into(),
            );
        }
        Ok(())
    }

    pub fn has_detector(&self) -> bool {
        self.verify_asset(&self.directory().join(ASSETS[0].name), &ASSETS[0])
            .unwrap_or(false)
    }

    pub fn verify_detector(&self) -> Result<(), String> {
        if !self.has_detector() {
            return Err(
                "OCR detector model is missing or invalid; download the local models in settings"
                    .into(),
            );
        }
        Ok(())
    }

    async fn download(&self) -> Result<(), String> {
        crate::ort_runtime::ensure_installed(&self.sources).await?;
        let directory = self.directory();
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|error| format!("Could not create the OCR model directory: {error}"))?;
        let client = crate::downloads::client_builder()
            .build()
            .map_err(|error| format!("Could not create the OCR model download client: {error}"))?;
        for asset in &ASSETS {
            let path = directory.join(asset.name);
            let check_path = path.clone();
            if tokio::task::spawn_blocking(move || verify_file(&check_path, asset))
                .await
                .map_err(|error| format!("OCR model verification worker failed: {error}"))??
            {
                self.add_progress(asset.bytes);
                continue;
            }
            let temporary = path.with_extension("download.tmp");
            let urls = self.sources.urls(asset.url).await;
            self.download_from_sources(&client, asset, &urls, &temporary, &path)
                .await?;
        }
        Ok(())
    }

    async fn download_from_sources(
        &self,
        client: &reqwest::Client,
        asset: &Asset,
        urls: &[String],
        temporary: &Path,
        path: &Path,
    ) -> Result<(), String> {
        let completed = self.snapshot().downloaded_bytes;
        let mut last_error = "No OCR model download source is available".to_string();
        for url in urls {
            self.status
                .write()
                .expect("OCR status lock")
                .downloaded_bytes = completed;
            match self
                .download_file(client, asset, url, temporary, path)
                .await
            {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let _ = tokio::fs::remove_file(temporary).await;
                    tracing::warn!(asset = asset.name, %error, "OCR model download source failed");
                    last_error = error;
                }
            }
        }
        Err(last_error)
    }

    async fn download_file(
        &self,
        client: &reqwest::Client,
        asset: &Asset,
        url: &str,
        temporary: &Path,
        path: &Path,
    ) -> Result<(), String> {
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|error| {
                format!(
                    "Could not download OCR asset {}: {}",
                    asset.name,
                    error.without_url()
                )
            })?
            .error_for_status()
            .map_err(|error| {
                format!(
                    "OCR asset {} download was rejected: {}",
                    asset.name,
                    error.without_url()
                )
            })?;
        if response
            .content_length()
            .is_some_and(|bytes| bytes != asset.bytes)
        {
            return Err(format!("OCR asset {} has an unexpected size", asset.name));
        }
        let mut file = tokio::fs::File::create(temporary)
            .await
            .map_err(|error| format!("Could not create the OCR download file: {error}"))?;
        let download_result: Result<(), String> = async {
            let mut stream = response.bytes_stream();
            let mut bytes = 0;
            let mut digest = Sha256::new();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|error| {
                    format!(
                        "OCR model download was interrupted: {}",
                        error.without_url()
                    )
                })?;
                bytes += chunk.len() as u64;
                if bytes > asset.bytes {
                    return Err("OCR model download exceeds the expected size".into());
                }
                digest.update(&chunk);
                file.write_all(&chunk)
                    .await
                    .map_err(|error| format!("Could not write the OCR model download: {error}"))?;
                self.add_progress(chunk.len() as u64);
            }
            file.flush()
                .await
                .map_err(|error| format!("Could not flush the OCR model download: {error}"))?;
            if bytes != asset.bytes || crate::hex_lower(digest.finalize()) != asset.sha256 {
                return Err(format!(
                    "OCR asset {} failed integrity verification",
                    asset.name
                ));
            }
            file.sync_all()
                .await
                .map_err(|error| format!("Could not save the OCR model download: {error}"))?;
            Ok(())
        }
        .await;
        if let Err(error) = download_result {
            let _ = file.flush().await;
            drop(file);
            let _ = tokio::fs::remove_file(temporary).await;
            return Err(error);
        }
        drop(file);
        if let Err(error) = tokio::fs::rename(temporary, path).await {
            let _ = tokio::fs::remove_file(temporary).await;
            return Err(format!("Could not install the OCR model download: {error}"));
        }
        let modified = path.metadata().and_then(|meta| meta.modified()).ok();
        let mut cache = self.verified_cache.lock().expect("OCR cache lock");
        if let Some(modified) = modified {
            cache.insert(asset.name, (path.to_path_buf(), asset.bytes, modified));
        } else {
            cache.remove(asset.name);
        }
        Ok(())
    }

    fn add_progress(&self, bytes: u64) {
        self.status
            .write()
            .expect("OCR status lock")
            .downloaded_bytes += bytes;
    }
}

pub(super) fn migrate_managed_directory(source: &Path, destination: &Path) -> Result<(), String> {
    if source == destination || !source.exists() {
        return Ok(());
    }
    let source_metadata = std::fs::symlink_metadata(source).map_err(|error| error.to_string())?;
    if !source_metadata.is_dir() || source_metadata.file_type().is_symlink() {
        return Err("Legacy OCR model path is not a managed directory".into());
    }
    if destination.exists() && paths_equivalent(source, destination) {
        return Ok(());
    }
    if destination.exists() {
        let metadata = std::fs::symlink_metadata(destination).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("OCR model destination is not a managed directory".into());
        }
        let destination_complete = ASSETS
            .iter()
            .map(|asset| verify_file(&destination.join(asset.name), asset))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .all(|verified| verified);
        if destination_complete {
            for asset in &ASSETS {
                let path = source.join(asset.name);
                for file in [&path, &path.with_extension("download.tmp")] {
                    match std::fs::remove_file(file) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.to_string()),
                    }
                }
            }
            remove_empty_directory(source);
            return Ok(());
        }
        if std::fs::read_dir(destination)
            .map_err(|error| error.to_string())?
            .any(|entry| {
                entry.is_ok_and(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    ASSETS
                        .iter()
                        .any(|asset| name == asset.name || name.ends_with("download.tmp"))
                })
            })
        {
            return Err("OCR model destination contains incomplete files".into());
        }
    }

    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for asset in &ASSETS {
        for source_file in [
            source.join(asset.name),
            source.join(asset.name).with_extension("download.tmp"),
        ] {
            if !source_file.exists() {
                continue;
            }
            let destination_file = destination.join(
                source_file
                    .file_name()
                    .ok_or("OCR model file has no filename")?,
            );
            if let Err(error) = move_managed_file(&source_file, &destination_file) {
                for (from, to) in moved.into_iter().rev() {
                    if let Err(rollback_error) = move_managed_file(&from, &to) {
                        tracing::warn!(
                            from = %from.display(),
                            to = %to.display(),
                            error = %rollback_error,
                            "Failed to roll back migrated OCR model file"
                        );
                    }
                }
                return Err(error);
            }
            moved.push((destination_file, source_file));
        }
    }
    remove_empty_directory(source);
    Ok(())
}

fn move_managed_file(source: &Path, destination: &Path) -> Result<(), String> {
    match std::fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::CrossesDevices | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            std::fs::copy(source, destination).map_err(|error| {
                format!(
                    "Could not copy OCR model from {} to {}: {error}",
                    source.display(),
                    destination.display()
                )
            })?;
            if let Err(error) = std::fs::remove_file(source) {
                let _ = std::fs::remove_file(destination);
                return Err(format!(
                    "Could not remove migrated OCR model {}: {error}",
                    source.display()
                ));
            }
            Ok(())
        }
        Err(error) => Err(format!(
            "Could not move OCR model from {} to {}: {error}",
            source.display(),
            destination.display()
        )),
    }
}

fn remove_empty_directory(path: &Path) {
    if std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none()) {
        let _ = std::fs::remove_dir(path);
    }
}

fn verify_file(path: &Path, asset: &Asset) -> Result<bool, String> {
    let metadata = match path.metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(format!(
                "Could not inspect OCR asset {}: {error}",
                asset.name
            ));
        }
    };
    if !metadata.is_file() || metadata.len() != asset.bytes {
        return Ok(false);
    }
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("Could not read OCR asset {}: {error}", asset.name))?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not verify the OCR model file: {error}"))?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(crate::hex_lower(digest.finalize()) == asset.sha256)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn feature_switches_cancel_model_download_and_release_the_prepare_lock() {
        let directory = tempfile::tempdir().unwrap();
        let assets = ModelAssets::new(directory.path().into());
        let guard = assets.prepare_lock.clone().try_lock_owned().unwrap();
        let task = tokio::spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        });
        *assets.download_task.lock().unwrap() = Some(task);
        assets.status.write().unwrap().state = ModelState::Downloading;
        assets.cancel_download().await;
        assert_eq!(assets.snapshot().state, ModelState::Missing);
        assert!(assets.prepare_lock.try_lock().is_ok());
        assets.cancel_download().await;
        assets.status.write().unwrap().state = ModelState::Ready;
        assets.cancel_download().await;
        assert_eq!(assets.snapshot().state, ModelState::Ready);
    }

    #[tokio::test]
    async fn ocr_model_delete_clears_assets_and_status_but_preserves_other_files() {
        let directory = tempfile::tempdir().unwrap();
        let assets = ModelAssets::new(directory.path().into());
        for asset in &ASSETS {
            let path = directory.path().join(asset.name);
            std::fs::write(&path, b"model").unwrap();
            std::fs::write(path.with_extension("download.tmp"), b"partial").unwrap();
        }
        let unrelated = directory.path().join("keep.txt");
        std::fs::write(&unrelated, b"keep").unwrap();
        {
            let mut status = assets.status.write().unwrap();
            status.state = ModelState::Ready;
            status.downloaded_bytes = status.total_bytes;
            status.error = Some("previous failure".into());
        }
        let deleted = assets.delete().unwrap();
        assert_eq!(deleted.state, ModelState::Missing);
        assert_eq!(deleted.downloaded_bytes, 0);
        assert!(deleted.error.is_none());
        for asset in &ASSETS {
            let path = directory.path().join(asset.name);
            assert!(!path.exists());
            assert!(!path.with_extension("download.tmp").exists());
        }
        assert_eq!(std::fs::read(unrelated).unwrap(), b"keep");
        assert_eq!(assets.status().await.unwrap().state, ModelState::Missing);
        assert!(assets.delete().is_ok());
    }

    #[test]
    fn ocr_model_directory_migration_moves_managed_files() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("legacy");
        let destination = root.path().join("shared").join("ppocrv6-small");
        std::fs::create_dir_all(&source).unwrap();
        let model = source.join(ASSETS[0].name);
        let partial = model.with_extension("download.tmp");
        let unrelated = source.join("keep.txt");
        std::fs::write(&model, b"model").unwrap();
        std::fs::write(&partial, b"partial").unwrap();
        std::fs::write(&unrelated, b"keep").unwrap();

        migrate_managed_directory(&source, &destination).unwrap();

        assert_eq!(
            std::fs::read(destination.join(ASSETS[0].name)).unwrap(),
            b"model"
        );
        assert_eq!(
            std::fs::read(
                destination
                    .join(ASSETS[0].name)
                    .with_extension("download.tmp")
            )
            .unwrap(),
            b"partial"
        );
        assert!(!model.exists());
        assert!(!partial.exists());
        assert_eq!(std::fs::read(unrelated).unwrap(), b"keep");
    }

    #[cfg(windows)]
    #[test]
    fn ocr_model_directory_migration_accepts_case_variants() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("models");
        let destination = PathBuf::from(source.to_string_lossy().to_ascii_uppercase());
        std::fs::create_dir_all(&source).unwrap();
        let model = source.join(ASSETS[0].name);
        std::fs::write(&model, b"model").unwrap();

        migrate_managed_directory(&source, &destination).unwrap();

        assert_eq!(std::fs::read(model).unwrap(), b"model");
    }

    #[test]
    fn ocr_model_delete_rejects_an_active_download() {
        let directory = tempfile::tempdir().unwrap();
        let assets = ModelAssets::new(directory.path().into());
        let path = directory.path().join(ASSETS[0].name);
        std::fs::write(&path, b"model").unwrap();
        let _download = assets.prepare_lock.try_lock().unwrap();
        assert!(assets.delete().is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"model");
    }

    #[test]
    fn ocr_model_verification_checks_digest_not_only_size() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("model.onnx");
        let asset = Asset {
            name: "model.onnx",
            url: "unused",
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        std::fs::write(&path, b"abc").unwrap();
        assert!(verify_file(&path, &asset).unwrap());
        std::fs::write(&path, b"abd").unwrap();
        assert!(!verify_file(&path, &asset).unwrap());
        std::fs::write(&path, b"ab").unwrap();
        assert!(!verify_file(&path, &asset).unwrap());
        assert!(!verify_file(directory.path(), &asset).unwrap());
    }

    #[tokio::test]
    async fn ocr_fallback_resets_progress_after_a_corrupt_mirror_response() {
        use axum::{Router, routing::get};
        let app = Router::new()
            .route("/mirror", get(|| async { "abd" }))
            .route("/official", get(|| async { "abc" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let root = tempfile::tempdir().unwrap();
        let assets = ModelAssets::new(root.path().into());
        assets.status.write().unwrap().downloaded_bytes = 7;
        let asset = Asset {
            name: "model.onnx",
            url: "unused",
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let path = root.path().join(asset.name);
        let temporary = path.with_extension("download.tmp");
        let urls = [
            format!("http://{address}/mirror"),
            format!("http://{address}/official"),
        ];
        assets
            .download_from_sources(&crate::http_client(), &asset, &urls, &temporary, &path)
            .await
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"abc");
        assert_eq!(assets.snapshot().downloaded_bytes, 10);
        assert!(!temporary.exists());
        server.abort();
    }

    #[tokio::test]
    async fn ocr_model_download_verifies_before_replacing_an_existing_file() {
        use axum::{Router, routing::get};
        use std::sync::atomic::{AtomicBool, Ordering};
        let corrupt = Arc::new(AtomicBool::new(true));
        let handler_corrupt = corrupt.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/asset", listener.local_addr().unwrap());
        let router = Router::new().route(
            "/asset",
            get(move || {
                let corrupt = handler_corrupt.clone();
                async move {
                    if corrupt.load(Ordering::Acquire) {
                        "abd"
                    } else {
                        "abc"
                    }
                }
            }),
        );
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let directory = tempfile::tempdir().unwrap();
        let assets = ModelAssets::new(directory.path().into());
        let path = directory.path().join("model.onnx");
        let temporary = path.with_extension("download.tmp");
        std::fs::write(&path, b"previous").unwrap();
        let asset = Asset {
            name: "model.onnx",
            url: Box::leak(url.into_boxed_str()),
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let client = crate::http_client();
        assert!(
            assets
                .download_file(&client, &asset, asset.url, &temporary, &path)
                .await
                .unwrap_err()
                .contains("integrity")
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
        assert!(!temporary.exists());
        corrupt.store(false, Ordering::Release);
        assets
            .download_file(&client, &asset, asset.url, &temporary, &path)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(!temporary.exists());
        server.abort();
    }
}
