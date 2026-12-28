#[cfg(any(windows, linux_vr, test))]
use super::control_protocol::{ControlAction, ControlSource};
use super::control_protocol::{ControlHub, ControlRequest, ControlSnapshot};
#[cfg(any(windows, linux_vr, test))]
use super::layout_edit::{EditCommitRequest, LayoutEditSession};
use super::placement::Placement;
use super::player_audio_ui;
use super::player_display;

/// Unified main-window control bridge coordinator owning `owner_epoch`, active
/// state, and all six sub-channels (quick controls, automations, player
/// display, player audio, placement, and layout editing) behind a single lock.
#[derive(Default)]
pub struct BridgeCoordinator {
    controls: ControlHub,
    placement: Placement,
    #[cfg(any(windows, linux_vr, test))]
    layout_edit: LayoutEditSession,
}

impl BridgeCoordinator {
    pub fn ready(&mut self, view: ControlSnapshot) -> Result<ControlSnapshot, String> {
        let snapshot = self.controls.register(view)?;
        self.placement.cancel();
        #[cfg(any(windows, linux_vr, test))]
        self.layout_edit.cancel();
        Ok(snapshot)
    }

    pub fn release(&mut self, epoch: u32) -> bool {
        if !self.owns_epoch(epoch) {
            return false;
        }
        self.revoke();
        true
    }

