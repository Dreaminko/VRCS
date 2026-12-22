use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;

use crate::credentials;

use super::{ApiResult, SettingsContext, api_error};

#[derive(Deserialize)]
pub(super) struct TokenInput {
    token: String,
}

pub(super) async fn token_status() -> ApiResult<Json<credentials::CredentialStatus>> {
    credentials::blocking(credentials::mcp_token_status)
        .await
        .map(Json)
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                credentials::error_reason_code(&error).unwrap_or("mcp.token_status_failed"),
                error,
            )
        })
}

pub(super) async fn runtime_status(
    State(state): State<SettingsContext>,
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
    State(state): State<SettingsContext>,
    Json(input): Json<TokenInput>,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        // Restarting the MCP server cancels its running tool calls; wait out a capture change.
        let _capture_control = state.capture.capture_control.lock().await;
        let current = credentials::blocking(credentials::mcp_token_status)
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    credentials::error_reason_code(&error).unwrap_or("mcp.token_status_failed"),
                    error,
                )
            })?;
        if current.environment_override {
            return Err(api_error(
                StatusCode::CONFLICT,
                "mcp.token_environment_override",
                "VRCS_MCP_TOKEN overrides stored credentials",
            ));
        }
        let previous = credentials::blocking(credentials::read_stored_mcp_token_for_use)
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    credentials::error_reason_code(&error).unwrap_or("mcp.token_status_failed"),
                    error,
                )
            })?;
        let token = input.token.trim().to_string();
        let stored_token = token.clone();
        credentials::blocking(move || credentials::write_mcp_token(&stored_token))
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    credentials::error_reason_code(&error).unwrap_or("mcp.token_invalid"),
                    error,
                )
            })?;

        let config =
            crate::config::apply_feature_gates(&state.config.config.read().expect("config lock"))
                .mcp;
        if config.enabled
            && config.require_token
            && let Err(error) =
                super::settings::reload_mcp_runtime(&state, &config, Some(token)).await
        {
            if let Err(recovery) = restore_token(previous).await {
                return Err(api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "settings.rollback_failed",
                    format!("{error}; token rollback failed: {recovery}"),
                ));
            }
            return Err(api_error(
                StatusCode::CONFLICT,
                "mcp.token_reload_failed",
                error,
            ));
        }
        token_status().await
    })
    .await
    .map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "credentials.task_failed",
            error,
        )
    })?
}

pub(super) async fn token_delete(
    State(state): State<SettingsContext>,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        let token_required = {
            let config = state.config.config.read().expect("config lock");
            config.features.mcp && config.mcp.enabled && config.mcp.require_token
        };
        if token_required {
            return Err(api_error(
                StatusCode::CONFLICT,
                "mcp.token_required",
                "Disable token authentication or the MCP server before deleting its token",
            ));
        }
        let current = credentials::blocking(credentials::mcp_token_status)
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    credentials::error_reason_code(&error).unwrap_or("mcp.token_status_failed"),
                    error,
                )
            })?;
        if current.environment_override {
            return Err(api_error(
                StatusCode::CONFLICT,
                "mcp.token_environment_override",
                "VRCS_MCP_TOKEN overrides stored credentials",
            ));
        }
        credentials::blocking(credentials::delete_mcp_token)
            .await
            .map_err(|error| {
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    credentials::error_reason_code(&error).unwrap_or("mcp.token_delete_failed"),
                    error,
                )
            })?;
        token_status().await
    })
    .await
    .map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "credentials.task_failed",
            error,
        )
    })?
}

async fn restore_token(previous: Option<String>) -> Result<(), String> {
    credentials::blocking(move || match previous {
        Some(token) => credentials::write_mcp_token(&token),
        None => credentials::delete_mcp_token(),
    })
    .await
}
