use std::collections::{HashMap, HashSet, VecDeque};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
use rosc::{OscPacket, OscType};
use serde::Serialize;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot, watch};

use crate::chatbox::{ChatboxMessageFormat, ChatboxTranslationOrigin, NewChatboxMessage};
use crate::config::OscConfig;
use crate::db::Database;
use crate::domain_events::DomainEventHub;
use crate::models::{Subtitle, SubtitleTranslation, now_iso8601};

pub(crate) mod inbound;
mod message;
pub(crate) mod oscquery;
mod transport;

pub use inbound::OscInboundRuntimeStatus;
pub(crate) use inbound::{InboundChatboxCallback, OscInboundServer};
pub(crate) use transport::{send_typing, send_typing_sync};

use message::format_chatbox_preview;
#[cfg(test)]
use message::{CHATBOX_LIMIT, format_chatbox};
#[cfg(test)]
use transport::CHATBOX_ADDRESS;
use transport::send_chatbox;
const TRANSLATION_GRACE: Duration = Duration::from_millis(1_200);
const SEND_INTERVAL: Duration = Duration::from_millis(1_500);
const LATE_TRANSLATION_TTL: Duration = Duration::from_secs(30);
const DISPLAY_QUEUE_CAPACITY: usize = 4;
const EVENT_QUEUE_CAPACITY: usize = 64;
const MANUAL_SEND_TIMEOUT: Duration = Duration::from_secs(8);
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
struct RecentSentTracker {
    inner: Arc<Mutex<RecentSentState>>,
}

impl RecentSentTracker {
    fn record(&self, text: &str, now: Instant) -> Option<u64> {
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

    fn remove(&self, id: u64) {
        let mut guard = self.inner.lock().expect("recent OSC sent lock");
        if let Some(index) = guard.entries.iter().position(|entry| entry.id == id) {
            guard.entries.remove(index);
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    fn consume(&self, text: &str, now: Instant) -> bool {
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

enum OscEvent {
    Subtitle {
        generation: u64,
        message_id: String,
        subtitle: Subtitle,
        wait_for_translation: bool,
        target_languages: Vec<String>,
    },
    TranslationCompleted {
        generation: u64,
        subtitle_id: i64,
        translation: SubtitleTranslation,
        preferred: bool,
    },
    TranslationFailed {
        generation: u64,
        subtitle_id: i64,
        target_language: String,
    },
    Test {
        automatic_revision: u64,
    },
    Manual {
        config_revision: u64,
        chunks: Vec<String>,
        responder: oneshot::Sender<Result<String, ManualSendError>>,
    },
}

impl OscEvent {
    fn is_current(&self, state: &OscConfigState) -> bool {
        match self {
            Self::Subtitle { generation, .. }
            | Self::TranslationCompleted { generation, .. }
            | Self::TranslationFailed { generation, .. } => *generation == state.automatic_revision,
            Self::Test { automatic_revision } => *automatic_revision == state.automatic_revision,
            Self::Manual {
                config_revision, ..
            } => *config_revision == state.config_revision,
        }
    }
}

#[derive(Clone)]
struct OscConfigState {
    config: OscConfig,
    config_revision: u64,
    automatic_revision: u64,
    send_gate: SendGate,
}

#[derive(Clone, Copy, PartialEq)]
enum SendGate {
    Open,
    VrchatMuted,
    MuteUnknown,
}

impl SendGate {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::VrchatMuted => "blocked_vrchat_muted",
            Self::MuteUnknown => "blocked_mute_unknown",
        }
    }

    fn error_code(self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::VrchatMuted => Some("osc.blocked_vrchat_muted"),
            Self::MuteUnknown => Some("osc.blocked_mute_unknown"),
        }
    }
}

struct PendingMessage {
    message_id: String,
    subtitle_id: Option<i64>,
    original: String,
    preferred_target: Option<String>,
    desired_target: Option<String>,
    translations: HashMap<String, String>,
    translation_origins: HashMap<String, ChatboxTranslationOrigin>,
    translation_originals: HashMap<String, String>,
    completed_targets: Vec<String>,
    expected_targets: Vec<String>,
    failed_targets: HashSet<String>,
    rendered_chunks: Option<Vec<String>>,
    ready_at: Instant,
    responder: Option<oneshot::Sender<Result<String, ManualSendError>>>,
}

impl PendingMessage {
    fn automatic_snapshot(&self) -> Self {
        Self {
            message_id: self.message_id.clone(),
            subtitle_id: self.subtitle_id,
            original: self.original.clone(),
            preferred_target: self.preferred_target.clone(),
            desired_target: self.desired_target.clone(),
            translations: self.translations.clone(),
            translation_origins: self.translation_origins.clone(),
            translation_originals: self.translation_originals.clone(),
            completed_targets: self.completed_targets.clone(),
            expected_targets: self.expected_targets.clone(),
            failed_targets: self.failed_targets.clone(),
            rendered_chunks: None,
            ready_at: self.ready_at,
            responder: None,
        }
    }

    fn continuation_placeholder(message_id: String) -> Self {
        Self {
            message_id,
            subtitle_id: None,
            original: String::new(),
            preferred_target: None,
            desired_target: None,
            translations: HashMap::new(),
            translation_origins: HashMap::new(),
            translation_originals: HashMap::new(),
            completed_targets: Vec::new(),
            expected_targets: Vec::new(),
            failed_targets: HashSet::new(),
            rendered_chunks: None,
            ready_at: Instant::now(),
            responder: None,
        }
    }
}

struct SentMessage {
    message: PendingMessage,
    sent_at: Instant,
}

struct AutomaticMessageRecord<'a> {
    db: Option<&'a Arc<Mutex<Database>>>,
    events: &'a DomainEventHub,
    message: &'a PendingMessage,
    rendered_text: &'a str,
    outcome: AutomaticMessageOutcome<'a>,
    formatting: AutomaticMessageFormatting<'a>,
}

struct AutomaticMessageOutcome<'a> {
    status: &'a str,
    error_detail: Option<&'a str>,
    sent_at: Option<String>,
}

struct AutomaticMessageFormatting<'a> {
    preserve_original_text: bool,
    message_format: ChatboxMessageFormat,
    custom_format: Option<&'a str>,
    truncated: bool,
    translation_strategy: &'a str,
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
        self.recent_sent.consume(text, Instant::now())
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

struct ActiveChunkSequence {
    message_id: String,
    is_manual: bool,
    remaining: VecDeque<String>,
    next_send_at: Instant,
}

struct OscWorkerState {
    config: OscConfigState,
    queue: VecDeque<PendingMessage>,
    active_chunks: Option<ActiveChunkSequence>,
    current_sent: Option<SentMessage>,
    last_send: Option<Instant>,
    round_robin_index: usize,
}

impl OscWorkerState {
    fn new(config: OscConfigState) -> Self {
        Self {
            config,
            queue: VecDeque::new(),
            active_chunks: None,
            current_sent: None,
            last_send: None,
            round_robin_index: 0,
        }
    }
}

enum OscWorkerInput {
    ConfigChanged(OscConfigState),
    SendCancelledByConfig(OscConfigState),
    Event {
        event: Box<OscEvent>,
        now: Instant,
        generated_message_id: Option<String>,
    },
    Tick(Instant),
    SendCompleted {
        request: Box<OscSendRequest>,
        outcome: OscSendOutcome,
        completed_at: Instant,
    },
}

struct OscSendRequest {
    message: PendingMessage,
    rendered_text: String,
    history_text: String,
    remaining_chunks: VecDeque<String>,
    is_manual: bool,
    is_continuation: bool,
    truncated: bool,
    port: u16,
    preserve_original_text: bool,
    message_format: ChatboxMessageFormat,
    custom_format: Option<String>,
    translation_strategy: String,
}

impl OscSendRequest {
    fn is_manual(&self) -> bool {
        self.is_manual
    }
}

enum OscSendOutcome {
    Sent { sent_at: String },
    Failed(String),
}

enum OscEffect {
    DiscardPending(PendingMessage),
    DiscardResponder(oneshot::Sender<Result<String, ManualSendError>>),
    RejectPending {
        message: PendingMessage,
        code: &'static str,
        detail: &'static str,
    },
    RecordDrop,
    Send(OscSendRequest),
    FinalizeSend {
        request: OscSendRequest,
        outcome: OscSendOutcome,
    },
}

fn reduce_osc_event(state: &mut OscWorkerState, input: OscWorkerInput) -> Vec<OscEffect> {
    match input {
        OscWorkerInput::ConfigChanged(next) => reduce_config_change(state, next),
        OscWorkerInput::SendCancelledByConfig(next) => {
            state.config = next;
            state.active_chunks = None;
            state.current_sent = None;
            state.last_send = None;
            discard_all_pending(&mut state.queue)
        }
        OscWorkerInput::Event {
            event,
            now,
            generated_message_id,
        } => reduce_received_event(state, *event, now, generated_message_id),
        OscWorkerInput::Tick(now) => reduce_tick(state, now),
        OscWorkerInput::SendCompleted {
            request,
            outcome,
            completed_at,
        } => reduce_send_completed(state, *request, outcome, completed_at),
    }
}

