use std::path::{Path, PathBuf};

use crate::config::{AppConfig, save_config};

use super::super::super::SettingsContext;

#[derive(Default)]
pub(super) struct PersistedConfigChange {
    applied: bool,
}

impl PersistedConfigChange {
    pub(super) async fn apply(
        &mut self,
        state: &SettingsContext,
        candidate: &AppConfig,
    ) -> Result<(), String> {
        self.apply_to_path(&state.config.config_path, candidate)
            .await
    }

    pub(super) async fn rollback(
        &mut self,
        state: &SettingsContext,
        previous: &AppConfig,
    ) -> Result<(), String> {
        self.rollback_to_path(&state.config.config_path, previous)
            .await
    }

    async fn apply_to_path(&mut self, path: &Path, candidate: &AppConfig) -> Result<(), String> {
        self.apply_with(path, candidate, save_config).await
    }

    async fn rollback_to_path(&mut self, path: &Path, previous: &AppConfig) -> Result<(), String> {
        self.rollback_with(path, previous, save_config).await
    }

    async fn apply_with<F>(
        &mut self,
        path: &Path,
        candidate: &AppConfig,
        persist: F,
    ) -> Result<(), String>
    where
        F: FnOnce(&Path, &AppConfig) -> Result<(), String> + Send + 'static,
    {
        persist_config_with(path.to_path_buf(), candidate.clone(), persist).await?;
        self.applied = true;
        Ok(())
    }

    async fn rollback_with<F>(
        &mut self,
        path: &Path,
        previous: &AppConfig,
        persist: F,
    ) -> Result<(), String>
    where
        F: FnOnce(&Path, &AppConfig) -> Result<(), String> + Send + 'static,
    {
        if !self.applied {
            return Ok(());
        }
        persist_config_with(path.to_path_buf(), previous.clone(), persist)
            .await
            .map_err(|error| format!("Previous settings could not be restored: {error}"))?;
        self.applied = false;
        Ok(())
    }
}

