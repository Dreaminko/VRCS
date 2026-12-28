use super::shared::contains_control;
use crate::config::{
    ExternalApiConfig, LanDisplayConfig, LanServerConfig, McpConfig, ServerConfig, StorageConfig,
    VrcxConfig,
};

pub(super) fn validate_runtime(
    server: &ServerConfig,
    storage: &StorageConfig,
    external_api: &ExternalApiConfig,
    mcp: &McpConfig,
    lan_server: &LanServerConfig,
    lan_display: &LanDisplayConfig,
    vrcx: &VrcxConfig,
) -> Result<(), String> {
    if server.port == 0 {
        return Err("Port must be between 1 and 65535".into());
    }
    let external_host = external_api
        .host
        .parse::<std::net::IpAddr>()
        .map_err(|_| "External API host must be an IP address".to_string())?;
    if external_api.port == 0 {
        return Err("External API port must be between 1 and 65535".into());
    }
    if !external_host.is_loopback() && !external_api.require_token {
        return Err("External API token authentication is required outside loopback".into());
    }
    let mcp_host = mcp
        .host
        .parse::<std::net::IpAddr>()
        .map_err(|_| "MCP host must be an IP address".to_string())?;
    if mcp.port == 0 {
        return Err("MCP port must be between 1 and 65535".into());
    }
    if !mcp_host.is_loopback() && !mcp.require_token {
        return Err("MCP token authentication is required outside loopback".into());
    }
    if mcp.enabled && mcp.port == server.port {
        return Err("MCP port must differ from the Core server port".into());
    }
    if mcp.enabled && external_api.enabled && mcp.port == external_api.port {
        return Err("MCP port must differ from the External API port".into());
    }
    lan_server
        .host
        .parse::<std::net::IpAddr>()
        .map_err(|_| "LAN server host must be an IP address".to_string())?;
    if lan_server.port == 0 {
        return Err("LAN server port must be between 1 and 65535".into());
    }
    if lan_server.node_name.chars().count() > 64 || contains_control(&lan_server.node_name) {
        return Err(
            "LAN server node_name must not exceed 64 characters or contain control characters"
                .into(),
        );
    }
    if lan_server.enabled && lan_server.port == server.port {
        return Err("LAN server port must differ from the Core server port".into());
    }
    if lan_server.enabled && external_api.enabled && lan_server.port == external_api.port {
        return Err("LAN server port must differ from the External API port".into());
    }
    if lan_server.enabled && mcp.enabled && lan_server.port == mcp.port {
        return Err("LAN server port must differ from the MCP port".into());
    }
    lan_display
        .host
        .parse::<std::net::IpAddr>()
        .map_err(|_| "LAN display host must be an IP address".to_string())?;
    if lan_display.port == 0 {
        return Err("LAN display port must be between 1 and 65535".into());
    }
    if !(10..=500).contains(&lan_display.history_limit) {
        return Err("LAN display history_limit must be between 10 and 500".into());
    }
    if lan_display.enabled && lan_display.port == server.port {
        return Err("LAN display port must differ from the Core server port".into());
    }
    if lan_display.enabled && external_api.enabled && lan_display.port == external_api.port {
        return Err("LAN display port must differ from the External API port".into());
    }
    if lan_display.enabled && mcp.enabled && lan_display.port == mcp.port {
        return Err("LAN display port must differ from the MCP port".into());
    }
    if lan_display.enabled && lan_server.enabled && lan_display.port == lan_server.port {
        return Err("LAN display port must differ from the LAN server port".into());
    }
    if vrcx.port == 0 {
        return Err("VRCX-0 Integration API port must be between 1 and 65535".into());
    }
    const MIN_HISTORY_BYTES: u64 = 10 * 1024 * 1024;
    const MAX_HISTORY_BYTES: u64 = 10 * 1024 * 1024 * 1024;
    if !(MIN_HISTORY_BYTES..=MAX_HISTORY_BYTES).contains(&storage.subtitle_history_max_bytes) {
        return Err("subtitle_history_max_bytes must be between 10 MiB and 10 GiB".into());
    }
    if storage.model_directory.trim().is_empty() {
        return Err("Model storage path cannot be empty".into());
    }
    Ok(())
}

pub(super) fn validate_vrchat_player_id(vrchat_player_id: &str) -> Result<(), String> {
    if vrchat_player_id.chars().count() > 128 || contains_control(vrchat_player_id) {
        return Err(
            "vrchat_player_id must not exceed 128 characters or contain control characters".into(),
        );
    }
    Ok(())
}
