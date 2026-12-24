use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::buffer::JitterBuffer;
use super::super::cache::SessionCache;
use super::super::connection::FlowKey;
use super::super::opus::{Decoder, Opus};
use super::super::protocol::{Parser, VoicePacket};
use super::super::{AudioEvent, SharedStatus};
use super::EventSender;
use crate::config::{PlayerProximityConfig, PlayerSourceOverride, PlayerViewPriorityConfig};
use crate::models::SpeakerIdentity;
use crate::room_context::NetworkCapturePublisher;
use crate::vrchat_process::ProcessIdentity;

// Only identity and connection metadata survive a capture restart; no PCM,
// compressed audio or incomplete Photon fragments are kept here.
pub(in crate::player_audio) struct RoomMetadata {
    owner: ProcessIdentity,
    token: u64,
    session: String,
    next_flow: u64,
    next_speaker: u64,
    flows: HashMap<FlowKey, Flow>,
    identities: HashMap<String, SpeakerIdentity>,
    active_world: Option<String>,
}

pub(super) struct Flow {
    pub(super) number: u64,
    pub(super) epoch: u64,
    pub(super) world: Option<String>,
    pub(super) inbound: Parser,
    pub(super) outbound: Parser,
    pub(super) nonces: VecDeque<(bool, [u8; 12])>,
    pub(super) nonce_set: HashSet<(bool, [u8; 12])>,
    pub(super) last_seen: Instant,
    pub(super) last_inbound_at: Option<Instant>,
    pub(super) participants: HashMap<u16, Participant>,
    pub(super) next_participant: u64,
}

#[derive(Clone)]
pub(super) struct Participant {
    pub(super) speaker_id: Arc<str>,
    pub(super) display_name: Option<String>,
    pub(super) user_id: Option<String>,
}

pub(super) fn get_or_insert_participant<'a>(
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

pub(super) fn photon_header(message: &[u8]) -> Option<(u8, u8)> {
    let at = message
        .windows(2)
        .take(9)
        .position(|bytes| matches!(bytes, [0xf3, 2] | [0xf3, 4]))?;
    Some((message[at + 1], *message.get(at + 2)?))
}

pub(super) struct Track {
    pub(super) speaker: SpeakerIdentity,
    pub(super) buffer: JitterBuffer,
    pub(super) decoder: Decoder,
    pub(super) received: Instant,
    pub(super) next_playout: Instant,
    pub(super) parked: bool,
    pub(super) pending: VecDeque<f32>,
    pub(super) position: u64,
}

pub(super) struct MediaState {
    pub(super) opus: Option<Arc<Opus>>,
    pub(super) voice_generation: u64,
    pub(super) voice_enabled_at: Instant,
    pub(super) text_enabled: bool,
    pub(super) text_generation: u64,
    pub(super) text_enabled_at: Instant,
    pub(super) recent_text: super::super::chatbox::Deduplicator,
    pub(super) maximum: usize,
    pub(super) tracks: HashMap<String, Track>,
    pub(super) last_active_players: usize,
    pub(super) pending_events: Vec<AudioEvent>,
}

pub(super) struct ProtocolState {
    pub(super) session: String,
    pub(super) next_flow: u64,
    pub(super) flows: HashMap<FlowKey, Flow>,
    pub(super) active_world: Option<String>,
    pub(super) world_ready: bool,
    pub(super) joined_since_ready: bool,
    pub(super) departed_connections: HashSet<FlowKey>,
    pub(super) enhanced_capture_mode: bool,
    pub(super) recent_inbound_challenges: VecDeque<[u8; 4]>,
    pub(super) last_inbound_decrypted: Option<Instant>,
    pub(super) room_context: Option<NetworkCapturePublisher>,
    pub(super) room_context_resync: bool,
}

pub(super) struct RosterPolicy {
    pub(super) next_speaker: u64,
    pub(super) identities: HashMap<String, SpeakerIdentity>,
    pub(super) source_overrides: BTreeMap<String, PlayerSourceOverride>,
    pub(super) source_allowlist: bool,
    pub(super) self_player_id: Option<String>,
    pub(super) roster_dirty: bool,
}