async fn persist_config_with<F>(path: PathBuf, config: AppConfig, persist: F) -> Result<(), String>
where
    F: FnOnce(&Path, &AppConfig) -> Result<(), String> + Send + 'static,
{
    tokio::task::spawn_blocking(move || persist(&path, &config))
        .await
        .map_err(|error| format!("Settings persistence task failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::config::load_config;

    #[tokio::test]
    async fn apply_persists_candidate_and_marks_applied() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut candidate = AppConfig::default();
        candidate.server.port = 18123;

        let mut change = PersistedConfigChange::default();
        change
            .apply_to_path(&config_path, &candidate)
            .await
            .unwrap();

        assert!(change.applied);
        let loaded = load_config(&config_path).unwrap();
        assert_eq!(loaded.server.port, 18123);
    }

    #[tokio::test]
    async fn rollback_restores_previous_config_and_resets_applied() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut previous = AppConfig::default();
        previous.server.port = 18100;
        let mut candidate = AppConfig::default();
        candidate.server.port = 18200;

        let mut change = PersistedConfigChange::default();
        change
            .apply_to_path(&config_path, &candidate)
            .await
            .unwrap();
        assert_eq!(load_config(&config_path).unwrap().server.port, 18200);

        change
            .rollback_to_path(&config_path, &previous)
            .await
            .unwrap();
        assert!(!change.applied);
        assert_eq!(load_config(&config_path).unwrap().server.port, 18100);
    }

    #[tokio::test]
    async fn rollback_is_noop_when_not_applied() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let previous = AppConfig::default();

        let mut change = PersistedConfigChange::default();
        change
            .rollback_to_path(&config_path, &previous)
            .await
            .unwrap();

        assert!(!change.applied);
        assert!(!config_path.exists());
    }

    #[tokio::test]
    async fn apply_write_failure_propagates_error_without_marking_applied() {
        let dir = tempfile::tempdir().unwrap();
        // Passing a directory as the target config file causes atomic rename to fail.
        let unwritable_path = dir.path().join("config_dir");
        std::fs::create_dir(&unwritable_path).unwrap();
        let candidate = AppConfig::default();

        let mut change = PersistedConfigChange::default();
        let error = change
            .apply_to_path(&unwritable_path, &candidate)
            .await
            .unwrap_err();

        assert!(!error.is_empty());
        assert!(!change.applied);
    }

    #[tokio::test]
    async fn rollback_write_failure_keeps_prefix_and_applied_flag() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let previous = AppConfig::default();
        let candidate = AppConfig::default();

        let mut change = PersistedConfigChange::default();
        change
            .apply_to_path(&config_path, &candidate)
            .await
            .unwrap();
        assert!(change.applied);

        // Replace the file with a directory so rollback's rename fails.
        std::fs::remove_file(&config_path).unwrap();
        std::fs::create_dir(&config_path).unwrap();

        let error = change
            .rollback_to_path(&config_path, &previous)
            .await
            .unwrap_err();

        assert!(
            error.starts_with("Previous settings could not be restored: "),
            "unexpected rollback error: {error}"
        );
        assert!(change.applied);
    }

    #[tokio::test]
    async fn blocking_task_panic_maps_join_error_without_modifying_applied() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let candidate = AppConfig::default();

        let mut change = PersistedConfigChange::default();
        let error = change
            .apply_with(&config_path, &candidate, |_, _| {
                panic!("simulated persistence panic");
            })
            .await
            .unwrap_err();

        assert!(
            error.starts_with("Settings persistence task failed: "),
            "unexpected join error: {error}"
        );
        assert!(!change.applied);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn persistence_offloads_to_blocking_pool_without_stalling_worker_timers() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut candidate = AppConfig::default();
        candidate.server.port = 18333;

        let worker_thread = std::thread::current().id();
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = mpsc::channel();

        let mut change = PersistedConfigChange::default();
        let persist_future = change.apply_with(&config_path, &candidate, move |path, config| {
            let blocking_thread = std::thread::current().id();
            let _ = entered_tx.send(blocking_thread);
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|error| error.to_string())?;
            save_config(path, config)
        });

        let timer_future = async move {
            let blocking_thread = tokio::time::timeout(Duration::from_secs(5), entered_rx)
                .await
                .expect("blocking task should start while worker stays responsive")
                .expect("entered signal");
            assert_ne!(
                blocking_thread, worker_thread,
                "save_config must execute off the Tokio worker thread"
            );

            // Schedule a timer on the single Tokio worker thread while persistence is blocked.
            let started = Instant::now();
            tokio::time::sleep(Duration::from_millis(10)).await;
            let elapsed = started.elapsed();

            release_tx.send(()).expect("release blocking persistence");
            elapsed
        };

        let (persist_result, timer_elapsed) = tokio::join!(persist_future, timer_future);
        persist_result.unwrap();
        assert!(change.applied);
        assert_eq!(load_config(&config_path).unwrap().server.port, 18333);
        assert!(
            timer_elapsed < Duration::from_secs(1),
            "concurrent timer should not stall waiting for persistence: {timer_elapsed:?}"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn offloaded_save_config_preserves_worker_timer_scheduling_latency() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut candidate = AppConfig::default();

        let tick_period = Duration::from_millis(2);
        let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();

        let timer_task = tokio::spawn(async move {
            let mut interval = tokio::time::interval(tick_period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            interval.tick().await; // consume initial immediate tick
            let mut max_overshoot = Duration::ZERO;
            let mut ticks = 0usize;
            loop {
                let started = Instant::now();
                tokio::select! {
                    biased;
                    _ = &mut stop_rx => break,
                    _ = interval.tick() => {
                        let elapsed = started.elapsed();
                        let overshoot = elapsed.saturating_sub(tick_period);
                        if overshoot > max_overshoot {
                            max_overshoot = overshoot;
                        }
                        ticks += 1;
                    }
                }
            }
            (ticks, max_overshoot)
        });

        let mut change = PersistedConfigChange::default();
        for port in 18400..18410 {
            candidate.server.port = port;
            change
                .apply_to_path(&config_path, &candidate)
                .await
                .unwrap();
        }
        let _ = stop_tx.send(());

        let (ticks, max_overshoot) = timer_task.await.unwrap();
        assert_eq!(load_config(&config_path).unwrap().server.port, 18409);
        assert!(
            max_overshoot < Duration::from_millis(250),
            "Tokio worker timer scheduling overshoot too high during offloaded save_config: {max_overshoot:?} (ticks={ticks})"
        );
    }
}
