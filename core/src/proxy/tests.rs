use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use reqwest::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::platform::{SystemProxySnapshot, format_host_port, parse_windows_proxy_snapshot};
use super::resolve::{
    ProxyEnv, decoded_credentials, matches_bypass_rule, matches_no_proxy, parse_proxy_url,
    redact_proxy_url, resolve_proxy_inner,
};
use super::tunnel::{connect_websocket_via_proxy, connect_websocket_via_proxy_with_timeout};

#[test]
fn parses_windows_single_and_per_protocol_proxy_settings() {
    let single = parse_windows_proxy_snapshot("127.0.0.1:10808", Some("<local>;127.*;*.lan"));
    assert_eq!(
        single
            .resolve("wss", "api.openai.com", Some(443))
            .unwrap()
            .as_str(),
        "http://127.0.0.1:10808/"
    );
    assert!(single.resolve("https", "intranet", Some(443)).is_none());
    assert!(single.resolve("https", "box.lan", Some(443)).is_none());

    let per_proto = parse_windows_proxy_snapshot(
        "http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:7892",
        None,
    );
    assert_eq!(
        per_proto
            .resolve("http", "example.com", Some(80))
            .unwrap()
            .as_str(),
        "http://127.0.0.1:7890/"
    );
    assert_eq!(
        per_proto
            .resolve("wss", "example.com", Some(443))
            .unwrap()
            .as_str(),
        "http://127.0.0.1:7891/"
    );

    let socks_only = parse_windows_proxy_snapshot("socks=127.0.0.1:10808", None);
    assert_eq!(
        socks_only
            .resolve("wss", "example.com", Some(443))
            .unwrap()
            .as_str(),
        "socks5h://127.0.0.1:10808"
    );
}

#[test]
fn resolves_macos_style_snapshot_and_bypass_rules() {
    let snapshot = SystemProxySnapshot {
        http: parse_proxy_url(&format_host_port("127.0.0.1", Some(7890)).unwrap(), "http"),
        https: None,
        socks: parse_proxy_url(&format_host_port("::1", Some(1080)).unwrap(), "socks5h"),
        bypass_rules: vec![
            "*.local".into(),
            "192.168.0.0/16".into(),
            "10.0.0.0/8".into(),
        ],
        exclude_simple_hostnames: true,
    };

    assert!(snapshot.resolve("https", "myhost", Some(443)).is_none());
    assert!(
        snapshot
            .resolve("https", "printer.local", Some(443))
            .is_none()
    );
    assert!(
        snapshot
            .resolve("https", "192.168.1.42", Some(443))
            .is_none()
    );
    assert_eq!(
        snapshot
            .resolve("https", "api.openai.com", Some(443))
            .unwrap()
            .as_str(),
        "http://127.0.0.1:7890/"
    );
    assert_eq!(
        snapshot.socks.as_ref().unwrap().as_str(),
        "socks5h://[::1]:1080"
    );
}

#[test]
fn matches_no_proxy_suffixes_ports_wildcards_and_cidrs() {
    assert!(matches_no_proxy(
        "generativelanguage.googleapis.com",
        Some(443),
        "localhost,.googleapis.com"
    ));
    assert!(matches_no_proxy(
        "api.example.com",
        Some(8443),
        "api.example.com:8443"
    ));
    assert!(!matches_no_proxy(
        "api.example.com",
        Some(443),
        "api.example.com:8443"
    ));
    assert!(matches_no_proxy("10.12.34.56", Some(443), "10.0.0.0/8"));
    assert!(!matches_no_proxy("11.12.34.56", Some(443), "10.0.0.0/8"));
    assert!(matches_no_proxy("fd12::1", Some(443), "fd00::/8"));
    assert!(matches_bypass_rule("127.0.0.5", Some(80), "127.*"));
}

