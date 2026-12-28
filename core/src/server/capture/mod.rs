use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::app_ops::capture::{self as ops, CaptureStartOutcome};
use crate::audio;
use crate::config::AppConfig;
use crate::error::AppError;

use super::{ApiResult, AppState, api_domain_error, api_error, map_app_op_error};

pub(crate) use ops::{CaptureReloadPlan, stop_pipelines, uses_asr_profile};

pub(crate) fn platform_error(code: &'static str) -> (StatusCode, Json<Value>) {
    map_app_op_error(ops::platform_error(code))
}

#[cfg(test)]
fn validate_platform_capture(config: &AppConfig) -> ApiResult<()> {
    ops::lifecycle::validate_platform_capture(config).map_err(map_app_op_error)
}

pub(crate) async fn validate_capture_config(
    state: &Arc<AppState>,
    config: &AppConfig,
) -> ApiResult<()> {
    ops::validate_capture_config(state, config)
        .await
        .map_err(map_app_op_error)
}

pub(crate) async fn start_pipelines(
    state: &Arc<AppState>,
    config: &AppConfig,
    plan: CaptureReloadPlan,
) -> ApiResult<()> {
    ops::start_pipelines(state, config, plan)
        .await
        .map_err(map_app_op_error)
}

pub(super) async fn audio_devices() -> ApiResult<Json<Value>> {
    let devices = tokio::task::spawn_blocking(audio::list_devices)
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "audio.device_task_failed",
                format!("Audio device enumeration task failed: {error}"),
            )
        })?
        .map_err(|error| {
            let code = error.code();
            api_domain_error(AppError::Unavailable(error.to_string()), code)
        })?;
    Ok(Json(json!(devices)))
}

