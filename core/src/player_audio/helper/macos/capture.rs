//! macOS /dev/bpf* multi-interface packet capture and PID UDP socket attribution.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{c_char, c_int, c_uint, c_ulong};
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::super::{encode_packet_into, packet};
use super::auth::monotonic_us;
use super::bpf_filter::{BpfProgram, DLT_EN10MB, DLT_NULL, DLT_RAW, bpf_filter_for_dlt};
use crate::vrchat_process::{self, ProcessIdentity};

const BIOCGBLEN: c_ulong = 0x4004_4266;
const BIOCSBLEN: c_ulong = 0xC004_4266;
const BIOCSETF: c_ulong = 0x8010_4267;
const BIOCGDLT: c_ulong = 0x4004_426A;
const BIOCSETIF: c_ulong = 0x8020_426C;
const BIOCIMMEDIATE: c_ulong = 0x8004_4270;
const BIOCSSEESENT: c_ulong = 0x8004_4277;

#[repr(C)]
struct IfReq {
    ifr_name: [c_char; 16],
    ifr_ifru: [u8; 16],
}

const _: () = assert!(std::mem::size_of::<IfReq>() == 32);

#[repr(C)]
struct BpfHdr {
    tv_sec: i32,
    tv_usec: i32,
    bh_caplen: u32,
    bh_datalen: u32,
    bh_hdrlen: u16,
}

struct BpfHandle {
    fd: c_int,
    buf: Vec<u8>,
    dlt: c_uint,
}

impl Drop for BpfHandle {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
        }
    }
}

impl BpfHandle {
    fn open(iface: &str) -> io::Result<Self> {
        let mut fd: c_int = -1;
        let mut last_err = io::Error::new(io::ErrorKind::NotFound, "no available /dev/bpf*");
        for i in 0..256 {
            let path = format!("/dev/bpf{i}\0");
            let opened =
                unsafe { libc::open(path.as_ptr().cast(), libc::O_RDONLY | libc::O_NONBLOCK) };
            if opened >= 0 {
                fd = opened;
                break;
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::EBUSY) => continue,
                Some(libc::ENOENT) => {
                    last_err = err;
                    break;
                }
                _ => return Err(err),
            }
        }
        if fd < 0 {
            return Err(last_err);
        }
        let mut handle = Self {
            fd,
            buf: Vec::new(),
            dlt: 0,
        };
        let mut req_len: c_uint = 262_144;
        if unsafe { libc::ioctl(fd, BIOCSBLEN, &mut req_len) } < 0 {
            req_len = 0;
            if unsafe { libc::ioctl(fd, BIOCGBLEN, &mut req_len) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let mut ifreq = IfReq {
            ifr_name: [0; 16],
            ifr_ifru: [0; 16],
        };
        let bytes = iface.as_bytes();
        if bytes.is_empty() || bytes.len() >= ifreq.ifr_name.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid interface name",
            ));
        }
        for (dst, &src) in ifreq.ifr_name.iter_mut().zip(bytes.iter()) {
            *dst = src as c_char;
        }
        if unsafe { libc::ioctl(fd, BIOCSETIF, &ifreq) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let immediate: c_uint = 1;
        if unsafe { libc::ioctl(fd, BIOCIMMEDIATE, &immediate) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let see_sent: c_uint = 1;
        if unsafe { libc::ioctl(fd, BIOCSSEESENT, &see_sent) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut dlt: c_uint = 0;
        if unsafe { libc::ioctl(fd, BIOCGDLT, &mut dlt) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Self::install_filter_with(dlt, |program| {
            if unsafe { libc::ioctl(fd, BIOCSETF, program) } < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })?;
        handle.buf.resize(req_len as usize, 0);
        handle.dlt = dlt;
        Ok(handle)
    }

    fn install_filter_with<F>(dlt: c_uint, mut set_filter: F) -> io::Result<()>
    where
        F: FnMut(&BpfProgram) -> io::Result<()>,
    {
        let filter = bpf_filter_for_dlt(dlt).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!("unsupported BPF data link type {dlt}"),
            )
        })?;
        let program = BpfProgram {
            bf_len: filter.len() as c_uint,
            bf_insns: filter.as_ptr(),
        };
        set_filter(&program)
    }
}

