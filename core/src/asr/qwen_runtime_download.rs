use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::watch;

use super::manager::{DownloadJob, ModelManager};
use super::qwen_models::download_file_from_sources;
use super::qwen_runtime::QwenRuntime;

#[path = "qwen_runtime_assets.rs"]
pub(super) mod assets;
#[path = "qwen_runtime_extract.rs"]
pub(super) mod extract;

const JOB_ID: &str = "qwen-runtime";

pub(super) fn runtime_directory(root: &Path) -> PathBuf {
    match assets::current() {
        Ok(asset) => asset.directory(root),
        // Unsupported combinations never install or execute this path.
        Err(_) => root.join("unsupported"),
    }
}

pub(super) fn installed(directory: &Path) -> bool {
    assets::current().is_ok_and(|asset| extract::installed(directory, asset))
}

#[derive(Serialize)]
pub(crate) struct RuntimeInstallation {
    status: &'static str,
    version: &'static str,
    installed_version: Option<String>,
    update_available: bool,
    downloaded_bytes: u64,
    total_bytes: u64,
    progress: f64,
    error: Option<String>,
}

impl ModelManager {
    pub(crate) fn qwen_runtime_installation(&self, runtime: &QwenRuntime) -> RuntimeInstallation {
        let available = runtime.executable_path().is_ok_and(|path| path.is_file());
        self.qwen_runtime_installation_for_directory(&runtime.directory, available)
    }

    pub(super) fn qwen_runtime_installation_for_directory(
        &self,
        directory: &Path,
        available: bool,
    ) -> RuntimeInstallation {
        let asset = match assets::current() {
            Ok(asset) => asset,
            Err(error) => {
                return RuntimeInstallation {
                    status: "unsupported",
                    version: "",
                    installed_version: None,
                    update_available: false,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    progress: 0.0,
                    error: Some(error),
                };
            }
        };
        let (installed_version, update_available) = if available {
            (Some(asset.version.clone()), false)
        } else {
            let stale = extract::installed_stale_version(directory, asset);
            let update_available = stale.is_some();
            (stale, update_available)
        };
        let jobs = self.jobs.lock().expect("model jobs lock");
        let (status, bytes, error) = match jobs.get(JOB_ID) {
            Some(job) if job.is_active() || job.status == "error" => {
                (job.status, job.downloaded_bytes, job.error.clone())
            }
            _ if available => ("installed", asset.archive.bytes, None),
            _ => ("not_downloaded", 0, None),
        };
        RuntimeInstallation {
            status,
            version: &asset.version,
            installed_version,
            update_available,
            downloaded_bytes: bytes,
            total_bytes: asset.archive.bytes,
            progress: if status == "installed" {
                1.0
            } else {
                (bytes as f64 / asset.archive.bytes as f64).min(0.99)
            },
            error,
        }
    }

