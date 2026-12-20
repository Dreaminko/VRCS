use std::time::Instant;

use super::super::AudioEvent;
use super::engine::Engine;
use crate::config::{PlayerProximityConfig, PlayerViewPriorityConfig};

impl Engine {
    pub(super) fn spatial_features_enabled(&self) -> bool {
        self.spatial.proximity_config.enabled || self.spatial.view_priority_config.enabled
    }

    pub(super) fn set_view_priority(&mut self, config: PlayerViewPriorityConfig) {
        if self.spatial.view_priority_config == config {
            return;
        }
        self.spatial.view_priority_config = config;
        self.publish_view_priority(Instant::now());
    }

    pub(super) fn set_proximity(&mut self, config: PlayerProximityConfig) {
        if self.spatial.proximity_config == config {
            return;
        }
        let enabling = config.enabled && !self.spatial.proximity_config.enabled;
        let disabling = !config.enabled && self.spatial.proximity_config.enabled;
        self.spatial.proximity_config = config;
        self.status.lock().expect("player status").proximity.enabled =
            self.spatial.proximity_config.enabled;
        if enabling {
            for id in self.policy.identities.keys().cloned().collect::<Vec<_>>() {
                self.close_excluded(&id);
            }
        }
        if disabling {
            let blocked = self
                .spatial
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

    pub(super) fn publish_spatial_state(
        &mut self,
        now: Instant,
        voice_enabled: bool,
        update_proximity: bool,
    ) {
        let (enabled, local_view, visible, valid_until) = self.spatial.proximity.visibility(
            self.spatial.view_priority_config.enabled && voice_enabled,
            self.spatial.view_priority_config.horizontal_fov_deg,
            now,
        );
        let count = visible.len();
        if voice_enabled && (enabled || local_view || count > 0) {
            self.spatial.voice_spatial_active = true;
        }
        if enabled || self.spatial.view_priority_published {
            super::super::publish_view_priority(enabled, visible, valid_until);
            self.spatial.view_priority_published = enabled;
        }
        let mut status = self.status.lock().expect("player status");
        status.proximity.view_enabled = enabled;
        status.proximity.local_view = local_view && voice_enabled;
        status.proximity.in_view_players = count;
        if update_proximity {
            status.proximity.enabled = self.spatial.proximity_config.enabled;
            status.proximity.local_position = self.spatial.proximity.local_fresh(now);
            status.proximity.tracked_players = self.spatial.proximity.fresh_players(now);
        }
    }

    pub(super) fn publish_view_priority(&mut self, now: Instant) {
        let voice_enabled = self.tx.0.lock().expect("network outputs").voice_enabled();
        self.publish_spatial_state(now, voice_enabled, false);
    }

    pub(super) fn refresh_proximity(&mut self, now: Instant) {
        let voice_enabled = self.tx.0.lock().expect("network outputs").voice_enabled();
        let (view_enabled, local_view, visible, valid_until) = self.spatial.proximity.visibility(
            self.spatial.view_priority_config.enabled && voice_enabled,
            self.spatial.view_priority_config.horizontal_fov_deg,
            now,
        );
        let in_view_players = visible.len();
        if voice_enabled && (view_enabled || local_view || in_view_players > 0) {
            self.spatial.voice_spatial_active = true;
        }
        if view_enabled || self.spatial.view_priority_published {
            super::super::publish_view_priority(view_enabled, visible, valid_until);
            self.spatial.view_priority_published = view_enabled;
        }
        let mut to_retire = Vec::new();
        let mut excluded_delta = 0u64;
        let mut unknown_delta = 0u64;
        if self.spatial.proximity_config.enabled {
            let mut blocked = self
                .spatial
                .blocked_players
                .lock()
                .expect("blocked players");
            for id in self
                .spatial
                .admitted_proximity
                .iter()
                .map(String::as_str)
                .chain(self.spatial.proximity.player_ids())
            {
                let admission = self.spatial.proximity.admission(
                    id,
                    true,
                    self.spatial.proximity_config.radius_m,
                    now,
                );
                if matches!(
                    admission,
                    super::super::proximity::Admission::OutOfRange
                        | super::super::proximity::Admission::Unknown
                ) {
                    if blocked.len() >= 2048 && !blocked.contains(id) {
                        blocked.clear();
                        self.spatial.potentially_blocked.clear();
                    }
                    let newly_blocked = blocked.insert(id.to_owned());
                    if newly_blocked {
                        self.spatial.potentially_blocked.insert(id.to_owned());
                    }
                    if self.spatial.admitted_proximity.contains(id) {
                        if admission == super::super::proximity::Admission::Unknown {
                            unknown_delta += 1;
                        } else {
                            excluded_delta += 1;
                        }
                        let had_pending = self.spatial.admission_pending.remove(id);
                        to_retire.push((id.to_owned(), newly_blocked || had_pending));
                    }
                }
            }
        } else {
            self.spatial.admitted_proximity.clear();
        }
        {
            let mut status = self.status.lock().expect("player status");
            status.proximity.unknown_packets += unknown_delta;
            status.proximity.excluded_packets += excluded_delta;
            status.proximity.enabled = self.spatial.proximity_config.enabled;
            status.proximity.local_position = self.spatial.proximity.local_fresh(now);
            status.proximity.tracked_players = self.spatial.proximity.fresh_players(now);
            status.proximity.view_enabled = view_enabled;
            status.proximity.local_view = local_view && voice_enabled;
            status.proximity.in_view_players = in_view_players;
            for player in &mut status.players {
                player.distance_m = self.spatial.proximity.distance(&player.speaker.id, now);
            }
        }
        for (id, retire) in to_retire {
            self.spatial.admitted_proximity.remove(&id);
            if retire {
                self.retire_excluded(&id);
            }
        }
    }

    pub(super) fn notify_admitted(&mut self, id: &str) {
        if !self.spatial.potentially_blocked.contains(id) {
            self.spatial.admission_pending.remove(id);
            return;
        }
        let blocked = self
            .spatial
            .blocked_players
            .lock()
            .expect("blocked players")
            .contains(id);
        if !blocked {
            self.spatial.potentially_blocked.remove(id);
            self.spatial.admission_pending.remove(id);
            return;
        }
        if self.spatial.admission_pending.insert(id.into())
            && self.tx.try_send(AudioEvent::Admitted(id.into())).is_err()
        {
            self.spatial.admission_pending.remove(id);
        }
    }

    pub(super) fn clear_voice_spatial(&mut self) {
        self.spatial.spatial_dirty = false;
        if !self.spatial.voice_spatial_active
            && self.spatial.admitted_proximity.is_empty()
            && self.spatial.admission_pending.is_empty()
        {
            return;
        }
        self.spatial.voice_spatial_active = false;
        super::super::clear_view_priority();
        self.spatial.view_priority_published = false;
        self.spatial.admitted_proximity.clear();
        self.spatial.admission_pending.clear();
        let mut status = self.status.lock().expect("player status");
        status.proximity.view_enabled = false;
        status.proximity.local_view = false;
        status.proximity.in_view_players = 0;
    }

    pub(super) fn clear_proximity(&mut self) {
        self.spatial.spatial_dirty = false;
        if !self.spatial.proximity_active
            && !self.spatial.voice_spatial_active
            && self.spatial.admitted_proximity.is_empty()
            && self.spatial.admission_pending.is_empty()
        {
            return;
        }
        self.spatial.proximity_active = false;
        self.spatial.voice_spatial_active = false;
        self.spatial.proximity.clear();
        super::super::clear_view_priority();
        self.spatial.view_priority_published = false;
        self.spatial.admitted_proximity.clear();
        self.spatial.admission_pending.clear();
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
}
