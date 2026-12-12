use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::audio;
use crate::config::{AppConfig, AsrConfig, QWEN_MANAGED_BACKEND};
use crate::error::AppError;
use crate::pipeline::PipelineDependencies;
use crate::player_audio::{AudioEvent, session::NetworkConsumers};
use tokio::sync::mpsc;

use super::{ApiResult, CaptureContext, api_domain_error, api_error};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CaptureReloadPlan {
    pub(crate) speaker: bool,
    pub(crate) microphone: bool,
    pub(crate) chatbox: bool,
    pub(crate) network_restart: bool,
}

impl CaptureReloadPlan {
    pub(crate) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        // Track selection is applied live before decoding and before ASR.
        // It must not tear down every other player's session or the capture.
        let mut current_output = current.audio.output.clone();
        let mut candidate_output = candidate.audio.output.clone();
        // Effective output mode and Chatbox state account for the network master switch.
        current_output.player_audio.enabled = false;
        candidate_output.player_audio.enabled = false;
        current_output.player_audio.max_visible_players = 0;
        candidate_output.player_audio.max_visible_players = 0;
        current_output.player_audio.selected_tracks = None;
        candidate_output.player_audio.selected_tracks = None;
        current_output.player_audio.selected_user_names.clear();
        candidate_output.player_audio.selected_user_names.clear();
        current_output.player_audio.proximity = Default::default();
        candidate_output.player_audio.proximity = Default::default();
        current_output.player_audio.view_priority = Default::default();
        candidate_output.player_audio.view_priority = Default::default();
        // Source rules apply per packet; changing them must not restart capture.
        current_output.player_audio.source_overrides.clear();
        candidate_output.player_audio.source_overrides.clear();
        current_output.player_audio.source_mode.clear();
        candidate_output.player_audio.source_mode.clear();
        let network_restart = current_output.player_audio.pagefile_drive
            != candidate_output.player_audio.pagefile_drive;
        current_output.player_audio.pagefile_drive.clear();
        candidate_output.player_audio.pagefile_drive.clear();
        let shared = vad_runtime_changed(current, candidate)
            || (current.vrcx.enabled && current.vrcx.include_in_asr_context)
                != (candidate.vrcx.enabled && candidate.vrcx.include_in_asr_context)
            || asr_runtime_changed(current, candidate)
            || glossary_asr_runtime_changed(current, candidate)
            || current.storage.model_directory != candidate.storage.model_directory;
        let live = crate::providers::is_live_translation(&current.asr.backend)
            || crate::providers::is_live_translation(&candidate.asr.backend);
        let live_mode_changed = live && current.translation.mode != candidate.translation.mode;
        let target = |targets: &[crate::config::TranslationTargetConfig]| {
            targets.first().map(|t| t.target_language.clone())
        };
        let sample_rate_changed = current.audio.sample_rate != candidate.audio.sample_rate;
        Self {
            speaker: shared
                || live_mode_changed
                || current.asr.speaker_languages != candidate.asr.speaker_languages
                || (live
                    && target(&current.translation.speaker_targets)
                        != target(&candidate.translation.speaker_targets))
                || sample_rate_changed
                || (network_restart
                    && (current_output.mode == "vrchat_players"
                        || candidate_output.mode == "vrchat_players"))
                || current_output != candidate_output,
            microphone: shared
                || live_mode_changed
                || current.asr.microphone_languages != candidate.asr.microphone_languages
                || (live
                    && target(&current.translation.microphone_targets)
                        != target(&candidate.translation.microphone_targets))
                || sample_rate_changed
                || current.audio.microphone != candidate.audio.microphone,
            chatbox: current.vrchat_chatbox.enabled != candidate.vrchat_chatbox.enabled,
            network_restart,
        }
    }

    pub(crate) fn all() -> Self {
        Self {
            speaker: true,
            microphone: true,
            chatbox: true,
            network_restart: true,
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        !self.speaker && !self.microphone && !self.chatbox && !self.network_restart
    }

    pub(crate) fn audio_changed(self) -> bool {
        self.speaker || self.microphone
    }

    fn audio() -> Self {
        Self {
            speaker: true,
            microphone: true,
            ..Self::default()
        }
    }
}

pub(crate) fn has_audio_sources(config: &AppConfig) -> bool {
    config.audio.output.mode != "disabled" || config.audio.microphone.mode != "disabled"
}

pub(crate) fn asr_runtime_changed(current: &AppConfig, candidate: &AppConfig) -> bool {
    asr_config_runtime_changed(&current.asr, &candidate.asr)
}

fn vad_runtime_changed(current: &AppConfig, candidate: &AppConfig) -> bool {
    use crate::providers::{RecognitionSegmentation, recognition_segmentation};
    match recognition_segmentation(&candidate.asr.backend) {
        RecognitionSegmentation::Continuous => false,
        RecognitionSegmentation::ServerVad => {
            current.vad.silence_seconds != candidate.vad.silence_seconds
        }
        RecognitionSegmentation::LocalVad => current.vad != candidate.vad,
    }
}

