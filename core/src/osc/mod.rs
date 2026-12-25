use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::{mpsc, oneshot, watch};

use crate::config::OscConfig;
use crate::db::Database;
use crate::domain_events::DomainEventHub;
use crate::models::{Subtitle, SubtitleTranslation};

mod echo;
pub(crate) mod inbound;
mod message;
pub(crate) mod oscquery;
mod oscquery_fallback;
mod persistence;
mod reducer;
mod transport;
mod worker;

#[cfg(test)]
mod tests;

pub use inbound::OscInboundRuntimeStatus;
pub(crate) use inbound::{InboundChatboxCallback, OscInboundServer};
pub(crate) use transport::{send_osc_value, send_typing, send_typing_sync};

use echo::RecentSentTracker;
use reducer::{OscConfigState, OscEvent, SendGate};
use worker::run_worker;

const EVENT_QUEUE_CAPACITY: usize = 64;
const MANUAL_SEND_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Serialize)]
pub struct OscRuntimeStatus {
    pub enabled: bool,
    pub target: String,
    pub status: String,
    pub last_error: Option<String>,
    pub last_sent_at: Option<String>,
    pub dropped_messages: u64,
    pub send_gate: String,
}

#[derive(Debug, Clone)]
pub struct ManualSendError {
    pub code: &'static str,
    pub detail: String,
}

#[derive(Clone)]
pub struct OscChatboxDispatcher {
    sender: mpsc::Sender<OscEvent>,
    config: watch::Sender<OscConfigState>,
    status: Arc<Mutex<OscRuntimeStatus>>,
    #[cfg_attr(
        not(any(windows, target_os = "linux", target_os = "macos", test)),
        expect(dead_code)
    )]
    recent_sent: RecentSentTracker,
}

impl OscChatboxDispatcher {
    #[cfg(test)]
    pub fn new(config: OscConfig) -> Self {
        Self::create(config, None, DomainEventHub::new())
    }

    pub fn new_with_db_and_events(
        config: OscConfig,
        db: Arc<Mutex<Database>>,
        events: DomainEventHub,
    ) -> Self {
        Self::create(config, Some(db), events)
    }

    fn create(config: OscConfig, db: Option<Arc<Mutex<Database>>>, events: DomainEventHub) -> Self {
        let (sender, receiver) = mpsc::channel(EVENT_QUEUE_CAPACITY);
        let status = Arc::new(Mutex::new(runtime_status(&config)));
        let recent_sent = RecentSentTracker::default();
        let (config, config_rx) = watch::channel(OscConfigState {
            send_gate: initial_gate(&config),
            config,
            config_revision: 0,
            automatic_revision: 0,
        });
        tokio::spawn(run_worker(
            receiver,
            config_rx,
            Arc::clone(&status),
            db,
            events,
            recent_sent.clone(),
        ));
        Self {
            sender,
            config,
            status,
            recent_sent,
        }
    }

    #[cfg(test)]
    pub fn publish_subtitle(&self, subtitle: Subtitle, wait_for_translation: bool) {
        self.publish_subtitle_with_targets(
            subtitle,
            wait_for_translation,
            Vec::new(),
            format!("utterance-{}", uuid::Uuid::new_v4()),
        );
    }

    pub fn publish_subtitle_with_targets(
        &self,
        subtitle: Subtitle,
        wait_for_translation: bool,
        target_languages: Vec<String>,
        message_id: String,
    ) {
        let Ok(generation) = self.active_generation() else {
            return;
        };
        if subtitle.source != "microphone" {
            return;
        }
        self.try_send(OscEvent::Subtitle {
            generation,
            message_id,
            subtitle,
            wait_for_translation,
            target_languages,
        });
    }

    pub fn translation_completed(
        &self,
        subtitle_id: i64,
        translation: SubtitleTranslation,
        preferred: bool,
    ) {
        if let Ok(generation) = self.active_generation() {
            self.try_send(OscEvent::TranslationCompleted {
                generation,
                subtitle_id,
                translation,
                preferred,
            });
        }
    }

    pub fn translation_failed(&self, subtitle_id: i64, target_language: &str, _preferred: bool) {
        if let Ok(generation) = self.active_generation() {
            self.try_send(OscEvent::TranslationFailed {
                generation,
                subtitle_id,
                target_language: target_language.into(),
            });
        }
    }

