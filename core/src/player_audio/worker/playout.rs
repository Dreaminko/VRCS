use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::AudioEvent;
use super::super::buffer::JitterBuffer;
use super::super::protocol::VoicePacket;
use super::engine::{Engine, Track};
use crate::models::SpeakerIdentity;

impl Engine {
    pub(super) fn clear_text(&mut self) {
        self.media.recent_text.clear();
        let mut outputs = self.tx.0.lock().expect("network outputs");
        outputs.invalidate_text();
        outputs.text_generation += 1;
        self.media.text_generation = outputs.text_generation;
    }

    pub(super) fn text(&mut self, speaker: SpeakerIdentity, text: String, now: Instant) {
        use super::super::chatbox::Outcome;
        use crate::vrchat_chatbox::{ChatboxEvent, ChatboxMessage};
        let is_self = self.is_self_speaker(&speaker);
        if !is_self {
            if self.source_blocked(&speaker.id).1 {
                return;
            }
            let admission = self.spatial.proximity.admission(
                &speaker.id,
                self.spatial.proximity_config.enabled,
                self.spatial.proximity_config.radius_m,
                now,
            );
            if matches!(
                admission,
                super::super::proximity::Admission::OutOfRange
                    | super::super::proximity::Admission::Unknown
            ) {
                let active = {
                    let outputs = self.tx.0.lock().expect("network outputs");
                    outputs.chatbox_enabled()
                        && outputs.text_generation == self.media.text_generation
                };
                if active {
                    if self.batch.batching {
                        if admission == super::super::proximity::Admission::Unknown {
                            self.batch.pending_unknown += 1;
                        } else {
                            self.batch.pending_excluded += 1;
                        }
                    } else {
                        let mut status = self.status.lock().expect("player status");
                        if admission == super::super::proximity::Admission::Unknown {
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
        if !outputs.chatbox_enabled() || outputs.text_generation != self.media.text_generation {
            return;
        }
        outputs.chatbox_status.received += 1;
        match self.media.recent_text.classify(&speaker.id, &text, now) {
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
                    self.media.recent_text.commit(&speaker.id, &text, now);
                    outputs.chatbox_status.accepted += 1;
                } else {
                    outputs.chatbox_status.dropped += 1;
                }
            }
        }
    }

    pub(super) fn next_playout_delay(&self, now: Instant) -> Option<Duration> {
        self.media
            .tracks
            .values()
            .filter(|track| !track.parked)
            .map(|track| track.next_playout.saturating_duration_since(now))
            .min()
    }

    fn ensure_track(&mut self, id: &Arc<str>, sequence: u16, now: Instant) -> bool {
        if self.media.tracks.contains_key(&**id) {
            return true;
        }
        if self.media.maximum > 0 && self.media.tracks.len() >= self.media.maximum {
            let evict = self
                .media
                .tracks
                .iter()
                .filter(|(_, t)| t.received.elapsed() > Duration::from_secs(1))
                .min_by_key(|(_, t)| t.received)
                .map(|(id, _)| id.clone());
            if let Some(evict_id) = evict {
                self.close(&evict_id);
            } else {
                self.status.lock().expect("player status").dropped_frames += 1;
                return false;
            }
        }
        let Some(opus) = &self.media.opus else {
            return false;
        };
        let decoder = match opus.decoder() {
            Ok(decoder) => decoder,
            Err(_) => {
                self.status.lock().expect("player status").decode_errors += 1;
                return false;
            }
        };
        let speaker = self.policy.identities.get(&**id).unwrap().clone();
        self.media.tracks.insert(
            id.to_string(),
            Track {
                speaker,
                buffer: JitterBuffer::new(sequence),
                decoder,
                received: now,
                next_playout: now + Duration::from_millis(60),
                parked: false,
                pending: VecDeque::new(),
                position: 0,
            },
        );
        self.policy.roster_dirty = true;
        true
    }

    pub(super) fn voice(
        &mut self,
        id: Arc<str>,
        packet: VoicePacket,
        fallback: Option<(Option<String>, Option<String>)>,
        now: Instant,
    ) {
        if !self.policy.identities.contains_key(&*id) {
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
        match self.spatial.proximity.admission(
            &id,
            self.spatial.proximity_config.enabled,
            self.spatial.proximity_config.radius_m,
            now,
        ) {
            super::super::proximity::Admission::Disabled => {
                self.spatial.admitted_proximity.remove(&*id);
                self.notify_admitted(&id);
            }
            super::super::proximity::Admission::InRange => {
                if !self.spatial.admitted_proximity.contains(&*id) {
                    self.spatial.admitted_proximity.insert(id.to_string());
                }
                self.notify_admitted(&id);
            }
            super::super::proximity::Admission::OutOfRange => {
                if self.batch.batching {
                    self.batch.pending_excluded += 1;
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
            super::super::proximity::Admission::Unknown => {
                if self.batch.batching {
                    self.batch.pending_unknown += 1;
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
        if !self.ensure_track(&id, packet.sequence, now) {
            return;
        }
        let track = self.media.tracks.get_mut(&*id).unwrap();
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

    fn advance_tracks(&mut self, now: Instant) -> (u64, u64) {
        let mut decode_errors = 0u64;
        let mut dropped_frames = 0u64;
        for track in self.media.tracks.values_mut() {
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
                    && let Some(Ok(decoder)) = self.media.opus.as_ref().map(|opus| opus.decoder())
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
                    self.media.pending_events.push(AudioEvent::Frame {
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
        (decode_errors, dropped_frames)
    }

    pub(super) fn tick(&mut self, now: Instant) {
        let proximity_interval = if self.spatial_features_enabled() {
            Duration::from_millis(250)
        } else {
            Duration::from_secs(1)
        };
        if now.saturating_duration_since(self.spatial.proximity_status_at) >= proximity_interval {
            self.refresh_proximity(now);
            self.spatial.proximity_status_at = now;
            self.spatial.spatial_dirty = false;
            self.spatial.last_spatial_publish = now;
        } else if self.spatial.spatial_dirty
            && self.spatial_features_enabled()
            && now.saturating_duration_since(self.spatial.last_spatial_publish)
                >= Duration::from_millis(50)
        {
            self.spatial.spatial_dirty = false;
            self.spatial.last_spatial_publish = now;
            self.publish_spatial_state(now, self.spatial.spatial_voice_flag, true);
        }
        self.media.pending_events.clear();
        let expired: Vec<_> = self
            .media
            .tracks
            .iter()
            .filter(|(_, t)| now.saturating_duration_since(t.received) > Duration::from_secs(15))
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.media.tracks.remove(&id);
            self.policy.roster_dirty = true;
            self.media.pending_events.push(AudioEvent::Idle(id));
        }
        let (decode_errors, mut dropped_frames) = self.advance_tracks(now);
        let mut sent_frames = 0u64;
        {
            let mut outputs = self.tx.0.lock().expect("network outputs");
            outputs.flush_speakers();
            for event in self.media.pending_events.drain(..) {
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
            || self.media.tracks.len() != self.media.last_active_players
        {
            self.media.last_active_players = self.media.tracks.len();
            let mut status = self.status.lock().expect("player status");
            status.pcm_frames += sent_frames;
            status.dropped_frames += dropped_frames;
            status.decode_errors += decode_errors;
            status.active_players = self.media.tracks.len();
        }
        self.publish_roster(now);
    }

    pub(super) fn close(&mut self, id: &str) {
        self.spatial.admitted_proximity.remove(id);
        self.media.tracks.remove(id);
        self.policy.roster_dirty = true;
        let _ = self.tx.try_send(AudioEvent::Closed(id.into()));
    }

    pub(super) fn close_excluded(&mut self, id: &str) {
        self.spatial.admitted_proximity.remove(id);
        let had_pending_admission = self.spatial.admission_pending.remove(id);
        let mut blocked = self
            .spatial
            .blocked_players
            .lock()
            .expect("blocked players");
        if blocked.len() >= 2048 && !blocked.contains(id) {
            blocked.clear();
            self.spatial.potentially_blocked.clear();
        }
        let newly_blocked = blocked.insert(id.into());
        if newly_blocked {
            self.spatial.potentially_blocked.insert(id.into());
        }
        drop(blocked);
        if newly_blocked || had_pending_admission {
            self.retire_excluded(id);
        }
    }

    pub(super) fn retire_excluded(&mut self, id: &str) {
        self.media.tracks.remove(id);
        self.policy.roster_dirty = true;
        let _ = self.tx.try_send(AudioEvent::Excluded(id.into()));
    }

    pub(super) fn close_tracks(&mut self) {
        // Include idle players whose decoder is gone but recognition may still
        // hold a warm session. A world change must close those sessions too.
        let ids: Vec<_> = self.policy.identities.keys().cloned().collect();
        for id in ids {
            self.close(&id);
        }
    }

    pub(super) fn close_tracks_excluded(&mut self) {
        let ids: Vec<_> = self.policy.identities.keys().cloned().collect();
        for id in ids {
            self.close_excluded(&id);
        }
    }
}