fn glossary_asr_runtime_changed(current: &AppConfig, candidate: &AppConfig) -> bool {
    if supports_live_translation_glossary(&current.asr)
        || supports_live_translation_glossary(&candidate.asr)
    {
        return current.glossary.llm_enabled != candidate.glossary.llm_enabled
            || current.glossary.asr_enabled != candidate.glossary.asr_enabled
            || ((candidate.glossary.llm_enabled || candidate.glossary.asr_enabled)
                && current.glossary.sources != candidate.glossary.sources);
    }
    if !supports_asr_context(&current.asr) && !supports_asr_context(&candidate.asr) {
        return false;
    }
    current.glossary.asr_enabled != candidate.glossary.asr_enabled
        || (candidate.glossary.asr_enabled
            && current.glossary.sources != candidate.glossary.sources)
}

fn supports_asr_context(config: &AsrConfig) -> bool {
    crate::providers::recognition_service(&config.backend)
        .and_then(|(_, service)| service.context_max_chars)
        .is_some()
}

fn supports_live_translation_glossary(config: &AsrConfig) -> bool {
    matches!(
        config.backend.as_str(),
        crate::providers::SERVICE_QWEN_LIVE_TRANSLATE
            | crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE
    )
}

fn glossary_used_by_capture(config: &AppConfig) -> bool {
    (config.glossary.asr_enabled && supports_asr_context(&config.asr))
        || (supports_live_translation_glossary(&config.asr)
            && (config.glossary.llm_enabled || config.glossary.asr_enabled))
}

fn asr_config_runtime_changed(current: &AsrConfig, candidate: &AsrConfig) -> bool {
    if current.backend != candidate.backend {
        return true;
    }

    if (current.backend == QWEN_MANAGED_BACKEND || candidate.backend == QWEN_MANAGED_BACKEND)
        && !current
            .managed_qwen
            .same_model_selection(&candidate.managed_qwen)
    {
        return true;
    }

    let backend_config_changed = current.backend != QWEN_MANAGED_BACKEND
        && current.service_settings.get(&current.backend)
            != candidate.service_settings.get(&current.backend);
    backend_config_changed
        || active_asr_profile(current).map(asr_profile_runtime_config)
            != active_asr_profile(candidate).map(asr_profile_runtime_config)
}

fn asr_profile_runtime_config(profile: &crate::config::ApiProfile) -> crate::config::ApiProfile {
    let mut profile = profile.clone();
    profile.name.clear();
    profile
}

fn active_asr_profile(config: &AsrConfig) -> Option<&crate::config::ApiProfile> {
    if config.backend == QWEN_MANAGED_BACKEND {
        return None;
    }
    let profile_id = config.active_profile_id.as_deref()?;
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == profile_id)?;
    crate::providers::resolve_profile_service(profile, &config.backend)
        .ok()
        .map(|_| profile)
}

pub(crate) fn uses_asr_profile(config: &AppConfig, profile_id: &str) -> bool {
    config.asr.backend != QWEN_MANAGED_BACKEND
        && config.asr.active_profile_id.as_deref() == Some(profile_id)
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
    State(state): State<CaptureContext>,
) -> ApiResult<Json<Value>> {
    crate::platform_capabilities::require_audio().map_err(platform_error)?;
    let _control = state.capture.capture_control.lock().await;
    if state.capture.capture_requested.load(Ordering::SeqCst)
        || state.capture.speaker_pipeline.lock().await.running()
        || state.capture.microphone_pipeline.lock().await.running()
    {
        return Err(api_error(
            StatusCode::CONFLICT,
            "audio.microphone_test_capture_running",
            "Stop transcription before testing the microphone",
        ));
    }
    let config =
        crate::config::apply_feature_gates(&state.config.config.read().expect("config lock"));
    if config.audio.microphone.mode == "disabled" {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "audio.microphone_test_disabled",
            "Select a microphone before starting the test",
        ));
    }
    let device_id = (config.audio.microphone.mode == "device")
        .then_some(config.audio.microphone.device_id)
        .flatten();
    let device = state
        .capture
        .microphone_monitor
        .lock()
        .await
        .start(
            config.audio.sample_rate,
            device_id,
            config.audio.microphone.device_key.as_deref(),
            state.capture.live_tx.clone(),
        )
        .await
        .map_err(|error| {
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                error.code(),
                error.to_string(),
            )
        })?;
    Ok(Json(json!({ "running": true, "device": device })))
}

pub(super) async fn microphone_test_stop(State(state): State<CaptureContext>) -> Json<Value> {
    let _control = state.capture.capture_control.lock().await;
    state.capture.microphone_monitor.lock().await.stop().await;
    Json(json!({ "running": false }))
}

