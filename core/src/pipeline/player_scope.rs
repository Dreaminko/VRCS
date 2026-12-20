#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
use std::collections::HashMap;
use std::collections::HashSet;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
use std::sync::Weak;
use std::sync::{Arc, Mutex, RwLock};

use crate::asr::CloudEvent;
use crate::config::AppConfig;
use crate::models::{LiveTranslation, SpeakerIdentity};
use crate::vrchat_chatbox::TaskValidity;

pub(super) type PlayerIdentity = Arc<RwLock<SpeakerIdentity>>;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
type PlayerIdentities = Arc<Mutex<HashMap<String, Weak<RwLock<SpeakerIdentity>>>>>;

#[derive(Clone, Default)]
pub(super) struct PlayerScope {
    player: Option<(PlayerIdentity, String)>,
    player_validity: Option<TaskValidity>,
    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    player_identities: PlayerIdentities,
    player_previews: Arc<Mutex<HashSet<String>>>,
}

impl PlayerScope {
    pub(super) fn is_player_scoped(&self) -> bool {
        self.player.is_some()
    }

    pub(super) fn player_identity_handle(&self) -> Option<PlayerIdentity> {
        self.player.as_ref().map(|(speaker, _)| Arc::clone(speaker))
    }

    pub(super) fn player_selected(
        &self,
        config: &RwLock<AppConfig>,
        speaker: &SpeakerIdentity,
    ) -> bool {
        let config = config.read().expect("config lock");
        let player_audio = &config.audio.output.player_audio;
        let selected = player_audio
            .selected_tracks
            .as_ref()
            .is_none_or(|ids| speaker.user_id.as_ref().is_some_and(|id| ids.contains(id)));
        // A revoked voice source must also suppress results from tasks that
        // already left the active map while finishing their last utterance.
        let rule = speaker
            .user_id
            .as_ref()
            .and_then(|id| player_audio.source_overrides.get(id));
        let voice_blocked = rule.map_or(player_audio.source_mode != "everyone", |rule| {
            rule.voice_disabled
        });
        selected && !voice_blocked
    }

    pub(super) fn current_player_selected(&self, config: &RwLock<AppConfig>) -> bool {
        self.player_validity
            .as_ref()
            .is_none_or(TaskValidity::is_current)
            && self
                .identity()
                .is_none_or(|player| self.player_selected(config, &player))
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn with_player(&mut self, speaker: SpeakerIdentity) {
        let shared = {
            let mut identities = self.player_identities.lock().expect("player identities");
            identities.retain(|_, value| value.strong_count() > 0);
            let shared = identities
                .get(&speaker.id)
                .and_then(Weak::upgrade)
                .unwrap_or_else(|| Arc::new(RwLock::new(speaker.clone())));
            if speaker.display_name.is_some() {
                shared
                    .write()
                    .expect("player identity")
                    .display_name
                    .clone_from(&speaker.display_name);
            }
            if speaker.user_id.is_some() {
                shared
                    .write()
                    .expect("player identity")
                    .user_id
                    .clone_from(&speaker.user_id);
            }
            identities.insert(speaker.id.clone(), Arc::downgrade(&shared));
            shared
        };
        self.player = Some((shared, format!("player-{}", uuid::Uuid::new_v4())));
        self.player_validity = Some(TaskValidity::new());
        self.player_previews = Arc::default();
    }

    pub(super) fn validity(&self) -> Option<TaskValidity> {
        self.player_validity.clone()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn invalidate(&self) {
        if let Some(validity) = &self.player_validity {
            validity.invalidate();
        }
    }

    pub(super) fn identity(&self) -> Option<SpeakerIdentity> {
        self.player
            .as_ref()
            .map(|(speaker, _)| speaker.read().expect("player identity").clone())
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn update_player(&self, speaker: &SpeakerIdentity) -> bool {
        let Some((current, _)) = &self.player else {
            return false;
        };
        {
            let current = current.read().expect("player identity");
            if current.id != speaker.id
                || (current.display_name == speaker.display_name
                    && current.user_id == speaker.user_id)
            {
                return false;
            }
        }
        let mut current = current.write().expect("player identity");
        if current.id != speaker.id
            || (current.display_name == speaker.display_name && current.user_id == speaker.user_id)
        {
            return false;
        }
        current.display_name.clone_from(&speaker.display_name);
        current.user_id.clone_from(&speaker.user_id);
        true
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn sync_shared_identity(&self, speaker: &SpeakerIdentity) {
        // Retiring ASR tasks can still be saving their last sentence.
        // They share this identity even after removal from the active task map.
        if let Some(shared) = self
            .player_identities
            .lock()
            .expect("player identities")
            .get(&speaker.id)
            .and_then(Weak::upgrade)
        {
            let mut current = shared.write().expect("player identity");
            current.display_name.clone_from(&speaker.display_name);
            current.user_id.clone_from(&speaker.user_id);
        }
    }

    pub(super) fn scope_id(&self, id: &str) -> String {
        self.player
            .as_ref()
            .map_or_else(|| id.to_owned(), |(_, prefix)| format!("{prefix}:{id}"))
    }

    pub(super) fn session_failure_id(&self) -> Option<String> {
        self.player
            .as_ref()
            .map(|(_, prefix)| format!("{prefix}:session"))
    }

    pub(super) fn scope_event(&self, mut event: CloudEvent) -> CloudEvent {
        let Some(speaker) = self.identity() else {
            return event;
        };
        let transcript = |value: &mut LiveTranslation| {
            value.utterance_id = self.scope_id(&value.utterance_id);
            value.source_utterance_id = value
                .source_utterance_id
                .as_ref()
                .map(|id| self.scope_id(id));
            value.speaker = Some(speaker.clone());
        };
        match &mut event {
            CloudEvent::Partial { utterance_id, .. }
            | CloudEvent::Final { utterance_id, .. }
            | CloudEvent::EchoFiltered { utterance_id } => {
                *utterance_id = self.scope_id(utterance_id)
            }
            CloudEvent::Failed { utterance_id, .. } => {
                *utterance_id = utterance_id.as_ref().map(|id| self.scope_id(id))
            }
            CloudEvent::LiveTranslation {
                snapshot,
                completed,
                translations,
                finished_preview_ids,
                ..
            } => {
                transcript(snapshot);
                for result in completed.iter_mut().chain(translations) {
                    transcript(&mut result.transcript);
                    result.source_utterance_ids = result
                        .source_utterance_ids
                        .iter()
                        .map(|id| self.scope_id(id))
                        .collect();
                }
                *finished_preview_ids = finished_preview_ids
                    .iter()
                    .map(|id| self.scope_id(id))
                    .collect();
            }
        }
        event
    }

    pub(super) fn track_preview(&self, utterance_id: String) {
        if self.player.is_some() {
            self.player_previews
                .lock()
                .expect("player previews")
                .insert(utterance_id);
        }
    }

    pub(super) fn remove_preview(&self, utterance_id: &str) {
        self.player_previews
            .lock()
            .expect("player previews")
            .remove(utterance_id);
    }

    pub(super) fn drain_previews(&self) -> Vec<String> {
        self.player_previews
            .lock()
            .expect("player previews")
            .drain()
            .collect()
    }

    #[cfg(test)]
    pub(super) fn has_previews(&self) -> bool {
        !self
            .player_previews
            .lock()
            .expect("player previews")
            .is_empty()
    }
}
