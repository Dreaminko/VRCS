use crate::config::AppConfig;

#[test]
fn rejects_zero_vrcx_port() {
    let mut config = AppConfig::default();
    config.vrcx.port = 0;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "VRCX-0 Integration API port must be between 1 and 65535"
    );
}

#[test]
fn external_api_requires_token_authentication_outside_loopback() {
    let mut config = AppConfig::default();
    config.external_api.host = "0.0.0.0".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "External API token authentication is required outside loopback"
    );
    config.external_api.require_token = true;
    assert!(config.validate_settings().is_ok());
}

#[test]
fn lan_display_validates_host_port_history_limit_and_port_conflicts() {
    let mut config = AppConfig::default();
    config.lan_display.host = "not-an-ip".into();
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "LAN display host must be an IP address"
    );

    config.lan_display.host = "0.0.0.0".into();
    config.lan_display.port = 0;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "LAN display port must be between 1 and 65535"
    );

    config.lan_display.port = 8770;
    config.lan_display.history_limit = 5;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "LAN display history_limit must be between 10 and 500"
    );

    config.lan_display.history_limit = 100;
    config.lan_display.enabled = true;
    config.lan_display.port = config.server.port;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "LAN display port must differ from the Core server port"
    );

    config.lan_server.enabled = true;
    config.lan_display.port = config.lan_server.port;
    assert_eq!(
        config.validate_settings().unwrap_err(),
        "LAN display port must differ from the LAN server port"
    );

    config.lan_display.port = 8770;
    assert!(config.validate_settings().is_ok());
}