pub(crate) async fn validate_capture_config(
    state: &CaptureContext,
    config: &AppConfig,
) -> ApiResult<()> {
    validate_platform_capture(config)?;
    if !validate_capture_sources(config)? {
        return Ok(());
    }
    if crate::providers::is_live_translation(&config.asr.backend) {
        if config.translation.mode != "automatic" {
            return Err(api_error(
                StatusCode::CONFLICT,
                "asr.live_translation_config",
                "Live translation requires automatic translation",
            ));
        }
        for (enabled, targets) in [
            (
                config.audio.output.mode != "disabled",
                &config.translation.speaker_targets,
            ),
            (
                config.audio.microphone.mode != "disabled",
                &config.translation.microphone_targets,
            ),
        ] {
            if !enabled {
                continue;
            }
            let target = targets.first().ok_or_else(|| {
                api_error(
                    StatusCode::CONFLICT,
                    "asr.live_translation_config",
                    "Select a translation target",
                )
            })?;
            crate::providers::validate_live_translation_language(
                &config.asr.backend,
                &target.target_language,
            )
            .map_err(|error| {
                api_error(StatusCode::CONFLICT, "asr.live_translation_config", error)
            })?;
        }
    }
    if config.asr.backend == QWEN_MANAGED_BACKEND {
        let manager = Arc::clone(&state.capture.model_manager);
        let package = config.asr.managed_qwen.package_id.clone();
        let installed = tokio::task::spawn_blocking(move || manager.describe_qwen(&package))
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "asr.qwen_model.inspect_task_failed",
                    error.to_string(),
                )
            })?
            .map_err(|error| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "asr.qwen_model.inspect_failed",
                    error,
                )
            })?;
        if installed.status != "installed" {
            return Err(api_error(
                StatusCode::CONFLICT,
                "asr.qwen_model.not_installed",
                "The selected Qwen ASR package is not installed",
            ));
        }
    } else {
        let asr = config.asr.clone();
        crate::credentials::blocking(move || crate::asr::validate_cloud_connection(&asr))
            .await
            .map_err(|error| api_error(StatusCode::CONFLICT, "asr.cloud_profile_invalid", error))?;
    }
    Ok(())
}

pub(crate) fn platform_error(code: &'static str) -> (StatusCode, Json<Value>) {
    let detail = if code == crate::platform_capabilities::NETWORK_HELPER_MISSING {
        "Install the system VRCS package (/usr/bin/vrcs-desktop) with polkit before starting network capture"
    } else {
        "The requested backend is not implemented for this platform"
    };
    api_error(StatusCode::SERVICE_UNAVAILABLE, code, detail)
}

pub(crate) fn validate_platform_capture(config: &AppConfig) -> ApiResult<()> {
    let consumers = NetworkConsumers::from_config(config);
    if consumers.voice || consumers.chatbox {
        crate::platform_capabilities::require_network_capture().map_err(platform_error)?;
    }
    if config.audio.output.mode == "vrchat" && !cfg!(any(windows, target_os = "linux")) {
        return Err(platform_error("platform.application_audio_unavailable"));
    }
    if has_audio_sources(config) {
        crate::platform_capabilities::require_audio().map_err(platform_error)?;
    }
    Ok(())
}

// Return whether audio resources must be validated and loaded.
fn validate_capture_sources(config: &AppConfig) -> ApiResult<bool> {
    if !has_audio_sources(config) {
        return if config.vrchat_chatbox.enabled {
            Ok(false)
        } else {
            Err(api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "capture.no_audio_sources",
                "At least one capture source must be enabled",
            ))
        };
    }
    if config.audio.sample_rate != 16_000 {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "capture.invalid_sample_rate",
            "The Rust ASR pipeline requires a 16000 Hz sample rate",
        ));
    }
    Ok(true)
}

fn asr_context_source(state: &CaptureContext) -> crate::asr::AsrContextSource {
    crate::asr::AsrContextSource::new(
        Arc::clone(&state.config.config),
        state.capture.room_context.reader(),
        Arc::clone(&state.content.glossary),
        state.integrations.vrcx.clone(),
    )
}

fn effective_asr_config(config: &AppConfig, source: &str) -> AsrConfig {
    let mut asr = config.asr.for_source(source);
    if source == "microphone" {
        asr.single_speaker = true;
    }
    if crate::providers::is_live_translation(&asr.backend) {
        let targets = if source == "microphone" {
            &config.translation.microphone_targets
        } else {
            &config.translation.speaker_targets
        };
        asr.live_translation_target = targets.first().map(|target| target.target_language.clone());
    }
    asr
}

fn pipeline_dependencies(state: &CaptureContext) -> PipelineDependencies {
    PipelineDependencies::new(
        Arc::clone(&state.content.db),
        state.capture.live_tx.clone(),
        state.content.conversation_catalog_tx.clone(),
        state.content.translation_dispatcher.clone(),
        Arc::clone(&state.config.config),
        Arc::clone(&state.config.language_session),
        state.content.subtitle_output.clone(),
    )
    .with_catalog_db(Arc::clone(&state.content.db_read))
    .with_managed_qwen(
        Arc::clone(&state.capture.qwen_runtime),
        Arc::clone(&state.capture.model_manager),
    )
    .with_room_context(state.capture.room_context.reader())
    .with_asr_context_source(asr_context_source(state))
    .with_prefer_traditional_chinese(Arc::clone(&state.config.prefer_traditional_chinese_asr))
}

