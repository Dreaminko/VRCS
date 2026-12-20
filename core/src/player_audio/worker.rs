use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::buffer::JitterBuffer;
use super::cache::{self, Lookup, SessionCache, Verification};
use super::connection::Connection;
use super::crypto::SessionKey;
use super::opus::{Decoder, Opus};
use super::platform::{self, Network};
use super::protocol::{self, Parser, VoicePacket};
use super::session::SharedOutputs;
use super::{AudioEvent, Capture, SharedStatus};
use crate::config::{
    PlayerAudioConfig, PlayerProximityConfig, PlayerSourceOverride, PlayerViewPriorityConfig,
};
use crate::models::SpeakerIdentity;
use crate::room_context::NetworkCapturePublisher;
use crate::vrchat_log::VrchatLog;
use crate::vrchat_process::ProcessIdentity;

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
struct EventSender(SharedOutputs);

impl EventSender {
    fn try_send(&self, event: AudioEvent) -> Result<(), ()> {
        self.0
            .lock()
            .expect("network outputs")
            .audio(event)
            .then_some(())
            .ok_or(())
    }

    fn is_closed(&self) -> bool {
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
        let result = Network::open(owner, Arc::clone(status), stop).and_then(|network| {
            status.lock().expect("player status").phase = "waiting_world";
            run(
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
fn helper_target_exited(owner: ProcessIdentity) -> bool {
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

type Pending = (Connection, bool, Vec<u8>, Instant);

// Only identity and connection metadata survive a capture restart; no PCM,
// compressed audio or incomplete Photon fragments are kept here.
pub(super) struct RoomMetadata {
    owner: ProcessIdentity,
    token: u64,
    session: String,
    next_flow: u64,
    next_speaker: u64,
    flows: HashMap<Connection, Flow>,
    identities: HashMap<String, SpeakerIdentity>,
    active_world: Option<String>,
}

fn acquisition_samples(
    pending: &VecDeque<Pending>,
    now: Instant,
    last_success: Option<Instant>,
) -> Vec<Vec<u8>> {
    // A short quiet interval plus two distinct failed packets detects a changed
    // session without the old fixed five-second delay or reacting to one bad tag.
    if last_success.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(350))
    {
        return Vec::new();
    }
    let Some((connection, ..)) = pending.back() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut samples: Vec<Vec<u8>> = pending
        .iter()
        .rev()
        .filter(|p| {
            &p.0 == connection && now.saturating_duration_since(p.3) < Duration::from_secs(2)
        })
        .filter(|p| last_success.is_none_or(|at| p.3 > at) && super::crypto::encrypted(&p.2))
        .filter(|p| seen.insert(<[u8; 12]>::try_from(&p.2[7..19]).unwrap()))
        .take(8)
        .map(|p| p.2.clone())
        .collect();
    samples.sort_unstable_by_key(Vec::len);
    samples
}

#[allow(clippy::too_many_arguments)]
fn run(
    owner: ProcessIdentity,
    opus_path: std::path::PathBuf,
    mut network: Network,
    config: &PlayerAudioConfig,
    tx: EventSender,
    stop: &Arc<AtomicBool>,
    status: &SharedStatus,
    cache: &SessionCache,
    settings: &Arc<std::sync::RwLock<crate::config::AppConfig>>,
    log: VrchatLog,
    room_context: NetworkCapturePublisher,
) -> Result<(), String> {
    let pid = owner.pid;
    let mut engine = Engine::new(None, config.max_players, tx, Arc::clone(status))
        .with_room_context(room_context.clone());
    let mut pending: VecDeque<Pending> = VecDeque::new();
    let mut pending_bytes = 0usize;
    let mut startup_packets: VecDeque<Pending> = VecDeque::new();
    let mut startup_bytes = 0usize;
    let mut key = None;
    let mut candidate: Option<zeroize::Zeroizing<[u8; 32]>> = None;
    #[cfg(windows)]
    let mut scanner: Option<std::thread::JoinHandle<()>> = None;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let mut scanner: Option<platform::PendingScan> = None;
    #[cfg(windows)]
    let (key_tx, key_rx) = mpsc::sync_channel(1);
    let started = Instant::now();
    let mut refresh = started;
    let mut world_poll = started - Duration::from_secs(1);
    let initial = log.snapshot();
    let initial_matches = initial.process == Some(owner);
    let mut world_ready = initial_matches && initial.ready;
    let mut last_world_session_token = if world_ready {
        initial.world_session_token
    } else {
        None
    };
    engine.set_world_ready(world_ready, false);
    let mut stream_ready_reported = false;
    let mut last_decrypted = started;
    let scan_stop = Arc::new(AtomicBool::new(false));
    let mut retry_at = started;
    let mut retry_delay = Duration::from_secs(10);
    let mut selection_poll = started - Duration::from_secs(1);
    let mut room_restored = false;
    let mut decrypt_buf = zeroize::Zeroizing::new(Vec::with_capacity(2048));
    let result = (|| {
        while !stop.load(Ordering::Relaxed) {
            engine.reconcile_and_begin_batch(&opus_path);
            if selection_poll.elapsed() >= Duration::from_millis(50) {
                let (
                    selection_update,
                    proximity,
                    view_priority,
                    overrides_update,
                    allowlist,
                    self_player_id,
                ) = {
                    let config = settings.read().expect("config lock");
                    let player_audio = &config.audio.output.player_audio;
                    let selection_update = (!engine
                        .selection_matches(player_audio.selected_tracks.as_deref()))
                    .then(|| player_audio.selected_tracks.clone());
                    let proximity = (engine.proximity_config != player_audio.proximity)
                        .then(|| player_audio.proximity.clone());
                    let view_priority = (engine.view_priority_config != player_audio.view_priority)
                        .then(|| player_audio.view_priority.clone());
                    let allowlist = player_audio.source_mode != "everyone";
                    let overrides_update = (engine.source_allowlist != allowlist
                        || engine.source_overrides != player_audio.source_overrides)
                        .then(|| player_audio.source_overrides.clone());
                    let self_player_id = (!engine.self_player_id_matches(&config.vrchat_player_id))
                        .then(|| config.vrchat_player_id.clone());
                    (
                        selection_update,
                        proximity,
                        view_priority,
                        overrides_update,
                        allowlist,
                        self_player_id,
                    )
                };
                if let Some(selection) = selection_update {
                    engine.set_selection(selection);
                }
                if let Some(proximity) = proximity {
                    engine.set_proximity(proximity);
                }
                if let Some(view_priority) = view_priority {
                    engine.set_view_priority(view_priority);
                }
                if let Some(overrides) = overrides_update {
                    engine.set_source_policy(overrides, allowlist);
                } else if engine.source_allowlist != allowlist {
                    let overrides = engine.source_overrides.clone();
                    engine.set_source_policy(overrides, allowlist);
                }
                if let Some(self_player_id) = self_player_id {
                    engine.set_self_player_id(self_player_id);
                }
                selection_poll = Instant::now();
            }
            let refresh_interval = if key.is_none() {
                Duration::from_millis(250)
            } else if last_decrypted.elapsed() < Duration::from_secs(5) {
                Duration::from_secs(5)
            } else {
                Duration::from_secs(1)
            };
            if refresh.elapsed() >= refresh_interval {
                if crate::vrchat_process::identity(pid).ok() != Some(owner) {
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    if !helper_target_exited(owner) {
                        // Read/permission failures are not evidence of exit.
                        crate::vrchat_process::identity(pid)?;
                    }
                    cache.invalidate();
                    break;
                }
                network.refresh()?;
                refresh = Instant::now();
            }
            if world_poll.elapsed() >= Duration::from_millis(250) {
                let snapshot = log.snapshot();
                let log_matches = snapshot.process == Some(owner);
                let ready = log_matches && snapshot.ready;
                let token = if log_matches {
                    snapshot.room_token
                } else {
                    None
                };
                let next_world_session_token = if ready {
                    snapshot.world_session_token
                } else {
                    None
                };
                let session_changed = world_ready
                    && ready
                    && last_world_session_token.is_some()
                    && next_world_session_token != last_world_session_token;
                let was_ready = world_ready;
                world_ready = ready;
                last_world_session_token = next_world_session_token;
                engine.set_world_ready(world_ready, session_changed);
                world_poll = Instant::now();
                if key.is_some()
                    && !room_restored
                    && let Some(token) = token
                {
                    engine.restore_room(cache, owner, token);
                    room_restored = true;
                }
                if scanner.is_none() && Instant::now() >= retry_at {
                    let mut state = status.lock().expect("player status");
                    state.phase = if !world_ready {
                        "waiting_world"
                    } else if key.is_some() {
                        "streaming"
                    } else {
                        "waiting_traffic"
                    };
                    if !world_ready {
                        state.detail = snapshot.error;
                    } else if !was_ready {
                        state.detail = None;
                    }
                }
            }
            network.receive(|connection, incoming, packet, now| {
                engine.note_captured_packet();
                if let Some(plaintext) = key
                    .as_ref()
                    .and_then(|key: &SessionKey| key.decrypt_into(packet, &mut decrypt_buf))
                {
                    last_decrypted = now;
                    let voice_since = engine.voice_enabled_at;
                    let text_since = engine.text_enabled_at;
                    engine.receive_packet(
                        connection,
                        incoming,
                        packet,
                        plaintext,
                        now,
                        world_ready
                            && now.elapsed() <= Duration::from_millis(300)
                            && now >= voice_since,
                        world_ready && now.elapsed() < Duration::from_secs(8) && now >= text_since,
                    );
                } else {
                    pending_bytes += packet.len();
                    pending.push_back((connection, incoming, packet.to_vec(), now));
                    // Keep join/property messages received during acquisition;
                    // voice older than 300 ms is discarded only after decrypting.
                    while pending.len() > 4096
                        || pending_bytes > 16 * 1024 * 1024
                        || pending
                            .front()
                            .is_some_and(|p| world_ready && p.3.elapsed() > Duration::from_secs(10))
                    {
                        if let Some(packet) = pending.pop_front() {
                            pending_bytes -= packet.2.len();
                            // Retain a bounded prefix of the join handshake even
                            // when a long world load pushes it out of the recent
                            // packet queue. Only metadata will be replayed later.
                            if key.is_none()
                                && startup_packets.len() < 512
                                && startup_bytes + packet.2.len() <= 2 * 1024 * 1024
                            {
                                startup_bytes += packet.2.len();
                                startup_packets.push_back(packet);
                            }
                        }
                    }
                }
            })?;
            engine.end_batch(Instant::now());
            #[cfg(windows)]
            if let Ok(result) = key_rx.try_recv() {
                if let Some(thread) = scanner.take() {
                    let _ = thread.join();
                }
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match result {
                    Ok(bytes) => candidate = Some(bytes),
                    Err(error) => {
                        retry_at = Instant::now() + retry_delay;
                        retry_delay = (retry_delay * 2).min(Duration::from_secs(60));
                        let mut state = status.lock().expect("player status");
                        state.phase = "retrying_key";
                        state.detail = Some(error);
                    }
                }
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if let Some(pending_scan) = scanner.as_ref()
                && let Some(result) = network.poll_key_scan(pending_scan)
            {
                scanner = None;
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match result {
                    Ok(bytes) => candidate = Some(bytes),
                    Err(error) => {
                        network.refresh()?;
                        retry_at = Instant::now() + retry_delay;
                        retry_delay = (retry_delay * 2).min(Duration::from_secs(60));
                        let mut state = status.lock().expect("player status");
                        state.phase = "retrying_key";
                        state.detail = Some(error);
                    }
                }
            }
            if scanner.is_none() && Instant::now() >= retry_at && pending.len() >= 2 {
                if key.is_none() {
                    status.lock().expect("player status").phase = if world_ready {
                        "waiting_key"
                    } else {
                        "waiting_world"
                    };
                }
                let samples = acquisition_samples(
                    &pending,
                    Instant::now(),
                    key.as_ref().map(|_| last_decrypted),
                );
                if samples.len() >= 2 {
                    let verification_started = Instant::now();
                    let mut from_cache = false;
                    let lookup = if let Some(bytes) = candidate.as_ref() {
                        match cache::verify(bytes, &samples) {
                            Verification::Valid => Lookup::Verified(candidate.take().unwrap()),
                            Verification::Pending => Lookup::Pending,
                            Verification::Invalid => {
                                candidate = None;
                                Lookup::Missing
                            }
                        }
                    } else {
                        from_cache = true;
                        cache.lookup(owner, &samples)
                    };
                    match lookup {
                        Lookup::Verified(bytes) => {
                            let acquired = SessionKey::new(&bytes);
                            cache.store(owner, bytes);
                            if !room_restored {
                                let snapshot = log.snapshot();
                                if snapshot.process == Some(owner)
                                    && let Some(token) = snapshot.room_token
                                {
                                    engine.restore_room(cache, owner, token);
                                    room_restored = true;
                                }
                            }
                            if key.take().is_some() {
                                engine.clear();
                            }
                            for (connection, incoming, packet, at) in
                                startup_packets.drain(..).chain(pending.drain(..))
                            {
                                if let Some(plaintext) =
                                    acquired.decrypt_into(&packet, &mut decrypt_buf)
                                {
                                    let voice_since = engine.voice_enabled_at;
                                    let text_since = engine.text_enabled_at;
                                    engine.receive_packet(
                                        connection,
                                        incoming,
                                        &packet,
                                        plaintext,
                                        at,
                                        world_ready
                                            && at.elapsed() <= Duration::from_millis(300)
                                            && at >= voice_since,
                                        world_ready
                                            && at.elapsed() < Duration::from_secs(8)
                                            && at >= text_since,
                                    );
                                }
                            }
                            pending_bytes = 0;
                            startup_bytes = 0;
                            last_decrypted = Instant::now();
                            key = Some(acquired);
                            let mut state = status.lock().expect("player status");
                            state.phase = if world_ready {
                                "streaming"
                            } else {
                                "waiting_world"
                            };
                            state.detail = None;
                            retry_delay = Duration::from_secs(10);
                            if from_cache {
                                state.key_scan = Some(super::KeyScanProgress {
                                    stage: "cached",
                                    scanned_bytes: 0,
                                    total_bytes: 0,
                                    candidates_tested: 0,
                                    elapsed_ms: verification_started.elapsed().as_millis() as u64,
                                    scan_elapsed_ms: 0,
                                    workers: 0,
                                });
                                tracing::info!(
                                    "player audio reused authenticated login-session key"
                                );
                            }
                        }
                        Lookup::Pending => {}
                        Lookup::Missing => {
                            if key.take().is_some() {
                                engine.clear();
                            }
                            if world_ready {
                                #[cfg(windows)]
                                let stop = Arc::clone(&scan_stop);
                                #[cfg(windows)]
                                let key_tx = key_tx.clone();
                                {
                                    let mut state = status.lock().expect("player status");
                                    state.phase = "acquiring_key";
                                    state.key_scan = None;
                                    state.detail = None;
                                }
                                #[cfg(windows)]
                                {
                                    let scan_status = Arc::clone(status);
                                    let pagefile_drive = config.pagefile_drive.clone();
                                    scanner = Some(std::thread::spawn(move || {
                                        let _ = key_tx.send(super::key::acquire(
                                            pid,
                                            &pagefile_drive,
                                            &samples,
                                            &stop,
                                            &scan_status,
                                        ));
                                    }));
                                }
                                #[cfg(any(target_os = "linux", target_os = "macos"))]
                                {
                                    match network.start_key_scan(&samples) {
                                        Ok(pending_scan) => scanner = Some(pending_scan),
                                        Err(error) => {
                                            network.refresh()?;
                                            retry_at = Instant::now() + retry_delay;
                                            retry_delay =
                                                (retry_delay * 2).min(Duration::from_secs(60));
                                            let mut state = status.lock().expect("player status");
                                            state.phase = "retrying_key";
                                            state.detail = Some(error);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if std::mem::take(&mut engine.room_context_resync) {
                stream_ready_reported = false;
            }
            let stream_ready = world_ready && key.is_some();
            if stream_ready != stream_ready_reported {
                room_context.set_stream_ready(stream_ready);
                stream_ready_reported = stream_ready;
            }
            engine.tick(Instant::now());
            if engine.tx.is_closed() {
                break;
            }
            let now = Instant::now();
            let refresh_interval = if key.is_none() {
                Duration::from_millis(250)
            } else if last_decrypted.elapsed() < Duration::from_secs(5) {
                Duration::from_secs(5)
            } else {
                Duration::from_secs(1)
            };
            let next_refresh = refresh_interval.saturating_sub(refresh.elapsed());
            let next_world = Duration::from_millis(250).saturating_sub(world_poll.elapsed());
            let timeout = if let Some(playout_wait) = engine.next_playout_delay(now) {
                playout_wait.min(Duration::from_millis(20))
            } else if scanner.is_some() {
                Duration::from_millis(25)
            } else {
                next_refresh.min(next_world).max(Duration::from_millis(1))
            };
            network.wait(timeout);
        }
        Ok(())
    })();
    scan_stop.store(true, Ordering::Relaxed);
    #[cfg(windows)]
    if let Some(thread) = scanner {
        let _ = thread.join();
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(pending_scan) = scanner {
        network.cancel_key_scan(pending_scan);
    }
    engine.close_tracks();
    engine.clear_text();
    engine.clear_proximity();
    if result.is_err() {
        engine.identities.clear();
        engine.roster_dirty = true;
    }
    engine.publish_roster(Instant::now());
    room_context.invalidate_network_room();
    if result.is_ok() && key.is_some() && stop.load(Ordering::Relaxed) {
        let snapshot = log.snapshot();
        if snapshot.process == Some(owner)
            && let Some(token) = snapshot.room_token
        {
            *cache.room.lock().expect("room identity cache") =
                Some(engine.take_metadata(owner, token));
        }
    }
    result
}

struct Flow {
    number: u64,
    epoch: u64,
    world: Option<String>,
    inbound: Parser,
    outbound: Parser,
    nonces: VecDeque<(bool, [u8; 12])>,
    nonce_set: HashSet<(bool, [u8; 12])>,
    last_seen: Instant,
    participants: HashMap<u16, Participant>,
    next_participant: u64,
}

#[derive(Clone)]
struct Participant {
    speaker_id: Arc<str>,
    display_name: Option<String>,
    user_id: Option<String>,
}

fn get_or_insert_participant<'a>(
    participants: &'a mut HashMap<u16, Participant>,
    next_participant: &mut u64,
    actor: u16,
    session: &str,
    flow_number: u64,
    epoch: u64,
) -> Option<&'a mut Participant> {
    if !participants.contains_key(&actor) && participants.len() >= 512 {
        return None;
    }
    Some(participants.entry(actor).or_insert_with(|| {
        *next_participant += 1;
        let generation = *next_participant;
        Participant {
            speaker_id: format!("{session}:{flow_number}:{epoch}:{actor}:{generation}").into(),
            display_name: None,
            user_id: None,
        }
    }))
}

fn photon_header(message: &[u8]) -> Option<(u8, u8)> {
    let at = message
        .windows(2)
        .take(9)
        .position(|bytes| matches!(bytes, [0xf3, 2] | [0xf3, 4]))?;
    Some((message[at + 1], *message.get(at + 2)?))
}

struct Track {
    speaker: SpeakerIdentity,
    buffer: JitterBuffer,
    decoder: Decoder,
    received: Instant,
    next_playout: Instant,
    parked: bool,
    pending: VecDeque<f32>,
    position: u64,
}
struct Engine {
    opus: Option<Arc<Opus>>,
    voice_generation: u64,
    voice_enabled_at: Instant,
    text_enabled: bool,
    text_generation: u64,
    text_enabled_at: Instant,
    recent_text: super::chatbox::Deduplicator,
    maximum: usize,
    session: String,
    next_flow: u64,
    next_speaker: u64,
    flows: HashMap<Connection, Flow>,
    tracks: HashMap<String, Track>,
    identities: HashMap<String, SpeakerIdentity>,
    selection: Option<HashSet<String>>,
    source_overrides: BTreeMap<String, PlayerSourceOverride>,
    source_allowlist: bool,
    self_player_id: Option<String>,
    roster_dirty: bool,
    active_world: Option<String>,
    world_ready: bool,
    joined_since_ready: bool,
    departed_connections: HashSet<Connection>,
    tx: EventSender,
    status: SharedStatus,
    blocked_players: Arc<std::sync::Mutex<HashSet<String>>>,
    proximity: super::proximity::Registry,
    proximity_config: PlayerProximityConfig,
    view_priority_config: PlayerViewPriorityConfig,
    admitted_proximity: HashSet<String>,
    admission_pending: HashSet<String>,
    proximity_status_at: Instant,
    room_context: Option<NetworkCapturePublisher>,
    room_context_resync: bool,
    voice_spatial_active: bool,
    proximity_active: bool,
    batching: bool,
    cached_outputs: (bool, bool, bool),
    pending_captured: u64,
    pending_decrypted: u64,
    pending_excluded: u64,
    pending_unknown: u64,
    spatial_dirty: bool,
    spatial_voice_flag: bool,
    last_spatial_publish: Instant,
    potentially_blocked: HashSet<String>,
    view_priority_published: bool,
    last_active_players: usize,
    pending_events: Vec<AudioEvent>,
    scratch_voices: Vec<(VoicePacket, Arc<str>)>,
    scratch_texts: Vec<(String, Participant)>,
    scratch_updates: Vec<Participant>,
    scratch_departures: Vec<Arc<str>>,
    scratch_positions: Vec<(Arc<str>, super::proximity::Position)>,
}

impl Engine {
    fn reconcile_and_begin_batch(&mut self, default_path: &std::path::Path) {
        let (voice_enabled, chatbox_enabled, standby, voice_generation, text_generation, opus_path) = {
            let outputs = self.tx.0.lock().expect("network outputs");
            self.maximum = outputs.max_players;
            let voice_enabled = outputs.voice_enabled();
            let chatbox_enabled = outputs.chatbox_enabled();
            let voice_generation = outputs.voice_generation;
            let opus_path = (voice_enabled
                && (self.opus.is_none() || voice_generation != self.voice_generation))
                .then(|| {
                    if outputs.opus_library_path.is_empty() {
                        default_path.to_path_buf()
                    } else {
                        outputs.opus_library_path.clone().into()
                    }
                });
            self.cached_outputs = (voice_enabled, chatbox_enabled, outputs.standby_active);
            self.batching = true;
            (
                voice_enabled,
                chatbox_enabled,
                outputs.standby_active,
                voice_generation,
                outputs.text_generation,
                opus_path,
            )
        };
        self.apply_voice_reconcile(
            voice_enabled,
            chatbox_enabled,
            standby,
            voice_generation,
            opus_path,
        );
        self.apply_text_reconcile(chatbox_enabled, voice_enabled, standby, text_generation);
    }

    fn apply_voice_reconcile(
        &mut self,
        enabled: bool,
        chatbox_enabled: bool,
        standby: bool,
        generation: u64,
        path: Option<std::path::PathBuf>,
    ) {
        if !enabled {
            if chatbox_enabled || standby {
                self.clear_voice_spatial();
            } else {
                self.clear_proximity();
            }
            if !self.tracks.is_empty() {
                self.roster_dirty = true;
            }
            self.tracks.clear();
            self.opus = None;
        } else if self.opus.is_none() || generation != self.voice_generation {
            if chatbox_enabled || standby {
                self.clear_voice_spatial();
            } else {
                self.clear_proximity();
            }
            self.tracks.clear();
            self.voice_generation = generation;
            self.voice_enabled_at = Instant::now();
            self.roster_dirty = true;
            self.room_context_resync = true;
            if let Some(path) = path {
                match Opus::load(&path) {
                    Ok(opus) => self.opus = Some(opus),
                    Err(error) => {
                        tracing::warn!(%error, path = %path.display(), "VRChat player audio Opus load failed");
                        self.tx
                            .0
                            .lock()
                            .expect("network outputs")
                            .voice_failed(error);
                    }
                }
            }
        }
    }

    fn apply_text_reconcile(
        &mut self,
        enabled: bool,
        voice_enabled: bool,
        standby: bool,
        generation: u64,
    ) {
        if enabled != self.text_enabled || generation != self.text_generation {
            self.clear_text();
            self.text_enabled = enabled;
            self.text_enabled_at = Instant::now();
            if enabled {
                self.roster_dirty = true;
                self.room_context_resync = true;
            } else if !voice_enabled && !standby {
                self.clear_proximity();
            }
        }
    }

    #[cfg(test)]
    fn reconcile_voice(&mut self, path: &std::path::Path) {
        let (enabled, chatbox_enabled, standby, generation, path) = {
            let outputs = self.tx.0.lock().expect("network outputs");
            self.maximum = outputs.max_players;
            let enabled = outputs.voice_enabled();
            let generation = outputs.voice_generation;
            let load_path = (enabled
                && (self.opus.is_none() || generation != self.voice_generation))
                .then(|| {
                    if outputs.opus_library_path.is_empty() {
                        path.to_path_buf()
                    } else {
                        outputs.opus_library_path.clone().into()
                    }
                });
            (
                enabled,
                outputs.chatbox_enabled(),
                outputs.standby_active,
                generation,
                load_path,
            )
        };
        self.apply_voice_reconcile(enabled, chatbox_enabled, standby, generation, path);
    }

    #[cfg(test)]
    fn reconcile_text(&mut self) {
        let (enabled, voice_enabled, standby, generation) = {
            let outputs = self.tx.0.lock().expect("network outputs");
            (
                outputs.chatbox_enabled(),
                outputs.voice_enabled(),
                outputs.standby_active,
                outputs.text_generation,
            )
        };
        self.apply_text_reconcile(enabled, voice_enabled, standby, generation);
    }

    fn clear_text(&mut self) {
        self.recent_text.clear();
        let mut outputs = self.tx.0.lock().expect("network outputs");
        outputs.invalidate_text();
        outputs.text_generation += 1;
        self.text_generation = outputs.text_generation;
    }

    fn text(&mut self, speaker: SpeakerIdentity, text: String, now: Instant) {
        use super::chatbox::Outcome;
        use crate::vrchat_chatbox::{ChatboxEvent, ChatboxMessage};
        let is_self = self.is_self_speaker(&speaker);
        if !is_self {
            if self.source_blocked(&speaker.id).1 {
                return;
            }
            let admission = self.proximity.admission(
                &speaker.id,
                self.proximity_config.enabled,
                self.proximity_config.radius_m,
                now,
            );
            if matches!(
                admission,
                super::proximity::Admission::OutOfRange | super::proximity::Admission::Unknown
            ) {
                let active = {
                    let outputs = self.tx.0.lock().expect("network outputs");
                    outputs.chatbox_enabled() && outputs.text_generation == self.text_generation
                };
                if active {
                    if self.batching {
                        if admission == super::proximity::Admission::Unknown {
                            self.pending_unknown += 1;
                        } else {
                            self.pending_excluded += 1;
                        }
                    } else {
                        let mut status = self.status.lock().expect("player status");
                        if admission == super::proximity::Admission::Unknown {
                            status.proximity.unknown_packets += 1;
                        } else {
                            status.proximity.excluded_packets += 1;
                        }
                    }
                }
                return;
            }
        }
        let mut outputs = self.tx.0.lock().expect("network outputs");
        if !outputs.chatbox_enabled() || outputs.text_generation != self.text_generation {
            return;
        }
        outputs.chatbox_status.received += 1;
        match self.recent_text.classify(&speaker.id, &text, now) {
            Outcome::Duplicate => outputs.chatbox_status.duplicates += 1,
            Outcome::TooLong => outputs.chatbox_status.dropped += 1,
            Outcome::Cleared => {}
            Outcome::Candidate => {
                let validity = outputs.validity(&speaker.id, now);
                let event = ChatboxEvent::Message(ChatboxMessage {
                    text: text.clone(),
                    speaker: speaker.clone(),
                    is_self,
                    received_at: crate::models::now_iso8601(),
                    validity,
                });
                if outputs
                    .chatbox
                    .as_ref()
                    .is_some_and(|tx| tx.try_send(event).is_ok())
                {
                    self.recent_text.commit(&speaker.id, &text, now);
                    outputs.chatbox_status.accepted += 1;
                } else {
                    outputs.chatbox_status.dropped += 1;
                }
            }
        }
    }

    fn take_metadata(&mut self, owner: ProcessIdentity, token: u64) -> RoomMetadata {
        self.clear_proximity();
        let mut flows = std::mem::take(&mut self.flows);
        for flow in flows.values_mut() {
            flow.inbound = Parser::default();
            flow.outbound = Parser::default();
        }
        RoomMetadata {
            owner,
            token,
            session: self.session.clone(),
            next_flow: self.next_flow,
            next_speaker: self.next_speaker,
            flows,
            identities: std::mem::take(&mut self.identities),
            active_world: self.active_world.take(),
        }
    }
    fn restore_room(&mut self, cache: &SessionCache, owner: ProcessIdentity, token: u64) {
        let Some(room) = cache.room.lock().expect("room identity cache").take() else {
            return;
        };
        // Any intervening join/leave invalidates actor assignments. Never guess
        // a name by list position or reuse an old actor after membership changed.
        if room.owner != owner || room.token != token || !self.identities.is_empty() {
            return;
        }
        self.session = room.session;
        self.next_flow = room.next_flow;
        self.next_speaker = room.next_speaker;
        self.flows = room.flows;
        self.identities = room.identities;
        self.active_world = room.active_world;
        self.roster_dirty = true;
    }
    fn new(
        opus: impl Into<Option<Arc<Opus>>>,
        maximum: usize,
        tx: impl Into<EventSender>,
        status: SharedStatus,
    ) -> Self {
        let blocked_players = Arc::clone(
            &status
                .lock()
                .expect("player status")
                .proximity
                .blocked_players,
        );
        Self {
            opus: opus.into(),
            voice_generation: 0,
            voice_enabled_at: Instant::now(),
            text_enabled: false,
            text_generation: 0,
            text_enabled_at: Instant::now(),
            recent_text: Default::default(),
            maximum,
            session: format!("vrc:{}", uuid::Uuid::new_v4()),
            next_flow: 0,
            next_speaker: 0,
            flows: HashMap::new(),
            tracks: HashMap::new(),
            identities: HashMap::new(),
            selection: None,
            source_overrides: BTreeMap::new(),
            source_allowlist: true,
            self_player_id: None,
            roster_dirty: false,
            active_world: None,
            world_ready: true,
            joined_since_ready: false,
            departed_connections: HashSet::new(),
            tx: tx.into(),
            status,
            blocked_players,
            proximity: super::proximity::Registry::default(),
            proximity_config: PlayerProximityConfig::default(),
            view_priority_config: PlayerViewPriorityConfig::default(),
            admitted_proximity: HashSet::new(),
            admission_pending: HashSet::new(),
            proximity_status_at: Instant::now() - Duration::from_secs(1),
            room_context: None,
            room_context_resync: false,
            voice_spatial_active: false,
            proximity_active: false,
            batching: false,
            cached_outputs: (false, false, false),
            pending_captured: 0,
            pending_decrypted: 0,
            pending_excluded: 0,
            pending_unknown: 0,
            spatial_dirty: false,
            spatial_voice_flag: false,
            last_spatial_publish: Instant::now() - Duration::from_secs(1),
            potentially_blocked: HashSet::new(),
            view_priority_published: false,
            last_active_players: 0,
            pending_events: Vec::new(),
            scratch_voices: Vec::new(),
            scratch_texts: Vec::new(),
            scratch_updates: Vec::new(),
            scratch_departures: Vec::new(),
            scratch_positions: Vec::new(),
        }
    }

    fn spatial_features_enabled(&self) -> bool {
        self.proximity_config.enabled || self.view_priority_config.enabled
    }

    fn note_captured_packet(&mut self) {
        if self.batching {
            self.pending_captured += 1;
        } else {
            self.status.lock().expect("player status").captured_packets += 1;
        }
    }

    fn end_batch(&mut self, now: Instant) {
        self.batching = false;
        if self.pending_captured != 0
            || self.pending_decrypted != 0
            || self.pending_excluded != 0
            || self.pending_unknown != 0
        {
            let mut status = self.status.lock().expect("player status");
            status.captured_packets += std::mem::take(&mut self.pending_captured);
            status.decrypted_packets += std::mem::take(&mut self.pending_decrypted);
            status.proximity.excluded_packets += std::mem::take(&mut self.pending_excluded);
            status.proximity.unknown_packets += std::mem::take(&mut self.pending_unknown);
        }
        if self.spatial_dirty
            && self.spatial_features_enabled()
            && now.saturating_duration_since(self.last_spatial_publish) >= Duration::from_millis(50)
        {
            self.spatial_dirty = false;
            self.last_spatial_publish = now;
            self.publish_spatial_state(now, self.spatial_voice_flag, true);
        }
    }

    fn selection_matches(&self, ids: Option<&[String]>) -> bool {
        match (&self.selection, ids) {
            (None, None) => true,
            (Some(set), Some(list)) => {
                list.iter().all(|id| set.contains(id))
                    && (set.len() == list.len()
                        || set.iter().all(|id| list.iter().any(|item| item == id)))
            }
            _ => false,
        }
    }

    fn self_player_id_matches(&self, player_id: &str) -> bool {
        let trimmed = player_id.trim();
        match &self.self_player_id {
            None => trimmed.is_empty(),
            Some(current) => current == trimmed,
        }
    }

    fn next_playout_delay(&self, now: Instant) -> Option<Duration> {
        self.tracks
            .values()
            .filter(|track| !track.parked)
            .map(|track| track.next_playout.saturating_duration_since(now))
            .min()
    }

    fn with_room_context(mut self, room_context: NetworkCapturePublisher) -> Self {
        self.room_context = Some(room_context);
        self
    }

    fn invalidate_room_context(&self) {
        if let Some(publisher) = &self.room_context {
            publisher.invalidate_network_room();
        }
    }
    fn selected(&self, id: &str) -> bool {
        self.selection.as_ref().is_none_or(|ids| {
            self.identities
                .get(id)
                .and_then(|speaker| speaker.user_id.as_ref())
                .is_some_and(|user_id| ids.contains(user_id))
        })
    }
    fn set_selection(&mut self, ids: Option<Vec<String>>) {
        let selection = ids.map(|ids| ids.into_iter().collect());
        if self.selection == selection {
            return;
        }
        self.selection = selection;
        let closed: Vec<_> = self
            .tracks
            .keys()
            .filter(|id| !self.selected(id))
            .cloned()
            .collect();
        for id in closed {
            self.close(&id);
        }
        self.roster_dirty = true;
    }
    /// Applies the admission policy. In allowlist mode both sources stay off for
    /// accounts without an entry; in everyone mode both stay on unless an entry
    /// disables one. Entries are keyed by stable accounts, so a track may already
    /// be decoding when a rule or the mode changes.
    fn set_source_policy(
        &mut self,
        overrides: BTreeMap<String, PlayerSourceOverride>,
        allowlist: bool,
    ) {
        if self.source_overrides == overrides && self.source_allowlist == allowlist {
            return;
        }
        self.source_overrides = overrides;
        self.source_allowlist = allowlist;
        let affected: Vec<_> = self.identities.keys().cloned().collect();
        for id in affected {
            self.apply_source_rule(&id);
        }
    }
    /// Known accounts follow the configured mode. An actor without a stable
    /// account cannot be enabled from the interface, so the allow list keeps
    /// both sources off until its identity resolves.
    fn source_blocked(&self, id: &str) -> (bool, bool) {
        let Some(user_id) = self
            .identities
            .get(id)
            .and_then(|speaker| speaker.user_id.as_ref())
        else {
            return (self.source_allowlist, self.source_allowlist);
        };
        let rule = self.source_overrides.get(user_id);
        let unmatched = self.source_allowlist;
        (
            rule.map_or(unmatched, |rule| rule.voice_disabled),
            rule.map_or(unmatched, |rule| rule.chatbox_disabled),
        )
    }
    fn is_self_speaker(&self, speaker: &SpeakerIdentity) -> bool {
        let Some(self_id) = self.self_player_id.as_deref() else {
            return false;
        };
        speaker
            .display_name
            .as_deref()
            .map(str::trim)
            .is_some_and(|name| name.eq_ignore_ascii_case(self_id))
            || speaker
                .user_id
                .as_deref()
                .map(str::trim)
                .is_some_and(|uid| uid.eq_ignore_ascii_case(self_id))
    }
    fn set_self_player_id(&mut self, player_id: String) {
        let next_id = Some(player_id.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if self.self_player_id == next_id {
            return;
        }
        let previous_self_ids: Vec<_> = self
            .identities
            .iter()
            .filter(|(_, speaker)| self.is_self_speaker(speaker))
            .map(|(id, _)| id.clone())
            .collect();
        self.self_player_id = next_id;
        self.roster_dirty = true;
        for id in previous_self_ids {
            self.apply_source_rule(&id);
        }
    }
    fn apply_source_rule(&mut self, id: &str) {
        let (voice_blocked, chatbox_blocked) = self.source_blocked(id);
        let is_self = self
            .identities
            .get(id)
            .is_some_and(|speaker| self.is_self_speaker(speaker));
        if voice_blocked {
            self.retire_excluded(id);
        }
        if chatbox_blocked && !is_self {
            self.recent_text.remove(id);
            self.tx
                .0
                .lock()
                .expect("network outputs")
                .invalidate_scope(id);
        }
    }
    fn set_view_priority(&mut self, config: PlayerViewPriorityConfig) {
        if self.view_priority_config == config {
            return;
        }
        self.view_priority_config = config;
        self.publish_view_priority(Instant::now());
    }
    fn set_proximity(&mut self, config: PlayerProximityConfig) {
        if self.proximity_config == config {
            return;
        }
        let enabling = config.enabled && !self.proximity_config.enabled;
        let disabling = !config.enabled && self.proximity_config.enabled;
        self.proximity_config = config;
        self.status.lock().expect("player status").proximity.enabled =
            self.proximity_config.enabled;
        if enabling {
            for id in self.identities.keys().cloned().collect::<Vec<_>>() {
                self.close_excluded(&id);
            }
        }
        if disabling {
            let blocked = self
                .blocked_players
                .lock()
                .expect("blocked players")
                .iter()
                .cloned()
                .collect::<Vec<_>>();
            for id in blocked {
                self.notify_admitted(&id);
            }
        }
        self.refresh_proximity(Instant::now());
    }
    fn remember(
        &mut self,
        id: String,
        name: Option<String>,
        user_id: Option<String>,
    ) -> SpeakerIdentity {
        let old = self.identities.get(&id);
        let changed = old.is_none_or(|speaker| {
            (name.is_some() && speaker.display_name != name)
                || (user_id.is_some() && speaker.user_id != user_id)
        });
        let speaker = self.identities.entry(id.clone()).or_insert_with(|| {
            let index = self.next_speaker;
            self.next_speaker += 1;
            SpeakerIdentity {
                id,
                index,
                display_name: None,
                user_id: None,
            }
        });
        if name.is_some() {
            speaker.display_name = name;
        }
        if user_id.is_some() {
            speaker.user_id = user_id;
        }
        let speaker = speaker.clone();
        if changed {
            self.roster_dirty = true;
            self.tx
                .0
                .lock()
                .expect("network outputs")
                .speaker(speaker.clone());
            // A user ID resolved after the last settings poll can enable a rule.
            self.apply_source_rule(&speaker.id);
        }
        speaker
    }
    #[cfg(test)]
    fn receive(
        &mut self,
        connection: Connection,
        incoming: bool,
        packet: &[u8],
        plaintext: &[u8],
        now: Instant,
    ) {
        self.receive_packet(connection, incoming, packet, plaintext, now, true, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn receive_packet(
        &mut self,
        connection: Connection,
        incoming: bool,
        packet: &[u8],
        plaintext: &[u8],
        now: Instant,
        allow_voice: bool,
        allow_text: bool,
    ) {
        if self.batching {
            self.pending_decrypted += 1;
        } else {
            self.status.lock().expect("player status").decrypted_packets += 1;
        }
        let is_departed = self.departed_connections.contains(&connection);
        if incoming && is_departed {
            return;
        }
        if !self.flows.contains_key(&connection) {
            if self.flows.len() >= 32 {
                self.flows
                    .retain(|_, flow| flow.last_seen.elapsed() < Duration::from_secs(30));
            }
            if self.flows.len() >= 32 {
                return;
            }
            self.next_flow += 1;
            self.flows.insert(
                connection.clone(),
                Flow {
                    number: self.next_flow,
                    epoch: 0,
                    world: None,
                    inbound: Parser::default(),
                    outbound: Parser::default(),
                    nonces: VecDeque::with_capacity(513),
                    nonce_set: HashSet::with_capacity(513),
                    last_seen: now,
                    participants: HashMap::new(),
                    next_participant: 0,
                },
            );
        }
        let (voice_enabled, chatbox_enabled, standby) = if self.batching {
            self.cached_outputs
        } else {
            let outputs = self.tx.0.lock().expect("network outputs");
            (
                outputs.voice_enabled(),
                outputs.chatbox_enabled(),
                outputs.standby_active,
            )
        };
        let voice_spatial = allow_voice && voice_enabled;
        let text_spatial = self.text_enabled && allow_text && chatbox_enabled;
        let spatial_enabled =
            voice_spatial || text_spatial || (standby && self.proximity_config.enabled);
        let session = &self.session;
        let text_enabled = self.text_enabled;
        let opus_loaded = self.opus.is_some();
        let flow = self.flows.get_mut(&connection).unwrap();
        let nonce: [u8; 12] = packet[7..19].try_into().unwrap();
        if !flow.nonce_set.insert((incoming, nonce)) {
            return;
        }
        flow.nonces.push_back((incoming, nonce));
        if flow.nonces.len() > 512
            && let Some(evicted) = flow.nonces.pop_front()
        {
            flow.nonce_set.remove(&evicted);
        }
        flow.last_seen = now;
        let flow_number = flow.number;
        let mut voices = std::mem::take(&mut self.scratch_voices);
        voices.clear();
        let mut texts = std::mem::take(&mut self.scratch_texts);
        texts.clear();
        let mut updates = std::mem::take(&mut self.scratch_updates);
        updates.clear();
        let mut departures = std::mem::take(&mut self.scratch_departures);
        departures.clear();
        let mut local_position: Option<super::proximity::Position> = None;
        let mut local_yaw: Option<(u32, f32)> = None;
        let mut player_positions = std::mem::take(&mut self.scratch_positions);
        player_positions.clear();
        let mut changed = false;
        let mut joined_room = None;
        let view_priority_enabled = self.view_priority_config.enabled;
        if !incoming {
            let Flow {
                outbound,
                world: flow_world,
                epoch,
                inbound,
                participants,
                ..
            } = flow;
            outbound.for_each_message(plaintext, now, |message| match photon_header(message) {
                Some((2, 226)) => {
                    if let Some(world) = protocol::joined_world(message) {
                        joined_room = Some(world.clone());
                        if flow_world.as_ref() != Some(&world) {
                            *flow_world = Some(world);
                            *epoch += 1;
                            *inbound = Parser::default();
                            participants.clear();
                            changed = true;
                        }
                    }
                }
                Some((2, 0xfd)) if spatial_enabled && !is_departed => {
                    if let Some(decoded) = super::proximity::decode_message(message)
                        && let super::proximity::PositionDecode::Sample(position) = decoded.position
                    {
                        if local_position.is_none_or(|previous| {
                            super::proximity::newer_tick(position.tick, previous.tick)
                        }) {
                            local_position = Some(position);
                        }
                        if voice_spatial
                            && view_priority_enabled
                            && let Some(yaw) = decoded.yaw_deg
                            && local_yaw.is_none_or(|(tick, _)| {
                                super::proximity::newer_tick(position.tick, tick)
                            })
                        {
                            local_yaw = Some((position.tick, yaw));
                        }
                    }
                }
                _ => {}
            });
        } else {
            let Flow {
                inbound,
                epoch,
                participants,
                next_participant,
                ..
            } = flow;
            let epoch_val = *epoch;
            inbound.for_each_message(plaintext, now, |message| match photon_header(message) {
                Some((4, 12)) if spatial_enabled => {
                    if let Some(super::proximity::DecodedMessage {
                        actor: Some(actor),
                        position: super::proximity::PositionDecode::Sample(position),
                        ..
                    }) = super::proximity::decode_message(message)
                        && let Some(participant) = get_or_insert_participant(
                            participants,
                            next_participant,
                            actor,
                            session,
                            flow_number,
                            epoch_val,
                        )
                    {
                        player_positions.push((Arc::clone(&participant.speaker_id), position));
                    }
                }
                Some((4, 42 | 253..=255)) => {
                    for update in super::names::updates(message) {
                        match update {
                            super::names::Update::Name {
                                actor,
                                display_name,
                                user_id,
                            } => {
                                if participants.get(&actor).is_some_and(|participant| {
                                    participant.user_id.is_some()
                                        && user_id.is_some()
                                        && participant.user_id != user_id
                                }) && let Some(previous) = participants.remove(&actor)
                                {
                                    departures.push(previous.speaker_id);
                                }
                                if let Some(ref uid) = user_id {
                                    let stale_actors: Vec<_> = participants
                                        .iter()
                                        .filter(|(other_actor, participant)| {
                                            **other_actor != actor
                                                && participant.user_id.as_deref()
                                                    == Some(uid.as_str())
                                        })
                                        .map(|(other_actor, _)| *other_actor)
                                        .collect();
                                    for stale_actor in stale_actors {
                                        if let Some(previous) = participants.remove(&stale_actor) {
                                            departures.push(previous.speaker_id);
                                        }
                                    }
                                }
                                if let Some(participant) = get_or_insert_participant(
                                    participants,
                                    next_participant,
                                    actor,
                                    session,
                                    flow_number,
                                    epoch_val,
                                ) && ((display_name.is_some()
                                    && participant.display_name != display_name)
                                    || (user_id.is_some() && participant.user_id != user_id))
                                {
                                    if display_name.is_some() {
                                        participant.display_name = display_name;
                                    }
                                    if user_id.is_some() {
                                        participant.user_id = user_id;
                                    }
                                    updates.push(participant.clone());
                                }
                            }
                            super::names::Update::Left(actor) => {
                                if let Some(participant) = participants.remove(&actor) {
                                    departures.push(participant.speaker_id);
                                }
                            }
                        }
                    }
                }
                Some((4, 43)) if text_enabled && allow_text => {
                    if let Some((actor, text)) = super::chatbox::parse(message)
                        && let Some(participant) = get_or_insert_participant(
                            participants,
                            next_participant,
                            actor,
                            session,
                            flow_number,
                            epoch_val,
                        )
                    {
                        texts.push((text, participant.clone()));
                    }
                }
                Some((4, 1)) if allow_voice && opus_loaded => {
                    if let Some(packets) = protocol::voice(message) {
                        for packet in packets {
                            if let Some(participant) = get_or_insert_participant(
                                participants,
                                next_participant,
                                packet.actor,
                                session,
                                flow_number,
                                epoch_val,
                            ) {
                                voices.push((packet, Arc::clone(&participant.speaker_id)));
                            }
                        }
                    }
                }
                _ => {}
            });
        }
        let epoch = flow.epoch;
        if let Some(world) = joined_room {
            self.departed_connections.remove(&connection);
            if changed || self.active_world.as_ref() != Some(&world) {
                let had_previous_room = self.active_world.is_some()
                    || !self.identities.is_empty()
                    || self.flows.values().any(|flow| flow.number != flow_number);
                let other_connections: Vec<_> = self
                    .flows
                    .iter()
                    .filter(|(_, flow)| flow.number != flow_number)
                    .map(|(conn, _)| conn.clone())
                    .collect();
                for conn in other_connections {
                    self.record_departed_connection(conn);
                }
                self.close_tracks_excluded();
                self.clear_text();
                self.clear_proximity();
                self.identities.clear();
                self.flows.retain(|_, flow| flow.number == flow_number);
                self.active_world = Some(world);
                if self.world_ready && had_previous_room {
                    self.joined_since_ready = true;
                }
                self.roster_dirty = true;
                self.invalidate_room_context();
            }
        } else if changed {
            self.clear_text();
            self.clear_proximity();
            let prefix = format!("{}:{flow_number}:", self.session);
            let ids: Vec<_> = self
                .tracks
                .keys()
                .filter(|id| id.starts_with(&prefix))
                .cloned()
                .collect();
            for id in ids {
                self.close_excluded(&id);
            }
            self.identities.retain(|id, _| !id.starts_with(&prefix));
            self.roster_dirty = true;
        }
        let spatial_changed =
            local_position.is_some() || local_yaw.is_some() || !player_positions.is_empty();
        if let Some(position) = local_position {
            self.proximity
                .observe_local(flow_number, epoch, position, now);
        }
        if let Some((tick, yaw)) = local_yaw {
            self.proximity
                .observe_local_yaw(flow_number, epoch, tick, yaw, now);
        }
        for (id, position) in player_positions.drain(..) {
            self.proximity
                .observe_player(&id, flow_number, epoch, position, now);
        }
        self.scratch_positions = player_positions;
        if spatial_changed {
            self.proximity_active = true;
            if self.batching {
                self.spatial_dirty = true;
                self.spatial_voice_flag = voice_spatial;
            } else {
                self.publish_spatial_state(now, voice_spatial, true);
            }
        }
        for participant in updates.drain(..) {
            let speaker = self.remember(
                participant.speaker_id.to_string(),
                participant.display_name,
                participant.user_id,
            );
            if let Some(track) = self.tracks.get_mut(&*participant.speaker_id) {
                track.speaker = speaker;
            }
            if !self.selected(&participant.speaker_id) {
                self.close(&participant.speaker_id);
            }
        }
        self.scratch_updates = updates;
        for (voice, id) in voices.drain(..) {
            self.voice(id, voice, None, now);
        }
        self.scratch_voices = voices;
        for (text, participant) in texts.drain(..) {
            let speaker = self.remember(
                participant.speaker_id.to_string(),
                participant.display_name,
                participant.user_id,
            );
            self.text(speaker, text, now);
        }
        self.scratch_texts = texts;
        let departed = !departures.is_empty();
        for id in departures.drain(..) {
            self.close(&id);
            self.recent_text.remove(&id);
            self.proximity.remove(&id);
            self.admitted_proximity.remove(&*id);
            self.admission_pending.remove(&*id);
            self.potentially_blocked.remove(&*id);
            self.blocked_players
                .lock()
                .expect("blocked players")
                .remove(&*id);
            self.tx
                .0
                .lock()
                .expect("network outputs")
                .invalidate_scope(&id);
            self.identities.remove(&*id);
            self.roster_dirty = true;
        }
        self.scratch_departures = departures;
        if departed {
            self.publish_view_priority(now);
        }
    }

    #[cfg(test)]
    fn speaker_id(&self, flow: u64, epoch: u64, actor: u16, generation: u64) -> String {
        format!("{}:{flow}:{epoch}:{actor}:{generation}", self.session)
    }

    fn voice(
        &mut self,
        id: Arc<str>,
        packet: VoicePacket,
        fallback: Option<(Option<String>, Option<String>)>,
        now: Instant,
    ) {
        if !self.identities.contains_key(&*id) {
            let (display_name, user_id) = fallback.unwrap_or((None, None));
            self.remember(id.to_string(), display_name, user_id);
        }
        if self.source_blocked(&id).0 {
            return;
        }
        // Discover the track and its identity, then discard compressed speech
        // before allocating an Opus decoder, PCM, VAD or recognition connection.
        if !self.selected(&id) {
            return;
        }
        match self.proximity.admission(
            &id,
            self.proximity_config.enabled,
            self.proximity_config.radius_m,
            now,
        ) {
            super::proximity::Admission::Disabled => {
                self.admitted_proximity.remove(&*id);
                self.notify_admitted(&id);
            }
            super::proximity::Admission::InRange => {
                if !self.admitted_proximity.contains(&*id) {
                    self.admitted_proximity.insert(id.to_string());
                }
                self.notify_admitted(&id);
            }
            super::proximity::Admission::OutOfRange => {
                if self.batching {
                    self.pending_excluded += 1;
                } else {
                    self.status
                        .lock()
                        .expect("player status")
                        .proximity
                        .excluded_packets += 1;
                }
                self.close_excluded(&id);
                return;
            }
            super::proximity::Admission::Unknown => {
                if self.batching {
                    self.pending_unknown += 1;
                } else {
                    self.status
                        .lock()
                        .expect("player status")
                        .proximity
                        .unknown_packets += 1;
                }
                self.close_excluded(&id);
                return;
            }
        }
        if !self.tracks.contains_key(&*id) {
            if self.maximum > 0 && self.tracks.len() >= self.maximum {
                let evict = self
                    .tracks
                    .iter()
                    .filter(|(_, t)| t.received.elapsed() > Duration::from_secs(1))
                    .min_by_key(|(_, t)| t.received)
                    .map(|(id, _)| id.clone());
                if let Some(evict_id) = evict {
                    self.close(&evict_id);
                } else {
                    self.status.lock().expect("player status").dropped_frames += 1;
                    return;
                }
            }
            let Some(opus) = &self.opus else { return };
            let decoder = match opus.decoder() {
                Ok(decoder) => decoder,
                Err(_) => {
                    self.status.lock().expect("player status").decode_errors += 1;
                    return;
                }
            };
            let speaker = self.identities.get(&*id).unwrap().clone();
            self.tracks.insert(
                id.to_string(),
                Track {
                    speaker,
                    buffer: JitterBuffer::new(packet.sequence),
                    decoder,
                    received: now,
                    next_playout: now + Duration::from_millis(60),
                    parked: false,
                    pending: VecDeque::new(),
                    position: 0,
                },
            );
            self.roster_dirty = true;
        }
        let track = self.tracks.get_mut(&*id).unwrap();
        if now.saturating_duration_since(track.received) > Duration::from_millis(150) {
            track.buffer.resume_after_idle(packet.sequence);
        }
        if track.buffer.push(packet.sequence, packet.opus) {
            track.received = now;
            if std::mem::take(&mut track.parked) {
                track.next_playout = now + Duration::from_millis(60);
            }
        }
    }

    fn tick(&mut self, now: Instant) {
        let proximity_interval = if self.spatial_features_enabled() {
            Duration::from_millis(250)
        } else {
            Duration::from_secs(1)
        };
        if now.saturating_duration_since(self.proximity_status_at) >= proximity_interval {
            self.refresh_proximity(now);
            self.proximity_status_at = now;
            self.spatial_dirty = false;
            self.last_spatial_publish = now;
        } else if self.spatial_dirty
            && self.spatial_features_enabled()
            && now.saturating_duration_since(self.last_spatial_publish) >= Duration::from_millis(50)
        {
            self.spatial_dirty = false;
            self.last_spatial_publish = now;
            self.publish_spatial_state(now, self.spatial_voice_flag, true);
        }
        self.pending_events.clear();
        let expired: Vec<_> = self
            .tracks
            .iter()
            .filter(|(_, t)| now.saturating_duration_since(t.received) > Duration::from_secs(15))
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.tracks.remove(&id);
            self.roster_dirty = true;
            self.pending_events.push(AudioEvent::Idle(id));
        }
        let mut decode_errors = 0u64;
        let mut dropped_frames = 0u64;
        for track in self.tracks.values_mut() {
            if track.parked {
                continue;
            }
            for _ in 0..5 {
                if now < track.next_playout {
                    break;
                }
                track.next_playout += Duration::from_millis(20);
                if std::mem::take(&mut track.buffer.reset)
                    && !track.decoder.reset()
                    && let Some(Ok(decoder)) = self.opus.as_ref().map(|opus| opus.decoder())
                {
                    track.decoder = decoder;
                }
                let samples = match track.buffer.pop() {
                    Some(packet) => match track.decoder.decode(&packet) {
                        Ok(samples) => samples,
                        Err(_) => {
                            decode_errors += 1;
                            [0.0; 320]
                        }
                    },
                    None => {
                        if now.saturating_duration_since(track.received) > Duration::from_secs(3) {
                            track.pending.clear();
                            track.parked = true;
                            break;
                        }
                        [0.0; 320]
                    }
                };
                track.pending.extend(samples);
                while track.pending.len() >= 512 {
                    let samples = track.pending.drain(..512).collect();
                    self.pending_events.push(AudioEvent::Frame {
                        speaker: track.speaker.clone(),
                        samples,
                        position: track.position,
                    });
                    track.position += 512;
                }
            }
            if !track.parked && track.next_playout < now {
                // Tell the recognition supervisor that audio was discontinuous.
                // It will reset only this player's VAD/session instead of joining
                // words across the lost interval.
                track.position += 512;
                track.pending.clear();
                track.next_playout = now + Duration::from_millis(20);
                dropped_frames += 1;
            }
        }
        let mut sent_frames = 0u64;
        {
            let mut outputs = self.tx.0.lock().expect("network outputs");
            outputs.flush_speakers();
            for event in self.pending_events.drain(..) {
                let is_frame = matches!(event, AudioEvent::Frame { .. });
                if outputs.audio(event) {
                    if is_frame {
                        sent_frames += 1;
                    }
                } else if is_frame {
                    dropped_frames += 1;
                }
            }
        }
        if sent_frames != 0
            || dropped_frames != 0
            || decode_errors != 0
            || self.tracks.len() != self.last_active_players
        {
            self.last_active_players = self.tracks.len();
            let mut status = self.status.lock().expect("player status");
            status.pcm_frames += sent_frames;
            status.dropped_frames += dropped_frames;
            status.decode_errors += decode_errors;
            status.active_players = self.tracks.len();
        }
        self.publish_roster(now);
    }
    fn publish_roster(&mut self, now: Instant) {
        if !std::mem::take(&mut self.roster_dirty) {
            return;
        }
        let mut players: Vec<_> = if self.world_ready {
            self.identities
                .values()
                .filter(|speaker| !self.is_self_speaker(speaker))
                .map(|speaker| super::PlayerInfo {
                    speaker: speaker.clone(),
                    selected: self.selected(&speaker.id),
                    active: self.tracks.contains_key(&speaker.id),
                    distance_m: self.proximity.distance(&speaker.id, now),
                })
                .collect()
        } else {
            Vec::new()
        };
        players.sort_by_key(|player| player.speaker.index);
        if let Some(publisher) = &self.room_context {
            publisher.replace_members(&players);
        }
        self.status.lock().expect("player status").players = players;
    }
    fn publish_spatial_state(&mut self, now: Instant, voice_enabled: bool, update_proximity: bool) {
        let (enabled, local_view, visible, valid_until) = self.proximity.visibility(
            self.view_priority_config.enabled && voice_enabled,
            self.view_priority_config.horizontal_fov_deg,
            now,
        );
        let count = visible.len();
        if voice_enabled && (enabled || local_view || count > 0) {
            self.voice_spatial_active = true;
        }
        if enabled || self.view_priority_published {
            super::publish_view_priority(enabled, visible, valid_until);
            self.view_priority_published = enabled;
        }
        let mut status = self.status.lock().expect("player status");
        status.proximity.view_enabled = enabled;
        status.proximity.local_view = local_view && voice_enabled;
        status.proximity.in_view_players = count;
        if update_proximity {
            status.proximity.enabled = self.proximity_config.enabled;
            status.proximity.local_position = self.proximity.local_fresh(now);
            status.proximity.tracked_players = self.proximity.fresh_players(now);
        }
    }
    fn publish_view_priority(&mut self, now: Instant) {
        let voice_enabled = self.tx.0.lock().expect("network outputs").voice_enabled();
        self.publish_spatial_state(now, voice_enabled, false);
    }
    fn refresh_proximity(&mut self, now: Instant) {
        let voice_enabled = self.tx.0.lock().expect("network outputs").voice_enabled();
        let (view_enabled, local_view, visible, valid_until) = self.proximity.visibility(
            self.view_priority_config.enabled && voice_enabled,
            self.view_priority_config.horizontal_fov_deg,
            now,
        );
        let in_view_players = visible.len();
        if voice_enabled && (view_enabled || local_view || in_view_players > 0) {
            self.voice_spatial_active = true;
        }
        if view_enabled || self.view_priority_published {
            super::publish_view_priority(view_enabled, visible, valid_until);
            self.view_priority_published = view_enabled;
        }
        let mut to_retire = Vec::new();
        let mut excluded_delta = 0u64;
        let mut unknown_delta = 0u64;
        if self.proximity_config.enabled {
            let mut blocked = self.blocked_players.lock().expect("blocked players");
            for id in self
                .admitted_proximity
                .iter()
                .map(String::as_str)
                .chain(self.proximity.player_ids())
            {
                let admission =
                    self.proximity
                        .admission(id, true, self.proximity_config.radius_m, now);
                if matches!(
                    admission,
                    super::proximity::Admission::OutOfRange | super::proximity::Admission::Unknown
                ) {
                    if blocked.len() >= 2048 && !blocked.contains(id) {
                        blocked.clear();
                        self.potentially_blocked.clear();
                    }
                    let newly_blocked = blocked.insert(id.to_owned());
                    if newly_blocked {
                        self.potentially_blocked.insert(id.to_owned());
                    }
                    if self.admitted_proximity.contains(id) {
                        if admission == super::proximity::Admission::Unknown {
                            unknown_delta += 1;
                        } else {
                            excluded_delta += 1;
                        }
                        let had_pending = self.admission_pending.remove(id);
                        to_retire.push((id.to_owned(), newly_blocked || had_pending));
                    }
                }
            }
        } else {
            self.admitted_proximity.clear();
        }
        {
            let mut status = self.status.lock().expect("player status");
            status.proximity.unknown_packets += unknown_delta;
            status.proximity.excluded_packets += excluded_delta;
            status.proximity.enabled = self.proximity_config.enabled;
            status.proximity.local_position = self.proximity.local_fresh(now);
            status.proximity.tracked_players = self.proximity.fresh_players(now);
            status.proximity.view_enabled = view_enabled;
            status.proximity.local_view = local_view && voice_enabled;
            status.proximity.in_view_players = in_view_players;
            for player in &mut status.players {
                player.distance_m = self.proximity.distance(&player.speaker.id, now);
            }
        }
        for (id, retire) in to_retire {
            self.admitted_proximity.remove(&id);
            if retire {
                self.retire_excluded(&id);
            }
        }
    }
    fn notify_admitted(&mut self, id: &str) {
        if !self.potentially_blocked.contains(id) {
            self.admission_pending.remove(id);
            return;
        }
        let blocked = self
            .blocked_players
            .lock()
            .expect("blocked players")
            .contains(id);
        if !blocked {
            self.potentially_blocked.remove(id);
            self.admission_pending.remove(id);
            return;
        }
        if self.admission_pending.insert(id.into())
            && self.tx.try_send(AudioEvent::Admitted(id.into())).is_err()
        {
            self.admission_pending.remove(id);
        }
    }
    fn clear_voice_spatial(&mut self) {
        self.spatial_dirty = false;
        if !self.voice_spatial_active
            && self.admitted_proximity.is_empty()
            && self.admission_pending.is_empty()
        {
            return;
        }
        self.voice_spatial_active = false;
        super::clear_view_priority();
        self.view_priority_published = false;
        self.admitted_proximity.clear();
        self.admission_pending.clear();
        let mut status = self.status.lock().expect("player status");
        status.proximity.view_enabled = false;
        status.proximity.local_view = false;
        status.proximity.in_view_players = 0;
    }
    fn clear_proximity(&mut self) {
        self.spatial_dirty = false;
        if !self.proximity_active
            && !self.voice_spatial_active
            && self.admitted_proximity.is_empty()
            && self.admission_pending.is_empty()
        {
            return;
        }
        self.proximity_active = false;
        self.voice_spatial_active = false;
        self.proximity.clear();
        super::clear_view_priority();
        self.view_priority_published = false;
        self.admitted_proximity.clear();
        self.admission_pending.clear();
        let mut status = self.status.lock().expect("player status");
        status.proximity.local_position = false;
        status.proximity.tracked_players = 0;
        status.proximity.view_enabled = false;
        status.proximity.local_view = false;
        status.proximity.in_view_players = 0;
        for player in &mut status.players {
            player.distance_m = None;
        }
    }
    fn close(&mut self, id: &str) {
        self.admitted_proximity.remove(id);
        self.tracks.remove(id);
        self.roster_dirty = true;
        let _ = self.tx.try_send(AudioEvent::Closed(id.into()));
    }
    fn close_excluded(&mut self, id: &str) {
        self.admitted_proximity.remove(id);
        let had_pending_admission = self.admission_pending.remove(id);
        let mut blocked = self.blocked_players.lock().expect("blocked players");
        if blocked.len() >= 2048 && !blocked.contains(id) {
            blocked.clear();
            self.potentially_blocked.clear();
        }
        let newly_blocked = blocked.insert(id.into());
        if newly_blocked {
            self.potentially_blocked.insert(id.into());
        }
        drop(blocked);
        if newly_blocked || had_pending_admission {
            self.retire_excluded(id);
        }
    }
    fn retire_excluded(&mut self, id: &str) {
        self.tracks.remove(id);
        self.roster_dirty = true;
        let _ = self.tx.try_send(AudioEvent::Excluded(id.into()));
    }
    fn record_departed_connection(&mut self, connection: Connection) {
        if self.departed_connections.len() >= 64 && !self.departed_connections.contains(&connection)
        {
            self.departed_connections.clear();
        }
        self.departed_connections.insert(connection);
    }
    fn leave_world(&mut self) {
        let departed: Vec<_> = self.flows.keys().cloned().collect();
        self.clear();
        for connection in departed {
            self.record_departed_connection(connection);
        }
    }
    fn set_world_ready(&mut self, ready: bool, session_changed: bool) {
        let was_ready = self.world_ready;
        self.world_ready = ready;
        let transitioned_by_packet = std::mem::take(&mut self.joined_since_ready);
        if was_ready && !ready {
            if transitioned_by_packet {
                self.close_tracks_excluded();
                self.clear_text();
                self.clear_proximity();
                self.invalidate_room_context();
            } else {
                self.leave_world();
            }
            self.roster_dirty = true;
        } else if was_ready && ready && session_changed {
            if !transitioned_by_packet {
                self.leave_world();
            }
            self.roster_dirty = true;
        } else if !was_ready && ready {
            self.roster_dirty = true;
        }
    }
    fn clear(&mut self) {
        self.close_tracks_excluded();
        self.clear_text();
        self.clear_proximity();
        self.flows.clear();
        self.identities.clear();
        self.active_world = None;
        self.joined_since_ready = false;
        self.departed_connections.clear();
        self.roster_dirty = true;
        self.invalidate_room_context();
    }
    fn close_tracks(&mut self) {
        // Include idle players whose decoder is gone but recognition may still
        // hold a warm session. A world change must close those sessions too.
        let ids: Vec<_> = self.identities.keys().cloned().collect();
        for id in ids {
            self.close(&id);
        }
    }
    fn close_tracks_excluded(&mut self) {
        let ids: Vec<_> = self.identities.keys().cloned().collect();
        for id in ids {
            self.close_excluded(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn helper_failure_waits_for_replacement_game_but_live_game_errors_fail() {
        let pid = std::process::id();
        let created = crate::player_audio::helper::procfs::starttime(pid).unwrap();
        let cache = SessionCache::default();
        let owner = ProcessIdentity { pid, created };
        for error in [
            "helper disconnected",
            "permission denied",
            "invalid helper protocol",
        ] {
            assert_eq!(
                finish_helper_session(owner, Err(error.into()), &cache),
                Err(error.into())
            );
        }
        let replaced = ProcessIdentity {
            created: created.wrapping_add(1),
            ..owner
        };
        assert!(finish_helper_session(replaced, Err("helper disconnected".into()), &cache).is_ok());
    }

    #[test]
    fn visibility_tracks_remote_moves_departures_batch_heading_and_voice_detach() {
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
        let outputs = Arc::new(std::sync::Mutex::new(
            super::super::session::Outputs::with_voice(voice_tx),
        ));
        let status = Arc::default();
        let mut engine = Engine::new(
            None,
            0,
            EventSender(Arc::clone(&outputs)),
            Arc::clone(&status),
        );
        engine.set_view_priority(PlayerViewPriorityConfig {
            enabled: true,
            horizontal_fov_deg: 60.0,
        });
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let now = Instant::now();
        let mut nonce = 0;
        let mut receive = |engine: &mut Engine, messages: Vec<Vec<u8>>, incoming: bool| {
            nonce += 1;
            let mut bytes = vec![messages.len() as u8, 0, 0, 0, 0];
            for message in messages {
                bytes.extend([7, 0, 0, 0]);
                bytes.extend((message.len() as u32 + 12).to_be_bytes());
                bytes.extend([0; 4]);
                bytes.extend(message);
            }
            let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
            engine.receive_packet(
                connection.clone(),
                incoming,
                &packet,
                &bytes,
                now,
                true,
                false,
            );
        };
        let mut heading = event_12_at(None, 10, [0.0, 0.0, 0.0]);
        heading[9] += 1;
        heading.push(0); // 0x47 high bits encode an east-facing 90-degree yaw.
        // A later no-heading sample must not erase the earlier heading.
        receive(
            &mut engine,
            vec![heading, event_12_at(None, 11, [0.0, 0.0, 0.0])],
            false,
        );
        receive(
            &mut engine,
            vec![event_12_at(Some(7), 10, [5.0, 0.0, 0.0])],
            true,
        );
        assert_eq!(status.lock().unwrap().proximity.in_view_players, 1);
        receive(
            &mut engine,
            vec![event_12_at(Some(7), 11, [-5.0, 0.0, 0.0])],
            true,
        );
        assert_eq!(status.lock().unwrap().proximity.in_view_players, 0);
        receive(
            &mut engine,
            vec![event_12_at(Some(7), 12, [5.0, 0.0, 0.0])],
            true,
        );
        assert_eq!(status.lock().unwrap().proximity.in_view_players, 1);
        receive(&mut engine, vec![vec![0xf3, 4, 254, 1, 254, 11, 7]], true);
        assert_eq!(status.lock().unwrap().proximity.in_view_players, 0);
        outputs.lock().unwrap().voice_failed("detached".into());
        engine.reconcile_voice(std::path::Path::new("unused.dll"));
        receive(
            &mut engine,
            vec![event_12_at(None, 12, [0.0, 0.0, 0.0])],
            false,
        );
        engine.tick(now + Duration::from_millis(250));
        let status = status.lock().unwrap();
        assert!(!status.proximity.view_enabled);
        assert!(!status.proximity.local_view);
        assert!(!status.proximity.local_position);
    }

    #[test]
    fn proximity_filter_rejects_unknown_and_out_of_range_voice_before_decode() {
        let (voice_tx, mut voice_rx) = tokio::sync::mpsc::channel(8);
        let outputs = Arc::new(std::sync::Mutex::new(
            super::super::session::Outputs::with_voice(voice_tx),
        ));
        let status = Arc::default();
        let mut engine = Engine::new(
            None,
            0,
            EventSender(Arc::clone(&outputs)),
            Arc::clone(&status),
        );
        engine.set_source_policy(BTreeMap::new(), false);
        engine.set_proximity(crate::config::PlayerProximityConfig {
            enabled: true,
            radius_m: 10.0,
        });
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let now = Instant::now();
        let mut nonce = 0;
        let mut receive = |engine: &mut Engine, message: Vec<u8>, incoming: bool| {
            nonce += 1;
            let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
            bytes.extend((message.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(message);
            let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
            engine.receive_packet(
                connection.clone(),
                incoming,
                &packet,
                &bytes,
                now,
                true,
                false,
            );
        };

        let speaker_id: Arc<str> = engine.speaker_id(1, 0, 7, 1).into();
        receive(&mut engine, event_12(Some(7), [20.0, 0.0, 0.0]), true);
        engine.voice(
            Arc::clone(&speaker_id),
            VoicePacket {
                actor: 7,
                sequence: 1,
                opus: vec![255; 1275],
            },
            None,
            now,
        );
        receive(&mut engine, event_12(None, [0.0, 0.0, 0.0]), false);
        engine.voice(
            Arc::clone(&speaker_id),
            VoicePacket {
                actor: 7,
                sequence: 2,
                opus: vec![255; 1275],
            },
            None,
            now,
        );
        receive(&mut engine, event_12_at(Some(7), 1, [5.0, 0.0, 0.0]), true);
        for sequence in [3, 4] {
            engine.voice(
                Arc::clone(&speaker_id),
                VoicePacket {
                    actor: 7,
                    sequence,
                    opus: vec![255; 1275],
                },
                None,
                now,
            );
        }

        assert!(engine.tracks.is_empty());
        let status = status.lock().unwrap();
        assert!(status.proximity.local_position);
        assert_eq!(status.proximity.blocked_players.lock().unwrap().len(), 1);
        assert_eq!(status.proximity.unknown_packets, 1);
        assert_eq!(status.proximity.excluded_packets, 1);
        assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Speaker(_))));
        assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Excluded(_))));
        assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Admitted(_))));
        assert!(voice_rx.try_recv().is_err());
    }

    fn event_12(actor: Option<u8>, [x, y, z]: [f32; 3]) -> Vec<u8> {
        event_12_at(actor, 0, [x, y, z])
    }

    fn event_12_at(actor: Option<u8>, tick: u32, [x, y, z]: [f32; 3]) -> Vec<u8> {
        let mut payload = tick.to_le_bytes().to_vec();
        payload.extend([0x47, 0x33]);
        payload.extend_from_slice(&x.to_le_bytes());
        payload.extend_from_slice(&y.to_le_bytes());
        payload.extend_from_slice(&z.to_le_bytes());
        let mut message = if actor.is_some() {
            vec![0xf3, 4, 12, 2, 245, 0x43]
        } else {
            vec![0xf3, 2, 0xfd, 2, 244, 11, 12, 245, 0x43]
        };
        message.push(payload.len() as u8);
        message.extend(payload);
        if let Some(actor) = actor {
            message.extend([254, 11, actor]);
        }
        message
    }

    #[test]
    fn chatbox_without_audio_preserves_identity_suppresses_refreshes_and_invalidates_departures() {
        use crate::vrchat_chatbox::ChatboxEvent;
        let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(64);
        let (voice_tx, mut voice_rx) = tokio::sync::mpsc::channel(8);
        let mut output = super::super::session::Outputs::with_voice(voice_tx);
        output.chatbox = Some(text_tx);
        let outputs = Arc::new(std::sync::Mutex::new(output));
        let status = Arc::default();
        let mut engine = Engine::new(None, 1, EventSender(Arc::clone(&outputs)), status);
        engine.set_source_policy(BTreeMap::new(), false);
        engine.set_selection(Some(Vec::new()));
        engine.reconcile_voice(std::path::Path::new("missing-opus.dll"));
        assert!(voice_rx.try_recv().is_err());
        #[cfg(windows)]
        assert!(voice_rx.is_closed());
        engine.reconcile_text();
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let now = Instant::now();
        let mut counter = 0;
        let mut receive = |engine: &mut Engine, message: Vec<u8>, incoming: bool| {
            counter += 1;
            let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
            bytes.extend((message.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(message);
            let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
            engine.receive_packet(
                connection.clone(),
                incoming,
                &packet,
                &bytes,
                now,
                false,
                true,
            );
        };
        let message = vec![
            0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5, b'h', b'e', b'l', b'l', b'o',
        ];
        receive(&mut engine, message.clone(), false);
        assert!(text_rx.try_recv().is_err());
        for _ in 0..6 {
            receive(&mut engine, message.clone(), true);
        }
        let mut accepted = Vec::new();
        while let Ok(event) = text_rx.try_recv() {
            if let ChatboxEvent::Message(message) = event {
                accepted.push(message);
            }
        }
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].text, "hello");
        let old = accepted.remove(0);
        assert!(old.speaker.user_id.is_none());
        receive(
            &mut engine,
            super::super::names::tests::fixture(7, "Named player"),
            true,
        );
        let ChatboxEvent::Speaker(named) = text_rx.try_recv().unwrap() else {
            panic!("name update")
        };
        assert_eq!(named.id, old.speaker.id);
        assert_eq!(named.display_name.as_deref(), Some("Named player"));
        receive(&mut engine, vec![0xf3, 4, 254, 1, 254, 11, 7], true);
        assert!(!old.validity.is_current());
        receive(&mut engine, message, true);
        while let Ok(event) = text_rx.try_recv() {
            if let ChatboxEvent::Message(message) = event {
                assert_ne!(message.speaker.id, old.speaker.id);
            }
        }
        assert!(engine.tracks.is_empty());
        let outputs = outputs.lock().unwrap();
        assert_eq!(outputs.chatbox_status.accepted, 2);
        assert_eq!(outputs.chatbox_status.duplicates, 5);
    }

    #[test]
    fn chatbox_only_proximity_filter_tracks_distance_and_ignores_voice_reconcile() {
        use crate::vrchat_chatbox::ChatboxEvent;
        let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(64);
        let mut output = super::super::session::Outputs::default();
        output.chatbox = Some(text_tx);
        let outputs = Arc::new(std::sync::Mutex::new(output));
        let status: SharedStatus = Arc::default();
        let mut engine = Engine::new(
            None,
            0,
            EventSender(Arc::clone(&outputs)),
            Arc::clone(&status),
        );
        engine.set_source_policy(BTreeMap::new(), false);
        engine.set_proximity(crate::config::PlayerProximityConfig {
            enabled: true,
            radius_m: 10.0,
        });
        engine.set_view_priority(PlayerViewPriorityConfig {
            enabled: true,
            horizontal_fov_deg: 60.0,
        });
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let now = Instant::now();
        let mut counter = 0;
        let mut receive = |engine: &mut Engine, message: Vec<u8>, incoming: bool| {
            counter += 1;
            let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
            bytes.extend((message.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(message);
            let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
            engine.reconcile_voice(std::path::Path::new("unused.dll"));
            engine.reconcile_text();
            engine.receive_packet(
                connection.clone(),
                incoming,
                &packet,
                &bytes,
                now,
                false,
                true,
            );
        };
        let chatbox_message = |value: &str| {
            let mut result = vec![0xf3, 4, 43, 2, 254, 11, 7, 245, 7, value.len() as u8];
            result.extend_from_slice(value.as_bytes());
            result
        };

        receive(&mut engine, event_12(Some(7), [20.0, 0.0, 0.0]), true);
        receive(&mut engine, chatbox_message("hello"), true);
        assert!(matches!(text_rx.try_recv(), Ok(ChatboxEvent::Speaker(_))));
        assert!(text_rx.try_recv().is_err());
        assert_eq!(status.lock().unwrap().proximity.unknown_packets, 1);
        assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 0);

        let mut local_heading = event_12(None, [0.0, 0.0, 0.0]);
        local_heading[9] += 1;
        local_heading.push(0);
        receive(&mut engine, local_heading, false);
        engine.reconcile_voice(std::path::Path::new("unused.dll"));
        receive(&mut engine, chatbox_message("hello"), true);
        engine.tick(now);

        while let Ok(event) = text_rx.try_recv() {
            assert!(!matches!(event, ChatboxEvent::Message(_)));
        }
        {
            let guard = status.lock().unwrap();
            assert!(guard.proximity.local_position);
            assert!(!guard.proximity.view_enabled);
            assert!(!guard.proximity.local_view);
            assert_eq!(guard.proximity.excluded_packets, 1);
            assert_eq!(guard.players.len(), 1);
            assert_eq!(guard.players[0].distance_m, Some(20.0));
        }
        assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 0);

        receive(&mut engine, event_12_at(Some(7), 1, [5.0, 0.0, 0.0]), true);
        receive(&mut engine, chatbox_message("hello"), true);
        let accepted = std::iter::from_fn(|| text_rx.try_recv().ok())
            .filter_map(|event| match event {
                ChatboxEvent::Message(message) => Some(message.text),
                ChatboxEvent::Speaker(_) => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(accepted, vec!["hello"]);
        assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 1);

        receive(&mut engine, event_12_at(Some(7), 2, [20.0, 0.0, 0.0]), true);
        receive(&mut engine, chatbox_message("far"), true);
        assert!(text_rx.try_recv().is_err());
        assert_eq!(status.lock().unwrap().proximity.excluded_packets, 2);
        assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 1);

        engine.set_proximity(crate::config::PlayerProximityConfig {
            enabled: false,
            radius_m: 10.0,
        });
        receive(&mut engine, chatbox_message("far"), true);
        let ChatboxEvent::Message(message) = text_rx.try_recv().unwrap() else {
            panic!("chatbox message after disabling proximity")
        };
        assert_eq!(message.text, "far");
        assert_eq!(outputs.lock().unwrap().chatbox_status.accepted, 2);

        outputs.lock().unwrap().chatbox.take();
        engine.reconcile_text();
        let guard = status.lock().unwrap();
        assert!(!guard.proximity.local_position);
        assert_eq!(guard.proximity.tracked_players, 0);
    }

    #[test]
    fn player_sources_stay_off_until_the_account_is_enabled() {
        use crate::vrchat_chatbox::ChatboxEvent;
        const USER: &str = "usr_00000000-0000-4000-8000-000000000042";
        let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(64);
        let (voice_tx, mut voice_rx) = tokio::sync::mpsc::channel(8);
        let mut output = super::super::session::Outputs::with_voice(voice_tx);
        output.chatbox = Some(text_tx);
        let outputs = Arc::new(std::sync::Mutex::new(output));
        let status = Arc::default();
        let mut engine = Engine::new(None, 1, EventSender(Arc::clone(&outputs)), status);
        engine.reconcile_text();
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let now = Instant::now();
        let mut counter = 0;
        let message = || {
            vec![
                0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5, b'h', b'e', b'l', b'l', b'o',
            ]
        };
        let mut receive = |engine: &mut Engine, payload: Vec<u8>| {
            counter += 1;
            let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
            bytes.extend((payload.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(payload);
            let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
            engine.receive_packet(connection.clone(), true, &packet, &bytes, now, true, true);
        };
        // The allow list also silences actors whose account is still unknown.
        receive(&mut engine, message());
        while let Ok(event) = text_rx.try_recv() {
            assert!(
                !matches!(event, ChatboxEvent::Message(_)),
                "unidentified accounts stay muted"
            );
        }
        receive(
            &mut engine,
            super::super::names::tests::user_fixture(7, Some("Player"), Some(USER)),
        );
        while text_rx.try_recv().is_ok() {}
        while voice_rx.try_recv().is_ok() {}

        // A known account that was never enabled sends nothing.
        receive(&mut engine, message());
        assert!(text_rx.try_recv().is_err(), "unlisted accounts stay muted");

        engine.set_source_policy(
            BTreeMap::from([(USER.into(), PlayerSourceOverride::default())]),
            true,
        );
        receive(&mut engine, message());
        let ChatboxEvent::Message(first) = text_rx.try_recv().unwrap() else {
            panic!("chatbox message")
        };

        engine.set_source_policy(BTreeMap::new(), true);
        assert!(!first.validity.is_current());
        assert!(matches!(voice_rx.try_recv(), Ok(AudioEvent::Excluded(_))));
        receive(&mut engine, message());
        assert!(text_rx.try_recv().is_err());
        assert_eq!(engine.identities.len(), 1);

        engine.set_source_policy(
            BTreeMap::from([(USER.into(), PlayerSourceOverride::default())]),
            true,
        );
        receive(&mut engine, message());
        assert!(matches!(text_rx.try_recv(), Ok(ChatboxEvent::Message(_))));

        // Everyone mode keeps both sources on until an entry disables one.
        let fresh = || {
            vec![
                0xf3, 4, 43, 2, 254, 11, 7, 245, 7, 5, b'w', b'o', b'r', b'l', b'd',
            ]
        };
        engine.set_source_policy(BTreeMap::new(), false);
        receive(&mut engine, fresh());
        assert!(
            matches!(text_rx.try_recv(), Ok(ChatboxEvent::Message(_))),
            "everyone mode needs no allow entry"
        );
        engine.set_source_policy(
            BTreeMap::from([(
                USER.into(),
                PlayerSourceOverride {
                    chatbox_disabled: true,
                    voice_disabled: false,
                },
            )]),
            false,
        );
        receive(&mut engine, fresh());
        assert!(
            text_rx.try_recv().is_err(),
            "an explicit rule still mutes its source"
        );
    }

    #[test]
    #[ignore = "Requires VRCS_TEST_CAPTURE, VRCS_TEST_PHOTON_KEY and VRCS_TEST_OPUS_DLL"]
    fn replay_local_capture_maps_names_to_actual_connection_tracks() {
        use std::io::BufRead;
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let secret = zeroize::Zeroizing::new(std::env::var("VRCS_TEST_PHOTON_KEY").unwrap());
        let key = zeroize::Zeroizing::new(super::super::replay_tests::hex(&secret));
        let key = SessionKey::new(key.as_slice().try_into().unwrap());
        let file = std::io::BufReader::new(
            std::fs::File::open(std::env::var("VRCS_TEST_CAPTURE").unwrap()).unwrap(),
        );
        let (tx, _rx) = tokio::sync::mpsc::channel(2048);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(opus, 0, tx, status);
        let mut heard = HashSet::new();
        let mut named = HashSet::new();
        let mut authenticated = 0;
        for line in file.lines() {
            let line = line.unwrap();
            let parts: Vec<_> = line.split(',').collect();
            if parts.len() != 3 {
                continue;
            }
            let packet = super::super::replay_tests::hex(parts[2].trim());
            let Some(plain) = key.decrypt(&packet) else {
                continue;
            };
            authenticated += 1;
            let connection = Connection {
                local: "127.0.0.1:42000".parse().unwrap(),
                remote: "127.0.0.2:27002".parse().unwrap(),
                challenge: packet[3..7].try_into().unwrap(),
            };
            engine.receive(connection, parts[0] == "S", &packet, &plain, Instant::now());
            heard.extend(engine.tracks.keys().cloned());
            named.extend(
                engine
                    .identities
                    .values()
                    .filter(|speaker| speaker.display_name.is_some())
                    .map(|speaker| speaker.id.clone()),
            );
        }
        assert!(authenticated >= 2);
        assert!(!named.is_empty());
        assert!(
            heard.is_subset(&named),
            "Every speaking track must match a name on its own connection and generation"
        );
        println!(
            "authenticated={authenticated} speaking_tracks={} named_tracks={}",
            heard.len(),
            named.len()
        );
    }

    #[test]
    #[ignore = "Requires VRCS_TEST_OPUS_DLL"]
    fn selection_discovers_every_track_without_decoding_unselected_audio() {
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let tone = opus.test_tone(440.0, 1).remove(0);
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(opus, 0, tx, Arc::clone(&status));
        let now = Instant::now();
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        engine.set_selection(Some(Vec::new()));
        for actor in 1..=2 {
            let bytes = protocol::voice_fixture(actor, 1, &[255; 1275]);
            let packet = super::super::crypto::seal(&[3; 32], u64::from(actor), &bytes);
            engine.receive(connection.clone(), true, &packet, &bytes, now);
        }
        engine.tick(now + Duration::from_millis(100));
        assert!(engine.tracks.is_empty());
        assert_eq!(status.lock().unwrap().decode_errors, 0);
        assert_eq!(status.lock().unwrap().pcm_frames, 0);
        let players = status.lock().unwrap().players.clone();
        assert_eq!(players.len(), 2);
        assert!(players.iter().all(|player| !player.selected));
        let first = players[0].speaker.id.clone();
        let user_id = "usr_00000000-0000-4000-8000-000000000001";
        engine.set_selection(Some(vec![user_id.into()]));
        engine.set_source_policy(
            BTreeMap::from([(user_id.into(), PlayerSourceOverride::default())]),
            true,
        );
        let message =
            super::super::names::tests::user_fixture(1, Some("Selected player"), Some(user_id));
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        let packet = super::super::crypto::seal(&[3; 32], 8, &bytes);
        engine.receive(connection.clone(), true, &packet, &bytes, now);
        for actor in 1..=2 {
            let bytes = protocol::voice_fixture(actor, 2, &tone);
            let packet = super::super::crypto::seal(&[3; 32], 10 + u64::from(actor), &bytes);
            engine.receive(connection.clone(), true, &packet, &bytes, now);
        }
        engine.tick(now + Duration::from_millis(100));
        let mut frames = 0;
        while let Ok(event) = rx.try_recv() {
            if let AudioEvent::Frame { speaker, .. } = event {
                assert_eq!(speaker.id, first);
                frames += 1;
            }
        }
        assert!(frames > 0);
        engine.set_selection(Some(Vec::new()));
        engine.tick(now + Duration::from_millis(200));
        assert!(engine.tracks.is_empty());
        assert_eq!(status.lock().unwrap().decode_errors, 0);
        assert_eq!(status.lock().unwrap().players.len(), 2);
    }

    #[test]
    #[ignore = "Requires VRCS_TEST_OPUS_DLL"]
    fn saved_user_selection_follows_new_tracks_and_blocks_unknown_or_same_named_accounts() {
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let tone = opus.test_tone(440.0, 1).remove(0);
        let user = "usr_00000000-0000-4000-8000-000000000007";
        let other = "usr_00000000-0000-4000-8000-000000000008";
        let config = PlayerAudioConfig {
            selected_tracks: Some(vec![user.into()]),
            ..Default::default()
        };
        let saved = serde_json::to_string(&config).unwrap();
        let mut track_ids = HashSet::new();
        for actor in [7, 23] {
            let restored: PlayerAudioConfig = serde_json::from_str(&saved).unwrap();
            let (tx, mut rx) = tokio::sync::mpsc::channel(256);
            let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
            let mut engine = Engine::new(Arc::clone(&opus), 0, tx, Arc::clone(&status));
            engine.set_selection(restored.selected_tracks);
            engine.set_source_policy(
                BTreeMap::from([(user.into(), PlayerSourceOverride::default())]),
                true,
            );
            let connection = Connection {
                local: "127.0.0.1:42000".parse().unwrap(),
                remote: "127.0.0.2:27002".parse().unwrap(),
                challenge: [actor; 4],
            };
            let now = Instant::now();
            let mut nonce = 0;
            let mut send = |engine: &mut Engine, bytes: Vec<u8>| {
                nonce += 1;
                let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
                engine.receive(connection.clone(), true, &packet, &bytes, now);
            };
            let property = |user_id: Option<&str>| {
                let message =
                    super::super::names::tests::user_fixture(actor, Some("Same name"), user_id);
                let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
                bytes.extend((message.len() as u32 + 12).to_be_bytes());
                bytes.extend([0; 4]);
                bytes.extend(message);
                bytes
            };
            send(&mut engine, property(None));
            send(
                &mut engine,
                protocol::voice_fixture(u16::from(actor), 1, &[255; 1275]),
            );
            assert!(
                engine.tracks.is_empty(),
                "a name without a user ID cannot authorize audio"
            );
            send(&mut engine, property(Some(other)));
            send(
                &mut engine,
                protocol::voice_fixture(u16::from(actor), 2, &[255; 1275]),
            );
            assert!(
                engine.tracks.is_empty(),
                "the same display name cannot authorize another account"
            );
            send(&mut engine, property(Some(user)));
            send(
                &mut engine,
                protocol::voice_fixture(u16::from(actor), 3, &tone),
            );
            engine.tick(now + Duration::from_millis(100));
            let mut frames = 0;
            while let Ok(event) = rx.try_recv() {
                if let AudioEvent::Frame { speaker, .. } = event {
                    assert_eq!(speaker.user_id.as_deref(), Some(user));
                    track_ids.insert(speaker.id);
                    frames += 1;
                }
            }
            assert!(
                frames > 0,
                "the saved account is enabled under its new actor and capture session"
            );
            send(&mut engine, property(Some(other)));
            send(
                &mut engine,
                protocol::voice_fixture(u16::from(actor), 4, &[255; 1275]),
            );
            engine.tick(now + Duration::from_millis(200));
            assert!(
                engine.tracks.is_empty(),
                "actor reuse by another account closes the old decoder"
            );
            assert_eq!(status.lock().unwrap().decode_errors, 0);
            while let Ok(event) = rx.try_recv() {
                assert!(!matches!(event, AudioEvent::Frame { .. }));
            }
        }
        assert_eq!(
            track_ids.len(),
            2,
            "persistent selection must not merge runtime audio tracks"
        );
    }

    #[test]
    #[ignore = "Requires VRCS_TEST_OPUS_DLL"]
    fn same_room_restart_preserves_track_identity_and_names_but_membership_change_does_not() {
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(Arc::clone(&opus), 0, tx.clone(), Arc::clone(&status));
        let now = Instant::now();
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let user_id = "usr_00000000-0000-4000-8000-000000000007";
        let message =
            super::super::names::tests::user_fixture(7, Some("Track name"), Some(user_id));
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        let packet = super::super::crypto::seal(&[3; 32], 1, &bytes);
        engine.receive(connection.clone(), true, &packet, &bytes, now);
        let identity = engine.identities.values().next().unwrap().clone();
        let owner = ProcessIdentity {
            pid: 12,
            created: 34,
        };
        let cache = SessionCache::default();
        *cache.room.lock().unwrap() = Some(engine.take_metadata(owner, 100));
        let mut resumed = Engine::new(Arc::clone(&opus), 0, tx.clone(), Arc::clone(&status));
        resumed.restore_room(&cache, owner, 100);
        resumed.set_selection(Some(vec![user_id.into()]));
        resumed.set_source_policy(
            BTreeMap::from([(user_id.into(), PlayerSourceOverride::default())]),
            true,
        );
        let tone = opus.test_tone(440.0, 1).remove(0);
        let bytes = protocol::voice_fixture(7, 1, &tone);
        let packet = super::super::crypto::seal(&[3; 32], 2, &bytes);
        resumed.receive(connection, true, &packet, &bytes, now);
        resumed.tick(now + Duration::from_millis(100));
        let mut found = false;
        while let Ok(event) = rx.try_recv() {
            if let AudioEvent::Frame { speaker, .. } = event {
                assert_eq!(speaker, identity);
                found = true;
            }
        }
        assert!(found);
        *cache.room.lock().unwrap() = Some(resumed.take_metadata(owner, 100));
        let mut changed = Engine::new(opus, 0, tx, status);
        changed.restore_room(&cache, owner, 101);
        assert!(changed.identities.is_empty());
        assert!(changed.flows.is_empty());
    }

    #[tokio::test]
    #[ignore = "Requires VRChat to be closed; starts only the local waiting worker"]
    async fn native_capture_can_start_stop_and_restart_before_vrchat() {
        let game = crate::vrchat_process::game().unwrap();
        assert!(
            game.is_none(),
            "Close the active VRChat process first: {game:?}"
        );
        let cache = Arc::new(SessionCache::default());
        for _ in 0..2 {
            let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
            let (sender, events) = tokio::sync::mpsc::channel(2048);
            let capture = start(
                PlayerAudioConfig::default(),
                Arc::clone(&status),
                Arc::new(std::sync::Mutex::new(
                    super::super::session::Outputs::with_voice(sender),
                )),
                Arc::clone(&cache),
                Arc::new(std::sync::RwLock::new(crate::config::AppConfig::default())),
                VrchatLog::default(),
                crate::room_context::RoomContextStore::default().network_publisher(),
            )
            .unwrap();
            tokio::time::sleep(Duration::from_millis(30)).await;
            assert!(!events.is_closed());
            assert_eq!(status.lock().unwrap().phase, "waiting_game");
            let stopping = Instant::now();
            capture.shutdown().await;
            assert!(stopping.elapsed() < Duration::from_secs(1));
            assert_eq!(status.lock().unwrap().phase, "stopped");
        }
    }

    #[test]
    fn waiting_for_game_is_cancellable_and_absence_is_not_a_start_failure() {
        let stop = AtomicBool::new(false);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let begin = Instant::now();
        let absent = wait_for_game(&stop, &status, || {
            assert_eq!(status.lock().unwrap().phase, "waiting_game");
            stop.store(true, Ordering::Relaxed);
            Ok(None)
        })
        .unwrap();
        assert!(absent.is_none());
        assert!(begin.elapsed() < Duration::from_millis(100));
        stop.store(false, Ordering::Relaxed);
        let mut polls = 0;
        let owner = ProcessIdentity {
            pid: 42,
            created: 7,
        };
        let game = wait_for_game(&stop, &status, || {
            polls += 1;
            Ok((polls == 2).then(|| (owner, "test/VRChat.exe".into())))
        })
        .unwrap()
        .unwrap();
        assert_eq!(game.0, owner);
        assert_eq!(polls, 2);
    }

    #[test]
    #[ignore = "Requires VRCS_TEST_OPUS_DLL"]
    fn unlimited_capture_emits_pcm_for_more_than_eight_players() {
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let tone = opus.test_tone(440.0, 1).remove(0);
        for (limit, expected) in [(0, 12), (4, 4)] {
            let (tx, mut rx) = tokio::sync::mpsc::channel(2048);
            let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
            let mut engine = Engine::new(Arc::clone(&opus), limit, tx, Arc::clone(&status));
            let now = Instant::now();
            for actor in 1..=12 {
                let connection = Connection {
                    local: "127.0.0.1:42000".parse().unwrap(),
                    remote: "127.0.0.2:27002".parse().unwrap(),
                    challenge: [1; 4],
                };
                let bytes = protocol::voice_fixture(actor, 1, &tone);
                let packet = super::super::crypto::seal(&[3; 32], u64::from(actor), &bytes);
                engine.receive(connection, true, &packet, &bytes, now);
            }
            engine.tick(now + Duration::from_millis(100));
            assert_eq!(status.lock().unwrap().active_players, expected);
            let mut ids = HashSet::new();
            while let Ok(event) = rx.try_recv() {
                if let AudioEvent::Frame {
                    speaker, samples, ..
                } = event
                {
                    assert_eq!(samples.len(), 512);
                    ids.insert(speaker.id);
                }
            }
            assert_eq!(ids.len(), expected);
        }
    }

    #[test]
    fn acquisition_starts_without_fixed_wait_and_rekeys_only_for_fresh_distinct_samples() {
        let now = Instant::now();
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let packet = |counter| super::super::crypto::seal(&[3; 32], counter, b"sample packet");
        let mut pending = VecDeque::from([
            (connection.clone(), true, packet(1), now),
            (connection.clone(), true, packet(2), now),
        ]);
        assert_eq!(acquisition_samples(&pending, now, None).len(), 2);
        assert!(acquisition_samples(&pending, now, Some(now)).is_empty());
        let before = now - Duration::from_millis(400);
        assert_eq!(acquisition_samples(&pending, now, Some(before)).len(), 2);
        pending[1].2 = packet(1);
        assert_eq!(acquisition_samples(&pending, now, Some(before)).len(), 1);
        pending[1].2 = packet(2);
        pending[0].3 = before - Duration::from_millis(1);
        assert_eq!(acquisition_samples(&pending, now, Some(before)).len(), 1);
        pending[0].3 = now;
        pending[1].0.challenge = [2; 4];
        assert_eq!(acquisition_samples(&pending, now, None).len(), 1);
        assert!(acquisition_samples(&pending, now + Duration::from_secs(3), None).is_empty());
    }
    use std::path::Path;

    #[test]
    #[ignore = "Requires VRCS_TEST_OPUS_DLL"]
    fn player_names_arrive_late_survive_idle_and_do_not_cross_worlds_or_reused_actors() {
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let tone = opus.test_tone(440.0, 1).remove(0);
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(opus, 4, tx, status);
        let now = Instant::now();
        let connection = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let wrap = |message: &[u8]| {
            let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
            bytes.extend((message.len() as u32 + 12).to_be_bytes());
            bytes.extend([0; 4]);
            bytes.extend(message);
            bytes
        };
        let mut counter = 0;
        let mut receive = |engine: &mut Engine, bytes: Vec<u8>, incoming: bool, voice: bool| {
            counter += 1;
            let packet = super::super::crypto::seal(&[3; 32], counter, &bytes);
            engine.receive_packet(
                connection.clone(),
                incoming,
                &packet,
                &bytes,
                now,
                voice,
                true,
            );
        };
        receive(
            &mut engine,
            protocol::voice_fixture(1, 1, &tone),
            true,
            true,
        );
        let old = engine.tracks.values().next().unwrap().speaker.clone();
        assert_eq!(old.display_name, None);
        let AudioEvent::Speaker(discovered) = rx.try_recv().unwrap() else {
            panic!("initial track discovery")
        };
        assert_eq!(discovered, old);
        // Buffered metadata remains useful even when its audio is too old.
        receive(
            &mut engine,
            wrap(&super::super::names::tests::fixture(1, "玩家 A")),
            true,
            false,
        );
        let AudioEvent::Speaker(named) = rx.try_recv().unwrap() else {
            panic!("name update")
        };
        assert_eq!(named.id, old.id);
        assert_eq!(named.display_name.as_deref(), Some("玩家 A"));
        engine.tick(now + Duration::from_secs(20));
        while rx.try_recv().is_ok() {}
        receive(
            &mut engine,
            protocol::voice_fixture(1, 2, &tone),
            true,
            true,
        );
        assert_eq!(engine.tracks.values().next().unwrap().speaker, named);
        receive(
            &mut engine,
            wrap(&[0xf3, 4, 254, 1, 254, 11, 1]),
            true,
            false,
        );
        receive(
            &mut engine,
            wrap(&super::super::names::tests::fixture(1, "玩家 B")),
            true,
            false,
        );
        receive(
            &mut engine,
            protocol::voice_fixture(1, 3, &tone),
            true,
            true,
        );
        let replacement = engine.tracks.values().next().unwrap().speaker.clone();
        assert_ne!(replacement.id, named.id);
        assert_eq!(replacement.display_name.as_deref(), Some("玩家 B"));
        let mut join = vec![0xf3, 2, 226];
        join.extend(b"wrld_01234567-0123-0123-0123-012345678901:123");
        receive(&mut engine, wrap(&join), false, false);
        assert!(engine.tracks.is_empty());
        receive(
            &mut engine,
            protocol::voice_fixture(1, 4, &tone),
            true,
            true,
        );
        let next_world = &engine.tracks.values().next().unwrap().speaker;
        assert_ne!(next_world.id, replacement.id);
        assert_eq!(next_world.display_name, None);
    }

    #[test]
    #[ignore = "Requires VRCS_TEST_OPUS_DLL"]
    fn native_realtime_pcm_is_separate_contiguous_and_expires() {
        let opus = Opus::load(Path::new(&std::env::var("VRCS_TEST_OPUS_DLL").unwrap())).unwrap();
        let frequencies = [440.0, 880.0, 1320.0];
        let tones: Vec<_> = frequencies.iter().map(|f| opus.test_tone(*f, 64)).collect();
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(opus, 3, tx, Arc::clone(&status));
        let start = Instant::now();
        let secret = [3; 32];
        let key = SessionKey::new(&secret);
        let mut streams: HashMap<String, (u64, Vec<f32>)> = HashMap::new();
        for step in 0..80 {
            let now = start + Duration::from_millis(step * 20);
            if step < 64 {
                for (track, tone) in tones.iter().enumerate() {
                    // Actor 1 in a second connection must get a separate identity.
                    let connection = Connection {
                        local: "127.0.0.1:42000".parse().unwrap(),
                        remote: "127.0.0.2:27002".parse().unwrap(),
                        challenge: [if track == 2 { 2 } else { 1 }; 4],
                    };
                    let actor = if track == 1 { 2 } else { 1 };
                    let plaintext = protocol::voice_fixture(
                        actor,
                        (65520u16).wrapping_add(step as u16),
                        &tone[step as usize],
                    );
                    let packet =
                        super::super::crypto::seal(&secret, step * 3 + track as u64, &plaintext);
                    let decoded = key.decrypt(&packet).unwrap();
                    engine.receive(connection.clone(), true, &packet, &decoded, now);
                    // Duplicate capture from overlapping adapters must be harmless.
                    engine.receive(connection, true, &packet, &decoded, now);
                }
            }
            engine.tick(now);
            while let Ok(event) = rx.try_recv() {
                if let AudioEvent::Frame {
                    speaker,
                    samples,
                    position,
                } = event
                {
                    assert_eq!(samples.len(), 512);
                    let stream = streams
                        .entry(speaker.id)
                        .or_insert((speaker.index, Vec::new()));
                    assert_eq!(position, stream.1.len() as u64);
                    stream.1.extend(samples);
                }
            }
        }
        assert_eq!(streams.len(), 3);
        for (index, samples) in streams.values() {
            let samples = &samples[1600..16000];
            let power = |frequency: f32| {
                let (sin, cos) =
                    samples
                        .iter()
                        .enumerate()
                        .fold((0.0f32, 0.0f32), |(s, c), (i, value)| {
                            let phase = std::f32::consts::TAU * frequency * i as f32 / 16_000.0;
                            (s + value * phase.sin(), c + value * phase.cos())
                        });
                sin.hypot(cos)
            };
            let own = power(frequencies[*index as usize]);
            assert!(own > 100.0);
            for (other, frequency) in frequencies.iter().enumerate() {
                if other != *index as usize {
                    assert!(own > 10.0 * power(*frequency));
                }
            }
        }
        assert_eq!(status.lock().unwrap().decode_errors, 0);
        assert_eq!(status.lock().unwrap().dropped_frames, 0);
        engine.tick(start + Duration::from_secs(20));
        assert_eq!(status.lock().unwrap().active_players, 0);
        assert_eq!(
            (0..3)
                .filter(|_| matches!(rx.try_recv(), Ok(AudioEvent::Idle(_))))
                .count(),
            3
        );
        // Idle decoder retirement must not look like a departure, but changing
        // world must still close all warm recognition sessions.
        engine.clear();
        assert_eq!(
            (0..3)
                .filter(|_| matches!(rx.try_recv(), Ok(AudioEvent::Closed(_))))
                .count(),
            3
        );
    }

    #[test]
    fn chatbox_self_match_marks_own_speech_and_bypasses_other_player_gates() {
        use crate::vrchat_chatbox::ChatboxEvent;
        let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(16);
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(8);
        let mut output = super::super::session::Outputs::with_voice(voice_tx);
        output.chatbox = Some(text_tx);
        let outputs = Arc::new(std::sync::Mutex::new(output));
        let mut engine = Engine::new(None, 1, EventSender(outputs), Arc::default());
        engine.reconcile_text();
        engine.set_proximity(crate::config::PlayerProximityConfig {
            enabled: true,
            radius_m: 10.0,
        });
        engine.set_self_player_id("  Dreaminko ".into());

        let now = Instant::now();
        let self_by_name = SpeakerIdentity {
            id: "vrc:self-name".into(),
            index: 0,
            display_name: Some("dreaminko".into()),
            user_id: Some("usr_00000000-0000-4000-8000-000000000001".into()),
        };
        engine.text(self_by_name.clone(), "own msg".into(), now);
        assert!(matches!(
            text_rx.try_recv(),
            Ok(ChatboxEvent::Message(msg)) if msg.text == "own msg" && msg.is_self
        ));

        engine.set_self_player_id("usr_00000000-0000-4000-8000-000000000001".into());
        engine.text(self_by_name.clone(), "own uid msg".into(), now);
        assert!(matches!(
            text_rx.try_recv(),
            Ok(ChatboxEvent::Message(msg)) if msg.text == "own uid msg" && msg.is_self
        ));

        engine.set_proximity(crate::config::PlayerProximityConfig::default());
        engine.set_source_policy(BTreeMap::new(), false);
        let other = SpeakerIdentity {
            id: "vrc:other".into(),
            index: 1,
            display_name: Some("Alice".into()),
            user_id: Some("usr_00000000-0000-4000-8000-000000000002".into()),
        };
        engine.text(other, "other msg".into(), now);
        assert!(matches!(
            text_rx.try_recv(),
            Ok(ChatboxEvent::Message(msg)) if msg.text == "other msg" && !msg.is_self
        ));

        engine.set_self_player_id("".into());
        engine.text(self_by_name, "non-self when cleared".into(), now);
        assert!(matches!(
            text_rx.try_recv(),
            Ok(ChatboxEvent::Message(msg)) if msg.text == "non-self when cleared" && !msg.is_self
        ));
    }

    fn photon_datagram(message: &[u8]) -> Vec<u8> {
        let mut bytes = vec![1, 0, 0, 0, 0, 7, 0, 0, 0];
        bytes.extend((message.len() as u32 + 12).to_be_bytes());
        bytes.extend([0; 4]);
        bytes.extend(message);
        bytes
    }

    fn joined_world_message(world: &str) -> Vec<u8> {
        let mut message = vec![0xf3, 2, 226];
        message.extend_from_slice(world.as_bytes());
        message
    }

    #[test]
    fn leaving_world_clears_roster_blocks_departed_packets_and_rejoin_same_instance_publishes_only_new_players()
     {
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
        let now = Instant::now();
        let mut nonce = 0u64;
        let mut send =
            |engine: &mut Engine, conn: &Connection, incoming: bool, message: Vec<u8>| {
                nonce += 1;
                let bytes = photon_datagram(&message);
                let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
                engine.receive_packet(conn.clone(), incoming, &packet, &bytes, now, true, true);
            };
        let conn_a = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let instance_a = "wrld_00000000-0000-4000-8000-000000000001:instA";
        let alice_uid = "usr_00000000-0000-4000-8000-000000000001";
        let bob_uid = "usr_00000000-0000-4000-8000-000000000002";

        send(
            &mut engine,
            &conn_a,
            false,
            joined_world_message(instance_a),
        );
        send(
            &mut engine,
            &conn_a,
            true,
            super::super::names::tests::user_fixture(7, Some("Alice"), Some(alice_uid)),
        );
        send(
            &mut engine,
            &conn_a,
            true,
            super::super::names::tests::user_fixture(8, Some("Bob"), Some(bob_uid)),
        );
        engine.tick(now);
        let names: Vec<_> = status
            .lock()
            .unwrap()
            .players
            .iter()
            .filter_map(|p| p.speaker.display_name.clone())
            .collect();
        assert_eq!(names, vec!["Alice", "Bob"]);

        // Leaving world clears published roster and identities.
        engine.set_world_ready(false, false);
        engine.tick(now);
        assert!(status.lock().unwrap().players.is_empty());
        assert!(engine.identities.is_empty());

        // Delayed inbound packets from the departed room must be ignored.
        send(
            &mut engine,
            &conn_a,
            true,
            super::super::names::tests::user_fixture(8, Some("Bob"), Some(bob_uid)),
        );
        engine.tick(now);
        assert!(engine.identities.is_empty());
        assert!(status.lock().unwrap().players.is_empty());

        // Rejoining the exact same instance while world_ready == false keeps roster hidden during load.
        let conn_b = Connection {
            local: "127.0.0.1:42001".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [2; 4],
        };
        send(
            &mut engine,
            &conn_b,
            false,
            joined_world_message(instance_a),
        );
        send(
            &mut engine,
            &conn_b,
            true,
            super::super::names::tests::user_fixture(3, Some("Alice"), Some(alice_uid)),
        );
        engine.tick(now);
        assert!(status.lock().unwrap().players.is_empty());

        // Once world_ready becomes true, only Alice from the new session appears.
        engine.set_world_ready(true, false);
        engine.tick(now);
        let names: Vec<_> = status
            .lock()
            .unwrap()
            .players
            .iter()
            .filter_map(|p| p.speaker.display_name.clone())
            .collect();
        assert_eq!(names, vec!["Alice"]);
    }

    #[test]
    fn fast_join_before_log_poll_preserves_new_instance_and_rejoin_same_world_clears_old_flow() {
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
        let now = Instant::now();
        let mut nonce = 0u64;
        let mut send =
            |engine: &mut Engine, conn: &Connection, incoming: bool, message: Vec<u8>| {
                nonce += 1;
                let bytes = photon_datagram(&message);
                let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
                engine.receive_packet(conn.clone(), incoming, &packet, &bytes, now, true, true);
            };
        let conn_a = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let instance_a = "wrld_00000000-0000-4000-8000-000000000001:instA";
        send(
            &mut engine,
            &conn_a,
            false,
            joined_world_message(instance_a),
        );
        send(
            &mut engine,
            &conn_a,
            true,
            super::super::names::tests::user_fixture(
                7,
                Some("Alice"),
                Some("usr_00000000-0000-4000-8000-000000000001"),
            ),
        );
        send(
            &mut engine,
            &conn_a,
            true,
            super::super::names::tests::user_fixture(
                8,
                Some("Bob"),
                Some("usr_00000000-0000-4000-8000-000000000002"),
            ),
        );
        engine.tick(now);
        assert_eq!(status.lock().unwrap().players.len(), 2);

        // Outbound JoinGame for a new connection (even targeting the same instance) arrives before the log poll sees InstanceLeaving/Joining.
        let conn_b = Connection {
            local: "127.0.0.1:42001".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [2; 4],
        };
        send(
            &mut engine,
            &conn_b,
            false,
            joined_world_message(instance_a),
        );
        send(
            &mut engine,
            &conn_b,
            true,
            super::super::names::tests::user_fixture(
                5,
                Some("Charlie"),
                Some("usr_00000000-0000-4000-8000-000000000003"),
            ),
        );
        // Delayed packet on old connection A must be rejected now.
        send(
            &mut engine,
            &conn_a,
            true,
            super::super::names::tests::user_fixture(
                9,
                Some("Ghost"),
                Some("usr_00000000-0000-4000-8000-000000000004"),
            ),
        );
        engine.tick(now);
        let names: Vec<_> = status
            .lock()
            .unwrap()
            .players
            .iter()
            .filter_map(|p| p.speaker.display_name.clone())
            .collect();
        assert_eq!(names, vec!["Charlie"]);

        // Log poll then catches up with world_ready=false while loading; Charlie's identity is retained until world_ready=true, while published roster is hidden during load.
        engine.set_world_ready(false, false);
        engine.tick(now);
        assert!(status.lock().unwrap().players.is_empty());
        assert_eq!(engine.identities.len(), 1);

        engine.set_world_ready(true, false);
        engine.tick(now);
        let names: Vec<_> = status
            .lock()
            .unwrap()
            .players
            .iter()
            .filter_map(|p| p.speaker.display_name.clone())
            .collect();
        assert_eq!(names, vec!["Charlie"]);
    }

    #[test]
    fn session_token_change_without_join_packet_clears_stale_roster() {
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
        let now = Instant::now();
        let conn = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let bytes = photon_datagram(&super::super::names::tests::user_fixture(
            7,
            Some("Alice"),
            Some("usr_00000000-0000-4000-8000-000000000001"),
        ));
        let packet = super::super::crypto::seal(&[3; 32], 1, &bytes);
        engine.receive_packet(conn, true, &packet, &bytes, now, true, true);
        engine.tick(now);
        assert_eq!(status.lock().unwrap().players.len(), 1);

        engine.set_world_ready(true, true);
        engine.tick(now);
        assert!(status.lock().unwrap().players.is_empty());
        assert!(engine.identities.is_empty());
    }

    #[test]
    fn rejoining_user_id_on_new_actor_retires_stale_actor_from_roster() {
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(None, 0, voice_tx, Arc::clone(&status));
        let now = Instant::now();
        let conn = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let uid = "usr_00000000-0000-4000-8000-000000000001";
        for (nonce, actor, name) in [(1u64, 7u8, "Alice"), (2u64, 9u8, "Alice")] {
            let bytes = photon_datagram(&super::super::names::tests::user_fixture(
                actor,
                Some(name),
                Some(uid),
            ));
            let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
            engine.receive_packet(conn.clone(), true, &packet, &bytes, now, true, true);
        }
        engine.tick(now);
        let players = status.lock().unwrap().players.clone();
        assert_eq!(players.len(), 1);
        assert_eq!(engine.identities.len(), 1);
        assert!(players[0].speaker.id.contains(":9:"));
    }

    #[test]
    fn self_player_is_excluded_from_published_roster_while_chatbox_self_detection_works() {
        use crate::vrchat_chatbox::ChatboxEvent;
        let (text_tx, mut text_rx) = tokio::sync::mpsc::channel(16);
        let (voice_tx, _voice_rx) = tokio::sync::mpsc::channel(16);
        let mut output = super::super::session::Outputs::with_voice(voice_tx);
        output.chatbox = Some(text_tx);
        let outputs = Arc::new(std::sync::Mutex::new(output));
        let status = Arc::new(std::sync::Mutex::new(super::super::Status::default()));
        let mut engine = Engine::new(None, 0, EventSender(outputs), Arc::clone(&status));
        engine.reconcile_text();
        engine.set_self_player_id("Dreaminko".into());

        let now = Instant::now();
        let conn = Connection {
            local: "127.0.0.1:42000".parse().unwrap(),
            remote: "127.0.0.2:27002".parse().unwrap(),
            challenge: [1; 4],
        };
        let mut nonce = 0u64;
        for (actor, name, uid) in [
            (7u8, "Dreaminko", "usr_00000000-0000-4000-8000-000000000001"),
            (8u8, "Alice", "usr_00000000-0000-4000-8000-000000000002"),
        ] {
            nonce += 1;
            let bytes = photon_datagram(&super::super::names::tests::user_fixture(
                actor,
                Some(name),
                Some(uid),
            ));
            let packet = super::super::crypto::seal(&[3; 32], nonce, &bytes);
            engine.receive_packet(conn.clone(), true, &packet, &bytes, now, true, true);
        }
        engine.tick(now);

        let names: Vec<_> = status
            .lock()
            .unwrap()
            .players
            .iter()
            .filter_map(|p| p.speaker.display_name.clone())
            .collect();
        assert_eq!(names, vec!["Alice"]);

        let self_identity = engine
            .identities
            .values()
            .find(|s| s.display_name.as_deref() == Some("Dreaminko"))
            .unwrap()
            .clone();
        engine.text(self_identity, "hello".into(), now);
        let mut got_self_message = false;
        while let Ok(event) = text_rx.try_recv() {
            if let ChatboxEvent::Message(msg) = event {
                assert!(msg.is_self);
                got_self_message = true;
            }
        }
        assert!(got_self_message);

        engine.set_self_player_id("".into());
        engine.tick(now);
        assert_eq!(status.lock().unwrap().players.len(), 2);
    }
}
