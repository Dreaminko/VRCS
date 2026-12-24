//! Local fallback discovery for VRChat's OSCQuery HTTP server when mDNS
//! (`_oscjson._tcp.local.`) is unavailable (for example, macOS + Obelisk FX
//! or mDNS-blocked network environments).

#[cfg(any(target_os = "linux", windows, test))]
use std::collections::HashSet;
use std::net::Ipv4Addr;
#[cfg(any(target_os = "linux", windows, test))]
use std::net::Ipv6Addr;
use std::time::Duration;

use serde_json::Value;
use tokio::task::JoinSet;

const PROBE_TIMEOUT: Duration = Duration::from_millis(800);
const MAX_PROBE_CONCURRENCY: usize = 4;
const MAX_CANDIDATE_PORTS: usize = 32;
const MAX_HOST_INFO_BYTES: usize = 64 * 1024;
#[cfg(target_os = "macos")]
const LSOF_TIMEOUT: Duration = Duration::from_secs(3);

/// Enumerates candidate localhost TCP ports belonging to VRChat (or its
/// compatibility runtime/wrapper processes) and probes `/?HOST_INFO` on each
/// until a valid VRChat OSCQuery server responds.
pub(crate) async fn probe_local_vrchat_port() -> Option<u16> {
    let candidates = collect_candidate_ports().await;
    if candidates.is_empty() {
        return None;
    }
    tracing::debug!(
        candidate_count = candidates.len(),
        "Probing local candidate ports for VRChat OSCQuery HOST_INFO"
    );
    probe_candidate_ports(&candidates).await
}

/// Validates a parsed `/?HOST_INFO` JSON payload against VRChat's OSCQuery
/// schema (`NAME` matching `vrchat-client` case-insensitively and a valid
/// non-zero `OSC_PORT`).
pub(crate) fn is_valid_vrchat_host_info(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    let name_matches = obj
        .get("NAME")
        .and_then(Value::as_str)
        .is_some_and(|name| name.to_ascii_lowercase().contains("vrchat-client"));
    let port_valid = obj
        .get("OSC_PORT")
        .and_then(Value::as_u64)
        .is_some_and(|port| (1..=u64::from(u16::MAX)).contains(&port));
    name_matches && port_valid
}

/// Probes candidate `127.0.0.1:<port>/?HOST_INFO` endpoints with short timeouts
/// and bounded concurrency, returning the first verified VRChat OSCQuery port.
pub(crate) async fn probe_candidate_ports(ports: &[u16]) -> Option<u16> {
    let deduped = dedup_and_cap_ports(ports.iter().copied());
    if deduped.is_empty() {
        return None;
    }

    let client = match crate::http_client_builder()
        .no_proxy()
        .timeout(PROBE_TIMEOUT)
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            tracing::debug!(%error, "Failed to build HTTP client for OSCQuery fallback probe");
            return None;
        }
    };

    let mut remaining = deduped.into_iter();
    let mut in_flight = JoinSet::new();

    for _ in 0..MAX_PROBE_CONCURRENCY {
        let Some(port) = remaining.next() else {
            break;
        };
        let client = client.clone();
        in_flight.spawn(async move { probe_single_port(&client, port).await.then_some(port) });
    }

    while let Some(result) = in_flight.join_next().await {
        if let Ok(Some(port)) = result {
            in_flight.abort_all();
            return Some(port);
        }
        if let Some(port) = remaining.next() {
            let client = client.clone();
            in_flight.spawn(async move { probe_single_port(&client, port).await.then_some(port) });
        }
    }

    None
}

async fn probe_single_port(client: &reqwest::Client, port: u16) -> bool {
    let url = format!("http://127.0.0.1:{port}/?HOST_INFO");
    let Ok(mut response) = client.get(url).send().await else {
        return false;
    };
    if !response.status().is_success() {
        return false;
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_HOST_INFO_BYTES as u64)
    {
        return false;
    }

    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len().saturating_add(chunk.len()) > MAX_HOST_INFO_BYTES {
            return false;
        }
        body.extend_from_slice(&chunk);
    }

    serde_json::from_slice::<Value>(&body)
        .map(|value| is_valid_vrchat_host_info(&value))
        .unwrap_or(false)
}