fn active_ipv4_interfaces() -> BTreeMap<String, HashSet<Ipv4Addr>> {
    let mut map: BTreeMap<String, HashSet<Ipv4Addr>> = BTreeMap::new();
    let required = (libc::IFF_UP | libc::IFF_RUNNING) as c_uint;
    let loopback = libc::IFF_LOOPBACK as c_uint;
    unsafe {
        let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut addrs) != 0 {
            return map;
        }
        let mut cur = addrs;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_name.is_null()
                && !ifa.ifa_addr.is_null()
                && (ifa.ifa_flags & required) == required
                && (ifa.ifa_flags & loopback) == 0
                && (*ifa.ifa_addr).sa_family as c_int == libc::AF_INET
            {
                let name = std::ffi::CStr::from_ptr(ifa.ifa_name)
                    .to_string_lossy()
                    .into_owned();
                let sin = &*(ifa.ifa_addr.cast::<libc::sockaddr_in>());
                let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                map.entry(name).or_default().insert(ip);
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(addrs);
    }
    map
}

const PROC_PIDFDSOCKETINFO: c_int = 3;
const PROX_FDTYPE_SOCKET: u32 = 2;
const SOCKINFO_IN: c_int = 1;
const SOCKET_FDINFO_SIZE: usize = 792;
const OFF_SOI_PROTOCOL: usize = 180;
const OFF_SOI_FAMILY: usize = 184;
const OFF_SOI_KIND: usize = 256;
const OFF_IN_LPORT: usize = 268;