fn reduce_config_change(state: &mut OscWorkerState, next: OscConfigState) -> Vec<OscEffect> {
    let effects = if next.config_revision != state.config.config_revision {
        state.active_chunks = None;
        state.current_sent = None;
        state.last_send = None;
        discard_all_pending(&mut state.queue)
    } else if next.automatic_revision != state.config.automatic_revision {
        if state
            .active_chunks
            .as_ref()
            .is_some_and(|seq| !seq.is_manual)
        {
            state.active_chunks = None;
        }
        state.current_sent = None;
        discard_automatic_pending(&mut state.queue)
    } else {
        Vec::new()
    };
    state.config = next;
    effects
}

fn reduce_received_event(
    state: &mut OscWorkerState,
    event: OscEvent,
    now: Instant,
    generated_message_id: Option<String>,
) -> Vec<OscEffect> {
    if !event.is_current(&state.config) {
        return match event {
            OscEvent::Manual { responder, .. } => vec![OscEffect::DiscardResponder(responder)],
            _ => Vec::new(),
        };
    }
    match event {
        OscEvent::Test { .. } => enqueue_pending(
            &mut state.queue,
            PendingMessage {
                message_id: generated_message_id.expect("test messages have generated IDs"),
                subtitle_id: None,
                original: "VRCS OSC test".into(),
                preferred_target: None,
                desired_target: None,
                translation_origins: HashMap::new(),
                translation_originals: HashMap::new(),
                translations: HashMap::new(),
                completed_targets: Vec::new(),
                expected_targets: Vec::new(),
                failed_targets: HashSet::new(),
                rendered_chunks: None,
                ready_at: now,
                responder: None,
            },
            false,
        ),
        OscEvent::Manual {
            chunks, responder, ..
        } => enqueue_pending(
            &mut state.queue,
            PendingMessage {
                message_id: generated_message_id.expect("manual messages have generated IDs"),
                subtitle_id: None,
                original: String::new(),
                preferred_target: None,
                desired_target: None,
                translation_origins: HashMap::new(),
                translation_originals: HashMap::new(),
                translations: HashMap::new(),
                completed_targets: Vec::new(),
                expected_targets: Vec::new(),
                failed_targets: HashSet::new(),
                rendered_chunks: Some(chunks),
                ready_at: now,
                responder: Some(responder),
            },
            true,
        ),
        OscEvent::Subtitle {
            message_id,
            subtitle,
            wait_for_translation,
            target_languages,
            ..
        } => {
            let Some(subtitle_id) = subtitle.id else {
                return Vec::new();
            };
            let preferred_target = target_languages.first().cloned();
            let desired_target = select_translation_target(
                &state.config.config.translation_strategy,
                &target_languages,
                &mut state.round_robin_index,
            );
            enqueue_pending(
                &mut state.queue,
                PendingMessage {
                    message_id,
                    subtitle_id: Some(subtitle_id),
                    original: subtitle.text,
                    preferred_target,
                    desired_target,
                    translation_origins: HashMap::new(),
                    translation_originals: HashMap::new(),
                    translations: HashMap::new(),
                    completed_targets: Vec::new(),
                    expected_targets: target_languages,
                    failed_targets: HashSet::new(),
                    rendered_chunks: None,
                    ready_at: now
                        + if wait_for_translation {
                            TRANSLATION_GRACE
                        } else {
                            Duration::ZERO
                        },
                    responder: None,
                },
                false,
            )
        }
        OscEvent::TranslationFailed {
            subtitle_id,
            target_language,
            ..
        } => {
            if let Some(message) = state
                .queue
                .iter_mut()
                .find(|item| item.subtitle_id == Some(subtitle_id))
            {
                message.failed_targets.insert(target_language);
                let all_languages = state.config.config.translation_strategy == "all_languages";
                let all_failed = !message.expected_targets.is_empty()
                    && message.failed_targets.len() >= message.expected_targets.len();
                if (all_languages && all_targets_resolved(message))
                    || (!all_languages && (all_failed || selected_translation(message).is_some()))
                {
                    message.ready_at = now;
                }
            }
            Vec::new()
        }
        OscEvent::TranslationCompleted {
            subtitle_id,
            translation,
            preferred,
            ..
        } => reduce_translation_completed(state, subtitle_id, translation, preferred, now),
    }
}

fn reduce_translation_completed(
    state: &mut OscWorkerState,
    subtitle_id: i64,
    translation: SubtitleTranslation,
    preferred: bool,
    now: Instant,
) -> Vec<OscEffect> {
    let origin = ChatboxTranslationOrigin {
        provider: translation.provider.clone(),
        model: translation.model.clone(),
    };
    if let Some(group) = &translation.source_group
        && group.subtitle_ids.last().copied() != Some(subtitle_id)
    {
        state.queue.retain_mut(|message| {
            if message.subtitle_id != Some(subtitle_id) {
                return true;
            }
            let target = &translation.target_language;
            message
                .expected_targets
                .retain(|language| language != target);
            if message.expected_targets.is_empty() {
                return false;
            }
            if message.desired_target.as_ref() == Some(target) {
                message.desired_target = message.expected_targets.first().cloned();
            }
            if message.preferred_target.as_ref() == Some(target) {
                message.preferred_target = message.expected_targets.first().cloned();
            }
            if all_targets_resolved(message) {
                message.ready_at = now;
            }
            true
        });
        return Vec::new();
    }
    let mut effects = Vec::new();
    if !state
        .queue
        .iter()
        .any(|message| message.subtitle_id == Some(subtitle_id))
    {
        let Some(sent) = state.current_sent.as_ref().filter(|sent| {
            let message = &sent.message;
            message.subtitle_id == Some(subtitle_id)
                && (message.translations.get(&translation.target_language)
                    != Some(&translation.text)
                    || message
                        .translation_origins
                        .get(&translation.target_language)
                        != Some(&origin)
                    || translation.source_group.as_ref().is_some_and(|group| {
                        message
                            .translation_originals
                            .get(&translation.target_language)
                            != Some(&group.text)
                    }))
                && message
                    .desired_target
                    .as_deref()
                    .is_none_or(|target| target == translation.target_language)
                && now.saturating_duration_since(sent.sent_at) <= LATE_TRANSLATION_TTL
        }) else {
            return effects;
        };
        let mut message = sent.message.automatic_snapshot();
        message.ready_at = now;
        effects = enqueue_pending(&mut state.queue, message, true);
    }
    if let Some(message) = state
        .queue
        .iter_mut()
        .find(|item| item.subtitle_id == Some(subtitle_id))
    {
        let language = translation.target_language.clone();
        if let Some(group) = &translation.source_group {
            message
                .translation_originals
                .insert(language.clone(), group.text.clone());
        }
        if !message.translations.contains_key(&language) {
            message.completed_targets.push(language.clone());
        }
        message.translation_origins.insert(language.clone(), origin);
        message
            .translations
            .insert(language.clone(), translation.text);
        let all_languages = state.config.config.translation_strategy == "all_languages";
        if (all_languages && all_targets_resolved(message))
            || (!all_languages
                && (message.desired_target.as_deref() == Some(&language)
                    || (preferred && message.desired_target.is_none())
                    || message
                        .desired_target
                        .as_ref()
                        .is_some_and(|target| message.failed_targets.contains(target))))
        {
            message.ready_at = now;
        }
    }
    effects
}

