//! Linux network-capture helper protocol, /proc attribution, packet parsing, and memory scan.
//! Only authenticated keys and already-attributed datagrams cross the privilege boundary.

pub(crate) mod packet;

#[cfg(target_os = "linux")]
pub(crate) use crate::procfs;

#[cfg(target_os = "linux")]
mod capture;

#[cfg(target_os = "linux")]
mod runner;

#[cfg(target_os = "linux")]
mod scan;

#[cfg(target_os = "linux")]
pub(crate) use runner::run;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub(crate) use macos::run;

#[cfg(any(target_os = "linux", target_os = "macos", all(unix, test)))]
mod unix_runner;

#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod wire {
    use std::io::{self, Read, Write};
    use zeroize::{Zeroize, Zeroizing};

    pub(crate) const VERSION: u16 = crate::platform_capabilities::NETWORK_HELPER_PROTOCOL_VERSION;
    const MAX_FRAME: usize = 1024 * 1024;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct Packet {
        pub monotonic_us: u64,
        pub incoming: bool,
        pub local_ip: [u8; 4],
        pub local_port: u16,
        pub remote_ip: [u8; 4],
        pub remote_port: u16,
        pub challenge: [u8; 4],
        pub payload: Vec<u8>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct ScanProgress {
        pub request: u64,
        pub scanned: u64,
        pub total: u64,
        pub candidates: u64,
        pub elapsed_ms: u64,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct ScanResult {
        pub request: u64,
        pub key: Option<Zeroizing<[u8; 32]>>,
        pub scanned: u64,
        pub candidates: u64,
        pub elapsed_ms: u64,
        pub error: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum Command {
        Scan { request: u64, packets: Vec<Vec<u8>> },
        Cancel { request: u64 },
        Shutdown,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum Event {
        Hello {
            version: u16,
            token: String,
            pid: u32,
            starttime: u64,
            monotonic_us: u64,
        },
        Packet(Packet),
        ScanProgress(ScanProgress),
        ScanResult(ScanResult),
        Status {
            fatal: bool,
            detail: String,
        },
    }

    pub(crate) fn write_command(writer: &mut impl Write, command: &Command) -> io::Result<()> {
        let mut frame = vec![0; 4];
        match command {
            Command::Scan { request, packets } => {
                frame.push(1);
                frame.extend_from_slice(&request.to_le_bytes());
                frame.extend_from_slice(&(packets.len() as u32).to_le_bytes());
                for packet in packets {
                    let length = u32::try_from(packet.len()).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidInput, "packet too large")
                    })?;
                    frame.extend_from_slice(&length.to_le_bytes());
                    frame.extend_from_slice(packet);
                }
            }
            Command::Cancel { request } => {
                frame.push(2);
                frame.extend_from_slice(&request.to_le_bytes());
            }
            Command::Shutdown => frame.push(3),
        }
        write_coalesced_frame(writer, &mut frame)
    }

    pub(crate) fn read_command(reader: &mut impl Read) -> io::Result<Option<Command>> {
        let Some(body) = read_frame(reader)? else {
            return Ok(None);
        };
        let mut cursor = Cursor::new(&body);
        let command = match cursor.byte()? {
            1 => {
                let request = cursor.u64()?;
                let count = cursor.u32()? as usize;
                if count > 8 {
                    return Err(invalid("too many scan packets"));
                }
                let mut packets = Vec::with_capacity(count);
                for _ in 0..count {
                    packets.push(cursor.bytes()?.to_vec());
                }
                Command::Scan { request, packets }
            }
            2 => Command::Cancel {
                request: cursor.u64()?,
            },
            3 => Command::Shutdown,
            _ => return Err(invalid("unknown command")),
        };
        if cursor.remaining() != 0 {
            return Err(invalid("trailing command bytes"));
        }
        Ok(Some(command))
    }

    pub(crate) fn write_event(writer: &mut impl Write, event: &Event) -> io::Result<()> {
        if let Event::Packet(packet) = event {
            let mut frame = Vec::with_capacity(4 + 27 + packet.payload.len());
            encode_packet_into(
                &mut frame,
                packet.monotonic_us,
                packet.incoming,
                packet.local_ip,
                packet.local_port,
                packet.remote_ip,
                packet.remote_port,
                packet.challenge,
                &packet.payload,
            )?;
            writer.write_all(&frame)?;
            return writer.flush();
        }
        let capacity = match event {
            Event::ScanResult(result) => 70 + result.error.as_ref().map_or(0, String::len),
            _ => 64,
        };
        let mut frame = Zeroizing::new(Vec::with_capacity(4 + capacity));
        frame.extend_from_slice(&[0; 4]);
        write_event_body(&mut frame, event)?;
        write_coalesced_frame(writer, &mut frame)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode_packet_into(
        out: &mut Vec<u8>,
        monotonic_us: u64,
        incoming: bool,
        local_ip: [u8; 4],
        local_port: u16,
        remote_ip: [u8; 4],
        remote_port: u16,
        challenge: [u8; 4],
        payload: &[u8],
    ) -> io::Result<()> {
        let start = out.len();
        out.extend_from_slice(&[0; 4]);
        out.push(11);
        out.extend_from_slice(&monotonic_us.to_le_bytes());
        out.push(u8::from(incoming));
        out.extend_from_slice(&local_ip);
        out.extend_from_slice(&local_port.to_be_bytes());
        out.extend_from_slice(&remote_ip);
        out.extend_from_slice(&remote_port.to_be_bytes());
        out.extend_from_slice(&challenge);
        let length = u32::try_from(payload.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "packet too large"))?;
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(payload);
        let frame_length = u32::try_from(out.len() - start - 4)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
        out[start..start + 4].copy_from_slice(&frame_length.to_le_bytes());
        Ok(())
    }

    fn write_event_body(frame: &mut Vec<u8>, event: &Event) -> io::Result<()> {
        match event {
            Event::Hello {
                version,
                token,
                pid,
                starttime,
                monotonic_us,
            } => {
                frame.push(10);
                frame.extend_from_slice(&version.to_be_bytes());
                put_string(frame, token)?;
                frame.extend_from_slice(&pid.to_le_bytes());
                frame.extend_from_slice(&starttime.to_le_bytes());
                frame.extend_from_slice(&monotonic_us.to_le_bytes());
            }
            Event::Packet(_) => unreachable!("Packet events use encode_packet_into"),
            Event::ScanProgress(progress) => {
                frame.push(12);
                frame.extend_from_slice(&progress.request.to_le_bytes());
                for value in [
                    progress.scanned,
                    progress.total,
                    progress.candidates,
                    progress.elapsed_ms,
                ] {
                    frame.extend_from_slice(&value.to_le_bytes());
                }
            }
            Event::ScanResult(result) => {
                frame.push(13);
                frame.extend_from_slice(&result.request.to_le_bytes());
                frame.push(u8::from(result.key.is_some()));
                frame.extend_from_slice(&result.scanned.to_le_bytes());
                frame.extend_from_slice(&result.candidates.to_le_bytes());
                frame.extend_from_slice(&result.elapsed_ms.to_le_bytes());
                frame.extend_from_slice(result.key.as_deref().unwrap_or(&[0; 32]));
                put_string(frame, result.error.as_deref().unwrap_or(""))?;
            }
            Event::Status { fatal, detail } => {
                frame.push(14);
                frame.push(u8::from(*fatal));
                put_string(frame, detail)?;
            }
        }
        Ok(())
    }

    pub(crate) fn read_event(reader: &mut impl Read) -> io::Result<Option<Event>> {
        let mut scratch = Zeroizing::new(Vec::new());
        read_event_with_buf(reader, &mut scratch)
    }

    pub(crate) fn read_event_with_buf(
        reader: &mut impl Read,
        scratch: &mut Vec<u8>,
    ) -> io::Result<Option<Event>> {
        if !read_frame_into(reader, scratch)? {
            return Ok(None);
        }
        let tag = scratch.first().copied();
        let event = (|| -> io::Result<Event> {
            let mut cursor = Cursor::new(scratch.as_slice());
            let event = match cursor.byte()? {
                10 => Event::Hello {
                    version: cursor.u16()?,
                    token: cursor.string()?,
                    pid: cursor.u32()?,
                    starttime: cursor.u64()?,
                    monotonic_us: cursor.u64()?,
                },
                11 => {
                    let monotonic_us = cursor.u64()?;
                    let incoming = cursor.byte()? != 0;
                    let local_ip = cursor.array()?;
                    let local_port = cursor.u16()?;
                    let remote_ip = cursor.array()?;
                    let remote_port = cursor.u16()?;
                    let challenge = cursor.array()?;
                    let payload = cursor.bytes()?.to_vec();
                    Event::Packet(Packet {
                        monotonic_us,
                        incoming,
                        local_ip,
                        local_port,
                        remote_ip,
                        remote_port,
                        challenge,
                        payload,
                    })
                }
                12 => Event::ScanProgress(ScanProgress {
                    request: cursor.u64()?,
                    scanned: cursor.u64()?,
                    total: cursor.u64()?,
                    candidates: cursor.u64()?,
                    elapsed_ms: cursor.u64()?,
                }),
                13 => {
                    let request = cursor.u64()?;
                    let present = cursor.byte()? != 0;
                    let scanned = cursor.u64()?;
                    let candidates = cursor.u64()?;
                    let elapsed_ms = cursor.u64()?;
                    let key = Zeroizing::new(cursor.array()?);
                    let error = cursor.string()?;
                    Event::ScanResult(ScanResult {
                        request,
                        key: present.then_some(key),
                        scanned,
                        candidates,
                        elapsed_ms,
                        error: (!error.is_empty()).then_some(error),
                    })
                }
                14 => Event::Status {
                    fatal: cursor.byte()? != 0,
                    detail: cursor.string()?,
                },
                _ => return Err(invalid("unknown event")),
            };
            if cursor.remaining() != 0 {
                return Err(invalid("trailing event bytes"));
            }
            Ok(event)
        })();
        if matches!(tag, Some(10 | 13)) {
            scratch.zeroize();
        }
        event.map(Some)
    }

    fn write_coalesced_frame(writer: &mut impl Write, frame: &mut [u8]) -> io::Result<()> {
        let length = frame
            .len()
            .checked_sub(4)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
        frame[..4].copy_from_slice(&length.to_le_bytes());
        writer.write_all(frame)?;
        writer.flush()
    }

    fn read_frame_into(reader: &mut impl Read, body: &mut Vec<u8>) -> io::Result<bool> {
        let mut header = [0; 4];
        let mut read = 0;
        while read < header.len() {
            match reader.read(&mut header[read..])? {
                0 if read == 0 => return Ok(false),
                0 => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short frame")),
                count => read += count,
            }
        }
        let length = u32::from_le_bytes(header) as usize;
        if length > MAX_FRAME {
            return Err(invalid("frame too large"));
        }
        body.resize(length, 0);
        reader.read_exact(body)?;
        Ok(true)
    }

    fn read_frame(reader: &mut impl Read) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let mut body = Zeroizing::new(Vec::new());
        if read_frame_into(reader, &mut body)? {
            Ok(Some(body))
        } else {
            Ok(None)
        }
    }

    fn put_string(body: &mut Vec<u8>, value: &str) -> io::Result<()> {
        let bytes = value.as_bytes();
        let length = u32::try_from(bytes.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "string too large"))?;
        body.extend_from_slice(&length.to_le_bytes());
        body.extend_from_slice(bytes);
        Ok(())
    }

    fn invalid(message: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, message)
    }

    struct Cursor<'a> {
        bytes: &'a [u8],
        at: usize,
    }
    impl<'a> Cursor<'a> {
        fn new(bytes: &'a [u8]) -> Self {
            Self { bytes, at: 0 }
        }
        fn remaining(&self) -> usize {
            self.bytes.len() - self.at
        }
        fn take(&mut self, length: usize) -> io::Result<&'a [u8]> {
            let end = self
                .at
                .checked_add(length)
                .filter(|end| *end <= self.bytes.len())
                .ok_or_else(|| invalid("truncated frame"))?;
            let value = &self.bytes[self.at..end];
            self.at = end;
            Ok(value)
        }
        fn byte(&mut self) -> io::Result<u8> {
            Ok(self.take(1)?[0])
        }
        fn u16(&mut self) -> io::Result<u16> {
            Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
        }
        fn u32(&mut self) -> io::Result<u32> {
            Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
        }
        fn u64(&mut self) -> io::Result<u64> {
            Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
        }
        fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
            Ok(self.take(N)?.try_into().unwrap())
        }
        fn bytes(&mut self) -> io::Result<&'a [u8]> {
            let length = self.u32()? as usize;
            self.take(length)
        }
        fn string(&mut self) -> io::Result<String> {
            String::from_utf8(self.bytes()?.to_vec())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid string"))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn wire_round_trips_packets_and_scan_requests() {
            let packet = Packet {
                monotonic_us: 42,
                incoming: true,
                local_ip: [192, 0, 2, 2],
                local_port: 53000,
                remote_ip: [203, 0, 113, 1],
                remote_port: 27002,
                challenge: [1, 2, 3, 4],
                payload: vec![7; 40],
            };
            let hello = Event::Hello {
                version: VERSION,
                token: "token".into(),
                pid: 7,
                starttime: 11,
                monotonic_us: 13,
            };
            let mut wire = Vec::new();
            write_event(&mut wire, &hello).unwrap();
            assert_eq!(read_event(&mut &wire[..]).unwrap(), Some(hello));

            let mut wire = Vec::new();
            write_event(&mut wire, &Event::Packet(packet.clone())).unwrap();
            assert_eq!(
                read_event(&mut &wire[..]).unwrap(),
                Some(Event::Packet(packet))
            );

            let command = Command::Scan {
                request: 9,
                packets: vec![vec![1; 40], vec![2; 41]],
            };
            let mut wire = Vec::new();
            write_command(&mut wire, &command).unwrap();
            assert_eq!(read_command(&mut &wire[..]).unwrap(), Some(command));
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
use wire::encode_packet_into;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use wire::{
    Command, Event, ScanResult, VERSION, read_event, read_event_with_buf, write_command,
};
