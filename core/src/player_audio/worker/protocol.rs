use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::connection::{
    Connection, FlowKey, OutboundFlowResolution, resolve_outbound_flow,
};
use super::super::protocol::{Parser, VoicePacket};
use super::decode::{DecodedOutbound, decode_inbound_messages, decode_outbound_messages};
use super::engine::{Engine, Flow, Participant};

impl Engine {
    #[cfg(test)]
    pub(super) fn receive(
        &mut self,
        connection: Connection,
        incoming: bool,
        packet: &[u8],
        plaintext: &[u8],
        now: Instant,
    ) {
        self.receive_packet(connection, incoming, packet, plaintext, now, true, true);
    }

    fn ensure_flow(&mut self, connection: FlowKey, now: Instant) -> bool {
        if self.protocol.flows.contains_key(&connection) {
            return true;
        }
        if self.protocol.flows.len() >= 32 {
            self.protocol
                .flows
                .retain(|_, flow| flow.last_seen.elapsed() < Duration::from_secs(30));
        }
        if self.protocol.flows.len() >= 32 {
            return false;
        }
        self.protocol.next_flow += 1;
        self.protocol.flows.insert(
            connection,
            Flow {
                number: self.protocol.next_flow,
                epoch: 0,
                world: None,
                inbound: Parser::default(),
                outbound: Parser::default(),
                nonces: VecDeque::with_capacity(513),
                nonce_set: HashSet::with_capacity(513),
                last_seen: now,
                last_inbound_at: None,
                participants: HashMap::new(),
                next_participant: 0,
            },
        );
        true
    }

    fn apply_room_transition(
        &mut self,
        connection: FlowKey,
        flow_number: u64,
        joined_room: Option<String>,
        changed: bool,
    ) {
        if let Some(world) = joined_room {
            self.protocol.departed_connections.remove(&connection);
            if changed || self.protocol.active_world.as_ref() != Some(&world) {
                let had_previous_room = self.protocol.active_world.is_some()
                    || !self.policy.identities.is_empty()
                    || self
                        .protocol
                        .flows
                        .values()
                        .any(|flow| flow.number != flow_number);
                let other_connections: Vec<_> = self
                    .protocol
                    .flows
                    .iter()
                    .filter(|(_, flow)| flow.number != flow_number)
                    .map(|(conn, _)| *conn)
                    .collect();
                for conn in other_connections {
                    self.record_departed_connection(conn);
                }
                self.close_tracks_excluded();
                self.clear_text();
                self.clear_proximity();
                if had_previous_room {
                    self.reset_packet_counters();
                }
                self.policy.identities.clear();
                self.protocol
                    .flows
                    .retain(|_, flow| flow.number == flow_number);
                self.protocol.recent_inbound_challenges.retain(|challenge| {
                    self.protocol
                        .flows
                        .keys()
                        .any(|key| key.challenge == *challenge)
                });
                if self.protocol.recent_inbound_challenges.is_empty() {
                    self.protocol.last_inbound_decrypted = None;
                }
                self.protocol.active_world = Some(world);
                if self.protocol.world_ready && had_previous_room {
                    self.protocol.joined_since_ready = true;
                }
                self.policy.roster_dirty = true;
                self.invalidate_room_context();
            }
        } else if changed {
            self.clear_text();
            self.clear_proximity();
            let prefix = format!("{}:{flow_number}:", self.protocol.session);
            let ids: Vec<_> = self
                .media
                .tracks
                .keys()
                .filter(|id| id.starts_with(&prefix))
                .cloned()
                .collect();
            for id in ids {
                self.close_excluded(&id);
            }
            self.policy
                .identities
                .retain(|id, _| !id.starts_with(&prefix));
            self.policy.roster_dirty = true;
        }
    }

    fn apply_decoded_spatial(
        &mut self,
        flow_number: u64,
        epoch: u64,
        now: Instant,
        voice_spatial: bool,
        outbound: &DecodedOutbound,
        player_positions: &mut Vec<(Arc<str>, super::super::proximity::Position)>,
    ) {
        let spatial_changed = outbound.local_position.is_some()
            || outbound.local_yaw.is_some()
            || !player_positions.is_empty();
        if let Some(position) = outbound.local_position {
            self.spatial
                .proximity
                .observe_local(flow_number, epoch, position, now);
        }
        if let Some((tick, yaw)) = outbound.local_yaw {
            self.spatial
                .proximity
                .observe_local_yaw(flow_number, epoch, tick, yaw, now);
        }
        for (id, position) in player_positions.drain(..) {
            self.spatial
                .proximity
                .observe_player(&id, flow_number, epoch, position, now);
        }
        if spatial_changed {
            self.spatial.proximity_active = true;
            if self.batch.batching {
                self.spatial.spatial_dirty = true;
                self.spatial.spatial_voice_flag = voice_spatial;
            } else {
                self.publish_spatial_state(now, voice_spatial, true);
            }
        }
    }