    pub fn queue_test(&self) -> Result<(), &'static str> {
        let automatic_revision = self.active_generation()?;
        self.sender
            .try_send(OscEvent::Test { automatic_revision })
            .map_err(|_| {
                self.record_drop();
                "osc.queue_full"
            })
    }

    pub async fn send_manual(&self, chunks: Vec<String>) -> Result<String, ManualSendError> {
        let config_revision = self.active_manual_revision().map_err(manual_gate_error)?;
        let (responder, receiver) = oneshot::channel();
        self.sender
            .try_send(OscEvent::Manual {
                config_revision,
                chunks,
                responder,
            })
            .map_err(|_| {
                self.record_drop();
                ManualSendError {
                    code: "osc.queue_full",
                    detail: "OSC chatbox queue is full".into(),
                }
            })?;
        tokio::time::timeout(MANUAL_SEND_TIMEOUT, receiver)
            .await
            .map_err(|_| ManualSendError {
                code: "osc.send_timeout",
                detail: "OSC chatbox send timed out".into(),
            })?
            .map_err(|_| ManualSendError {
                code: "osc.send_cancelled",
                detail: "OSC chatbox send was cancelled by a configuration change".into(),
            })?
    }

    pub fn update_config(&self, config: OscConfig) {
        *self.status.lock().expect("OSC status lock") = runtime_status(&config);
        self.config.send_modify(|state| {
            if config.mute_sync_enabled && !state.config.mute_sync_enabled {
                state.send_gate = SendGate::MuteUnknown;
            } else if !config.mute_sync_enabled {
                state.send_gate = SendGate::Open;
            }
            state.config = config;
            state.config_revision = state.config_revision.wrapping_add(1);
            state.automatic_revision = state.automatic_revision.wrapping_add(1);
        });
        self.refresh_gate_status();
    }

    pub fn update_mute_status(&self, muted: Option<bool>) {
        self.config.send_if_modified(|state| {
            let next = if !state.config.mute_sync_enabled {
                SendGate::Open
            } else {
                match muted {
                    Some(true) => SendGate::VrchatMuted,
                    Some(false) => SendGate::Open,
                    None => SendGate::MuteUnknown,
                }
            };
            if next == state.send_gate {
                return false;
            }
            state.send_gate = next;
            state.automatic_revision = state.automatic_revision.wrapping_add(1);
            true
        });
        self.refresh_gate_status();
    }

    pub fn status(&self) -> OscRuntimeStatus {
        self.status.lock().expect("OSC status lock").clone()
    }

    pub fn is_enabled(&self) -> bool {
        self.config.borrow().config.enabled
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(crate) fn consume_recent_sent(&self, text: &str) -> bool {
        self.recent_sent.consume(text, std::time::Instant::now())
    }

    fn active_generation(&self) -> Result<u64, &'static str> {
        let state = self.config.borrow();
        if !state.config.enabled {
            return Err("osc.disabled");
        }
        if let Some(code) = state.send_gate.error_code() {
            return Err(code);
        }
        Ok(state.automatic_revision)
    }

    fn active_manual_revision(&self) -> Result<u64, &'static str> {
        let state = self.config.borrow();
        if !state.config.enabled {
            return Err("osc.disabled");
        }
        Ok(state.config_revision)
    }

    fn refresh_gate_status(&self) {
        let state = self.config.borrow();
        let mut status = self.status.lock().expect("OSC status lock");
        status.send_gate = state.send_gate.label().into();
    }

    fn try_send(&self, event: OscEvent) {
        if self.sender.try_send(event).is_err() {
            self.record_drop();
        }
    }

    fn record_drop(&self) {
        self.status
            .lock()
            .expect("OSC status lock")
            .dropped_messages += 1;
    }
}

fn manual_gate_error(code: &'static str) -> ManualSendError {
    let detail = match code {
        "osc.disabled" => "OSC chatbox output is disabled",
        "osc.blocked_vrchat_muted" => "OSC chatbox output is blocked because VRChat is muted",
        "osc.blocked_mute_unknown" => {
            "OSC chatbox output is blocked until the VRChat mute state is known"
        }
        _ => "OSC chatbox output is unavailable",
    };
    ManualSendError {
        code,
        detail: detail.into(),
    }
}

fn runtime_status(config: &OscConfig) -> OscRuntimeStatus {
    OscRuntimeStatus {
        enabled: config.enabled,
        target: format!("127.0.0.1:{}", config.port),
        status: if config.enabled { "ready" } else { "disabled" }.into(),
        last_error: None,
        last_sent_at: None,
        dropped_messages: 0,
        send_gate: initial_gate(config).label().into(),
    }
}

fn initial_gate(config: &OscConfig) -> SendGate {
    if config.mute_sync_enabled {
        SendGate::MuteUnknown
    } else {
        SendGate::Open
    }
}