#[test]
fn env_priority_loopback_bypass_and_credential_decoding() {
    let system = Some(Url::parse("http://127.0.0.1:10808").unwrap());
    let empty_env = ProxyEnv::default();

    assert!(
        resolve_proxy_inner("ws", "127.0.0.1", Some(9000), &empty_env, system.clone()).is_none()
    );
    assert!(
        resolve_proxy_inner("http", "localhost", Some(8080), &empty_env, system.clone()).is_none()
    );
    assert!(resolve_proxy_inner("http", "[::1]", Some(8080), &empty_env, system.clone()).is_none());
    assert!(
        resolve_proxy_inner(
            "http",
            "[::ffff:127.0.0.1]",
            Some(8080),
            &empty_env,
            system.clone()
        )
        .is_none()
    );

    // HTTP_PROXY alone should not hijack HTTPS/WSS requests when system proxy is absent.
    let http_only_env = ProxyEnv {
        http_proxy: Some("http://127.0.0.1:7890".into()),
        ..ProxyEnv::default()
    };
    assert!(
        resolve_proxy_inner("wss", "api.openai.com", Some(443), &http_only_env, None).is_none()
    );
    assert_eq!(
        resolve_proxy_inner("http", "example.com", Some(80), &http_only_env, None)
            .unwrap()
            .as_str(),
        "http://127.0.0.1:7890/"
    );

    // Explicit HTTPS_PROXY overrides system proxy.
    let https_env = ProxyEnv {
        https_proxy: Some("http://user%40corp:p%3Ass@127.0.0.1:7891".into()),
        ..ProxyEnv::default()
    };
    let resolved =
        resolve_proxy_inner("wss", "api.openai.com", Some(443), &https_env, system).unwrap();
    assert_eq!(
        decoded_credentials(&resolved),
        Some(("user@corp".into(), "p:ss".into()))
    );
    assert_eq!(redact_proxy_url(&resolved), "http://127.0.0.1:7891");

    // Bare `socks://` normalizes to `socks5h://` with default port 1080.
    assert_eq!(
        parse_proxy_url("socks://127.0.0.1", "http")
            .unwrap()
            .as_str(),
        "socks5h://127.0.0.1:1080"
    );
}

#[tokio::test]
async fn connects_websocket_through_http_connect_proxy_with_encoded_auth() {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let ws_task = tokio::spawn(async move {
        let (stream, _) = ws_listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let msg = ws.next().await.unwrap().unwrap();
        ws.send(msg).await.unwrap();
    });

    let expected_auth = format!(
        "Proxy-Authorization: Basic {}",
        crate::base64_standard().encode(b"alice@corp:p:ss%1")
    );
    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = proxy_listener.local_addr().unwrap();
    let proxy_task = tokio::spawn(async move {
        let (mut client, _) = proxy_listener.accept().await.unwrap();
        let mut req = Vec::new();
        let mut byte = [0u8; 1];
        while !req.ends_with(b"\r\n\r\n") {
            client.read_exact(&mut byte).await.unwrap();
            req.push(byte[0]);
        }
        let header_text = String::from_utf8_lossy(&req);
        assert!(
            header_text.contains(&expected_auth),
            "header was: {header_text}"
        );
        let target = header_text
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_owned();
        let mut upstream = TcpStream::connect(&target).await.unwrap();
        client
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .unwrap();
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    });

    let target_url = Url::parse(&format!("ws://{ws_addr}/live")).unwrap();
    let request = target_url.as_str().into_client_request().unwrap();
    let proxy_url = Url::parse(&format!("http://alice%40corp:p%3Ass%251@{proxy_addr}")).unwrap();
    let mut socket = connect_websocket_via_proxy(request, &target_url, &proxy_url)
        .await
        .unwrap();
    socket
        .send(Message::Text("hello-http-proxy".into()))
        .await
        .unwrap();
    let echoed = socket.next().await.unwrap().unwrap();
    assert_eq!(echoed, Message::Text("hello-http-proxy".into()));
    let _ = socket.close(None).await;

    ws_task.await.unwrap();
    proxy_task.abort();
}

