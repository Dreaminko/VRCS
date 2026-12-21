use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::sync::mpsc;

use crate::config::{AppConfig, QWEN_MANAGED_BACKEND};
use crate::models::AudioDevice;
use crate::pipeline::PipelineDependencies;
use crate::player_audio::{AudioEvent, session::NetworkConsumers};

use super::plan::{CaptureReloadPlan, active_asr_profile, effective_asr_config, has_audio_sources};
use crate::runtime::CaptureContext;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureErrorKind {
    Conflict,
    UnprocessableEntity,
    ServiceUnavailable,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CaptureError {
    pub(crate) kind: CaptureErrorKind,
    pub(crate) code: &'static str,
    pub(crate) detail: String,
}

impl CaptureError {
    pub(crate) fn new(
        kind: CaptureErrorKind,
        code: &'static str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            code,
            detail: detail.into(),
        }
    }

    pub(crate) fn conflict(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(CaptureErrorKind::Conflict, code, detail)
    }

    pub(crate) fn unprocessable(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(CaptureErrorKind::UnprocessableEntity, code, detail)
    }

    pub(crate) fn unavailable(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(CaptureErrorKind::ServiceUnavailable, code, detail)
    }

    pub(crate) fn internal(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(CaptureErrorKind::Internal, code, detail)
    }
}

pub(crate) type CaptureResult<T> = Result<T, CaptureError>;

pub(crate) struct CaptureStartOutcome {
    pub(crate) device: Option<AudioDevice>,
    pub(crate) microphone_device: Option<AudioDevice>,
}

pub(crate) fn platform_capture_error(code: &'static str) -> CaptureError {
    let detail = if code == crate::platform_capabilities::NETWORK_HELPER_MISSING {
        "Install the system VRCS package (/usr/bin/vrcs-desktop) with polkit before starting network capture"
    } else {
        "The requested backend is not implemented for this platform"
    };
    CaptureError::unavailable(code, detail)
}

pub(crate) fn validate_platform_capture_domain(config: &AppConfig) -> CaptureResult<()> {
    let consumers = NetworkConsumers::from_config(config);
    if consumers.voice || consumers.chatbox {
        crate::platform_capabilities::require_network_capture().map_err(platform_capture_error)?;
    }
    if config.audio.output.mode == "vrchat"
        && !cfg!(any(windows, target_os = "linux", target_os = "macos"))
    {
        return Err(platform_capture_error(
            "platform.application_audio_unavailable",
        ));
    }
    if has_audio_sources(config) {
        crate::platform_capabilities::require_audio().map_err(platform_capture_error)?;
    }
    Ok(())
}

// Return whether audio resources must be validated and loaded.
pub(crate) fn validate_capture_sources(config: &AppConfig) -> CaptureResult<bool> {
    if !has_audio_sources(config) {
        return if config.vrchat_chatbox.enabled {
            Ok(false)
        } else {
            Err(CaptureError::unprocessable(
                "capture.no_audio_sources",
                "At least one capture source must be enabled",
            ))
        };
    }
    if config.audio.sample_rate != 16_000 {
        return Err(CaptureError::unprocessable(
            "capture.invalid_sample_rate",
            "The Rust ASR pipeline requires a 16000 Hz sample rate",
        ));
    }
    Ok(true)
}

pub(crate) async fn validate_capture_config_domain(
    state: &CaptureContext,
    config: &AppConfig,
) -> CaptureResult<()> {
    validate_platform_capture_domain(config)?;
    if !validate_capture_sources(config)? {
        return Ok(());
    }
    if crate::providers::is_live_translation(&config.asr.backend) {
        if config.translation.mode != "automatic" {
            return Err(CaptureError::conflict(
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
                CaptureError::conflict("asr.live_translation_config", "Select a translation target")
            })?;
            crate::providers::validate_live_translation_language(
                &config.asr.backend,
                &target.target_language,
            )
            .map_err(|error| CaptureError::conflict("asr.live_translation_config", error))?;
        }
    }
    if config.asr.backend == QWEN_MANAGED_BACKEND {
        let manager = Arc::clone(&state.capture.model_manager);
        let package = config.asr.managed_qwen.package_id.clone();
        let installed = tokio::task::spawn_blocking(move || manager.describe_qwen(&package))
            .await
            .map_err(|error| {
                CaptureError::internal("asr.qwen_model.inspect_task_failed", error.to_string())
            })?
            .map_err(|error| CaptureError::unprocessable("asr.qwen_model.inspect_failed", error))?;
        if installed.status != "installed" {
            return Err(CaptureError::conflict(
                "asr.qwen_model.not_installed",
                "The selected Qwen ASR package is not installed",
            ));
        }
    } else {
        let asr = config.asr.clone();
        crate::credentials::blocking(move || crate::asr::validate_cloud_connection(&asr))
            .await
            .map_err(|error| CaptureError::conflict("asr.cloud_profile_invalid", error))?;
    }
    Ok(())
}

