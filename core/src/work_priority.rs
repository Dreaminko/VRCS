//! Bounded admission at shared model slots and connection-rate limits.
//! Priority changes affect waiting work only; permits never preempt running work.

use std::collections::HashSet;
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant as StdInstant};

use tokio::sync::Notify;
use tokio::time::Instant;

#[derive(Default)]
struct ViewPriorityState {
    enabled: bool,
    visible: HashSet<String>,
    valid_until: Option<StdInstant>,
}

impl ViewPriorityState {
    fn is_visible_at(&self, id: &str, now: StdInstant) -> bool {
        self.enabled
            && self.valid_until.is_some_and(|until| now < until)
            && self.visible.contains(id)
    }
}

fn view_priority_state() -> &'static Mutex<ViewPriorityState> {
    static STATE: LazyLock<Mutex<ViewPriorityState>> = LazyLock::new(Default::default);
    &STATE
}

#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
pub(crate) fn publish_view_priority(
    enabled: bool,
    visible: HashSet<String>,
    valid_until: Option<StdInstant>,
) {
    *view_priority_state().lock().expect("view priority") = ViewPriorityState {
        enabled,
        visible,
        valid_until,
    };
}

pub(crate) fn clear_view_priority() {
    *view_priority_state().lock().expect("view priority") = ViewPriorityState::default();
}

pub(crate) fn is_view_priority(id: &str) -> bool {
    let state = view_priority_state().lock().expect("view priority");
    state.is_visible_at(id, StdInstant::now())
}

#[derive(Clone, Default)]
pub(crate) struct Context {
    player: Option<Arc<str>>,
}

tokio::task_local! {
    static CURRENT: Context;
}

impl Context {
    pub(crate) fn for_player(id: &str) -> Self {
        Self {
            player: id.starts_with("vrc:").then(|| Arc::from(id)),
        }
    }

    pub(crate) fn current() -> Self {
        CURRENT.try_with(Clone::clone).unwrap_or_default()
    }

    pub(crate) fn is_priority(&self) -> bool {
        self.player.as_deref().is_some_and(is_view_priority)
    }

    pub(crate) async fn scope<F: Future>(&self, future: F) -> F::Output {
        CURRENT.scope(self.clone(), future).await
    }
}

#[derive(Clone)]
pub(crate) struct Gate(Arc<Inner>);

struct Inner {
    state: Mutex<State>,
    interval: Option<Duration>,
    max_waiting: usize,
}

struct State {
    available: usize,
    next_id: u64,
    next_start: Instant,
    waiting: Vec<Waiter>,
    priority_burst: u8,
    last_player: Option<Arc<str>>,
}

struct Waiter {
    id: u64,
    context: Context,
    queued_at: Instant,
    notify: Arc<Notify>,
}

pub(crate) struct Permit(Arc<Inner>);

fn wake_target(state: &State, now: Instant) -> Option<Arc<Notify>> {
    if state.available == 0 {
        return None;
    }
    next_waiter(state, now).map(|index| Arc::clone(&state.waiting[index].notify))
}

impl Drop for Permit {
    fn drop(&mut self) {
        let to_wake = {
            let mut state = lock_state(&self.0.state);
            state.available += 1;
            wake_target(&state, Instant::now())
        };
        if let Some(notify) = to_wake {
            notify.notify_one();
        }
    }
}

struct Waiting {
    inner: Arc<Inner>,
    id: u64,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let to_wake = {
            let mut state = lock_state(&self.inner.state);
            if let Some(index) = state.waiting.iter().position(|waiter| waiter.id == self.id) {
                state.waiting.remove(index);
                wake_target(&state, Instant::now())
            } else {
                None
            }
        };
        if let Some(notify) = to_wake {
            notify.notify_one();
        }
    }
}

