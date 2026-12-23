use std::collections::{HashSet, VecDeque};
#[cfg(windows)]
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::super::SharedStatus;
use super::super::cache::{self, Lookup, SessionCache, Verification};
use super::super::connection::Connection;
use super::super::crypto::SessionKey;
use super::super::platform::Network;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::super::platform::PendingScan;
use super::engine::Engine;
use super::session_loop::WorldState;
use crate::config::PlayerAudioConfig;
use crate::vrchat_log::VrchatLog;
use crate::vrchat_process::ProcessIdentity;

pub(super) type Pending = (Connection, bool, Vec<u8>, Instant);

#[derive(Default)]
pub(super) struct PendingQueue {
    pub(super) pending: VecDeque<Pending>,
    pending_bytes: usize,
    startup_packets: VecDeque<Pending>,
    startup_bytes: usize,
}

impl PendingQueue {
    pub(super) fn push(
        &mut self,
        connection: Connection,
        incoming: bool,
        packet: &[u8],
        now: Instant,
        world_ready: bool,
        has_key: bool,
    ) {
        self.pending_bytes += packet.len();
        self.pending
            .push_back((connection, incoming, packet.to_vec(), now));
        // Keep join/property messages received during acquisition;
        // voice older than 300 ms is discarded only after decrypting.
        while self.pending.len() > 4096
            || self.pending_bytes > 16 * 1024 * 1024
            || self
                .pending
                .front()
                .is_some_and(|p| world_ready && p.3.elapsed() > Duration::from_secs(10))
        {
            if let Some(evicted) = self.pending.pop_front() {
                self.pending_bytes -= evicted.2.len();
                // Retain a bounded prefix of the join handshake even
                // when a long world load pushes it out of the recent
                // packet queue. Only metadata will be replayed later.
                if !has_key
                    && self.startup_packets.len() < 512
                    && self.startup_bytes + evicted.2.len() <= 2 * 1024 * 1024
                {
                    self.startup_bytes += evicted.2.len();
                    self.startup_packets.push_back(evicted);
                }
            }
        }
    }

    fn clear_bytes(&mut self) {
        self.pending_bytes = 0;
        self.startup_bytes = 0;
    }
}

pub(super) fn acquisition_samples(
    pending: &VecDeque<Pending>,
    now: Instant,
    last_success: Option<Instant>,
) -> Vec<Vec<u8>> {
    // A short quiet interval plus two distinct failed packets detects a changed
    // session without the old fixed five-second delay or reacting to one bad tag.
    if last_success.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(350))
    {
        return Vec::new();
    }
    let Some((connection, ..)) = pending.back() else {
        return Vec::new();
    };
    let flow_key = connection.flow_key();
    let mut seen = HashSet::new();
    let mut samples: Vec<Vec<u8>> = pending
        .iter()
        .rev()
        .filter(|p| {
            p.0.flow_key() == flow_key
                && now.saturating_duration_since(p.3) < Duration::from_secs(2)
        })
        .filter(|p| last_success.is_none_or(|at| p.3 > at) && super::super::crypto::encrypted(&p.2))
        .filter(|p| seen.insert(<[u8; 12]>::try_from(&p.2[7..19]).unwrap()))
        .take(8)
        .map(|p| p.2.clone())
        .collect();
    samples.sort_unstable_by_key(Vec::len);
    samples
}

pub(super) struct KeyAcquisition {
    pub(super) key: Option<SessionKey>,
    candidate: Option<zeroize::Zeroizing<[u8; 32]>>,
    #[cfg(windows)]
    pub(super) scanner: Option<std::thread::JoinHandle<()>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) scanner: Option<PendingScan>,
    #[cfg(windows)]
    key_tx: mpsc::SyncSender<Result<zeroize::Zeroizing<[u8; 32]>, String>>,
    #[cfg(windows)]
    key_rx: mpsc::Receiver<Result<zeroize::Zeroizing<[u8; 32]>, String>>,
    #[cfg(windows)]
    scan_stop: Arc<AtomicBool>,
    pub(super) retry_at: Instant,
    retry_delay: Duration,
    pub(super) last_decrypted: Instant,
    pub(super) decrypt_buf: zeroize::Zeroizing<Vec<u8>>,
}

