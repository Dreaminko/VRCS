use std::collections::{HashMap, HashSet, VecDeque};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use rosc::{OscPacket, OscType};
use tokio::net::UdpSocket;
use tokio::sync::oneshot;

use crate::chatbox::{ChatboxMessageFormat, ChatboxTranslationOrigin};
use crate::config::OscConfig;
use crate::models::{Subtitle, SubtitleTranslation, now_iso8601};

use super::message::{
    CHATBOX_LIMIT, all_targets_resolved, format_chatbox, select_translation_target,
    selected_target_language, selected_translation_text,
};
use super::reducer::{
    DISPLAY_QUEUE_CAPACITY, LATE_TRANSLATION_TTL, OscConfigState, OscEffect, OscEvent,
    OscSendOutcome, OscSendRequest, OscWorkerInput, OscWorkerState, PendingMessage, SEND_INTERVAL,
    SendGate, SentMessage, TRANSLATION_GRACE, enqueue_pending, reduce_osc_event,
    reduce_received_event, reduce_send_completed, reduce_tick, reduce_translation_completed,
};
use super::transport::{CHATBOX_ADDRESS, send_chatbox};
use super::{EVENT_QUEUE_CAPACITY, OscChatboxDispatcher};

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
    let effects =
        reduce_translation_completed(&mut state, 1, translation("en", "Hello"), true, first_send);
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
    let send = tokio::spawn(async move { dispatcher.send_manual(vec!["手动消息".into()]).await });

    let mut buffer = [0u8; 512];
    let (length, _) = tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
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
    let (length, _) = tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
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
    let (length, _) = tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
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
    let (length, _) = tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buffer))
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