fn asr_context_source(state: &CaptureContext) -> crate::asr::AsrContextSource {
    crate::asr::AsrContextSource::new(
        Arc::clone(&state.config.config),
        state.capture.room_context.reader(),
        Arc::clone(&state.content.glossary),
        state.integrations.vrcx.clone(),
    )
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
) -> CaptureResult<Option<AudioDevice>> {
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
        .load(Ordering::Relaxed);
    if output.mode == "vrchat_players" {
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = voice;
            return Err(platform_capture_error(
                crate::platform_capabilities::NETWORK_CAPTURE_UNSUPPORTED,
            ));
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            let events = voice.ok_or_else(|| {
                CaptureError::unavailable(
                    "capture.network_subscription_missing",
                    "The player audio subscription is unavailable",
                )
            })?;
            let status = state.capture.network_session.shared_status();
            return state
                .capture
                .speaker_pipeline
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
                .map_err(|error| CaptureError::unavailable(error.code(), error.to_string()));
        }
    }
    state
        .capture
        .speaker_pipeline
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
        .map_err(|error| CaptureError::unavailable(error.code(), error.to_string()))
}

async fn start_microphone_pipeline(
    state: &CaptureContext,
    config: &AppConfig,
) -> CaptureResult<Option<AudioDevice>> {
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
        .load(Ordering::Relaxed);
    state
        .capture
        .microphone_pipeline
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
        .map_err(|error| CaptureError::unavailable(error.code(), error.to_string()))
}