impl KeyAcquisition {
    pub(super) fn new(started: Instant) -> Self {
        #[cfg(windows)]
        let (key_tx, key_rx) = mpsc::sync_channel(1);
        Self {
            key: None,
            candidate: None,
            scanner: None,
            #[cfg(windows)]
            key_tx,
            #[cfg(windows)]
            key_rx,
            #[cfg(windows)]
            scan_stop: Arc::new(AtomicBool::new(false)),
            retry_at: started,
            retry_delay: Duration::from_secs(10),
            last_decrypted: started,
            decrypt_buf: zeroize::Zeroizing::new(Vec::with_capacity(2048)),
        }
    }

    pub(super) fn refresh_interval(&self) -> Duration {
        if self.key.is_none() {
            Duration::from_millis(250)
        } else if self.last_decrypted.elapsed() < Duration::from_secs(5) {
            Duration::from_secs(5)
        } else {
            Duration::from_secs(1)
        }
    }

    fn schedule_retry(&mut self, status: &SharedStatus, error: String) {
        self.retry_at = Instant::now() + self.retry_delay;
        self.retry_delay = (self.retry_delay * 2).min(Duration::from_secs(60));
        let mut state = status.lock().expect("player status");
        state.phase = "retrying_key";
        state.detail = Some(error);
    }