pub(super) struct SpatialState {
    pub(super) blocked_players: Arc<std::sync::Mutex<HashSet<String>>>,
    pub(super) proximity: super::super::proximity::Registry,
    pub(super) proximity_config: PlayerProximityConfig,
    pub(super) view_priority_config: PlayerViewPriorityConfig,
    pub(super) admitted_proximity: HashSet<String>,
    pub(super) admission_pending: HashSet<String>,
    pub(super) proximity_status_at: Instant,
    pub(super) voice_spatial_active: bool,
    pub(super) proximity_active: bool,
    pub(super) spatial_dirty: bool,
    pub(super) spatial_voice_flag: bool,
    pub(super) last_spatial_publish: Instant,
    pub(super) potentially_blocked: HashSet<String>,
    pub(super) view_priority_published: bool,
}

#[derive(Default)]
pub(super) struct BatchState {
    pub(super) batching: bool,
    pub(super) cached_outputs: (bool, bool, bool),
    pub(super) pending_captured_inbound: u64,
    pub(super) pending_captured_outbound: u64,
    pub(super) pending_decrypted_inbound: u64,
    pub(super) pending_decrypted_outbound: u64,
    pub(super) pending_excluded: u64,
    pub(super) pending_unknown: u64,
    pub(super) scratch_voices: Vec<(VoicePacket, Arc<str>)>,
    pub(super) scratch_texts: Vec<(String, Participant)>,
    pub(super) scratch_updates: Vec<Participant>,
    pub(super) scratch_departures: Vec<Arc<str>>,
    pub(super) scratch_positions: Vec<(Arc<str>, super::super::proximity::Position)>,
}

pub(super) struct Engine {
    pub(super) media: MediaState,
    pub(super) protocol: ProtocolState,
    pub(super) policy: RosterPolicy,
    pub(super) spatial: SpatialState,
    pub(super) batch: BatchState,
    pub(super) tx: EventSender,
    pub(super) status: SharedStatus,
}

impl Engine {
    pub(super) fn new(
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
        let now = Instant::now();
        Self {
            media: MediaState {
                opus: opus.into(),
                voice_generation: 0,
                voice_enabled_at: now,
                text_enabled: false,
                text_generation: 0,
                text_enabled_at: now,
                recent_text: Default::default(),
                maximum,
                tracks: HashMap::new(),
                last_active_players: 0,
                pending_events: Vec::new(),
            },
            protocol: ProtocolState {
                session: format!("vrc:{}", uuid::Uuid::new_v4()),
                next_flow: 0,
                flows: HashMap::new(),
                active_world: None,
                world_ready: true,
                joined_since_ready: false,
                departed_connections: HashSet::new(),
                enhanced_capture_mode: false,
                recent_inbound_challenges: VecDeque::with_capacity(8),
                last_inbound_decrypted: None,
                room_context: None,
                room_context_resync: false,
            },
            policy: RosterPolicy {
                next_speaker: 0,
                identities: HashMap::new(),
                source_overrides: BTreeMap::new(),
                source_allowlist: true,
                self_player_id: None,
                roster_dirty: false,
            },
            spatial: SpatialState {
                blocked_players,
                proximity: super::super::proximity::Registry::default(),
                proximity_config: PlayerProximityConfig::default(),
                view_priority_config: PlayerViewPriorityConfig::default(),
                admitted_proximity: HashSet::new(),
                admission_pending: HashSet::new(),
                proximity_status_at: now - Duration::from_secs(1),
                voice_spatial_active: false,
                proximity_active: false,
                spatial_dirty: false,
                spatial_voice_flag: false,
                last_spatial_publish: now - Duration::from_secs(1),
                potentially_blocked: HashSet::new(),
                view_priority_published: false,
            },
            batch: BatchState::default(),
            tx: tx.into(),
            status,
        }
    }

    pub(super) fn with_room_context(mut self, room_context: NetworkCapturePublisher) -> Self {
        self.protocol.room_context = Some(room_context);
        self
    }

    pub(super) fn with_enhanced_capture_mode(mut self, enabled: bool) -> Self {
        self.protocol.enhanced_capture_mode = enabled;
        self
    }