async fn start_planned_pipelines(
    state: &CaptureContext,
    config: &AppConfig,
    mut plan: CaptureReloadPlan,
) -> CaptureResult<(Option<AudioDevice>, Option<AudioDevice>)> {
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
        return Err(CaptureError::unavailable(error.code, error.detail));
    }
    let voice = reconcile_network_domain(state, config).await?;
    if voice.is_some() && !plan.speaker {
        // A failed worker can produce a new subscription during a text-only reload.
        state.capture.speaker_pipeline.stop().await;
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
        CaptureError::unavailable(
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
        let network = &state.capture.network_session;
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
    let speaker = isolate_audio_failure(speaker, text_active, |code, detail| {
        record_start_failure(&state.capture.speaker_pipeline, "speaker", code, detail)
    });
    let microphone = isolate_audio_failure(microphone, text_active, |code, detail| {
        record_start_failure(
            &state.capture.microphone_pipeline,
            "microphone",
            code,
            detail,
        )
    });
    match (speaker, microphone) {
        (Ok(speaker), Ok(microphone)) => Ok((speaker, microphone)),
        (Err(error), _) | (_, Err(error)) => {
            stop_pipelines(state, plan).await;
            Err(error)
        }
    }
}

pub(crate) fn isolate_audio_failure<T>(
    result: CaptureResult<Option<T>>,
    text_active: bool,
    record_error: impl FnOnce(&str, String),
) -> CaptureResult<Option<T>> {
    match result {
        Ok(device) => Ok(device),
        Err(error) => {
            record_error(error.code, error.detail.clone());
            if text_active { Ok(None) } else { Err(error) }
        }
    }
}

pub(crate) async fn reconcile_network_domain(
    state: &CaptureContext,
    config: &AppConfig,
) -> CaptureResult<Option<mpsc::Receiver<AudioEvent>>> {
    let keep_alive = state
        .capture
        .network_capture_requested
        .load(Ordering::SeqCst);
    let consumers = if keep_alive {
        NetworkConsumers::from_config(config)
    } else {
        NetworkConsumers::default()
    };
    reconcile_network_with_domain(state, config, keep_alive, consumers).await
}

pub(crate) async fn reconcile_network_with_domain(
    state: &CaptureContext,
    config: &AppConfig,
    keep_alive: bool,
    consumers: NetworkConsumers,
) -> CaptureResult<Option<mpsc::Receiver<AudioEvent>>> {
    if keep_alive || consumers.any() {
        crate::platform_capabilities::require_network_capture().map_err(platform_capture_error)?;
    }
    let subscriptions = state
        .capture
        .network_session
        .reconcile(
            config,
            keep_alive,
            consumers,
            Arc::clone(&state.config.config),
            state.capture.vrchat_log.clone(),
            state.capture.room_context.network_publisher(),
        )
        .await
        .map_err(|detail| CaptureError::unavailable("capture.network_start_failed", detail))?;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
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
    if plan.network_restart {
        state.capture.network_session.stop().await;
    } else {
        let consumers = NetworkConsumers {
            voice: !plan.speaker && state.capture.network_session.voice_status().is_some(),
            chatbox: !plan.chatbox && state.capture.network_session.chatbox_status().is_some(),
        };
        // Detach before aborting the consumer so in-flight text loses validity.
        // The reconciled replacement consumers decide whether capture stops.
        state.capture.network_session.detach_outputs(consumers);
    }
    if (plan.chatbox || plan.network_restart)
        && let Some(task) = state.capture.chatbox_task.lock().await.take()
    {
        task.abort();
        let _ = task.await;
    }
    match (plan.speaker, plan.microphone) {
        (true, true) => {
            tokio::join!(
                state.capture.speaker_pipeline.stop(),
                state.capture.microphone_pipeline.stop(),
            );
        }
        (true, false) => state.capture.speaker_pipeline.stop().await,
        (false, true) => state.capture.microphone_pipeline.stop().await,
        (false, false) => {}
    }
}

pub(crate) async fn start_pipelines_domain(
    state: &CaptureContext,
    config: &AppConfig,
    plan: CaptureReloadPlan,
) -> CaptureResult<()> {
    if !state.capture.capture_requested.load(Ordering::SeqCst) {
        return Ok(());
    }
    start_planned_pipelines(state, config, plan)
        .await
        .map(|_| ())
}

pub(crate) async fn start_microphone_test(state: &CaptureContext) -> CaptureResult<AudioDevice> {
    crate::platform_capabilities::require_audio().map_err(platform_capture_error)?;
    let _control = state.capture.capture_control.lock().await;
    if state.capture.capture_requested.load(Ordering::SeqCst)
        || state.capture.speaker_pipeline.running()
        || state.capture.microphone_pipeline.running()
    {
        return Err(CaptureError::conflict(
            "audio.microphone_test_capture_running",
            "Stop transcription before testing the microphone",
        ));
    }
    let config =
        crate::config::apply_feature_gates(&state.config.config.read().expect("config lock"));
    if config.audio.microphone.mode == "disabled" {
        return Err(CaptureError::unprocessable(
            "audio.microphone_test_disabled",
            "Select a microphone before starting the test",
        ));
    }
    let device_id = (config.audio.microphone.mode == "device")
        .then_some(config.audio.microphone.device_id)
        .flatten();
    state
        .capture
        .microphone_monitor
        .start(
            config.audio.sample_rate,
            device_id,
            config.audio.microphone.device_key.as_deref(),
            state.capture.live_tx.clone(),
        )
        .await
        .map_err(|error| CaptureError::unavailable(error.code(), error.to_string()))
}

pub(crate) async fn stop_microphone_test(state: &CaptureContext) {
    let _control = state.capture.capture_control.lock().await;
    state.capture.microphone_monitor.stop().await;
}

pub(crate) async fn start_network_capture(state: &CaptureContext) -> CaptureResult<()> {
    let _control = state.capture.capture_control.lock().await;
    let global = state.config.config.read().expect("config lock").clone();
    let config = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .apply_to(&global);
    if !config.audio.output.player_audio.enabled {
        return Err(CaptureError::unprocessable(
            "capture.network_disabled",
            "Enable network capture in settings before starting",
        ));
    }
    crate::platform_capabilities::require_network_capture().map_err(platform_capture_error)?;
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
    let voice = match reconcile_network_with_domain(state, &config, true, consumers).await {
        Ok(voice) => voice,
        Err(error) => {
            state.capture.set_network_capture_requested(was_requested);
            return Err(error);
        }
    };
    if transcribing
        && voice.is_some()
        && config.audio.output.mode == "vrchat_players"
        && let Err(error) = start_speaker_pipeline(state, &config, voice).await
    {
        state
            .capture
            .network_session
            .detach_outputs(NetworkConsumers {
                voice: false,
                chatbox: consumers.chatbox,
            });
        state.capture.speaker_pipeline.set_start_error(error.detail);
    }
    Ok(())
}

pub(crate) async fn stop_network_capture(state: &CaptureContext) -> bool {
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
        state.capture.speaker_pipeline.stop().await;
    }
    state.capture.network_session.stop().await;
    if transcribing {
        let speaker_active = config.audio.output.mode != "disabled"
            && config.audio.output.mode != "vrchat_players"
            && state.capture.speaker_pipeline.running();
        let mic_active = config.audio.microphone.mode != "disabled"
            && (state.capture.microphone_pipeline.running()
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
    state.capture.capture_requested.load(Ordering::SeqCst)
}

pub(crate) async fn start_capture(
    state: &CaptureContext,
    input: crate::language_session::CaptureStartInput,
) -> CaptureResult<CaptureStartOutcome> {
    let _control = state.capture.capture_control.lock().await;
    let global = state.config.config.read().expect("config lock").clone();
    let session = crate::language_session::select_session(input, &global).map_err(|detail| {
        CaptureError::unprocessable("capture.language_session_invalid", detail)
    })?;
    let config = session.apply_to(&global);
    validate_platform_capture_domain(&global)?;
    if has_audio_sources(&config)
        && config.asr.backend != QWEN_MANAGED_BACKEND
        && let Some(profile) = active_asr_profile(&config.asr).cloned()
    {
        tokio::task::spawn_blocking(move || {
            crate::credentials::read_credential_for_use(&profile.id, &profile.provider)
        })
        .await
        .map_err(|error| CaptureError::internal("credentials.read_failed", error.to_string()))?
        .map_err(|error| {
            CaptureError::unavailable(
                crate::credentials::error_reason_code(&error).unwrap_or("credentials.read_failed"),
                error,
            )
        })?;
    }
    validate_capture_config_domain(state, &config).await?;
    if state.capture.capture_requested.load(Ordering::SeqCst)
        || state.capture.speaker_pipeline.running()
        || state.capture.microphone_pipeline.running()
    {
        return Err(CaptureError::conflict(
            "capture.already_running",
            "Transcription is already running",
        ));
    }
    state.capture.microphone_monitor.stop().await;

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
        state,
        &config,
        CaptureReloadPlan {
            network_restart: false,
            ..CaptureReloadPlan::all()
        },
    )
    .await;
    let (device, microphone_device) = match started {
        Ok(devices) => devices,
        Err(error) => {
            if !was_network_requested {
                state.capture.set_network_capture_requested(false);
                state.capture.network_session.stop().await;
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
    Ok(CaptureStartOutcome {
        device,
        microphone_device,
    })
}

pub(crate) async fn stop_capture(state: &CaptureContext) {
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
        state,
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
    state.capture.speaker_pipeline.unload_smart_turn();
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
}

pub(crate) async fn resume_microphone(state: &CaptureContext) -> Result<(), String> {
    if !state.capture.capture_requested.load(Ordering::SeqCst)
        || state.capture.microphone_pipeline.running()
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
    validate_platform_capture_domain(&config).map_err(|error| error.detail)?;
    let microphone_id = (config.audio.microphone.mode == "device")
        .then_some(config.audio.microphone.device_id)
        .flatten();
    let dependencies = pipeline_dependencies(state);
    let mut asr = effective_asr_config(&config, "microphone");
    asr.prefer_traditional_chinese = state
        .config
        .prefer_traditional_chinese_asr
        .load(Ordering::Relaxed);
    state
        .capture
        .microphone_pipeline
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