async fn start_speaker_pipeline(
    state: &CaptureContext,
    config: &AppConfig,
    voice: Option<mpsc::Receiver<AudioEvent>>,
) -> ApiResult<Option<crate::models::AudioDevice>> {
    let output = &config.audio.output;
    if output.mode == "disabled" {
        return Ok(None);
    }
    let device_id = (output.mode == "system")
        .then_some(output.device_id)
        .flatten();
    let process_name = (output.mode == "vrchat").then_some("VRChat.exe");
    let mut asr = effective_asr_config(config, "speaker");
    asr.prefer_traditional_chinese = state
        .config
        .prefer_traditional_chinese_asr
        .load(std::sync::atomic::Ordering::Relaxed);
    if output.mode == "vrchat_players" {
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = voice;
            return Err(platform_error(
                crate::platform_capabilities::NETWORK_CAPTURE_UNSUPPORTED,
            ));
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            let events = voice.ok_or_else(|| {
                api_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "capture.network_subscription_missing",
                    "The player audio subscription is unavailable",
                )
            })?;
            let status = state.capture.network_session.lock().await.shared_status();
            return state
                .capture
                .speaker_pipeline
                .lock()
                .await
                .start_players(
                    &output.player_audio,
                    events,
                    status,
                    output.trigger_threshold_dbfs,
                    &config.vad,
                    asr,
                    pipeline_dependencies(state),
                )
                .await
                .map(Some)
                .map_err(|error| {
                    api_error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        error.code(),
                        error.to_string(),
                    )
                });
        }
    }
    state
        .capture
        .speaker_pipeline
        .lock()
        .await
        .start(
            config.audio.sample_rate,
            device_id,
            output.device_key.as_deref(),
            process_name,
            Some(output.trigger_threshold_dbfs),
            &config.vad,
            asr,
            pipeline_dependencies(state),
        )
        .await
        .map(Some)
        .map_err(|error| {
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                error.code(),
                error.to_string(),
            )
        })
}

async fn start_microphone_pipeline(
    state: &CaptureContext,
    config: &AppConfig,
) -> ApiResult<Option<crate::models::AudioDevice>> {
    if config.audio.microphone.mode == "disabled"
        || state.integrations.vrchat_mute_sync.status().muted == Some(true)
    {
        return Ok(None);
    }
    let microphone_id = (config.audio.microphone.mode == "device")
        .then_some(config.audio.microphone.device_id)
        .flatten();
    let mut asr = effective_asr_config(config, "microphone");
    asr.prefer_traditional_chinese = state
        .config
        .prefer_traditional_chinese_asr
        .load(std::sync::atomic::Ordering::Relaxed);
    state
        .capture
        .microphone_pipeline
        .lock()
        .await
        .start(
            config.audio.sample_rate,
            microphone_id,
            config.audio.microphone.device_key.as_deref(),
            None,
            Some(config.audio.microphone.trigger_threshold_dbfs),
            &config.vad,
            asr,
            pipeline_dependencies(state),
        )
        .await
        .map(Some)
        .map_err(|error| {
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                error.code(),
                error.to_string(),
            )
        })
}

async fn start_planned_pipelines(
    state: &CaptureContext,
    config: &AppConfig,
    mut plan: CaptureReloadPlan,
) -> ApiResult<(
    Option<crate::models::AudioDevice>,
    Option<crate::models::AudioDevice>,
)> {
    if let Err(error) = state
        .content
        .translation_service
        .prepare_capture_runtime(config)
        .await
    {
        if let Err(stop_error) = state
            .content
            .translation_service
            .stop_capture_runtime()
            .await
        {
            tracing::warn!(%stop_error, "could not clean up PLaMo after capture start failed");
        }
        return Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            error.code,
            error.detail,
        ));
    }
    let voice = reconcile_network(state, config).await?;
    if voice.is_some() && !plan.speaker {
        // A failed worker can produce a new subscription during a text-only reload.
        state.capture.speaker_pipeline.lock().await.stop().await;
        plan.speaker = true;
    }
    let preparation_error = if config.asr.backend == QWEN_MANAGED_BACKEND
        && ((plan.speaker
            && config.audio.output.mode != "disabled"
            && config.audio.output.mode != "vrchat_players")
            || (plan.microphone && config.audio.microphone.mode != "disabled"))
    {
        crate::asr::prepare_managed_qwen(
            &config.asr,
            &state.capture.qwen_runtime,
            &state.capture.model_manager,
        )
        .await
        .err()
    } else {
        None
    };
    let preparation_failure = || {
        api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "asr.cloud_connect_failed",
            preparation_error.as_ref().unwrap().clone(),
        )
    };
    // Wait for both starts: one failing audio device must not cancel its sibling.
    let (speaker, microphone) = tokio::join!(
        async {
            if plan.speaker {
                if preparation_error.is_some()
                    && config.audio.output.mode != "disabled"
                    && config.audio.output.mode != "vrchat_players"
                {
                    return Err(preparation_failure());
                }
                if config.audio.output.mode == "vrchat_players" && voice.is_none() {
                    return Ok(None);
                }
                start_speaker_pipeline(state, config, voice).await
            } else {
                Ok(None)
            }
        },
        async {
            if plan.microphone {
                if preparation_error.is_some() && config.audio.microphone.mode != "disabled" {
                    return Err(preparation_failure());
                }
                start_microphone_pipeline(state, config).await
            } else {
                Ok(None)
            }
        }
    );
    let text_active = config.vrchat_chatbox.enabled && {
        let network = state.capture.network_session.lock().await;
        network.running()
            && network
                .chatbox_status()
                .is_some_and(|status| !matches!(status.phase, "failed" | "stopped"))
    };
    let record_start_failure = |pipeline: &crate::pipeline::TranscriptionPipeline,
                                source: &str,
                                code: &str,
                                detail: String| {
        // Chatbox can keep capture running, so this failure won't reach the HTTP caller.
        if text_active && code == crate::asr::alibaba_quota::ERROR_CODE {
            state
                .content
                .subtitle_output
                .asr_failed(None, source, code, &detail);
        }
        pipeline.set_start_error(detail);
    };
    let speaker = {
        let pipeline = state.capture.speaker_pipeline.lock().await;
        isolate_audio_failure(speaker, text_active, |code, detail| {
            record_start_failure(&pipeline, "speaker", code, detail)
        })
    };
    let microphone = {
        let pipeline = state.capture.microphone_pipeline.lock().await;
        isolate_audio_failure(microphone, text_active, |code, detail| {
            record_start_failure(&pipeline, "microphone", code, detail)
        })
    };
    match (speaker, microphone) {
        (Ok(speaker), Ok(microphone)) => Ok((speaker, microphone)),
        (Err(error), _) | (_, Err(error)) => {
            stop_pipelines(state, plan).await;
            Err(error)
        }
    }
}

