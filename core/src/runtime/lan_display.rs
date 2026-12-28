use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::watch;

use crate::config::LanDisplayConfig;

use super::AppState;

pub(crate) type LanDisplayBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize)]
pub struct LanDisplayRuntimeStatus {
    pub state: &'static str,
    pub address: Option<String>,
    pub lan_addresses: Vec<String>,
    pub connected_clients: usize,
    pub access_pin: Option<String>,
    pub qr_token: Option<String>,
    pub environment_override: bool,
    pub error: Option<String>,
}

impl LanDisplayRuntimeStatus {
    pub fn disabled() -> Self {
        Self {
            state: "disabled",
            address: None,
            lan_addresses: Vec::new(),
            connected_clients: 0,
            access_pin: None,
            qr_token: None,
            environment_override: false,
            error: None,
        }
    }

    pub fn failed(error: String) -> Self {
        Self {
            state: "failed",
            address: None,
            lan_addresses: Vec::new(),
            connected_clients: 0,
            access_pin: None,
            qr_token: None,
            environment_override: false,
            error: Some(error),
        }
    }
}

pub(crate) trait LanDisplayServerHandle: Send + Sync {
    fn address(&self) -> SocketAddr;
    fn status(&self) -> LanDisplayRuntimeStatus;
    fn rotate_secret(&self, secret: String, environment_override: bool) -> LanDisplayRuntimeStatus;
    fn sync_auth(&self, secret: Option<String>, environment_override: bool, require_auth: bool);
    fn stop(self: Box<Self>) -> LanDisplayBoxFuture<'static, ()>;
}

pub(crate) type LanDisplayReconfigureFn = Arc<
    dyn for<'a> Fn(
            &'a mut Option<Box<dyn LanDisplayServerHandle>>,
            &'a LanDisplayConfig,
            Arc<AppState>,
            Option<String>,
            bool,
            watch::Receiver<bool>,
        ) -> LanDisplayBoxFuture<'a, Result<(), String>>
        + Send
        + Sync,
>;
