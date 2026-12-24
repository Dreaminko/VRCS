use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::super::SharedStatus;
use super::super::cache::SessionCache;
use super::super::crypto::SessionKey;
use super::super::platform::Network;
use super::EventSender;
use super::engine::Engine;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::helper_target_exited;
use super::key_acquisition::{KeyAcquisition, PendingQueue};
use crate::config::PlayerAudioConfig;
use crate::room_context::NetworkCapturePublisher;
use crate::vrchat_log::VrchatLog;
use crate::vrchat_process::ProcessIdentity;

fn poll_settings(engine: &mut Engine, settings: &Arc<std::sync::RwLock<crate::config::AppConfig>>) {
    let (proximity, view_priority, overrides_update, allowlist, self_player_id) = {
        let config = settings.read().expect("config lock");
        let player_audio = &config.audio.output.player_audio;
        let proximity = (engine.spatial.proximity_config != player_audio.proximity)
            .then(|| player_audio.proximity.clone());
        let view_priority = (engine.spatial.view_priority_config != player_audio.view_priority)
            .then(|| player_audio.view_priority.clone());
        let allowlist = player_audio.source_mode != "everyone";
        let overrides_update = (engine.policy.source_allowlist != allowlist
            || engine.policy.source_overrides != player_audio.source_overrides)
            .then(|| player_audio.source_overrides.clone());
        let self_player_id = (!engine.self_player_id_matches(&config.vrchat_player_id))
            .then(|| config.vrchat_player_id.clone());
        (
            proximity,
            view_priority,
            overrides_update,
            allowlist,
            self_player_id,
        )
    };
    if let Some(proximity) = proximity {
        engine.set_proximity(proximity);
    }
    if let Some(view_priority) = view_priority {
        engine.set_view_priority(view_priority);
    }
    if let Some(overrides) = overrides_update {
        engine.set_source_policy(overrides, allowlist);
    } else if engine.policy.source_allowlist != allowlist {
        let overrides = engine.policy.source_overrides.clone();
        engine.set_source_policy(overrides, allowlist);
    }
    if let Some(self_player_id) = self_player_id {
        engine.set_self_player_id(self_player_id);
    }
}

pub(super) struct WorldState {
    pub(super) ready: bool,
    last_session_token: Option<u64>,
    pub(super) room_restored: bool,
    stream_ready_reported: bool,
    poll_at: Instant,
}

