use std::time::{Duration, Instant};

use super::probe::{
    ConnectFailureKind, classify_connect_error, evaluate_probe, is_openxr_session_end,
    reconnect_backoff,
};
use super::{BusinessClock, ResourceState, SURFACE_FRAME_INTERVAL, SampleKind, VrOverlayStatus};
use crate::vr_overlay::backend::{BackendKind, OpenXrProbe};

#[test]
fn business_clock_stays_at_twenty_hz_during_fast_interaction() {
    let now = Instant::now();
    let mut clock = BusinessClock(now);
    let updates = (0..60)
        .filter(|tick| clock.due(now + SURFACE_FRAME_INTERVAL * *tick))
        .count();
    assert_eq!(updates, 20);
    let resumed = now + Duration::from_secs(5);
    assert!(clock.due(resumed));
    assert!(!clock.due(resumed));
    assert!(!clock.due(resumed + Duration::from_millis(49)));
    assert!(clock.due(resumed + Duration::from_millis(50)));
}

#[test]
fn vision_draft_normalizes_whitespace_and_uses_localized_listening_label() {
    assert_eq!(
        crate::vr_overlay::gpu_ui::views::passive::normalize_vision_draft("  hello\n  world\t "),
        "hello world"
    );
    assert_eq!(
        crate::vr_overlay::gpu_ui::views::passive::normalize_vision_draft("  \n\t "),
        ""
    );
    #[cfg(windows)]
    {
        let vision = crate::vr_overlay::vision_runtime::VisionRuntime::new();
        assert!(!vision.listening_label().is_empty());
        assert_ne!(vision.listening_label(), "listening");
    }
}

#[test]
fn sample_kind_rejects_unknown_values() {
    assert_eq!(SampleKind::parse("headset").unwrap(), SampleKind::Headset);
    assert!(SampleKind::parse("dashboard").is_err());
}

#[test]
fn initial_status_has_stable_disabled_resources() {
    let status = VrOverlayStatus::initial();
    assert!(!status.runtime_installed);
    assert_eq!(status.headset.state, ResourceState::Disabled);
    assert!(!status.wrist.sample_visible);
}

#[test]
fn explicit_openxr_waits_without_reconnecting_when_no_vr_runtime_or_hmd_exists() {
    let missing_loader = evaluate_probe(
        "openxr",
        None,
        || OpenXrProbe {
            runtime_installed: false,
            hmd_present: false,
            detail: Some("vr.openxr_loader_unavailable".into()),
        },
        || unreachable!("openxr must not probe openvr"),
        |_| unreachable!(),
        |_| unreachable!(),
        || unreachable!(),
    );
    assert!(!missing_loader.ready_to_connect);
    assert_eq!(missing_loader.selected_backend, Some(BackendKind::OpenXr));
    assert_eq!(missing_loader.incompatibility_detail, None);

    let missing_hmd = evaluate_probe(
        "openxr",
        None,
        || OpenXrProbe {
            runtime_installed: true,
            hmd_present: false,
            detail: None,
        },
        || unreachable!(),
        |_| unreachable!(),
        |_| unreachable!(),
        || unreachable!(),
    );
    assert!(!missing_hmd.ready_to_connect);
    assert!(missing_hmd.runtime_installed);
    assert!(!missing_hmd.hmd_present);
    assert_eq!(missing_hmd.incompatibility_detail, None);

    let unsupported_platform = evaluate_probe(
        "openxr",
        None,
        || OpenXrProbe {
            runtime_installed: false,
            hmd_present: false,
            detail: Some("vr.openxr_backend_unavailable".into()),
        },
        || unreachable!(),
        |_| unreachable!(),
        |_| unreachable!(),
        || unreachable!(),
    );
    assert!(!unsupported_platform.ready_to_connect);
    assert_eq!(
        unsupported_platform.incompatibility_detail.as_deref(),
        Some("vr.openxr_backend_unavailable")
    );
}

#[test]
fn openvr_and_auto_wait_without_probing_hmd_when_no_server_is_running() {
    let mut hmd_probed = false;
    let openvr_idle = evaluate_probe(
        "openvr",
        None,
        || unreachable!(),
        || true,
        |explicit| {
            assert!(explicit);
            None
        },
        |pid| pid.is_some(),
        || {
            hmd_probed = true;
            true
        },
    );
    assert!(!hmd_probed);
    assert!(!openvr_idle.ready_to_connect);
    assert!(openvr_idle.runtime_installed);
    assert!(!openvr_idle.hmd_present);

    let auto_idle = evaluate_probe(
        "auto",
        None,
        || OpenXrProbe {
            runtime_installed: false,
            hmd_present: false,
            detail: Some("vr.openxr_loader_unavailable".into()),
        },
        || true,
        |explicit| {
            assert!(!explicit);
            None
        },
        |pid| pid.is_some(),
        || {
            hmd_probed = true;
            true
        },
    );
    assert!(!hmd_probed);
    assert!(!auto_idle.ready_to_connect);
    assert!(!auto_idle.hmd_present);
    assert_eq!(auto_idle.selected_backend, Some(BackendKind::OpenVr));
}

