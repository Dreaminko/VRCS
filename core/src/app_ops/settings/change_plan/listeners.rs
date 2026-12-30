use std::future::Future;
use std::sync::Arc;

use ring::rand::{SecureRandom, SystemRandom};

use crate::app_ops::chatbox::osc_inbound_callback;
use crate::app_ops::{AppOpError, AppOpErrorKind, AppOpResult};
use crate::config::{
    AppConfig, ExternalApiConfig, LanDisplayConfig, LanServerConfig, McpConfig, OscConfig,
};
use crate::credentials;
use crate::external_api::ExternalApiRuntimeStatus;
use crate::lan_display::LanDisplayRuntimeStatus;
use crate::lan_server::LanServerRuntimeStatus;
use crate::runtime::{AppState, McpRuntimeStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListenerKind {
    ExternalApi,
    Mcp,
    LanServer,
    OscInbound,
    LanDisplay,
}

impl ListenerKind {
    const ALL: [Self; 5] = [
        Self::ExternalApi,
        Self::Mcp,
        Self::LanServer,
        Self::OscInbound,
        Self::LanDisplay,
    ];

    fn index(self) -> usize {
        match self {
            Self::ExternalApi => 0,
            Self::Mcp => 1,
            Self::LanServer => 2,
            Self::OscInbound => 3,
            Self::LanDisplay => 4,
        }
    }

    fn changed(self, current: &AppConfig, candidate: &AppConfig) -> bool {
        match self {
            Self::ExternalApi => current.external_api != candidate.external_api,
            Self::Mcp => current.mcp != candidate.mcp,
            Self::LanServer => current.lan_server != candidate.lan_server,
            Self::OscInbound => {
                current.osc.inbound != candidate.osc.inbound
                    || (candidate.osc.inbound.enabled && current.osc.port != candidate.osc.port)
            }
            Self::LanDisplay => current.lan_display != candidate.lan_display,
        }
    }

    fn reload_error_code(self) -> &'static str {
        match self {
            Self::ExternalApi => "settings.external_api_reload_failed",
            Self::Mcp => "settings.mcp_reload_failed",
            Self::LanServer => "settings.lan_server_reload_failed",
            Self::OscInbound => "settings.osc_inbound_reload_failed",
            Self::LanDisplay => "settings.lan_display_reload_failed",
        }
    }

    fn token_spec(self, config: &AppConfig) -> Option<TokenSpec> {
        match self {
            Self::ExternalApi => Some(TokenSpec {
                required: config.external_api.enabled && config.external_api.require_token,
                reader: credentials::read_external_api_token,
                fallback_code: "external_api.token_status_failed",
            }),
            Self::Mcp => Some(TokenSpec {
                required: config.mcp.enabled && config.mcp.require_token,
                reader: credentials::read_mcp_token,
                fallback_code: "mcp.token_status_failed",
            }),
            Self::LanServer => Some(TokenSpec {
                required: config.lan_server.enabled,
                reader: credentials::read_lan_server_token,
                fallback_code: "lan_server.token_status_failed",
            }),
            Self::OscInbound | Self::LanDisplay => None,
        }
    }

    async fn apply(self, state: &Arc<AppState>, config: &AppConfig) -> AppOpResult<()> {
        let token = match self.token_spec(config) {
            Some(spec) => read_optional_token_for_apply(spec).await?,
            None => None,
        };
        self.reload_runtime(state, config, token)
            .await
            .map_err(|error| {
                AppOpError::new(AppOpErrorKind::Conflict, self.reload_error_code(), error)
            })
    }

    async fn rollback(self, state: &Arc<AppState>, config: &AppConfig) -> Result<(), String> {
        let token = match self.token_spec(config) {
            Some(spec) => read_optional_token(spec).await?,
            None => None,
        };
        self.reload_runtime(state, config, token).await
    }

    async fn reload_runtime(
        self,
        state: &Arc<AppState>,
        config: &AppConfig,
        token: Option<String>,
    ) -> Result<(), String> {
        match self {
            Self::ExternalApi => {
                reload_external_api_runtime(state, &config.external_api, token).await
            }
            Self::Mcp => reload_mcp_runtime(state, &config.mcp, token).await,
            Self::LanServer => reload_lan_server_runtime(state, &config.lan_server, token).await,
            Self::OscInbound => reload_osc_inbound_runtime(state, &config.osc).await,
            Self::LanDisplay => {
                let (secret, env_override) = resolve_lan_display_secret(&config.lan_display).await;
                reload_lan_display_runtime(state, &config.lan_display, secret, env_override).await
            }
        }
    }
}

