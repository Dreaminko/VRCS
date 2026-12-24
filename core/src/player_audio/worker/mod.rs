mod decode;
mod engine;
mod key_acquisition;
mod playout;
mod policy;
mod protocol;
mod session_loop;
mod spatial;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::cache::SessionCache;
use super::platform::{self, Network};
use super::session::SharedOutputs;
use super::{AudioEvent, Capture, SharedStatus};
use crate::config::PlayerAudioConfig;
use crate::room_context::NetworkCapturePublisher;
use crate::vrchat_log::VrchatLog;
use crate::vrchat_process::ProcessIdentity;

pub(super) use engine::RoomMetadata;

pub(super) fn start(
    config: PlayerAudioConfig,
    status: SharedStatus,
    outputs: SharedOutputs,
    cache: Arc<SessionCache>,
    settings: Arc<std::sync::RwLock<crate::config::AppConfig>>,
    log: VrchatLog,
    room_context: NetworkCapturePublisher,
) -> Result<Capture, String> {
    let tx = EventSender(outputs);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("vrcs-vrchat-network".into())
        .spawn(move || {
            crate::work_priority::lower_current_thread_priority();
            let result = supervise(
                config,
                tx,
                &thread_stop,
                &status,
                &cache,
                &settings,
                log,
                room_context,
            );
            super::clear_view_priority();
            let mut state = status.lock().expect("player status");
            state.active_players = 0;
            state.players.clear();
            state.capture_backend = None;
            state.capture_backend_note = None;
            if let Err(error) = result {
                tracing::warn!(%error, "VRChat network capture failed");
                state.phase = "failed";
                state.detail = Some(error);
            } else {
                state.phase = "stopped";
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Capture {
        stop,
        thread: Some(thread),
    })
}

#[derive(Clone)]
pub(super) struct EventSender(pub(super) SharedOutputs);

impl EventSender {
    pub(super) fn try_send(&self, event: AudioEvent) -> Result<(), ()> {
        self.0
            .lock()
            .expect("network outputs")
            .audio(event)
            .then_some(())
            .ok_or(())
    }

    pub(super) fn is_closed(&self) -> bool {
        self.0.lock().expect("network outputs").network_closed()
    }
}

#[cfg(test)]
impl From<tokio::sync::mpsc::Sender<AudioEvent>> for EventSender {
    fn from(sender: tokio::sync::mpsc::Sender<AudioEvent>) -> Self {
        Self(Arc::new(std::sync::Mutex::new(
            super::session::Outputs::with_voice(sender),
        )))
    }
}

type Game = (ProcessIdentity, std::path::PathBuf);

fn wait_for_game(
    stop: &AtomicBool,
    status: &SharedStatus,
    mut discover: impl FnMut() -> Result<Option<Game>, String>,
) -> Result<Option<Game>, String> {
    {
        let mut state = status.lock().expect("player status");
        state.phase = "waiting_game";
        state.active_players = 0;
        state.players.clear();
        state.key_scan = None;
        state.detail = None;
        state.capture_backend = None;
        state.capture_backend_note = None;
    }
    while !stop.load(Ordering::Relaxed) {
        if let Some(game) = discover()? {
            return Ok(Some(game));
        }
        wait_cancellable(stop, Duration::from_millis(500));
    }
    Ok(None)
}

fn wait_cancellable(stop: &AtomicBool, duration: Duration) {
    let until = Instant::now() + duration;
    while !stop.load(Ordering::Relaxed) {
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        std::thread::park_timeout(remaining);
    }
}

#[allow(clippy::too_many_arguments)]
fn supervise(
    config: PlayerAudioConfig,
    tx: EventSender,
    stop: &Arc<AtomicBool>,
    status: &SharedStatus,
    cache: &SessionCache,
    settings: &Arc<std::sync::RwLock<crate::config::AppConfig>>,
    log: VrchatLog,
    room_context: NetworkCapturePublisher,
) -> Result<(), String> {
    let mut cached_game: Option<Game> = None;
    let mut discover = || -> Result<Option<Game>, String> {
        let Some(owner) = log.snapshot().process else {
            cached_game = None;
            return Ok(None);
        };
        if let Some(game) = cached_game.as_ref()
            && game.0 == owner
        {
            return Ok(Some(game.clone()));
        }
        let game = crate::vrchat_process::game()?;
        cached_game = game.clone();
        Ok(game)
    };
    while let Some((owner, path)) = wait_for_game(stop, status, &mut discover)? {
        if tx.is_closed() {
            break;
        }
        // Game installation and sockets are opened only after a process exists;
        // starting transcription itself never requires being in VRChat.
        let default_opus_path = platform::opus_path(&path);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            status.lock().expect("player status").phase = "authorizing";
        }
        let result = Network::open(
            owner,
            Arc::clone(status),
            stop,
            config.enhanced_capture_mode,
        )
        .and_then(|network| {
            status.lock().expect("player status").phase = "waiting_world";
            session_loop::run(
                owner,
                default_opus_path,
                network,
                &config,
                tx.clone(),
                stop,
                status,
                cache,
                settings,
                log.clone(),
                room_context.clone(),
            )
        });
        if stop.load(Ordering::Relaxed) {
            break;
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let result = finish_helper_session(owner, result, cache);
        result?;
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn helper_target_exited(owner: ProcessIdentity) -> bool {
    #[cfg(target_os = "linux")]
    {
        super::helper::procfs::exited(owner.pid, owner.created)
    }
    #[cfg(target_os = "macos")]
    {
        !crate::vrchat_process::is_alive(owner)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn finish_helper_session(
    owner: ProcessIdentity,
    result: Result<(), String>,
    cache: &SessionCache,
) -> Result<(), String> {
    if result.is_err() && helper_target_exited(owner) {
        cache.invalidate();
        Ok(())
    } else {
        result
    }
}