#[test]
fn auto_prefers_openxr_when_ready_and_uses_non_explicit_openvr_gate_otherwise() {
    let xr_ready = evaluate_probe(
        "auto",
        None,
        || OpenXrProbe {
            runtime_installed: true,
            hmd_present: true,
            detail: None,
        },
        || unreachable!("auto must not touch openvr when openxr is ready"),
        |_| unreachable!(),
        |_| unreachable!(),
        || unreachable!(),
    );
    assert!(xr_ready.ready_to_connect);
    assert_eq!(xr_ready.selected_backend, Some(BackendKind::OpenXr));

    let ovr_ready = evaluate_probe(
        "auto",
        None,
        || OpenXrProbe {
            runtime_installed: true,
            hmd_present: false,
            detail: None,
        },
        || true,
        |explicit| {
            assert!(!explicit);
            Some(1234)
        },
        |pid| pid == Some(1234),
        || true,
    );
    assert!(ovr_ready.ready_to_connect);
    assert_eq!(ovr_ready.selected_backend, Some(BackendKind::OpenVr));
    assert_eq!(ovr_ready.openvr_pid, Some(1234));
}

#[test]
fn incompatible_openvr_server_is_suppressed_until_pid_changes() {
    let mut hmd_probed = false;
    let same_pid = evaluate_probe(
        "openvr",
        Some((
            42,
            "OpenVR initialization failed: Init_InvalidApplicationType",
        )),
        || unreachable!(),
        || true,
        |_| Some(42),
        |_| unreachable!(),
        || {
            hmd_probed = true;
            true
        },
    );
    assert!(!hmd_probed);
    assert!(!same_pid.ready_to_connect);
    assert!(!same_pid.clear_incompatible_openvr);
    assert_eq!(
        same_pid.incompatibility_detail.as_deref(),
        Some("OpenVR initialization failed: Init_InvalidApplicationType")
    );

    let restarted_pid = evaluate_probe(
        "openvr",
        Some((
            42,
            "OpenVR initialization failed: Init_InvalidApplicationType",
        )),
        || unreachable!(),
        || true,
        |_| Some(43),
        |pid| pid == Some(43),
        || true,
    );
    assert!(restarted_pid.ready_to_connect);
    assert!(restarted_pid.clear_incompatible_openvr);
    assert_eq!(restarted_pid.incompatibility_detail, None);
}

#[test]
fn connect_error_classification_and_backoff_are_bounded() {
    assert_eq!(
        classify_connect_error("vr.openxr_headset_unavailable"),
        ConnectFailureKind::MissingRuntime
    );
    assert_eq!(
        classify_connect_error("OpenXR runtime unavailable: ERROR_RUNTIME_FAILURE"),
        ConnectFailureKind::MissingRuntime
    );
    assert_eq!(
        classify_connect_error("OpenVR initialization failed: Init_HmdNotFoundPresenceFailed"),
        ConnectFailureKind::MissingRuntime
    );
    assert_eq!(
        classify_connect_error("OpenVR initialization failed: Init_NoServerForBackgroundApp"),
        ConnectFailureKind::MissingRuntime
    );
    assert_eq!(
        classify_connect_error("OpenVR initialization failed: Init_InvalidApplicationType"),
        ConnectFailureKind::Incompatible
    );
    assert_eq!(
        classify_connect_error("vr.openxr_overlay_unsupported"),
        ConnectFailureKind::Incompatible
    );
    assert_eq!(
        classify_connect_error("OpenVR overlay interface failed: unknown"),
        ConnectFailureKind::Transient
    );
    assert!(is_openxr_session_end("vr.openxr_session_ended"));
    assert!(is_openxr_session_end(
        "Frame wait failed: ERROR_SESSION_LOST"
    ));
    assert!(!is_openxr_session_end(
        "Frame wait failed: ERROR_RUNTIME_FAILURE"
    ));

    assert_eq!(reconnect_backoff(1), Duration::from_secs(2));
    assert_eq!(reconnect_backoff(2), Duration::from_secs(4));
    assert_eq!(reconnect_backoff(3), Duration::from_secs(8));
    assert_eq!(reconnect_backoff(4), Duration::from_secs(16));
    assert_eq!(reconnect_backoff(5), Duration::from_secs(30));
    assert_eq!(reconnect_backoff(99), Duration::from_secs(30));
}

#[cfg(any(windows, linux_vr))]
#[test]
fn custom_font_slot_updates_revision_only_on_change() {
    use std::sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    };

    let slot = Mutex::new(None);
    let revision = AtomicU64::new(0);

    // Setting None when already None should not bump revision.
    assert!(!super::update_custom_font_slot(&slot, &revision, None));
    assert_eq!(revision.load(Ordering::Acquire), 0);

    // Setting a font bumps revision and stores the value.
    assert!(super::update_custom_font_slot(
        &slot,
        &revision,
        Some("/tmp/custom.ttf".into()),
    ));
    assert_eq!(revision.load(Ordering::Acquire), 1);
    assert_eq!(
        *super::lock_unpoisoned(&slot),
        Some("/tmp/custom.ttf".into())
    );

    // Setting the same font again is a no-op.
    assert!(!super::update_custom_font_slot(
        &slot,
        &revision,
        Some("/tmp/custom.ttf".into()),
    ));
    assert_eq!(revision.load(Ordering::Acquire), 1);

    // Clearing the font bumps revision again.
    assert!(super::update_custom_font_slot(&slot, &revision, None));
    assert_eq!(revision.load(Ordering::Acquire), 2);
    assert_eq!(*super::lock_unpoisoned(&slot), None);
}