fn isolate_audio_failure<T>(
    result: ApiResult<Option<T>>,
    text_active: bool,
    record_error: impl FnOnce(&str, String),
) -> ApiResult<Option<T>> {
    match result {
        Ok(device) => Ok(device),
        Err(error) => {
            record_error(
                error.1["code"].as_str().unwrap_or_default(),
                error.1["detail"]
                    .as_str()
                    .unwrap_or("Audio startup failed")
                    .to_owned(),
            );
            if text_active { Ok(None) } else { Err(error) }
        }
    }
}

pub(crate) async fn reconcile_network(
    state: &CaptureContext,
    config: &AppConfig,
) -> ApiResult<Option<mpsc::Receiver<AudioEvent>>> {
    let keep_alive = state
        .capture
        .network_capture_requested
        .load(Ordering::SeqCst);
    let consumers = if keep_alive {
        NetworkConsumers::from_config(config)
    } else {
        NetworkConsumers::default()
    };
    reconcile_network_with(state, config, keep_alive, consumers).await
}

pub(crate) async fn reconcile_network_with(
    state: &CaptureContext,
    config: &AppConfig,
    keep_alive: bool,
    consumers: NetworkConsumers,
) -> ApiResult<Option<mpsc::Receiver<AudioEvent>>> {
    if keep_alive || consumers.any() {
        crate::platform_capabilities::require_network_capture().map_err(platform_error)?;
    }
    let subscriptions = state
        .capture
        .network_session
        .lock()
        .await
        .reconcile(
            config,
            keep_alive,
            consumers,
            Arc::clone(&state.config.config),
            state.capture.vrchat_log.clone(),
            state.capture.room_context.network_publisher(),
        )
        .await
        .map_err(|detail| {
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "capture.network_start_failed",
                detail,
            )
        })?;
    #[cfg(any(windows, target_os = "linux"))]
    // Capture is authorized above; each supported platform owns its consumer worker.
    if let Some(receiver) = subscriptions.chatbox {
        if let Some(task) = state.capture.chatbox_task.lock().await.take() {
            task.abort();
        }
        let consumer = crate::vrchat_chatbox::ChatboxConsumer::new(
            Arc::clone(&state.content.db),
            state.content.conversation_catalog_tx.clone(),
            state.content.subtitle_output.clone(),
            state.content.translation_dispatcher.clone(),
            Arc::clone(&state.config.config),
            Arc::clone(&state.config.language_session),
        )
        .with_room_context(state.capture.room_context.reader());
        *state.capture.chatbox_task.lock().await = Some(tokio::spawn(consumer.run(receiver)));
    }
    Ok(subscriptions.voice)
}

pub(crate) async fn stop_pipelines(state: &CaptureContext, plan: CaptureReloadPlan) {
    {
        let mut network = state.capture.network_session.lock().await;
        if plan.network_restart {
            network.stop().await;
        } else {
            let consumers = NetworkConsumers {
                voice: !plan.speaker && network.voice_status().is_some(),
                chatbox: !plan.chatbox && network.chatbox_status().is_some(),
            };
            // Detach before aborting the consumer so in-flight text loses validity.
            // The reconciled replacement consumers decide whether capture stops.
            network.detach_outputs(consumers);
        }
    }
    if (plan.chatbox || plan.network_restart)
        && let Some(task) = state.capture.chatbox_task.lock().await.take()
    {
        task.abort();
        let _ = task.await;
    }
    match (plan.speaker, plan.microphone) {
        (true, true) => {
            let mut speaker = state.capture.speaker_pipeline.lock().await;
            let mut microphone = state.capture.microphone_pipeline.lock().await;
            tokio::join!(speaker.stop(), microphone.stop());
        }
        (true, false) => state.capture.speaker_pipeline.lock().await.stop().await,
        (false, true) => state.capture.microphone_pipeline.lock().await.stop().await,
        (false, false) => {}
    }
}

pub(crate) async fn start_pipelines(
    state: &CaptureContext,
    config: &AppConfig,
    plan: CaptureReloadPlan,
) -> ApiResult<()> {
    if !state.capture.capture_requested.load(Ordering::SeqCst) {
        return Ok(());
    }
    start_planned_pipelines(state, config, plan)
        .await
        .map(|_| ())
}

