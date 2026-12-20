use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use crate::chatbox::{ChatboxMessageFormat, ChatboxTranslationOrigin};
use crate::config::OscConfig;
use crate::models::{Subtitle, SubtitleTranslation};

use super::ManualSendError;
use super::message::{
    all_targets_resolved, format_chatbox_preview, select_translation_target, selected_original,
    selected_translation, selected_translation_text,
};

pub(super) const TRANSLATION_GRACE: Duration = Duration::from_millis(1_200);
pub(super) const SEND_INTERVAL: Duration = Duration::from_millis(1_500);
pub(super) const LATE_TRANSLATION_TTL: Duration = Duration::from_secs(30);
pub(super) const DISPLAY_QUEUE_CAPACITY: usize = 4;

pub(super) enum OscEvent {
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
pub(super) struct OscConfigState {
    pub(super) config: OscConfig,
    pub(super) config_revision: u64,
    pub(super) automatic_revision: u64,
    pub(super) send_gate: SendGate,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SendGate {
    Open,
    VrchatMuted,
    MuteUnknown,
}

impl SendGate {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::VrchatMuted => "blocked_vrchat_muted",
            Self::MuteUnknown => "blocked_mute_unknown",
        }
    }

    pub(super) fn error_code(self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::VrchatMuted => Some("osc.blocked_vrchat_muted"),
            Self::MuteUnknown => Some("osc.blocked_mute_unknown"),
        }
    }
}

pub(super) struct PendingMessage {
    pub(super) message_id: String,
    pub(super) subtitle_id: Option<i64>,
    pub(super) original: String,
    pub(super) preferred_target: Option<String>,
    pub(super) desired_target: Option<String>,
    pub(super) translations: HashMap<String, String>,
    pub(super) translation_origins: HashMap<String, ChatboxTranslationOrigin>,
    pub(super) translation_originals: HashMap<String, String>,
    pub(super) completed_targets: Vec<String>,
    pub(super) expected_targets: Vec<String>,
    pub(super) failed_targets: HashSet<String>,
    pub(super) rendered_chunks: Option<Vec<String>>,
    pub(super) ready_at: Instant,
    pub(super) responder: Option<oneshot::Sender<Result<String, ManualSendError>>>,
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

pub(super) struct SentMessage {
    pub(super) message: PendingMessage,
    pub(super) sent_at: Instant,
}

pub(super) struct ActiveChunkSequence {
    message_id: String,
    is_manual: bool,
    remaining: VecDeque<String>,
    next_send_at: Instant,
}

pub(super) struct OscWorkerState {
    pub(super) config: OscConfigState,
    pub(super) queue: VecDeque<PendingMessage>,
    pub(super) active_chunks: Option<ActiveChunkSequence>,
    pub(super) current_sent: Option<SentMessage>,
    pub(super) last_send: Option<Instant>,
    round_robin_index: usize,
}

impl OscWorkerState {
    pub(super) fn new(config: OscConfigState) -> Self {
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

pub(super) enum OscWorkerInput {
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

pub(super) struct OscSendRequest {
    pub(super) message: PendingMessage,
    pub(super) rendered_text: String,
    pub(super) history_text: String,
    pub(super) remaining_chunks: VecDeque<String>,
    pub(super) is_manual: bool,
    pub(super) is_continuation: bool,
    pub(super) truncated: bool,
    pub(super) port: u16,
    pub(super) preserve_original_text: bool,
    pub(super) message_format: ChatboxMessageFormat,
    pub(super) custom_format: Option<String>,
    pub(super) translation_strategy: String,
}

impl OscSendRequest {
    pub(super) fn is_manual(&self) -> bool {
        self.is_manual
    }
}

pub(super) enum OscSendOutcome {
    Sent { sent_at: String },
    Failed(String),
}

pub(super) enum OscEffect {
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

pub(super) fn reduce_osc_event(
    state: &mut OscWorkerState,
    input: OscWorkerInput,
) -> Vec<OscEffect> {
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

pub(super) fn reduce_received_event(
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

pub(super) fn reduce_translation_completed(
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

pub(super) fn reduce_tick(state: &mut OscWorkerState, now: Instant) -> Vec<OscEffect> {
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

pub(super) fn reduce_send_completed(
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

pub(super) fn enqueue_pending(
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

pub(super) fn next_tick_deadline(state: &OscWorkerState) -> Option<Instant> {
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