pub(super) async fn microphone_test_start(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Value>> {
    let device = ops::start_microphone_test(&state)
        .await
        .map_err(map_app_op_error)?;
    Ok(Json(json!({ "running": true, "device": device })))
}

pub(super) async fn microphone_test_stop(State(state): State<Arc<AppState>>) -> Json<Value> {
    ops::stop_microphone_test(&state).await;
    Json(json!({ "running": false }))
}

pub(super) async fn network_capture_start(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Value>> {
    ops::start_network_capture(&state)
        .await
        .map_err(map_app_op_error)?;
    Ok(Json(json!({
        "running": true,
        "network_capture_requested": true,
    })))
}

pub(super) async fn network_capture_stop(State(state): State<Arc<AppState>>) -> Json<Value> {
    let capture_requested = ops::stop_network_capture(&state).await;
    Json(json!({
        "running": false,
        "network_capture_requested": false,
        "capture_requested": capture_requested,
    }))
}

pub(super) async fn capture_start(
    State(state): State<Arc<AppState>>,
    input: Option<Json<crate::language_session::CaptureStartInput>>,
) -> ApiResult<Json<Value>> {
    let input = input.map(|Json(input)| input).unwrap_or_default();
    let CaptureStartOutcome {
        device,
        microphone_device,
    } = ops::start_capture(&state, input)
        .await
        .map_err(map_app_op_error)?;
    Ok(Json(json!({
        "running": true,
        "device": device,
        "microphone_device": microphone_device,
    })))
}

pub(super) async fn capture_stop(State(state): State<Arc<AppState>>) -> Json<Value> {
    ops::stop_capture(&state).await;
    Json(json!({ "running": false }))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use serde_json::json;

    use super::{CaptureReloadPlan, map_app_op_error};
    use crate::app_ops::AppOpError;
    use crate::app_ops::capture::lifecycle::{isolate_audio_failure, validate_capture_sources};
    use crate::app_ops::capture::plan::effective_asr_config;
    use crate::config::{AppConfig, GlossarySource};
    use crate::providers::{
        CAPABILITY_SPEECH_TO_TEXT, SERVICE_GROQ_TRANSCRIPTION, SERVICE_QWEN_REALTIME,
    };

    #[test]
    fn map_app_op_error_preserves_capture_http_statuses_and_json_contract() {
        let cases = [
            (
                AppOpError::conflict(
                    "capture.already_running",
                    "Transcription is already running",
                ),
                StatusCode::CONFLICT,
                "capture.already_running",
                "Transcription is already running",
            ),
            (
                AppOpError::unprocessable(
                    "capture.no_audio_sources",
                    "At least one capture source must be enabled",
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
                "capture.no_audio_sources",
                "At least one capture source must be enabled",
            ),
            (
                AppOpError::unavailable("audio.fixture_failed", "Audio device unavailable"),
                StatusCode::SERVICE_UNAVAILABLE,
                "audio.fixture_failed",
                "Audio device unavailable",
            ),
            (
                AppOpError::internal("credentials.read_failed", "task panicked"),
                StatusCode::INTERNAL_SERVER_ERROR,
                "credentials.read_failed",
                "task panicked",
            ),
        ];

        for (error, expected_status, expected_code, expected_detail) in cases {
            let (status, axum::Json(body)) = map_app_op_error(error);
            assert_eq!(status, expected_status);
            assert_eq!(
                body,
                json!({
                    "code": expected_code,
                    "params": {},
                    "detail": expected_detail,
                })
            );
        }
    }

    #[test]
    fn audio_start_failures_preserve_text_and_record_each_error_without_hiding_success() {
        let failure =
            || AppOpError::unavailable("audio.fixture_failed", "Audio device unavailable");
        let mut errors = Vec::new();
        let speaker =
            isolate_audio_failure::<u8>(Err(failure()), true, |_, error| errors.push(error));
        let microphone =
            isolate_audio_failure::<u8>(Err(failure()), true, |_, error| errors.push(error));
        assert_eq!((speaker.unwrap(), microphone.unwrap()), (None, None));
        assert_eq!(
            errors,
            ["Audio device unavailable", "Audio device unavailable"]
        );
        assert_eq!(
            isolate_audio_failure(Ok(Some(7)), true, |_, _| panic!(
                "successful audio must not record an error"
            ))
            .unwrap(),
            Some(7)
        );
        assert!(isolate_audio_failure::<u8>(Err(failure()), false, |_, _| {}).is_err());
    }

    #[test]
    fn network_capture_master_reloads_only_affected_consumers() {
        for enabled in [false, true] {
            for mode in ["vrchat_players", "system", "vrchat", "disabled"] {
                for chatbox in [false, true] {
                    let mut current = crate::config::AppConfig::default();
                    current.audio.output.player_audio.enabled = enabled;
                    current.audio.output.mode = mode.into();
                    current.audio.microphone.mode = "device".into();
                    current.audio.microphone.device_id = Some(7);
                    current.vrchat_chatbox.enabled = chatbox;
                    let mut next = current.clone();
                    next.audio.output.player_audio.enabled = !enabled;
                    let session = crate::language_session::ActiveLanguageSession::Global;
                    let plan = CaptureReloadPlan::between(
                        &session.apply_to(&current),
                        &session.apply_to(&next),
                    );
                    assert_eq!(
                        plan,
                        CaptureReloadPlan {
                            speaker: mode == "vrchat_players",
                            chatbox,
                            ..CaptureReloadPlan::default()
                        },
                        "enabled={enabled}, mode={mode}, chatbox={chatbox}"
                    );
                }
            }
        }
    }

    #[test]
    fn network_capture_master_rejects_stale_sources_when_disabled() {
        let mut config = crate::config::AppConfig::default();
        config.audio.output.mode = "vrchat_players".into();
        config.vrchat_chatbox.enabled = true;
        let session = crate::language_session::ActiveLanguageSession::Global;
        let effective = session.apply_to(&config);
        let error = validate_capture_sources(&effective).unwrap_err();
        assert_eq!(error.code, "capture.no_audio_sources");
        config.audio.output.player_audio.enabled = true;
        assert!(validate_capture_sources(&session.apply_to(&config)).unwrap());
        config.audio.output.mode = "disabled".into();
        assert!(!validate_capture_sources(&session.apply_to(&config)).unwrap());
    }

    #[test]
    fn chatbox_toggle_only_reloads_text_and_pagefile_restarts_shared_network() {
        let mut current = crate::config::AppConfig::default();
        current.audio.output.player_audio.enabled = true;
        current.audio.output.mode = "vrchat_players".into();
        let mut next = current.clone();
        next.vrchat_chatbox.enabled = true;
        let plan = CaptureReloadPlan::between(&current, &next);
        assert!(plan.chatbox);
        assert!(!plan.audio_changed() && !plan.network_restart);
        next.audio.output.player_audio.pagefile_drive = "D:".into();
        let plan = CaptureReloadPlan::between(&current, &next);
        assert!(plan.network_restart && plan.speaker && !plan.microphone);

        current.audio.output.mode = "system".into();
        next = current.clone();
        next.audio.output.player_audio.pagefile_drive = "D:".into();
        let plan = CaptureReloadPlan::between(&current, &next);
        assert!(plan.network_restart && !plan.audio_changed());
    }

    #[test]
    fn pure_text_capture_does_not_require_audio_resources_but_no_sources_is_rejected() {
        let mut config = crate::config::AppConfig::default();
        config.audio.output.player_audio.enabled = true;
        config.audio.output.mode = "disabled".into();
        config.audio.microphone.mode = "disabled".into();
        config.vrchat_chatbox.enabled = true;
        config.audio.sample_rate = 48_000;
        config.asr.managed_qwen.package_id.clear();
        assert!(!validate_capture_sources(&config).unwrap());
        config.vrchat_chatbox.enabled = false;
        assert!(validate_capture_sources(&config).is_err());
        config.audio.output.mode = "system".into();
        assert!(validate_capture_sources(&config).is_err());
        config.audio.sample_rate = 16_000;
        assert!(validate_capture_sources(&config).unwrap());
    }

    #[test]
    fn track_selection_changes_do_not_restart_capture_or_other_players() {
        let mut current = crate::config::AppConfig::default();
        current.audio.output.player_audio.enabled = true;
        current.audio.output.mode = "vrchat_players".into();
        let mut next = current.clone();
        let user = "usr_00000000-0000-4000-8000-000000000007";
        next.audio.output.player_audio.max_visible_players = 8;
        next.audio.output.player_audio.proximity.enabled = true;
        next.audio.output.player_audio.proximity.radius_m = 20.0;
        next.audio
            .output
            .player_audio
            .selected_user_names
            .insert(user.into(), "Saved player".into());
        next.audio.output.player_audio.source_mode = "everyone".into();
        next.audio
            .output
            .player_audio
            .source_overrides
            .insert(user.into(), Default::default());
        assert!(CaptureReloadPlan::between(&current, &next).is_empty());
        next.audio.output.player_audio.pagefile_drive = "D:".into();
        assert!(!CaptureReloadPlan::between(&current, &next).is_empty());
    }

    #[test]
    fn vrcx_asr_context_toggle_reloads_both_pipelines() {
        let mut current = crate::config::AppConfig::default();
        current.asr.backend = crate::providers::SERVICE_QWEN_REALTIME.into();
        current.vrcx.enabled = true;
        for enabled in [false, true] {
            current.vrcx.include_in_asr_context = enabled;
            let mut next = current.clone();
            next.vrcx.include_in_asr_context = !enabled;
            assert_eq!(
                CaptureReloadPlan::between(&current, &next),
                CaptureReloadPlan::audio()
            );
        }
    }

    #[test]
    fn disabled_vrcx_context_changes_do_not_reload_capture() {
        let mut current = crate::config::AppConfig::default();
        current.vrcx.enabled = false;
        let mut next = current.clone();
        next.vrcx.include_in_asr_context = !current.vrcx.include_in_asr_context;
        assert!(CaptureReloadPlan::between(&current, &next).is_empty());

        current.vrcx.enabled = true;
        next = current.clone();
        next.vrcx.include_in_llm_context = !current.vrcx.include_in_llm_context;
        assert!(CaptureReloadPlan::between(&current, &next).is_empty());
    }

    #[test]
    fn glossary_changes_do_not_trigger_hard_pipeline_restarts() {
        for service in [
            crate::providers::SERVICE_QWEN_LIVE_TRANSLATE,
            crate::providers::SERVICE_QWEN_REALTIME,
            crate::providers::SERVICE_OPENAI_REALTIME,
        ] {
            let mut current = AppConfig::default();
            current.asr.backend = service.into();
            let mut candidate = current.clone();
            candidate.glossary.sources.push(GlossarySource::Local {
                id: "local".into(),
                name: "Local".into(),
                enabled: true,
            });
            assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());

            candidate.glossary.asr_enabled = !candidate.glossary.asr_enabled;
            candidate.glossary.llm_enabled = !candidate.glossary.llm_enabled;
            assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
        }
    }

    #[test]
    fn live_translation_restarts_only_the_changed_audio_target() {
        for service in [
            crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE,
            crate::providers::SERVICE_OPENAI_REALTIME_TRANSLATE,
            crate::providers::SERVICE_QWEN_LIVE_TRANSLATE,
        ] {
            let mut current = crate::config::AppConfig::default();
            current.asr.backend = service.into();
            let mut next = current.clone();
            next.translation.speaker_targets[0].target_language = "ja".into();
            let plan = CaptureReloadPlan::between(&current, &next);
            assert!(plan.speaker);
            assert!(!plan.microphone);
            next = current.clone();
            next.translation.speaker_targets[0].model = "another-text-model".into();
            assert!(CaptureReloadPlan::between(&current, &next).is_empty());
            next = current.clone();
            next.asr.service_settings.get_mut(service).unwrap().model = "changed-model".into();
            let plan = CaptureReloadPlan::between(&current, &next);
            assert!(plan.speaker && plan.microphone);
        }
    }

    #[test]
    fn translation_changes_use_the_shared_runtime_snapshot() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.translation.speaker_targets[0].target_language = "ja".into();

        assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
    }

    #[test]
    fn inactive_asr_settings_do_not_reload_capture() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.asr.managed_qwen.device = "cpu".into();
        candidate.asr.active_profile_id = Some("unused-profile".into());
        candidate
            .asr
            .service_settings
            .get_mut(SERVICE_GROQ_TRANSCRIPTION)
            .unwrap()
            .context = "inactive".into();

        assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
    }

    #[test]
    fn active_profile_name_changes_do_not_reload_capture() {
        let mut current = AppConfig::default();
        current.asr.backend = SERVICE_QWEN_REALTIME.into();
        current.asr.active_profile_id = Some("profile-1".into());
        current.asr.api_profiles.push(crate::config::ApiProfile {
            id: "profile-1".into(),
            name: "Before".into(),
            provider: crate::providers::ALIBABA_PROVIDER.into(),
            region: Some("singapore".into()),
            enabled_capabilities: vec![CAPABILITY_SPEECH_TO_TEXT.into()],
            ..crate::config::ApiProfile::default()
        });
        let mut candidate = current.clone();
        candidate.asr.api_profiles[0].name = "After".into();

        assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
    }

    #[test]
    fn inactive_service_settings_do_not_reload_capture() {
        let mut current = AppConfig::default();
        current.asr.backend = SERVICE_QWEN_REALTIME.into();
        let mut candidate = current.clone();
        candidate
            .asr
            .service_settings
            .get_mut(SERVICE_GROQ_TRANSCRIPTION)
            .unwrap()
            .context = "inactive".into();

        assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
    }

    #[test]
    fn active_service_settings_reload_capture() {
        let mut current = AppConfig::default();
        current.asr.backend = SERVICE_QWEN_REALTIME.into();
        let mut candidate = current.clone();
        candidate
            .asr
            .service_settings
            .get_mut(SERVICE_QWEN_REALTIME)
            .unwrap()
            .context = "active".into();

        assert_eq!(
            CaptureReloadPlan::between(&current, &candidate),
            CaptureReloadPlan::audio()
        );
    }

    #[test]
    fn output_changes_only_reload_the_speaker_pipeline() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.audio.output.mode = "disabled".into();

        assert_eq!(
            CaptureReloadPlan::between(&current, &candidate),
            CaptureReloadPlan {
                speaker: true,
                microphone: false,
                ..CaptureReloadPlan::default()
            }
        );
    }

    #[test]
    fn output_threshold_changes_only_reload_the_speaker_pipeline() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.audio.output.trigger_threshold_dbfs -= 1.0;

        assert_eq!(
            CaptureReloadPlan::between(&current, &candidate),
            CaptureReloadPlan {
                speaker: true,
                microphone: false,
                ..CaptureReloadPlan::default()
            }
        );
    }

    #[test]
    fn microphone_threshold_changes_only_reload_the_microphone_pipeline() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.audio.microphone.trigger_threshold_dbfs -= 1.0;

        assert_eq!(
            CaptureReloadPlan::between(&current, &candidate),
            CaptureReloadPlan {
                speaker: false,
                microphone: true,
                ..CaptureReloadPlan::default()
            }
        );
    }

    #[test]
    fn vad_changes_reload_both_pipelines() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.vad.silence_seconds += 0.1;

        assert_eq!(
            CaptureReloadPlan::between(&current, &candidate),
            CaptureReloadPlan::audio()
        );
    }

    #[test]
    fn server_segmented_backends_ignore_unused_vad_field_changes() {
        let mut fun_asr = AppConfig::default();
        fun_asr.asr.backend = crate::providers::SERVICE_FUN_ASR_REALTIME.into();
        let mut fun_asr_next = fun_asr.clone();
        fun_asr_next.vad.max_speech_seconds = 12.0;
        fun_asr_next.vad.endpointing = "smart_turn".into();
        assert!(CaptureReloadPlan::between(&fun_asr, &fun_asr_next).is_empty());

        fun_asr_next.vad.silence_seconds += 0.1;
        assert_eq!(
            CaptureReloadPlan::between(&fun_asr, &fun_asr_next),
            CaptureReloadPlan::audio()
        );

        let mut live = AppConfig::default();
        live.asr.backend = crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into();
        let mut live_next = live.clone();
        live_next.vad.silence_seconds += 0.2;
        live_next.vad.max_speech_seconds = 12.0;
        assert!(CaptureReloadPlan::between(&live, &live_next).is_empty());
    }

    #[test]
    fn vrchat_context_changes_do_not_require_capture_reload() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.vrchat_context.include_in_asr_context = true;
        candidate.vrchat_context.include_in_translation_context = true;
        candidate.vrchat_context.include_world_name = false;

        assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
    }

    #[test]
    fn speaker_and_microphone_recognition_languages_reload_and_resolve_independently() {
        let mut current = AppConfig::default();
        current.asr.speaker_languages = vec!["ja".into()];
        current.asr.microphone_languages = vec!["zh".into()];

        assert_eq!(
            effective_asr_config(&current, "speaker").preferred_languages,
            vec!["ja"]
        );
        assert!(!effective_asr_config(&current, "speaker").single_speaker);
        assert_eq!(
            effective_asr_config(&current, "microphone").preferred_languages,
            vec!["zh"]
        );
        assert!(effective_asr_config(&current, "microphone").single_speaker);

        let mut speaker_changed = current.clone();
        speaker_changed.asr.speaker_languages = vec!["en".into()];
        assert_eq!(
            CaptureReloadPlan::between(&current, &speaker_changed),
            CaptureReloadPlan {
                speaker: true,
                microphone: false,
                ..CaptureReloadPlan::default()
            }
        );

        let mut mic_changed = current.clone();
        mic_changed.asr.microphone_languages = vec!["ko".into()];
        assert_eq!(
            CaptureReloadPlan::between(&current, &mic_changed),
            CaptureReloadPlan {
                speaker: false,
                microphone: true,
                ..CaptureReloadPlan::default()
            }
        );
    }

    #[test]
    fn vrchat_output_mode_is_not_blocked_as_unsupported_on_windows_or_linux() {
        let mut config = crate::config::AppConfig::default();
        config.audio.output.mode = "vrchat".into();
        if let Err((_status, axum::Json(error))) = super::validate_platform_capture(&config) {
            if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
                assert_ne!(error["code"], "platform.application_audio_unavailable");
            } else {
                assert_eq!(error["code"], "platform.application_audio_unavailable");
            }
        }
    }
}
