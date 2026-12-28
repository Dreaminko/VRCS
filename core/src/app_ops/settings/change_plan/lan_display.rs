use std::sync::Arc;

use ring::rand::{SecureRandom, SystemRandom};

use crate::app_ops::{AppOpError, AppOpErrorKind, AppOpResult};
use crate::config::{AppConfig, LanDisplayConfig};
use crate::credentials;
use crate::runtime::{AppState, LanDisplayRuntimeStatus};

pub(super) struct LanDisplayChange {
    reload: bool,
    applied: bool,
}

impl LanDisplayChange {
    pub(super) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        Self {
            reload: current.lan_display != candidate.lan_display,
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
        let (secret, env_override) = resolve_lan_display_secret(&candidate.lan_display).await;
        reload_lan_display_runtime(state, &candidate.lan_display, secret, env_override)
            .await
            .map_err(|error| {
                AppOpError::new(
                    AppOpErrorKind::Conflict,
                    "settings.lan_display_reload_failed",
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
        let (secret, env_override) = resolve_lan_display_secret(&previous.lan_display).await;
        reload_lan_display_runtime(state, &previous.lan_display, secret, env_override).await?;
        self.applied = false;
        Ok(())
    }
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

pub(crate) async fn reload_lan_display_runtime(
    state: &Arc<AppState>,
    config: &LanDisplayConfig,
    secret: Option<String>,
    environment_override: bool,
) -> Result<(), String> {
    let mut server = state.integrations.lan_display_server.lock().await;
    let result = state
        .integrations
        .reconfigure_lan_display(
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
