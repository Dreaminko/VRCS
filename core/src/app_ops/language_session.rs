use std::sync::atomic::Ordering;

use crate::app_ops::{AppOpError, AppOpErrorKind, AppOpResult, capture};
use crate::language_session::ActiveLanguageSession;
use crate::runtime::CaptureContext;

fn map_capture_error(error: capture::CaptureError) -> AppOpError {
    let kind = match error.kind {
        capture::CaptureErrorKind::Conflict => AppOpErrorKind::Conflict,
        capture::CaptureErrorKind::UnprocessableEntity => AppOpErrorKind::UnprocessableEntity,
        capture::CaptureErrorKind::ServiceUnavailable => AppOpErrorKind::ServiceUnavailable,
        capture::CaptureErrorKind::Internal => AppOpErrorKind::Internal,
    };
    AppOpError::new(kind, error.code, error.detail)
}

/// Switches the active runtime language session without modifying persisted `config.json`.
/// Pure post-translation changes apply with zero capture interruption; ASR/live-translation
/// changes reload only the affected pipelines and roll back on failure.
pub(crate) async fn switch_active_language_session(
    state: &CaptureContext,
    next: ActiveLanguageSession,
) -> AppOpResult<ActiveLanguageSession> {
    let _capture_control = state.capture.capture_control.lock().await;
    let global = state.config.config.read().expect("config lock").clone();
    let previous = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .clone();

    if previous == next {
        return Ok(previous);
    }

    let effective_before = previous.apply_to(&global);
    let effective_after = next.apply_to(&global);
    effective_after
        .validate_settings()
        .map_err(|error| AppOpError::unprocessable("language_session.invalid", error))?;

    let plan = capture::CaptureReloadPlan::between(&effective_before, &effective_after);
    let capture_requested = state.capture.capture_requested.load(Ordering::SeqCst);
    let needs_reload = capture_requested && !plan.is_empty();

    if needs_reload {
        if plan.audio_changed() {
            capture::validate_capture_config_domain(state, &effective_after)
                .await
                .map_err(map_capture_error)?;
        }
        capture::stop_pipelines(state, plan).await;
    }

    *state
        .config
        .language_session
        .write()
        .expect("language session lock") = next.clone();

    if needs_reload
        && let Err(error) = capture::start_pipelines_domain(state, &effective_after, plan).await
    {
        *state
            .config
            .language_session
            .write()
            .expect("language session lock") = previous.clone();
        if let Err(rollback_error) =
            capture::start_pipelines_domain(state, &effective_before, plan).await
        {
            tracing::error!(
                detail = %rollback_error.detail,
                "Failed to roll back capture pipelines after language session switch error"
            );
        }
        return Err(map_capture_error(error));
    }

    if effective_before.osc.translation_strategy != effective_after.osc.translation_strategy {
        let mut osc_cfg = effective_after.osc.clone();
        let runtime_enabled = state.integrations.osc.is_enabled();
        osc_cfg.enabled = runtime_enabled;
        osc_cfg.mute_sync_enabled &= osc_cfg.enabled;
        state.integrations.osc.update_config(osc_cfg);
    }

    state
        .integrations
        .domain_events
        .language_session_updated(&next);
    Ok(previous)
}

/// Applies a runtime-only OSC enabled state without touching persisted `config.json`.
/// Returns the previous runtime enabled state for undo support.
pub(crate) fn set_runtime_osc_enabled(state: &CaptureContext, enabled: bool) -> bool {
    let previous = state.integrations.osc.is_enabled();
    if previous == enabled {
        return previous;
    }
    let global = state.config.config.read().expect("config lock").clone();
    let session = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .clone();
    let mut effective_osc = session.apply_to(&global).osc;
    effective_osc.enabled = enabled;
    effective_osc.mute_sync_enabled &= enabled;
    state.integrations.osc.update_config(effective_osc);
    previous
}

/// Applies a runtime-only UniText enabled state without touching persisted `config.json`.
pub(crate) fn set_runtime_unitext_enabled(state: &CaptureContext, enabled: bool) -> bool {
    let previous = state.integrations.unitext.is_enabled();
    if previous == enabled {
        return previous;
    }
    let global = state.config.config.read().expect("config lock").clone();
    let effective = crate::config::apply_feature_gates(&global);
    let mut unitext_cfg = effective.unitext;
    unitext_cfg.enabled = enabled;
    unitext_cfg.mute_sync_enabled &= enabled;
    state
        .integrations
        .unitext
        .update_config(unitext_cfg, global.vrchat_player_id);
    previous
}