    pub(crate) fn start_qwen_runtime_download(
        self: &Arc<Self>,
        runtime: Arc<QwenRuntime>,
    ) -> Result<(), String> {
        let asset = assets::current()?;
        let (cancel, receiver) = watch::channel(false);
        let (done_tx, done_rx) = watch::channel(false);
        {
            let mut jobs = self.jobs.lock().expect("model jobs lock");
            if installed(&runtime.directory) || jobs.get(JOB_ID).is_some_and(DownloadJob::is_active)
            {
                return Ok(());
            }
            if jobs.values().any(DownloadJob::is_active) {
                return Err("Another model or runtime download is already in progress".into());
            }
            jobs.insert(
                JOB_ID.into(),
                DownloadJob {
                    status: "downloading",
                    downloaded_bytes: 0,
                    total_bytes: asset.archive.bytes,
                    error: None,
                    cancel,
                    done: done_rx,
                },
            );
        }
        let manager = Arc::clone(self);
        tokio::spawn(async move {
            struct PanicGuard<'a> {
                manager: &'a ModelManager,
                done: &'a watch::Sender<bool>,
                disarmed: bool,
            }
            impl Drop for PanicGuard<'_> {
                fn drop(&mut self) {
                    if self.disarmed {
                        return;
                    }
                    let mut jobs = self
                        .manager
                        .jobs
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    if let Some(job) = jobs.get_mut(JOB_ID)
                        && job.is_active()
                    {
                        job.status = "error";
                        job.error = Some("Download task terminated unexpectedly".into());
                    }
                    self.done.send_replace(true);
                }
            }

            let mut guard = PanicGuard {
                manager: &manager,
                done: &done_tx,
                disarmed: false,
            };
            let result = manager
                .download_qwen_runtime(&runtime.directory, receiver.clone())
                .await;
            let mut jobs = manager
                .jobs
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if *receiver.borrow() || result.is_ok() {
                jobs.remove(JOB_ID);
            } else if let Some(job) = jobs.get_mut(JOB_ID) {
                job.status = "error";
                job.error = result.err();
            }
            done_tx.send_replace(true);
            guard.disarmed = true;
        });
        Ok(())
    }

    pub(crate) async fn cancel_qwen_runtime_download(&self) {
        let job = self
            .jobs
            .lock()
            .expect("model jobs lock")
            .get(JOB_ID)
            .filter(|job| job.is_active())
            .cloned();
        if let Some(job) = job {
            let _ = job.cancel.send(true);
            job.wait_done().await;
        }
    }

    async fn download_qwen_runtime(
        &self,
        directory: &Path,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<(), String> {
        let asset = assets::current()?;
        let parent = directory
            .parent()
            .ok_or("Qwen runtime directory has no parent")?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
        let stage = parent.join(format!(".{}.staging", asset.version));
        extract::remove_owned_directory(&stage, asset)?;
        tokio::fs::create_dir(&stage)
            .await
            .map_err(|e| e.to_string())?;
        let result = async {
            let mut downloads = vec![(asset.archive.as_spec(), asset.url.as_str())];
            // The historical Windows ZIP lacks llama.cpp's LICENSE. Linux's
            // pinned tar includes it, checked against the same fixed hash.
            if asset.os == "windows" {
                downloads.push((assets::license(), assets::license_url()));
            }
            for (file, url) in downloads {
                if *cancel.borrow() {
                    return Err("Qwen runtime download was cancelled".into());
                }
                let urls = tokio::select! {
                    _ = cancel.changed() => return Err("Qwen runtime download was cancelled".into()),
                    urls = self.download_sources.urls(url) => urls,
                };
                download_file_from_sources(
                    &self.client,
                    &urls,
                    file,
                    &stage.join(file.name),
                    &stage.join(format!(".{}.part", file.name)),
                    &mut cancel,
                    |bytes| {
                        if file.name == asset.archive.name
                            && let Some(job) =
                                self.jobs.lock().expect("model jobs lock").get_mut(JOB_ID)
                        {
                            job.downloaded_bytes = bytes;
                            job.status = if bytes == asset.archive.bytes {
                                "verifying"
                            } else {
                                "downloading"
                            };
                        }
                    },
                )
                .await?;
            }
            let extract_stage = stage.clone();
            tokio::task::spawn_blocking(move || {
                extract::extract_archive(
                    &extract_stage.join(&asset.archive.name),
                    &extract_stage,
                    asset,
                )
            })
            .await
            .map_err(|e| e.to_string())??;
            if *cancel.borrow() {
                return Err("Qwen runtime download was cancelled".into());
            }
            for name in [
                asset.archive.name.clone(),
                format!("{}.vrcs-verified.json", asset.archive.name),
                "LICENSE.vrcs-verified.json".to_owned(),
            ] {
                if let Err(error) = tokio::fs::remove_file(stage.join(name)).await
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(error.to_string());
                }
            }
            extract::activate(&stage, directory, asset)?;
            extract::cleanup_stale_versions(directory, asset);
            Ok(())
        }
        .await;
        if result.is_err() {
            let _ = extract::remove_owned_directory(&stage, asset);
        }
        result
    }
}
