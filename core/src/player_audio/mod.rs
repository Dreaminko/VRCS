//! Experimental Windows/Linux network audio, independent of device capture and routing.
//! Portable parsers and session algorithms remain available to cross-platform tests.
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod buffer;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod cache;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod chatbox;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) use cache::SessionCache;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod connection;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod crypto;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
pub(crate) mod helper;
#[cfg(any(windows, test))]
mod key;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod names;
#[cfg(any(windows, test))]
mod npcap;
#[cfg(any(windows, test))]
mod ntfs;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod opus;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod platform;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod protocol;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod proximity;
#[cfg(test)]
mod replay_tests;

pub(crate) use crate::work_priority::clear_view_priority;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
pub(crate) use crate::work_priority::publish_view_priority;
pub(crate) mod session;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use helper::run as run_network_helper;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix_network;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_npcap;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod worker;

use serde::Serialize;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Status {
    pub phase: &'static str,
    pub captured_packets: u64,
    pub captured_inbound_packets: u64,
    pub captured_outbound_packets: u64,
    pub decrypted_packets: u64,
    pub decrypted_inbound_packets: u64,
    pub decrypted_outbound_packets: u64,
    pub pcm_frames: u64,
    pub active_players: usize,
    pub dropped_frames: u64,
    pub decode_errors: u64,
    pub key_scan: Option<KeyScanProgress>,
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture_backend: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture_backend_note: Option<String>,
    pub players: Vec<PlayerInfo>,
    pub proximity: ProximityStatus,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ProximityStatus {
    pub enabled: bool,
    pub local_position: bool,
    pub tracked_players: usize,
    pub excluded_packets: u64,
    pub unknown_packets: u64,
    pub view_enabled: bool,
    pub local_view: bool,
    pub in_view_players: usize,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[serde(skip)]
    pub blocked_players: Arc<Mutex<HashSet<String>>>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct PlayerInfo {
    pub speaker: crate::models::SpeakerIdentity,
    pub selected: bool,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_m: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct KeyScanProgress {
    pub stage: &'static str,
    pub scanned_bytes: u64,
    pub total_bytes: u64,
    pub candidates_tested: u64,
    pub elapsed_ms: u64,
    pub scan_elapsed_ms: u64,
    pub workers: usize,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            phase: "waiting_game",
            captured_packets: 0,
            captured_inbound_packets: 0,
            captured_outbound_packets: 0,
            decrypted_packets: 0,
            decrypted_inbound_packets: 0,
            decrypted_outbound_packets: 0,
            pcm_frames: 0,
            active_players: 0,
            dropped_frames: 0,
            decode_errors: 0,
            key_scan: None,
            detail: None,
            capture_backend: None,
            capture_backend_note: None,
            players: Vec::new(),
            proximity: ProximityStatus::default(),
        }
    }
}
pub(crate) type SharedStatus = Arc<Mutex<Status>>;

pub(crate) enum AudioEvent {
    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    Speaker(crate::models::SpeakerIdentity),
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    Frame {
        speaker: crate::models::SpeakerIdentity,
        samples: Vec<f32>,
        position: u64,
    },
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    Closed(String),
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    /// The player left the configured proximity window during recognition.
    Excluded(String),
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    /// A prior exclusion barrier has drained; new voice frames may start a fresh batch.
    Admitted(String),
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    /// Decoder retired after silence; the player/identity is still in the room.
    Idle(String),
}

pub(crate) struct Capture {
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Capture {
    #[cfg(test)]
    pub(crate) fn for_test(
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: std::thread::JoinHandle<()>,
    ) -> Self {
        Self {
            stop,
            thread: Some(thread),
        }
    }

    pub(crate) fn finished(&self) -> bool {
        self.thread
            .as_ref()
            .is_none_or(std::thread::JoinHandle::is_finished)
    }
    fn start(
        config: crate::config::PlayerAudioConfig,
        status: SharedStatus,
        outputs: session::SharedOutputs,
        log: crate::vrchat_log::VrchatLog,
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))] cache: Arc<SessionCache>,
        settings: Arc<std::sync::RwLock<crate::config::AppConfig>>,
        room_context: crate::room_context::NetworkCapturePublisher,
    ) -> Result<Self, String> {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            worker::start(config, status, outputs, cache, settings, log, room_context)
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = (config, status, outputs, log, settings, room_context);
            Err("VRChat network capture is available only on Windows and Linux".into())
        }
    }
    pub(crate) async fn shutdown(mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        clear_view_priority();
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            match tokio::task::spawn_blocking(move || thread.join()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => tracing::warn!("VRChat network capture thread panicked"),
                Err(error) => tracing::warn!(%error, "Failed to join network capture thread"),
            }
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
        clear_view_priority();
    }
}