    pub(super) fn active_inbound_challenges(&self) -> (Vec<[u8; 4]>, Option<Instant>) {
        (
            self.protocol
                .recent_inbound_challenges
                .iter()
                .copied()
                .collect(),
            self.protocol.last_inbound_decrypted,
        )
    }

    pub(super) fn invalidate_room_context(&self) {
        if let Some(publisher) = &self.protocol.room_context {
            publisher.invalidate_network_room();
        }
    }

    pub(super) fn reconcile_and_begin_batch(&mut self, default_path: &std::path::Path) {
        let (voice_enabled, chatbox_enabled, standby, voice_generation, text_generation, opus_path) = {
            let outputs = self.tx.0.lock().expect("network outputs");
            self.media.maximum = outputs.max_players;
            let voice_enabled = outputs.voice_enabled();
            let chatbox_enabled = outputs.chatbox_enabled();
            let voice_generation = outputs.voice_generation;
            let opus_path = (voice_enabled
                && (self.media.opus.is_none() || voice_generation != self.media.voice_generation))
                .then(|| {
                    if outputs.opus_library_path.is_empty() {
                        default_path.to_path_buf()
                    } else {
                        outputs.opus_library_path.clone().into()
                    }
                });
            self.batch.cached_outputs = (voice_enabled, chatbox_enabled, outputs.standby_active);
            self.batch.batching = true;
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
            if !self.media.tracks.is_empty() {
                self.policy.roster_dirty = true;
            }
            self.media.tracks.clear();
            self.media.opus = None;
        } else if self.media.opus.is_none() || generation != self.media.voice_generation {
            if chatbox_enabled || standby {
                self.clear_voice_spatial();
            } else {
                self.clear_proximity();
            }
            self.media.tracks.clear();
            self.media.voice_generation = generation;
            self.media.voice_enabled_at = Instant::now();
            self.policy.roster_dirty = true;
            self.protocol.room_context_resync = true;
            if let Some(path) = path {
                match Opus::load(&path) {
                    Ok(opus) => self.media.opus = Some(opus),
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
        if enabled != self.media.text_enabled || generation != self.media.text_generation {
            self.clear_text();
            self.media.text_enabled = enabled;
            self.media.text_enabled_at = Instant::now();
            if enabled {
                self.policy.roster_dirty = true;
                self.protocol.room_context_resync = true;
            } else if !voice_enabled && !standby {
                self.clear_proximity();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn reconcile_voice(&mut self, path: &std::path::Path) {
        let (enabled, chatbox_enabled, standby, generation, path) = {
            let outputs = self.tx.0.lock().expect("network outputs");
            self.media.maximum = outputs.max_players;
            let enabled = outputs.voice_enabled();
            let generation = outputs.voice_generation;
            let load_path = (enabled
                && (self.media.opus.is_none() || generation != self.media.voice_generation))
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
    pub(super) fn reconcile_text(&mut self) {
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

    pub(super) fn note_captured_packet(&mut self, incoming: bool) {
        if self.batch.batching {
            if incoming {
                self.batch.pending_captured_inbound += 1;
            } else {
                self.batch.pending_captured_outbound += 1;
            }
        } else {
            let mut status = self.status.lock().expect("player status");
            status.captured_packets += 1;
            if incoming {
                status.captured_inbound_packets += 1;
            } else {
                status.captured_outbound_packets += 1;
            }
        }
    }

    pub(super) fn end_batch(&mut self, now: Instant) {
        self.batch.batching = false;
        let captured_in = std::mem::take(&mut self.batch.pending_captured_inbound);
        let captured_out = std::mem::take(&mut self.batch.pending_captured_outbound);
        let decrypted_in = std::mem::take(&mut self.batch.pending_decrypted_inbound);
        let decrypted_out = std::mem::take(&mut self.batch.pending_decrypted_outbound);
        let excluded = std::mem::take(&mut self.batch.pending_excluded);
        let unknown = std::mem::take(&mut self.batch.pending_unknown);
        if captured_in != 0
            || captured_out != 0
            || decrypted_in != 0
            || decrypted_out != 0
            || excluded != 0
            || unknown != 0
        {
            let mut status = self.status.lock().expect("player status");
            status.captured_packets += captured_in + captured_out;
            status.captured_inbound_packets += captured_in;
            status.captured_outbound_packets += captured_out;
            status.decrypted_packets += decrypted_in + decrypted_out;
            status.decrypted_inbound_packets += decrypted_in;
            status.decrypted_outbound_packets += decrypted_out;
            status.proximity.excluded_packets += excluded;
            status.proximity.unknown_packets += unknown;
        }
        if self.spatial.spatial_dirty
            && self.spatial_features_enabled()
            && now.saturating_duration_since(self.spatial.last_spatial_publish)
                >= Duration::from_millis(50)
        {
            self.spatial.spatial_dirty = false;
            self.spatial.last_spatial_publish = now;
            self.publish_spatial_state(now, self.spatial.spatial_voice_flag, true);
        }
    }

    pub(super) fn take_metadata(&mut self, owner: ProcessIdentity, token: u64) -> RoomMetadata {
        self.clear_proximity();
        let mut flows = std::mem::take(&mut self.protocol.flows);
        for flow in flows.values_mut() {
            flow.inbound = Parser::default();
            flow.outbound = Parser::default();
        }
        RoomMetadata {
            owner,
            token,
            session: self.protocol.session.clone(),
            next_flow: self.protocol.next_flow,
            next_speaker: self.policy.next_speaker,
            flows,
            identities: std::mem::take(&mut self.policy.identities),
            active_world: self.protocol.active_world.take(),
        }
    }

    pub(super) fn restore_room(
        &mut self,
        cache: &SessionCache,
        owner: ProcessIdentity,
        token: u64,
    ) {
        let Some(room) = cache.room.lock().expect("room identity cache").take() else {
            return;
        };
        // Any intervening join/leave invalidates actor assignments. Never guess
        // a name by list position or reuse an old actor after membership changed.
        if room.owner != owner || room.token != token || !self.policy.identities.is_empty() {
            return;
        }
        self.protocol.session = room.session;
        self.protocol.next_flow = room.next_flow;
        self.policy.next_speaker = room.next_speaker;
        self.protocol.flows = room.flows;
        self.protocol.recent_inbound_challenges.clear();
        self.protocol.last_inbound_decrypted = None;
        for (key, flow) in &self.protocol.flows {
            if let Some(at) = flow.last_inbound_at {
                if !self
                    .protocol
                    .recent_inbound_challenges
                    .contains(&key.challenge)
                {
                    if self.protocol.recent_inbound_challenges.len() >= 8 {
                        self.protocol.recent_inbound_challenges.pop_front();
                    }
                    self.protocol
                        .recent_inbound_challenges
                        .push_back(key.challenge);
                }
                self.protocol.last_inbound_decrypted = Some(
                    self.protocol
                        .last_inbound_decrypted
                        .map_or(at, |prev| prev.max(at)),
                );
            }
        }
        self.policy.identities = room.identities;
        self.protocol.active_world = room.active_world;
        self.policy.roster_dirty = true;
    }

    pub(super) fn reset_packet_counters(&mut self) {
        self.batch.pending_captured_inbound = 0;
        self.batch.pending_captured_outbound = 0;
        self.batch.pending_decrypted_inbound = 0;
        self.batch.pending_decrypted_outbound = 0;
        let mut status = self.status.lock().expect("player status");
        status.captured_packets = 0;
        status.captured_inbound_packets = 0;
        status.captured_outbound_packets = 0;
        status.decrypted_packets = 0;
        status.decrypted_inbound_packets = 0;
        status.decrypted_outbound_packets = 0;
    }

    pub(super) fn clear(&mut self) {
        self.close_tracks_excluded();
        self.clear_text();
        self.clear_proximity();
        self.reset_packet_counters();
        self.protocol.flows.clear();
        self.policy.identities.clear();
        self.protocol.active_world = None;
        self.protocol.joined_since_ready = false;
        self.protocol.departed_connections.clear();
        self.protocol.recent_inbound_challenges.clear();
        self.protocol.last_inbound_decrypted = None;
        self.policy.roster_dirty = true;
        self.invalidate_room_context();
    }

    #[cfg(test)]
    pub(super) fn speaker_id(&self, flow: u64, epoch: u64, actor: u16, generation: u64) -> String {
        format!(
            "{}:{flow}:{epoch}:{actor}:{generation}",
            self.protocol.session
        )
    }
}
