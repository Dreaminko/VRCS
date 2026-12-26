use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;

use crate::config::AppConfig;
use crate::credentials;
use crate::lan_server::{
    DiscoveredLanServer, LanPairClaimResponse, LanPairRequestResponse, LanPairingPinStatus,
    LanServerRuntimeStatus,
};

use super::token_handlers::{self, ReloadFuture, RollbackTokenSpec, TokenInput};
use super::{ApiResult, SettingsContext, api_error};

pub(super) const TOKEN_SPEC: RollbackTokenSpec = RollbackTokenSpec {
    status: credentials::lan_server_token_status,
    read_stored_for_use: credentials::read_stored_lan_server_token_for_use,
    write: credentials::write_lan_server_token,
    delete: credentials::delete_lan_server_token,
    error_prefix: "lan_server",
    env_var: "VRCS_LAN_SERVER_TOKEN",
    lock_capture_control: false,
    delete_requires_token: |config| config.features.lan_server && config.lan_server.enabled,
    delete_blocked_detail: "Disable the LAN inference server before deleting its token",
    reload_if_active: reload_lan_server_if_active,
};

fn reload_lan_server_if_active<'a>(
    state: &'a SettingsContext,
    config: &'a AppConfig,
    token: String,
) -> ReloadFuture<'a> {
    Box::pin(async move {
        if config.lan_server.enabled {
            crate::app_ops::settings::reload_lan_server_runtime(
                state,
                &config.lan_server,
                Some(token),
            )
            .await?;
        }
        Ok(())
    })
}

#[derive(Deserialize)]
pub(super) struct PairRequestInput {
    base_url: String,
    tls_cert_sha256: String,
    #[serde(default)]
    client_name: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct PairWithPinInput {
    base_url: String,
    tls_cert_sha256: String,
    pin: String,
}

pub(super) async fn token_status() -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_status(TOKEN_SPEC).await
}

pub(super) async fn runtime_status(
    State(state): State<SettingsContext>,
) -> Json<LanServerRuntimeStatus> {
    let mut status = state
        .integrations
        .lan_server_status
        .read()
        .expect("LAN server status lock")
        .clone();
    if status.state == "running" {
        let server = state.integrations.lan_server.lock().await;
        if let Some(server) = server.as_ref() {
            status = server.status();
        }
    } else if status.cert_fingerprint.is_none() {
        status.cert_fingerprint =
            crate::lan_server::load_status_fingerprint(&state.config.config_path);
        status.lan_addresses = crate::lan_server::net::detect_lan_ipv4_addresses();
    }
    Json(status)
}

pub(super) async fn token_write(
    State(state): State<SettingsContext>,
    Json(input): Json<TokenInput>,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_write(TOKEN_SPEC, state, input).await
}

pub(super) async fn token_delete(
    State(state): State<SettingsContext>,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    token_handlers::token_delete(TOKEN_SPEC, state).await
}

pub(super) async fn discover() -> ApiResult<Json<Vec<DiscoveredLanServer>>> {
    crate::lan_server::discover_lan_servers(Duration::from_millis(1500))
        .await
        .map(Json)
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "lan_client.discover_failed",
                error,
            )
        })
}

pub(super) async fn pair_pin_status(
    State(state): State<SettingsContext>,
) -> Json<LanPairingPinStatus> {
    let server = state.integrations.lan_server.lock().await;
    Json(
        server
            .as_ref()
            .map(crate::lan_server::LanInferenceServer::pairing_pin_status)
            .unwrap_or_else(LanPairingPinStatus::inactive),
    )
}

pub(super) async fn pair_pin_create(
    State(state): State<SettingsContext>,
) -> ApiResult<Json<LanPairingPinStatus>> {
    let server = state.integrations.lan_server.lock().await;
    let Some(server) = server.as_ref() else {
        return Err(api_error(
            StatusCode::CONFLICT,
            "lan_server.not_running",
            "Start the LAN inference server before generating a pairing PIN",
        ));
    };
    server.create_pairing_pin().map(Json).map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "lan_pair.pin_failed",
            error,
        )
    })
}

pub(super) async fn pair_pin_cancel(
    State(state): State<SettingsContext>,
) -> Json<LanPairingPinStatus> {
    let server = state.integrations.lan_server.lock().await;
    if let Some(server) = server.as_ref() {
        server.cancel_pairing_pin();
    }
    Json(LanPairingPinStatus::inactive())
}

pub(super) async fn pair_request(
    State(state): State<SettingsContext>,
    Json(input): Json<PairRequestInput>,
) -> ApiResult<Json<LanPairRequestResponse>> {
    let client_name = local_client_name(&state, input.client_name.as_deref());
    crate::lan_server::client::request_pairing_pin(
        &input.base_url,
        &input.tls_cert_sha256,
        client_name.as_deref(),
    )
    .await
    .map(Json)
    .map_err(|(status, code, detail)| api_error(status, &code, detail))
}

pub(super) async fn pair_with_pin(
    Json(input): Json<PairWithPinInput>,
) -> ApiResult<Json<LanPairClaimResponse>> {
    crate::lan_server::client::claim_pairing_pin(
        &input.base_url,
        &input.tls_cert_sha256,
        &input.pin,
    )
    .await
    .map(Json)
    .map_err(|(status, code, detail)| api_error(status, &code, detail))
}

fn local_client_name(state: &SettingsContext, override_name: Option<&str>) -> Option<String> {
    if let Some(name) = override_name.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(name.to_owned());
    }
    let configured = state
        .config
        .config
        .read()
        .expect("config lock")
        .lan_server
        .node_name
        .trim()
        .to_owned();
    if !configured.is_empty() {
        return Some(configured);
    }
    os_hostname()
}

fn os_hostname() -> Option<String> {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
        if rc == 0 {
            let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            if let Ok(raw) = std::str::from_utf8(&buf[..len]) {
                let trimmed = raw.trim().trim_end_matches(".local");
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
        std::env::var("HOSTNAME")
            .ok()
            .map(|s| s.trim().trim_end_matches(".local").to_owned())
            .filter(|s| !s.is_empty())
    }
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}
