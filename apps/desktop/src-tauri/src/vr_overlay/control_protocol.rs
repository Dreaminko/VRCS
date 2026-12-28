use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[cfg(any(windows, linux_vr))]
pub const REQUEST_EVENT: &str = "vr-overlay-control-request";

pub const CONTROL_COUNT: usize = 11;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    SetWristEnabled(bool),
    SetHeadsetEnabled(bool),
    SetOscEnabled(bool),
    SetCaptureRunning(bool),
    SetOcrGestureEnabled(bool),
    SetNetworkCaptureRunning(bool),
    SetUniTextEnabled(bool),
    SetOscMuteSyncEnabled(bool),
    SetAutoTranslationEnabled(bool),
    SetOcrEnabled(bool),
    SetVisionEnabled(bool),
    RunAutomation(String),
}

impl ControlAction {
    pub fn index(&self) -> Option<usize> {
        match self {
            Self::SetWristEnabled(_) => Some(0),
            Self::SetHeadsetEnabled(_) => Some(1),
            Self::SetOscEnabled(_) => Some(2),
            Self::SetCaptureRunning(_) => Some(3),
            Self::SetOcrGestureEnabled(_) => Some(4),
            Self::SetNetworkCaptureRunning(_) => Some(5),
            Self::SetUniTextEnabled(_) => Some(6),
            Self::SetOscMuteSyncEnabled(_) => Some(7),
            Self::SetAutoTranslationEnabled(_) => Some(8),
            Self::SetOcrEnabled(_) => Some(9),
            Self::SetVisionEnabled(_) => Some(10),
            Self::RunAutomation(_) => None,
        }
    }

    pub fn automation_id(&self) -> Option<&str> {
        match self {
            Self::RunAutomation(id) => Some(id.as_str()),
            _ => None,
        }
    }

    #[cfg(any(all(any(windows, linux_vr), debug_assertions), test))]
    pub fn region_id(&self) -> u8 {
        match self {
            // Keep personnel navigation and pages at 4 and above; reserve 30+ for auxiliary buttons.
            Self::SetOcrGestureEnabled(_) => 30,
            Self::SetNetworkCaptureRunning(_) => 55,
            Self::SetUniTextEnabled(_) => 56,
            Self::SetOscMuteSyncEnabled(_) => 57,
            Self::SetAutoTranslationEnabled(_) => 58,
            Self::SetOcrEnabled(_) => 59,
            Self::SetVisionEnabled(_) => 61,
            Self::RunAutomation(_) => 64,
            _ => self.index().unwrap_or(0) as u8,
        }
    }

    #[cfg(all(windows, debug_assertions, feature = "vr-preview"))]
    pub fn target(&self) -> Option<bool> {
        match self {
            Self::SetWristEnabled(v)
            | Self::SetHeadsetEnabled(v)
            | Self::SetOscEnabled(v)
            | Self::SetCaptureRunning(v)
            | Self::SetOcrGestureEnabled(v)
            | Self::SetNetworkCaptureRunning(v)
            | Self::SetUniTextEnabled(v)
            | Self::SetOscMuteSyncEnabled(v)
            | Self::SetAutoTranslationEnabled(v)
            | Self::SetOcrEnabled(v)
            | Self::SetVisionEnabled(v) => Some(*v),
            Self::RunAutomation(_) => None,
        }
    }
}

