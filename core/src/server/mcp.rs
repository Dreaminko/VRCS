use std::sync::Arc;

use axum::Json;
use axum::extract::State;

use crate::config::AppConfig;
use crate::credentials;

use super::token_handlers::{self, ReloadFuture, RollbackTokenSpec, TokenInput};
use super::{ApiResult, AppState};

pub(super) const TOKEN_SPEC: RollbackTokenSpec = RollbackTokenSpec {
    status: credentials::mcp_token_status,
    read_stored_for_use: credentials::read_stored_mcp_token_for_use,
    write: credentials::write_mcp_token,
    delete: credentials::delete_mcp_token,
    error_prefix: "mcp",
    env_var: "VRCS_MCP_TOKEN",
    lock_capture_control: true,
    delete_requires_token: |config| {
        config.features.mcp && config.mcp.enabled && config.mcp.require_token
    },
    delete_blocked_detail: "Disable token authentication or the MCP server before deleting its token",
    reload_if_active: reload_mcp_if_active,
};

fn reload_mcp_if_active<'a>(
    state: &'a Arc<AppState>,
    config: &'a AppConfig,
    token: String,
) -> ReloadFuture<'a> {
    Box::pin(async move {
        if config.mcp.enabled && config.mcp.require_token {
            crate::app_ops::settings::reload_mcp_runtime(state, &config.mcp, Some(token)).await?;
        }
        Ok(())
    })
}

pub(super) async fn token_status() -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_status(TOKEN_SPEC).await
}

pub(super) async fn runtime_status(
    State(state): State<Arc<AppState>>,
) -> Json<crate::runtime::McpRuntimeStatus> {
    let mut status = state
        .integrations
        .mcp_status
        .read()
        .expect("MCP status lock")
        .clone();
    if status.state == "running" {
        let cfg =
            crate::config::apply_feature_gates(&state.config.config.read().expect("config lock"));
        let server = state.integrations.mcp_server.lock().await;
        if let Some(server) = server.as_ref() {
            status.active_sessions = server.active_sessions().await;
            status.active_tools = server.active_tools(&cfg);
        }
    }
    Json(status)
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
