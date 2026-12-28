use std::collections::BTreeMap;

/// Monotonic revision tracker for snapshot-only bridge channels.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RevisionTracker {
    revision: u32,
}

impl RevisionTracker {
    #[cfg(any(windows, linux_vr, test))]
    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn advance(&mut self, revision: u32) -> bool {
        if revision <= self.revision {
            return false;
        }
        self.revision = revision;
        true
    }

    pub fn reset(&mut self) {
        self.revision = 0;
    }
}

/// Reusable single-slot request tracker for pending request ID allocation,
/// revision bumping, error storage, resolution, and cancellation.
#[derive(Debug, Clone)]
pub struct SingleRequestTracker<P> {
    #[cfg(any(windows, linux_vr, test))]
    sequence: u64,
    #[cfg(any(windows, linux_vr, test))]
    revision: u64,
    pending: Option<(u64, P)>,
    #[cfg(any(windows, linux_vr, test))]
    error: Option<String>,
}

impl<P> Default for SingleRequestTracker<P> {
    fn default() -> Self {
        Self {
            #[cfg(any(windows, linux_vr, test))]
            sequence: 0,
            #[cfg(any(windows, linux_vr, test))]
            revision: 0,
            pending: None,
            #[cfg(any(windows, linux_vr, test))]
            error: None,
        }
    }
}