fn lock_state(mutex: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

impl Gate {
    pub(crate) fn new(capacity: usize, max_waiting: usize) -> Self {
        assert!(capacity > 0);
        Self(Arc::new(Inner {
            state: Mutex::new(State {
                available: capacity,
                next_id: 0,
                next_start: Instant::now(),
                waiting: Vec::new(),
                priority_burst: 0,
                last_player: None,
            }),
            interval: None,
            max_waiting,
        }))
    }

    pub(crate) fn rate_limited(interval: Duration, max_waiting: usize) -> Self {
        let mut gate = Self::new(1, max_waiting);
        Arc::get_mut(&mut gate.0)
            .expect("new admission gate")
            .interval = Some(interval);
        gate
    }

    pub(crate) fn defer_until(&self, until: Instant) {
        let to_wake = {
            let mut state = lock_state(&self.0.state);
            state.next_start = state.next_start.max(until);
            wake_target(&state, Instant::now())
        };
        if let Some(notify) = to_wake {
            notify.notify_one();
        }
    }

    pub(crate) async fn acquire(&self) -> Result<Permit, &'static str> {
        let context = Context::current();
        let notify = Arc::new(Notify::new());
        let id = {
            let mut state = lock_state(&self.0.state);
            let now = Instant::now();
            if state.waiting.is_empty() && state.available > 0 && state.next_start <= now {
                state.priority_burst = if context.is_priority() {
                    (state.priority_burst + 1).min(3)
                } else {
                    0
                };
                state.last_player = context.player;
                state.available -= 1;
                if let Some(interval) = self.0.interval {
                    state.next_start = now + interval;
                }
                return Ok(Permit(Arc::clone(&self.0)));
            }
            if state.waiting.len() >= self.0.max_waiting {
                return Err("Work admission queue is full");
            }
            state.next_id = state.next_id.wrapping_add(1);
            let id = state.next_id;
            state.waiting.push(Waiter {
                id,
                context,
                queued_at: now,
                notify: Arc::clone(&notify),
            });
            id
        };
        let _waiting = Waiting {
            inner: Arc::clone(&self.0),
            id,
        };
        let mut notified = std::pin::pin!(notify.notified());
        loop {
            notified.as_mut().enable();
            let (deadline, to_wake) = {
                let mut state = lock_state(&self.0.state);
                let now = Instant::now();
                let selected = (state.available > 0)
                    .then(|| next_waiter(&state, now))
                    .flatten();
                if let Some(index) = selected {
                    if state.next_start <= now && state.waiting[index].id == id {
                        let waiter = state.waiting.remove(index);
                        state.priority_burst = if waiter.context.is_priority() {
                            (state.priority_burst + 1).min(3)
                        } else {
                            0
                        };
                        state.last_player = waiter.context.player;
                        state.available -= 1;
                        if let Some(interval) = self.0.interval {
                            state.next_start = now + interval;
                        }
                        let to_wake = wake_target(&state, now);
                        drop(state);
                        if let Some(next_notify) = to_wake {
                            next_notify.notify_one();
                        }
                        return Ok(Permit(Arc::clone(&self.0)));
                    }
                    let selected_id = state.waiting[index].id;
                    if state.next_start > now && selected_id == id {
                        (Some(state.next_start), None)
                    } else if selected_id != id {
                        (None, Some(Arc::clone(&state.waiting[index].notify)))
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                }
            };
            if let Some(other_notify) = to_wake {
                other_notify.notify_one();
            }
            if let Some(deadline) = deadline {
                tokio::select! {
                    _ = &mut notified => {}
                    _ = tokio::time::sleep_until(deadline) => {}
                }
            } else {
                (&mut notified).await;
            }
            notified.set(notify.notified());
        }
    }
}

fn next_waiter(state: &State, now: Instant) -> Option<usize> {
    let priority = state
        .waiting
        .iter()
        .any(|waiter| waiter.context.is_priority());
    let ordinary = state
        .waiting
        .iter()
        .any(|waiter| !waiter.context.is_priority());
    let choose_priority = priority && (!ordinary || state.priority_burst < 3);
    let candidates = || {
        state
            .waiting
            .iter()
            .enumerate()
            .filter(|(_, waiter)| waiter.context.is_priority() == choose_priority)
    };
    // Old work wins inside its class; the 3:1 service budget still gives both
    // classes progress even when a rate limit makes every waiter old.
    if let Some((index, _)) = candidates()
        .filter(|(_, waiter)| now.duration_since(waiter.queued_at) >= Duration::from_secs(2))
        .min_by_key(|(_, waiter)| waiter.id)
    {
        return Some(index);
    }
    candidates()
        .find(|(_, waiter)| waiter.context.player != state.last_player)
        .or_else(|| candidates().next())
        .map(|(index, _)| index)
}

pub(crate) fn lower_current_thread_priority() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let _ = libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    #[cfg(target_os = "macos")]
    unsafe {
        let _ = libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}

pub(crate) struct CpuBelowNormalGuard {
    #[cfg(windows)]
    previous: Option<i32>,
    #[cfg(target_os = "linux")]
    previous: Option<i32>,
    #[cfg(target_os = "macos")]
    previous: Option<(libc::qos_class_t, libc::c_int)>,
}

impl Drop for CpuBelowNormalGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(previous) = self.previous {
            unsafe {
                use windows::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY,
                };
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(previous));
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(previous) = self.previous {
            unsafe {
                let _ = libc::setpriority(libc::PRIO_PROCESS, 0, previous);
            }
        }
        #[cfg(target_os = "macos")]
        if let Some((qos_class, relative_priority)) = self.previous {
            unsafe {
                let _ = libc::pthread_set_qos_class_self_np(qos_class, relative_priority);
            }
        }
    }
}

