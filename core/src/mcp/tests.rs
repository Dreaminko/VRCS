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
        let active_tools = super::active_tool_count(&config);
        *handle.state.integrations.mcp_server.lock().await =
            Some(Box::new(server) as Box<dyn crate::runtime::McpServerHandle>);
        *handle
            .state
            .integrations
            .mcp_status
            .write()
            .expect("status lock") = super::McpRuntimeStatus::running(addr, active_tools);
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

#[tokio::test]
async fn allow_read_false_blocks_resources_subscriptions_and_read_prompts() {
    let dir = tempfile::tempdir().unwrap();
    let perms = McpPermissionsConfig {
        allow_read: false,
        ..McpPermissionsConfig::default()
    };
    let (handle, url) = test_handle_with_mcp(&dir, None, perms).await;

    let (status, sid, _) = mcp_post(
        &url,
        None,
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let sid = sid.expect("session id returned");

    // tools/call vrcs_get_settings -> mcp.permission_denied
    let (status, _, tool_res) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "vrcs_get_settings", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tool_res["result"]["isError"], true);
    assert!(
        tool_res["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("mcp.permission_denied")
    );

    // resources/list and resources/templates/list return empty arrays
    let (_, _, res_list) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
    )
    .await;
    assert_eq!(res_list["result"]["resources"], json!([]));

    let (_, _, tmpl_list) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/templates/list" }),
    )
    .await;
    assert_eq!(tmpl_list["result"]["resourceTemplates"], json!([]));

    // resources/read rejects all resource URIs with mcp.permission_denied
    for (idx, uri) in [
        "vrcs://settings/current",
        "vrcs://settings/catalog",
        "vrcs://status/runtime",
        "vrcs://context/room",
        "vrcs://conversations/active/subtitles",
        "vrcs://conversations/test-conv/transcript",
        "vrcs://glossaries/active",
    ]
    .into_iter()
    .enumerate()
    {
        let (status, _, resp) = mcp_post(
            &url,
            None,
            Some(&sid),
            json!({
                "jsonrpc": "2.0",
                "id": 10 + idx,
                "method": "resources/read",
                "params": { "uri": uri }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "uri={uri}");
        assert!(
            resp["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("mcp.permission_denied")),
            "expected mcp.permission_denied for {uri}, got {resp}"
        );
    }

    // resources/subscribe rejects with mcp.permission_denied
    let (status, _, sub_res) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "resources/subscribe",
            "params": { "uri": "vrcs://settings/current" }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        sub_res["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("mcp.permission_denied")),
        "expected mcp.permission_denied for subscribe, got {sub_res}"
    );

    // prompts/list hides read-dependent prompts and keeps vrcs_configure_assistant
    let (_, _, prompts_res) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 21, "method": "prompts/list" }),
    )
    .await;
    let prompt_names: Vec<&str> = prompts_res["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(prompt_names, vec!["vrcs_configure_assistant"]);

    // prompts/get rejects read-dependent prompts with mcp.permission_denied
    for (idx, (name, args)) in [
        ("vrcs_session_review", json!({})),
        ("vrcs_study_extraction", json!({})),
        ("vrcs_chatbox_reply_draft", json!({ "intent": "hello" })),
    ]
    .into_iter()
    .enumerate()
    {
        let (status, _, resp) = mcp_post(
            &url,
            None,
            Some(&sid),
            json!({
                "jsonrpc": "2.0",
                "id": 30 + idx,
                "method": "prompts/get",
                "params": { "name": name, "arguments": args }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "prompt={name}");
        assert!(
            resp["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("mcp.permission_denied")),
            "expected mcp.permission_denied for {name}, got {resp}"
        );
    }

    // vrcs_configure_assistant embeds no VRCS state and remains usable
    let (status, _, cfg_prompt) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 40,
            "method": "prompts/get",
            "params": { "name": "vrcs_configure_assistant", "arguments": { "goal": "check" } }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        cfg_prompt["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("dry_run")
    );

    // Defensive direct calls into resources::read_resource and resources::get_prompt also deny
    let direct_read = super::resources::read_resource(&handle.state, "vrcs://settings/current")
        .await
        .unwrap_err();
    assert_eq!(direct_read.code, "mcp.permission_denied");

    let direct_prompt = super::resources::get_prompt(
        &handle.state,
        "vrcs_chatbox_reply_draft",
        Some(&json!({ "intent": "hello" })),
    )
    .await
    .unwrap_err();
    assert_eq!(direct_prompt.code, "mcp.permission_denied");

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn dynamic_allow_read_toggle_updates_discovery_and_stops_sse_resource_updates() {
    use futures_util::StreamExt;
    use std::time::Duration;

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
    let sid = sid.expect("session id returned");

    // With allow_read = true, resources, templates, and all prompts are listed
    let (_, _, res_list) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/list" }),
    )
    .await;
    assert!(
        !res_list["result"]["resources"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let (_, _, tmpl_list) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/templates/list" }),
    )
    .await;
    assert!(
        !tmpl_list["result"]["resourceTemplates"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let (_, _, prompt_list) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "prompts/list" }),
    )
    .await;
    assert_eq!(
        prompt_list["result"]["prompts"].as_array().unwrap().len(),
        5
    );

    // Subscribe to settings and room resources while allow_read = true
    for (id, uri) in [(5, "vrcs://settings/current"), (6, "vrcs://context/room")] {
        let (status, _, resp) = mcp_post(
            &url,
            None,
            Some(&sid),
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "resources/subscribe",
                "params": { "uri": uri }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(resp.get("error").is_none(), "resp={resp}");
    }

    // Open SSE stream for the session
    let sse_resp = crate::http_client()
        .get(&url)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .header("mcp-session-id", &sid)
        .send()
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);
    let mut stream = sse_resp.bytes_stream();
    let mut sse_buf = String::new();

    async fn read_sse_messages<B: AsRef<[u8]>>(
        stream: &mut (impl futures_util::Stream<Item = Result<B, reqwest::Error>> + Unpin),
        buf: &mut String,
        timeout: Duration,
    ) -> Vec<Value> {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + timeout;
        while let Ok(Some(Ok(chunk))) = tokio::time::timeout_at(deadline, stream.next()).await {
            buf.push_str(&String::from_utf8_lossy(chunk.as_ref()));
            while let Some(pos) = buf.find('\n') {
                let line = buf[..pos].trim_end_matches('\r').to_owned();
                buf.drain(..=pos);
                if let Some(data) = line.strip_prefix("data:") {
                    let payload = data.trim();
                    if !payload.is_empty()
                        && let Ok(val) = serde_json::from_str::<Value>(payload)
                    {
                        out.push(val);
                    }
                }
            }
        }
        out
    }

    // 1. Disable allow_read dynamically and publish committed config change
    let updated = {
        let mut cfg = handle.state.config.config.write().unwrap();
        cfg.mcp.permissions.allow_read = false;
        cfg.clone()
    };
    handle.state.config.publish_committed(updated);

    let msgs = read_sse_messages(&mut stream, &mut sse_buf, Duration::from_millis(300)).await;
    let methods: Vec<&str> = msgs
        .iter()
        .filter_map(|m| m.get("method").and_then(Value::as_str))
        .collect();
    assert!(
        methods.contains(&"notifications/resources/list_changed"),
        "expected resources/list_changed on config change, got {msgs:?}"
    );
    assert!(
        !methods.contains(&"notifications/resources/updated"),
        "expected no resources/updated when allow_read=false, got {msgs:?}"
    );

    // Subsequent discovery and read/subscribe/prompt calls reflect allow_read = false
    let (_, _, res_list_off) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({ "jsonrpc": "2.0", "id": 7, "method": "resources/list" }),
    )
    .await;
    assert_eq!(res_list_off["result"]["resources"], json!([]));

    let (_, _, read_off) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "resources/read",
            "params": { "uri": "vrcs://settings/current" }
        }),
    )
    .await;
    assert!(
        read_off["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("mcp.permission_denied"))
    );

    // 2. Re-enable allow_read dynamically and publish committed config change
    let updated = {
        let mut cfg = handle.state.config.config.write().unwrap();
        cfg.mcp.permissions.allow_read = true;
        cfg.clone()
    };
    handle.state.config.publish_committed(updated);

    let msgs_on = read_sse_messages(&mut stream, &mut sse_buf, Duration::from_millis(300)).await;
    let methods_on: Vec<&str> = msgs_on
        .iter()
        .filter_map(|m| m.get("method").and_then(Value::as_str))
        .collect();
    assert!(
        methods_on.contains(&"notifications/resources/list_changed"),
        "expected resources/list_changed on re-enable, got {msgs_on:?}"
    );
    assert!(
        methods_on.contains(&"notifications/resources/updated"),
        "expected resources/updated once allow_read=true, got {msgs_on:?}"
    );

    // 3. Toggle a feature flag and verify list_changed notifications are emitted exactly once each
    let updated_feature = {
        let mut cfg = handle.state.config.config.write().unwrap();
        cfg.features.learning = !cfg.features.learning;
        cfg.clone()
    };
    handle.state.config.publish_committed(updated_feature);

    let msgs_feature =
        read_sse_messages(&mut stream, &mut sse_buf, Duration::from_millis(300)).await;
    let methods_feature: Vec<&str> = msgs_feature
        .iter()
        .filter_map(|m| m.get("method").and_then(Value::as_str))
        .collect();
    let tools_changed_count = methods_feature
        .iter()
        .filter(|&&m| m == "notifications/tools/list_changed")
        .count();
    let resources_changed_count = methods_feature
        .iter()
        .filter(|&&m| m == "notifications/resources/list_changed")
        .count();
    assert_eq!(
        tools_changed_count, 1,
        "expected exactly one tools/list_changed on feature toggle, got {msgs_feature:?}"
    );
    assert_eq!(
        resources_changed_count, 1,
        "expected exactly one resources/list_changed on feature toggle, got {msgs_feature:?}"
    );

    let (_, _, read_on) = mcp_post(
        &url,
        None,
        Some(&sid),
        json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "resources/read",
            "params": { "uri": "vrcs://settings/current" }
        }),
    )
    .await;
    assert!(read_on["result"]["contents"][0]["text"].as_str().is_some());

    drop(stream);
    handle.shutdown().await.unwrap();
}

