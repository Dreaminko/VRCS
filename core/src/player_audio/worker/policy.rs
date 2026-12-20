use std::collections::BTreeMap;
use std::time::Instant;

use super::engine::Engine;
use crate::config::PlayerSourceOverride;
use crate::models::SpeakerIdentity;

impl Engine {
    pub(super) fn selection_matches(&self, ids: Option<&[String]>) -> bool {
        match (&self.policy.selection, ids) {
            (None, None) => true,
            (Some(set), Some(list)) => {
                list.iter().all(|id| set.contains(id))
                    && (set.len() == list.len()
                        || set.iter().all(|id| list.iter().any(|item| item == id)))
            }
            _ => false,
        }
    }

    pub(super) fn self_player_id_matches(&self, player_id: &str) -> bool {
        let trimmed = player_id.trim();
        match &self.policy.self_player_id {
            None => trimmed.is_empty(),
            Some(current) => current == trimmed,
        }
    }

    pub(super) fn selected(&self, id: &str) -> bool {
        self.policy.selection.as_ref().is_none_or(|ids| {
            self.policy
                .identities
                .get(id)
                .and_then(|speaker| speaker.user_id.as_ref())
                .is_some_and(|user_id| ids.contains(user_id))
        })
    }

    pub(super) fn set_selection(&mut self, ids: Option<Vec<String>>) {
        let selection = ids.map(|ids| ids.into_iter().collect());
        if self.policy.selection == selection {
            return;
        }
        self.policy.selection = selection;
        let closed: Vec<_> = self
            .media
            .tracks
            .keys()
            .filter(|id| !self.selected(id))
            .cloned()
            .collect();
        for id in closed {
            self.close(&id);
        }
        self.policy.roster_dirty = true;
    }

    /// Applies the admission policy. In allowlist mode both sources stay off for
    /// accounts without an entry; in everyone mode both stay on unless an entry
    /// disables one. Entries are keyed by stable accounts, so a track may already
    /// be decoding when a rule or the mode changes.
    pub(super) fn set_source_policy(
        &mut self,
        overrides: BTreeMap<String, PlayerSourceOverride>,
        allowlist: bool,
    ) {
        if self.policy.source_overrides == overrides && self.policy.source_allowlist == allowlist {
            return;
        }
        self.policy.source_overrides = overrides;
        self.policy.source_allowlist = allowlist;
        let affected: Vec<_> = self.policy.identities.keys().cloned().collect();
        for id in affected {
            self.apply_source_rule(&id);
        }
    }

    /// Known accounts follow the configured mode. An actor without a stable
    /// account cannot be enabled from the interface, so the allow list keeps
    /// both sources off until its identity resolves.
    pub(super) fn source_blocked(&self, id: &str) -> (bool, bool) {
        let Some(user_id) = self
            .policy
            .identities
            .get(id)
            .and_then(|speaker| speaker.user_id.as_ref())
        else {
            return (self.policy.source_allowlist, self.policy.source_allowlist);
        };
        let rule = self.policy.source_overrides.get(user_id);
        let unmatched = self.policy.source_allowlist;
        (
            rule.map_or(unmatched, |rule| rule.voice_disabled),
            rule.map_or(unmatched, |rule| rule.chatbox_disabled),
        )
    }

    pub(super) fn is_self_speaker(&self, speaker: &SpeakerIdentity) -> bool {
        let Some(self_id) = self.policy.self_player_id.as_deref() else {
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

    pub(super) fn set_self_player_id(&mut self, player_id: String) {
        let next_id = Some(player_id.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if self.policy.self_player_id == next_id {
            return;
        }
        let previous_self_ids: Vec<_> = self
            .policy
            .identities
            .iter()
            .filter(|(_, speaker)| self.is_self_speaker(speaker))
            .map(|(id, _)| id.clone())
            .collect();
        self.policy.self_player_id = next_id;
        self.policy.roster_dirty = true;
        for id in previous_self_ids {
            self.apply_source_rule(&id);
        }
    }

    pub(super) fn apply_source_rule(&mut self, id: &str) {
        let (voice_blocked, chatbox_blocked) = self.source_blocked(id);
        let is_self = self
            .policy
            .identities
            .get(id)
            .is_some_and(|speaker| self.is_self_speaker(speaker));
        if voice_blocked {
            self.retire_excluded(id);
        }
        if chatbox_blocked && !is_self {
            self.media.recent_text.remove(id);
            self.tx
                .0
                .lock()
                .expect("network outputs")
                .invalidate_scope(id);
        }
    }

    pub(super) fn remember(
        &mut self,
        id: String,
        name: Option<String>,
        user_id: Option<String>,
    ) -> SpeakerIdentity {
        let old = self.policy.identities.get(&id);
        let changed = old.is_none_or(|speaker| {
            (name.is_some() && speaker.display_name != name)
                || (user_id.is_some() && speaker.user_id != user_id)
        });
        let speaker = self.policy.identities.entry(id.clone()).or_insert_with(|| {
            let index = self.policy.next_speaker;
            self.policy.next_speaker += 1;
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
            self.policy.roster_dirty = true;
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

    pub(super) fn publish_roster(&mut self, now: Instant) {
        if !std::mem::take(&mut self.policy.roster_dirty) {
            return;
        }
        let mut players: Vec<_> = if self.protocol.world_ready {
            self.policy
                .identities
                .values()
                .filter(|speaker| !self.is_self_speaker(speaker))
                .map(|speaker| super::super::PlayerInfo {
                    speaker: speaker.clone(),
                    selected: self.selected(&speaker.id),
                    active: self.media.tracks.contains_key(&speaker.id),
                    distance_m: self.spatial.proximity.distance(&speaker.id, now),
                })
                .collect()
        } else {
            Vec::new()
        };
        players.sort_by_key(|player| player.speaker.index);
        if let Some(publisher) = &self.protocol.room_context {
            publisher.replace_members(&players);
        }
        self.status.lock().expect("player status").players = players;
    }
}
