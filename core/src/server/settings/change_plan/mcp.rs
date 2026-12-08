use axum::http::StatusCode;

use crate::config::{AppConfig, McpConfig};
use crate::credentials;

use super::super::super::{ApiResult, SettingsContext, api_error};

pub(super) struct McpChange {
    reload: bool,
    applied: bool,
}

impl McpChange {
    pub(super) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        Self {
            reload: current.mcp != candidate.mcp,
            applied: false,
        }
    }

    pub(super) async fn apply(
        &mut self,
        state: &SettingsContext,
        candidate: &AppConfig,
    ) -> ApiResult<()> {
        if !self.reload {
            return Ok(());
        }
        let token = read_mcp_token(&candidate.mcp).await?;
        reload_mcp_runtime(state, &candidate.mcp, token)
            .await
            .map_err(|error| {
                api_error(StatusCode::CONFLICT, "settings.mcp_reload_failed", error)
            })?;
        self.applied = true;
        Ok(())
    }

    pub(super) async fn rollback(
        &mut self,
        state: &SettingsContext,
        previous: &AppConfig,
    ) -> Result<(), String> {
        if !self.applied {
            return Ok(());
        }
        let token = if previous.mcp.enabled && previous.mcp.require_token {
            credentials::blocking(credentials::read_mcp_token).await?
        } else {
            None
        };
        reload_mcp_runtime(state, &previous.mcp, token).await?;
        self.applied = false;
        Ok(())
    }
}

async fn read_mcp_token(config: &McpConfig) -> ApiResult<Option<String>> {
    if config.enabled && config.require_token {
        credentials::blocking(credentials::read_mcp_token)
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    credentials::error_reason_code(&error).unwrap_or("mcp.token_status_failed"),
                    error,
                )
            })
    } else {
        Ok(None)
    }
}

pub(super) async fn reload_mcp_runtime(
    state: &SettingsContext,
    config: &McpConfig,
    token: Option<String>,
) -> Result<(), String> {
    let app_state = state
        .integrations
        .app_state()
        .ok_or_else(|| "VRCS Core state is unavailable for MCP reconfiguration".to_string())?;
    let mut server = state.integrations.mcp_server.lock().await;
    let result = crate::mcp::reconfigure(
        &mut server,
        config,
        app_state,
        token,
        state.integrations.shutdown.clone(),
    )
    .await;
    let status = match server.as_ref() {
        Some(server) => crate::mcp::McpRuntimeStatus::running(server.address, config),
        None if config.enabled => crate::mcp::McpRuntimeStatus::failed(
            result
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "MCP listener is unavailable".into()),
        ),
        None => crate::mcp::McpRuntimeStatus::disabled(),
    };
    *state
        .integrations
        .mcp_status
        .write()
        .expect("MCP status lock") = status;
    result
}