pub(crate) async fn reload_glossary_asr_context(state: &CaptureContext) -> ApiResult<()> {
    let _control = state.capture.capture_control.lock().await;
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    if !state.capture.capture_requested.load(Ordering::SeqCst) || !glossary_used_by_capture(&config)
    {
        return Ok(());
    }
    let plan = CaptureReloadPlan::audio();
    stop_pipelines(state, plan).await;
    start_pipelines(state, &config, plan).await
}

pub(super) async fn network_capture_start(
    State(state): State<CaptureContext>,
) -> ApiResult<Json<Value>> {
    let _control = state.capture.capture_control.lock().await;
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    if !config.audio.output.player_audio.enabled {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "capture.network_disabled",
            "Enable network capture in settings before starting",
        ));
    }
    crate::platform_capabilities::require_network_capture().map_err(platform_error)?;
    let transcribing = state.capture.capture_requested.load(Ordering::SeqCst);
    let consumers = if transcribing {
        NetworkConsumers::from_config(&config)
    } else {
        NetworkConsumers::default()
    };
    let was_requested = state
        .capture
        .network_capture_requested
        .swap(true, Ordering::SeqCst);
    let voice = match reconcile_network_with(&state, &config, true, consumers).await {
        Ok(voice) => voice,
        Err(error) => {
            state.capture.set_network_capture_requested(was_requested);
            return Err(error);
        }
    };
    if transcribing
        && voice.is_some()
        && config.audio.output.mode == "vrchat_players"
        && let Err(error) = start_speaker_pipeline(&state, &config, voice).await
    {
        state
            .capture
            .network_session
            .lock()
            .await
            .detach_outputs(NetworkConsumers {
                voice: false,
                chatbox: consumers.chatbox,
            });
        state.capture.speaker_pipeline.lock().await.set_start_error(
            error.1["detail"]
                .as_str()
                .unwrap_or("Audio startup failed")
                .to_owned(),
        );
    }
    Ok(Json(json!({
        "running": true,
        "network_capture_requested": true,
    })))
}

pub(super) async fn network_capture_stop(State(state): State<CaptureContext>) -> Json<Value> {
    let _control = state.capture.capture_control.lock().await;
    state.capture.set_network_capture_requested(false);
    if let Some(task) = state.capture.chatbox_task.lock().await.take() {
        task.abort();
        let _ = task.await;
    }
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    let transcribing = state.capture.capture_requested.load(Ordering::SeqCst);
    if transcribing && config.audio.output.mode == "vrchat_players" {
        state.capture.speaker_pipeline.lock().await.stop().await;
    }
    state.capture.network_session.lock().await.stop().await;
    if transcribing {
        let speaker_active = config.audio.output.mode != "disabled"
            && config.audio.output.mode != "vrchat_players"
            && state.capture.speaker_pipeline.lock().await.running();
        let mic_active = config.audio.microphone.mode != "disabled"
            && (state.capture.microphone_pipeline.lock().await.running()
                || state.integrations.vrchat_mute_sync.status().muted == Some(true));
        if !speaker_active && !mic_active {
            state.capture.set_capture_requested(false);
            if let Err(error) = state.capture.qwen_runtime.stop().await {
                tracing::warn!(%error, "could not stop managed Qwen ASR runtime");
            }
            if let Err(error) = state
                .content
                .translation_service
                .stop_capture_runtime()
                .await
            {
                tracing::warn!(%error, "could not stop PLaMo translation runtime");
            }
            *state
                .config
                .language_session
                .write()
                .expect("language session lock") =
                crate::language_session::ActiveLanguageSession::Global;
            let osc = crate::config::apply_feature_gates(&global).osc;
            state.integrations.osc.update_config(osc);
        }
    }
    Json(json!({
        "running": false,
        "network_capture_requested": false,
        "capture_requested": state.capture.capture_requested.load(Ordering::SeqCst),
    }))
}

