use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use crate::config::AppConfig;
use crate::credentials;

use super::token_handlers::{self, ReloadFuture, RollbackTokenSpec, TokenInput};
use super::{ApiResult, AppState};

pub(super) const TOKEN_SPEC: RollbackTokenSpec = RollbackTokenSpec {
    status: credentials::external_api_token_status,
    read_stored_for_use: credentials::read_stored_external_api_token_for_use,
    write: credentials::write_external_api_token,
    delete: credentials::delete_external_api_token,
    error_prefix: "external_api",
    env_var: "VRCS_EXTERNAL_API_TOKEN",
    lock_capture_control: false,
    delete_requires_token: |config| {
        config.features.external_api
            && config.external_api.enabled
            && config.external_api.require_token
    },
    delete_blocked_detail: "Disable token authentication or the External API before deleting its token",
    reload_if_active: reload_external_api_if_active,
};

fn reload_external_api_if_active<'a>(
    state: &'a Arc<AppState>,
    config: &'a AppConfig,
    token: String,
) -> ReloadFuture<'a> {
    Box::pin(async move {
        if config.external_api.enabled && config.external_api.require_token {
            crate::app_ops::settings::reload_external_api_runtime(
                state,
                &config.external_api,
                Some(token),
            )
            .await?;
        }
        Ok(())
    })
}

pub(super) async fn token_status() -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_status(TOKEN_SPEC).await
}

pub(super) async fn runtime_status(
    State(state): State<Arc<AppState>>,
) -> Json<crate::external_api::ExternalApiRuntimeStatus> {
    Json(
        state
            .integrations
            .external_api_status
            .read()
            .expect("External API status lock")
            .clone(),
    )
}

pub(super) async fn token_write(
    State(state): State<Arc<AppState>>,
    Json(input): Json<TokenInput>,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_write(TOKEN_SPEC, state, input).await
}

pub(super) async fn token_delete(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_delete(TOKEN_SPEC, state).await
}