#[derive(Clone, Copy)]
struct TokenSpec {
    required: bool,
    reader: fn() -> Result<Option<String>, String>,
    fallback_code: &'static str,
}

async fn read_optional_token(spec: TokenSpec) -> Result<Option<String>, String> {
    if spec.required {
        credentials::blocking(spec.reader).await
    } else {
        Ok(None)
    }
}

async fn read_optional_token_for_apply(spec: TokenSpec) -> AppOpResult<Option<String>> {
    read_optional_token(spec).await.map_err(|error| {
        AppOpError::new(
            AppOpErrorKind::Internal,
            credentials::error_reason_code(&error).unwrap_or(spec.fallback_code),
            error,
        )
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ListenerState {
    reload: bool,
    applied: bool,
}

pub(super) struct ListenerChanges {
    states: [ListenerState; ListenerKind::ALL.len()],
}

impl ListenerChanges {
    pub(super) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        let mut states = [ListenerState::default(); ListenerKind::ALL.len()];
        for kind in ListenerKind::ALL {
            states[kind.index()].reload = kind.changed(current, candidate);
        }
        Self { states }
    }

    pub(super) async fn apply(
        &mut self,
        state: &Arc<AppState>,
        candidate: &AppConfig,
    ) -> AppOpResult<()> {
        self.apply_with(|kind| kind.apply(state, candidate)).await
    }

    pub(super) async fn rollback(
        &mut self,
        state: &Arc<AppState>,
        previous: &AppConfig,
    ) -> Result<(), String> {
        self.rollback_with(|kind| kind.rollback(state, previous))
            .await
    }

    async fn apply_with<F, Fut>(&mut self, mut apply_fn: F) -> AppOpResult<()>
    where
        F: FnMut(ListenerKind) -> Fut,
        Fut: Future<Output = AppOpResult<()>>,
    {
        for kind in ListenerKind::ALL {
            let entry = &mut self.states[kind.index()];
            if !entry.reload {
                continue;
            }
            apply_fn(kind).await?;
            entry.applied = true;
        }
        Ok(())
    }

    async fn rollback_with<F, Fut>(&mut self, mut rollback_fn: F) -> Result<(), String>
    where
        F: FnMut(ListenerKind) -> Fut,
        Fut: Future<Output = Result<(), String>>,
    {
        let mut errors = Vec::new();
        for kind in ListenerKind::ALL.into_iter().rev() {
            let entry = &mut self.states[kind.index()];
            if !entry.applied {
                continue;
            }
            match rollback_fn(kind).await {
                Ok(()) => entry.applied = false,
                Err(error) => errors.push(error),
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

pub(crate) async fn reload_external_api_runtime(
    state: &Arc<AppState>,
    config: &ExternalApiConfig,
    token: Option<String>,
) -> Result<(), String> {
    let mut server = state.integrations.external_api_server.lock().await;
    let result = crate::external_api::reconfigure(
        &mut server,
        config,
        state.integrations.domain_events.clone(),
        token,
        state.integrations.shutdown.clone(),
    )
    .await;
    let status = match server.as_ref() {
        Some(server) => ExternalApiRuntimeStatus::running(server.address),
        None if config.enabled => ExternalApiRuntimeStatus::failed(
            result
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "External API listener is unavailable".into()),
        ),
        None => ExternalApiRuntimeStatus::disabled(),
    };
    *state
        .integrations
        .external_api_status
        .write()
        .expect("External API status lock") = status;
    result
}

pub(crate) async fn reload_mcp_runtime(
    state: &Arc<AppState>,
    config: &McpConfig,
    token: Option<String>,
) -> Result<(), String> {
    let mut server = state.integrations.mcp_server.lock().await;
    let result = state
        .integrations
        .reconfigure_mcp(
            &mut server,
            config,
            Arc::clone(state),
            token,
            state.integrations.shutdown.clone(),
        )
        .await;
    let status = match server.as_ref() {
        Some(server) => {
            let active_tools = server.active_tools(&AppConfig {
                mcp: config.clone(),
                ..Default::default()
            });
            McpRuntimeStatus::running(server.address(), active_tools)
        }
        None if config.enabled => McpRuntimeStatus::failed(
            result
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "MCP listener is unavailable".into()),
        ),
        None => McpRuntimeStatus::disabled(),
    };
    *state
        .integrations
        .mcp_status
        .write()
        .expect("MCP status lock") = status;
    result
}

pub(crate) async fn reload_lan_server_runtime(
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

async fn reload_osc_inbound_runtime(
    state: &Arc<AppState>,
    config: &OscConfig,
) -> Result<(), String> {
    let mut server = state.integrations.osc_inbound_server.lock().await;
    crate::osc::inbound::reconfigure(
        &mut server,
        config,
        osc_inbound_callback(Arc::clone(state)),
        Arc::clone(&state.integrations.osc_inbound_status),
        state.integrations.shutdown.clone(),
    )
    .await
}

pub(crate) async fn resolve_lan_display_secret(
    config: &LanDisplayConfig,
) -> (Option<String>, bool) {
    if !config.enabled || !config.require_auth {
        return (None, false);
    }
    let env_override = credentials::blocking(credentials::lan_display_secret_status)
        .await
        .is_ok_and(|status| status.environment_override);
    if let Ok(Some(existing)) = credentials::blocking(credentials::read_lan_display_secret).await {
        return (Some(existing), env_override);
    }
    let generated = generate_random_secret();
    let to_store = generated.clone();
    if let Err(error) =
        credentials::blocking(move || credentials::write_lan_display_secret(&to_store)).await
    {
        tracing::warn!(%error, "LAN display secret could not be persisted in keyring; using session secret");
    }
    (Some(generated), false)
}

pub(crate) fn generate_random_secret() -> String {
    let mut bytes = [0u8; 32];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        let fallback = uuid::Uuid::new_v4();
        let fallback2 = uuid::Uuid::new_v4();
        bytes[..16].copy_from_slice(fallback.as_bytes());
        bytes[16..].copy_from_slice(fallback2.as_bytes());
    }
    crate::hex_lower(bytes)
}

async fn reload_lan_display_runtime(
    state: &Arc<AppState>,
    config: &LanDisplayConfig,
    secret: Option<String>,
    environment_override: bool,
) -> Result<(), String> {
    let mut server = state.integrations.lan_display_server.lock().await;
    let result = crate::lan_display::reconfigure(
        &mut server,
        config,
        Arc::clone(state),
        secret,
        environment_override,
        state.integrations.shutdown.clone(),
    )
    .await;
    let status = match server.as_ref() {
        Some(server) => server.status(),
        None if config.enabled => LanDisplayRuntimeStatus::failed(
            result
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "LAN display listener is unavailable".into()),
        ),
        None => LanDisplayRuntimeStatus::disabled(),
    };
    *state
        .integrations
        .lan_display_status
        .write()
        .expect("LAN display status lock") = status;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reload_flags(changes: &ListenerChanges) -> [bool; ListenerKind::ALL.len()] {
        changes.states.map(|entry| entry.reload)
    }

    fn applied_flags(changes: &ListenerChanges) -> [bool; ListenerKind::ALL.len()] {
        changes.states.map(|entry| entry.applied)
    }

    #[test]
    fn between_detects_each_listener_and_osc_port_when_inbound_enabled() {
        let current = AppConfig::default();
        assert_eq!(
            reload_flags(&ListenerChanges::between(&current, &current)),
            [false, false, false, false, false]
        );

        let mut external_changed = current.clone();
        external_changed.external_api.enabled = !current.external_api.enabled;
        assert_eq!(
            reload_flags(&ListenerChanges::between(&current, &external_changed)),
            [true, false, false, false, false]
        );

        let mut mcp_changed = current.clone();
        mcp_changed.mcp.enabled = !current.mcp.enabled;
        assert_eq!(
            reload_flags(&ListenerChanges::between(&current, &mcp_changed)),
            [false, true, false, false, false]
        );

        let mut lan_changed = current.clone();
        lan_changed.lan_server.enabled = !current.lan_server.enabled;
        assert_eq!(
            reload_flags(&ListenerChanges::between(&current, &lan_changed)),
            [false, false, true, false, false]
        );

        let mut osc_inbound_changed = current.clone();
        osc_inbound_changed.osc.inbound.enabled = !current.osc.inbound.enabled;
        assert_eq!(
            reload_flags(&ListenerChanges::between(&current, &osc_inbound_changed)),
            [false, false, false, true, false]
        );

        let mut lan_display_changed = current.clone();
        lan_display_changed.lan_display.enabled = !current.lan_display.enabled;
        assert_eq!(
            reload_flags(&ListenerChanges::between(&current, &lan_display_changed)),
            [false, false, false, false, true]
        );

        // Changing osc.port while inbound is disabled does not reload osc_inbound.
        let mut osc_port_disabled = current.clone();
        osc_port_disabled.osc.inbound.enabled = false;
        let mut osc_port_disabled_next = osc_port_disabled.clone();
        osc_port_disabled_next.osc.port += 1;
        assert_eq!(
            reload_flags(&ListenerChanges::between(
                &osc_port_disabled,
                &osc_port_disabled_next
            )),
            [false, false, false, false, false]
        );

        // Changing osc.port while inbound is enabled reloads osc_inbound.
        let mut osc_port_enabled = current.clone();
        osc_port_enabled.osc.inbound.enabled = true;
        let mut osc_port_enabled_next = osc_port_enabled.clone();
        osc_port_enabled_next.osc.port += 1;
        assert_eq!(
            reload_flags(&ListenerChanges::between(
                &osc_port_enabled,
                &osc_port_enabled_next
            )),
            [false, false, false, true, false]
        );
    }

    #[tokio::test]
    async fn apply_runs_in_forward_order_and_rollback_runs_in_reverse_order() {
        let mut changes = ListenerChanges {
            states: [ListenerState {
                reload: true,
                applied: false,
            }; ListenerKind::ALL.len()],
        };

        let mut apply_order = Vec::new();
        changes
            .apply_with(|kind| {
                apply_order.push(kind);
                async { Ok(()) }
            })
            .await
            .unwrap();
        assert_eq!(
            apply_order,
            vec![
                ListenerKind::ExternalApi,
                ListenerKind::Mcp,
                ListenerKind::LanServer,
                ListenerKind::OscInbound,
                ListenerKind::LanDisplay,
            ]
        );
        assert_eq!(applied_flags(&changes), [true, true, true, true, true]);

        let mut rollback_order = Vec::new();
        changes
            .rollback_with(|kind| {
                rollback_order.push(kind);
                async { Ok(()) }
            })
            .await
            .unwrap();
        assert_eq!(
            rollback_order,
            vec![
                ListenerKind::LanDisplay,
                ListenerKind::OscInbound,
                ListenerKind::LanServer,
                ListenerKind::Mcp,
                ListenerKind::ExternalApi,
            ]
        );
        assert_eq!(applied_flags(&changes), [false, false, false, false, false]);
    }

    #[tokio::test]
    async fn partial_apply_failure_rolls_back_only_applied_listeners_and_collects_all_errors() {
        let mut changes = ListenerChanges {
            states: [ListenerState {
                reload: true,
                applied: false,
            }; ListenerKind::ALL.len()],
        };

        let mut apply_order = Vec::new();
        let error = changes
            .apply_with(|kind| {
                apply_order.push(kind);
                async move {
                    if kind == ListenerKind::LanServer {
                        Err(AppOpError::new(
                            AppOpErrorKind::Conflict,
                            kind.reload_error_code(),
                            "bind failed",
                        ))
                    } else {
                        Ok(())
                    }
                }
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, AppOpErrorKind::Conflict);
        assert_eq!(error.code, "settings.lan_server_reload_failed");
        assert_eq!(
            apply_order,
            vec![
                ListenerKind::ExternalApi,
                ListenerKind::Mcp,
                ListenerKind::LanServer,
            ]
        );
        assert_eq!(applied_flags(&changes), [true, true, false, false, false]);

        let mut rollback_order = Vec::new();
        let rollback_err = changes
            .rollback_with(|kind| {
                rollback_order.push(kind);
                async move {
                    match kind {
                        ListenerKind::Mcp => Err("mcp rollback failed".into()),
                        ListenerKind::ExternalApi => Err("external_api rollback failed".into()),
                        _ => Ok(()),
                    }
                }
            })
            .await
            .unwrap_err();
        assert_eq!(
            rollback_order,
            vec![ListenerKind::Mcp, ListenerKind::ExternalApi]
        );
        assert_eq!(
            rollback_err,
            "mcp rollback failed; external_api rollback failed"
        );
        // Failed rollbacks keep their applied flag set so callers know they were not restored.
        assert_eq!(applied_flags(&changes), [true, true, false, false, false]);

        // A subsequent successful rollback clears the applied flags.
        changes.rollback_with(|_| async { Ok(()) }).await.unwrap();
        assert_eq!(applied_flags(&changes), [false, false, false, false, false]);
    }
}
