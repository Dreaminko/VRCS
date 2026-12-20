use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RECENT_SENT_TTL: Duration = Duration::from_secs(15);
const RECENT_SENT_CAPACITY: usize = 16;

#[derive(Default)]
struct RecentSentState {
    next_id: u64,
    entries: VecDeque<RecentSentEntry>,
}

struct RecentSentEntry {
    id: u64,
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos", test)),
        expect(dead_code)
    )]
    text: String,
    at: Instant,
}

#[derive(Clone, Default)]
pub(super) struct RecentSentTracker {
    inner: Arc<Mutex<RecentSentState>>,
}

impl RecentSentTracker {
    pub(super) fn record(&self, text: &str, now: Instant) -> Option<u64> {
        let normalized = normalize_echo_text(text);
        if normalized.is_empty() {
            return None;
        }
        let mut guard = self.inner.lock().expect("recent OSC sent lock");
        prune_recent_sent(&mut guard.entries, now);
        if guard.entries.len() == RECENT_SENT_CAPACITY {
            guard.entries.pop_front();
        }
        guard.next_id = guard.next_id.wrapping_add(1);
        let id = guard.next_id;
        guard.entries.push_back(RecentSentEntry {
            id,
            text: normalized,
            at: now,
        });
        Some(id)
    }

    pub(super) fn remove(&self, id: u64) {
        let mut guard = self.inner.lock().expect("recent OSC sent lock");
        if let Some(index) = guard.entries.iter().position(|entry| entry.id == id) {
            guard.entries.remove(index);
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn consume(&self, text: &str, now: Instant) -> bool {
        let normalized = normalize_echo_text(text);
        if normalized.is_empty() {
            return false;
        }
        let mut guard = self.inner.lock().expect("recent OSC sent lock");
        prune_recent_sent(&mut guard.entries, now);
        let Some(index) = guard
            .entries
            .iter()
            .position(|entry| entry.text == normalized)
        else {
            return false;
        };
        guard.entries.remove(index);
        true
    }
}

fn normalize_echo_text(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_owned()
}

fn prune_recent_sent(entries: &mut VecDeque<RecentSentEntry>, now: Instant) {
    while entries
        .front()
        .is_some_and(|entry| now.saturating_duration_since(entry.at) > RECENT_SENT_TTL)
    {
        entries.pop_front();
    }
}