fn reduce_tick(state: &mut OscWorkerState, now: Instant) -> Vec<OscEffect> {
    if !state.config.config.enabled {
        state.active_chunks = None;
        return discard_all_pending(&mut state.queue);
    }
    let mut effects = if state.config.send_gate != SendGate::Open {
        if state
            .active_chunks
            .as_ref()
            .is_some_and(|seq| !seq.is_manual)
        {
            state.active_chunks = None;
        }
        discard_automatic_pending(&mut state.queue)
    } else {
        Vec::new()
    };
    let rate_ready = state
        .last_send
        .is_none_or(|sent| now.saturating_duration_since(sent) >= SEND_INTERVAL);
    if !rate_ready {
        return effects;
    }
    let queue_ready = state
        .queue
        .front()
        .is_some_and(|message| message.ready_at <= now);
    if queue_ready {
        let Some(message) = state.queue.pop_front() else {
            return effects;
        };
        // Any new ready message (speech or manual) interrupts active split chunks.
        state.active_chunks = None;
        let is_manual = message.responder.is_some();
        let translation =
            selected_translation_text(&message, &state.config.config.translation_strategy);
        let (chunks, history_text, truncated) = match message.rendered_chunks.clone() {
            Some(chunks) => {
                let history_text = chunks.first().cloned().unwrap_or_default();
                (chunks, history_text, false)
            }
            None => {
                let preview = format_chatbox_preview(
                    selected_original(&message, &state.config.config.translation_strategy),
                    translation.as_deref(),
                    state.config.config.preserve_original_text,
                    state.config.config.message_format,
                    state.config.config.custom_format.as_deref(),
                    state.config.config.overflow_policy,
                );
                (preview.chunks, preview.text, preview.truncated)
            }
        };
        let mut remaining_chunks = VecDeque::from(chunks);
        let rendered_text = remaining_chunks.pop_front().unwrap_or_default();
        effects.push(OscEffect::Send(OscSendRequest {
            message,
            rendered_text,
            history_text,
            remaining_chunks,
            is_manual,
            is_continuation: false,
            truncated,
            port: state.config.config.port,
            preserve_original_text: state.config.config.preserve_original_text,
            message_format: state.config.config.message_format,
            custom_format: state.config.config.custom_format.clone(),
            translation_strategy: state.config.config.translation_strategy.clone(),
        }));
        return effects;
    }

    let chunk_ready = state
        .active_chunks
        .as_ref()
        .is_some_and(|seq| seq.next_send_at <= now);
    if chunk_ready && let Some(seq) = state.active_chunks.as_mut() {
        let Some(rendered_text) = seq.remaining.pop_front() else {
            state.active_chunks = None;
            return effects;
        };
        let message_id = seq.message_id.clone();
        let is_manual = seq.is_manual;
        if seq.remaining.is_empty() {
            state.active_chunks = None;
        }
        effects.push(OscEffect::Send(OscSendRequest {
            message: PendingMessage::continuation_placeholder(message_id),
            rendered_text,
            history_text: String::new(),
            remaining_chunks: VecDeque::new(),
            is_manual,
            is_continuation: true,
            truncated: false,
            port: state.config.config.port,
            preserve_original_text: state.config.config.preserve_original_text,
            message_format: state.config.config.message_format,
            custom_format: state.config.config.custom_format.clone(),
            translation_strategy: state.config.config.translation_strategy.clone(),
        }));
    }
    effects
}

fn reduce_send_completed(
    state: &mut OscWorkerState,
    request: OscSendRequest,
    outcome: OscSendOutcome,
    completed_at: Instant,
) -> Vec<OscEffect> {
    if matches!(outcome, OscSendOutcome::Sent { .. }) {
        state.last_send = Some(completed_at);
        let chunk_delay =
            Duration::from_secs(u64::from(state.config.config.chunk_interval_seconds))
                .max(SEND_INTERVAL);
        if !request.is_continuation {
            if let Some(sent) = &state.current_sent
                && sent.message.message_id != request.message.message_id
            {
                state
                    .queue
                    .retain(|message| message.message_id != sent.message.message_id);
            }
            state.current_sent = request.message.subtitle_id.map(|_| SentMessage {
                message: request.message.automatic_snapshot(),
                sent_at: completed_at,
            });
            if !request.remaining_chunks.is_empty() {
                state.active_chunks = Some(ActiveChunkSequence {
                    message_id: request.message.message_id.clone(),
                    is_manual: request.is_manual,
                    remaining: request.remaining_chunks.clone(),
                    next_send_at: completed_at + chunk_delay,
                });
            }
        } else if let Some(seq) = state.active_chunks.as_mut()
            && seq.message_id == request.message.message_id
        {
            seq.next_send_at = completed_at + chunk_delay;
        }
    } else if request.is_continuation {
        state.active_chunks = None;
    }
    vec![OscEffect::FinalizeSend { request, outcome }]
}

fn enqueue_pending(
    queue: &mut VecDeque<PendingMessage>,
    message: PendingMessage,
    priority: bool,
) -> Vec<OscEffect> {
    let mut effects = Vec::new();
    if queue.len() == DISPLAY_QUEUE_CAPACITY {
        let automatic = queue.iter().position(|queued| queued.responder.is_none());
        let dropped = if let Some(index) = automatic {
            queue.remove(index)
        } else if priority && message.responder.is_some() {
            queue.pop_front()
        } else {
            effects.push(OscEffect::RejectPending {
                message,
                code: "osc.queue_full",
                detail: "OSC chatbox queue is full",
            });
            effects.push(OscEffect::RecordDrop);
            return effects;
        };
        if let Some(message) = dropped {
            effects.push(OscEffect::RejectPending {
                message,
                code: "osc.queue_full",
                detail: "OSC chatbox queue is full",
            });
        }
        effects.push(OscEffect::RecordDrop);
    }
    if priority {
        let index = queue
            .iter()
            .position(|queued| queued.responder.is_none())
            .unwrap_or(queue.len());
        queue.insert(index, message);
    } else {
        queue.push_back(message);
    }
    effects
}

fn discard_all_pending(queue: &mut VecDeque<PendingMessage>) -> Vec<OscEffect> {
    queue.drain(..).map(OscEffect::DiscardPending).collect()
}

fn discard_automatic_pending(queue: &mut VecDeque<PendingMessage>) -> Vec<OscEffect> {
    let mut retained = VecDeque::with_capacity(queue.len());
    let mut effects = Vec::new();
    while let Some(message) = queue.pop_front() {
        if message.responder.is_some() {
            retained.push_back(message);
        } else {
            effects.push(OscEffect::DiscardPending(message));
        }
    }
    *queue = retained;
    effects
}

enum SendExecution {
    Completed(OscSendOutcome, Instant),
    ConfigChanged(OscConfigState),
    ConfigClosed,
}

async fn execute_send(
    socket: &Result<UdpSocket, std::io::Error>,
    config_rx: &mut watch::Receiver<OscConfigState>,
    request: &OscSendRequest,
) -> SendExecution {
    let result = match socket {
        Ok(socket) if request.is_manual() => {
            send_chatbox(socket, request.port, &request.rendered_text).await
        }
        Ok(socket) => {
            tokio::select! {
                biased;
                changed = config_rx.changed() => {
                    return if changed.is_err() {
                        SendExecution::ConfigClosed
                    } else {
                        SendExecution::ConfigChanged(config_rx.borrow().clone())
                    };
                }
                result = send_chatbox(socket, request.port, &request.rendered_text) => result,
            }
        }
        Err(error) => Err(error.to_string()),
    };
    let completed_at = Instant::now();
    let outcome = match result {
        Ok(()) => OscSendOutcome::Sent {
            sent_at: now_iso8601(),
        },
        Err(error) => OscSendOutcome::Failed(error),
    };
    SendExecution::Completed(outcome, completed_at)
}

