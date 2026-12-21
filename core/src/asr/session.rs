use std::sync::Arc;
use std::time::Duration;

use crate::config::{ApiProfile, AsrConfig};
use crate::providers::{self, RecognitionTransport, ServiceAdapter};

use super::ModelManager;
use super::SharedAudio;
use super::qwen_models::{is_installed, package_dir, package_spec};
use super::qwen_runtime::{QwenConnection, QwenRuntime};
use super::read_credential;
use super::segmented_upload::SegmentedUploadSession;
use super::streaming::{self, CloudEvent, SegmentationMode, StreamingSession};
use super::{mimo, openai_audio_transcriptions, qwen_local_asr};

pub enum CloudRecognitionSession {
    Realtime(StreamingSession),
    Segmented(SegmentedUploadSession),
}

impl CloudRecognitionSession {
    pub async fn send(&self, samples: SharedAudio) -> Result<(), String> {
        match self {
            Self::Realtime(session) => session.send(samples).await,
            Self::Segmented(session) => session.send(samples).await,
        }
    }

    pub async fn send_with_activity(
        &self,
        samples: SharedAudio,
        speech: bool,
    ) -> Result<(), String> {
        if let Self::Realtime(session) = self
            && session.segmentation_mode() == SegmentationMode::Continuous
        {
            return session.send_with_activity(samples, speech).await;
        }
        self.send(samples).await
    }

    pub async fn commit(&self, valid_segment: bool) -> Result<Option<String>, String> {
        match self {
            Self::Realtime(session) => session.commit().await.map(|()| None),
            Self::Segmented(session) if valid_segment => session.commit().await.map(Some),
            Self::Segmented(session) => {
                session.discard_pending().await;
                Ok(None)
            }
        }
    }

    pub fn segmentation_mode(&self) -> SegmentationMode {
        match self {
            Self::Realtime(session) => session.segmentation_mode(),
            Self::Segmented(session) => session.segmentation_mode(),
        }
    }

    pub async fn recv(&mut self) -> Option<CloudEvent> {
        match self {
            Self::Realtime(session) => session.recv().await,
            Self::Segmented(session) => session.recv().await,
        }
    }

    pub(crate) fn cancel(&self) {
        match self {
            Self::Realtime(session) => session.cancel(),
            Self::Segmented(session) => session.cancel(),
        }
    }

    pub async fn stop(self) {
        match self {
            Self::Realtime(session) => session.stop().await,
            Self::Segmented(session) => session.stop().await,
        }
    }

    pub async fn stop_and_drain(self) -> Vec<CloudEvent> {
        match self {
            Self::Realtime(session) => session.stop_and_drain().await,
            Self::Segmented(session) => session.stop_and_drain().await,
        }
    }
}

pub fn validate_cloud_connection(config: &AsrConfig) -> Result<(), String> {
    let (profile, service) = active_profile_service(config)?;
    match service.recognition_transport {
        Some(RecognitionTransport::RealtimeStream) => streaming::validate_cloud_connection(config),
        Some(RecognitionTransport::SegmentedUpload) => {
            if !matches!(
                service.adapter,
                ServiceAdapter::OpenAiAudioTranscriptions
                    | ServiceAdapter::MimoTranscription
                    | ServiceAdapter::VrcsLanTranscription
            ) {
                return Err(format!(
                    "Unsupported segmented recognition adapter: {:?}",
                    service.adapter
                ));
            }
            credential(profile)?;
            let settings = service_settings(config, service.id)?;
            if settings.model.trim().is_empty() {
                return Err(format!("A model is required for service {}", service.id));
            }
            providers::effective_base_url(profile).map(|_| ())
        }
        None => Err(format!(
            "Service {} is not a cloud recognition service",
            service.id
        )),
    }
}

#[allow(dead_code)]
pub async fn spawn_cloud_recognition_session(
    config: AsrConfig,
    silence_seconds: f64,
) -> Result<CloudRecognitionSession, String> {
    spawn_cloud_recognition_session_with_context(config, silence_seconds, None).await
}

