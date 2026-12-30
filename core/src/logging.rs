//! Tracing initialization and in-memory log ring buffer for diagnostics & TUI.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use tracing_subscriber::fmt::writer::{MakeWriter, MakeWriterExt};

const MAX_LOG_ENTRIES: usize = 500;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LogEntry {
    pub seq: u64,
    pub level: String,
    pub line: String,
}

#[derive(Debug, Clone, Copy)]
pub struct TracingOptions<'a> {
    pub log_dir: Option<&'a Path>,
    pub log_to_stderr: bool,
}

pub struct LoggingGuard {
    _guard: Option<tracing_appender::non_blocking::WorkerGuard>,
}

struct LogRingBuffer {
    next_seq: u64,
    entries: VecDeque<LogEntry>,
}

impl LogRingBuffer {
    fn new() -> Self {
        Self {
            next_seq: 1,
            entries: VecDeque::with_capacity(MAX_LOG_ENTRIES),
        }
    }

    fn push(&mut self, line: String) {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            return;
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        let level = detect_level(trimmed).to_owned();
        if self.entries.len() >= MAX_LOG_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(LogEntry {
            seq,
            level,
            line: trimmed.to_owned(),
        });
    }

    fn snapshot(&self, after_seq: Option<u64>, limit: usize) -> (Vec<LogEntry>, u64) {
        let latest_seq = self.entries.back().map_or(0, |entry| entry.seq);
        let clamped_limit = limit.clamp(1, MAX_LOG_ENTRIES);
        let mut items: Vec<LogEntry> = self
            .entries
            .iter()
            .filter(|entry| after_seq.is_none_or(|seq| entry.seq > seq))
            .cloned()
            .collect();
        if items.len() > clamped_limit {
            let drain = items.len() - clamped_limit;
            items.drain(..drain);
        }
        (items, latest_seq)
    }
}

fn detect_level(line: &str) -> &'static str {
    for token in line.split_whitespace().take(4) {
        let normalized = token.trim_matches(|ch: char| !ch.is_ascii_alphabetic());
        match normalized {
            "ERROR" => return "ERROR",
            "WARN" => return "WARN",
            "INFO" => return "INFO",
            "DEBUG" => return "DEBUG",
            "TRACE" => return "TRACE",
            _ => {}
        }
    }
    "INFO"
}

static LOG_BUFFER: LazyLock<Mutex<LogRingBuffer>> =
    LazyLock::new(|| Mutex::new(LogRingBuffer::new()));

pub fn recent_logs(after_seq: Option<u64>, limit: usize) -> (Vec<LogEntry>, u64) {
    LOG_BUFFER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .snapshot(after_seq, limit)
}

#[derive(Clone, Copy)]
struct RingMakeWriter;

struct RingLineWriter {
    buf: Vec<u8>,
}

impl Write for RingLineWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for RingLineWriter {
    fn drop(&mut self) {
        if self.buf.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(&self.buf);
        let mut guard = LOG_BUFFER.lock().unwrap_or_else(|error| error.into_inner());
        for line in text.lines() {
            guard.push(line.to_owned());
        }
    }
}

impl<'a> MakeWriter<'a> for RingMakeWriter {
    type Writer = RingLineWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RingLineWriter { buf: Vec::new() }
    }
}

pub fn init_tracing(log_dir: Option<&Path>) -> Result<LoggingGuard, String> {
    init_tracing_with_options(TracingOptions {
        log_dir,
        log_to_stderr: true,
    })
}

pub fn init_tracing_with_options(options: TracingOptions<'_>) -> Result<LoggingGuard, String> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "vrcs_core=info,vrcs_desktop_lib=info,tower_http=info".into());
    if let Some(log_dir) = options.log_dir {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(log_dir)
                .map_err(|error| format!("Failed to create private log directory: {error}"))?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir_all(log_dir).map_err(|error| {
            format!(
                "Failed to create log directory {}: {error}",
                log_dir.display()
            )
        })?;
        let appender = tracing_appender::rolling::RollingFileAppender::builder()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("errorlog")
            .filename_suffix("log")
            .max_log_files(7)
            .build(log_dir)
            .map_err(|error| format!("Failed to create log file: {error}"))?;
        let (file_writer, guard) = tracing_appender::non_blocking(appender);
        let init_result = if options.log_to_stderr {
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_env_filter(filter)
                .with_writer(file_writer.and(RingMakeWriter).and(std::io::stderr))
                .try_init()
        } else {
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_env_filter(filter)
                .with_writer(file_writer.and(RingMakeWriter))
                .try_init()
        };
        init_result.map_err(|error| format!("Failed to initialize logging: {error}"))?;
        Ok(LoggingGuard {
            _guard: Some(guard),
        })
    } else {
        let init_result = if options.log_to_stderr {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(RingMakeWriter.and(std::io::stderr))
                .try_init()
        } else {
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_env_filter(filter)
                .with_writer(RingMakeWriter)
                .try_init()
        };
        init_result.map_err(|error| format!("Failed to initialize logging: {error}"))?;
        Ok(LoggingGuard { _guard: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_tracks_sequence_levels_and_bounds() {
        let mut ring = LogRingBuffer::new();
        ring.push("2026-12-30T12:00:00Z  WARN vrcs_core: test warning".into());
        ring.push("2026-12-30T12:00:01Z ERROR vrcs_core: test error".into());
        let (entries, latest) = ring.snapshot(None, 10);
        assert_eq!(latest, 2);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].level, "WARN");
        assert_eq!(entries[1].level, "ERROR");

        let (incremental, _) = ring.snapshot(Some(1), 10);
        assert_eq!(incremental.len(), 1);
        assert_eq!(incremental[0].seq, 2);
    }
}