async fn open_sse(url: &str) -> reqwest::Response {
    let (_, sid, _) = mcp_post(
        url,
        None,
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    )
    .await;
    let response = crate::http_client()
        .get(url)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .header("mcp-session-id", sid.expect("session id"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response
}

#[tokio::test]
async fn mcp_settings_changes_and_shutdown_end_connected_sse_streams() {
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let (handle, url) = test_handle_with_mcp(&dir, None, McpPermissionsConfig::default()).await;
    let settings_url = format!("http://{}/api/settings", handle.address());
    let client = crate::http_client();

    // The client keeps its stream open throughout, as a real MCP client does.
    let stream = open_sse(&url).await;
    let mut settings: Value = client
        .get(&settings_url)
        .bearer_auth("core-test-token")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    settings["mcp"]["permissions"]["allow_runtime_control"] = json!(true);
    let saved = tokio::time::timeout(
        Duration::from_secs(10),
        client
            .put(&settings_url)
            .bearer_auth("core-test-token")
            .json(&settings)
            .send(),
    )
    .await
    .expect("saving MCP settings must not wait for the client to disconnect")
    .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    tokio::time::timeout(Duration::from_secs(5), stream.bytes())
        .await
        .expect("the replaced server must end its SSE streams")
        .unwrap();

    let stream = open_sse(&url).await;
    tokio::time::timeout(Duration::from_secs(10), handle.shutdown())
        .await
        .expect("shutdown must not wait for the client to disconnect")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), stream.bytes())
        .await
        .expect("shutdown must end SSE streams")
        .unwrap();
}