impl<P> SingleRequestTracker<P> {
    #[cfg(any(windows, linux_vr, test))]
    pub fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn pending(&self) -> Option<&P> {
        self.pending.as_ref().map(|(_, payload)| payload)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn pending_mut(&mut self) -> Option<&mut P> {
        self.pending.as_mut().map(|(_, payload)| payload)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn error_cloned(&self) -> Option<String> {
        self.error().map(str::to_owned)
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn set_error(&mut self, error: Option<String>) {
        self.error = error;
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin(&mut self, make: impl FnOnce(u64) -> P) -> Option<u64> {
        if self.pending.is_some() {
            return None;
        }
        let id = self.sequence.checked_add(1)?;
        self.sequence = id;
        self.error = None;
        self.pending = Some((id, make(id)));
        self.revision = self.revision.wrapping_add(1);
        Some(id)
    }

    pub fn resolve(&mut self, id: u64, error: Option<String>) -> Option<P> {
        if !self
            .pending
            .as_ref()
            .is_some_and(|(pending_id, _)| *pending_id == id)
        {
            return None;
        }
        let (_, payload) = self.pending.take().expect("matching pending request");
        #[cfg(any(windows, linux_vr, test))]
        {
            self.error = error;
            self.revision = self.revision.wrapping_add(1);
        }
        #[cfg(not(any(windows, linux_vr, test)))]
        let _ = error;
        Some(payload)
    }

    pub fn cancel(&mut self, clear_error: bool) -> bool {
        let had_pending = self.pending.take().is_some();
        #[cfg(any(windows, linux_vr, test))]
        {
            if clear_error {
                self.error = None;
            }
            if had_pending {
                self.revision = self.revision.wrapping_add(1);
            }
        }
        #[cfg(not(any(windows, linux_vr, test)))]
        let _ = clear_error;
        had_pending
    }
}

/// Reusable keyed request tracker for multi-slot and concurrent request channels
/// (quick controls, automations, and player display).
#[derive(Debug, Clone)]
pub struct KeyedRequestTracker<K, R> {
    #[cfg(any(windows, linux_vr, test))]
    sequence: u32,
    revision: RevisionTracker,
    pending: BTreeMap<K, R>,
    errors: BTreeMap<K, String>,
    last_error: Option<String>,
}

impl<K, R> Default for KeyedRequestTracker<K, R> {
    fn default() -> Self {
        Self {
            #[cfg(any(windows, linux_vr, test))]
            sequence: 0,
            revision: RevisionTracker::default(),
            pending: BTreeMap::new(),
            errors: BTreeMap::new(),
            last_error: None,
        }
    }
}

impl<K: Ord, R> KeyedRequestTracker<K, R> {
    #[cfg(any(windows, linux_vr, test))]
    pub fn revision(&self) -> u32 {
        self.revision.revision()
    }

    pub fn advance_revision(&mut self, revision: u32) -> bool {
        self.revision.advance(revision)
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn is_pending(&self, key: &K) -> bool {
        self.pending.contains_key(key)
    }

    pub fn error(&self, key: &K) -> Option<&String> {
        self.errors.get(key)
    }

    pub fn last_error(&self) -> Option<&String> {
        self.last_error.as_ref()
    }

    pub fn clear_error(&mut self, key: &K) {
        self.errors.remove(key);
    }

    pub fn retain_errors(&mut self, mut keep: impl FnMut(&K, &mut String) -> bool) {
        self.errors.retain(|k, v| keep(k, v));
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn begin_with_key(&mut self, key: K, make: impl FnOnce(u32) -> R) -> Option<R>
    where
        R: Clone,
    {
        if self.pending.contains_key(&key) {
            return None;
        }
        let id = self.sequence.checked_add(1)?;
        self.sequence = id;
        self.errors.remove(&key);
        self.last_error = None;
        let request = make(id);
        self.pending.insert(key, request.clone());
        Some(request)
    }

    pub fn resolve(&mut self, key: &K, expected: &R, error: Option<String>) -> bool
    where
        K: Clone,
        R: PartialEq,
    {
        if self.pending.get(key) != Some(expected) {
            return false;
        }
        self.pending.remove(key);
        self.last_error = error.clone();
        if let Some(err) = error {
            self.errors.insert(key.clone(), err);
        } else {
            self.errors.remove(key);
        }
        true
    }

    pub fn cancel_pending(&mut self) {
        self.pending.clear();
    }

    pub fn reset(&mut self) {
        #[cfg(any(windows, linux_vr, test))]
        {
            self.sequence = 0;
        }
        self.revision.reset();
        self.pending.clear();
        self.errors.clear();
        self.last_error = None;
    }
}

impl<R: Clone> KeyedRequestTracker<u32, R> {
    #[cfg(any(windows, linux_vr, test))]
    pub fn begin_by_id(&mut self, make: impl FnOnce(u32) -> R) -> Option<R> {
        let id = self.sequence.checked_add(1)?;
        self.sequence = id;
        self.last_error = None;
        let request = make(id);
        self.pending.insert(id, request.clone());
        Some(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_tracker_allocates_resolves_and_cancels_cleanly() {
        let mut tracker = SingleRequestTracker::<&str>::default();
        assert!(!tracker.is_busy());
        assert_eq!(tracker.revision(), 0);

        let id1 = tracker.begin(|_| "first").unwrap();
        assert_eq!(id1, 1);
        assert!(tracker.is_busy());
        assert_eq!(tracker.revision(), 1);
        assert!(tracker.begin(|_| "overlap").is_none());

        // Mismatched ID is ignored without mutating state.
        assert!(tracker.resolve(id1 + 1, Some("stale".into())).is_none());
        assert!(tracker.is_busy());
        assert_eq!(tracker.error(), None);
        assert_eq!(tracker.revision(), 1);

        assert_eq!(tracker.resolve(id1, Some("failed".into())), Some("first"));
        assert!(!tracker.is_busy());
        assert_eq!(tracker.error(), Some("failed"));
        assert_eq!(tracker.revision(), 2);

        let id2 = tracker.begin(|_| "second").unwrap();
        assert_eq!(id2, 2);
        assert_eq!(tracker.error(), None);
        assert!(tracker.cancel(true));
        assert!(!tracker.is_busy());
        assert!(tracker.resolve(id2, None).is_none());
    }

    #[test]
    fn keyed_tracker_supports_per_key_and_concurrent_requests() {
        let mut keyed = KeyedRequestTracker::<String, (u32, &str)>::default();
        let req = keyed
            .begin_with_key("a".into(), |id| (id, "payload"))
            .unwrap();
        assert_eq!(req, (1, "payload"));
        assert!(keyed.begin_with_key("a".into(), |id| (id, "dup")).is_none());
        assert!(!keyed.resolve(&"a".into(), &(99, "payload"), None));
        assert!(keyed.is_pending(&"a".into()));
        assert!(keyed.resolve(&"a".into(), &req, Some("boom".into())));
        assert!(!keyed.is_pending(&"a".into()));
        assert_eq!(keyed.error(&"a".into()).map(String::as_str), Some("boom"));

        let mut concurrent = KeyedRequestTracker::<u32, u32>::default();
        let r1 = concurrent.begin_by_id(|id| id).unwrap();
        let r2 = concurrent.begin_by_id(|id| id).unwrap();
        assert_eq!((r1, r2), (1, 2));
        assert!(concurrent.has_pending());
        assert!(concurrent.resolve(&r1, &r1, Some("err".into())));
        assert!(concurrent.has_pending());
        assert_eq!(concurrent.last_error().map(String::as_str), Some("err"));
        concurrent.reset();
        assert!(!concurrent.has_pending());
        assert_eq!(concurrent.last_error(), None);
        assert_eq!(concurrent.revision(), 0);
    }
}
