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