fn dedup_and_cap_ports(ports: impl IntoIterator<Item = u16>) -> Vec<u16> {
    let mut out = Vec::new();
    for port in ports {
        if port == 0 || out.contains(&port) {
            continue;
        }
        out.push(port);
        if out.len() >= MAX_CANDIDATE_PORTS {
            break;
        }
    }
    out
}

#[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
fn is_local_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_unspecified()
}

#[cfg(any(target_os = "linux", windows, test))]
fn is_local_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() {
        return true;
    }
    ip.to_ipv4_mapped().is_some_and(is_local_ipv4)
}

#[cfg(target_os = "macos")]
async fn collect_candidate_ports() -> Vec<u16> {
    let priority_pid = tokio::task::spawn_blocking(|| {
        crate::vrchat_process::game()
            .ok()
            .flatten()
            .map(|(owner, _)| owner.pid)
    })
    .await
    .ok()
    .flatten();

    let mut cmd = tokio::process::Command::new("lsof");
    cmd.args(["-nP", "-iTCP", "-sTCP:LISTEN"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);

    let output = match tokio::time::timeout(LSOF_TIMEOUT, cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            tracing::debug!(%error, "lsof unavailable for OSCQuery local fallback");
            return Vec::new();
        }
        Err(_) => {
            tracing::debug!("lsof timed out during OSCQuery local fallback");
            return Vec::new();
        }
    };

    if output.stdout.is_empty() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_lsof_listen_ports(&stdout, priority_pid, std::process::id())
}

#[cfg(any(target_os = "macos", test))]
fn is_macos_vrchat_command(command: &str) -> bool {
    let normalized = command.replace("\\x20", " ").to_ascii_lowercase();
    normalized.starts_with("vrchat")
        || normalized.starts_with("fexdarwin")
        || normalized.starts_with("voile")
        || normalized.starts_with("wine")
}

#[cfg(any(target_os = "macos", test))]
fn parse_lsof_local_port(endpoint: &str) -> Option<u16> {
    let (host, port_str) = endpoint.rsplit_once(':')?;
    let port = port_str.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    let is_local = match host {
        "*" | "localhost" | "[::]" | "[::1]" => true,
        _ => host.parse::<Ipv4Addr>().ok().is_some_and(is_local_ipv4),
    };
    is_local.then_some(port)
}

#[cfg(any(target_os = "macos", test))]
fn parse_lsof_listen_ports(output: &str, priority_pid: Option<u32>, self_pid: u32) -> Vec<u16> {
    let mut primary = Vec::new();
    let mut secondary = Vec::new();

    for line in output.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 5 {
            continue;
        }
        if tokens.last().copied() != Some("(LISTEN)") {
            continue;
        }
        if tokens.get(tokens.len() - 3).copied() != Some("TCP") {
            continue;
        }
        let command = tokens[0];
        let Ok(pid) = tokens[1].parse::<u32>() else {
            continue;
        };
        if pid == self_pid {
            continue;
        }
        let Some(port) = parse_lsof_local_port(tokens[tokens.len() - 2]) else {
            continue;
        };
        if priority_pid == Some(pid) {
            primary.push(port);
        } else if is_macos_vrchat_command(command) {
            secondary.push(port);
        }
    }

    dedup_and_cap_ports(primary.into_iter().chain(secondary))
}

#[cfg(target_os = "linux")]
async fn collect_candidate_ports() -> Vec<u16> {
    tokio::task::spawn_blocking(collect_linux_candidate_ports)
        .await
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn collect_linux_candidate_ports() -> Vec<u16> {
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    let self_pid = std::process::id();
    let priority_pid = crate::vrchat_process::game()
        .ok()
        .flatten()
        .map(|(owner, _)| owner.pid);

    let mut secondary_pids = Vec::new();
    let my_uid = unsafe { libc::geteuid() };
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            if pid == self_pid || priority_pid == Some(pid) {
                continue;
            }
            if entry
                .metadata()
                .ok()
                .is_none_or(|meta| meta.uid() != my_uid)
            {
                continue;
            }
            let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
            let cmdline = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let cmdline_str = String::from_utf8_lossy(&cmdline);
            if is_linux_vrchat_process(&comm, &cmdline_str) {
                secondary_pids.push(pid);
            }
        }
    }

    let primary_inodes = priority_pid
        .map(read_linux_socket_inodes)
        .unwrap_or_default();
    let mut secondary_inodes = HashSet::new();
    for pid in secondary_pids {
        secondary_inodes.extend(read_linux_socket_inodes(pid));
    }

    if primary_inodes.is_empty() && secondary_inodes.is_empty() {
        return Vec::new();
    }

    let mut listeners = Vec::new();
    if let Ok(tcp) = fs::read_to_string("/proc/net/tcp") {
        listeners.extend(parse_proc_net_tcp_listen_inodes(&tcp));
    }
    if let Ok(tcp6) = fs::read_to_string("/proc/net/tcp6") {
        listeners.extend(parse_proc_net_tcp6_listen_inodes(&tcp6));
    }

    select_linux_listen_ports(&listeners, &primary_inodes, &secondary_inodes)
}