#[tokio::test]
async fn stop_is_bounded_and_stalled_connections_are_not_served_afterwards() {
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let dir = tempfile::tempdir().unwrap();
    let (handle, url) = test_handle_with_mcp(&dir, None, McpPermissionsConfig::default()).await;
    let address = handle.mcp_address().unwrap();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }).to_string();

    // A request whose headers never finish keeps its connection busy without reaching a handler.
    let mut stalled = tokio::net::TcpStream::connect(address).await.unwrap();
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    stalled.write_all(head.as_bytes()).await.unwrap();
    // A round trip on another connection lets the server accept the stalled one first.
    mcp_post(
        &url,
        None,
        None,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
    )
    .await;

    let server = handle
        .state
        .integrations
        .mcp_server
        .lock()
        .await
        .take()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), server.stop())
        .await
        .expect("stop must not wait for stalled connections");

    // The peer may see a reset instead of a response; it must never be served.
    let _ = stalled.write_all(format!("\r\n{body}").as_bytes()).await;
    let mut response = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), stalled.read_to_end(&mut response))
        .await
        .expect("the stalled connection must close once its request completes");
    let response = String::from_utf8_lossy(&response);
    assert!(
        !response.starts_with("HTTP/1.1 200"),
        "a stopped server served a request: {response}"
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn stop_cancels_tool_calls_waiting_for_locks_held_by_the_caller() {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let permissions = McpPermissionsConfig {
        allow_runtime_control: true,
        ..Default::default()
    };
    let (handle, url) = test_handle_with_mcp(&dir, None, permissions).await;
    handle.state.capture.set_capture_requested(true);

    // A settings save holds this lock while it stops the server.
    let capture_control = handle.state.capture.capture_control.lock().await;
    let call = tokio::spawn(async move {
        mcp_post(
            &url,
            None,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "vrcs_set_capture", "arguments": { "action": "stop" } }
            }),
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!call.is_finished(), "the tool call must be waiting");

    let server = handle
        .state
        .integrations
        .mcp_server
        .lock()
        .await
        .take()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), server.stop())
        .await
        .expect("stop must not wait for a tool call that needs the caller's lock");
    drop(capture_control);

    let (status, _, body) = tokio::time::timeout(Duration::from_secs(10), call)
        .await
        .expect("the cancelled call must be answered")
        .unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "body={body}");
    assert!(
        handle
            .state
            .capture
            .capture_requested
            .load(Ordering::SeqCst),
        "a tool call ran after its server had stopped"
    );

    handle.shutdown().await.unwrap();
}

