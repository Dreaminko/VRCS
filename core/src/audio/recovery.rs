//! Shared Unix audio capture recovery loop for Core Audio and PipeWire backends.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{AudioError, MicrophoneTap};
use crate::models::AudioDevice;

pub(super) const WAKE_INTERVAL: Duration = Duration::from_millis(50);
const RECOVERY_DELAY: Duration = Duration::from_millis(150);
const MAX_RECOVERY_DELAY: Duration = Duration::from_secs(5);
const EXPLICIT_RECONNECT_WINDOW: Duration = Duration::from_millis(1800);
const EXPLICIT_RETRY_DELAY: Duration = Duration::from_millis(250);
const HEALTHY_RESET_AGE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RecoveryTarget {
    Process(u32),
    DefaultDevice,
    ExplicitDevice,
}

#[derive(Clone, Copy)]
pub(super) struct RecoveryPolicy {
    pub(super) stopped_message: &'static str,
    pub(super) rebuild_message: &'static str,
    pub(super) interrupted_message: &'static str,
    pub(super) fatal_message: &'static str,
    pub(super) is_transient: fn(&AudioError) -> bool,
    pub(super) is_process_alive: fn(u32) -> bool,
}

#[derive(Clone, Copy)]
struct RecoveryTiming {
    wake_interval: Duration,
    recovery_delay: Duration,
    max_recovery_delay: Duration,
    explicit_reconnect_window: Duration,
    explicit_retry_delay: Duration,
    healthy_reset_age: Duration,
}

impl Default for RecoveryTiming {
    fn default() -> Self {
        Self {
            wake_interval: WAKE_INTERVAL,
            recovery_delay: RECOVERY_DELAY,
            max_recovery_delay: MAX_RECOVERY_DELAY,
            explicit_reconnect_window: EXPLICIT_RECONNECT_WINDOW,
            explicit_retry_delay: EXPLICIT_RETRY_DELAY,
            healthy_reset_age: HEALTHY_RESET_AGE,
        }
    }
}

pub(super) fn run_capture_loop(
    target: RecoveryTarget,
    stop: &AtomicBool,
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    microphone_tap: Option<&MicrophoneTap>,
    policy: &RecoveryPolicy,
    run: impl FnMut(&mut bool) -> Result<(), AudioError>,
) {
    run_capture_loop_with_timing(
        target,
        stop,
        ready,
        microphone_tap,
        policy,
        RecoveryTiming::default(),
        run,
    );
}

