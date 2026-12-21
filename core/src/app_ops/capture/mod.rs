pub(crate) mod lifecycle;
pub(crate) mod plan;

use tokio::sync::mpsc;

use crate::config::AppConfig;
use crate::player_audio::{AudioEvent, session::NetworkConsumers};
use crate::runtime::CaptureContext;

use super::{AppOpError, AppOpErrorKind, AppOpResult};

pub(crate) use lifecycle::{
    CaptureError, CaptureErrorKind, CaptureStartOutcome, platform_capture_error,
    reconcile_network_with_domain, resume_microphone, start_capture, start_microphone_test,
    start_network_capture, start_pipelines_domain, stop_capture, stop_microphone_test,
    stop_network_capture, stop_pipelines, validate_capture_config_domain,
};
pub(crate) use plan::{CaptureReloadPlan, has_audio_sources, uses_asr_profile};

impl From<CaptureError> for AppOpError {
    fn from(error: CaptureError) -> Self {
        let kind = match error.kind {
            CaptureErrorKind::Conflict => AppOpErrorKind::Conflict,
            CaptureErrorKind::UnprocessableEntity => AppOpErrorKind::UnprocessableEntity,
            CaptureErrorKind::ServiceUnavailable => AppOpErrorKind::ServiceUnavailable,
            CaptureErrorKind::Internal => AppOpErrorKind::Internal,
        };
        Self::new(kind, error.code, error.detail)
    }
}

pub(crate) fn platform_error(code: &'static str) -> AppOpError {
    platform_capture_error(code).into()
}

pub(crate) async fn validate_capture_config(
    state: &CaptureContext,
    config: &AppConfig,
) -> AppOpResult<()> {
    validate_capture_config_domain(state, config)
        .await
        .map_err(AppOpError::from)
}

pub(crate) async fn reconcile_network_with(
    state: &CaptureContext,
    config: &AppConfig,
    keep_alive: bool,
    consumers: NetworkConsumers,
) -> AppOpResult<Option<mpsc::Receiver<AudioEvent>>> {
    reconcile_network_with_domain(state, config, keep_alive, consumers)
        .await
        .map_err(AppOpError::from)
}

pub(crate) async fn start_pipelines(
    state: &CaptureContext,
    config: &AppConfig,
    plan: CaptureReloadPlan,
) -> AppOpResult<()> {
    start_pipelines_domain(state, config, plan)
        .await
        .map_err(AppOpError::from)
}