pub use super::control_types::ControlSource;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlRequest {
    pub owner_epoch: u32,
    pub request_id: u32,
    pub base_revision: u32,
    pub source: ControlSource,
    pub action: ControlAction,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlItem {
    pub requested: bool,
    pub effective: bool,
    pub available: bool,
    pub busy: bool,
    pub label: String,
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationControlItem {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub icon: String,
    pub available: bool,
    #[serde(default)]
    pub busy: bool,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlSnapshot {
    pub owner_epoch: u32,
    pub revision: u32,
    pub items: [ControlItem; CONTROL_COUNT],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automations: Vec<AutomationControlItem>,
    pub dark: bool,
    #[serde(default)]
    pub labels: std::collections::BTreeMap<String, String>,
}

#[derive(Default)]
pub struct ControlHub {
    active: bool,
    snapshot: ControlSnapshot,
    version: u64,
    #[cfg(any(windows, linux_vr, test))]
    sequence: u32,
    pending: [Option<ControlRequest>; CONTROL_COUNT],
    failures: [Option<String>; CONTROL_COUNT],
    automation_pending: BTreeMap<String, ControlRequest>,
    automation_failures: BTreeMap<String, String>,
    overlay_effective: Option<[bool; 2]>,
    player_audio: super::player_audio_ui::View,
    player_audio_revision: u32,
    player_display: super::player_display::View,
    player_display_revision: u32,
    #[cfg(any(windows, linux_vr, test))]
    player_display_sequence: u32,
    player_display_pending: BTreeMap<u32, super::player_display::Request>,
    player_display_failure: Option<String>,
}

impl ControlHub {
    #[cfg(any(windows, linux_vr, test))]
    pub fn ui_version(&self) -> u64 {
        self.version
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_display(&self) -> &super::player_display::View {
        &self.player_display
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_display_revision(&self) -> u32 {
        self.player_display_revision
    }

    pub fn update_player_display(
        &mut self,
        epoch: u32,
        revision: u32,
        mut view: super::player_display::View,
    ) -> bool {
        if !self.active
            || epoch != self.snapshot.owner_epoch
            || revision <= self.player_display_revision
        {
            return false;
        }
        view.busy = !self.player_display_pending.is_empty();
        if view.error.is_none() {
            view.error = self.player_display_failure.clone();
        }
        self.player_display_revision = revision;
        self.player_display = view;
        self.version = self.version.wrapping_add(1);
        true
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin_player_display(
        &mut self,
        source: ControlSource,
        expected: (u32, u32),
        action: super::player_display::Action,
    ) -> Option<super::player_display::Request> {
        if !self.active
            || expected != (self.snapshot.owner_epoch, self.player_display_revision)
            || !self.player_display.available
            || !action.allowed(&self.player_display)
        {
            return None;
        }
        self.player_display_sequence = self.player_display_sequence.checked_add(1)?;
        let request = super::player_display::Request {
            owner_epoch: self.snapshot.owner_epoch,
            request_id: self.player_display_sequence,
            base_revision: self.player_display_revision,
            source,
            action,
        };
        self.player_display.busy = true;
        self.player_display.error = None;
        self.player_display_failure = None;
        self.player_display_pending
            .insert(request.request_id, request.clone());
        self.version = self.version.wrapping_add(1);
        Some(request)
    }

    pub fn finish_player_display(
        &mut self,
        request: &super::player_display::Request,
        error: Option<String>,
    ) -> bool {
        if !self.active || self.player_display_pending.get(&request.request_id) != Some(request) {
            return false;
        }
        self.player_display_pending.remove(&request.request_id);
        self.player_display.busy = !self.player_display_pending.is_empty();
        self.player_display_failure = error.clone();
        self.player_display.error = error;
        self.version = self.version.wrapping_add(1);
        true
    }

    fn reset_player_display(&mut self) {
        self.player_display = Default::default();
        self.player_display_revision = 0;
        #[cfg(any(windows, linux_vr, test))]
        {
            self.player_display_sequence = 0;
        }
        self.player_display_pending.clear();
        self.player_display_failure = None;
        self.version = self.version.wrapping_add(1);
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_audio(&self) -> &super::player_audio_ui::View {
        &self.player_audio
    }

    pub fn update_player_audio(
        &mut self,
        epoch: u32,
        revision: u32,
        view: super::player_audio_ui::View,
    ) -> bool {
        if !self.active
            || epoch != self.snapshot.owner_epoch
            || revision <= self.player_audio_revision
        {
            return false;
        }
        self.player_audio_revision = revision;
        self.player_audio = view;
        true
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_audio_decision(
        &self,
        request_id: u32,
        accepted: bool,
    ) -> Option<super::player_audio_ui::Decision> {
        let prompt = self.player_audio.notice.as_ref()?;
        (self.active && prompt.request_id == request_id && prompt.remaining_seconds == 0).then_some(
            super::player_audio_ui::Decision {
                owner_epoch: self.snapshot.owner_epoch,
                request_id,
                accepted,
            },
        )
    }

    pub fn active(&self) -> bool {
        self.active
    }

    #[cfg(any(windows, linux_vr, test))]
    pub(super) fn owns_epoch(&self, epoch: u32) -> bool {
        self.active && self.snapshot.owner_epoch == epoch
    }

    #[cfg(any(windows, linux_vr))]
    pub(super) fn dark(&self) -> bool {
        self.snapshot.dark
    }

    pub fn snapshot(&self) -> ControlSnapshot {
        let mut view = self.snapshot.clone();
        if let Some(effective) = self.overlay_effective {
            for (item, effective) in view.items.iter_mut().zip(effective) {
                item.effective = effective;
            }
        }
        view
    }

    pub fn set_overlay_effective(&mut self, wrist: bool, headset: bool) {
        let next = Some([wrist, headset]);
        if self.overlay_effective != next {
            self.overlay_effective = next;
            self.version = self.version.wrapping_add(1);
        }
    }

    pub fn register(&mut self, mut view: ControlSnapshot) -> Result<ControlSnapshot, String> {
        view.owner_epoch = self
            .snapshot
            .owner_epoch
            .checked_add(1)
            .ok_or("Control epoch exhausted")?;
        view.revision = 1;
        self.snapshot = view;
        self.pending = Default::default();
        self.failures = Default::default();
        self.automation_pending.clear();
        self.automation_failures.clear();
        #[cfg(any(windows, linux_vr, test))]
        {
            self.sequence = 0;
        }
        self.player_audio = Default::default();
        self.player_audio_revision = 0;
        self.reset_player_display();
        self.active = true;
        self.version = self.version.wrapping_add(1);
        Ok(self.snapshot())
    }

    pub fn revoke(&mut self) {
        self.active = false;
        self.player_audio = Default::default();
        self.reset_player_display();
        self.pending = Default::default();
        self.automation_pending.clear();
        for item in &mut self.snapshot.items {
            item.available = false;
            item.busy = false;
        }
        for item in &mut self.snapshot.automations {
            item.available = false;
            item.busy = false;
        }
        self.version = self.version.wrapping_add(1);
    }

    pub fn update(
        &mut self,
        epoch: u32,
        mut view: ControlSnapshot,
    ) -> Result<ControlSnapshot, String> {
        if !self.active || epoch != self.snapshot.owner_epoch {
            return Err("Stale control owner".into());
        }
        view.owner_epoch = epoch;
        view.revision = self.snapshot.revision;
        for (index, item) in view.items.iter_mut().enumerate() {
            item.busy |= self.pending[index].is_some();
            if item.hidden || item.requested != self.snapshot.items[index].requested {
                self.failures[index] = None;
            }
            if item.reason.is_none() {
                item.reason = self.failures[index].clone();
            }
        }
        self.automation_failures.retain(|id, _| {
            view.automations
                .iter()
                .any(|item| item.id == *id && !item.hidden)
        });
        for item in &mut view.automations {
            item.busy |= self.automation_pending.contains_key(&item.id);
            if item.reason.is_none() {
                item.reason = self.automation_failures.get(&item.id).cloned();
            }
        }
        if self.snapshot != view {
            view.revision = view
                .revision
                .checked_add(1)
                .ok_or("Control revision exhausted")?;
            self.snapshot = view;
            self.version = self.version.wrapping_add(1);
        }
        Ok(self.snapshot())
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin(
        &mut self,
        source: ControlSource,
        action: ControlAction,
    ) -> Option<ControlRequest> {
        if let Some(index) = action.index() {
            let item = &mut self.snapshot.items[index];
            if !self.active || item.hidden || !item.available || item.busy {
                return None;
            }
            self.sequence = self.sequence.checked_add(1)?;
            let request = ControlRequest {
                owner_epoch: self.snapshot.owner_epoch,
                request_id: self.sequence,
                base_revision: self.snapshot.revision,
                source,
                action,
            };
            item.busy = true;
            item.reason = None;
            self.failures[index] = None;
            self.pending[index] = Some(request.clone());
            self.version = self.version.wrapping_add(1);
            return Some(request);
        }
        let auto_id = action.automation_id()?;
        let item = self
            .snapshot
            .automations
            .iter_mut()
            .find(|item| item.id == auto_id)?;
        if !self.active || item.hidden || !item.available || item.busy {
            return None;
        }
        self.sequence = self.sequence.checked_add(1)?;
        let request = ControlRequest {
            owner_epoch: self.snapshot.owner_epoch,
            request_id: self.sequence,
            base_revision: self.snapshot.revision,
            source,
            action,
        };
        item.busy = true;
        item.reason = None;
        self.automation_failures.remove(&item.id);
        self.automation_pending
            .insert(item.id.clone(), request.clone());
        self.version = self.version.wrapping_add(1);
        Some(request)
    }

    pub fn finish(&mut self, request: &ControlRequest, error: Option<String>) -> bool {
        if let Some(index) = request.action.index() {
            if !self.active || self.pending[index].as_ref() != Some(request) {
                return false;
            }
            self.pending[index] = None;
            self.snapshot.items[index].busy = false;
            self.failures[index] = error.clone();
            self.snapshot.items[index].reason = error;
            self.version = self.version.wrapping_add(1);
            return true;
        }
        let Some(auto_id) = request.action.automation_id() else {
            return false;
        };
        if !self.active || self.automation_pending.get(auto_id) != Some(request) {
            return false;
        }
        self.automation_pending.remove(auto_id);
        if let Some(err) = error.clone() {
            self.automation_failures.insert(auto_id.to_owned(), err);
        } else {
            self.automation_failures.remove(auto_id);
        }
        if let Some(item) = self
            .snapshot
            .automations
            .iter_mut()
            .find(|item| item.id == auto_id)
        {
            item.busy = false;
            item.reason = error;
        }
        self.version = self.version.wrapping_add(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personnel_dispatch_rejects_a_new_revision_after_input_observation() {
        use super::super::player_display::{Action, Player, View};
        let mut hub = ready();
        let epoch = hub.snapshot().owner_epoch;
        let view = View {
            available: true,
            processing_available: true,
            player_mode: true,
            ..Default::default()
        };
        assert!(hub.update_player_display(epoch, 1, view.clone()));
        let observed = (epoch, hub.player_display_revision());
        let action = Action::SetUserSourceDisabled {
            user_id: "usr_bob".into(),
            source: "speaker".into(),
            disabled: true,
        };

        let updated = View {
            players: vec![Player {
                user_id: Some("usr_bob".into()),
                name: "Bob".into(),
                ..Default::default()
            }],
            ..view
        };
        assert!(hub.update_player_display(epoch, 2, updated.clone()));
        assert!(
            hub.begin_player_display(ControlSource::WristMenu, observed, action.clone())
                .is_none(),
            "The action observed at {observed:?} must not receive the newer revision"
        );
        assert_eq!(hub.player_display(), &updated);
        assert!(hub.player_display_pending.is_empty());
        let request = hub
            .begin_player_display(ControlSource::WristMenu, (epoch, 2), action)
            .unwrap();
        assert_eq!((request.owner_epoch, request.base_revision), (epoch, 2));
    }

    #[test]
    fn personnel_dispatch_rejects_a_new_owner_after_input_observation() {
        use super::super::player_display::{Action, View};
        let mut hub = ready();
        let epoch = hub.snapshot().owner_epoch;
        let view = View {
            available: true,
            ..Default::default()
        };
        assert!(hub.update_player_display(epoch, 1, view.clone()));
        let observed = (epoch, hub.player_display_revision());
        let action = Action::ShowAllTracks(());

        let epoch = hub
            .register(ControlSnapshot::default())
            .unwrap()
            .owner_epoch;
        assert!(hub.update_player_display(epoch, 1, view.clone()));
        assert!(
            hub.begin_player_display(ControlSource::DevPreview, observed, action.clone())
                .is_none(),
            "The action observed at {observed:?} must not receive the new owner's epoch"
        );
        assert_eq!(hub.player_display(), &view);
        assert!(hub.player_display_pending.is_empty());
        let request = hub
            .begin_player_display(ControlSource::DevPreview, (epoch, 1), action)
            .unwrap();
        assert_eq!((request.owner_epoch, request.base_revision), (epoch, 1));
    }

    #[test]
    fn personnel_requests_are_owner_bound_and_do_not_block_original_controls() {
        use super::super::player_display::{Action, View};
        let mut hub = ready();
        let original = hub.snapshot();
        let view = View {
            available: true,
            ..Default::default()
        };
        assert!(hub.update_player_display(original.owner_epoch, 1, view.clone()));
        let request = hub
            .begin_player_display(
                ControlSource::WristMenu,
                (original.owner_epoch, 1),
                Action::ShowAllTracks(()),
            )
            .unwrap();
        assert!(hub.player_display().busy);
        let next = hub
            .begin_player_display(
                ControlSource::WristMenu,
                (original.owner_epoch, 1),
                Action::ShowAllTracks(()),
            )
            .unwrap();
        assert_eq!(hub.snapshot().revision, original.revision);
        assert!(
            hub.begin(ControlSource::WristMenu, ControlAction::SetOscEnabled(true))
                .is_some()
        );
        assert!(!hub.update_player_display(original.owner_epoch, 1, view.clone()));
        assert!(hub.finish_player_display(&request, Some("Save failed".into())));
        assert!(hub.player_display().busy);
        assert_eq!(hub.player_display().error.as_deref(), Some("Save failed"));
        assert!(!hub.finish_player_display(&request, None));
        assert!(hub.finish_player_display(&next, None));
        assert!(!hub.player_display().busy);
        hub.revoke();
        assert!(!hub.player_display().available);
        hub.register(ControlSnapshot::default()).unwrap();
        assert!(!hub.update_player_display(original.owner_epoch, 2, view));
        assert!(!hub.finish_player_display(&request, None));
    }

    #[test]
    fn personnel_pending_survives_updates_and_owner_reload_cancels_it() {
        use super::super::player_display::{Action, View};
        let mut hub = ready();
        let epoch = hub.snapshot().owner_epoch;
        let view = View {
            available: true,
            ..Default::default()
        };
        assert!(hub.update_player_display(epoch, 1, view.clone()));
        let request = hub
            .begin_player_display(
                ControlSource::WristMenu,
                (epoch, 1),
                Action::ShowAllTracks(()),
            )
            .unwrap();
        assert!(hub.update_player_display(epoch, 2, view.clone()));
        assert!(hub.player_display().busy);
        let mut different = request.clone();
        different.action = Action::ClearHiddenLanguages(());
        assert!(!hub.finish_player_display(&different, None));
        assert!(hub.player_display().busy);

        let new_epoch = hub
            .register(ControlSnapshot::default())
            .unwrap()
            .owner_epoch;
        assert!(!hub.player_display().available);
        assert!(!hub.player_display().busy);
        assert!(!hub.finish_player_display(&request, None));
        assert!(hub.update_player_display(new_epoch, 1, view));
        let next = hub
            .begin_player_display(
                ControlSource::WristMenu,
                (new_epoch, 1),
                Action::ShowAllTracks(()),
            )
            .unwrap();
        assert_eq!(next.base_revision, 1);
        assert_ne!(next.owner_epoch, request.owner_epoch);
        assert!(!hub.finish_player_display(&request, None));
        assert!(hub.player_display().busy);
        assert!(hub.finish_player_display(&next, None));
        assert!(!hub.player_display().busy);
    }

    #[test]
    fn personnel_actions_require_the_current_mode_and_published_identity() {
        use super::super::player_display::{Action, Language, Player, View};
        let mut hub = ready();
        let epoch = hub.snapshot().owner_epoch;
        let mut view = View {
            available: true,
            players: vec![Player {
                track_id: Some("track-1".into()),
                user_id: Some("usr_known".into()),
                ..Default::default()
            }],
            languages: vec![Language {
                code: "en".into(),
                ..Default::default()
            }],
            follow_default: true,
            ..Default::default()
        };
        assert!(hub.update_player_display(epoch, 1, view.clone()));
        assert!(
            hub.begin_player_display(
                ControlSource::WristMenu,
                (epoch, 1),
                Action::SetUserSourceDisabled {
                    user_id: "usr_missing".into(),
                    source: "speaker".into(),
                    disabled: true,
                }
            )
            .is_none()
        );
        let hide = hub
            .begin_player_display(
                ControlSource::WristMenu,
                (epoch, 1),
                Action::SetTrackHidden {
                    track_id: "track-1".into(),
                    hidden: true,
                },
            )
            .unwrap();
        assert!(hub.finish_player_display(&hide, None));
        assert!(
            hub.begin_player_display(
                ControlSource::WristMenu,
                (epoch, 1),
                Action::SetTrackHidden {
                    track_id: "missing".into(),
                    hidden: true
                },
            )
            .is_none()
        );
        assert!(
            hub.begin_player_display(
                ControlSource::WristMenu,
                (epoch, 1),
                Action::SetSourceLanguageHidden {
                    language: "en".into(),
                    hidden: true
                },
            )
            .is_none()
        );

        view.processing_available = true;
        view.player_mode = true;
        view.follow_default = false;
        assert!(hub.update_player_display(epoch, 2, view.clone()));
        for action in [
            Action::SetUserSourceDisabled {
                user_id: "usr_missing".into(),
                source: "speaker".into(),
                disabled: true,
            },
            Action::SetSourceLanguageHidden {
                language: "missing".into(),
                hidden: true,
            },
        ] {
            assert!(
                hub.begin_player_display(ControlSource::WristMenu, (epoch, 2), action)
                    .is_none()
            );
        }
        let select = hub
            .begin_player_display(
                ControlSource::WristMenu,
                (epoch, 2),
                Action::SetUserSourceDisabled {
                    user_id: "usr_known".into(),
                    source: "speaker".into(),
                    disabled: true,
                },
            )
            .unwrap();
        assert!(hub.finish_player_display(&select, None));
        view.available = false;
        assert!(hub.update_player_display(epoch, 3, view));
        assert!(
            hub.begin_player_display(
                ControlSource::WristMenu,
                (epoch, 3),
                Action::SetUserSourceDisabled {
                    user_id: "usr_known".into(),
                    source: "speaker".into(),
                    disabled: false,
                }
            )
            .is_none()
        );
    }

    #[test]
    fn consent_is_independent_of_pending_capture_and_rejects_stale_or_early_decisions() {
        use super::super::player_audio_ui::{Prompt, View};
        let mut hub = ready();
        hub.begin(
            ControlSource::WristMenu,
            ControlAction::SetCaptureRunning(true),
        )
        .unwrap();
        let epoch = hub.snapshot().owner_epoch;
        let mut view = View {
            notice: Some(Prompt {
                request_id: 7,
                remaining_seconds: 3,
                ..Default::default()
            }),
            progress: None,
        };
        assert!(hub.update_player_audio(epoch, 1, view.clone()));
        assert!(hub.player_audio_decision(7, true).is_none());
        view.notice.as_mut().unwrap().remaining_seconds = 0;
        assert!(hub.update_player_audio(epoch, 2, view.clone()));
        assert!(!hub.update_player_audio(epoch, 1, View::default()));
        assert!(!hub.update_player_audio(epoch + 1, 3, View::default()));
        assert!(hub.player_audio_decision(6, true).is_none());
        assert!(hub.player_audio_decision(7, true).unwrap().accepted);
        assert!(!hub.player_audio_decision(7, false).unwrap().accepted);
        assert!(hub.snapshot().items[3].busy);
        hub.revoke();
        assert!(hub.player_audio().notice.is_none());
        assert!(hub.player_audio_decision(7, true).is_none());
        hub.register(ControlSnapshot::default()).unwrap();
        assert!(!hub.update_player_audio(epoch, 3, view));
    }

    fn ready() -> ControlHub {
        let mut hub = ControlHub::default();
        let mut view = ControlSnapshot::default();
        for item in &mut view.items {
            item.available = true;
        }
        hub.register(view).unwrap();
        hub
    }

    #[test]
    fn photo_gesture_requests_track_their_own_pending_state_and_save_failure() {
        let mut hub = ready();
        let request = hub
            .begin(
                ControlSource::WristMenu,
                ControlAction::SetOcrGestureEnabled(false),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(&request.action).unwrap(),
            serde_json::json!({"set_ocr_gesture_enabled": false})
        );
        let view = hub.snapshot();
        assert!(view.items[4].busy);
        assert!(view.items[..4].iter().all(|item| !item.busy));
        assert!(
            hub.begin(
                ControlSource::WristMenu,
                ControlAction::SetOcrGestureEnabled(true)
            )
            .is_none()
        );
        assert!(hub.finish(&request, Some("Save failed".into())));
        let view = hub.snapshot();
        assert!(!view.items[4].busy);
        assert_eq!(view.items[4].reason.as_deref(), Some("Save failed"));
        assert!(view.items[..4].iter().all(|item| item.reason.is_none()));
    }

    #[test]
    fn hidden_photo_gesture_rejects_actions_updates_version_and_clears_stale_failures() {
        let mut hub = ready();
        let epoch = hub.snapshot().owner_epoch;
        let request = hub
            .begin(
                ControlSource::WristMenu,
                ControlAction::SetOcrGestureEnabled(false),
            )
            .unwrap();
        assert!(hub.finish(&request, Some("Save failed".into())));
        assert_eq!(
            hub.snapshot().items[4].reason.as_deref(),
            Some("Save failed")
        );

        let mut hidden_view = hub.snapshot();
        hidden_view.items[4].reason = None;
        hidden_view.items[4].hidden = true;
        let serialized = serde_json::to_value(&hidden_view).unwrap();
        assert_eq!(serialized["items"][4]["hidden"], serde_json::json!(true));
        assert!(serialized["items"][0].get("hidden").is_none());

        let version_before = hub.ui_version();
        let revision_before = hub.snapshot().revision;
        let updated = hub.update(epoch, hidden_view.clone()).unwrap();
        assert!(updated.items[4].hidden);
        assert_eq!(updated.items[4].reason, None);
        assert_eq!(updated.revision, revision_before + 1);
        assert_ne!(hub.ui_version(), version_before);
        assert!(
            hub.begin(
                ControlSource::WristMenu,
                ControlAction::SetOcrGestureEnabled(false),
            )
            .is_none()
        );

        let mut shown_view = updated;
        shown_view.items[4].hidden = false;
        let restored = hub.update(epoch, shown_view).unwrap();
        assert!(!restored.items[4].hidden);
        assert_eq!(restored.items[4].reason, None);
        assert!(
            hub.begin(
                ControlSource::WristMenu,
                ControlAction::SetOcrGestureEnabled(false),
            )
            .is_some()
        );
    }

    #[test]
    fn owner_reload_rejects_old_requests_and_results() {
        let mut hub = ready();
        let first = hub
            .begin(
                ControlSource::WristMenu,
                ControlAction::SetWristEnabled(true),
            )
            .unwrap();
        let old_epoch = first.owner_epoch;
        assert!(hub.owns_epoch(old_epoch));
        hub.register(ControlSnapshot::default()).unwrap();
        assert_ne!(hub.snapshot().owner_epoch, old_epoch);
        assert!(!hub.owns_epoch(old_epoch));
        assert!(hub.owns_epoch(hub.snapshot().owner_epoch));
        assert!(!hub.finish(&first, None));
        assert!(hub.update(old_epoch, ControlSnapshot::default()).is_err());
    }

    #[test]
    fn one_item_is_busy_until_its_matching_result_and_duplicate_result_is_ignored() {
        let mut hub = ready();
        let request = hub
            .begin(
                ControlSource::Dashboard,
                ControlAction::SetCaptureRunning(true),
            )
            .unwrap();
        assert!(hub.snapshot().items[3].busy);
        assert!(
            hub.begin(
                ControlSource::WristMenu,
                ControlAction::SetCaptureRunning(true)
            )
            .is_none()
        );
        assert!(
            hub.begin(
                ControlSource::WristMenu,
                ControlAction::SetWristEnabled(true)
            )
            .is_some()
        );
        assert!(hub.finish(&request, Some("Failed".into())));
        assert!(!hub.snapshot().items[3].busy);
        assert_eq!(hub.snapshot().items[3].reason.as_deref(), Some("Failed"));
        assert!(!hub.finish(&request, None));
    }

    #[test]
    fn owner_revocation_disables_actions_without_replaying_them() {
        let mut hub = ready();
        let observed_epoch = hub.snapshot().owner_epoch;
        assert!(hub.owns_epoch(observed_epoch));
        hub.revoke();
        assert!(!hub.owns_epoch(observed_epoch));
        assert!(
            hub.begin(ControlSource::WristMenu, ControlAction::SetOscEnabled(true))
                .is_none()
        );
        assert!(
            hub.snapshot()
                .items
                .iter()
                .all(|item| !item.available && !item.busy)
        );
    }

    #[test]
    fn automation_control_tracks_pending_busy_and_error_independently() {
        let mut hub = ready();
        let epoch = hub.snapshot().owner_epoch;
        let mut snap = hub.snapshot();
        snap.automations.push(AutomationControlItem {
            id: "auto_1".into(),
            label: "Switch to JP".into(),
            icon: "globe".into(),
            available: true,
            busy: false,
            reason: None,
            hidden: false,
        });
        hub.update(epoch, snap).unwrap();

        let req = hub
            .begin(
                ControlSource::WristMenu,
                ControlAction::RunAutomation("auto_1".into()),
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(&req.action).unwrap(),
            serde_json::json!({"run_automation": "auto_1"})
        );
        assert!(hub.snapshot().automations[0].busy);
        assert!(
            hub.begin(
                ControlSource::WristMenu,
                ControlAction::RunAutomation("auto_1".into()),
            )
            .is_none()
        );
        assert!(hub.finish(&req, Some("Execution failed".into())));
        let after = hub.snapshot();
        assert!(!after.automations[0].busy);
        assert_eq!(
            after.automations[0].reason.as_deref(),
            Some("Execution failed")
        );
    }
}
