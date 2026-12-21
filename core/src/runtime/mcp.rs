use std::any::Any;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::watch;

use crate::config::{AppConfig, McpConfig};

use super::AppState;

pub(crate) type McpBoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize)]
pub struct McpRuntimeStatus {
    pub state: &'static str,
    pub address: Option<String>,
    pub active_sessions: usize,
    pub active_tools: usize,
    pub error: Option<String>,
}

impl McpRuntimeStatus {
    pub fn disabled() -> Self {
        Self {
            state: "disabled",
            address: None,
            active_sessions: 0,
            active_tools: 0,
            error: None,
        }
    }

    pub fn running(address: SocketAddr, active_tools: usize) -> Self {
        Self {
            state: "running",
            address: Some(address.to_string()),
            active_sessions: 0,
            active_tools,
            error: None,
        }
    }

    pub fn failed(error: String) -> Self {
        Self {
            state: "failed",
            address: None,
            active_sessions: 0,
            active_tools: 0,
            error: Some(error),
        }
    }
}

pub(crate) trait McpServerHandle: Send + Sync {
    fn address(&self) -> SocketAddr;
    fn active_sessions(&self) -> McpBoxFuture<'_, usize>;
    fn active_tools(&self, config: &AppConfig) -> usize;
    fn stop(self: Box<Self>) -> McpBoxFuture<'static, ()>;
    fn into_any(self: Box<Self>) -> Box<dyn Any + Send>;
}

pub(crate) type McpReconfigureFn = Arc<
    dyn for<'a> Fn(
            &'a mut Option<Box<dyn McpServerHandle>>,
            &'a McpConfig,
            Arc<AppState>,
            Option<String>,
            watch::Receiver<bool>,
        ) -> McpBoxFuture<'a, Result<(), String>>
        + Send
        + Sync,
>;
