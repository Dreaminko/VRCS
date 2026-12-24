use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::RawQuery;
use axum::routing::get;
use axum::{Json, Router};
use futures_util::SinkExt;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

const SERVICE_TYPE: &str = "_oscjson._tcp.local.";
const MDNS_INITIAL_GRACE: Duration = Duration::from_secs(2);
const RESCAN_DELAY: Duration = Duration::from_secs(1);
const FALLBACK_BACKOFF: &[Duration] = &[
    Duration::from_secs(3),
    Duration::from_secs(6),
    Duration::from_secs(10),
    Duration::from_secs(15),
];

type BoxFuturePort = Pin<Box<dyn Future<Output = Option<u16>> + Send>>;
type FallbackProbeFn = Arc<dyn Fn() -> BoxFuturePort + Send + Sync>;

#[derive(Clone)]
struct DiscoveryRuntime {
    enable_mdns: bool,
    mdns_initial_grace: Duration,
    rescan_delay: Duration,
    fallback_backoff: &'static [Duration],
    probe_fallback: FallbackProbeFn,
}

impl DiscoveryRuntime {
    fn production() -> Self {
        Self {
            enable_mdns: true,
            mdns_initial_grace: MDNS_INITIAL_GRACE,
            rescan_delay: RESCAN_DELAY,
            fallback_backoff: FALLBACK_BACKOFF,
            probe_fallback: Arc::new(|| {
                Box::pin(super::oscquery_fallback::probe_local_vrchat_port())
            }),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum OscQueryConsumer {
    MuteSync = 0,
    UniText = 1,
}

#[derive(Clone)]
pub(crate) struct OscQueryDiscovery {
    consumers: Arc<Mutex<[bool; 2]>>,
    active_tx: watch::Sender<bool>,
    endpoint_tx: watch::Sender<Option<u16>>,
    rescan: Arc<Notify>,
}

impl OscQueryDiscovery {
    pub(crate) fn new(shutdown: watch::Receiver<bool>) -> Self {
        Self::new_with_runtime(shutdown, DiscoveryRuntime::production())
    }

    fn new_with_runtime(shutdown: watch::Receiver<bool>, runtime: DiscoveryRuntime) -> Self {
        let consumers = Arc::new(Mutex::new([false; 2]));
        let (active_tx, active_rx) = watch::channel(false);
        let (endpoint_tx, _) = watch::channel(None);
        let rescan = Arc::new(Notify::new());
        tokio::spawn(run_discovery(
            active_rx,
            shutdown,
            endpoint_tx.clone(),
            Arc::clone(&rescan),
            runtime,
        ));
        Self {
            consumers,
            active_tx,
            endpoint_tx,
            rescan,
        }
    }

    pub(crate) fn set_enabled(&self, consumer: OscQueryConsumer, enabled: bool) {
        let any_enabled = {
            let mut guard = self.consumers.lock().expect("OSCQuery consumer lock");
            guard[consumer as usize] = enabled;
            guard[0] || guard[1]
        };
        self.active_tx.send_if_modified(|current| {
            if *current == any_enabled {
                false
            } else {
                *current = any_enabled;
                true
            }
        });
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Option<u16>> {
        self.endpoint_tx.subscribe()
    }

    pub(crate) fn report_unavailable(&self, port: u16) {
        let cleared = self.endpoint_tx.send_if_modified(|current| {
            if *current == Some(port) {
                *current = None;
                true
            } else {
                false
            }
        });
        if cleared {
            self.rescan.notify_one();
        }
    }
}

async fn run_discovery(
    mut active_rx: watch::Receiver<bool>,
    mut shutdown: watch::Receiver<bool>,
    endpoint_tx: watch::Sender<Option<u16>>,
    rescan: Arc<Notify>,
    runtime: DiscoveryRuntime,
) {
    loop {
        if *shutdown.borrow() {
            break;
        }
        if !*active_rx.borrow() {
            endpoint_tx.send_if_modified(|current| {
                if current.is_some() {
                    *current = None;
                    true
                } else {
                    false
                }
            });
            tokio::select! {
                _ = shutdown.changed() => continue,
                _ = active_rx.changed() => continue,
            }
        }

        if let Some(port) = discover_vrchat_port(&mut active_rx, &mut shutdown, &runtime).await {
            endpoint_tx.send_replace(Some(port));
            tokio::select! {
                _ = shutdown.changed() => continue,
                _ = active_rx.changed() => continue,
                _ = rescan.notified() => {
                    tokio::select! {
                        _ = tokio::time::sleep(runtime.rescan_delay) => {},
                        _ = shutdown.changed() => {},
                        _ = active_rx.changed() => {},
                    }
                }
            }
        }
    }
}

fn start_mdns_browse() -> Result<(ServiceDaemon, mdns_sd::Receiver<ServiceEvent>), String> {
    let daemon = ServiceDaemon::new().map_err(|error| error.to_string())?;
    match daemon.browse(SERVICE_TYPE) {
        Ok(services) => Ok((daemon, services)),
        Err(error) => {
            let _ = daemon.shutdown();
            Err(error.to_string())
        }
    }
}

fn shutdown_mdns(mdns: Option<(ServiceDaemon, mdns_sd::Receiver<ServiceEvent>)>) {
    if let Some((daemon, _)) = mdns {
        let _ = daemon.stop_browse(SERVICE_TYPE);
        let _ = daemon.shutdown();
    }
}

async fn next_mdns_event(
    mdns: &Option<(ServiceDaemon, mdns_sd::Receiver<ServiceEvent>)>,
) -> Result<ServiceEvent, String> {
    match mdns {
        Some((_, services)) => services.recv_async().await.map_err(|e| e.to_string()),
        None => std::future::pending().await,
    }
}

async fn poll_active_probe(probe: &mut Option<BoxFuturePort>) -> Option<u16> {
    match probe {
        Some(fut) => fut.await,
        None => std::future::pending().await,
    }
}

async fn discover_vrchat_port(
    active_rx: &mut watch::Receiver<bool>,
    shutdown: &mut watch::Receiver<bool>,
    runtime: &DiscoveryRuntime,
) -> Option<u16> {
    let mut mdns = if runtime.enable_mdns {
        match start_mdns_browse() {
            Ok(pair) => Some(pair),
            Err(error) => {
                tracing::debug!(
                    %error,
                    "VRChat OSCQuery mDNS browse failed; falling back to local port probing"
                );
                None
            }
        }
    } else {
        None
    };

    let initial_delay = if mdns.is_some() {
        runtime.mdns_initial_grace
    } else {
        Duration::ZERO
    };
    let fallback_sleep = tokio::time::sleep(initial_delay);
    tokio::pin!(fallback_sleep);
    let mut active_probe: Option<BoxFuturePort> = None;
    let mut backoff_index = 0usize;

    loop {
        if !*active_rx.borrow() || *shutdown.borrow() {
            shutdown_mdns(mdns);
            return None;
        }
        tokio::select! {
            event = next_mdns_event(&mdns), if mdns.is_some() => match event {
                Ok(ServiceEvent::ServiceResolved(info))
                    if info.get_fullname().to_ascii_lowercase().contains("vrchat-client")
                        && info.get_port() != 0
                        && info.get_addresses().iter().any(|addr| is_local_ip(addr.to_ip_addr())) =>
                {
                    let port = info.get_port();
                    shutdown_mdns(mdns);
                    return Some(port);
                }
                Ok(_) => continue,
                Err(error) => {
                    tracing::debug!(
                        %error,
                        "VRChat OSCQuery mDNS stream closed; continuing with local fallback"
                    );
                    shutdown_mdns(mdns.take());
                    if active_probe.is_none() {
                        fallback_sleep.as_mut().reset(tokio::time::Instant::now());
                    }
                }
            },
            () = &mut fallback_sleep, if active_probe.is_none() => {
                active_probe = Some((runtime.probe_fallback)());
            },
            found = poll_active_probe(&mut active_probe), if active_probe.is_some() => {
                active_probe = None;
                if let Some(port) = found {
                    tracing::info!(port, "Discovered VRChat OSCQuery endpoint via local fallback");
                    shutdown_mdns(mdns);
                    return Some(port);
                }
                let delay = runtime
                    .fallback_backoff
                    .get(backoff_index)
                    .or_else(|| runtime.fallback_backoff.last())
                    .copied()
                    .unwrap_or(Duration::from_secs(15));
                backoff_index = backoff_index.saturating_add(1);
                fallback_sleep
                    .as_mut()
                    .reset(tokio::time::Instant::now() + delay);
            },
            _ = active_rx.changed() => {
                shutdown_mdns(mdns);
                return None;
            }
            _ = shutdown.changed() => {
                shutdown_mdns(mdns);
                return None;
            }
        }
    }
}

fn is_local_ip(ip: IpAddr) -> bool {
    ip.is_loopback() || std::net::UdpSocket::bind(SocketAddr::new(ip, 0)).is_ok()
}

pub(crate) type OscQueryWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub(crate) async fn connect_ws_and_listen(port: u16, paths: &[&str]) -> Result<OscQueryWs, String> {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"))
        .await
        .map_err(|error| error.to_string())?;
    for path in paths {
        ws.send(Message::Text(
            json!({ "COMMAND": "LISTEN", "DATA": path })
                .to_string()
                .into(),
        ))
        .await
        .map_err(|error| error.to_string())?;
    }
    Ok(ws)
}

pub(crate) struct OscQueryAdvertisement {
    daemon: ServiceDaemon,
    fullname: String,
    task: JoinHandle<()>,
}

impl OscQueryAdvertisement {
    pub(crate) async fn start(osc_udp_port: u16) -> Result<Self, String> {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|error| error.to_string())?;
        let http_port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let router = Router::new()
            .route(
                "/",
                get(move |RawQuery(query): RawQuery| async move {
                    let wants_host_info = query.as_deref().is_some_and(|raw| {
                        raw.split('&')
                            .any(|part| part.split('=').next() == Some("HOST_INFO"))
                    });
                    Json(if wants_host_info {
                        host_info_json(osc_udp_port)
                    } else {
                        root_node_json()
                    })
                }),
            )
            .route("/avatar", get(|| async { Json(avatar_node_json()) }));
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        let daemon = ServiceDaemon::new().map_err(|error| error.to_string())?;
        let info = ServiceInfo::new(
            SERVICE_TYPE,
            "VRCS-UniText",
            "VRCS-UniText.local.",
            "127.0.0.1",
            http_port,
            None::<HashMap<String, String>>,
        )
        .map_err(|error| error.to_string())?;
        let fullname = info.get_fullname().to_string();
        if let Err(error) = daemon.register(info) {
            task.abort();
            let _ = daemon.shutdown();
            return Err(error.to_string());
        }
        Ok(Self {
            daemon,
            fullname,
            task,
        })
    }
}

impl Drop for OscQueryAdvertisement {
    fn drop(&mut self) {
        self.task.abort();
        if let Ok(receiver) = self.daemon.unregister(&self.fullname) {
            let _ = receiver.recv_timeout(Duration::from_millis(100));
        }
        let _ = self.daemon.shutdown();
    }
}

fn host_info_json(osc_udp_port: u16) -> Value {
    json!({
        "NAME": "VRCS-UniText",
        "OSC_IP": "127.0.0.1",
        "OSC_PORT": osc_udp_port,
        "OSC_TRANSPORT": "UDP",
        "EXTENSIONS": { "ACCESS": true, "VALUE": true },
    })
}

fn avatar_node_json() -> Value {
    json!({
        "FULL_PATH": "/avatar",
        "ACCESS": 1,
    })
}

fn root_node_json() -> Value {
    json!({
        "DESCRIPTION": "root",
        "FULL_PATH": "/",
        "ACCESS": 0,
        "CONTENTS": {
            "avatar": avatar_node_json(),
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use axum::extract::RawQuery;
    use axum::http::StatusCode;
    use axum::routing::get;
    use axum::{Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;
    use tokio::sync::watch;

    use super::*;
    use crate::osc::oscquery_fallback::probe_candidate_ports;
    use crate::vrchat_mute_sync::VrchatMuteSync;

    async fn spawn_mock_vrchat_oscquery(muted: bool) -> (u16, JoinHandle<()>) {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let router = Router::new()
            .route(
                "/",
                get(|RawQuery(query): RawQuery| async move {
                    if query.as_deref() == Some("HOST_INFO") {
                        (
                            StatusCode::OK,
                            Json(json!({
                                "NAME": "VRChat-Client-Mock",
                                "OSC_IP": "127.0.0.1",
                                "OSC_PORT": 9000,
                                "OSC_TRANSPORT": "UDP"
                            })),
                        )
                    } else {
                        (StatusCode::OK, Json(json!({ "FULL_PATH": "/" })))
                    }
                }),
            )
            .route(
                "/avatar/parameters/MuteSelf",
                get(move || async move {
                    Json(json!({
                        "FULL_PATH": "/avatar/parameters/MuteSelf",
                        "ACCESS": 1,
                        "TYPE": "T",
                        "VALUE": [muted]
                    }))
                }),
            );
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (port, handle)
    }

    #[tokio::test]
    async fn fallback_discovers_and_rediscovers_mock_vrchat_server() {
        const TEST_BACKOFF: &[Duration] = &[Duration::from_millis(20)];

        let (port1, server1) = spawn_mock_vrchat_oscquery(false).await;
        let candidate_ports = Arc::new(Mutex::new(vec![port1]));
        let probe_ports = Arc::clone(&candidate_ports);

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let runtime = DiscoveryRuntime {
            enable_mdns: false,
            mdns_initial_grace: Duration::ZERO,
            rescan_delay: Duration::from_millis(20),
            fallback_backoff: TEST_BACKOFF,
            probe_fallback: Arc::new(move || {
                let ports = probe_ports.lock().unwrap().clone();
                Box::pin(async move { probe_candidate_ports(&ports).await })
            }),
        };
        let discovery = OscQueryDiscovery::new_with_runtime(shutdown_rx, runtime);
        let mut endpoint_rx = discovery.subscribe();

        discovery.set_enabled(OscQueryConsumer::MuteSync, true);

        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if *endpoint_rx.borrow_and_update() == Some(port1) {
                    break;
                }
                endpoint_rx.changed().await.unwrap();
            }
        })
        .await
        .expect("timed out waiting for initial fallback discovery");

        // Simulate VRChat restarting on a new ephemeral port.
        server1.abort();
        let (port2, server2) = spawn_mock_vrchat_oscquery(true).await;
        *candidate_ports.lock().unwrap() = vec![port1, port2];
        discovery.report_unavailable(port1);

        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if *endpoint_rx.borrow_and_update() == Some(port2) {
                    break;
                }
                endpoint_rx.changed().await.unwrap();
            }
        })
        .await
        .expect("timed out waiting for fallback rediscovery after restart");

        // Disabling all consumers clears the endpoint.
        discovery.set_enabled(OscQueryConsumer::MuteSync, false);
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if endpoint_rx.borrow_and_update().is_none() {
                    break;
                }
                endpoint_rx.changed().await.unwrap();
            }
        })
        .await
        .expect("timed out waiting for endpoint clear on disable");

        let _ = shutdown_tx.send(true);
        server2.abort();
    }

    #[tokio::test]
    async fn mute_sync_learns_mute_state_via_local_fallback_http_server() {
        const TEST_BACKOFF: &[Duration] = &[Duration::from_millis(20)];

        let (port, server) = spawn_mock_vrchat_oscquery(false).await;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let runtime = DiscoveryRuntime {
            enable_mdns: false,
            mdns_initial_grace: Duration::ZERO,
            rescan_delay: Duration::from_millis(20),
            fallback_backoff: TEST_BACKOFF,
            probe_fallback: Arc::new(move || {
                Box::pin(async move { probe_candidate_ports(&[port]).await })
            }),
        };
        let discovery = OscQueryDiscovery::new_with_runtime(shutdown_rx.clone(), runtime);
        let mute_sync = VrchatMuteSync::new_with_discovery(true, shutdown_rx, discovery);
        let mut status_rx = mute_sync.subscribe();

        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let status = status_rx.borrow_and_update().clone();
                if status.connection == "connected" && status.muted == Some(false) {
                    break;
                }
                status_rx.changed().await.unwrap();
            }
        })
        .await
        .expect("timed out waiting for VrchatMuteSync to learn mute state via fallback");

        let _ = shutdown_tx.send(true);
        server.abort();
    }
}