#[tokio::test]
async fn automation_mcp_tools_resources_prompt_and_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let permissions = McpPermissionsConfig {
        allow_read: true,
        allow_automation_write: false,
        ..Default::default()
    };
    let (handle, url) = test_handle_with_mcp(&dir, None, permissions).await;

    // 1. Catalog & dry-run test work with allow_read = true, while create is denied.
    let (_, _, catalog) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "vrcs_get_automation_catalog", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(catalog["result"]["isError"], false);
    assert_eq!(
        catalog["result"]["structuredContent"]["condition_fields"]
            .as_array()
            .unwrap()
            .len(),
        21
    );
    assert_eq!(
        catalog["result"]["structuredContent"]["block_types"]
            .as_array()
            .unwrap()
            .len(),
        15
    );

    let draft = json!({
        "name": "JP World Auto Switch",
        "icon": "languages",
        "color": "blue",
        "enabled": true,
        "definition": {
            "flows": [
                {
                    "trigger": {
                        "type": "vrchat.world_entered",
                        "combinator": "any",
                        "conditions": [
                            { "field": "world_region", "operator": "equals", "value": "jp" }
                        ]
                    },
                    "blocks": [
                        { "type": "notify", "message": "Entered {{world_name}}", "tone": "info" }
                    ]
                },
                {
                    "trigger": { "type": "vrchat.world_left" },
                    "blocks": [{ "type": "reset_language_global" }]
                }
            ]
        }
    });

    let (_, _, dry) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "vrcs_test_automation",
                "arguments": {
                    "draft": draft,
                    "trigger_type": "vrchat.world_entered",
                    "world_name": "JP Tutorial",
                    "world_region": "jp"
                }
            }
        }),
    )
    .await;
    assert_eq!(dry["result"]["isError"], false, "dry={dry}");
    assert_eq!(
        dry["result"]["structuredContent"]["run"]["status"],
        "succeeded"
    );
    assert_eq!(dry["result"]["structuredContent"]["run"]["dry_run"], true);
    let dry_trace = dry["result"]["structuredContent"]["run"]["trace"]
        .as_array()
        .unwrap();
    assert_eq!(dry_trace.len(), 2);
    assert_eq!(dry_trace[0]["status"], "matched");
    assert_eq!(dry_trace[1]["status"], "executed");
    assert!(
        dry_trace[1]["detail"]
            .as_str()
            .unwrap()
            .contains("Entered JP Tutorial")
    );

    // Non-matching context override skips the trigger flow.
    let (_, _, dry_miss) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {
                "name": "vrcs_test_automation",
                "arguments": {
                    "draft": draft,
                    "trigger_type": "vrchat.world_entered",
                    "world_name": "Black Cat",
                    "world_region": "us"
                }
            }
        }),
    )
    .await;
    assert_eq!(dry_miss["result"]["isError"], false, "dry_miss={dry_miss}");
    let dry_miss_trace = dry_miss["result"]["structuredContent"]["run"]["trace"]
        .as_array()
        .unwrap();
    assert_eq!(dry_miss_trace.len(), 1);
    assert_eq!(dry_miss_trace[0]["status"], "skipped");

    // Unknown argument key is rejected with mcp.invalid_arguments.
    let (_, _, unknown_arg) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": {
                "name": "vrcs_test_automation",
                "arguments": {
                    "draft": draft,
                    "unexpected_field": true
                }
            }
        }),
    )
    .await;
    assert_eq!(unknown_arg["result"]["isError"], true);
    assert!(
        unknown_arg["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("mcp.invalid_arguments")
    );

    let (_, _, denied) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "vrcs_create_automation", "arguments": draft }
        }),
    )
    .await;
    assert_eq!(denied["result"]["isError"], true);
    assert!(
        denied["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("mcp.permission_denied")
    );

    // 2. Enable allow_automation_write and verify create -> list -> toggle -> delete.
    handle
        .state
        .config
        .config
        .write()
        .expect("config lock")
        .mcp
        .permissions
        .allow_automation_write = true;

    let (_, _, created) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "vrcs_create_automation", "arguments": draft }
        }),
    )
    .await;
    assert_eq!(created["result"]["isError"], false, "created={created}");
    let rule = &created["result"]["structuredContent"]["automation"];
    let rule_id = rule["id"].as_str().unwrap().to_owned();
    let flows = rule["definition"]["flows"].as_array().unwrap();
    assert_eq!(flows.len(), 2);
    assert!(!flows[0]["id"].as_str().unwrap().is_empty());
    assert!(!flows[0]["blocks"][0]["id"].as_str().unwrap().is_empty());
    assert!(flows[1]["x"].as_f64().unwrap() > flows[0]["x"].as_f64().unwrap());

    let (_, _, toggled) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "vrcs_set_automation_enabled",
                "arguments": { "id": rule_id, "enabled": false }
            }
        }),
    )
    .await;
    assert_eq!(toggled["result"]["isError"], false);
    assert_eq!(toggled["result"]["structuredContent"]["enabled"], false);

    let (_, _, res) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "resources/read",
            "params": { "uri": "vrcs://automations/list" }
        }),
    )
    .await;
    let list_json: Value =
        serde_json::from_str(res["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(list_json["automations"].as_array().unwrap().len(), 1);
    assert_eq!(list_json["paused"], false);
    assert!(list_json["undo"].is_null());
    assert_eq!(list_json["context"]["trigger_type"], "manual");

    let (_, _, prompt) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "prompts/get",
            "params": {
                "name": "vrcs_create_automation_assistant",
                "arguments": { "goal": "Switch to Japanese preset in JP worlds" }
            }
        }),
    )
    .await;
    assert!(
        prompt["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("vrcs_test_automation")
    );

    let (_, _, deleted) = mcp_post(
        &url,
        None,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "vrcs_delete_automation",
                "arguments": { "id": rule_id }
            }
        }),
    )
    .await;
    assert_eq!(deleted["result"]["isError"], false);

    handle.shutdown().await.unwrap();
}