fn next_tick_deadline(state: &OscWorkerState) -> Option<Instant> {
    let has_automatic_active = state
        .active_chunks
        .as_ref()
        .is_some_and(|seq| !seq.is_manual);
    if (!state.config.config.enabled && (state.active_chunks.is_some() || !state.queue.is_empty()))
        || (state.config.send_gate != SendGate::Open
            && (has_automatic_active || state.queue.iter().any(|m| m.responder.is_none())))
    {
        return Some(Instant::now());
    }
    let queue_due = state.queue.front().map(|front| match state.last_send {
        Some(sent) => front.ready_at.max(sent + SEND_INTERVAL),
        None => front.ready_at,
    });
    let chunk_due = state
        .active_chunks
        .as_ref()
        .map(|seq| match state.last_send {
            Some(sent) => seq.next_send_at.max(sent + SEND_INTERVAL),
            None => seq.next_send_at,
        });
    match (queue_due, chunk_due) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

async fn execute_osc_effect(
    effect: OscEffect,
    status: &Arc<Mutex<OscRuntimeStatus>>,
    db: Option<&Arc<Mutex<Database>>>,
    events: &DomainEventHub,
) {
    match effect {
        OscEffect::DiscardPending(message) => drop(message),
        OscEffect::DiscardResponder(responder) => drop(responder),
        OscEffect::RejectPending {
            message,
            code,
            detail,
        } => fail_pending(message, code, detail),
        OscEffect::RecordDrop => {
            status.lock().expect("OSC status lock").dropped_messages += 1;
        }
        OscEffect::Send(_) => unreachable!("send effects are executed by the worker"),
        OscEffect::FinalizeSend {
            mut request,
            outcome,
        } => {
            let responder = request.message.responder.take();
            let (outcome_status, error_detail, sent_at) = match &outcome {
                OscSendOutcome::Sent { sent_at } => ("sent", None, Some(sent_at.clone())),
                OscSendOutcome::Failed(error) => ("failed", Some(error.as_str()), None),
            };
            {
                let mut runtime = status.lock().expect("OSC status lock");
                match &outcome {
                    OscSendOutcome::Sent { sent_at } => {
                        runtime.status = "ready".into();
                        runtime.last_error = None;
                        runtime.last_sent_at = Some(sent_at.clone());
                    }
                    OscSendOutcome::Failed(error) => {
                        runtime.status = "error".into();
                        runtime.last_error = Some(error.clone());
                    }
                }
            }
            if !request.is_continuation {
                record_automatic_message(AutomaticMessageRecord {
                    db,
                    events,
                    message: &request.message,
                    rendered_text: &request.history_text,
                    outcome: AutomaticMessageOutcome {
                        status: outcome_status,
                        error_detail,
                        sent_at,
                    },
                    formatting: AutomaticMessageFormatting {
                        preserve_original_text: request.preserve_original_text,
                        message_format: request.message_format,
                        custom_format: request.custom_format.as_deref(),
                        truncated: request.truncated,
                        translation_strategy: &request.translation_strategy,
                    },
                })
                .await;
            }
            if let Some(responder) = responder {
                let reply = match outcome {
                    OscSendOutcome::Sent { sent_at } => Ok(sent_at),
                    OscSendOutcome::Failed(error) => Err(ManualSendError {
                        code: "osc.send_failed",
                        detail: error,
                    }),
                };
                let _ = responder.send(reply);
            }
        }
    }
}

async fn run_worker(
    mut receiver: mpsc::Receiver<OscEvent>,
    mut config_rx: watch::Receiver<OscConfigState>,
    status: Arc<Mutex<OscRuntimeStatus>>,
    db: Option<Arc<Mutex<Database>>>,
    events: DomainEventHub,
    recent_sent: RecentSentTracker,
) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await;
    let mut state = OscWorkerState::new(config_rx.borrow().clone());

    'worker: loop {
        let tick_sleep = async {
            match next_tick_deadline(&state) {
                Some(deadline) => {
                    let delay = deadline.saturating_duration_since(Instant::now());
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
                None => std::future::pending::<()>().await,
            }
        };
        let input = tokio::select! {
            biased;
            changed = config_rx.changed() => {
                if changed.is_err() {
                    break;
                }
                OscWorkerInput::ConfigChanged(config_rx.borrow().clone())
            }
            event = receiver.recv() => {
                let Some(event) = event else { break };
                let generated_message_id = matches!(event, OscEvent::Test { .. } | OscEvent::Manual { .. })
                    .then(|| format!("chatbox-{}", uuid::Uuid::new_v4()));
                OscWorkerInput::Event {
                    event: Box::new(event),
                    now: Instant::now(),
                    generated_message_id,
                }
            }
            _ = tick_sleep => OscWorkerInput::Tick(Instant::now()),
        };
        let mut effects = VecDeque::from(reduce_osc_event(&mut state, input));
        while let Some(effect) = effects.pop_front() {
            let OscEffect::Send(request) = effect else {
                execute_osc_effect(effect, &status, db.as_ref(), &events).await;
                continue;
            };
            let recorded_echo = socket
                .is_ok()
                .then(|| recent_sent.record(&request.rendered_text, Instant::now()))
                .flatten();
            match execute_send(&socket, &mut config_rx, &request).await {
                SendExecution::Completed(outcome, completed_at) => {
                    if matches!(outcome, OscSendOutcome::Failed(_))
                        && let Some(id) = recorded_echo
                    {
                        recent_sent.remove(id);
                    }
                    effects.extend(reduce_osc_event(
                        &mut state,
                        OscWorkerInput::SendCompleted {
                            request: Box::new(request),
                            outcome,
                            completed_at,
                        },
                    ))
                }
                SendExecution::ConfigChanged(next) => effects.extend(reduce_osc_event(
                    &mut state,
                    OscWorkerInput::SendCancelledByConfig(next),
                )),
                SendExecution::ConfigClosed => break 'worker,
            }
        }
    }
}

async fn record_automatic_message(record: AutomaticMessageRecord<'_>) {
    let AutomaticMessageRecord {
        db,
        events,
        message,
        rendered_text,
        outcome,
        formatting,
    } = record;
    if message.subtitle_id.is_none() || message.rendered_chunks.is_some() {
        return;
    }
    let Some(db) = db else { return };
    let original =
        crate::chatbox::compact_text(selected_original(message, formatting.translation_strategy));
    let translation = selected_translation_text(message, formatting.translation_strategy);
    let effective_translation = translation
        .as_deref()
        .filter(|value| !value.is_empty() && *value != original.as_str());
    let send_mode = match (effective_translation, formatting.preserve_original_text) {
        (Some(_), true) => "bilingual",
        (Some(_), false) => "translation",
        (None, _) => "original",
    };
    let custom_format = (formatting.message_format == ChatboxMessageFormat::Custom)
        .then(|| formatting.custom_format.map(str::to_owned))
        .flatten();
    let status_is_sent = outcome.status == "sent";
    let record = NewChatboxMessage {
        source: "microphone".into(),
        original: selected_original(message, formatting.translation_strategy).into(),
        translation,
        source_language: None,
        target_language: selected_target_language(message, formatting.translation_strategy),
        send_mode: send_mode.into(),
        message_format: formatting.message_format.as_str().into(),
        custom_format,
        rendered_text: rendered_text.into(),
        char_count: rendered_text.chars().count(),
        truncated: formatting.truncated,
        status: outcome.status.into(),
        error_code: outcome.error_detail.map(|_| "osc.send_failed".into()),
        error_detail: outcome.error_detail.map(str::to_owned),
        resent_from_id: None,
        created_at: now_iso8601(),
        sent_at: outcome.sent_at,
    };
    let message_id = message.message_id.clone();
    let db = Arc::clone(db);
    let result = tokio::task::spawn_blocking(move || {
        let database = db
            .lock()
            .map_err(|_| "database lock poisoned".to_string())?;
        database
            .add_chatbox_message(&record)
            .map_err(|error| error.to_string())
    })
    .await;
    match result {
        Ok(Ok(saved)) if status_is_sent => events.chatbox_sent(&message_id, &saved),
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::warn!("Failed to store automatic Chatbox history: {error}"),
        Err(error) => tracing::warn!("Automatic Chatbox persistence task failed: {error}"),
    }
}

fn selected_original<'a>(message: &'a PendingMessage, strategy: &str) -> &'a str {
    if strategy == "all_languages" {
        if let Some(original) = message
            .completed_targets
            .iter()
            .find_map(|target| message.translation_originals.get(target))
        {
            return original;
        }
    } else if let Some(original) = selected_target_language(message, strategy)
        .as_ref()
        .and_then(|target| message.translation_originals.get(target))
    {
        return original;
    }
    &message.original
}

fn selected_translation(message: &PendingMessage) -> Option<&String> {
    selected_translation_target(message).and_then(|target| message.translations.get(target))
}

fn selected_translation_target(message: &PendingMessage) -> Option<&str> {
    message
        .desired_target
        .as_deref()
        .filter(|target| message.translations.contains_key(*target))
        .or_else(|| {
            message
                .preferred_target
                .as_deref()
                .filter(|target| message.translations.contains_key(*target))
        })
        .or_else(|| {
            message
                .completed_targets
                .iter()
                .map(String::as_str)
                .find(|target| message.translations.contains_key(*target))
        })
}

fn selected_translation_text(message: &PendingMessage, strategy: &str) -> Option<String> {
    if strategy != "all_languages" {
        let target = selected_translation_target(message)?;
        return message.translations.get(target).cloned();
    }
    let original = crate::chatbox::compact_text(&message.original);
    let mut translations = Vec::new();
    for target in &message.expected_targets {
        let Some(value) = message.translations.get(target) else {
            continue;
        };
        let value = crate::chatbox::compact_text(value);
        if value.is_empty() || value == original || translations.contains(&value) {
            continue;
        }
        translations.push(value);
    }
    (!translations.is_empty()).then(|| translations.join(" / "))
}

fn selected_target_language(message: &PendingMessage, strategy: &str) -> Option<String> {
    if strategy != "all_languages" {
        return message
            .desired_target
            .clone()
            .or_else(|| message.preferred_target.clone());
    }
    let targets = message
        .expected_targets
        .iter()
        .filter(|target| message.translations.contains_key(*target))
        .cloned()
        .collect::<Vec<_>>();
    (!targets.is_empty()).then(|| targets.join(","))
}

fn all_targets_resolved(message: &PendingMessage) -> bool {
    !message.expected_targets.is_empty()
        && message.expected_targets.iter().all(|target| {
            message.translations.contains_key(target) || message.failed_targets.contains(target)
        })
}

fn select_translation_target(
    strategy: &str,
    target_languages: &[String],
    round_robin_index: &mut usize,
) -> Option<String> {
    if strategy == "all_languages" {
        return None;
    }
    if strategy != "round_robin" || target_languages.is_empty() {
        return target_languages.first().cloned();
    }
    let selected = target_languages[*round_robin_index % target_languages.len()].clone();
    *round_robin_index = round_robin_index.wrapping_add(1);
    Some(selected)
}

