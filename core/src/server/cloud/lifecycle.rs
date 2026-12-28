use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use serde_json::Value;

use crate::config::{ApiProfile, AppConfig};
use crate::credentials;

use super::super::{ApiResult, AppState, api_error, capture, settings};

pub(super) async fn commit_profile_config(
    state: &Arc<AppState>,
    mut candidate: AppConfig,
) -> ApiResult<()> {
    candidate.resolve_model_assignments();
    candidate
        .validate_settings()
        .map_err(|error| api_error(StatusCode::UNPROCESSABLE_ENTITY, "profile.invalid", error))?;
    settings::commit_candidate(state, candidate).await?;
    Ok(())
}

pub(super) fn bump_config_revision(state: &Arc<AppState>) {
    state.config.bump_committed_revision();
    state
        .config
        .config_changed
        .send_modify(|revision| *revision = revision.wrapping_add(1));
}

pub(super) async fn reload_after_credential_change(
    state: &Arc<AppState>,
    config: &AppConfig,
    profile: &ApiProfile,
    previous: Option<String>,
) -> ApiResult<()> {
    if !state
        .capture
        .capture_requested
        .load(std::sync::atomic::Ordering::SeqCst)
        || !capture::uses_asr_profile(config, &profile.id)
    {
        notify_vision_if_matching(state, config, &profile.id);
        return Ok(());
    }
    if let Err(error) = capture::validate_capture_config(state, config).await {
        restore_credential(profile, previous)
            .await
            .map_err(|recovery| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "settings.rollback_failed",
                    format!(
                        "{}; credential rollback failed: {recovery}",
                        api_detail(&error)
                    ),
                )
            })?;
        return Err(error);
    }

    let plan = capture::CaptureReloadPlan::all();
    capture::stop_pipelines(state, plan).await;
    if let Err(error) = Box::pin(capture::start_pipelines(state, config, plan)).await {
        let mut recovery_errors = Vec::new();
        if let Err(recovery) = restore_credential(profile, previous).await {
            recovery_errors.push(format!("credential rollback failed: {recovery}"));
        } else {
            capture::stop_pipelines(state, plan).await;
            if let Err(recovery) = Box::pin(capture::start_pipelines(state, config, plan)).await {
                recovery_errors.push(api_detail(&recovery));
            }
        }
        if !recovery_errors.is_empty() {
            return Err(api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "settings.rollback_failed",
                format!("{}; {}", api_detail(&error), recovery_errors.join("; ")),
            ));
        }
        return Err(error);
    }
    notify_vision_if_matching(state, config, &profile.id);
    Ok(())
}

fn notify_vision_if_matching(state: &Arc<AppState>, config: &AppConfig, profile_id: &str) {
    let mut resolved = config.clone();
    resolved.resolve_model_assignments();
    if resolved.vision.profile_id.as_deref() == Some(profile_id) {
        state
            .config
            .vision_config_tx
            .send_replace(crate::config::apply_feature_gates(&resolved).vision);
    }
}

pub(crate) async fn restore_credential(
    profile: &ApiProfile,
    previous: Option<String>,
) -> Result<(), String> {
    match previous {
        Some(api_key) => {
            credentials::write_credential_async(&profile.id, &profile.provider, &api_key).await
        }
        None => credentials::delete_credential_async(&profile.id, &profile.provider).await,
    }
}

pub(super) fn api_detail(error: &(StatusCode, Json<Value>)) -> String {
    error
        .1
        .get("detail")
        .and_then(Value::as_str)
        .unwrap_or("Capture reconfiguration failed")
        .to_string()
}
