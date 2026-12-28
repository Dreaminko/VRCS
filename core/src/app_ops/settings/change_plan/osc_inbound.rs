use std::sync::Arc;

use crate::app_ops::chatbox::osc_inbound_callback;
use crate::app_ops::{AppOpError, AppOpErrorKind, AppOpResult};
use crate::config::AppConfig;
use crate::runtime::AppState;

pub(super) struct OscInboundChange {
    reload: bool,
    applied: bool,
}

impl OscInboundChange {
    pub(super) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        Self {
            reload: current.osc.inbound != candidate.osc.inbound
                || (candidate.osc.inbound.enabled && current.osc.port != candidate.osc.port),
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
        let mut server = state.integrations.osc_inbound_server.lock().await;
        crate::osc::inbound::reconfigure(
            &mut server,
            &candidate.osc,
            osc_inbound_callback(Arc::clone(state)),
            Arc::clone(&state.integrations.osc_inbound_status),
            state.integrations.shutdown.clone(),
        )
        .await
        .map_err(|error| {
            AppOpError::new(
                AppOpErrorKind::Conflict,
                "settings.osc_inbound_reload_failed",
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
        let mut server = state.integrations.osc_inbound_server.lock().await;
        crate::osc::inbound::reconfigure(
            &mut server,
            &previous.osc,
            osc_inbound_callback(Arc::clone(state)),
            Arc::clone(&state.integrations.osc_inbound_status),
            state.integrations.shutdown.clone(),
        )
        .await
        .map(|()| {
            self.applied = false;
        })
    }
}
