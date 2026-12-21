use std::sync::Arc;

use axum::extract::FromRef;

use crate::runtime::{
    AppState, CaptureContext, ContentState, HealthContext, IntegrationState, ModelContext,
    OutputContext, RealtimeContext, ServiceContext, SettingsContext,
};

impl FromRef<Arc<AppState>> for ContentState {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self(Arc::clone(&state.content))
    }
}

impl FromRef<Arc<AppState>> for IntegrationState {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self(Arc::clone(&state.integrations))
    }
}

impl FromRef<Arc<AppState>> for CaptureContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self::from_app(state)
    }
}

impl FromRef<Arc<AppState>> for SettingsContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self::from_app(state)
    }
}

impl FromRef<Arc<AppState>> for ServiceContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self::from_app(state)
    }
}

impl FromRef<Arc<AppState>> for ModelContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self {
            capture: Arc::clone(&state.capture),
        }
    }
}

impl FromRef<Arc<AppState>> for OutputContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self {
            content: Arc::clone(&state.content),
            integrations: Arc::clone(&state.integrations),
        }
    }
}

impl FromRef<Arc<AppState>> for RealtimeContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self {
            config: Arc::clone(&state.config),
            capture: Arc::clone(&state.capture),
            content: Arc::clone(&state.content),
            integrations: Arc::clone(&state.integrations),
        }
    }
}

impl FromRef<Arc<AppState>> for HealthContext {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self::from_app(state)
    }
}