/// Lowers CPU priority only, preserving normal I/O priority so storage reads are not throttled.
pub(crate) fn enter_cpu_below_normal_thread() -> CpuBelowNormalGuard {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;
        let thread = GetCurrentThread();
        let current = GetThreadPriority(thread);
        let previous = (current != THREAD_PRIORITY_ERROR_RETURN
            && current != THREAD_PRIORITY_BELOW_NORMAL.0)
            .then_some(current);
        if SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL).is_err() {
            return CpuBelowNormalGuard { previous: None };
        }
        CpuBelowNormalGuard { previous }
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "linux")]
        let previous = unsafe {
            let err_ptr = libc::__errno_location();
            *err_ptr = 0;
            let current = libc::getpriority(libc::PRIO_PROCESS, 0);
            let prev = (*err_ptr == 0 && current < 10).then_some(current);
            let _ = libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            prev
        };
        #[cfg(target_os = "macos")]
        let previous = unsafe {
            let mut qos_class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
            let mut relative_priority: libc::c_int = 0;
            if libc::pthread_get_qos_class_np(
                libc::pthread_self(),
                &mut qos_class,
                &mut relative_priority,
            ) == 0
                && !matches!(
                    qos_class,
                    libc::qos_class_t::QOS_CLASS_UTILITY
                        | libc::qos_class_t::QOS_CLASS_BACKGROUND
                        | libc::qos_class_t::QOS_CLASS_UNSPECIFIED
                )
                && libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) == 0
            {
                Some((qos_class, relative_priority))
            } else {
                None
            }
        };
        CpuBelowNormalGuard {
            #[cfg(target_os = "linux")]
            previous,
            #[cfg(target_os = "macos")]
            previous,
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) struct BackgroundThreadGuard {}

#[cfg(target_os = "linux")]
pub(crate) fn enter_background_thread() -> BackgroundThreadGuard {
    unsafe {
        let _ = libc::setpriority(libc::PRIO_PROCESS, 0, 15);
    }
    BackgroundThreadGuard {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_priority_snapshot_expires_without_worker_refresh() {
        let now = StdInstant::now();
        let until = now + Duration::from_secs(1);
        let mut state = ViewPriorityState {
            enabled: true,
            visible: HashSet::from(["speaker".into()]),
            valid_until: Some(until),
        };
        assert!(state.is_visible_at("speaker", now));
        assert!(!state.is_visible_at("speaker", until));
        state.valid_until = None;
        assert!(!state.is_visible_at("speaker", now));
    }

    #[tokio::test]
    async fn cancelled_waiters_release_the_queue_and_permits_wake_after_capacity_returns() {
        let gate = Gate::new(1, 1);
        let running = gate.acquire().await.unwrap();
        let waiting = tokio::spawn({
            let gate = gate.clone();
            async move { gate.acquire().await }
        });
        tokio::task::yield_now().await;
        assert!(gate.acquire().await.is_err());
        waiting.abort();
        let _ = waiting.await;
        let next = tokio::spawn({
            let gate = gate.clone();
            async move { gate.acquire().await }
        });
        tokio::task::yield_now().await;
        drop(running);
        let permit = tokio::time::timeout(Duration::from_secs(1), next)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        drop(permit);
        assert_eq!(gate.0.state.lock().unwrap().available, 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_cpu_below_normal_guard_lowers_and_restores_qos() {
        std::thread::spawn(|| {
            let set_initial = unsafe {
                libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0)
            };
            assert_eq!(set_initial, 0);

            let guard = enter_cpu_below_normal_thread();
            let mut active = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
            let mut rel = 0;
            assert_eq!(
                unsafe {
                    libc::pthread_get_qos_class_np(libc::pthread_self(), &mut active, &mut rel)
                },
                0
            );
            assert!(matches!(active, libc::qos_class_t::QOS_CLASS_UTILITY));

            drop(guard);
            let mut restored = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
            assert_eq!(
                unsafe {
                    libc::pthread_get_qos_class_np(libc::pthread_self(), &mut restored, &mut rel)
                },
                0
            );
            assert!(matches!(
                restored,
                libc::qos_class_t::QOS_CLASS_USER_INITIATED
            ));
        })
        .join()
        .unwrap();
    }
}
