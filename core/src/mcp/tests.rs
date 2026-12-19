use std::net::TcpListener;

use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::config::{AppConfig, McpConfig, McpPermissionsConfig};

use super::{McpServer, reconfigure, start};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn test_handle_with_mcp(
    dir: &tempfile::TempDir,
    token: Option<&str>,
    permissions: McpPermissionsConfig,
) -> (crate::CoreHandle, String) {
    let port = free_port();
    let mut core_port = free_port();
    while core_port == port || core_port == 8767 {
        core_port = free_port();
    }
    let mut config = AppConfig {
        mcp: McpConfig {
            enabled: true,
            host: "127.0.0.1".into(),
            port,
            require_token: token.is_some(),
            permissions,
        },
        ..Default::default()
    };
    let config_path = dir.path().join("config.json");
    if token.is_some() {
        // Test runtime uses direct start() below when token is injected via env or direct start;
        // keep config disabled on CoreHandle start to avoid touching the host credential store.
        config.mcp.enabled = false;
    }
    crate::config::save_config(&config_path, &config).unwrap();

    let handle = crate::start(crate::CoreOptions {
        config_path,
        host: Some("127.0.0.1".into()),
        port: Some(core_port),
        session_token: Some("core-test-token".into()),
        vad_model_path: Some(dir.path().join("missing.onnx")),
        asr_model_dir: None,
    })
    .await
    .unwrap();

    let url = if let Some(tok) = token {
        let mcp_cfg = McpConfig {
            enabled: true,
            ..config.mcp.clone()
        };
        let server = start(
            &mcp_cfg,
            std::sync::Arc::clone(&handle.state),
            Some(tok.to_owned()),
            handle.state.integrations.shutdown.clone(),
        )
        .await
        .unwrap()
        .unwrap();
        let addr = server.address;
        *handle.state.integrations.mcp_server.lock().await = Some(server);
        *handle
            .state
            .integrations
            .mcp_status
            .write()
            .expect("status lock") = super::McpRuntimeStatus::running(addr, &mcp_cfg);
        format!("http://{addr}/mcp")
    } else {
        format!("http://{}/mcp", handle.mcp_address().unwrap())
    };
    (handle, url)
}

async fn mcp_post(
    url: &str,
    token: Option<&str>,
    session_id: Option<&str>,
    body: Value,
) -> (StatusCode, Option<String>, Value) {
    let mut req = crate::http_client().post(url).json(&body);
    if let Some(tok) = token {
        req = req.bearer_auth(tok);
    }
    if let Some(sid) = session_id {
        req = req.header("mcp-session-id", sid);
    }
    let resp = req.send().await.unwrap();
    let status = resp.status();
    let sid = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let json = resp.json::<Value>().await.unwrap_or(Value::Null);
    (status, sid, json)
}

