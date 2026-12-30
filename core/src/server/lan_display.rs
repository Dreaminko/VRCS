use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::app_ops::settings::generate_lan_display_secret;
use crate::credentials;
use crate::lan_display::LanDisplayRuntimeStatus;

use super::{ApiResult, AppState, api_error};

pub(super) async fn runtime_status(
    State(state): State<Arc<AppState>>,
) -> Json<LanDisplayRuntimeStatus> {
    let server = state.integrations.lan_display_server.lock().await;
    if let Some(server) = server.as_ref() {
        let status = server.status();
        *state
            .integrations
            .lan_display_status
            .write()
            .expect("LAN display status lock") = status.clone();
        return Json(status);
    }
    drop(server);

    let mut status = state
        .integrations
        .lan_display_status
        .read()
        .expect("LAN display status lock")
        .clone();
    status.lan_addresses = crate::lan_server::net::detect_lan_ipv4_addresses();
    status.environment_override = credentials::blocking(credentials::lan_display_secret_status)
        .await
        .is_ok_and(|st| st.environment_override);
    Json(status)
}

pub(super) async fn reset_auth(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<LanDisplayRuntimeStatus>> {
    let cred_status = credentials::blocking(credentials::lan_display_secret_status)
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                credentials::error_reason_code(&error)
                    .unwrap_or("lan_display.secret_status_failed"),
                error,
            )
        })?;
    if cred_status.environment_override {
        return Err(api_error(
            StatusCode::CONFLICT,
            "lan_display.environment_override",
            "Cannot reset access code while VRCS_LAN_DISPLAY_TOKEN is set",
        ));
    }

    let new_secret = generate_lan_display_secret();
    let to_store = new_secret.clone();
    if let Err(error) =
        credentials::blocking(move || credentials::write_lan_display_secret(&to_store)).await
    {
        tracing::warn!(%error, "Failed to persist rotated LAN display secret in keyring");
    }

    let server = state.integrations.lan_display_server.lock().await;
    let status = if let Some(server) = server.as_ref() {
        let updated = server.rotate_secret(new_secret, false);
        *state
            .integrations
            .lan_display_status
            .write()
            .expect("LAN display status lock") = updated.clone();
        updated
    } else {
        let mut current = state
            .integrations
            .lan_display_status
            .read()
            .expect("LAN display status lock")
            .clone();
        current.lan_addresses = crate::lan_server::net::detect_lan_ipv4_addresses();
        current
    };
    Ok(Json(status))
}