    pub(super) fn poll_scanner(
        &mut self,
        #[cfg(any(target_os = "linux", target_os = "macos"))] network: &mut Network,
        #[cfg(windows)] _network: &mut Network,
        stop: &AtomicBool,
        status: &SharedStatus,
    ) -> Result<bool, String> {
        #[cfg(windows)]
        if let Ok(result) = self.key_rx.try_recv() {
            if let Some(thread) = self.scanner.take() {
                let _ = thread.join();
            }
            if stop.load(Ordering::Relaxed) {
                return Ok(true);
            }
            match result {
                Ok(bytes) => self.candidate = Some(bytes),
                Err(error) => self.schedule_retry(status, error),
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(pending_scan) = self.scanner.as_ref()
            && let Some(result) = network.poll_key_scan(pending_scan)
        {
            self.scanner = None;
            if stop.load(Ordering::Relaxed) {
                return Ok(true);
            }
            match result {
                Ok(bytes) => self.candidate = Some(bytes),
                Err(error) => {
                    network.refresh()?;
                    self.schedule_retry(status, error);
                }
            }
        }
        Ok(false)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_acquire(
        &mut self,
        owner: ProcessIdentity,
        config: &PlayerAudioConfig,
        network: &mut Network,
        status: &SharedStatus,
        cache: &SessionCache,
        log: &VrchatLog,
        engine: &mut Engine,
        world: &mut WorldState,
        queue: &mut PendingQueue,
    ) -> Result<(), String> {
        if self.scanner.is_some() || Instant::now() < self.retry_at || queue.pending.len() < 2 {
            return Ok(());
        }
        if self.key.is_none() {
            status.lock().expect("player status").phase = if world.ready {
                "waiting_key"
            } else {
                "waiting_world"
            };
        }
        let samples = acquisition_samples(
            &queue.pending,
            Instant::now(),
            self.key.as_ref().map(|_| self.last_decrypted),
        );
        if samples.len() < 2 {
            return Ok(());
        }
        let verification_started = Instant::now();
        let mut from_cache = false;
        let lookup = if let Some(bytes) = self.candidate.as_ref() {
            match cache::verify(bytes, &samples) {
                Verification::Valid => Lookup::Verified(self.candidate.take().unwrap()),
                Verification::Pending => Lookup::Pending,
                Verification::Invalid => {
                    self.candidate = None;
                    Lookup::Missing
                }
            }
        } else {
            from_cache = true;
            cache.lookup(owner, &samples)
        };
        match lookup {
            Lookup::Verified(bytes) => self.apply_verified_key(
                owner,
                bytes,
                from_cache,
                verification_started,
                status,
                cache,
                log,
                engine,
                world,
                queue,
            ),
            Lookup::Pending => {}
            Lookup::Missing => {
                if self.key.take().is_some() {
                    engine.clear();
                }
                if world.ready {
                    self.start_scan(owner, config, network, status, samples)?;
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_verified_key(
        &mut self,
        owner: ProcessIdentity,
        bytes: zeroize::Zeroizing<[u8; 32]>,
        from_cache: bool,
        verification_started: Instant,
        status: &SharedStatus,
        cache: &SessionCache,
        log: &VrchatLog,
        engine: &mut Engine,
        world: &mut WorldState,
        queue: &mut PendingQueue,
    ) {
        let acquired = SessionKey::new(&bytes);
        cache.store(owner, bytes);
        if !world.room_restored {
            let snapshot = log.snapshot();
            if snapshot.process == Some(owner)
                && let Some(token) = snapshot.room_token
            {
                engine.restore_room(cache, owner, token);
                world.room_restored = true;
            }
        }
        if self.key.take().is_some() {
            engine.clear();
        }
        for (connection, incoming, packet, at) in queue
            .startup_packets
            .drain(..)
            .chain(queue.pending.drain(..))
        {
            if let Some(plaintext) = acquired.decrypt_into(&packet, &mut self.decrypt_buf) {
                let voice_since = engine.media.voice_enabled_at;
                let text_since = engine.media.text_enabled_at;
                engine.receive_packet(
                    connection,
                    incoming,
                    &packet,
                    plaintext,
                    at,
                    world.ready && at.elapsed() <= Duration::from_millis(300) && at >= voice_since,
                    world.ready && at.elapsed() < Duration::from_secs(8) && at >= text_since,
                );
            }
        }
        queue.clear_bytes();
        self.last_decrypted = Instant::now();
        self.key = Some(acquired);
        let mut state = status.lock().expect("player status");
        state.phase = if world.ready {
            "streaming"
        } else {
            "waiting_world"
        };
        state.detail = None;
        self.retry_delay = Duration::from_secs(10);
        if from_cache {
            state.key_scan = Some(super::super::KeyScanProgress {
                stage: "cached",
                scanned_bytes: 0,
                total_bytes: 0,
                candidates_tested: 0,
                elapsed_ms: verification_started.elapsed().as_millis() as u64,
                scan_elapsed_ms: 0,
                workers: 0,
            });
            tracing::info!("player audio reused authenticated login-session key");
        }
    }

    fn start_scan(
        &mut self,
        #[cfg(windows)] owner: ProcessIdentity,
        #[cfg(not(windows))] _owner: ProcessIdentity,
        #[cfg(windows)] config: &PlayerAudioConfig,
        #[cfg(not(windows))] _config: &PlayerAudioConfig,
        #[cfg(any(target_os = "linux", target_os = "macos"))] network: &mut Network,
        #[cfg(windows)] _network: &mut Network,
        status: &SharedStatus,
        samples: Vec<Vec<u8>>,
    ) -> Result<(), String> {
        {
            let mut state = status.lock().expect("player status");
            state.phase = "acquiring_key";
            state.key_scan = None;
            state.detail = None;
        }
        #[cfg(windows)]
        {
            let pid = owner.pid;
            let stop = Arc::clone(&self.scan_stop);
            let key_tx = self.key_tx.clone();
            let scan_status = Arc::clone(status);
            let pagefile_drive = config.pagefile_drive.clone();
            self.scanner = Some(std::thread::spawn(move || {
                let _ = key_tx.send(super::super::key::acquire(
                    pid,
                    &pagefile_drive,
                    &samples,
                    &stop,
                    &scan_status,
                ));
            }));
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            match network.start_key_scan(&samples) {
                Ok(pending_scan) => self.scanner = Some(pending_scan),
                Err(error) => {
                    network.refresh()?;
                    self.schedule_retry(status, error);
                }
            }
        }
        Ok(())
    }

    pub(super) fn shutdown(
        self,
        #[cfg(any(target_os = "linux", target_os = "macos"))] network: &mut Network,
        #[cfg(windows)] _network: &mut Network,
    ) {
        #[cfg(windows)]
        {
            self.scan_stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.scanner {
                let _ = thread.join();
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(pending_scan) = self.scanner {
            network.cancel_key_scan(pending_scan);
        }
    }
}