#[cfg(target_os = "linux")]
fn read_linux_socket_inodes(pid: u32) -> HashSet<u64> {
    let mut inodes = HashSet::new();
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return inodes;
    };
    for entry in entries.flatten() {
        let Ok(target) = std::fs::read_link(entry.path()) else {
            continue;
        };
        if let Some(inode) = target
            .to_str()
            .and_then(|s| s.strip_prefix("socket:["))
            .and_then(|s| s.strip_suffix(']'))
            .and_then(|s| s.parse::<u64>().ok())
        {
            inodes.insert(inode);
        }
    }
    inodes
}

#[cfg(any(target_os = "linux", test))]
fn is_linux_vrchat_process(comm: &str, cmdline: &str) -> bool {
    let comm_lower = comm.trim().to_ascii_lowercase();
    let cmd_lower = cmdline.to_ascii_lowercase();
    comm_lower.contains("vrchat")
        || cmd_lower.contains("vrchat.exe")
        || comm_lower.starts_with("wine")
        || comm_lower.contains("proton")
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_net_tcp_listen_inodes(table: &str) -> Vec<(u16, u64)> {
    let mut out = Vec::new();
    for line in table.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let Some(_slot) = fields.next() else {
            continue;
        };
        let Some(local_addr) = fields.next() else {
            continue;
        };
        let Some(_remote_addr) = fields.next() else {
            continue;
        };
        let Some(state) = fields.next() else {
            continue;
        };
        if !state.eq_ignore_ascii_case("0A") {
            continue;
        }
        let Some((ip_hex, port_hex)) = local_addr.split_once(':') else {
            continue;
        };
        let (Ok(ip_raw), Ok(port)) = (
            u32::from_str_radix(ip_hex, 16),
            u16::from_str_radix(port_hex, 16),
        ) else {
            continue;
        };
        if port == 0 || !is_local_ipv4(Ipv4Addr::from(ip_raw.to_ne_bytes())) {
            continue;
        }
        let Some(inode) = fields.nth(5).and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };
        if inode != 0 {
            out.push((port, inode));
        }
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_net_tcp6_listen_inodes(table: &str) -> Vec<(u16, u64)> {
    let mut out = Vec::new();
    for line in table.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let Some(_slot) = fields.next() else {
            continue;
        };
        let Some(local_addr) = fields.next() else {
            continue;
        };
        let Some(_remote_addr) = fields.next() else {
            continue;
        };
        let Some(state) = fields.next() else {
            continue;
        };
        if !state.eq_ignore_ascii_case("0A") {
            continue;
        }
        let Some((ip_hex, port_hex)) = local_addr.split_once(':') else {
            continue;
        };
        let (Some(ip), Ok(port)) = (parse_proc_ipv6(ip_hex), u16::from_str_radix(port_hex, 16))
        else {
            continue;
        };
        if port == 0 || !is_local_ipv6(ip) {
            continue;
        }
        let Some(inode) = fields.nth(5).and_then(|value| value.parse::<u64>().ok()) else {
            continue;
        };
        if inode != 0 {
            out.push((port, inode));
        }
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_ipv6(hex: &str) -> Option<Ipv6Addr> {
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for i in 0..4 {
        let word = u32::from_str_radix(&hex[i * 8..(i + 1) * 8], 16).ok()?;
        bytes[i * 4..(i + 1) * 4].copy_from_slice(&word.to_ne_bytes());
    }
    Some(Ipv6Addr::from(bytes))
}

#[cfg(any(target_os = "linux", test))]
fn select_linux_listen_ports(
    listeners: &[(u16, u64)],
    primary_inodes: &HashSet<u64>,
    secondary_inodes: &HashSet<u64>,
) -> Vec<u16> {
    let primary = listeners
        .iter()
        .filter(|(_, inode)| primary_inodes.contains(inode))
        .map(|(port, _)| *port);
    let secondary = listeners
        .iter()
        .filter(|(_, inode)| secondary_inodes.contains(inode))
        .map(|(port, _)| *port);
    dedup_and_cap_ports(primary.chain(secondary))
}

#[cfg(windows)]
async fn collect_candidate_ports() -> Vec<u16> {
    tokio::task::spawn_blocking(collect_windows_candidate_ports)
        .await
        .unwrap_or_default()
}

#[cfg(windows)]
fn collect_windows_candidate_ports() -> Vec<u16> {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    let Some((owner, _)) = crate::vrchat_process::game().ok().flatten() else {
        return Vec::new();
    };
    let mut target_pids = HashSet::new();
    target_pids.insert(owner.pid);

    let mut ipv4_rows = Vec::new();
    unsafe {
        let mut length = 0u32;
        let first = GetExtendedTcpTable(
            None,
            &mut length,
            false,
            AF_INET.0 as u32,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if first == ERROR_INSUFFICIENT_BUFFER.0 && length > 0 && length <= 4 * 1024 * 1024 {
            let mut buffer = vec![0u32; (length as usize).div_ceil(4)];
            let mut buf_len = (buffer.len() * 4) as u32;
            if GetExtendedTcpTable(
                Some(buffer.as_mut_ptr().cast()),
                &mut buf_len,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            ) == 0
            {
                let header_size = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
                let count = buffer[0] as usize;
                let max_count = (buffer.len() * 4).saturating_sub(header_size)
                    / std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
                if count <= max_count {
                    let rows_ptr = buffer
                        .as_ptr()
                        .cast::<u8>()
                        .add(header_size)
                        .cast::<MIB_TCPROW_OWNER_PID>();
                    for row in std::slice::from_raw_parts(rows_ptr, count) {
                        ipv4_rows.push((
                            row.dwOwningPid,
                            Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes()),
                            u16::from_be(row.dwLocalPort as u16),
                        ));
                    }
                }
            }
        }
    }

    let mut ipv6_rows = Vec::new();
    unsafe {
        let mut length = 0u32;
        let first = GetExtendedTcpTable(
            None,
            &mut length,
            false,
            AF_INET6.0 as u32,
            TCP_TABLE_OWNER_PID_LISTENER,
            0,
        );
        if first == ERROR_INSUFFICIENT_BUFFER.0 && length > 0 && length <= 4 * 1024 * 1024 {
            let mut buffer = vec![0u32; (length as usize).div_ceil(4)];
            let mut buf_len = (buffer.len() * 4) as u32;
            if GetExtendedTcpTable(
                Some(buffer.as_mut_ptr().cast()),
                &mut buf_len,
                false,
                AF_INET6.0 as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            ) == 0
            {
                let header_size = std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table);
                let count = buffer[0] as usize;
                let max_count = (buffer.len() * 4).saturating_sub(header_size)
                    / std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
                if count <= max_count {
                    let rows_ptr = buffer
                        .as_ptr()
                        .cast::<u8>()
                        .add(header_size)
                        .cast::<MIB_TCP6ROW_OWNER_PID>();
                    for row in std::slice::from_raw_parts(rows_ptr, count) {
                        ipv6_rows.push((
                            row.dwOwningPid,
                            Ipv6Addr::from(row.ucLocalAddr),
                            u16::from_be(row.dwLocalPort as u16),
                        ));
                    }
                }
            }
        }
    }

    collect_windows_listen_ports(&ipv4_rows, &ipv6_rows, &target_pids)
}

#[cfg(any(windows, test))]
fn collect_windows_listen_ports(
    ipv4_rows: &[(u32, Ipv4Addr, u16)],
    ipv6_rows: &[(u32, Ipv6Addr, u16)],
    target_pids: &HashSet<u32>,
) -> Vec<u16> {
    let v4 = ipv4_rows
        .iter()
        .filter(|(pid, ip, _)| target_pids.contains(pid) && is_local_ipv4(*ip))
        .map(|(_, _, port)| *port);
    let v6 = ipv6_rows
        .iter()
        .filter(|(pid, ip, _)| target_pids.contains(pid) && is_local_ipv6(*ip))
        .map(|(_, _, port)| *port);
    dedup_and_cap_ports(v4.chain(v6))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
async fn collect_candidate_ports() -> Vec<u16> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4};

    use axum::extract::RawQuery;
    use axum::http::StatusCode;
    use axum::routing::get;
    use axum::{Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn validates_vrchat_host_info_payloads() {
        assert!(is_valid_vrchat_host_info(&json!({
            "NAME": "VRChat-Client-987654",
            "OSC_IP": "127.0.0.1",
            "OSC_PORT": 9000,
            "OSC_TRANSPORT": "UDP"
        })));
        assert!(is_valid_vrchat_host_info(&json!({
            "NAME": "vrchat-client-lower",
            "OSC_PORT": 1
        })));
        assert!(is_valid_vrchat_host_info(&json!({
            "NAME": "VRCHAT-CLIENT",
            "OSC_PORT": 65535
        })));

        // Non-VRChat services
        assert!(!is_valid_vrchat_host_info(&json!({
            "NAME": "VRCS-UniText",
            "OSC_PORT": 9001
        })));
        assert!(!is_valid_vrchat_host_info(&json!({
            "status": "ok"
        })));

        // Invalid OSC_PORT values
        assert!(!is_valid_vrchat_host_info(&json!({
            "NAME": "VRChat-Client-1",
            "OSC_PORT": 0
        })));
        assert!(!is_valid_vrchat_host_info(&json!({
            "NAME": "VRChat-Client-1",
            "OSC_PORT": -1
        })));
        assert!(!is_valid_vrchat_host_info(&json!({
            "NAME": "VRChat-Client-1",
            "OSC_PORT": 70000
        })));
        assert!(!is_valid_vrchat_host_info(&json!({
            "NAME": "VRChat-Client-1",
            "OSC_PORT": "9000"
        })));
        assert!(!is_valid_vrchat_host_info(&json!({
            "NAME": "VRChat-Client-1"
        })));

        // Non-object JSON
        assert!(!is_valid_vrchat_host_info(&json!(["VRChat-Client-1"])));
        assert!(!is_valid_vrchat_host_info(&json!(null)));
    }

    #[test]
    fn parses_macos_lsof_output_for_obelisk_and_vrchat() {
        let sample = "\
COMMAND     PID   USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME
ControlCe   456   user   10u  IPv4 0x1111111111111111      0t0  TCP *:5000 (LISTEN)
voile-lkd 12340   user   19u  IPv4 0x2222222222222222      0t0  TCP 127.0.0.1:59260 (LISTEN)
fexdarwin 12345   user   42u  IPv4 0x3333333333333333      0t0  TCP 127.0.0.1:59258 (LISTEN)
fexdarwin 12345   user   43u  IPv4 0x3333333333333334      0t0  TCP *:59259 (LISTEN)
fexdarwin 12345   user   44u  IPv4 0x3333333333333335      0t0  TCP 192.168.1.20:59261 (LISTEN)
VRChat.ex 22222   user   30u  IPv6 0x4444444444444444      0t0  TCP [::]:51234 (LISTEN)
wine64-pr 22223   user   31u  IPv4 0x5555555555555555      0t0  TCP 0.0.0.0:51235 (LISTEN)
fexdarwin 99999   user   50u  IPv4 0x6666666666666666      0t0  TCP 127.0.0.1:60000 (LISTEN)
fexdarwin 12345   user   51u  IPv4 0x7777777777777777      0t0  TCP 127.0.0.1:59258 (LISTEN)
node      33333   user   20u  IPv4 0x8888888888888888      0t0  TCP 127.0.0.1:3000 (LISTEN)
";
        let ports = parse_lsof_listen_ports(sample, Some(12345), 99999);
        assert_eq!(ports, vec![59258, 59259, 59260, 51234, 51235]);
    }

    #[test]
    fn parses_linux_proc_net_tcp_and_tcp6_listeners() {
        let tcp = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:E77A 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1001 1 0000000000000000 100 0 0 10 0
   1: 00000000:C822 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1002 1 0000000000000000 100 0 0 10 0
   2: 0100007F:1F90 0100007F:9999 01 00000000:00000000 00:00000000 00000000  1000        0 1003 1 0000000000000000 100 0 0 10 0
   3: 0501A8C0:1F91 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1004 1 0000000000000000 100 0 0 10 0
";
        let tcp6 = "\
  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000000000000:E77B 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 2001 1 0000000000000000 100 0 0 10 0
   1: 0000000000000000FFFF00000100007F:E77C 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 2002 1 0000000000000000 100 0 0 10 0
";
        let mut listeners = parse_proc_net_tcp_listen_inodes(tcp);
        listeners.extend(parse_proc_net_tcp6_listen_inodes(tcp6));

        // 0xE77A = 59258, 0xC822 = 51234, 0xE77B = 59259, 0xE77C = 59260
        assert_eq!(
            listeners,
            vec![(59258, 1001), (51234, 1002), (59259, 2001), (59260, 2002)]
        );

        let primary = HashSet::from([2001]);
        let secondary = HashSet::from([1001, 2002]);
        assert_eq!(
            select_linux_listen_ports(&listeners, &primary, &secondary),
            vec![59259, 59258, 59260]
        );
        assert!(is_linux_vrchat_process("VRChat.exe", ""));
        assert!(is_linux_vrchat_process("wine64-preload", "VRChat.exe"));
        assert!(!is_linux_vrchat_process("firefox", "/usr/bin/firefox"));
    }

    #[test]
    fn filters_windows_tcp_listener_rows() {
        let target_pids = HashSet::from([4242]);
        let v4 = vec![
            (1000, Ipv4Addr::LOCALHOST, 5000),
            (4242, Ipv4Addr::new(192, 168, 1, 10), 5001),
            (4242, Ipv4Addr::LOCALHOST, 59258),
            (4242, Ipv4Addr::UNSPECIFIED, 59259),
            (4242, Ipv4Addr::LOCALHOST, 0),
        ];
        let v6 = vec![
            (4242, Ipv6Addr::UNSPECIFIED, 59260),
            (4242, Ipv6Addr::LOCALHOST, 59258),
            (9999, Ipv6Addr::LOCALHOST, 59261),
        ];
        assert_eq!(
            collect_windows_listen_ports(&v4, &v6, &target_pids),
            vec![59258, 59259, 59260]
        );
    }

    async fn spawn_mock_http(router: Router) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (port, handle)
    }

    #[tokio::test]
    async fn probes_candidate_ports_and_identifies_vrchat_host_info() {
        let non_vrchat = Router::new().route(
            "/",
            get(|| async {
                Json(json!({
                    "NAME": "OtherApp",
                    "OSC_IP": "127.0.0.1",
                    "OSC_PORT": 9000
                }))
            }),
        );
        let malformed = Router::new().route("/", get(|| async { (StatusCode::OK, "not json") }));
        let invalid_port = Router::new().route(
            "/",
            get(|| async {
                Json(json!({
                    "NAME": "VRChat-Client-BadPort",
                    "OSC_PORT": 0
                }))
            }),
        );
        let vrchat = Router::new().route(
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
                    (StatusCode::NOT_FOUND, Json(json!({})))
                }
            }),
        );

        let (p_non_vrchat, h1) = spawn_mock_http(non_vrchat).await;
        let (p_malformed, h2) = spawn_mock_http(malformed).await;
        let (p_invalid_port, h3) = spawn_mock_http(invalid_port).await;
        let (p_vrchat, h4) = spawn_mock_http(vrchat).await;

        assert_eq!(
            probe_candidate_ports(&[p_non_vrchat, p_malformed, p_invalid_port]).await,
            None
        );
        assert_eq!(
            probe_candidate_ports(&[p_non_vrchat, p_malformed, p_invalid_port, p_vrchat]).await,
            Some(p_vrchat)
        );

        h1.abort();
        h2.abort();
        h3.abort();
        h4.abort();
    }
}