impl WorldState {
    fn new(owner: ProcessIdentity, log: &VrchatLog, started: Instant, engine: &mut Engine) -> Self {
        let initial = log.snapshot();
        let initial_matches = initial.process == Some(owner);
        let ready = initial_matches && initial.ready;
        let last_session_token = if ready {
            initial.world_session_token
        } else {
            None
        };
        engine.set_world_ready(ready, false);
        Self {
            ready,
            last_session_token,
            room_restored: false,
            stream_ready_reported: false,
            poll_at: started - Duration::from_secs(1),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn poll(
        &mut self,
        owner: ProcessIdentity,
        log: &VrchatLog,
        cache: &SessionCache,
        status: &SharedStatus,
        engine: &mut Engine,
        has_key: bool,
        scanner_idle: bool,
        retry_ready: bool,
    ) {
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
        let session_changed = self.ready
            && ready
            && self.last_session_token.is_some()
            && next_world_session_token != self.last_session_token;
        let was_ready = self.ready;
        self.ready = ready;
        self.last_session_token = next_world_session_token;
        engine.set_world_ready(self.ready, session_changed);
        self.poll_at = Instant::now();
        if has_key
            && !self.room_restored
            && let Some(token) = token
        {
            engine.restore_room(cache, owner, token);
            self.room_restored = true;
        }
        if scanner_idle && retry_ready {
            let mut state = status.lock().expect("player status");
            state.phase = if !self.ready {
                "waiting_world"
            } else if has_key {
                "streaming"
            } else {
                "waiting_traffic"
            };
            if !self.ready {
                state.detail = snapshot.error;
            } else if !was_ready {
                state.detail = None;
            }
        }
    }
}

fn receive_network_packets(
    network: &mut Network,
    engine: &mut Engine,
    keys: &mut KeyAcquisition,
    queue: &mut PendingQueue,
    world_ready: bool,
) -> Result<(), String> {
    network.receive(|connection, incoming, packet, now| {
        engine.note_captured_packet(incoming);
        if let Some(plaintext) = keys
            .key
            .as_ref()
            .and_then(|key: &SessionKey| key.decrypt_into(packet, &mut keys.decrypt_buf))
        {
            keys.last_decrypted = now;
            let voice_since = engine.media.voice_enabled_at;
            let text_since = engine.media.text_enabled_at;
            engine.receive_packet(
                connection,
                incoming,
                packet,
                plaintext,
                now,
                world_ready && now.elapsed() <= Duration::from_millis(300) && now >= voice_since,
                world_ready && now.elapsed() < Duration::from_secs(8) && now >= text_since,
            );
        } else {
            queue.push(
                connection,
                incoming,
                packet,
                now,
                world_ready,
                keys.key.is_some(),
            );
        }
    })
}

fn compute_wait_timeout(
    engine: &Engine,
    keys: &KeyAcquisition,
    refresh: Instant,
    world_poll: Instant,
) -> Duration {
    let now = Instant::now();
    let next_refresh = keys.refresh_interval().saturating_sub(refresh.elapsed());
    let next_world = Duration::from_millis(250).saturating_sub(world_poll.elapsed());
    if let Some(playout_wait) = engine.next_playout_delay(now) {
        playout_wait.min(Duration::from_millis(20))
    } else if keys.scanner.is_some() {
        Duration::from_millis(25)
    } else {
        next_refresh.min(next_world).max(Duration::from_millis(1))
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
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
        .with_room_context(room_context.clone())
        .with_enhanced_capture_mode(config.enhanced_capture_mode);
    let mut queue = PendingQueue::default();
    let started = Instant::now();
    let mut keys = KeyAcquisition::new(started);
    let mut world = WorldState::new(owner, &log, started, &mut engine);
    let mut refresh = started;
    let mut selection_poll = started - Duration::from_secs(1);

    let result = (|| {
        while !stop.load(Ordering::Relaxed) {
            engine.reconcile_and_begin_batch(&opus_path);
            if selection_poll.elapsed() >= Duration::from_millis(50) {
                poll_settings(&mut engine, settings);
                selection_poll = Instant::now();
            }
            if refresh.elapsed() >= keys.refresh_interval() {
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
            if world.poll_at.elapsed() >= Duration::from_millis(250) {
                world.poll(
                    owner,
                    &log,
                    cache,
                    status,
                    &mut engine,
                    keys.key.is_some(),
                    keys.scanner.is_none(),
                    Instant::now() >= keys.retry_at,
                );
            }
            receive_network_packets(
                &mut network,
                &mut engine,
                &mut keys,
                &mut queue,
                world.ready,
            )?;
            let (challenges, last_inbound_decrypted) = engine.active_inbound_challenges();
            network.sync_inbound_challenges(&challenges, last_inbound_decrypted);
            engine.end_batch(Instant::now());
            if keys.poll_scanner(&mut network, stop, status)? {
                break;
            }
            keys.try_acquire(
                owner,
                config,
                &mut network,
                status,
                cache,
                &log,
                &mut engine,
                &mut world,
                &mut queue,
            )?;
            let (challenges, last_inbound_decrypted) = engine.active_inbound_challenges();
            network.sync_inbound_challenges(&challenges, last_inbound_decrypted);
            if std::mem::take(&mut engine.protocol.room_context_resync) {
                world.stream_ready_reported = false;
            }
            let stream_ready = world.ready && keys.key.is_some();
            if stream_ready != world.stream_ready_reported {
                room_context.set_stream_ready(stream_ready);
                world.stream_ready_reported = stream_ready;
            }
            engine.tick(Instant::now());
            if engine.tx.is_closed() {
                break;
            }
            let timeout = compute_wait_timeout(&engine, &keys, refresh, world.poll_at);
            network.wait(timeout);
        }
        Ok(())
    })();

    let had_key = keys.key.is_some();
    keys.shutdown(&mut network);
    engine.close_tracks();
    engine.clear_text();
    engine.clear_proximity();
    if result.is_err() {
        engine.policy.identities.clear();
        engine.policy.roster_dirty = true;
    }
    engine.publish_roster(Instant::now());
    room_context.invalidate_network_room();
    if result.is_ok() && had_key && stop.load(Ordering::Relaxed) {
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
