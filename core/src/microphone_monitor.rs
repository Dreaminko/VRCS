use std::sync::Mutex;

use tokio::sync::{Mutex as AsyncMutex, broadcast, watch};
use tokio::task::JoinHandle;

use crate::audio::{AudioCapture, AudioError, CaptureSource};
use crate::models::{AudioDevice, LiveTranscription};
use crate::pipeline::audio_level_dbfs;

#[derive(Default)]
struct MonitorState {
    device: Option<AudioDevice>,
    stop: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
}

pub struct MicrophoneMonitor {
    lifecycle: AsyncMutex<()>,
    state: Mutex<MonitorState>,
}

impl MicrophoneMonitor {
    pub fn new() -> Self {
        Self {
            lifecycle: AsyncMutex::new(()),
            state: Mutex::new(MonitorState::default()),
        }
    }

    pub fn running(&self) -> bool {
        let state = self.state.lock().expect("microphone monitor state");
        state.task.as_ref().is_some_and(|task| !task.is_finished())
    }

    pub fn device(&self) -> Option<AudioDevice> {
        let state = self.state.lock().expect("microphone monitor state");
        if state.task.as_ref().is_some_and(|task| !task.is_finished()) {
            state.device.clone()
        } else {
            None
        }
    }

    pub async fn start(
        &self,
        sample_rate: u32,
        device_id: Option<i64>,
        device_key: Option<&str>,
        live_tx: broadcast::Sender<LiveTranscription>,
    ) -> Result<AudioDevice, AudioError> {
        let _lifecycle = self.lifecycle.lock().await;
        if self.running() {
            return Err(AudioError::with_code(
                "audio.microphone_test_already_running",
                "Microphone test is already running",
            ));
        }
        self.stop_inner().await;

        let device_key = device_key.map(str::to_owned);
        let (mut capture, device) = tokio::task::spawn_blocking(move || {
            let mut capture = AudioCapture::new(sample_rate, CaptureSource::Microphone);
            let device = capture.start(device_id, device_key.as_deref(), None)?;
            Ok::<_, AudioError>((capture, device))
        })
        .await
        .map_err(|error| AudioError::with_code("audio.start_task_failed", error.to_string()))??;
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut last_level_emit =
                std::time::Instant::now() - std::time::Duration::from_millis(80);
            loop {
                tokio::select! {
                    changed = stop_rx.changed() => {
                        if changed.is_err() || *stop_rx.borrow() {
                            break;
                        }
                    }
                    chunk = capture.read() => {
                        let Ok(chunk) = chunk else {
                            break;
                        };
                        if last_level_emit.elapsed() >= std::time::Duration::from_millis(80) {
                            last_level_emit = std::time::Instant::now();
                            let (rms_dbfs, peak_dbfs) = audio_level_dbfs(&chunk);
                            let _ = live_tx.send(LiveTranscription::AudioLevel {
                                source: "microphone".into(),
                                rms_dbfs,
                                peak_dbfs,
                                speech: false,
                            });
                        }
                    }
                }
            }
            capture.shutdown().await;
        });
        {
            let mut state = self.state.lock().expect("microphone monitor state");
            state.device = Some(device.clone());
            state.stop = Some(stop_tx);
            state.task = Some(task);
        }
        Ok(device)
    }

    pub async fn stop(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_inner().await;
    }

    async fn stop_inner(&self) {
        let (stop, task) = {
            let mut state = self.state.lock().expect("microphone monitor state");
            state.device = None;
            (state.stop.take(), state.task.take())
        };
        if let Some(stop) = stop {
            let _ = stop.send(true);
        }
        if let Some(task) = task {
            let _ = task.await;
        }
    }
}

impl Drop for MicrophoneMonitor {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock()
            && let Some(stop) = state.stop.take()
        {
            let _ = stop.send(true);
        }
    }
}

impl Default for MicrophoneMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;

    impl MicrophoneMonitor {
        pub(crate) fn install_test_task(
            &self,
            device: AudioDevice,
            stop: watch::Sender<bool>,
            task: JoinHandle<()>,
        ) {
            let mut state = self.state.lock().expect("microphone monitor state");
            state.device = Some(device);
            state.stop = Some(stop);
            state.task = Some(task);
        }
    }

    #[tokio::test]
    async fn status_reads_do_not_block_during_slow_stop() {
        let monitor = Arc::new(MicrophoneMonitor::new());
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let (stop_seen_tx, stop_seen_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        monitor.install_test_task(
            AudioDevice {
                id: 1,
                device_key: Some("mic-test".into()),
                name: "Test Mic".into(),
                is_default: true,
                is_loopback: false,
                sample_rate: 16_000,
                channels: 1,
            },
            stop_tx,
            tokio::spawn(async move {
                stop_rx.changed().await.unwrap();
                let _ = stop_seen_tx.send(());
                let _ = release_rx.await;
            }),
        );
        assert!(monitor.running());
        assert!(monitor.device().is_some());

        let stopping = {
            let monitor = Arc::clone(&monitor);
            tokio::spawn(async move { monitor.stop().await })
        };
        stop_seen_rx.await.unwrap();

        let started = Instant::now();
        assert!(!monitor.running());
        assert!(monitor.device().is_none());
        assert!(started.elapsed() < Duration::from_millis(50));

        let _ = release_tx.send(());
        stopping.await.unwrap();
    }
}