pub(crate) async fn capture_start(
    State(state): State<CaptureContext>,
    input: Option<Json<crate::language_session::CaptureStartInput>>,
) -> ApiResult<Json<Value>> {
    let _control = state.capture.capture_control.lock().await;
    let global = state.config.config.read().expect("config lock").clone();
    let input = input.map(|Json(input)| input).unwrap_or_default();
    let session = crate::language_session::select_session(input, &global).map_err(|detail| {
        api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "capture.language_session_invalid",
            detail,
        )
    })?;
    let config = session.apply_to(&global);
    validate_platform_capture(&global)?;
    if has_audio_sources(&config)
        && config.asr.backend != QWEN_MANAGED_BACKEND
        && let Some(profile) = active_asr_profile(&config.asr).cloned()
    {
        tokio::task::spawn_blocking(move || {
            crate::credentials::read_credential_for_use(&profile.id, &profile.provider)
        })
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "credentials.read_failed",
                error.to_string(),
            )
        })?
        .map_err(|error| {
            api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                crate::credentials::error_reason_code(&error).unwrap_or("credentials.read_failed"),
                error,
            )
        })?;
    }
    validate_capture_config(&state, &config).await?;
    if state.capture.capture_requested.load(Ordering::SeqCst)
        || state.capture.speaker_pipeline.lock().await.running()
        || state.capture.microphone_pipeline.lock().await.running()
    {
        return Err(api_error(
            StatusCode::CONFLICT,
            "capture.already_running",
            "Transcription is already running",
        ));
    }
    state.capture.microphone_monitor.lock().await.stop().await;

    let was_network_requested = state
        .capture
        .network_capture_requested
        .load(Ordering::SeqCst);
    if NetworkConsumers::from_config(&config).any() && !was_network_requested {
        state.capture.set_network_capture_requested(true);
    }

    *state
        .config
        .language_session
        .write()
        .expect("language session lock") = session;
    state.integrations.osc.update_config(config.osc.clone());
    let started = start_planned_pipelines(
        &state,
        &config,
        CaptureReloadPlan {
            network_restart: false,
            ..CaptureReloadPlan::all()
        },
    )
    .await;
    let (device, microphone) = match started {
        Ok(devices) => devices,
        Err(error) => {
            if !was_network_requested {
                state.capture.set_network_capture_requested(false);
                state.capture.network_session.lock().await.stop().await;
            }
            if let Err(stop_error) = state.capture.qwen_runtime.stop().await {
                tracing::warn!(%stop_error, "could not stop Qwen ASR after capture start failed");
            }
            if let Err(stop_error) = state
                .content
                .translation_service
                .stop_capture_runtime()
                .await
            {
                tracing::warn!(%stop_error, "could not stop PLaMo after capture start failed");
            }
            *state
                .config
                .language_session
                .write()
                .expect("language session lock") =
                crate::language_session::ActiveLanguageSession::Global;
            state
                .integrations
                .osc
                .update_config(crate::config::apply_feature_gates(&global).osc);
            return Err(error);
        }
    };
    state.capture.set_capture_requested(true);
    Ok(Json(json!({
        "running": true,
        "device": device,
        "microphone_device": microphone,
    })))
}

pub(crate) async fn capture_stop(State(state): State<CaptureContext>) -> Json<Value> {
    if let Err(error) = state.capture.qwen_runtime.cancel_loading().await {
        tracing::warn!(%error, "could not cancel Qwen ASR startup");
    }
    let _control = state.capture.capture_control.lock().await;
    let keep_network = state
        .capture
        .network_capture_requested
        .load(Ordering::SeqCst);
    state.capture.set_capture_requested(false);
    stop_pipelines(
        &state,
        CaptureReloadPlan {
            network_restart: !keep_network,
            ..CaptureReloadPlan::all()
        },
    )
    .await;
    if let Err(error) = state.capture.qwen_runtime.stop().await {
        tracing::warn!(%error, "could not stop managed Qwen ASR runtime after capture");
    }
    if let Err(error) = state
        .content
        .translation_service
        .stop_capture_runtime()
        .await
    {
        tracing::warn!(%error, "could not stop PLaMo translation runtime after capture");
    }
    state
        .capture
        .speaker_pipeline
        .lock()
        .await
        .unload_smart_turn();
    if !keep_network {
        crate::vad::clear_shared_silero();
    }
    *state
        .config
        .language_session
        .write()
        .expect("language session lock") = crate::language_session::ActiveLanguageSession::Global;
    let osc =
        crate::config::apply_feature_gates(&state.config.config.read().expect("config lock")).osc;
    state.integrations.osc.update_config(osc);
    Json(json!({ "running": false }))
}

