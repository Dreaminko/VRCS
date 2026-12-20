use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use super::{CORE_VERSION, HealthContext};

pub(super) async fn health(State(state): State<HealthContext>) -> Json<Value> {
    Json(health_snapshot(&state).await)
}

pub(crate) async fn health_snapshot(state: &HealthContext) -> Value {
    let (config_schema, microphone_enabled, managed_qwen) = {
        let config = state.config.config.read().expect("config lock");
        (
            config.schema_version,
            config.audio.microphone.mode != "disabled",
            config.asr.backend == crate::config::QWEN_MANAGED_BACKEND,
        )
    };
    let vad_backend = state.capture.vad_runtime.backend();
    let vad_model_version = state.capture.vad_runtime.model_version();
    let (asr_status, asr_error) = if managed_qwen {
        let snapshot = state.capture.qwen_runtime.snapshot().await;
        (snapshot.status, snapshot.error)
    } else {
        ("not_loaded", None)
    };
    let (speaker_running, audio_device, speaker_error) = (
        state.capture.speaker_pipeline.running(),
        state.capture.speaker_pipeline.device(),
        state.capture.speaker_pipeline.last_error(),
    );
    let capture_requested = state
        .capture
        .capture_requested
        .load(std::sync::atomic::Ordering::SeqCst);
    let network_capture_requested = state
        .capture
        .network_capture_requested
        .load(std::sync::atomic::Ordering::SeqCst);
    let (
        network_running,
        network_capture_running,
        network_capture,
        player_audio,
        vrchat_chatbox,
        network_players,
    ) = {
        let running = state.capture.network_session.running();
        let (net_status, voice, text, players) = state.capture.network_session.health_snapshot();
        let receiving_text = text
            .as_ref()
            .is_some_and(|status| status.phase != "failed" && status.phase != "stopped");
        (
            capture_requested && running && receiving_text,
            running,
            net_status,
            voice,
            text,
            players,
        )
    };
    let (microphone_running, microphone_device, microphone_error) = (
        state.capture.microphone_pipeline.running(),
        state.capture.microphone_pipeline.device(),
        state.capture.microphone_pipeline.last_error(),
    );
    let (microphone_test_running, microphone_test_device) = (
        state.capture.microphone_monitor.running(),
        state.capture.microphone_monitor.device(),
    );
    let last_error = speaker_error.or(microphone_error).or(asr_error);
    let osc = state.integrations.osc.status();
    let osc_inbound = state
        .integrations
        .osc_inbound_status
        .read()
        .expect("OSC inbound status lock")
        .clone();
    let unitext = state.integrations.unitext.status();
    let vrchat_mute_sync = state.integrations.vrchat_mute_sync.status();
    let language_session = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .clone();
    json!({
        "status": "ok",
        "service": "vrcs-core",
        "version": CORE_VERSION,
        "config_schema": config_schema,
        "capture_running": speaker_running || microphone_running || network_running,
        "capture_requested": capture_requested,
        "network_capture_requested": network_capture_requested,
        "network_capture_running": network_capture_running,
        "network_capture": network_capture,
        "microphone_capture_state": if capture_requested && microphone_enabled
            && vrchat_mute_sync.muted == Some(true) {
            "paused_vrchat_muted"
        } else if microphone_running {
            "running"
        } else {
            "stopped"
        },
        "audio_device": audio_device,
        "player_audio": player_audio,
        "network_players": network_players,
        "vrchat_chatbox": vrchat_chatbox,
        "room_context": state.capture.room_context.reader().health(),
        "microphone_device": microphone_device,
        "microphone_test_running": microphone_test_running,
        "microphone_test_device": microphone_test_device,
        "asr_status": asr_status,
        "vad_backend": vad_backend,
        "vad_model_version": vad_model_version,
        "last_error": last_error,
        "osc": osc,
        "osc_inbound": osc_inbound,
        "unitext": unitext,
        "language_session": language_session,
        "vrchat_mute_sync": vrchat_mute_sync,
    })
}