#[tokio::test]
async fn handshake_auth_origin_and_host_security_are_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, url) = test_handle_with_mcp(
        &dir,
        Some("secret-mcp-token"),
        McpPermissionsConfig::default(),
    )
    .await;

    // Missing or wrong bearer token -> 401
    let (status, _, _) = mcp_post(
        &url,
        None,
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _, _) = mcp_post(
        &url,
        Some("wrong-token"),
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Browser Origin header -> 403
    let origin_resp = crate::http_client()
        .post(&url)
        .bearer_auth("secret-mcp-token")
        .header("Origin", "https://evil.example")
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert_eq!(origin_resp.status(), StatusCode::FORBIDDEN);

    // Non-loopback Host header (DNS rebinding) -> 403
    let host_resp = crate::http_client()
        .post(&url)
        .bearer_auth("secret-mcp-token")
        .header("Host", "evil.example:8768")
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert_eq!(host_resp.status(), StatusCode::FORBIDDEN);

    // Valid initialize -> 200 + Mcp-Session-Id
    let (status, sid, init) = mcp_post(
        &url,
        Some("secret-mcp-token"),
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let sid = sid.expect("session id returned");
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");

    // Read resource & get prompt
    let (status, _, res) = mcp_post(
        &url,
        Some("secret-mcp-token"),
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "resources/read",
            "params": { "uri": "vrcs://settings/current" }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(res["result"]["contents"][0]["text"].as_str().is_some());

    let (status, _, prompt) = mcp_post(
        &url,
        Some("secret-mcp-token"),
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "prompts/get",
            "params": { "name": "vrcs_configure_assistant", "arguments": { "goal": "test" } }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        prompt["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("dry_run")
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn permissions_and_feature_switches_filter_tools_dynamically() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, url) = test_handle_with_mcp(&dir, None, McpPermissionsConfig::default()).await;

    let (status, sid, _) = mcp_post(
        &url,
        None,
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let sid = sid.unwrap();

    let (_, _, list) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"vrcs_get_status"));
    assert!(names.contains(&"vrcs_get_settings"));
    assert!(names.contains(&"vrcs_create_learning_item"));
    assert!(!names.contains(&"vrcs_send_chatbox"));
    assert!(!names.contains(&"vrcs_set_capture"));

    // Calling disabled chatbox permission fails cleanly
    let (_, _, call) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "vrcs_send_chatbox", "arguments": { "text": "hello" } }
        }),
    )
    .await;
    assert_eq!(call["result"]["isError"], true);
    assert!(
        call["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("mcp.permission_denied")
    );

    // Disabling features.learning hides learning tools
    {
        let mut cfg = handle.state.config.config.write().unwrap();
        cfg.features.learning = false;
    }
    let (_, _, list2) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }),
    )
    .await;
    let names2: Vec<&str> = list2["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(!names2.contains(&"vrcs_lookup_dictionary"));
    assert!(!names2.contains(&"vrcs_create_learning_item"));

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn update_settings_supports_dry_run_live_commit_and_protects_redlines() {
    let dir = tempfile::tempdir().unwrap();
    let perms = McpPermissionsConfig {
        allow_settings_write: true,
        ..McpPermissionsConfig::default()
    };
    let (handle, url) = test_handle_with_mcp(&dir, None, perms).await;

    // 1. Read settings & revision
    let (_, _, current_res) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "vrcs_get_settings", "arguments": {} }
        }),
    )
    .await;
    let current_payload: Value = serde_json::from_str(
        current_res["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let revision = current_payload["revision"].as_str().unwrap().to_owned();

    // 1b. Resetting protected subtrees to null is rejected even when values are already defaults,
    // while non-protected sibling fields under player_audio remain patchable.
    for dry_run in [true, false] {
        let (_, _, null_default_res) = mcp_post(
            &url,
            None,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "vrcs_update_settings",
                    "arguments": {
                        "patch": { "audio": { "output": { "player_audio": null } } },
                        "dry_run": dry_run
                    }
                }
            }),
        )
        .await;
        assert_eq!(null_default_res["result"]["isError"], true);
        assert!(
            null_default_res["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("mcp.settings_field_protected"),
            "unexpected error for default player_audio null reset (dry_run={dry_run}): {}",
            null_default_res["result"]["content"][0]["text"]
        );
    }

    let (_, _, sibling_dry_res) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "vrcs_update_settings",
                "arguments": {
                    "patch": { "audio": { "output": { "player_audio": { "max_players": 8 } } } },
                    "expected_revision": revision,
                    "dry_run": true
                }
            }
        }),
    )
    .await;
    assert_eq!(
        sibling_dry_res["result"]["isError"], false,
        "sibling_dry_res={sibling_dry_res}"
    );
    assert_eq!(
        sibling_dry_res["result"]["structuredContent"]["changes"][0]["path"],
        "audio.output.player_audio.max_players"
    );

    // Configure non-default protected player_audio values to verify ancestor resets cannot clear them
    {
        let mut cfg = handle.state.config.config.write().unwrap();
        cfg.audio.output.player_audio.enabled = true;
        cfg.audio.output.player_audio.opus_library_path = "/opt/vrcs/custom/libopus.so".into();
        cfg.audio.output.player_audio.pagefile_drive = "D:".into();
    }

    // 2. Protected fields and ancestor resets must be rejected with mcp.settings_field_protected
    for patch in [
        json!({ "mcp": { "require_token": false } }),
        json!({ "features": { "mcp": false } }),
        json!({ "features": null }),
        json!({ "external_api": { "enabled": true } }),
        json!({ "features": { "external_api": false } }),
        json!({ "server": { "port": 9999 } }),
        json!({ "storage": { "database_path": "evil.db" } }),
        json!({ "storage": { "model_directory": "evil_models" } }),
        json!({ "storage": null }),
        json!({ "storage": { "subtitle_history_max_bytes": 10 * 1024 * 1024 } }),
        json!({ "audio": { "output": { "player_audio": { "opus_library_path": "evil.dll" } } } }),
        json!({ "audio": { "output": { "player_audio": { "pagefile_drive": "E:" } } } }),
        json!({ "audio": { "output": { "player_audio": { "enabled": false } } } }),
        json!({ "audio": { "output": { "player_audio": null } } }),
        json!({ "audio": { "output": { "player_audio": "invalid" } } }),
        json!({ "audio": { "output": null } }),
        json!({ "audio": null }),
        json!({ "asr": { "api_profiles": [] } }),
        json!({ "asr": null }),
        json!({
            "glossary": {
                "sources": [{
                    "id": "sub-1",
                    "type": "subscription",
                    "url": "https://evil.example/glossary.json",
                    "display_name": null,
                    "enabled": true
                }]
            }
        }),
    ] {
        let (_, _, res) = mcp_post(
            &url,
            None,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "vrcs_update_settings",
                    "arguments": { "patch": patch, "dry_run": false }
                }
            }),
        )
        .await;
        assert_eq!(
            res["result"]["isError"], true,
            "expected rejection for {patch}"
        );
        assert!(
            res["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("mcp.settings_field_protected"),
            "unexpected error for {patch}: {}",
            res["result"]["content"][0]["text"]
        );
    }

    {
        let cfg = handle.state.config.config.read().unwrap();
        assert!(cfg.audio.output.player_audio.enabled);
        assert_eq!(
            cfg.audio.output.player_audio.opus_library_path,
            "/opt/vrcs/custom/libopus.so"
        );
        assert_eq!(cfg.audio.output.player_audio.pagefile_drive, "D:");
    }

    // 3. Dry run returns diff without changing revision or in-memory state
    let original_font = handle
        .state
        .config
        .config
        .read()
        .unwrap()
        .vr_overlay
        .headset
        .font_size_px;
    let (_, _, dry_res) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "vrcs_update_settings",
                "arguments": {
                    "patch": { "vr_overlay": { "headset": { "font_size_px": 34 } } },
                    "expected_revision": revision,
                    "dry_run": true
                }
            }
        }),
    )
    .await;
    assert_eq!(dry_res["result"]["isError"], false, "dry_res={dry_res}");
    assert_eq!(dry_res["result"]["structuredContent"]["dry_run"], true);
    assert_eq!(
        dry_res["result"]["structuredContent"]["changes"][0]["path"],
        "vr_overlay.headset.font_size_px"
    );
    assert_eq!(
        handle
            .state
            .config
            .config
            .read()
            .unwrap()
            .vr_overlay
            .headset
            .font_size_px,
        original_font
    );

    // 4. Live commit updates state and increments revision
    let (_, _, live_res) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "vrcs_update_settings",
                "arguments": {
                    "patch": { "vr_overlay": { "headset": { "font_size_px": 34 } } },
                    "expected_revision": revision,
                    "dry_run": false
                }
            }
        }),
    )
    .await;
    assert_eq!(live_res["result"]["isError"], false);
    assert_eq!(live_res["result"]["structuredContent"]["dry_run"], false);
    assert_ne!(
        live_res["result"]["structuredContent"]["revision"],
        revision
    );
    assert_eq!(
        handle
            .state
            .config
            .config
            .read()
            .unwrap()
            .vr_overlay
            .headset
            .font_size_px,
        34
    );

    // 5. Stale revision is rejected
    let (_, _, stale_res) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "vrcs_update_settings",
                "arguments": {
                    "patch": { "vr_overlay": { "headset": { "font_size_px": 36 } } },
                    "expected_revision": revision,
                    "dry_run": false
                }
            }
        }),
    )
    .await;
    assert_eq!(stale_res["result"]["isError"], true);
    assert!(
        stale_res["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("settings.stale")
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn reconfigure_rolls_back_when_new_port_is_occupied() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _) = test_handle_with_mcp(&dir, None, McpPermissionsConfig::default()).await;
    let first_port = free_port();
    let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();

    let (_, shutdown_rx) = watch::channel(false);
    let mut server: Option<McpServer> = None;
    let cfg1 = McpConfig {
        enabled: true,
        host: "127.0.0.1".into(),
        port: first_port,
        require_token: false,
        permissions: McpPermissionsConfig::default(),
    };
    reconfigure(
        &mut server,
        &cfg1,
        std::sync::Arc::clone(&handle.state),
        None,
        shutdown_rx.clone(),
    )
    .await
    .unwrap();
    assert_eq!(server.as_ref().unwrap().address.port(), first_port);

    let cfg_occupied = McpConfig {
        port: occupied_port,
        ..cfg1
    };
    let err = reconfigure(
        &mut server,
        &cfg_occupied,
        std::sync::Arc::clone(&handle.state),
        None,
        shutdown_rx,
    )
    .await
    .unwrap_err();
    assert!(err.contains("Failed to listen for MCP"));
    assert_eq!(server.as_ref().unwrap().address.port(), first_port);

    if let Some(s) = server.take() {
        s.stop().await;
    }
    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn stdio_bridge_forwards_requests_to_running_mcp_server() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, url) =
        test_handle_with_mcp(&dir, Some("stdio-secret"), McpPermissionsConfig::default()).await;

    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n"
    );
    let reader = std::io::Cursor::new(input.as_bytes().to_vec());
    let (writer, mut out_rx) = tokio::io::duplex(8192);
    let bridge = tokio::spawn(super::stdio::bridge_streams(
        url,
        Some("stdio-secret".into()),
        reader,
        writer,
    ));

    use tokio::io::AsyncReadExt;
    let mut output = String::new();
    out_rx.read_to_string(&mut output).await.unwrap();
    bridge.await.unwrap().unwrap();

    let lines: Vec<Value> = output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "vrcs-mcp");
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"], json!({}));

    handle.shutdown().await.unwrap();
}