pub(crate) async fn resume_microphone(state: &CaptureContext) -> Result<(), String> {
    if !state.capture.capture_requested.load(Ordering::SeqCst)
        || state.capture.microphone_pipeline.lock().await.running()
    {
        return Ok(());
    }
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    if config.audio.microphone.mode == "disabled" {
        return Ok(());
    }
    validate_platform_capture(&config).map_err(|error| error.1["detail"].to_string())?;
    let microphone_id = (config.audio.microphone.mode == "device")
        .then_some(config.audio.microphone.device_id)
        .flatten();
    let dependencies = pipeline_dependencies(state);
    let mut asr = effective_asr_config(&config, "microphone");
    asr.prefer_traditional_chinese = state
        .config
        .prefer_traditional_chinese_asr
        .load(std::sync::atomic::Ordering::Relaxed);
    state
        .capture
        .microphone_pipeline
        .lock()
        .await
        .start(
            config.audio.sample_rate,
            microphone_id,
            config.audio.microphone.device_key.as_deref(),
            None,
            Some(config.audio.microphone.trigger_threshold_dbfs),
            &config.vad,
            asr,
            dependencies,
        )
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{CaptureReloadPlan, asr_runtime_changed};

    #[test]
    fn audio_start_failures_preserve_text_and_record_each_error_without_hiding_success() {
        let failure = || {
            super::api_error(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "audio.fixture_failed",
                "Audio device unavailable",
            )
        };
        let mut errors = Vec::new();
        let speaker =
            super::isolate_audio_failure::<u8>(Err(failure()), true, |_, error| errors.push(error));
        let microphone =
            super::isolate_audio_failure::<u8>(Err(failure()), true, |_, error| errors.push(error));
        assert_eq!((speaker.unwrap(), microphone.unwrap()), (None, None));
        assert_eq!(
            errors,
            ["Audio device unavailable", "Audio device unavailable"]
        );
        assert_eq!(
            super::isolate_audio_failure(Ok(Some(7)), true, |_, _| panic!(
                "successful audio must not record an error"
            ))
            .unwrap(),
            Some(7)
        );
        assert!(super::isolate_audio_failure::<u8>(Err(failure()), false, |_, _| {}).is_err());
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
        let error = super::validate_capture_sources(&effective).unwrap_err();
        assert_eq!(error.1["code"], "capture.no_audio_sources");
        config.audio.output.player_audio.enabled = true;
        assert!(super::validate_capture_sources(&session.apply_to(&config)).unwrap());
        config.audio.output.mode = "disabled".into();
        assert!(!super::validate_capture_sources(&session.apply_to(&config)).unwrap());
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
        assert!(!super::validate_capture_sources(&config).unwrap());
        config.vrchat_chatbox.enabled = false;
        assert!(super::validate_capture_sources(&config).is_err());
        config.audio.output.mode = "system".into();
        assert!(super::validate_capture_sources(&config).is_err());
        config.audio.sample_rate = 16_000;
        assert!(super::validate_capture_sources(&config).unwrap());
    }

    #[test]
    fn track_selection_changes_do_not_restart_capture_or_other_players() {
        let mut current = crate::config::AppConfig::default();
        current.audio.output.player_audio.enabled = true;
        current.audio.output.mode = "vrchat_players".into();
        let mut next = current.clone();
        let user = "usr_00000000-0000-4000-8000-000000000007";
        next.audio.output.player_audio.max_visible_players = 8;
        next.audio.output.player_audio.selected_tracks = Some(vec![user.into()]);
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
    fn qwen_glossary_changes_reload_live_sessions_for_either_consumer() {
        let mut current = crate::config::AppConfig::default();
        current.asr.backend = crate::providers::SERVICE_QWEN_LIVE_TRANSLATE.into();
        for translation_only in [false, true] {
            current.glossary.asr_enabled = !translation_only;
            let mut next = current.clone();
            next.glossary.sources.push(GlossarySource::Local {
                id: "local".into(),
                name: "local".into(),
                enabled: true,
                entries: Vec::new(),
            });
            assert_eq!(
                CaptureReloadPlan::between(&current, &next),
                CaptureReloadPlan::audio()
            );
            assert!(super::glossary_used_by_capture(&current));
            next = current.clone();
            next.glossary.llm_enabled = false;
            assert_eq!(
                CaptureReloadPlan::between(&current, &next),
                CaptureReloadPlan::audio()
            );
        }
        current.glossary.asr_enabled = false;
        current.glossary.llm_enabled = false;
        assert!(!super::glossary_used_by_capture(&current));
        let mut next = current.clone();
        next.glossary.sources.push(GlossarySource::Local {
            id: "disabled-consumers".into(),
            name: "local".into(),
            enabled: true,
            entries: Vec::new(),
        });
        assert!(CaptureReloadPlan::between(&current, &next).is_empty());
        next.glossary.asr_enabled = true;
        assert_eq!(
            CaptureReloadPlan::between(&current, &next),
            CaptureReloadPlan::audio()
        );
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

    use crate::config::{AppConfig, GlossarySource};
    use crate::providers::{
        CAPABILITY_SPEECH_TO_TEXT, SERVICE_GROQ_TRANSCRIPTION, SERVICE_OPENAI_REALTIME,
        SERVICE_QWEN_REALTIME,
    };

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
    fn glossary_asr_changes_reload_supported_cloud_pipelines_without_updating_local_runtime() {
        let mut current = AppConfig::default();
        current.asr.backend = SERVICE_QWEN_REALTIME.into();
        let mut candidate = current.clone();
        candidate.glossary.sources.push(GlossarySource::Local {
            id: "local".into(),
            name: "Local".into(),
            enabled: true,
            entries: Vec::new(),
        });

        assert_eq!(
            CaptureReloadPlan::between(&current, &candidate),
            CaptureReloadPlan::audio()
        );
        assert!(!asr_runtime_changed(&current, &candidate));
    }

    #[test]
    fn glossary_changes_do_not_reload_services_without_context_support() {
        let mut current = AppConfig::default();
        current.asr.backend = SERVICE_OPENAI_REALTIME.into();
        let mut candidate = current.clone();
        candidate.glossary.asr_enabled = false;
        candidate.glossary.llm_enabled = false;

        assert!(CaptureReloadPlan::between(&current, &candidate).is_empty());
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
            super::effective_asr_config(&current, "speaker").preferred_languages,
            vec!["ja"]
        );
        assert!(!super::effective_asr_config(&current, "speaker").single_speaker);
        assert_eq!(
            super::effective_asr_config(&current, "microphone").preferred_languages,
            vec!["zh"]
        );
        assert!(super::effective_asr_config(&current, "microphone").single_speaker);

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
            if cfg!(any(windows, target_os = "linux")) {
                assert_ne!(error["code"], "platform.application_audio_unavailable");
            } else {
                assert_eq!(error["code"], "platform.application_audio_unavailable");
            }
        }
    }
}
