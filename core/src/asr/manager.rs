use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use crate::downloads::DownloadJob;

pub struct ModelManager {
    model_dir: RwLock<PathBuf>,
    pub(crate) download_sources: Arc<crate::downloads::DownloadSources>,
    pub(super) client: reqwest::Client,
    pub(super) jobs: Mutex<HashMap<String, DownloadJob>>,
}

impl ModelManager {
    pub fn new(model_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&model_dir).map_err(|error| {
            format!(
                "Failed to create ASR model directory {}: {error}",
                model_dir.display()
            )
        })?;
        Ok(Self {
            model_dir: RwLock::new(model_dir),
            download_sources: Arc::new(crate::downloads::DownloadSources::new(Default::default())),
            client: crate::downloads::client_builder()
                .build()
                .map_err(|error| format!("Failed to create model download client: {error}"))?,
            jobs: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn with_download_sources(
        mut self,
        sources: Arc<crate::downloads::DownloadSources>,
    ) -> Self {
        self.download_sources = sources;
        self
    }

    pub fn model_dir(&self) -> PathBuf {
        self.model_dir.read().expect("model directory lock").clone()
    }

    pub fn move_model_dir(&self, model_dir: PathBuf) -> Result<(), String> {
        let mut jobs = self.jobs.lock().expect("model jobs lock");
        if jobs.values().any(DownloadJob::is_active) {
            return Err("The model storage path cannot be changed during a download".into());
        }
        let current = self.model_dir();
        super::migration::move_model_dir(current, model_dir.clone())?;
        *self.model_dir.write().expect("model directory lock") = model_dir;
        jobs.clear();
        Ok(())
    }

    pub fn cancel_all(&self) {
        for job in self.jobs.lock().expect("model jobs lock").values() {
            if job.is_active() {
                job.request_cancel();
            }
        }
    }

    pub async fn cancel_all_and_wait(&self) {
        let jobs = self
            .jobs
            .lock()
            .expect("model jobs lock")
            .values()
            .filter(|job| job.is_active())
            .cloned()
            .collect::<Vec<_>>();
        for job in &jobs {
            job.request_cancel();
        }
        for job in jobs {
            job.wait_done().await;
        }
    }
}