pub(crate) async fn spawn_cloud_recognition_session_with_context(
    config: AsrConfig,
    silence_seconds: f64,
    context_source: Option<super::runtime_context::AsrContextSource>,
) -> Result<CloudRecognitionSession, String> {
    let (_profile, service) = active_profile_service(&config)?;
    match service.recognition_transport {
        Some(RecognitionTransport::RealtimeStream) => {
            streaming::spawn_streaming_session_with_context(config, silence_seconds, context_source)
                .await
                .map(CloudRecognitionSession::Realtime)
        }
        Some(RecognitionTransport::SegmentedUpload) => {
            let prepared = context_source
                .as_ref()
                .map(|source| source.prepare(&config));
            let active_config = prepared
                .as_ref()
                .map(|prepared| &prepared.asr_config)
                .unwrap_or(&config);
            let (profile, service) = active_profile_service(active_config)?;
            if !matches!(
                service.adapter,
                ServiceAdapter::OpenAiAudioTranscriptions
                    | ServiceAdapter::MimoTranscription
                    | ServiceAdapter::VrcsLanTranscription
            ) {
                return Err(format!(
                    "Unsupported segmented recognition adapter: {:?}",
                    service.adapter
                ));
            }
            let profile = profile.clone();
            let key = credential_async(&profile).await?;
            let settings = service_settings(active_config, service.id)?.clone();
            if settings.model.trim().is_empty() {
                return Err(format!("A model is required for service {}", service.id));
            }
            let language = active_config
                .primary_language()
                .unwrap_or("auto")
                .to_owned();
            Ok(CloudRecognitionSession::Segmented(
                SegmentedUploadSession::spawn_with_context(
                    profile,
                    key,
                    settings,
                    language,
                    config,
                    context_source,
                ),
            ))
        }
        None => Err(format!(
            "Service {} is not a cloud recognition service",
            service.id
        )),
    }
}

pub(crate) async fn spawn_managed_qwen_session(
    config: AsrConfig,
    runtime: Arc<QwenRuntime>,
    manager: Arc<ModelManager>,
) -> Result<CloudRecognitionSession, String> {
    let connection = prepare_managed_qwen(&config, &runtime, &manager).await?;
    let language = config.primary_language().unwrap_or("auto").to_owned();
    Ok(CloudRecognitionSession::Segmented(
        SegmentedUploadSession::spawn_managed_qwen(connection, runtime, language),
    ))
}

pub(crate) async fn prepare_managed_qwen(
    config: &AsrConfig,
    runtime: &Arc<QwenRuntime>,
    manager: &Arc<ModelManager>,
) -> Result<QwenConnection, String> {
    if config.backend != crate::config::QWEN_MANAGED_BACKEND {
        return Err("Managed Qwen ASR is not the selected backend".into());
    }
    let spec = package_spec(&config.managed_qwen.package_id)?;
    let root = manager.model_dir();
    let verified_root = root.clone();
    let installed = tokio::task::spawn_blocking(move || is_installed(&verified_root, spec, false))
        .await
        .map_err(|error| format!("Qwen ASR package check failed: {error}"))??;
    if !installed {
        return Err(format!(
            "Managed Qwen ASR package {} is not installed",
            spec.id
        ));
    }
    let directory = package_dir(&root, spec);
    let [model, mmproj] = spec.files else {
        return Err("Managed Qwen ASR package must contain a model and projector".into());
    };
    runtime
        .ensure_started(
            &runtime.executable_path()?,
            &directory.join(model.name),
            &directory.join(mmproj.name),
            spec.id,
            &config.managed_qwen.device,
            config.managed_qwen.gpu_device.as_deref(),
            Duration::from_secs(120),
        )
        .await
}

pub async fn test_cloud_service(
    config: &AsrConfig,
    profile_id: &str,
    service_id: &str,
) -> Result<(), String> {
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "API profile does not exist".to_string())?;
    let resolved = providers::resolve_profile_service(profile, service_id)?;
    for languages in [
        &config.preferred_languages,
        &config.speaker_languages,
        &config.microphone_languages,
    ] {
        providers::validate_recognition_languages(resolved.service, languages)?;
    }
    let mut test_config = config.clone();
    test_config.preferred_languages = config.resolved_test_languages().to_vec();
    let language = test_config.primary_language().unwrap_or("auto");
    match resolved.service.recognition_transport {
        Some(RecognitionTransport::RealtimeStream) => {
            streaming::test_streaming_connection(&test_config, profile_id, Some(service_id)).await
        }
        Some(RecognitionTransport::SegmentedUpload) => {
            if !matches!(
                resolved.service.adapter,
                ServiceAdapter::OpenAiAudioTranscriptions
                    | ServiceAdapter::MimoTranscription
                    | ServiceAdapter::VrcsLanTranscription
            ) {
                return Err(format!(
                    "Unsupported segmented recognition adapter: {:?}",
                    resolved.service.adapter
                ));
            }
            let key = credential_async(profile).await?;
            let settings = service_settings(&test_config, service_id)?;
            let samples = connection_test_audio();
            if resolved.service.adapter == ServiceAdapter::VrcsLanTranscription {
                return crate::lan_server::client::transcribe(profile, &key, language, &samples)
                    .await
                    .map(|_| ());
            }
            if resolved.service.adapter == ServiceAdapter::MimoTranscription {
                return mimo::transcribe(
                    &crate::http_client(),
                    profile,
                    &key,
                    settings,
                    language,
                    &samples,
                    true,
                )
                .await
                .map(|_| ());
            }
            if profile.provider == providers::QWEN_LOCAL_PROVIDER {
                return qwen_local_asr::test_connection(
                    qwen_local_asr::http_client(),
                    profile,
                    &key,
                    settings,
                    language,
                    &samples,
                )
                .await;
            }
            openai_audio_transcriptions::test_connection(
                &crate::http_client(),
                profile,
                &key,
                settings,
                language,
                &samples,
            )
            .await
        }
        None => Err(format!(
            "Service {service_id} is not a cloud recognition service"
        )),
    }
}

