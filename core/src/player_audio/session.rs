//! One network owner with independent bounded voice and text subscriptions.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use serde::Serialize;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::{AudioEvent, Capture, SharedStatus, Status};
use crate::config::AppConfig;
use crate::models::SpeakerIdentity;
use crate::vrchat_chatbox::{ChatboxEvent, TaskValidity};
use crate::vrchat_log::VrchatLog;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct NetworkConsumers {
    pub voice: bool,
    pub chatbox: bool,
}

impl NetworkConsumers {
    pub(crate) fn from_config(config: &AppConfig) -> Self {
        Self {
            voice: config.audio.output.player_audio.enabled
                && config.audio.output.mode == "vrchat_players",
            chatbox: config.audio.output.player_audio.enabled && config.vrchat_chatbox.enabled,
        }
    }

    pub(crate) fn any(self) -> bool {
        self.voice || self.chatbox
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ChatboxStatus {
    pub phase: &'static str,
    pub received: u64,
    pub accepted: u64,
    pub duplicates: u64,
    pub dropped: u64,
    pub detail: Option<String>,
}

impl Default for ChatboxStatus {
    fn default() -> Self {
        Self {
            phase: "stopped",
            received: 0,
            accepted: 0,
            duplicates: 0,
            dropped: 0,
            detail: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Subscriptions {
    pub voice: Option<mpsc::Receiver<AudioEvent>>,
    pub chatbox: Option<mpsc::Receiver<ChatboxEvent>>,
}

#[derive(Default)]
pub(super) struct Outputs {
    voice: Option<mpsc::Sender<AudioEvent>>,
    pub(super) chatbox: Option<mpsc::Sender<ChatboxEvent>>,
    pub(super) voice_generation: u64,
    pub(super) text_generation: u64,
    pub(super) opus_library_path: String,
    pub(super) max_players: usize,
    pub(super) standby_active: bool,
    keepalive_until: Option<Instant>,
    voice_error: Option<String>,
    pub(super) chatbox_status: ChatboxStatus,
    scopes: HashMap<String, (TaskValidity, Instant)>,
    pending_speakers: HashMap<String, SpeakerIdentity>,
}

pub(super) type SharedOutputs = Arc<Mutex<Outputs>>;

impl Outputs {
    #[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
    pub(super) fn with_voice(sender: mpsc::Sender<AudioEvent>) -> Self {
        Self {
            voice: Some(sender),
            ..Self::default()
        }
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn voice_enabled(&self) -> bool {
        self.voice.is_some()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn chatbox_enabled(&self) -> bool {
        self.chatbox.is_some()
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn network_closed(&self) -> bool {
        !self.standby_active
            && self.voice.is_none()
            && self.chatbox.is_none()
            && self
                .keepalive_until
                .is_none_or(|until| Instant::now() >= until)
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn voice_failed(&mut self, error: String) {
        self.voice_error = Some(error);
        self.voice.take();
        super::clear_view_priority();
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn audio(&self, event: AudioEvent) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|tx| tx.try_send(event).is_ok())
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn speaker(&mut self, speaker: SpeakerIdentity) {
        self.audio(AudioEvent::Speaker(speaker.clone()));
        if let Some(tx) = &self.chatbox
            && tx.try_send(ChatboxEvent::Speaker(speaker.clone())).is_err()
            && (self.pending_speakers.len() < 512
                || self.pending_speakers.contains_key(&speaker.id))
        {
            self.pending_speakers.insert(speaker.id.clone(), speaker);
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn flush_speakers(&mut self) {
        let Some(tx) = &self.chatbox else { return };
        self.pending_speakers
            .retain(|_, speaker| tx.try_send(ChatboxEvent::Speaker(speaker.clone())).is_err());
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn invalidate_scope(&mut self, id: &str) {
        if let Some((validity, _)) = self.scopes.remove(id) {
            validity.invalidate();
        }
        self.pending_speakers.remove(id);
    }

    pub(super) fn invalidate_text(&mut self) {
        for (_, (validity, _)) in self.scopes.drain() {
            validity.invalidate();
        }
        self.pending_speakers.clear();
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn validity(&mut self, id: &str, now: Instant) -> TaskValidity {
        if self.scopes.len() >= 512
            && !self.scopes.contains_key(id)
            && let Some(oldest) = self
                .scopes
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(id, _)| id.clone())
        {
            self.invalidate_scope(&oldest);
        }
        let (validity, at) = self
            .scopes
            .entry(id.into())
            .or_insert_with(|| (TaskValidity::new(), now));
        *at = now;
        validity.clone()
    }
}

#[derive(Default)]
struct SessionState {
    capture: Option<Capture>,
    consumers: NetworkConsumers,
    session_active: bool,
    room_context: Option<crate::room_context::NetworkCapturePublisher>,
}

#[derive(Default)]
pub(crate) struct VrchatNetworkSession {
    lifecycle: AsyncMutex<()>,
    state: Mutex<SessionState>,
    status: SharedStatus,
    outputs: SharedOutputs,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    cache: Arc<super::SessionCache>,
}

impl VrchatNetworkSession {
    pub(crate) fn running(&self) -> bool {
        let state = self.state.lock().expect("network session state");
        state
            .capture
            .as_ref()
            .is_some_and(|capture| !capture.finished())
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(crate) fn shared_status(&self) -> SharedStatus {
        Arc::clone(&self.status)
    }

    #[cfg(test)]
    pub(crate) fn network_status(&self) -> Option<Status> {
        let (session_active, consumers) = {
            let state = self.state.lock().expect("network session state");
            (state.session_active, state.consumers)
        };
        (session_active || consumers.any()).then(|| {
            let mut status = self.status.lock().expect("network status").clone();
            if consumers.voice
                && let Some(error) = &self.outputs.lock().expect("network outputs").voice_error
            {
                status.phase = "failed";
                status.detail = Some(error.clone());
            }
            status
        })
    }

    pub(crate) fn voice_status(&self) -> Option<Status> {
        let voice = self
            .state
            .lock()
            .expect("network session state")
            .consumers
            .voice;
        voice.then(|| {
            let mut status = self.status.lock().expect("network status").clone();
            if let Some(error) = &self.outputs.lock().expect("network outputs").voice_error {
                status.phase = "failed";
                status.detail = Some(error.clone());
            }
            status
        })
    }

    /// Player identities are published independently of the voice subscription.
    #[cfg(test)]
    pub(crate) fn roster(&self) -> Vec<super::PlayerInfo> {
        let (session_active, consumers) = {
            let state = self.state.lock().expect("network session state");
            (state.session_active, state.consumers)
        };
        if !session_active && !consumers.any() {
            return Vec::new();
        }
        self.status.lock().expect("network status").players.clone()
    }

    pub(crate) fn chatbox_status(&self) -> Option<ChatboxStatus> {
        let chatbox = self
            .state
            .lock()
            .expect("network session state")
            .consumers
            .chatbox;
        chatbox.then(|| {
            let (phase, detail) = {
                let status = self.status.lock().expect("network status");
                (status.phase, status.detail.clone())
            };
            let mut text = self
                .outputs
                .lock()
                .expect("network outputs")
                .chatbox_status
                .clone();
            text.phase = phase;
            text.detail = detail;
            text
        })
    }

    pub(crate) fn health_snapshot(
        &self,
    ) -> (
        Option<Status>,
        Option<Status>,
        Option<ChatboxStatus>,
        Vec<super::PlayerInfo>,
    ) {
        let (session_active, consumers) = {
            let state = self.state.lock().expect("network session state");
            (state.session_active, state.consumers)
        };
        let include_roster = session_active || consumers.any();
        if !include_roster && !consumers.voice && !consumers.chatbox {
            return (None, None, None, Vec::new());
        }
        let status = self.status.lock().expect("network status").clone();
        let (voice_error, chatbox) = {
            let outputs = self.outputs.lock().expect("network outputs");
            let chatbox = consumers.chatbox.then(|| {
                let mut text = outputs.chatbox_status.clone();
                text.phase = status.phase;
                text.detail = status.detail.clone();
                text
            });
            (outputs.voice_error.clone(), chatbox)
        };
        let players = status.players.clone();
        let mut net_status = status;
        net_status.players.clear();
        let voice = consumers.voice.then(|| {
            if let Some(error) = &voice_error {
                let mut voice_status = net_status.clone();
                voice_status.phase = "failed";
                voice_status.detail = Some(error.clone());
                voice_status
            } else {
                net_status.clone()
            }
        });
        if consumers.voice
            && let Some(error) = voice_error
        {
            net_status.phase = "failed";
            net_status.detail = Some(error);
        }
        (Some(net_status), voice, chatbox, players)
    }

    pub(crate) async fn reconcile(
        &self,
        config: &AppConfig,
        keep_alive: bool,
        consumers: NetworkConsumers,
        settings: Arc<RwLock<AppConfig>>,
        log: VrchatLog,
        room_context: crate::room_context::NetworkCapturePublisher,
    ) -> Result<Subscriptions, String> {
        let _lifecycle = self.lifecycle.lock().await;
        {
            let mut state = self.state.lock().expect("network session state");
            state.room_context = Some(room_context.clone());
        }
        let options = config.audio.output.player_audio.clone();
        {
            let mut outputs = self.outputs.lock().expect("network outputs");
            outputs
                .opus_library_path
                .clone_from(&options.opus_library_path);
            outputs.max_players = options.max_players;
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let cache = Arc::clone(&self.cache);
        self.reconcile_with_inner(keep_alive, consumers, move |status, outputs| {
            Capture::start(
                options,
                status,
                outputs,
                log,
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                cache,
                settings,
                room_context,
            )
        })
        .await
    }

    #[cfg(test)]
    async fn reconcile_with(
        &self,
        keep_alive: bool,
        consumers: NetworkConsumers,
        start: impl FnOnce(SharedStatus, SharedOutputs) -> Result<Capture, String>,
    ) -> Result<Subscriptions, String> {
        let _lifecycle = self.lifecycle.lock().await;
        self.reconcile_with_inner(keep_alive, consumers, start)
            .await
    }

    async fn reconcile_with_inner(
        &self,
        keep_alive: bool,
        consumers: NetworkConsumers,
        start: impl FnOnce(SharedStatus, SharedOutputs) -> Result<Capture, String>,
    ) -> Result<Subscriptions, String> {
        let capture_finished = self
            .state
            .lock()
            .expect("network session state")
            .capture
            .as_ref()
            .is_some_and(Capture::finished);
        if capture_finished {
            self.stop_inner().await;
        }
        let subscriptions = self.attach_with_keepalive(consumers, keep_alive);
        let has_capture = self
            .state
            .lock()
            .expect("network session state")
            .capture
            .is_some();
        if (keep_alive || consumers.any()) && !has_capture {
            {
                let mut status = self.status.lock().expect("network status");
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                let blocked_players = {
                    let blocked = Arc::clone(&status.proximity.blocked_players);
                    blocked.lock().expect("blocked players").clear();
                    blocked
                };
                *status = Status::default();
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                {
                    status.proximity.blocked_players = blocked_players;
                }
            }
            let result = start(Arc::clone(&self.status), Arc::clone(&self.outputs));
            match result {
                Ok(capture) => {
                    self.state.lock().expect("network session state").capture = Some(capture);
                }
                Err(error) => {
                    self.stop_inner().await;
                    return Err(error);
                }
            }
        } else if !keep_alive && !consumers.any() {
            self.stop_inner().await;
        }
        Ok(subscriptions)
    }

    #[cfg(test)]
    fn attach(&self, consumers: NetworkConsumers) -> Subscriptions {
        self.attach_with_keepalive(consumers, consumers.any())
    }

    fn attach_with_keepalive(
        &self,
        consumers: NetworkConsumers,
        keep_alive: bool,
    ) -> Subscriptions {
        let (publisher, subscriptions) = {
            let mut state = self.state.lock().expect("network session state");
            let mut outputs = self.outputs.lock().expect("network outputs");
            let mut subscriptions = Subscriptions::default();
            if consumers.voice && !state.consumers.voice {
                let (tx, rx) = mpsc::channel(2048);
                outputs.voice = Some(tx);
                outputs.voice_error = None;
                outputs.voice_generation += 1;
                subscriptions.voice = Some(rx);
            } else if !consumers.voice {
                outputs.voice.take();
                super::clear_view_priority();
            }
            if consumers.chatbox && !state.consumers.chatbox {
                let (tx, rx) = mpsc::channel(64);
                outputs.chatbox = Some(tx);
                outputs.text_generation += 1;
                outputs.chatbox_status = ChatboxStatus::default();
                subscriptions.chatbox = Some(rx);
            } else if !consumers.chatbox {
                outputs.invalidate_text();
                outputs.chatbox.take();
            }
            outputs.standby_active = keep_alive;
            outputs.keepalive_until = None;
            state.consumers = consumers;
            state.session_active = keep_alive;
            (state.room_context.clone(), subscriptions)
        };
        if let Some(publisher) = publisher {
            publisher.set_session_state(consumers, keep_alive);
        }
        subscriptions
    }

    pub(crate) async fn stop(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_inner().await;
    }

    async fn stop_inner(&self) {
        self.attach_with_keepalive(NetworkConsumers::default(), false);
        let (publisher, capture) = {
            let mut state = self.state.lock().expect("network session state");
            (state.room_context.clone(), state.capture.take())
        };
        if let Some(publisher) = publisher {
            publisher.end_capture();
        }
        if let Some(capture) = capture {
            capture.shutdown().await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn detach(&self, consumers: NetworkConsumers) {
        let _lifecycle = self.lifecycle.lock().await;
        self.detach_outputs(consumers);
        let should_stop = {
            let state = self.state.lock().expect("network session state");
            !state.session_active && !state.consumers.any()
        };
        if should_stop {
            self.stop_inner().await;
        }
    }

    /// Remove consumer channels without tearing down an authorized capture.
    /// Pipeline reloads call this before their replacement consumers attach.
    pub(crate) fn detach_outputs(&self, consumers: NetworkConsumers) {
        let (publisher, next_consumers, session_active) = {
            let mut state = self.state.lock().expect("network session state");
            let mut outputs = self.outputs.lock().expect("network outputs");
            outputs.keepalive_until = (!state.session_active)
                .then(|| Instant::now() + std::time::Duration::from_secs(30));
            if !consumers.voice {
                outputs.voice.take();
                super::clear_view_priority();
                state.consumers.voice = false;
            }
            if !consumers.chatbox {
                outputs.invalidate_text();
                outputs.chatbox.take();
                state.consumers.chatbox = false;
            }
            (
                state.room_context.clone(),
                state.consumers,
                state.session_active,
            )
        };
        if let Some(publisher) = publisher {
            publisher.set_session_state(next_consumers, session_active);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_capture_master_blocks_stale_consumer_preferences() {
        let mut config = AppConfig::default();
        config.audio.output.mode = "vrchat_players".into();
        config.vrchat_chatbox.enabled = true;
        assert_eq!(
            NetworkConsumers::from_config(&config),
            NetworkConsumers::default()
        );
    }

    #[test]
    fn network_capture_master_keeps_enabled_consumers_independent() {
        let mut config = AppConfig::default();
        config.audio.output.player_audio.enabled = true;
        for (mode, chatbox, expected) in [
            (
                "vrchat_players",
                true,
                NetworkConsumers {
                    voice: true,
                    chatbox: true,
                },
            ),
            (
                "vrchat_players",
                false,
                NetworkConsumers {
                    voice: true,
                    chatbox: false,
                },
            ),
            (
                "vrchat",
                true,
                NetworkConsumers {
                    voice: false,
                    chatbox: true,
                },
            ),
            ("system", false, NetworkConsumers::default()),
        ] {
            config.audio.output.mode = mode.into();
            config.vrchat_chatbox.enabled = chatbox;
            assert_eq!(NetworkConsumers::from_config(&config), expected);
        }
    }

    #[tokio::test]
    async fn subscriptions_are_independent_and_old_text_is_invalidated() {
        let session = VrchatNetworkSession::default();
        let mut first = session.attach(NetworkConsumers {
            voice: true,
            chatbox: true,
        });
        assert!(first.voice.is_some() && first.chatbox.is_some());
        assert!(
            session
                .attach(NetworkConsumers {
                    voice: true,
                    chatbox: true
                })
                .voice
                .is_none()
        );
        let validity = session
            .outputs
            .lock()
            .unwrap()
            .validity("scope", Instant::now());
        session.attach(NetworkConsumers {
            voice: true,
            chatbox: false,
        });
        assert!(!validity.is_current());
        assert!(first.chatbox.as_mut().unwrap().recv().await.is_none());
        assert!(!first.voice.as_ref().unwrap().is_closed());
        session.attach(NetworkConsumers::default());
        assert!(first.voice.as_mut().unwrap().recv().await.is_none());
    }

    #[tokio::test]
    async fn both_consumers_share_one_worker_until_the_last_detaches() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let starts = AtomicUsize::new(0);
        let exited = Arc::new(AtomicBool::new(false));
        let starter = |_: SharedStatus, _: SharedOutputs| {
            starts.fetch_add(1, Ordering::SeqCst);
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);
            let exited = Arc::clone(&exited);
            let thread = std::thread::spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                exited.store(true, Ordering::SeqCst);
            });
            Ok(Capture {
                stop,
                thread: Some(thread),
            })
        };
        let session = VrchatNetworkSession::default();
        let text = session
            .reconcile_with(
                false,
                NetworkConsumers {
                    voice: false,
                    chatbox: true,
                },
                starter,
            )
            .await
            .unwrap();
        let voice = session
            .reconcile_with(
                false,
                NetworkConsumers {
                    voice: true,
                    chatbox: true,
                },
                starter,
            )
            .await
            .unwrap();
        assert!(text.chatbox.is_some() && voice.voice.is_some());
        session
            .reconcile_with(
                false,
                NetworkConsumers {
                    voice: false,
                    chatbox: true,
                },
                starter,
            )
            .await
            .unwrap();
        assert!(session.running());
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        session
            .reconcile_with(false, NetworkConsumers::default(), starter)
            .await
            .unwrap();
        assert!(exited.load(Ordering::SeqCst));
        assert!(!session.running());
    }

    #[tokio::test]
    async fn standby_keeps_worker_alive_and_exposes_roster_without_consumers() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let session = VrchatNetworkSession::default();
        let starter = |status: SharedStatus, _: SharedOutputs| {
            status
                .lock()
                .unwrap()
                .players
                .push(super::super::PlayerInfo {
                    speaker: SpeakerIdentity {
                        id: "trk_1".into(),
                        index: 0,
                        display_name: Some("Alice".into()),
                        user_id: Some("usr_1".into()),
                    },
                    selected: true,
                    active: false,
                    distance_m: Some(2.5),
                });
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);
            let thread = std::thread::spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            });
            Ok(Capture {
                stop,
                thread: Some(thread),
            })
        };
        let subs = session
            .reconcile_with(true, NetworkConsumers::default(), starter)
            .await
            .unwrap();
        assert!(subs.voice.is_none() && subs.chatbox.is_none());
        assert!(session.running());
        assert!(!session.outputs.lock().unwrap().network_closed());
        assert!(session.network_status().is_some());
        assert!(session.voice_status().is_none());
        assert!(session.chatbox_status().is_none());
        assert_eq!(session.roster().len(), 1);

        let attached = session
            .reconcile_with(
                true,
                NetworkConsumers {
                    voice: true,
                    chatbox: false,
                },
                starter,
            )
            .await
            .unwrap();
        assert!(attached.voice.is_some());
        session.detach_outputs(NetworkConsumers::default());
        assert!(session.running());
        assert!(!session.outputs.lock().unwrap().network_closed());
        session.stop().await;
        assert!(!session.running());
    }

    #[tokio::test]
    async fn pipeline_reload_keeps_the_authorized_network_capture() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let starts = AtomicUsize::new(0);
        let exited = Arc::new(AtomicBool::new(false));
        let starter = |_: SharedStatus, _: SharedOutputs| {
            starts.fetch_add(1, Ordering::SeqCst);
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);
            let exited = Arc::clone(&exited);
            let thread = std::thread::spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                exited.store(true, Ordering::SeqCst);
            });
            Ok(Capture {
                stop,
                thread: Some(thread),
            })
        };
        let session = VrchatNetworkSession::default();
        session
            .reconcile_with(
                false,
                NetworkConsumers {
                    voice: true,
                    chatbox: false,
                },
                starter,
            )
            .await
            .unwrap();
        session.detach_outputs(NetworkConsumers::default());
        assert!(session.running());
        assert!(!session.outputs.lock().unwrap().network_closed());
        session
            .reconcile_with(
                false,
                NetworkConsumers {
                    voice: true,
                    chatbox: false,
                },
                starter,
            )
            .await
            .unwrap();
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        session.stop().await;
        assert!(exited.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn detaching_after_worker_failure_does_not_consume_replacement_subscriptions() {
        let session = VrchatNetworkSession::default();
        let subscriptions = session.attach(NetworkConsumers {
            voice: true,
            chatbox: true,
        });
        let thread = std::thread::spawn(|| {});
        while !thread.is_finished() {
            std::thread::yield_now();
        }
        session.state.lock().unwrap().capture = Some(Capture {
            stop: Arc::default(),
            thread: Some(thread),
        });
        session
            .detach(NetworkConsumers {
                voice: true,
                chatbox: false,
            })
            .await;
        assert!(!session.running());
        assert!(!subscriptions.voice.as_ref().unwrap().is_closed());
        let replacements = session
            .reconcile_with(
                false,
                NetworkConsumers {
                    voice: true,
                    chatbox: false,
                },
                |_, _| {
                    Ok(Capture {
                        stop: Arc::default(),
                        thread: Some(std::thread::spawn(|| {})),
                    })
                },
            )
            .await
            .unwrap();
        assert!(replacements.voice.is_some());
        session.stop().await;
    }

    #[test]
    fn name_updates_retry_after_text_backpressure() {
        let (tx, mut rx) = mpsc::channel(1);
        let (voice_tx, mut voice_rx) = mpsc::channel(2);
        let mut outputs = Outputs {
            voice: Some(voice_tx),
            chatbox: Some(tx),
            ..Outputs::default()
        };
        let speaker = |name: &str| SpeakerIdentity {
            id: "scope".into(),
            index: 0,
            display_name: Some(name.into()),
            user_id: None,
        };
        outputs.speaker(speaker("Before"));
        outputs.speaker(speaker("After"));
        assert!(rx.try_recv().is_ok());
        outputs.flush_speakers();
        let event = rx.try_recv().unwrap();
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let ChatboxEvent::Speaker(speaker) = event else {
            panic!("metadata")
        };
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let ChatboxEvent::Speaker(speaker) = event;
        assert_eq!(speaker.display_name.as_deref(), Some("After"));
        let event = voice_rx.try_recv().unwrap();
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        let AudioEvent::Speaker(first) = event else {
            panic!("voice metadata")
        };
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let AudioEvent::Speaker(first) = event;
        assert_eq!(first.display_name.as_deref(), Some("Before"));
    }

    impl VrchatNetworkSession {
        pub(crate) fn install_test_capture(&self, consumers: NetworkConsumers, capture: Capture) {
            self.attach_with_keepalive(consumers, true);
            self.state.lock().expect("network session state").capture = Some(capture);
        }
    }

    #[tokio::test]
    async fn health_snapshot_does_not_block_during_slow_capture_shutdown() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        let session = Arc::new(VrchatNetworkSession::default());
        let (stop_seen_tx, stop_seen_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !worker_stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = stop_seen_tx.send(());
            let _ = release_rx.recv();
        });
        session.install_test_capture(
            NetworkConsumers {
                voice: true,
                chatbox: false,
            },
            Capture {
                stop,
                thread: Some(thread),
            },
        );
        assert!(session.running());

        let stopping = {
            let session = Arc::clone(&session);
            tokio::spawn(async move { session.stop().await })
        };
        stop_seen_rx.await.unwrap();

        let started = Instant::now();
        assert!(!session.running());
        let (net_status, voice, chatbox, players) = session.health_snapshot();
        assert!(started.elapsed() < Duration::from_millis(50));
        assert!(net_status.is_none() && voice.is_none() && chatbox.is_none() && players.is_empty());

        release_tx.send(()).unwrap();
        stopping.await.unwrap();
    }
}