#[tokio::test]
async fn connects_websocket_through_socks5_proxy_with_auth() {
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let ws_task = tokio::spawn(async move {
        let (stream, _) = ws_listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let msg = ws.next().await.unwrap().unwrap();
        ws.send(msg).await.unwrap();
    });

    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = proxy_listener.local_addr().unwrap();
    let proxy_task = tokio::spawn(async move {
        let (mut client, _) = proxy_listener.accept().await.unwrap();
        let mut greeting = [0u8; 4];
        client.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [0x05, 0x02, 0x00, 0x02]);
        client.write_all(&[0x05, 0x02]).await.unwrap();

        let mut auth_head = [0u8; 2];
        client.read_exact(&mut auth_head).await.unwrap();
        assert_eq!(auth_head[0], 0x01);
        let mut user = vec![0u8; usize::from(auth_head[1])];
        client.read_exact(&mut user).await.unwrap();
        let mut pass_len = [0u8; 1];
        client.read_exact(&mut pass_len).await.unwrap();
        let mut pass = vec![0u8; usize::from(pass_len[0])];
        client.read_exact(&mut pass).await.unwrap();
        assert_eq!(user, b"bob@lan");
        assert_eq!(pass, b"sec:ret");
        client.write_all(&[0x01, 0x00]).await.unwrap();

        let mut head = [0u8; 4];
        client.read_exact(&mut head).await.unwrap();
        assert_eq!(head, [0x05, 0x01, 0x00, 0x01]);
        let mut addr_port = [0u8; 6];
        client.read_exact(&mut addr_port).await.unwrap();
        let ip = std::net::Ipv4Addr::new(addr_port[0], addr_port[1], addr_port[2], addr_port[3]);
        let port = u16::from_be_bytes([addr_port[4], addr_port[5]]);
        let mut upstream = TcpStream::connect((ip, port)).await.unwrap();

        client
            .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    });

    let target_url = Url::parse(&format!("ws://{ws_addr}/live")).unwrap();
    let request = target_url.as_str().into_client_request().unwrap();
    let proxy_url = Url::parse(&format!("socks5h://bob%40lan:sec%3Aret@{proxy_addr}")).unwrap();
    let mut socket = connect_websocket_via_proxy(request, &target_url, &proxy_url)
        .await
        .unwrap();
    socket
        .send(Message::Text("hello-socks5".into()))
        .await
        .unwrap();
    let echoed = socket.next().await.unwrap().unwrap();
    assert_eq!(echoed, Message::Text("hello-socks5".into()));
    let _ = socket.close(None).await;

    ws_task.await.unwrap();
    proxy_task.abort();
}

#[tokio::test]
async fn proxy_handshake_times_out_when_proxy_stalls() {
    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = proxy_listener.local_addr().unwrap();
    let _stall_task = tokio::spawn(async move {
        let (_socket, _) = proxy_listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
    });

    let target_url = Url::parse("ws://example.com:80/live").unwrap();
    let request = target_url.as_str().into_client_request().unwrap();
    let proxy_url = Url::parse(&format!("http://{proxy_addr}")).unwrap();
    let err = connect_websocket_via_proxy_with_timeout(
        request,
        &target_url,
        &proxy_url,
        Duration::from_millis(100),
    )
    .await
    .unwrap_err();
    assert!(
        err.to_string().contains("timed out"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn reqwest_client_supports_socks5_proxy_end_to_end() {
    let http_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http_addr = http_listener.local_addr().unwrap();
    let http_task = tokio::spawn(async move {
        let (mut socket, _) = http_listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await
            .unwrap();
    });

    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = proxy_listener.local_addr().unwrap();
    let proxy_task = tokio::spawn(async move {
        let (mut client, _) = proxy_listener.accept().await.unwrap();
        let mut greeting_head = [0u8; 2];
        client.read_exact(&mut greeting_head).await.unwrap();
        assert_eq!(greeting_head[0], 0x05);
        let mut methods = vec![0u8; usize::from(greeting_head[1])];
        client.read_exact(&mut methods).await.unwrap();
        client.write_all(&[0x05, 0x00]).await.unwrap();

        let mut head = [0u8; 4];
        client.read_exact(&mut head).await.unwrap();
        assert_eq!(&head[0..3], &[0x05, 0x01, 0x00]);
        match head[3] {
            0x01 => {
                let mut skip = [0u8; 6];
                client.read_exact(&mut skip).await.unwrap();
            }
            0x03 => {
                let mut len = [0u8; 1];
                client.read_exact(&mut len).await.unwrap();
                let mut skip = vec![0u8; usize::from(len[0]) + 2];
                client.read_exact(&mut skip).await.unwrap();
            }
            other => panic!("unexpected socks5 atyp: 0x{other:02x}"),
        }
        let mut upstream = TcpStream::connect(http_addr).await.unwrap();
        client
            .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    });

    let proxy = reqwest::Proxy::all(format!("socks5h://{proxy_addr}")).unwrap();
    let client = crate::http_client_builder()
        .no_proxy()
        .proxy(proxy)
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let body = client
        .get("http://socks-test.invalid/ping")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, "ok");

    http_task.await.unwrap();
    proxy_task.abort();
}