fn fail_pending(message: PendingMessage, code: &'static str, detail: &'static str) {
    if let Some(responder) = message.responder {
        let _ = responder.send(Err(ManualSendError {
            code,
            detail: detail.into(),
        }));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn config_state() -> OscConfigState {
        OscConfigState {
            config: OscConfig {
                enabled: true,
                port: 9000,
                mute_sync_enabled: false,
                preserve_original_text: true,
                translation_strategy: "preferred_only".into(),
                ..OscConfig::default()
            },
            config_revision: 0,
            automatic_revision: 0,
            send_gate: SendGate::Open,
        }
    }

    fn pending_message(targets: &[&str]) -> PendingMessage {
        PendingMessage {
            message_id: "message-test".into(),
            subtitle_id: Some(1),
            original: "こんにちは".into(),
            preferred_target: targets.first().map(|target| (*target).into()),
            desired_target: None,
            translation_origins: HashMap::new(),
            translation_originals: HashMap::new(),
            translations: HashMap::new(),
            completed_targets: Vec::new(),
            expected_targets: targets.iter().map(|target| (*target).into()).collect(),
            failed_targets: HashSet::new(),
            rendered_chunks: None,
            ready_at: Instant::now(),
            responder: None,
        }
    }

    fn manual_message(text: &str, ready_at: Instant) -> PendingMessage {
        let (responder, _receiver) = oneshot::channel();
        PendingMessage {
            message_id: format!("manual-{text}"),
            subtitle_id: None,
            original: String::new(),
            preferred_target: None,
            desired_target: None,
            translation_origins: HashMap::new(),
            translation_originals: HashMap::new(),
            translations: HashMap::new(),
            completed_targets: Vec::new(),
            expected_targets: Vec::new(),
            failed_targets: HashSet::new(),
            rendered_chunks: Some(vec![text.into()]),
            ready_at,
            responder: Some(responder),
        }
    }

    fn receive_subtitle(
        state: &mut OscWorkerState,
        id: i64,
        text: &str,
        targets: &[&str],
        now: Instant,
    ) {
        reduce_received_event(
            state,
            OscEvent::Subtitle {
                generation: 0,
                message_id: format!("utterance-{id}"),
                subtitle: subtitle(id, "microphone", text),
                wait_for_translation: true,
                target_languages: targets.iter().map(|target| (*target).into()).collect(),
            },
            now,
            None,
        );
    }

    fn translation(target: &str, text: &str) -> SubtitleTranslation {
        SubtitleTranslation {
            source_group: None,
            text: text.into(),
            source_language: Some("ja".into()),
            target_language: target.into(),
            provider: "local".into(),
            model: None,
            created_at: now_iso8601(),
        }
    }

    fn send_next(state: &mut OscWorkerState, now: Instant) -> String {
        let effects = reduce_tick(state, now);
        assert_eq!(effects.len(), 1, "expected one ready message");
        let OscEffect::Send(request) = effects.into_iter().next().unwrap() else {
            panic!("expected a send request")
        };
        let text = request.rendered_text.clone();
        reduce_send_completed(
            state,
            request,
            OscSendOutcome::Sent {
                sent_at: now_iso8601(),
            },
            now,
        );
        text
    }

    #[test]
    fn all_languages_late_results_refresh_the_complete_message() {
        let start = Instant::now();
        let mut config = config_state();
        config.config.translation_strategy = "all_languages".into();
        let mut state = OscWorkerState::new(config);
        receive_subtitle(&mut state, 1, "こんにちは", &["zh-Hans", "en", "fr"], start);
        assert!(reduce_tick(&mut state, start).is_empty());
        let first_send = start + TRANSLATION_GRACE;
        assert_eq!(send_next(&mut state, first_send), "こんにちは");

        for (offset, target, text) in [(100, "en", "Hello"), (200, "zh-Hans", "你好")] {
            reduce_translation_completed(
                &mut state,
                1,
                translation(target, text),
                target == "zh-Hans",
                first_send + Duration::from_millis(offset),
            );
        }
        assert!(
            reduce_tick(
                &mut state,
                first_send + SEND_INTERVAL - Duration::from_millis(1),
            )
            .is_empty()
        );
        let refresh = first_send + SEND_INTERVAL;
        assert_eq!(send_next(&mut state, refresh), "こんにちは\n你好 / Hello");

        for (target, text) in [("fr", "Bonjour"), ("zh-Hans", "您好")] {
            reduce_translation_completed(
                &mut state,
                1,
                translation(target, text),
                target == "zh-Hans",
                refresh + Duration::from_millis(100),
            );
        }
        let refresh = refresh + SEND_INTERVAL;
        assert_eq!(
            send_next(&mut state, refresh),
            "こんにちは\n您好 / Hello / Bonjour"
        );
        reduce_translation_completed(&mut state, 1, translation("en", "Hello"), false, refresh);
        assert!(
            state.queue.is_empty(),
            "identical targets must not replay the message"
        );
    }

    #[test]
    fn all_languages_late_result_preserves_early_grouped_translation() {
        let start = Instant::now();
        let mut config = config_state();
        config.config.translation_strategy = "all_languages".into();
        let mut state = OscWorkerState::new(config);
        receive_subtitle(&mut state, 1, "How are you?", &["zh-Hans", "fr"], start);
        let mut grouped = translation("zh-Hans", "你好，最近怎么样？");
        grouped.source_group = Some(crate::models::TranslationSourceGroup {
            subtitle_ids: vec![0, 1],
            text: "Hello. How are you?".into(),
        });
        reduce_translation_completed(&mut state, 1, grouped, true, start);
        assert!(reduce_tick(&mut state, start).is_empty());
        let first_send = start + TRANSLATION_GRACE;
        assert_eq!(
            send_next(&mut state, first_send),
            "Hello. How are you?\n你好，最近怎么样？"
        );

        reduce_translation_completed(
            &mut state,
            1,
            translation("fr", "Bonjour, comment allez-vous ?"),
            false,
            first_send + Duration::from_millis(100),
        );
        assert_eq!(
            send_next(&mut state, first_send + SEND_INTERVAL),
            "Hello. How are you?\n你好，最近怎么样？ / Bonjour, comment allez-vous ?"
        );
    }

    #[test]
    fn current_message_refreshes_until_newer_subtitle_is_sent() {
        let start = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        receive_subtitle(&mut state, 1, "こんにちは", &["en"], start);
        let first_send = start + TRANSLATION_GRACE;
        assert_eq!(send_next(&mut state, first_send), "こんにちは");
        receive_subtitle(
            &mut state,
            2,
            "next",
            &["en"],
            first_send + Duration::from_millis(100),
        );
        reduce_translation_completed(
            &mut state,
            1,
            translation("en", "Hello"),
            true,
            first_send + Duration::from_millis(200),
        );
        assert_eq!(
            send_next(&mut state, first_send + SEND_INTERVAL),
            "こんにちは\nHello"
        );
        let next_send = first_send + SEND_INTERVAL * 2;
        assert_eq!(send_next(&mut state, next_send), "next");
        reduce_translation_completed(
            &mut state,
            1,
            translation("en", "Hello again"),
            true,
            next_send + Duration::from_millis(100),
        );
        assert!(reduce_tick(&mut state, next_send + SEND_INTERVAL).is_empty());
    }

    #[test]
    fn manual_send_supersedes_queued_late_refresh() {
        let start = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        receive_subtitle(&mut state, 1, "こんにちは", &["en"], start);
        let first_send = start + TRANSLATION_GRACE;
        send_next(&mut state, first_send);
        receive_subtitle(&mut state, 2, "next", &["en"], first_send);
        reduce_translation_completed(&mut state, 1, translation("en", "Hello"), true, first_send);
        enqueue_pending(&mut state.queue, manual_message("manual", first_send), true);
        let manual_send = first_send + SEND_INTERVAL;
        assert_eq!(send_next(&mut state, manual_send), "manual");
        reduce_translation_completed(
            &mut state,
            1,
            translation("en", "Hello again"),
            true,
            manual_send,
        );
        assert_eq!(send_next(&mut state, manual_send + SEND_INTERVAL), "next");
        assert!(reduce_tick(&mut state, manual_send + SEND_INTERVAL * 2).is_empty());
    }

    #[test]
    fn late_refresh_never_evicts_manual_messages_from_a_full_queue() {
        let start = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        receive_subtitle(&mut state, 1, "こんにちは", &["en"], start);
        let first_send = start + TRANSLATION_GRACE;
        send_next(&mut state, first_send);
        for index in 0..DISPLAY_QUEUE_CAPACITY {
            enqueue_pending(
                &mut state.queue,
                manual_message(&index.to_string(), first_send),
                true,
            );
        }
        let effects = reduce_translation_completed(
            &mut state,
            1,
            translation("en", "Hello"),
            true,
            first_send,
        );
        assert!(matches!(
            effects.as_slice(),
            [OscEffect::RejectPending { .. }, OscEffect::RecordDrop]
        ));
        assert!(
            state
                .queue
                .iter()
                .all(|message| message.responder.is_some())
        );
        for index in 0..DISPLAY_QUEUE_CAPACITY {
            assert_eq!(
                send_next(&mut state, first_send + SEND_INTERVAL * (index as u32 + 1)),
                index.to_string()
            );
        }
    }

    #[test]
    fn shared_translation_sends_once_with_group_source_and_preserves_other_targets() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        for id in [1, 2] {
            let mut message = pending_message(&["zh-Hans"]);
            message.subtitle_id = Some(id);
            state.queue.push_back(message);
        }
        let translation = SubtitleTranslation {
            text: "你好，最近怎么样？".into(),
            source_language: Some("en".into()),
            target_language: "zh-Hans".into(),
            provider: "openai".into(),
            model: None,
            created_at: now_iso8601(),
            source_group: Some(crate::models::TranslationSourceGroup {
                subtitle_ids: vec![1, 2],
                text: "Hello. How are you?".into(),
            }),
        };
        reduce_translation_completed(&mut state, 1, translation.clone(), true, now);
        reduce_translation_completed(&mut state, 2, translation.clone(), true, now);
        assert_eq!(state.queue.len(), 1);
        let effects = reduce_tick(&mut state, now);
        let OscEffect::Send(request) = &effects[0] else {
            panic!()
        };
        assert_eq!(
            request.rendered_text,
            "Hello. How are you?\n你好，最近怎么样？"
        );
        assert!(state.queue.is_empty());
        let mut extra = pending_message(&["zh-Hans", "ja"]);
        extra.desired_target = Some("zh-Hans".into());
        state.queue.push_back(extra);
        reduce_translation_completed(&mut state, 1, translation, true, now);
        assert_eq!(state.queue[0].expected_targets, ["ja"]);
        assert_eq!(state.queue[0].desired_target.as_deref(), Some("ja"));
    }

    #[test]
    fn config_revision_discards_all_worker_state() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        state.queue.push_back(pending_message(&[]));
        state.queue.push_back(manual_message("manual", now));
        state.current_sent = Some(SentMessage {
            message: pending_message(&[]),
            sent_at: now,
        });
        state.last_send = Some(now);
        let mut next = config_state();
        next.config_revision = 1;
        next.automatic_revision = 1;

        let effects = reduce_osc_event(&mut state, OscWorkerInput::ConfigChanged(next));

        assert_eq!(effects.len(), 2);
        assert!(
            effects
                .iter()
                .all(|effect| matches!(effect, OscEffect::DiscardPending(_)))
        );
        assert!(state.queue.is_empty());
        assert!(state.current_sent.is_none());
        assert!(state.last_send.is_none());
    }

    #[test]
    fn automatic_revision_preserves_manual_messages() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        state.queue.push_back(pending_message(&[]));
        state.queue.push_back(manual_message("manual", now));
        let mut next = config_state();
        next.automatic_revision = 1;

        let effects = reduce_osc_event(&mut state, OscWorkerInput::ConfigChanged(next));

        assert_eq!(effects.len(), 1);
        assert!(matches!(effects[0], OscEffect::DiscardPending(_)));
        assert_eq!(state.queue.len(), 1);
        assert!(state.queue.front().unwrap().responder.is_some());
    }

    #[test]
    fn stale_events_are_ignored_before_message_construction() {
        let mut state = OscWorkerState::new(config_state());
        let effects = reduce_osc_event(
            &mut state,
            OscWorkerInput::Event {
                event: Box::new(OscEvent::Test {
                    automatic_revision: 1,
                }),
                now: Instant::now(),
                generated_message_id: None,
            },
        );
        assert!(effects.is_empty());
        assert!(state.queue.is_empty());
    }

    #[test]
    fn bounded_queue_drops_automatic_messages_for_manual_priority() {
        let now = Instant::now();
        let mut queue = VecDeque::new();
        for index in 0..DISPLAY_QUEUE_CAPACITY {
            let mut message = pending_message(&[]);
            message.message_id = format!("automatic-{index}");
            queue.push_back(message);
        }

        let effects = enqueue_pending(&mut queue, manual_message("priority", now), true);

        assert_eq!(queue.len(), DISPLAY_QUEUE_CAPACITY);
        assert!(queue.front().unwrap().responder.is_some());
        assert!(matches!(
            effects.as_slice(),
            [OscEffect::RejectPending { .. }, OscEffect::RecordDrop]
        ));
    }

    #[test]
    fn translation_results_make_waiting_messages_ready() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        let mut completed = pending_message(&["en"]);
        completed.desired_target = Some("en".into());
        completed.ready_at = now + TRANSLATION_GRACE;
        state.queue.push_back(completed);

        reduce_osc_event(
            &mut state,
            OscWorkerInput::Event {
                event: Box::new(OscEvent::TranslationCompleted {
                    generation: 0,
                    subtitle_id: 1,
                    translation: SubtitleTranslation {
                        source_group: None,
                        text: "Hello".into(),
                        source_language: Some("ja".into()),
                        target_language: "en".into(),
                        provider: "local".into(),
                        model: None,
                        created_at: now_iso8601(),
                    },
                    preferred: true,
                }),
                now,
                generated_message_id: None,
            },
        );
        assert_eq!(state.queue.front().unwrap().ready_at, now);

        let mut failed = pending_message(&["en"]);
        failed.ready_at = now + TRANSLATION_GRACE;
        state.queue.clear();
        state.queue.push_back(failed);
        reduce_osc_event(
            &mut state,
            OscWorkerInput::Event {
                event: Box::new(OscEvent::TranslationFailed {
                    generation: 0,
                    subtitle_id: 1,
                    target_language: "en".into(),
                }),
                now,
                generated_message_id: None,
            },
        );
        assert_eq!(state.queue.front().unwrap().ready_at, now);
    }

    #[test]
    fn late_translation_resends_only_within_ttl() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        state.current_sent = Some(SentMessage {
            message: pending_message(&["en"]),
            sent_at: now - LATE_TRANSLATION_TTL,
        });
        let translation = || SubtitleTranslation {
            source_group: None,
            text: "Hello".into(),
            source_language: Some("ja".into()),
            target_language: "en".into(),
            provider: "local".into(),
            model: None,
            created_at: now_iso8601(),
        };

        reduce_translation_completed(&mut state, 1, translation(), true, now);
        assert_eq!(state.queue.len(), 1);
        state.queue.clear();
        reduce_translation_completed(
            &mut state,
            1,
            translation(),
            true,
            now + Duration::from_millis(1),
        );
        assert!(state.queue.is_empty());
    }

    #[test]
    fn a_late_sentence_continuation_updates_osc_without_replaying_identical_text() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        receive_subtitle(&mut state, 1, "Hello", &["zh-Hans"], now);
        let mut translation = SubtitleTranslation {
            source_group: None,
            text: "你好。".into(),
            source_language: Some("en".into()),
            target_language: "zh-Hans".into(),
            provider: "openai".into(),
            model: None,
            created_at: now_iso8601(),
        };
        reduce_translation_completed(&mut state, 1, translation.clone(), true, now);
        assert_eq!(send_next(&mut state, now), "Hello\n你好。");
        reduce_translation_completed(&mut state, 1, translation.clone(), true, now);
        assert!(state.queue.is_empty());
        translation.text.push_str(" 还好吗？");
        reduce_translation_completed(&mut state, 1, translation, true, now);
        assert_eq!(state.queue.len(), 1);
        assert_eq!(state.queue[0].translations["zh-Hans"], "你好。 还好吗？");
    }

    #[test]
    fn tick_applies_gate_and_rate_limit_before_sending() {
        let now = Instant::now();
        let mut config = config_state();
        config.send_gate = SendGate::VrchatMuted;
        let mut state = OscWorkerState::new(config);
        state.queue.push_back(pending_message(&[]));
        state.queue.push_back(manual_message("manual", now));

        let effects = reduce_osc_event(&mut state, OscWorkerInput::Tick(now));
        assert!(matches!(
            effects.as_slice(),
            [OscEffect::DiscardPending(_), OscEffect::Send(request)] if request.is_manual()
        ));

        state.config.send_gate = SendGate::Open;
        state.queue.push_back(pending_message(&[]));
        state.last_send = Some(now);
        let effects = reduce_osc_event(
            &mut state,
            OscWorkerInput::Tick(now + SEND_INTERVAL - Duration::from_millis(1)),
        );
        assert!(effects.is_empty());
        assert_eq!(state.queue.len(), 1);
    }

    #[test]
    fn send_completion_updates_state_only_after_success() {
        let now = Instant::now();
        let request = |message_id: &str| OscSendRequest {
            message: PendingMessage {
                message_id: message_id.into(),
                subtitle_id: Some(1),
                original: "こんにちは".into(),
                preferred_target: Some("en".into()),
                desired_target: Some("en".into()),
                translation_origins: HashMap::new(),
                translation_originals: HashMap::new(),
                translations: HashMap::from([("en".into(), "Hello".into())]),
                completed_targets: vec!["en".into()],
                expected_targets: vec!["en".into()],
                failed_targets: HashSet::new(),
                rendered_chunks: None,
                ready_at: now,
                responder: None,
            },
            rendered_text: "こんにちは\nHello".into(),
            history_text: "こんにちは\nHello".into(),
            remaining_chunks: VecDeque::new(),
            is_manual: false,
            is_continuation: false,
            truncated: false,
            port: 9000,
            preserve_original_text: true,
            message_format: ChatboxMessageFormat::OriginalNewlineTranslation,
            custom_format: None,
            translation_strategy: "preferred_only".into(),
        };
        let mut state = OscWorkerState::new(config_state());

        let effects = reduce_osc_event(
            &mut state,
            OscWorkerInput::SendCompleted {
                request: Box::new(request("success")),
                outcome: OscSendOutcome::Sent {
                    sent_at: "2025-01-01T00:00:00Z".into(),
                },
                completed_at: now,
            },
        );
        assert_eq!(effects.len(), 1);
        assert!(matches!(effects[0], OscEffect::FinalizeSend { .. }));
        assert_eq!(state.last_send, Some(now));
        assert_eq!(
            state
                .current_sent
                .as_ref()
                .map(|sent| sent.message.message_id.as_str()),
            Some("success")
        );

        let previous_send = state.last_send;
        let previous_message = state
            .current_sent
            .as_ref()
            .unwrap()
            .message
            .message_id
            .clone();
        reduce_osc_event(
            &mut state,
            OscWorkerInput::SendCompleted {
                request: Box::new(request("failure")),
                outcome: OscSendOutcome::Failed("network".into()),
                completed_at: now + Duration::from_secs(1),
            },
        );
        assert_eq!(state.last_send, previous_send);
        assert_eq!(
            state.current_sent.as_ref().unwrap().message.message_id,
            previous_message
        );
    }

    #[test]
    fn round_robin_selects_targets_in_route_order() {
        let targets = vec!["en".into(), "ja".into(), "fr".into()];
        let mut index = 0;
        assert_eq!(
            select_translation_target("round_robin", &targets, &mut index).as_deref(),
            Some("en")
        );
        assert_eq!(
            select_translation_target("round_robin", &targets, &mut index).as_deref(),
            Some("ja")
        );
        assert_eq!(
            select_translation_target("round_robin", &targets, &mut index).as_deref(),
            Some("fr")
        );
        assert_eq!(
            select_translation_target("round_robin", &targets, &mut index).as_deref(),
            Some("en")
        );
    }

    #[test]
    fn all_languages_does_not_select_a_single_target() {
        let targets = vec!["en".into(), "ja".into(), "fr".into()];
        let mut index = 2;
        assert_eq!(
            select_translation_target("all_languages", &targets, &mut index),
            None
        );
        assert_eq!(index, 2);
    }

    #[test]
    fn all_languages_combines_translations_in_target_order() {
        let mut message = pending_message(&["zh-Hans", "en", "fr"]);
        message.translations.insert("en".into(), "Hello".into());
        message.translations.insert("zh-Hans".into(), "你好".into());
        message.translations.insert("fr".into(), "Hello".into());

        assert_eq!(
            selected_translation_text(&message, "all_languages").as_deref(),
            Some("你好 / Hello")
        );
        assert_eq!(
            selected_target_language(&message, "all_languages").as_deref(),
            Some("zh-Hans,en,fr")
        );
    }

    #[test]
    fn all_languages_is_resolved_after_each_target_completes_or_fails() {
        let mut message = pending_message(&["zh-Hans", "en", "fr"]);
        message.translations.insert("zh-Hans".into(), "你好".into());
        message.failed_targets.insert("en".into());
        assert!(!all_targets_resolved(&message));

        message.translations.insert("fr".into(), "Bonjour".into());
        assert!(all_targets_resolved(&message));
    }

    fn subtitle(id: i64, source: &str, text: &str) -> Subtitle {
        Subtitle {
            speaker: None,
            id: Some(id),
            conversation_id: Some("conversation-test".into()),
            text: text.into(),
            language: Some("ja".into()),
            started_at: None,
            ended_at: None,
            source: source.into(),
            created_at: now_iso8601(),
            translations: Vec::new(),
        }
    }

    #[test]
    fn formats_bilingual_messages_within_vrchat_limit() {
        let formatted = format_chatbox(&"原".repeat(100), Some(&"訳".repeat(100)), true);
        let mut lines = formatted.lines();
        assert_eq!(lines.next().unwrap().chars().count(), 71);
        assert_eq!(lines.next().unwrap().chars().count(), 72);
        assert_eq!(formatted.chars().count(), CHATBOX_LIMIT);
    }

    #[test]
    fn removes_control_characters_and_avoids_duplicate_translation() {
        assert_eq!(
            format_chatbox(" hello\0\nworld ", Some("hello world"), true),
            "hello world"
        );
    }

    #[test]
    fn omits_original_text_when_disabled_and_translation_is_available() {
        assert_eq!(format_chatbox("こんにちは", Some("你好"), false), "你好");
        assert_eq!(format_chatbox("こんにちは", None, false), "こんにちは");
    }

    #[test]
    fn all_languages_includes_plamo_translations_without_a_marker() {
        let mut message = pending_message(&["en", "zh-Hans"]);
        message.translations.insert("en".into(), "Hello".into());
        message.translations.insert("zh-Hans".into(), "你好".into());
        message.translation_origins.insert(
            "en".into(),
            ChatboxTranslationOrigin {
                provider: "plamo_local".into(),
                model: Some("plamo-3-translate-0.8b-q4_k_m".into()),
            },
        );
        message.translation_origins.insert(
            "zh-Hans".into(),
            ChatboxTranslationOrigin {
                provider: "openai".into(),
                model: Some("gpt-5-mini".into()),
            },
        );
        assert_eq!(
            selected_translation_text(&message, "all_languages").as_deref(),
            Some("Hello / 你好")
        );
    }

    #[test]
    fn plamo_translation_completion_does_not_add_a_source_marker() {
        let now = Instant::now();
        let mut state = OscWorkerState::new(config_state());
        receive_subtitle(&mut state, 1, "こんにちは", &["en"], now);
        let mut translated = translation("en", "Hello");
        translated.provider = "plamo_local".into();
        translated.model = Some("plamo-3-translate-0.8b-q4_k_m".into());

        reduce_translation_completed(&mut state, 1, translated, true, now);

        assert_eq!(send_next(&mut state, now), "こんにちは\nHello");
    }

    #[tokio::test]
    async fn sends_utf8_chatbox_packet_to_configured_udp_port() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = receiver.local_addr().unwrap().port();
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        send_chatbox(&sender, port, "测试").await.unwrap();

        let mut buffer = [0u8; 512];
        let (length, _) = receiver.recv_from(&mut buffer).await.unwrap();
        let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("expected OSC message")
        };
        assert_eq!(message.addr, CHATBOX_ADDRESS);
        assert_eq!(message.args[0], OscType::String("测试".into()));
        assert_eq!(message.args[1], OscType::Bool(true));
        assert_eq!(message.args[2], OscType::Bool(false));
    }

    #[tokio::test]
    async fn manual_send_ignores_vrchat_mute_state() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dispatcher = OscChatboxDispatcher::new(OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: true,
            preserve_original_text: true,
            translation_strategy: "preferred_only".into(),
            ..OscConfig::default()
        });
        dispatcher.update_mute_status(Some(true));
        let send =
            tokio::spawn(async move { dispatcher.send_manual(vec!["手动消息".into()]).await });

        let mut buffer = [0u8; 512];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
                .await
                .expect("manual Chatbox send should ignore VRChat mute state")
                .unwrap();
        let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("expected OSC message")
        };
        assert_eq!(message.args[0], OscType::String("手动消息".into()));
        assert!(send.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn dispatcher_ignores_speaker_and_merges_fast_translation() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dispatcher = OscChatboxDispatcher::new(OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: false,
            preserve_original_text: true,
            translation_strategy: "preferred_only".into(),
            ..OscConfig::default()
        });
        dispatcher.publish_subtitle(subtitle(1, "speaker", "ignored"), false);
        assert!(
            tokio::time::timeout(Duration::from_millis(150), async {
                let mut buffer = [0u8; 512];
                receiver.recv_from(&mut buffer).await
            })
            .await
            .is_err()
        );

        dispatcher.publish_subtitle(subtitle(2, "microphone", "こんにちは"), true);
        dispatcher.translation_completed(
            2,
            SubtitleTranslation {
                source_group: None,
                text: "你好".into(),
                source_language: Some("ja".into()),
                target_language: "zh-Hans".into(),
                provider: "local".into(),
                model: None,
                created_at: now_iso8601(),
            },
            true,
        );

        let mut buffer = [0u8; 512];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
        let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("expected OSC message")
        };
        assert_eq!(message.args[0], OscType::String("こんにちは\n你好".into()));
    }

    #[tokio::test]
    async fn dispatcher_can_send_translation_without_original_text() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dispatcher = OscChatboxDispatcher::new(OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: false,
            preserve_original_text: false,
            translation_strategy: "preferred_only".into(),
            ..OscConfig::default()
        });
        dispatcher.publish_subtitle(subtitle(3, "microphone", "こんにちは"), true);
        dispatcher.translation_completed(
            3,
            SubtitleTranslation {
                source_group: None,
                text: "你好".into(),
                source_language: Some("ja".into()),
                target_language: "zh-Hans".into(),
                provider: "local".into(),
                model: None,
                created_at: now_iso8601(),
            },
            true,
        );

        let mut buffer = [0u8; 512];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
        let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("expected OSC message")
        };
        assert_eq!(message.args[0], OscType::String("你好".into()));
    }

    #[tokio::test]
    async fn dispatcher_combines_all_languages_in_one_chatbox_message() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dispatcher = OscChatboxDispatcher::new(OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: false,
            preserve_original_text: true,
            translation_strategy: "all_languages".into(),
            ..OscConfig::default()
        });
        dispatcher.publish_subtitle_with_targets(
            subtitle(4, "microphone", "こんにちは"),
            true,
            vec!["zh-Hans".into(), "en".into()],
            "utterance-all-languages".into(),
        );
        for (target_language, text) in [("en", "Hello"), ("zh-Hans", "你好")] {
            dispatcher.translation_completed(
                4,
                SubtitleTranslation {
                    source_group: None,
                    text: text.into(),
                    source_language: Some("ja".into()),
                    target_language: target_language.into(),
                    provider: "local".into(),
                    model: None,
                    created_at: now_iso8601(),
                },
                target_language == "zh-Hans",
            );
        }

        let mut buffer = [0u8; 512];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
        let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("expected OSC message")
        };
        assert_eq!(
            message.args[0],
            OscType::String("こんにちは\n你好 / Hello".into())
        );
    }

    #[tokio::test]
    async fn config_change_discards_events_from_a_saturated_previous_generation() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let config = OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: false,
            preserve_original_text: true,
            translation_strategy: "preferred_only".into(),
            ..OscConfig::default()
        };
        let dispatcher = OscChatboxDispatcher::new(config.clone());

        // A current-thread Tokio test does not run the worker until this task yields,
        // so this fills the entire data channel before the configuration update.
        for id in 0..EVENT_QUEUE_CAPACITY as i64 {
            dispatcher.publish_subtitle(subtitle(id, "microphone", "stale"), false);
        }
        dispatcher.update_config(config);

        let received = tokio::time::timeout(Duration::from_millis(1_700), async {
            let mut buffer = [0u8; 512];
            receiver.recv_from(&mut buffer).await
        })
        .await;
        assert!(
            received.is_err(),
            "old-generation messages must be discarded"
        );
    }

    #[tokio::test]
    async fn mute_sync_fails_closed_and_clears_queued_messages() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dispatcher = OscChatboxDispatcher::new(OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: true,
            preserve_original_text: true,
            translation_strategy: "preferred_only".into(),
            ..OscConfig::default()
        });

        assert_eq!(dispatcher.queue_test(), Err("osc.blocked_mute_unknown"));
        dispatcher.update_mute_status(Some(false));
        dispatcher.publish_subtitle(subtitle(1, "microphone", "stale"), false);
        dispatcher.update_mute_status(Some(true));
        assert_eq!(dispatcher.queue_test(), Err("osc.blocked_vrchat_muted"));
        assert_eq!(dispatcher.status().send_gate, "blocked_vrchat_muted");

        let received = tokio::time::timeout(Duration::from_millis(250), async {
            let mut buffer = [0u8; 512];
            receiver.recv_from(&mut buffer).await
        })
        .await;
        assert!(received.is_err(), "muting must discard queued messages");
    }

    #[tokio::test]
    async fn dispatcher_applies_configured_osc_message_formats() {
        for (message_format, custom_format, expected) in [
            (
                ChatboxMessageFormat::SlashSeparated,
                None,
                "こんにちは / 你好",
            ),
            (
                ChatboxMessageFormat::Custom,
                Some("{translation} | {original}".into()),
                "你好 | こんにちは",
            ),
        ] {
            let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let dispatcher = OscChatboxDispatcher::new(OscConfig {
                enabled: true,
                port: receiver.local_addr().unwrap().port(),
                mute_sync_enabled: false,
                preserve_original_text: true,
                message_format,
                custom_format,
                ..OscConfig::default()
            });
            dispatcher.publish_subtitle(subtitle(10, "microphone", "こんにちは"), true);
            dispatcher.translation_completed(
                10,
                SubtitleTranslation {
                    source_group: None,
                    text: "你好".into(),
                    source_language: Some("ja".into()),
                    target_language: "zh-Hans".into(),
                    provider: "local".into(),
                    model: None,
                    created_at: now_iso8601(),
                },
                true,
            );
            let mut buffer = [0u8; 512];
            let (length, _) =
                tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
                    .await
                    .unwrap()
                    .unwrap();
            let (_, packet) = rosc::decoder::decode_udp(&buffer[..length]).unwrap();
            let OscPacket::Message(message) = packet else {
                panic!("expected OSC message")
            };
            assert_eq!(message.args[0], OscType::String(expected.into()));
        }
    }

    #[tokio::test]
    async fn recent_sent_echo_tracker_normalizes_and_consumes_once() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let dispatcher = OscChatboxDispatcher::new(OscConfig {
            enabled: true,
            port: receiver.local_addr().unwrap().port(),
            mute_sync_enabled: false,
            ..OscConfig::default()
        });

        dispatcher
            .send_manual(vec!["Hello\nWorld".into()])
            .await
            .unwrap();
        let mut buffer = [0u8; 512];
        let _ = tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
            .await
            .unwrap()
            .unwrap();

        assert!(!dispatcher.consume_recent_sent("Other message"));
        assert!(dispatcher.consume_recent_sent("  Hello\r\nWorld  "));
        assert!(!dispatcher.consume_recent_sent("Hello\nWorld"));
    }

    #[test]
    fn split_chunks_advance_on_configured_interval_with_rate_floor() {
        let now = Instant::now();
        let mut cfg = config_state();
        cfg.config.chunk_interval_seconds = 5;
        let mut state = OscWorkerState::new(cfg);

        let (responder, _rx) = oneshot::channel();
        reduce_received_event(
            &mut state,
            OscEvent::Manual {
                config_revision: 0,
                chunks: vec!["(1/2) first".into(), "(2/2) second".into()],
                responder,
            },
            now,
            Some("m-1".into()),
        );
        assert_eq!(send_next(&mut state, now), "(1/2) first");
        assert!(reduce_tick(&mut state, now + Duration::from_secs(4)).is_empty());
        assert_eq!(
            send_next(&mut state, now + Duration::from_secs(5)),
            "(2/2) second"
        );
        assert!(state.active_chunks.is_none());

        state.config.config.chunk_interval_seconds = 2;
        let (responder2, _rx2) = oneshot::channel();
        let t0 = now + Duration::from_secs(10);
        reduce_received_event(
            &mut state,
            OscEvent::Manual {
                config_revision: 0,
                chunks: vec!["(1/2) a".into(), "(2/2) b".into()],
                responder: responder2,
            },
            t0,
            Some("m-2".into()),
        );
        assert_eq!(send_next(&mut state, t0), "(1/2) a");
        assert!(reduce_tick(&mut state, t0 + Duration::from_millis(1_900)).is_empty());
        assert_eq!(
            send_next(&mut state, t0 + Duration::from_secs(2)),
            "(2/2) b"
        );
    }

    #[test]
    fn new_voice_message_interrupts_active_split_chunks() {
        let now = Instant::now();
        let mut cfg = config_state();
        cfg.config.chunk_interval_seconds = 5;
        let mut state = OscWorkerState::new(cfg);

        let (responder, _rx) = oneshot::channel();
        reduce_received_event(
            &mut state,
            OscEvent::Manual {
                config_revision: 0,
                chunks: vec!["(1/2) old".into(), "(2/2) old-tail".into()],
                responder,
            },
            now,
            Some("m-old".into()),
        );
        assert_eq!(send_next(&mut state, now), "(1/2) old");
        assert!(state.active_chunks.is_some());

        reduce_received_event(
            &mut state,
            OscEvent::Subtitle {
                generation: 0,
                message_id: "voice-1".into(),
                subtitle: subtitle(7, "microphone", "new voice"),
                wait_for_translation: false,
                target_languages: Vec::new(),
            },
            now + Duration::from_secs(2),
            None,
        );
        assert_eq!(
            send_next(&mut state, now + Duration::from_secs(2)),
            "new voice"
        );
        assert!(state.active_chunks.is_none());
    }
}