    pub fn revoke(&mut self) {
        self.controls.revoke();
        self.placement.cancel();
        #[cfg(any(windows, linux_vr, test))]
        self.layout_edit.cancel();
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn active(&self) -> bool {
        self.controls.active()
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn owner_epoch(&self) -> u32 {
        self.controls.snapshot().owner_epoch
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn active_owner_epoch(&self) -> u32 {
        if self.active() { self.owner_epoch() } else { 0 }
    }

    pub fn owns_epoch(&self, epoch: u32) -> bool {
        self.controls.owns_epoch(epoch)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn ui_version(&self) -> u64 {
        self.controls.ui_version()
    }

    #[cfg(any(windows, linux_vr))]
    pub fn dark(&self) -> bool {
        self.controls.dark()
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn snapshot(&self) -> ControlSnapshot {
        self.controls.snapshot()
    }

    pub fn set_overlay_effective(&mut self, wrist: bool, headset: bool) {
        self.controls.set_overlay_effective(wrist, headset);
    }

    pub fn update_controls(
        &mut self,
        epoch: u32,
        view: ControlSnapshot,
    ) -> Result<ControlSnapshot, String> {
        self.controls.update(epoch, view)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin_control(
        &mut self,
        source: ControlSource,
        action: ControlAction,
    ) -> Option<ControlRequest> {
        self.controls.begin(source, action)
    }

    pub fn finish_control(&mut self, request: &ControlRequest, error: Option<String>) -> bool {
        self.controls.finish(request, error)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_display(&self) -> &player_display::View {
        self.controls.player_display()
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_display_revision(&self) -> u32 {
        self.controls.player_display_revision()
    }

    pub fn update_player_display(
        &mut self,
        epoch: u32,
        revision: u32,
        view: player_display::View,
    ) -> bool {
        self.controls.update_player_display(epoch, revision, view)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin_player_display(
        &mut self,
        source: ControlSource,
        expected: (u32, u32),
        action: player_display::Action,
    ) -> Option<player_display::Request> {
        self.controls.begin_player_display(source, expected, action)
    }

    pub fn finish_player_display(
        &mut self,
        request: &player_display::Request,
        error: Option<String>,
    ) -> bool {
        self.controls.finish_player_display(request, error)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_audio(&self) -> &player_audio_ui::View {
        self.controls.player_audio()
    }

    pub fn update_player_audio(
        &mut self,
        epoch: u32,
        revision: u32,
        view: player_audio_ui::View,
    ) -> bool {
        self.controls.update_player_audio(epoch, revision, view)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn player_audio_decision(
        &self,
        request_id: u32,
        accepted: bool,
    ) -> Option<player_audio_ui::Decision> {
        self.controls.player_audio_decision(request_id, accepted)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn placement(&self) -> &Placement {
        &self.placement
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn placement_mut(&mut self) -> &mut Placement {
        &mut self.placement
    }

    pub fn resolve_placement(&mut self, epoch: u32, id: u64, error: Option<String>) -> bool {
        if !self.owns_epoch(epoch) {
            return false;
        }
        self.placement.resolve(id, error.is_none(), error)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn layout_edit(&self) -> &LayoutEditSession {
        &self.layout_edit
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn layout_edit_mut(&mut self) -> &mut LayoutEditSession {
        &mut self.layout_edit
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin_layout_edit_commit(&mut self) -> Result<Option<EditCommitRequest>, String> {
        let owner_epoch = self.active_owner_epoch();
        self.layout_edit.begin_commit(owner_epoch)
    }

    pub fn resolve_layout_edit(&mut self, epoch: u32, id: u64, error: Option<String>) -> bool {
        if !self.owns_epoch(epoch) {
            return false;
        }
        #[cfg(any(windows, linux_vr, test))]
        {
            self.layout_edit.resolve_commit(id, error)
        }
        #[cfg(not(any(windows, linux_vr, test)))]
        {
            let _ = (id, error);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use vrcs_core::VrOverlayConfig;

    use super::*;
    use crate::vr_overlay::control_protocol::AutomationControlItem;
    use crate::vr_overlay::layout_edit::EditPhase;
    use crate::vr_overlay::placement::Mode;
    use crate::vr_overlay::player_audio_ui::{Prompt as AudioPrompt, View as AudioView};
    use crate::vr_overlay::player_display::{Action as DisplayAction, View as DisplayView};
    use crate::vr_overlay::transform::matrix;

    struct ActivePending {
        epoch: u32,
        quick: ControlRequest,
        auto: ControlRequest,
        display: player_display::Request,
        placement_id: u64,
        layout_commit_id: u64,
    }

    fn seed_all_six_channels(bridge: &mut BridgeCoordinator) -> ActivePending {
        let mut snap = ControlSnapshot::default();
        for item in &mut snap.items {
            item.available = true;
        }
        snap.automations.push(AutomationControlItem {
            id: "auto_1".into(),
            label: "Run macro".into(),
            icon: "zap".into(),
            available: true,
            busy: false,
            reason: None,
            hidden: false,
        });
        let registered = bridge.ready(snap).unwrap();
        let epoch = registered.owner_epoch;

        // 1. Quick control pending
        let quick = bridge
            .begin_control(ControlSource::WristMenu, ControlAction::SetOscEnabled(true))
            .unwrap();
        assert!(bridge.snapshot().items[2].busy);

        // 2. Automation pending
        let auto = bridge
            .begin_control(
                ControlSource::WristMenu,
                ControlAction::RunAutomation("auto_1".into()),
            )
            .unwrap();
        assert!(bridge.snapshot().automations[0].busy);

        // 3. Player display pending
        assert!(bridge.update_player_display(
            epoch,
            1,
            DisplayView {
                available: true,
                ..Default::default()
            }
        ));
        let display = bridge
            .begin_player_display(
                ControlSource::WristMenu,
                (epoch, 1),
                DisplayAction::ShowAllTracks(()),
            )
            .unwrap();
        assert!(bridge.player_display().busy);

        // 4. Player audio active notice
        assert!(bridge.update_player_audio(
            epoch,
            1,
            AudioView {
                notice: Some(AudioPrompt {
                    request_id: 42,
                    remaining_seconds: 0,
                    ..Default::default()
                }),
                progress: None,
            }
        ));
        assert!(bridge.player_audio_decision(42, true).is_some());

        // 5. Placement pending
        let pose = matrix(0.0, 0.0, 0.0, [0.0, 1.5, -1.0]);
        let placement_req = bridge
            .placement_mut()
            .set_mode(Mode::World, Some(pose))
            .unwrap();
        assert!(bridge.placement().busy());

        // 6. Layout edit commit pending
        let cfg = VrOverlayConfig {
            enabled: true,
            ..Default::default()
        };
        bridge.layout_edit_mut().enter(&cfg, false, None);
        bridge
            .layout_edit_mut()
            .draft
            .as_mut()
            .unwrap()
            .headset
            .width_m = 1.65;
        let layout_req = bridge.begin_layout_edit_commit().unwrap().unwrap();
        assert_eq!(layout_req.owner_epoch, epoch);
        assert!(bridge.layout_edit().is_saving());

        ActivePending {
            epoch,
            quick,
            auto,
            display,
            placement_id: placement_req.id,
            layout_commit_id: layout_req.id,
        }
    }

    fn assert_all_six_channels_cancelled(bridge: &mut BridgeCoordinator, pending: &ActivePending) {
        assert!(!bridge.snapshot().items[2].busy);
        assert!(
            bridge
                .snapshot()
                .automations
                .first()
                .is_none_or(|item| !item.busy)
        );
        assert!(!bridge.player_display().busy);
        assert!(bridge.player_audio().notice.is_none());
        assert!(bridge.player_audio_decision(42, true).is_none());
        assert!(!bridge.placement().busy());
        assert!(!bridge.layout_edit().is_saving());
        assert_eq!(bridge.layout_edit().phase, EditPhase::Inactive);

        // Previously issued results are rejected after cancellation.
        assert!(!bridge.finish_control(&pending.quick, None));
        assert!(!bridge.finish_control(&pending.auto, None));
        assert!(!bridge.finish_player_display(&pending.display, None));
        assert!(!bridge.resolve_placement(pending.epoch, pending.placement_id, None));
        assert!(!bridge.resolve_layout_edit(pending.epoch, pending.layout_commit_id, None));
    }

    #[test]
    fn ready_cancels_all_six_sub_channels_atomically() {
        let mut bridge = BridgeCoordinator::default();
        let pending = seed_all_six_channels(&mut bridge);

        let next = bridge.ready(ControlSnapshot::default()).unwrap();
        assert_eq!(next.owner_epoch, pending.epoch + 1);
        assert!(bridge.active());
        assert_all_six_channels_cancelled(&mut bridge, &pending);
    }

    #[test]
    fn release_cancels_all_six_sub_channels_including_layout_edit() {
        let mut bridge = BridgeCoordinator::default();
        let pending = seed_all_six_channels(&mut bridge);

        // Stale release is ignored without mutating active state.
        assert!(!bridge.release(pending.epoch + 99));
        assert!(bridge.active());
        assert!(bridge.placement().busy());
        assert!(bridge.layout_edit().is_saving());

        assert!(bridge.release(pending.epoch));
        assert!(!bridge.active());
        assert_all_six_channels_cancelled(&mut bridge, &pending);
    }

    #[test]
    fn revoke_cancels_all_six_sub_channels_atomically() {
        let mut bridge = BridgeCoordinator::default();
        let pending = seed_all_six_channels(&mut bridge);

        bridge.revoke();
        assert!(!bridge.active());
        assert_all_six_channels_cancelled(&mut bridge, &pending);
    }

    #[test]
    fn stale_owner_epoch_and_mismatched_ids_are_rejected_without_mutating_state() {
        let mut bridge = BridgeCoordinator::default();
        let pending = seed_all_six_channels(&mut bridge);
        let stale_epoch = pending.epoch + 1;

        assert!(
            bridge
                .update_controls(stale_epoch, ControlSnapshot::default())
                .is_err()
        );
        assert!(!bridge.update_player_audio(stale_epoch, 2, AudioView::default()));
        assert!(!bridge.update_player_display(stale_epoch, 2, DisplayView::default()));

        let mut stale_quick = pending.quick.clone();
        stale_quick.owner_epoch = stale_epoch;
        assert!(!bridge.finish_control(&stale_quick, Some("stale".into())));

        let mut wrong_id_quick = pending.quick.clone();
        wrong_id_quick.request_id += 100;
        assert!(!bridge.finish_control(&wrong_id_quick, Some("wrong".into())));

        let mut stale_display = pending.display.clone();
        stale_display.owner_epoch = stale_epoch;
        assert!(!bridge.finish_player_display(&stale_display, Some("stale".into())));

        assert!(!bridge.resolve_placement(stale_epoch, pending.placement_id, Some("stale".into())));
        assert!(!bridge.resolve_placement(
            pending.epoch,
            pending.placement_id + 1,
            Some("wrong".into())
        ));
        assert!(!bridge.resolve_layout_edit(
            stale_epoch,
            pending.layout_commit_id,
            Some("stale".into())
        ));
        assert!(!bridge.resolve_layout_edit(
            pending.epoch,
            pending.layout_commit_id + 1,
            Some("wrong".into())
        ));

        // Active pending state and errors remain untouched.
        assert!(bridge.active());
        assert!(bridge.snapshot().items[2].busy);
        assert_eq!(bridge.snapshot().items[2].reason, None);
        assert!(bridge.player_display().busy);
        assert_eq!(bridge.player_display().error, None);
        assert!(bridge.placement().busy());
        assert_eq!(bridge.placement().error(), None);
        assert!(bridge.layout_edit().is_saving());
        assert_eq!(bridge.layout_edit().error(), None);

        // Matching epoch and IDs still resolve cleanly.
        assert!(bridge.finish_control(&pending.quick, None));
        assert!(bridge.finish_control(&pending.auto, None));
        assert!(bridge.finish_player_display(&pending.display, None));
        assert!(bridge.resolve_placement(pending.epoch, pending.placement_id, None));
        assert!(bridge.resolve_layout_edit(pending.epoch, pending.layout_commit_id, None));
    }

    #[test]
    fn player_audio_decision_requires_active_epoch_and_zero_cooldown() {
        let mut bridge = BridgeCoordinator::default();
        let epoch = bridge
            .ready(ControlSnapshot::default())
            .unwrap()
            .owner_epoch;

        assert!(bridge.update_player_audio(
            epoch,
            1,
            AudioView {
                notice: Some(AudioPrompt {
                    request_id: 9,
                    remaining_seconds: 2,
                    ..Default::default()
                }),
                progress: None,
            }
        ));
        assert!(bridge.player_audio_decision(9, true).is_none());
        assert!(bridge.player_audio_decision(9, false).is_none());

        assert!(bridge.update_player_audio(
            epoch,
            2,
            AudioView {
                notice: Some(AudioPrompt {
                    request_id: 9,
                    remaining_seconds: 0,
                    ..Default::default()
                }),
                progress: None,
            }
        ));
        assert!(bridge.player_audio_decision(8, true).is_none());
        let accepted = bridge.player_audio_decision(9, true).unwrap();
        assert_eq!(accepted.owner_epoch, epoch);
        assert_eq!(accepted.request_id, 9);
        assert!(accepted.accepted);

        bridge.revoke();
        assert!(bridge.player_audio_decision(9, true).is_none());
    }
}
