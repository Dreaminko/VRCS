use std::sync::Arc;

use crate::app_ops::{AppOpError, AppOpErrorKind, AppOpResult};
use crate::config::{AppConfig, LanServerConfig};
use crate::credentials;
use crate::lan_server::LanServerRuntimeStatus;
use crate::runtime::AppState;

pub(super) struct LanServerChange {
    reload: bool,
    applied: bool,
}

impl LanServerChange {
    pub(super) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        Self {
            reload: current.lan_server != candidate.lan_server,
            applied: false,
        }
    }

    pub(super) async fn apply(
        &mut self,
        state: &Arc<AppState>,
        candidate: &AppConfig,
    ) -> AppOpResult<()> {
        if !self.reload {
            return Ok(());
        }
        let token = if candidate.lan_server.enabled {
            credentials::blocking(credentials::read_lan_server_token)
                .await
                .map_err(|error| {
                    AppOpError::new(
                        AppOpErrorKind::Internal,
                        credentials::error_reason_code(&error)
                            .unwrap_or("lan_server.token_status_failed"),
                        error,
                    )
                })?
        } else {
            None
        };
        reload_lan_server_runtime(state, &candidate.lan_server, token)
            .await
            .map_err(|error| {
                AppOpError::new(
                    AppOpErrorKind::Conflict,
                    "settings.lan_server_reload_failed",
                    error,
                )
            })?;
        self.applied = true;
        Ok(())
    }

    pub(super) async fn rollback(
        &mut self,
        state: &Arc<AppState>,
        previous: &AppConfig,
    ) -> Result<(), String> {
        if !self.applied {
            return Ok(());
        }
        let token = if previous.lan_server.enabled {
            credentials::blocking(credentials::read_lan_server_token).await?
        } else {
            None
        };
        reload_lan_server_runtime(state, &previous.lan_server, token).await?;
        self.applied = false;
        Ok(())
    }
}

pub(super) async fn reload_lan_server_runtime(
    state: &Arc<AppState>,
    config: &LanServerConfig,
    token: Option<String>,
) -> Result<(), String> {
    let mut server = state.integrations.lan_server.lock().await;
    let result = crate::lan_server::reconfigure(
        &mut server,
        config,
        state.lan_server_deps(),
        token,
        state.integrations.shutdown.clone(),
    )
    .await;
    let status = match server.as_ref() {
        Some(server) => server.status(),
        None if config.enabled => LanServerRuntimeStatus::failed(
            result
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "LAN server listener is unavailable".into()),
        ),
        None => LanServerRuntimeStatus::disabled(),
    };
    *state
        .integrations
        .lan_server_status
        .write()
        .expect("LAN server status lock") = status;
    result
}
