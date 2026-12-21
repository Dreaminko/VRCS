//! Recognition sessions and managed local Qwen models and runtime.

pub(crate) mod alibaba_quota;
mod manager;
mod migration;
mod mimo;
mod openai_audio_transcriptions;
mod question;
mod qwen_local_asr;
mod qwen_models;
mod qwen_runtime;
mod qwen_runtime_download;
mod runtime_context;
mod segmented_upload;
mod session;
mod streaming;
mod transcription;
mod verification;

#[cfg(test)]
mod qwen_models_tests;
#[cfg(test)]
mod qwen_runtime_download_tests;

pub use crate::credentials::read_credential;
pub use manager::ModelManager;
pub(crate) use migration::paths_equivalent;
pub(crate) use openai_audio_transcriptions::encode_wav;
pub(crate) use question::{
    QuestionDraft, recognize_live_question, validate_backend as validate_question_backend,
};
pub(crate) use qwen_local_asr::transcribe_managed_qwen;
pub(crate) use qwen_models::is_supported as is_supported_qwen_package;
pub(crate) use qwen_models::{
    AssetSpec as ModelAssetSpec, download_file_from_sources as download_model_file_from_sources,
    verify_file as verify_model_file, verify_file_forced as verify_model_file_forced,
};
pub(crate) use qwen_runtime::QwenRuntime;
pub(crate) use runtime_context::AsrContextSource;
pub use session::{
    CloudRecognitionSession, spawn_cloud_recognition_session, test_cloud_service,
    validate_cloud_connection,
};
pub(crate) use session::{
    prepare_managed_qwen, spawn_cloud_recognition_session_with_context, spawn_managed_qwen_session,
};
pub(crate) use transcription::Transcription;
pub(crate) fn quota_error_code(detail: &str) -> Option<&'static str> {
    alibaba_quota::exhausted(detail).then_some(alibaba_quota::ERROR_CODE)
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) use streaming::connection_rate_controlled;
pub use streaming::{
    CloudEvent, LiveTranslationResult, SegmentationMode, streaming_test_backend,
    test_streaming_connection,
};

pub(crate) type SharedAudio = std::sync::Arc<Vec<f32>>;

pub(crate) fn share_audio(samples: Vec<f32>) -> SharedAudio {
    std::sync::Arc::new(samples)
}

pub(crate) fn llama_server_executable_path(
    runtime_directory: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    qwen_runtime::executable_path_in(&qwen_runtime_download::runtime_directory(runtime_directory))
}

pub(crate) fn llama_runtime_probe_url() -> &'static str {
    qwen_runtime_download::assets::probe_url()
}

#[cfg(test)]
use manager::DownloadJob;