    fn apply_decoded_departures(&mut self, departures: &mut Vec<Arc<str>>, now: Instant) {
        let departed = !departures.is_empty();
        for id in departures.drain(..) {
            self.close(&id);
            self.media.recent_text.remove(&id);
            self.spatial.proximity.remove(&id);
            self.spatial.admitted_proximity.remove(&*id);
            self.spatial.admission_pending.remove(&*id);
            self.spatial.potentially_blocked.remove(&*id);
            self.spatial
                .blocked_players
                .lock()
                .expect("blocked players")
                .remove(&*id);
            self.tx
                .0
                .lock()
                .expect("network outputs")
                .invalidate_scope(&id);
            self.policy.identities.remove(&*id);
            self.policy.roster_dirty = true;
        }
        if departed {
            self.publish_view_priority(now);
        }
    }

    fn dispatch_decoded_media(
        &mut self,
        updates: &mut Vec<Participant>,
        voices: &mut Vec<(VoicePacket, Arc<str>)>,
        texts: &mut Vec<(String, Participant)>,
        now: Instant,
    ) {
        for participant in updates.drain(..) {
            let speaker = self.remember(
                participant.speaker_id.to_string(),
                participant.display_name,
                participant.user_id,
            );
            if let Some(track) = self.media.tracks.get_mut(&*participant.speaker_id) {
                track.speaker = speaker;
            }
        }
        for (voice, id) in voices.drain(..) {
            self.voice(id, voice, None, now);
        }
        for (text, participant) in texts.drain(..) {
            let speaker = self.remember(
                participant.speaker_id.to_string(),
                participant.display_name,
                participant.user_id,
            );
            self.text(speaker, text, now);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn receive_packet(
        &mut self,
        connection: Connection,
        incoming: bool,
        packet: &[u8],
        plaintext: &[u8],
        now: Instant,
        allow_voice: bool,
        allow_text: bool,
    ) {
        if self.batch.batching {
            if incoming {
                self.batch.pending_decrypted_inbound += 1;
            } else {
                self.batch.pending_decrypted_outbound += 1;
            }
        } else {
            let mut status = self.status.lock().expect("player status");
            status.decrypted_packets += 1;
            if incoming {
                status.decrypted_inbound_packets += 1;
            } else {
                status.decrypted_outbound_packets += 1;
            }
        }
        let exact_flow_key = connection.flow_key();
        let flow_key = if incoming {
            exact_flow_key
        } else {
            let exact_has_inbound = !self.protocol.departed_connections.contains(&exact_flow_key)
                && self
                    .protocol
                    .flows
                    .get(&exact_flow_key)
                    .is_some_and(|flow| {
                        flow.last_inbound_at.is_some_and(|at| {
                            now.saturating_duration_since(at) < Duration::from_secs(30)
                        })
                    });
            let active_inbound_keys = self.protocol.flows.iter().filter_map(|(key, flow)| {
                let inbound_fresh = flow
                    .last_inbound_at
                    .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(30));
                (inbound_fresh && !self.protocol.departed_connections.contains(key)).then_some(key)
            });
            match resolve_outbound_flow(
                exact_flow_key,
                exact_has_inbound,
                self.protocol.enhanced_capture_mode,
                active_inbound_keys,
            ) {
                OutboundFlowResolution::Exact(key) => key,
                OutboundFlowResolution::ChallengeFallback(key) => {
                    if key != exact_flow_key
                        && self
                            .protocol
                            .flows
                            .get(&exact_flow_key)
                            .is_some_and(|flow| flow.last_inbound_at.is_none())
                    {
                        self.protocol.flows.remove(&exact_flow_key);
                    }
                    key
                }
                OutboundFlowResolution::Ambiguous => return,
            }
        };
        let is_departed = self.protocol.departed_connections.contains(&flow_key);
        if (incoming && is_departed) || !self.ensure_flow(flow_key, now) {
            return;
        }
        if incoming {
            if let Some(pos) = self
                .protocol
                .recent_inbound_challenges
                .iter()
                .position(|c| *c == connection.challenge)
            {
                self.protocol.recent_inbound_challenges.remove(pos);
            }
            if self.protocol.recent_inbound_challenges.len() >= 8 {
                self.protocol.recent_inbound_challenges.pop_front();
            }
            self.protocol
                .recent_inbound_challenges
                .push_back(connection.challenge);
            self.protocol.last_inbound_decrypted = Some(now);
        }
        let (voice_enabled, chatbox_enabled, standby) = if self.batch.batching {
            self.batch.cached_outputs
        } else {
            let outputs = self.tx.0.lock().expect("network outputs");
            (
                outputs.voice_enabled(),
                outputs.chatbox_enabled(),
                outputs.standby_active,
            )
        };
        let voice_spatial = allow_voice && voice_enabled;
        let text_spatial = self.media.text_enabled && allow_text && chatbox_enabled;
        let spatial_enabled =
            voice_spatial || text_spatial || (standby && self.protocol.world_ready);
        let session = &self.protocol.session;
        let text_enabled = self.media.text_enabled;
        let opus_loaded = self.media.opus.is_some();
        let view_priority_enabled = self.spatial.view_priority_config.enabled;

        let flow = self.protocol.flows.get_mut(&flow_key).unwrap();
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
        if incoming {
            flow.last_inbound_at = Some(now);
        }
        let flow_number = flow.number;

        let mut voices = std::mem::take(&mut self.batch.scratch_voices);
        voices.clear();
        let mut texts = std::mem::take(&mut self.batch.scratch_texts);
        texts.clear();
        let mut updates = std::mem::take(&mut self.batch.scratch_updates);
        updates.clear();
        let mut departures = std::mem::take(&mut self.batch.scratch_departures);
        departures.clear();
        let mut player_positions = std::mem::take(&mut self.batch.scratch_positions);
        player_positions.clear();

        let outbound = if !incoming {
            decode_outbound_messages(
                flow,
                plaintext,
                now,
                spatial_enabled,
                is_departed,
                voice_spatial,
                view_priority_enabled,
            )
        } else {
            decode_inbound_messages(
                flow,
                session,
                plaintext,
                now,
                spatial_enabled,
                text_enabled,
                allow_text,
                allow_voice,
                opus_loaded,
                &mut player_positions,
                &mut updates,
                &mut departures,
                &mut texts,
                &mut voices,
            );
            DecodedOutbound {
                joined_room: None,
                changed: false,
                local_position: None,
                local_yaw: None,
            }
        };
        let epoch = flow.epoch;

        self.apply_room_transition(
            flow_key,
            flow_number,
            outbound.joined_room.clone(),
            outbound.changed,
        );
        self.apply_decoded_spatial(
            flow_number,
            epoch,
            now,
            voice_spatial,
            &outbound,
            &mut player_positions,
        );
        self.batch.scratch_positions = player_positions;
        self.dispatch_decoded_media(&mut updates, &mut voices, &mut texts, now);
        self.batch.scratch_updates = updates;
        self.batch.scratch_voices = voices;
        self.batch.scratch_texts = texts;
        self.apply_decoded_departures(&mut departures, now);
        self.batch.scratch_departures = departures;
    }

    pub(super) fn record_departed_connection(&mut self, connection: FlowKey) {
        if self.protocol.departed_connections.len() >= 64
            && !self.protocol.departed_connections.contains(&connection)
        {
            self.protocol.departed_connections.clear();
        }
        self.protocol.departed_connections.insert(connection);
    }

    pub(super) fn leave_world(&mut self) {
        let departed: Vec<_> = self.protocol.flows.keys().copied().collect();
        self.clear();
        for connection in departed {
            self.record_departed_connection(connection);
        }
    }

    pub(super) fn set_world_ready(&mut self, ready: bool, session_changed: bool) {
        let was_ready = self.protocol.world_ready;
        self.protocol.world_ready = ready;
        let transitioned_by_packet = std::mem::take(&mut self.protocol.joined_since_ready);
        if was_ready && !ready {
            if transitioned_by_packet {
                self.close_tracks_excluded();
                self.clear_text();
                self.clear_proximity();
                self.invalidate_room_context();
            } else {
                self.leave_world();
            }
            self.policy.roster_dirty = true;
        } else if was_ready && ready && session_changed {
            if !transitioned_by_packet {
                self.leave_world();
            }
            self.policy.roster_dirty = true;
        } else if !was_ready && ready {
            self.policy.roster_dirty = true;
        }
    }
}