fn run_capture_loop_with_timing(
    target: RecoveryTarget,
    stop: &AtomicBool,
    ready: &std::sync::mpsc::Sender<Result<AudioDevice, AudioError>>,
    microphone_tap: Option<&MicrophoneTap>,
    policy: &RecoveryPolicy,
    timing: RecoveryTiming,
    mut run: impl FnMut(&mut bool) -> Result<(), AudioError>,
) {
    let _lifetime = std::mem::DropGuard::new(microphone_tap, |tap| {
        if let Some(tap) = tap {
            tap.stopped(policy.stopped_message);
        }
    });
    let follows_default = matches!(target, RecoveryTarget::DefaultDevice);
    let process_pid = match target {
        RecoveryTarget::Process(pid) => Some(pid),
        RecoveryTarget::DefaultDevice | RecoveryTarget::ExplicitDevice => None,
    };
    let mut first_ready = false;
    let mut backoff = timing.recovery_delay;
    let mut explicit_reconnect_started: Option<Instant> = None;

    loop {
        let attempt_started = Instant::now();
        let failure = match run(&mut first_ready) {
            Ok(()) => return,
            Err(failure) => failure,
        };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if attempt_started.elapsed() >= timing.healthy_reset_age {
            backoff = timing.recovery_delay;
            explicit_reconnect_started = None;
        }
        let is_transient = (policy.is_transient)(&failure);
        let delay = if let Some(pid) = process_pid {
            if first_ready && is_transient && (policy.is_process_alive)(pid) {
                let d = backoff;
                backoff = (backoff * 2).min(timing.max_recovery_delay);
                Some(d)
            } else {
                None
            }
        } else if follows_default && first_ready && is_transient {
            let d = backoff;
            backoff = (backoff * 2).min(timing.max_recovery_delay);
            Some(d)
        } else if !follows_default
            && first_ready
            && (failure.is_retryable() || failure.code() == "audio.device_unavailable")
        {
            let window_start = *explicit_reconnect_started.get_or_insert_with(Instant::now);
            if window_start.elapsed() < timing.explicit_reconnect_window {
                Some(timing.explicit_retry_delay)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(delay) = delay {
            tracing::debug!(
                code = failure.code(),
                detail = %failure,
                retry_ms = delay.as_millis(),
                "{}",
                policy.rebuild_message
            );
            if let Some(tap) = microphone_tap {
                tap.stopped(policy.interrupted_message);
            }
            let retry_at = Instant::now() + delay;
            while Instant::now() < retry_at {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(
                    timing
                        .wake_interval
                        .min(retry_at.saturating_duration_since(Instant::now())),
                );
            }
            continue;
        }

        tracing::error!(
            code = failure.code(),
            detail = %failure,
            "{}",
            policy.fatal_message
        );
        if let Some(tap) = microphone_tap {
            tap.failed(&failure.to_string());
        }
        let _ = ready.send(Err(failure));
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn core_audio_is_transient(failure: &AudioError) -> bool {
        failure.is_retryable() || failure.code() == "audio.device_unavailable"
    }

    fn pipewire_is_transient(failure: &AudioError) -> bool {
        failure.is_retryable()
            || matches!(
                failure.code(),
                "audio.device_unavailable"
                    | "audio.service_not_running"
                    | "audio.service_disconnected"
                    | "audio.service_timeout"
                    | "audio.start_timeout"
            )
    }

    fn always_alive(_pid: u32) -> bool {
        true
    }

    fn never_alive(_pid: u32) -> bool {
        false
    }

    fn core_audio_policy(is_process_alive: fn(u32) -> bool) -> RecoveryPolicy {
        RecoveryPolicy {
            stopped_message: "Core Audio microphone capture stopped",
            rebuild_message: "rebuilding Core Audio capture",
            interrupted_message: "Core Audio microphone capture interrupted",
            fatal_message: "Core Audio capture stopped",
            is_transient: core_audio_is_transient,
            is_process_alive,
        }
    }

    fn pipewire_policy(is_process_alive: fn(u32) -> bool) -> RecoveryPolicy {
        RecoveryPolicy {
            stopped_message: "PipeWire microphone capture stopped",
            rebuild_message: "rebuilding PipeWire audio capture",
            interrupted_message: "PipeWire audio capture interrupted",
            fatal_message: "PipeWire capture stopped",
            is_transient: pipewire_is_transient,
            is_process_alive,
        }
    }

    fn fast_timing() -> RecoveryTiming {
        RecoveryTiming {
            wake_interval: Duration::from_millis(2),
            recovery_delay: Duration::from_millis(10),
            max_recovery_delay: Duration::from_millis(40),
            explicit_reconnect_window: Duration::from_millis(60),
            explicit_retry_delay: Duration::from_millis(10),
            healthy_reset_age: Duration::from_millis(25),
        }
    }

    #[test]
    fn exponential_backoff_doubles_and_caps_at_max_recovery_delay() {
        let stop = AtomicBool::new(false);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let policy = core_audio_policy(always_alive);
        let timing = RecoveryTiming {
            wake_interval: Duration::from_millis(2),
            recovery_delay: Duration::from_millis(10),
            max_recovery_delay: Duration::from_millis(30),
            explicit_reconnect_window: Duration::from_millis(50),
            explicit_retry_delay: Duration::from_millis(10),
            healthy_reset_age: Duration::from_secs(10),
        };

        let mut timestamps = Vec::new();
        run_capture_loop_with_timing(
            RecoveryTarget::DefaultDevice,
            &stop,
            &ready_tx,
            None,
            &policy,
            timing,
            |first_ready| {
                *first_ready = true;
                timestamps.push(Instant::now());
                if timestamps.len() <= 4 {
                    Err(AudioError::with_code(
                        "audio.device_unavailable",
                        "device vanished",
                    ))
                } else {
                    Ok(())
                }
            },
        );

        assert_eq!(timestamps.len(), 5);
        assert!(ready_rx.try_recv().is_err());

        let gaps: Vec<Duration> = timestamps
            .windows(2)
            .map(|pair| pair[1].duration_since(pair[0]))
            .collect();
        // Expected backoff sequence: 10ms, 20ms, 30ms (capped), 30ms (capped)
        assert!(gaps[0] >= Duration::from_millis(8), "gap 0: {:?}", gaps[0]);
        assert!(gaps[1] >= Duration::from_millis(16), "gap 1: {:?}", gaps[1]);
        assert!(gaps[2] >= Duration::from_millis(25), "gap 2: {:?}", gaps[2]);
        assert!(gaps[3] >= Duration::from_millis(25), "gap 3: {:?}", gaps[3]);
        // Cap prevents doubling to 40ms / 80ms
        assert!(
            gaps[3] < Duration::from_millis(60),
            "gap 3 exceeded cap: {:?}",
            gaps[3]
        );
    }

    #[test]
    fn healthy_run_resets_backoff_and_explicit_reconnect_window() {
        let stop = AtomicBool::new(false);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let policy = core_audio_policy(always_alive);
        let timing = RecoveryTiming {
            wake_interval: Duration::from_millis(1),
            recovery_delay: Duration::from_millis(5),
            max_recovery_delay: Duration::from_millis(80),
            explicit_reconnect_window: Duration::from_millis(30),
            explicit_retry_delay: Duration::from_millis(5),
            healthy_reset_age: Duration::from_millis(20),
        };

        let mut attempt = 0usize;
        let mut delay_after_healthy = Duration::ZERO;
        let mut healthy_failure_at: Option<Instant> = None;
        run_capture_loop_with_timing(
            RecoveryTarget::DefaultDevice,
            &stop,
            &ready_tx,
            None,
            &policy,
            timing,
            |first_ready| {
                *first_ready = true;
                attempt += 1;
                if let Some(failed_at) = healthy_failure_at.take() {
                    delay_after_healthy = failed_at.elapsed();
                }
                match attempt {
                    // 4 fast failures escalate backoff: 5 -> 10 -> 20 -> 40 -> (next 80ms)
                    1..=4 => Err(AudioError::retryable_with_code(
                        "audio.stream_lost",
                        "transient",
                    )),
                    // Attempt 5 stays healthy past healthy_reset_age (20ms), resetting backoff to 5ms
                    5 => {
                        std::thread::sleep(Duration::from_millis(25));
                        healthy_failure_at = Some(Instant::now());
                        Err(AudioError::retryable_with_code(
                            "audio.stream_lost",
                            "transient after healthy run",
                        ))
                    }
                    _ => Ok(()),
                }
            },
        );

        assert_eq!(attempt, 6);
        assert!(ready_rx.try_recv().is_err());
        assert!(
            delay_after_healthy < Duration::from_millis(45),
            "expected backoff reset to ~5ms rather than capped 80ms, got {:?}",
            delay_after_healthy
        );

        // Also verify healthy run resets explicit_reconnect_started.
        let mut explicit_attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::ExplicitDevice,
            &stop,
            &ready_tx,
            None,
            &policy,
            timing,
            |first_ready| {
                *first_ready = true;
                explicit_attempts += 1;
                match explicit_attempts {
                    1 => Err(AudioError::with_code(
                        "audio.device_unavailable",
                        "brief unplug",
                    )),
                    // Runs longer than both healthy_reset_age (20ms) and explicit_reconnect_window (30ms)
                    2 => {
                        std::thread::sleep(Duration::from_millis(35));
                        Err(AudioError::with_code(
                            "audio.device_unavailable",
                            "second unplug after healthy run",
                        ))
                    }
                    _ => Ok(()),
                }
            },
        );

        assert_eq!(explicit_attempts, 3);
        assert!(ready_rx.try_recv().is_err());
    }

    #[test]
    fn process_target_retries_only_when_live_and_ready() {
        let stop = AtomicBool::new(false);
        let timing = fast_timing();

        // Live process retries after first_ready is set.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let live_policy = core_audio_policy(always_alive);
        let mut live_attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::Process(4242),
            &stop,
            &ready_tx,
            None,
            &live_policy,
            timing,
            |first_ready| {
                *first_ready = true;
                live_attempts += 1;
                if live_attempts == 1 {
                    Err(AudioError::with_code(
                        "audio.device_unavailable",
                        "process stream reset",
                    ))
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(live_attempts, 2);
        assert!(ready_rx.try_recv().is_err());

        // Dead process fails immediately without retrying.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let dead_policy = core_audio_policy(never_alive);
        let mut dead_attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::Process(4242),
            &stop,
            &ready_tx,
            None,
            &dead_policy,
            timing,
            |first_ready| {
                *first_ready = true;
                dead_attempts += 1;
                Err(AudioError::with_code(
                    "audio.device_unavailable",
                    "process exited",
                ))
            },
        );
        assert_eq!(dead_attempts, 1);
        let err = ready_rx
            .try_recv()
            .expect("fatal error sent")
            .expect_err("expected Err");
        assert_eq!(err.code(), "audio.device_unavailable");

        // Failure before first_ready is fatal even when process is alive.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let mut startup_attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::Process(4242),
            &stop,
            &ready_tx,
            None,
            &live_policy,
            timing,
            |_first_ready| {
                startup_attempts += 1;
                Err(AudioError::with_code(
                    "audio.device_unavailable",
                    "startup failed",
                ))
            },
        );
        assert_eq!(startup_attempts, 1);
        assert!(ready_rx.try_recv().is_ok());
    }

    #[test]
    fn pipewire_retries_service_transient_codes_while_core_audio_treats_them_as_fatal() {
        let stop = AtomicBool::new(false);
        let timing = fast_timing();
        let service_codes = [
            "audio.service_not_running",
            "audio.service_disconnected",
            "audio.service_timeout",
            "audio.start_timeout",
        ];

        for code in service_codes {
            // PipeWire retries these codes on DefaultDevice and Process targets.
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            let pw_policy = pipewire_policy(always_alive);
            let mut pw_attempts = 0usize;
            run_capture_loop_with_timing(
                RecoveryTarget::DefaultDevice,
                &stop,
                &ready_tx,
                None,
                &pw_policy,
                timing,
                |first_ready| {
                    *first_ready = true;
                    pw_attempts += 1;
                    if pw_attempts == 1 {
                        Err(AudioError::with_code(code, "pipewire transient"))
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(pw_attempts, 2, "PipeWire should retry {code}");
            assert!(ready_rx.try_recv().is_err());

            // Core Audio treats these non-retryable codes as fatal.
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            let ca_policy = core_audio_policy(always_alive);
            let mut ca_attempts = 0usize;
            run_capture_loop_with_timing(
                RecoveryTarget::DefaultDevice,
                &stop,
                &ready_tx,
                None,
                &ca_policy,
                timing,
                |first_ready| {
                    *first_ready = true;
                    ca_attempts += 1;
                    Err(AudioError::with_code(code, "not transient on Core Audio"))
                },
            );
            assert_eq!(ca_attempts, 1, "Core Audio should not retry {code}");
            let err = ready_rx
                .try_recv()
                .expect("fatal error sent")
                .expect_err("expected Err");
            assert_eq!(err.code(), code);
        }
    }

    #[test]
    fn explicit_device_uses_narrower_retry_predicate_even_under_pipewire_policy() {
        let stop = AtomicBool::new(false);
        let timing = fast_timing();
        let pw_policy = pipewire_policy(always_alive);

        // Non-retryable PipeWire service error is NOT retried on ExplicitDevice.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let mut service_attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::ExplicitDevice,
            &stop,
            &ready_tx,
            None,
            &pw_policy,
            timing,
            |first_ready| {
                *first_ready = true;
                service_attempts += 1;
                Err(AudioError::with_code(
                    "audio.service_disconnected",
                    "pipewire daemon restarted",
                ))
            },
        );
        assert_eq!(service_attempts, 1);
        let err = ready_rx
            .try_recv()
            .expect("fatal error sent")
            .expect_err("expected Err");
        assert_eq!(err.code(), "audio.service_disconnected");

        // Retryable errors and audio.device_unavailable ARE retried on ExplicitDevice.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let mut device_attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::ExplicitDevice,
            &stop,
            &ready_tx,
            None,
            &pw_policy,
            timing,
            |first_ready| {
                *first_ready = true;
                device_attempts += 1;
                match device_attempts {
                    1 => Err(AudioError::with_code(
                        "audio.device_unavailable",
                        "device unplugged",
                    )),
                    2 => Err(AudioError::retryable_with_code(
                        "audio.stream_error",
                        "retryable error",
                    )),
                    _ => Ok(()),
                }
            },
        );
        assert_eq!(device_attempts, 3);
        assert!(ready_rx.try_recv().is_err());
    }

    #[test]
    fn explicit_device_reconnect_window_expires_and_reports_fatal_error() {
        let stop = AtomicBool::new(false);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let policy = core_audio_policy(always_alive);
        let timing = RecoveryTiming {
            wake_interval: Duration::from_millis(2),
            recovery_delay: Duration::from_millis(10),
            max_recovery_delay: Duration::from_millis(40),
            explicit_reconnect_window: Duration::from_millis(35),
            explicit_retry_delay: Duration::from_millis(10),
            healthy_reset_age: Duration::from_secs(10),
        };

        let mut attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::ExplicitDevice,
            &stop,
            &ready_tx,
            None,
            &policy,
            timing,
            |first_ready| {
                *first_ready = true;
                attempts += 1;
                Err(AudioError::with_code(
                    "audio.device_unavailable",
                    "explicit device gone",
                ))
            },
        );

        assert!(
            attempts >= 2,
            "expected at least one retry before window expired, got {attempts}"
        );
        let err = ready_rx
            .try_recv()
            .expect("fatal error sent after window expiration")
            .expect_err("expected Err");
        assert_eq!(err.code(), "audio.device_unavailable");
        assert_eq!(err.to_string(), "explicit device gone");
    }

    #[tokio::test]
    async fn stop_flag_interrupts_retry_sleep_and_runs_drop_guard() {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let policy = pipewire_policy(always_alive);
        let timing = RecoveryTiming {
            wake_interval: Duration::from_millis(5),
            recovery_delay: Duration::from_secs(5),
            max_recovery_delay: Duration::from_secs(5),
            explicit_reconnect_window: Duration::from_secs(5),
            explicit_retry_delay: Duration::from_secs(5),
            healthy_reset_age: Duration::from_secs(5),
        };

        let tap = MicrophoneTap::default();
        tap.started();
        let mut window = tap.begin(10).expect("window started");

        let stop_trigger = Arc::clone(&stop);
        let started = Instant::now();
        let mut attempts = 0usize;
        run_capture_loop_with_timing(
            RecoveryTarget::DefaultDevice,
            &stop,
            &ready_tx,
            Some(&tap),
            &policy,
            timing,
            |first_ready| {
                *first_ready = true;
                attempts += 1;
                let trigger = Arc::clone(&stop_trigger);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(15));
                    trigger.store(true, Ordering::Relaxed);
                });
                Err(AudioError::with_code(
                    "audio.device_unavailable",
                    "device interrupted",
                ))
            },
        );

        assert_eq!(attempts, 1);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "stop flag should interrupt sleep quickly, elapsed {:?}",
            started.elapsed()
        );
        assert!(ready_rx.try_recv().is_err());

        window.release();
        let err = window
            .finish()
            .await
            .expect_err("window should record interrupted error");
        assert_eq!(err, policy.interrupted_message);
    }

    #[tokio::test]
    async fn drop_guard_stops_tap_on_clean_exit_and_preserves_fatal_error_before_ready_send() {
        let stop = AtomicBool::new(false);
        let policy = core_audio_policy(always_alive);
        let timing = fast_timing();

        // Clean Ok(()) exit invokes DropGuard with stopped_message.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let clean_tap = MicrophoneTap::default();
        clean_tap.started();
        let mut clean_window = clean_tap.begin(10).expect("clean window");
        run_capture_loop_with_timing(
            RecoveryTarget::DefaultDevice,
            &stop,
            &ready_tx,
            Some(&clean_tap),
            &policy,
            timing,
            |_first_ready| Ok(()),
        );
        assert!(ready_rx.try_recv().is_err());
        clean_window.release();
        let clean_err = clean_window
            .finish()
            .await
            .expect_err("clean exit should stop tap via DropGuard");
        assert_eq!(clean_err, policy.stopped_message);

        // Fatal exit calls tap.failed() before ready.send(), and DropGuard's tap.stopped()
        // afterwards preserves the fatal error message rather than overwriting it.
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let fatal_tap = MicrophoneTap::default();
        fatal_tap.started();
        let mut fatal_window = fatal_tap.begin(10).expect("fatal window");
        let tap_for_worker = fatal_tap.clone();
        let worker = std::thread::spawn(move || {
            let stop = AtomicBool::new(false);
            run_capture_loop_with_timing(
                RecoveryTarget::DefaultDevice,
                &stop,
                &ready_tx,
                Some(&tap_for_worker),
                &policy,
                timing,
                |_first_ready| {
                    Err(AudioError::with_code(
                        "audio.unsupported_format",
                        "fatal stream failure",
                    ))
                },
            );
        });

        let received = ready_rx
            .recv()
            .expect("fatal error delivered on ready channel")
            .expect_err("expected fatal Err");
        assert_eq!(received.code(), "audio.unsupported_format");
        assert_eq!(received.to_string(), "fatal stream failure");

        // Even before worker finishes dropping locals, tap.failed() already ran before ready.send().
        assert!(
            fatal_tap.begin(10).is_err(),
            "tap must already be marked not running before ready.send"
        );

        worker.join().expect("worker thread joined");

        fatal_window.release();
        let fatal_err = fatal_window
            .finish()
            .await
            .expect_err("fatal window should contain fatal error");
        assert_eq!(fatal_err, "fatal stream failure");
    }
}