fn read_i32_ne(bytes: &[u8], offset: usize) -> i32 {
    i32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn owned_udp_ports(pid: u32) -> HashSet<u16> {
    let mut ports = HashSet::new();
    let Ok(pid_i32) = i32::try_from(pid) else {
        return ports;
    };
    let required =
        unsafe { libc::proc_pidinfo(pid_i32, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if required <= 0 {
        return ports;
    }
    let fd_size = std::mem::size_of::<libc::proc_fdinfo>();
    let count = (required as usize / fd_size).saturating_add(32);
    let mut fds = vec![
        libc::proc_fdinfo {
            proc_fd: 0,
            proc_fdtype: 0,
        };
        count
    ];
    let written = unsafe {
        libc::proc_pidinfo(
            pid_i32,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            (fds.len() * fd_size) as c_int,
        )
    };
    if written <= 0 {
        return ports;
    }
    let actual = (written as usize / fd_size).min(fds.len());
    let mut info = [0u8; SOCKET_FDINFO_SIZE];
    for fd in &fds[..actual] {
        if fd.proc_fdtype != PROX_FDTYPE_SOCKET {
            continue;
        }
        let len = unsafe {
            libc::proc_pidfdinfo(
                pid_i32,
                fd.proc_fd,
                PROC_PIDFDSOCKETINFO,
                info.as_mut_ptr().cast(),
                SOCKET_FDINFO_SIZE as c_int,
            )
        };
        if len < SOCKET_FDINFO_SIZE as c_int {
            continue;
        }
        if read_i32_ne(&info, OFF_SOI_PROTOCOL) != libc::IPPROTO_UDP
            || !matches!(
                read_i32_ne(&info, OFF_SOI_FAMILY),
                libc::AF_INET | libc::AF_INET6
            )
            || read_i32_ne(&info, OFF_SOI_KIND) != SOCKINFO_IN
        {
            continue;
        }
        let raw_port = read_i32_ne(&info, OFF_IN_LPORT) as u32;
        let port = u16::from_be((raw_port & 0xffff) as u16);
        if port != 0 {
            ports.insert(port);
        }
    }
    ports
}

struct PortCache {
    pid: u32,
    ports: HashSet<u16>,
    refreshed: Instant,
}

impl PortCache {
    fn new(pid: u32) -> Self {
        Self {
            pid,
            ports: owned_udp_ports(pid),
            refreshed: Instant::now(),
        }
    }

    fn owns(&mut self, local_port: u16) -> bool {
        if self.refreshed.elapsed() >= Duration::from_millis(500) {
            self.ports = owned_udp_ports(self.pid);
            self.refreshed = Instant::now();
        }
        if self.ports.contains(&local_port) {
            return true;
        }
        if self.refreshed.elapsed() >= Duration::from_millis(100) {
            self.ports = owned_udp_ports(self.pid);
            self.refreshed = Instant::now();
            return self.ports.contains(&local_port);
        }
        false
    }
}

fn strip_link_header(dlt: c_uint, frame: &[u8]) -> Option<&[u8]> {
    match dlt {
        DLT_NULL => {
            if frame.len() < 4 {
                return None;
            }
            let af = u32::from_ne_bytes(frame[..4].try_into().ok()?);
            (af == libc::AF_INET as u32).then_some(&frame[4..])
        }
        DLT_EN10MB => {
            if frame.len() < 14 {
                return None;
            }
            let mut ethertype = u16::from_be_bytes([frame[12], frame[13]]);
            let mut off = 14usize;
            while ethertype == 0x8100 || ethertype == 0x88A8 {
                if frame.len() < off + 4 {
                    return None;
                }
                ethertype = u16::from_be_bytes([frame[off + 2], frame[off + 3]]);
                off += 4;
            }
            (ethertype == 0x0800).then_some(&frame[off..])
        }
        DLT_RAW => Some(frame),
        _ => None,
    }
}

fn drain_bpf_buffer(
    handle: &BpfHandle,
    total: usize,
    ports: &mut PortCache,
    reassembler: &mut packet::Ipv4Reassembler,
    writer: &Mutex<UnixStream>,
    out_batch: &mut Vec<u8>,
) -> Result<(), String> {
    let mut offset = 0usize;
    let now = Instant::now();
    while offset + std::mem::size_of::<BpfHdr>() <= total {
        let hdr =
            unsafe { std::ptr::read_unaligned(handle.buf.as_ptr().add(offset).cast::<BpfHdr>()) };
        let hdr_len = hdr.bh_hdrlen as usize;
        let cap_len = hdr.bh_caplen as usize;
        if hdr_len == 0 || offset + hdr_len + cap_len > total {
            break;
        }
        let frame = &handle.buf[offset + hdr_len..offset + hdr_len + cap_len];
        if let Some(ip_bytes) = strip_link_header(handle.dlt, frame)
            && let Some(dgram) = reassembler.reassemble(ip_bytes, now)
            && packet::encrypted(dgram.payload)
        {
            let matched = if dgram.source.port() == packet::PHOTON_PORT {
                Some((dgram.destination, dgram.source, true))
            } else if dgram.destination.port() == packet::PHOTON_PORT {
                Some((dgram.source, dgram.destination, false))
            } else {
                None
            };
            if let Some((local, remote, incoming)) = matched
                && ports.owns(local.port())
            {
                encode_packet_into(
                    out_batch,
                    monotonic_us(),
                    incoming,
                    local.ip().octets(),
                    local.port(),
                    remote.ip().octets(),
                    remote.port(),
                    dgram.payload[3..7].try_into().unwrap(),
                    dgram.payload,
                )
                .map_err(|error| format!("Packet encode failed: {error}"))?;
                if out_batch.len() >= 16 * 1024 && flush_batch(writer, out_batch).is_err() {
                    return Err("Packet event channel closed".into());
                }
            }
        }
        let step = (hdr_len + cap_len + 3) & !3;
        if step == 0 {
            break;
        }
        offset += step;
    }
    Ok(())
}

pub(super) fn capture_loop(
    owner: ProcessIdentity,
    stop: &AtomicBool,
    writer: &Mutex<UnixStream>,
) -> Result<(), String> {
    let mut handles: BTreeMap<String, BpfHandle> = BTreeMap::new();
    let mut iface_checked = Instant::now() - Duration::from_secs(5);
    let mut alive_checked = Instant::now();
    let mut ports = PortCache::new(owner.pid);
    let mut reassembler = packet::Ipv4Reassembler::default();
    let mut out_batch = Vec::with_capacity(16 * 1024);

    while !stop.load(Ordering::Relaxed) {
        if iface_checked.elapsed() >= Duration::from_secs(2) {
            let current = active_ipv4_interfaces();
            handles.retain(|name, _| current.contains_key(name));
            let mut last_open_error = None;
            for name in current.keys() {
                if !handles.contains_key(name) {
                    match BpfHandle::open(name) {
                        Ok(handle) => {
                            handles.insert(name.clone(), handle);
                        }
                        Err(err) => last_open_error = Some(err),
                    }
                }
            }
            if handles.is_empty()
                && let Some(err) = last_open_error
            {
                return Err(format!("Cannot open macOS BPF capture: {err}"));
            }
            iface_checked = Instant::now();
        }
        if alive_checked.elapsed() >= Duration::from_secs(1) {
            if !vrchat_process::is_alive(owner) {
                return Ok(());
            }
            alive_checked = Instant::now();
        }
        if handles.is_empty() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let mut pollfds: Vec<libc::pollfd> = handles
            .values()
            .map(|h| libc::pollfd {
                fd: h.fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        let ready = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, 200) };
        if ready < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("macOS BPF poll failed: {err}"));
        }
        if ready == 0 {
            continue;
        }
        let mut failed_ifaces = Vec::new();
        for (pfd, (name, handle)) in pollfds.iter().zip(handles.iter_mut()) {
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                failed_ifaces.push(name.clone());
                continue;
            }
            if pfd.revents & libc::POLLIN == 0 {
                continue;
            }
            let n =
                unsafe { libc::read(handle.fd, handle.buf.as_mut_ptr().cast(), handle.buf.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                if matches!(err.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
                    continue;
                }
                failed_ifaces.push(name.clone());
                continue;
            }
            drain_bpf_buffer(
                handle,
                n as usize,
                &mut ports,
                &mut reassembler,
                writer,
                &mut out_batch,
            )?;
        }
        for name in failed_ifaces {
            handles.remove(&name);
        }
        if !out_batch.is_empty() && flush_batch(writer, &mut out_batch).is_err() {
            return Err("Packet event channel closed".into());
        }
    }
    Ok(())
}

fn flush_batch(writer: &Mutex<UnixStream>, batch: &mut Vec<u8>) -> io::Result<()> {
    let mut guard = writer.lock().unwrap();
    guard.write_all(batch)?;
    guard.flush()?;
    batch.clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::bpf_filter::tests::{eval_bpf, ipv4_udp_packet, wrap_eth, wrap_null};
    use super::*;

    #[test]
    fn bpf_handle_installs_filter_for_supported_dlts_and_rejects_unsupported() {
        let photon = ipv4_udp_packet(5, packet::PHOTON_PORT, 53000);
        let unrelated = ipv4_udp_packet(5, 443, 53000);

        for (dlt, accepted, rejected) in [
            (
                DLT_EN10MB,
                wrap_eth(0x0800, &photon),
                wrap_eth(0x0800, &unrelated),
            ),
            (
                DLT_NULL,
                wrap_null(libc::AF_INET as u32, &photon),
                wrap_null(libc::AF_INET as u32, &unrelated),
            ),
            (DLT_RAW, photon.clone(), unrelated.clone()),
        ] {
            let mut installed = false;
            BpfHandle::install_filter_with(dlt, |program| {
                installed = true;
                assert!(program.bf_len > 0);
                assert!(!program.bf_insns.is_null());
                let slice = unsafe {
                    std::slice::from_raw_parts(program.bf_insns, program.bf_len as usize)
                };
                assert_ne!(eval_bpf(slice, &accepted), 0);
                assert_eq!(eval_bpf(slice, &rejected), 0);
                Ok(())
            })
            .expect("supported DLT should install BPF filter");
            assert!(installed, "BIOCSETF callback must run for DLT {dlt}");
        }

        // Unsupported DLT must return Unsupported and never invoke BIOCSETF.
        let mut called = false;
        let err = BpfHandle::install_filter_with(999, |_| {
            called = true;
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Unsupported);
        assert!(!called);

        // BIOCSETF ioctl failure must propagate as an error.
        let ioctl_err = BpfHandle::install_filter_with(DLT_EN10MB, |_| {
            Err(io::Error::from_raw_os_error(libc::EINVAL))
        })
        .unwrap_err();
        assert_eq!(ioctl_err.raw_os_error(), Some(libc::EINVAL));
    }

    #[test]
    fn strips_null_ethernet_and_vlan_link_headers() {
        let mut null_frame = (libc::AF_INET as u32).to_ne_bytes().to_vec();
        null_frame.extend_from_slice(&[0x45, 0x00]);
        assert_eq!(
            strip_link_header(DLT_NULL, &null_frame),
            Some(&[0x45, 0x00][..])
        );

        let mut vlan = vec![0u8; 18];
        vlan[12..14].copy_from_slice(&0x8100u16.to_be_bytes());
        vlan[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
        vlan.extend_from_slice(&[0x45, 0x01]);
        assert_eq!(
            strip_link_header(DLT_EN10MB, &vlan),
            Some(&[0x45, 0x01][..])
        );

        assert_eq!(
            strip_link_header(DLT_RAW, &[0x45, 0x02]),
            Some(&[0x45, 0x02][..])
        );
    }

    #[test]
    fn owned_udp_ports_includes_ipv4_and_dual_stack_ipv6_sockets() {
        let v4 = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let v4_port = v4.local_addr().unwrap().port();
        let v6 = std::net::UdpSocket::bind("[::1]:0").unwrap();
        let v6_port = v6.local_addr().unwrap().port();
        let ports = owned_udp_ports(std::process::id());
        assert!(ports.contains(&v4_port));
        assert!(ports.contains(&v6_port));
    }
}