fn active_profile_service(
    config: &AsrConfig,
) -> Result<(&ApiProfile, providers::ProviderServiceDefinition), String> {
    let active_id = config
        .active_profile_id
        .as_deref()
        .ok_or_else(|| format!("No API profile is selected for service {}", config.backend))?;
    let profile = config
        .api_profiles
        .iter()
        .find(|profile| profile.id == active_id)
        .ok_or_else(|| "The active API profile does not exist".to_string())?;
    let resolved = providers::resolve_profile_service(profile, &config.backend)?;
    for languages in [
        &config.preferred_languages,
        &config.speaker_languages,
        &config.microphone_languages,
    ] {
        providers::validate_recognition_languages(resolved.service, languages)?;
    }
    Ok((profile, *resolved.service))
}

fn service_settings<'a>(
    config: &'a AsrConfig,
    service_id: &str,
) -> Result<&'a crate::config::RecognitionServiceSettings, String> {
    config
        .service_settings
        .get(service_id)
        .ok_or_else(|| format!("Recognition settings are missing for service {service_id}"))
}

fn credential(profile: &ApiProfile) -> Result<String, String> {
    if !profile.requires_api_key() {
        return Ok(String::new());
    }
    read_credential(&profile.id, &profile.provider)?
        .ok_or_else(|| format!("API key is not configured for {}", profile.name))
}

async fn credential_async(profile: &ApiProfile) -> Result<String, String> {
    if !profile.requires_api_key() {
        return Ok(String::new());
    }
    crate::credentials::read_credential_async(&profile.id, &profile.provider)
        .await?
        .ok_or_else(|| format!("API key is not configured for {}", profile.name))
}

fn connection_test_audio() -> Vec<f32> {
    let sample_count = 16_000 / 4;
    (0..sample_count)
        .map(|index| {
            let phase = index as f32 * 440.0 * std::f32::consts::TAU / 16_000.0;
            phase.sin() * 0.01
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mimo_rejects_unsupported_languages_before_credentials_or_network_access() {
        let mut config = AsrConfig {
            backend: providers::SERVICE_MIMO_TRANSCRIPTION.into(),
            speaker_languages: vec!["ja".into()],
            active_profile_id: Some("mimo".into()),
            ..AsrConfig::default()
        };
        config.api_profiles.push(ApiProfile {
            id: "mimo".into(),
            provider: providers::MIMO_PROVIDER.into(),
            enabled_capabilities: vec![providers::CAPABILITY_SPEECH_TO_TEXT.into()],
            ..ApiProfile::default()
        });
        super::super::question::validate_backend(&config).unwrap();
        assert!(
            validate_cloud_connection(&config)
                .unwrap_err()
                .contains("language")
        );
        assert!(
            spawn_cloud_recognition_session(config.clone(), 0.5)
                .await
                .err()
                .unwrap()
                .contains("language")
        );
        assert!(
            test_cloud_service(&config, "mimo", providers::SERVICE_MIMO_TRANSCRIPTION)
                .await
                .unwrap_err()
                .contains("language")
        );
    }

    #[tokio::test]
    async fn managed_qwen_session_checks_its_package_without_an_api_profile() {
        let root = tempfile::tempdir().unwrap();
        let manager = std::sync::Arc::new(
            super::super::ModelManager::new(root.path().to_path_buf()).unwrap(),
        );
        let runtime =
            std::sync::Arc::new(super::super::QwenRuntime::new(std::path::PathBuf::new()));
        let mut config = AsrConfig::default();
        config.backend = crate::config::QWEN_MANAGED_BACKEND.into();
        config.active_profile_id = None;

        assert!(
            spawn_managed_qwen_session(config, runtime, manager)
                .await
                .err()
                .unwrap()
                .contains("not installed")
        );
    }

    #[test]
    fn connection_test_audio_is_non_empty_and_bounded() {
        let samples = connection_test_audio();
        assert_eq!(samples.len(), 4_000);
        assert!(samples.iter().any(|sample| *sample != 0.0));
        assert!(samples.iter().all(|sample| sample.abs() <= 0.01));
    }
}
