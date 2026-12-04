use std::collections::VecDeque;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::asr::streaming::alignment;
use crate::config::AsrConfig;
use crate::models::{LiveTranslation, LiveTranslationPreview};
use crate::providers::SERVICE_GEMINI_LIVE_TRANSLATE;

use super::live_translation::{append_display_text, result};
use super::{CloudEvent, MAX_TRANSCRIPT_BYTES, service_settings};

const SETTLE: Duration = Duration::from_millis(800);
const TAIL_IDLE: Duration = Duration::from_millis(2500);
const COARSE_IDLE: Duration = Duration::from_secs(5);
const MAX_SYSTEM_INSTRUCTION_CHARS: usize = 2_000;

pub(super) fn setup(config: &AsrConfig, resumption_handle: Option<&str>) -> Result<Value, String> {
    let settings = service_settings(config, SERVICE_GEMINI_LIVE_TRANSLATE)?;
    let target = config
        .live_translation_target
        .as_deref()
        .ok_or("Select an automatic translation target for Gemini Live Translate")?;
    crate::providers::validate_live_translation_language(SERVICE_GEMINI_LIVE_TRANSLATE, target)?;

    let session_resumption = match resumption_handle
        .map(str::trim)
        .filter(|handle| !handle.is_empty())
    {
        Some(handle) => json!({ "handle": handle }),
        None => json!({}),
    };

    let mut setup = json!({
        "model": format!("models/{}", settings.model.trim().trim_start_matches("models/")),
        "inputAudioTranscription": {},
        "outputAudioTranscription": {},
        "contextWindowCompression": { "slidingWindow": {} },
        "sessionResumption": session_resumption,
        "realtimeInputConfig": {
            "activityHandling": "NO_INTERRUPTION",
            "automaticActivityDetection": {
                "endOfSpeechSensitivity": "END_SENSITIVITY_LOW",
                "silenceDurationMs": 800
            }
        },
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "translationConfig": {
                "targetLanguageCode": target,
                "echoTargetLanguage": false
            }
        }
    });

    if let Some(instruction) = build_system_instruction(config, &settings.context) {
        setup["systemInstruction"] = json!({ "parts": [{ "text": instruction }] });
    }

    Ok(json!({ "setup": setup }))
}

fn build_system_instruction(config: &AsrConfig, context: &str) -> Option<String> {
    let mut sections = Vec::new();
    let trimmed_context = context.trim();
    if !trimmed_context.is_empty() {
        sections.push(trimmed_context.to_owned());
    }

    let mut keep_terms = Vec::new();
    let mut glossary_pairs = Vec::new();
    for (source, target) in &config.live_translation_phrases {
        let source = source.trim();
        let target = target.trim();
        if source.is_empty() {
            continue;
        }
        if target.is_empty() || source == target {
            keep_terms.push(source.to_owned());
        } else {
            glossary_pairs.push(format!("{source} => {target}"));
        }
    }
    if !keep_terms.is_empty() {
        sections.push(format!(
            "Keep proper nouns accurate: {}",
            keep_terms.join(", ")
        ));
    }
    if !glossary_pairs.is_empty() {
        sections.push(format!("Glossary: {}", glossary_pairs.join("; ")));
    }

    if sections.is_empty() {
        return None;
    }
    let joined = sections.join("\n");
    let clipped: String = joined.chars().take(MAX_SYSTEM_INSTRUCTION_CHARS).collect();
    let clipped = clipped.trim();
    (!clipped.is_empty()).then(|| clipped.to_owned())
}

#[derive(Default)]
struct TranslatedLane {
    snapshot: Option<LiveTranslation>,
    input: String,
    output: String,
    language: Option<String>,
    last_input: Option<Instant>,
    last_output: Option<Instant>,
    turn_ended: bool,
    context: VecDeque<(String, String)>,
    last_committed: Option<LiveTranslation>,
    continuation_bytes: usize,
}

#[derive(Default)]
struct SourceOnlyLane {
    snapshot: Option<LiveTranslation>,
    input: String,
    language: Option<String>,
    last_input: Option<Instant>,
}

#[derive(Default)]
pub(super) struct State {
    translated: TranslatedLane,
    source_only: SourceOnlyLane,
    source_only_input: bool,
    source_only_active: bool,
    activity_count: u64,
}

impl State {
    pub(super) fn source_len(&self) -> usize {
        self.translated.input.len() + self.source_only.input.len()
    }

    pub(super) fn activity_count(&self) -> u64 {
        self.activity_count
    }

    fn active_preview(&self, mut event: Option<CloudEvent>) -> Option<CloudEvent> {
        let active = if self.source_only_active {
            self.source_only.snapshot.as_ref()
        } else {
            self.translated.snapshot.as_ref()
        };
        if let (Some(CloudEvent::LiveTranslation { snapshot, .. }), Some(active)) =
            (&mut event, active)
        {
            **snapshot = active.clone();
        }
        event
    }
}

pub(super) fn poll(config: &AsrConfig, state: &mut State) -> Option<CloudEvent> {
    let translated = state.translated.collect(config, false);
    let original = state.source_only.collect(config, false);
    state.active_preview(merge_events(translated, original))
}

pub(super) fn finish(config: &AsrConfig, state: &mut State) -> Option<CloudEvent> {
    let translated = state.translated.collect(config, true);
    let original = state.source_only.collect(config, true);
    let event = merge_events(translated, original);
    *state = State::default();
    event
}

pub(super) fn normalize_event(
    config: &AsrConfig,
    value: &Value,
    state: &mut State,
) -> Result<Option<CloudEvent>, String> {
    if let Some(error) = value.get("error") {
        return Err(error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Gemini Live Translate failed")
            .to_owned());
    }
    let Some(content) = value.get("serverContent") else {
        return Ok(None);
    };
    if content.get("interrupted").and_then(Value::as_bool) == Some(true) {
        tracing::debug!(
            "Gemini Live Translate received serverContent.interrupted; preserving buffered text"
        );
    }

    let input = content.get("inputTranscription");
    let output = content.get("outputTranscription");
    let text = input
        .and_then(|v| v.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let translation = output
        .and_then(|v| v.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("");

    if !text.is_empty() || !translation.is_empty() {
        state.activity_count = state.activity_count.saturating_add(1);
    }

    let language = input
        .and_then(|v| v.get("languageCode"))
        .and_then(Value::as_str)
        .or_else(|| config.single_fallback_language())
        .or(if state.source_only_input {
            state.source_only.language.as_deref()
        } else {
            state.translated.language.as_deref()
        })
        .map(str::to_owned);

    let source_only = translation.is_empty()
        && language
            .as_deref()
            .zip(config.live_translation_target.as_deref())
            .is_some_and(|(source, target)| {
                crate::providers::same_live_translation_language(source, target)
            });

    let mut event = None;
    if !text.is_empty() {
        state.source_only_input = source_only;
        state.source_only_active = source_only;
        if !source_only {
            event = state.source_only.collect(config, true);
            state.translated.language = language.clone();
        } else {
            state.source_only.language = language;
        }
    } else if !translation.is_empty() {
        state.source_only_active = false;
    }

    if (!source_only && !text.is_empty()) || !translation.is_empty() {
        let translated = state.translated.append_delta(
            config,
            if source_only { "" } else { text },
            translation,
        )?;
        event = merge_events(event, translated);
    }

    if source_only && !text.is_empty() {
        let original = state.source_only.append_delta(config, text)?;
        event = merge_events(event, original);
    }

    let turn_ended = content["turnComplete"].as_bool() == Some(true)
        || content["generationComplete"].as_bool() == Some(true)
        || input.and_then(|v| v["finished"].as_bool()) == Some(true);
    if turn_ended {
        let tail = state.source_only.collect(config, true);
        event = merge_events(event, tail);
        if !state.translated.input.trim().is_empty() || !state.translated.output.trim().is_empty() {
            state.translated.turn_ended = true;
        }
    }

    Ok(state.active_preview(event))
}

impl TranslatedLane {
    fn append_delta(
        &mut self,
        config: &AsrConfig,
        text: &str,
        translation: &str,
    ) -> Result<Option<CloudEvent>, String> {
        if self.input.len() + text.len() > MAX_TRANSCRIPT_BYTES
            || self.output.len() + translation.len() > MAX_TRANSCRIPT_BYTES
        {
            return Err("Live translation transcript limit reached; restart recognition".into());
        }
        if text.is_empty()
            && !translation.is_empty()
            && self.input.trim().is_empty()
            && let Some(previous) = &self.last_committed
        {
            let continuation_bytes = self.output.len() + translation.len();
            if previous.translation.len() + continuation_bytes > MAX_TRANSCRIPT_BYTES {
                return Err(
                    "Live translation transcript limit reached; restart recognition".into(),
                );
            }
            self.continuation_bytes = continuation_bytes;
        }
        let now = Instant::now();
        if !text.is_empty() {
            self.last_input = Some(now);
            self.turn_ended = false;
        }
        if !translation.is_empty() {
            self.last_output = Some(now);
            self.turn_ended = false;
        }
        let snapshot = ensure_snapshot(&mut self.snapshot, config);
        snapshot.language = self.language.clone();
        self.input.push_str(text);
        self.output.push_str(translation);
        Ok(self.collect(config, false))
    }

    fn collect(&mut self, config: &AsrConfig, flush: bool) -> Option<CloudEvent> {
        let mut snapshot = self.snapshot.clone()?;
        snapshot.language = self.language.clone();
        let settled = |last: Option<Instant>, delay| last.is_some_and(|t| t.elapsed() >= delay);

        let mut translations = Vec::new();
        if self.continuation_bytes > 0
            && (flush || !self.input.trim().is_empty() || settled(self.last_output, SETTLE))
        {
            let end = std::mem::take(&mut self.continuation_bytes);
            let continuation: String = self.output.drain(..end).collect();
            if let Some(previous) = &mut self.last_committed {
                previous.translation.push_str(&continuation);
                if let Some(context) = self.context.back_mut() {
                    context.1 = previous.translation.clone();
                }
                translations.push(result(config, previous.clone(), false));
            }
        }

        let idle = settled(self.last_input, TAIL_IDLE) && settled(self.last_output, TAIL_IDLE);
        let turn_settled = self.turn_ended
            && settled(self.last_input, SETTLE)
            && settled(self.last_output, SETTLE);
        let unpunctuated = alignment::sentences(&self.input).is_empty()
            && alignment::sentences(&self.output).is_empty();

        let mut cuts = if settled(self.last_output, SETTLE) || turn_settled {
            alignment::align(
                &self.input,
                &self.output,
                &self.context.iter().cloned().collect::<Vec<_>>(),
                (idle && unpunctuated) || turn_settled,
            )
        } else {
            Vec::new()
        };

        if !self.input.trim().is_empty()
            && !self.output.trim().is_empty()
            && settled(self.last_input, COARSE_IDLE)
            && settled(self.last_output, COARSE_IDLE)
        {
            cuts = vec![(self.input.len(), self.output.len())];
        }

        if (flush || self.input.len() + self.output.len() >= MAX_TRANSCRIPT_BYTES / 2)
            && !self.input.trim().is_empty()
        {
            cuts.clear();
            cuts.push((self.input.len(), self.output.len()));
        }

        let mut completed = Vec::new();
        let (mut source_start, mut target_start) = (0, 0);
        for &(source_end, target_end) in &cuts {
            let mut source = snapshot.clone();
            source.utterance_id = format!("live-source-{}", uuid::Uuid::new_v4());
            source.text = self.input[source_start..source_end].to_owned();
            source.translation.clear();
            if !source.text.trim().is_empty() {
                completed.push(result(config, source.clone(), true));
                source.translation = self.output[target_start..target_end].to_owned();
                self.context
                    .push_back((source.text.clone(), source.translation.clone()));
                while self.context.len() > 2 {
                    self.context.pop_front();
                }
                self.last_committed = Some(source.clone());
                translations.push(result(config, source, false));
            }
            source_start = source_end;
            target_start = target_end;
        }
        self.input.drain(..source_start);
        self.output.drain(..target_start);
        if !cuts.is_empty() && self.input.trim().is_empty() && self.output.trim().is_empty() {
            self.turn_ended = false;
        }

        if flush
            && self.input.trim().is_empty()
            && !self.output.trim().is_empty()
            && let Some(previous) = &mut self.last_committed
        {
            previous
                .translation
                .push_str(&std::mem::take(&mut self.output));
            translations.push(result(config, previous.clone(), false));
        }

        finalize_snapshot(
            &mut self.snapshot,
            snapshot,
            &self.input,
            &self.output,
            flush,
            completed,
            translations,
        )
    }
}

impl SourceOnlyLane {
    fn append_delta(
        &mut self,
        config: &AsrConfig,
        text: &str,
    ) -> Result<Option<CloudEvent>, String> {
        if self.input.len() + text.len() > MAX_TRANSCRIPT_BYTES {
            return Err("Live translation transcript limit reached; restart recognition".into());
        }
        self.last_input = Some(Instant::now());
        let snapshot = ensure_snapshot(&mut self.snapshot, config);
        snapshot.language = self.language.clone();
        self.input.push_str(text);
        Ok(self.collect(config, false))
    }

    fn collect(&mut self, config: &AsrConfig, flush: bool) -> Option<CloudEvent> {
        let mut snapshot = self.snapshot.clone()?;
        snapshot.language = self.language.clone();
        let settled = |last: Option<Instant>, delay| last.is_some_and(|t| t.elapsed() >= delay);

        let boundary = alignment::sentences(&self.input)
            .last()
            .copied()
            .unwrap_or(0);
        let has_lookahead = boundary > 0 && boundary < self.input.trim_end().len();
        let source_end = if flush || self.input.len() >= MAX_TRANSCRIPT_BYTES / 2 {
            self.input.len()
        } else if has_lookahead || settled(self.last_input, SETTLE) {
            if settled(self.last_input, TAIL_IDLE) {
                self.input.len()
            } else {
                boundary
            }
        } else {
            0
        };

        let mut completed = Vec::new();
        if source_end > 0 {
            let chunk = self.input.drain(..source_end).collect::<String>();
            if !chunk.trim().is_empty() {
                let mut source = snapshot.clone();
                source.utterance_id = format!("live-source-{}", uuid::Uuid::new_v4());
                source.text = chunk;
                source.translation.clear();
                completed.push(result(config, source, false));
            }
        }

        finalize_snapshot(
            &mut self.snapshot,
            snapshot,
            &self.input,
            "",
            flush,
            completed,
            Vec::new(),
        )
    }
}

fn ensure_snapshot<'a>(
    slot: &'a mut Option<LiveTranslation>,
    config: &AsrConfig,
) -> &'a mut LiveTranslation {
    let snapshot = slot.get_or_insert_with(|| LiveTranslation {
        source_utterance_id: None,
        completed_original: None,
        conversation_preview: None,
        speaker: None,
        utterance_id: format!("live-{}", uuid::Uuid::new_v4()),
        text: String::new(),
        language: None,
        translation: String::new(),
        target_language: config.live_translation_target.clone().unwrap_or_default(),
    });
    if snapshot.text.is_empty() && snapshot.translation.is_empty() {
        snapshot.utterance_id = format!("live-{}", uuid::Uuid::new_v4());
    }
    snapshot
}

fn finalize_snapshot(
    slot: &mut Option<LiveTranslation>,
    mut snapshot: LiveTranslation,
    input: &str,
    output: &str,
    flush: bool,
    completed: Vec<crate::asr::streaming::LiveTranslationResult>,
    translations: Vec<crate::asr::streaming::LiveTranslationResult>,
) -> Option<CloudEvent> {
    snapshot.text.clear();
    snapshot.translation.clear();
    snapshot.conversation_preview = None;
    if !flush && (!input.is_empty() || !output.is_empty()) {
        snapshot.conversation_preview = Some(LiveTranslationPreview {
            text: input.to_owned(),
            translation: output.to_owned(),
        });
        append_display_text(&mut snapshot.text, input);
        append_display_text(&mut snapshot.translation, output);
    }
    let changed = slot.as_ref() != Some(&snapshot);
    let finished_preview_ids = if snapshot.text.is_empty()
        && snapshot.translation.is_empty()
        && slot
            .as_ref()
            .is_some_and(|prev| !prev.text.is_empty() || !prev.translation.is_empty())
    {
        vec![snapshot.utterance_id.clone()]
    } else {
        Vec::new()
    };
    *slot = Some(snapshot.clone());
    (!completed.is_empty()
        || !translations.is_empty()
        || !finished_preview_ids.is_empty()
        || changed)
        .then_some(CloudEvent::LiveTranslation {
            service: SERVICE_GEMINI_LIVE_TRANSLATE.into(),
            snapshot: Box::new(snapshot),
            completed,
            translations,
            finished_preview_ids,
        })
}

fn merge_events(before: Option<CloudEvent>, next: Option<CloudEvent>) -> Option<CloudEvent> {
    match (before, next) {
        (
            Some(CloudEvent::LiveTranslation {
                completed: mut before_completed,
                translations: mut before_translations,
                finished_preview_ids: mut before_finished,
                ..
            }),
            Some(CloudEvent::LiveTranslation {
                service,
                snapshot,
                completed,
                translations,
                finished_preview_ids,
            }),
        ) => {
            before_completed.extend(completed);
            before_translations.extend(translations);
            before_finished.extend(finished_preview_ids);
            Some(CloudEvent::LiveTranslation {
                service,
                snapshot,
                completed: before_completed,
                translations: before_translations,
                finished_preview_ids: before_finished,
            })
        }
        (before, next) => next.or(before),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AsrConfig {
        AsrConfig {
            backend: SERVICE_GEMINI_LIVE_TRANSLATE.into(),
            live_translation_target: Some("zh-Hant".into()),
            ..Default::default()
        }
    }

    #[test]
    fn setup_builds_gemini4_config_with_enhancements_and_custom_model() {
        let mut cfg = config();
        cfg.service_settings
            .get_mut(SERVICE_GEMINI_LIVE_TRANSLATE)
            .unwrap()
            .context = "VRChat room".into();
        cfg.live_translation_phrases
            .insert("Alice".into(), "アリス".into());
        cfg.live_translation_phrases
            .insert("Bob".into(), "Bob".into());

        let value = setup(&cfg, Some("resume-tok")).unwrap();
        assert_eq!(
            value.pointer("/setup/model"),
            Some(&json!("models/gemini-4-live-translate"))
        );
        assert_eq!(
            value.pointer("/setup/contextWindowCompression/slidingWindow"),
            Some(&json!({}))
        );
        assert_eq!(
            value.pointer("/setup/sessionResumption/handle"),
            Some(&json!("resume-tok"))
        );
        assert_eq!(
            value.pointer("/setup/realtimeInputConfig/activityHandling"),
            Some(&json!("NO_INTERRUPTION"))
        );
        let instruction = value
            .pointer("/setup/systemInstruction/parts/0/text")
            .and_then(Value::as_str)
            .unwrap();
        assert!(instruction.contains("VRChat room"));
        assert!(instruction.contains("Alice => アリス"));
        assert!(instruction.contains("Bob"));

        cfg.service_settings
            .get_mut(SERVICE_GEMINI_LIVE_TRANSLATE)
            .unwrap()
            .model = "custom-gemini-live".into();
        let custom = setup(&cfg, None).unwrap();
        assert_eq!(
            custom.pointer("/setup/model"),
            Some(&json!("models/custom-gemini-live"))
        );
        assert_eq!(custom.pointer("/setup/sessionResumption"), Some(&json!({})));
        assert!(setup(&AsrConfig::default(), None).is_err());
    }

    #[test]
    fn interrupted_retains_buffered_text_without_failing() {
        let mut state = State::default();
        normalize_event(
            &config(),
            &json!({"serverContent": {
                "inputTranscription": {"text": "Hello", "languageCode": "en"},
                "outputTranscription": {"text": "你好"}
            }}),
            &mut state,
        )
        .unwrap();
        let event = normalize_event(
            &config(),
            &json!({"serverContent": {
                "interrupted": true,
                "outputTranscription": {"text": "世界"}
            }}),
            &mut state,
        )
        .unwrap();
        assert!(matches!(event, Some(CloudEvent::LiveTranslation { .. })));
        let CloudEvent::LiveTranslation {
            completed,
            translations,
            ..
        } = finish(&config(), &mut state).unwrap()
        else {
            panic!()
        };
        assert_eq!(completed[0].transcript.text, "Hello");
        assert_eq!(translations[0].transcript.translation, "你好世界");
    }

    #[test]
    fn conversation_preview_keeps_full_text_while_vr_snapshot_is_bounded() {
        let mut state = State::default();
        let original = "word ".repeat(60);
        let translated = "文字".repeat(120);
        let Some(CloudEvent::LiveTranslation { snapshot, .. }) = normalize_event(
            &config(),
            &json!({"serverContent": {
                "inputTranscription": {"text": original, "languageCode": "en"},
                "outputTranscription": {"text": translated}
            }}),
            &mut state,
        )
        .unwrap() else {
            panic!()
        };
        assert!(snapshot.text.chars().count() <= super::super::live_translation::MAX_DISPLAY_CHARS);
        let preview = snapshot.conversation_preview.as_ref().unwrap();
        assert_eq!(preview.text, original);
        assert_eq!(preview.translation, translated);
    }

    #[test]
    fn audio_and_turn_markers_do_not_drop_or_finalize_text() {
        let mut state = State::default();
        let first = normalize_event(
            &config(),
            &json!({"serverContent": {
                "modelTurn": {"parts": [{"inlineData": {"data": "AA=="}}]},
                "outputTranscription": {"text": "你好"}, "turnComplete": true
            }}),
            &mut state,
        )
        .unwrap()
        .unwrap();
        let CloudEvent::LiveTranslation {
            snapshot: first, ..
        } = first
        else {
            panic!("expected snapshot")
        };
        assert_eq!(first.translation, "你好");
        assert!(first.text.is_empty());
        let second = normalize_event(
            &config(),
            &json!({"serverContent": {
                "inputTranscription": {"text": "hello hello", "languageCode": "en"}
            }}),
            &mut state,
        )
        .unwrap()
        .unwrap();
        let CloudEvent::LiveTranslation {
            snapshot: second, ..
        } = second
        else {
            panic!("expected snapshot")
        };
        assert_eq!(first.utterance_id, second.utterance_id);
        assert_eq!(second.text, "hello hello");
        assert_eq!(second.translation, "你好");
        assert!(
            normalize_event(
                &config(),
                &json!({"serverContent": {"generationComplete": true}}),
                &mut state
            )
            .unwrap()
            .is_none()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn same_language_completes_before_close_and_language_changes_keep_the_old_source() {
        let mut state = State::default();
        normalize_event(
            &config(),
            &json!({"serverContent":{"inputTranscription":{"text":"你好", "languageCode":"zh-Hant"}}}),
            &mut state,
        )
        .unwrap();
        let Some(CloudEvent::LiveTranslation {
            completed,
            translations,
            ..
        }) = normalize_event(
            &config(),
            &json!({"serverContent":{"turnComplete":true}}),
            &mut state,
        )
        .unwrap()
        else {
            panic!()
        };
        assert_eq!(completed[0].transcript.text, "你好");
        assert!(!completed[0].pending);
        assert!(translations.is_empty());
        normalize_event(
            &config(),
            &json!({"serverContent":{"inputTranscription":{"text":"再见", "languageCode":"zh-Hant"}}}),
            &mut state,
        )
        .unwrap();
        let Some(CloudEvent::LiveTranslation {
            completed,
            snapshot,
            ..
        }) = normalize_event(
            &config(),
            &json!({"serverContent":{"inputTranscription":{"text":"Hello.", "languageCode":"en"}}}),
            &mut state,
        )
        .unwrap()
        else {
            panic!()
        };
        assert_eq!(completed[0].transcript.text, "再见");
        assert_eq!(completed[0].transcript.language.as_deref(), Some("zh-Hant"));
        assert_eq!(snapshot.text, "Hello.");
        assert_eq!(snapshot.language.as_deref(), Some("en"));
    }

    #[tokio::test(start_paused = true)]
    async fn language_switches_retire_every_preview_even_when_the_snapshot_is_replaced() {
        let config = config();
        let mut state = State::default();
        let mut active = std::collections::HashSet::new();
        let mut cancellations = 0;
        let mut collect = |event: CloudEvent| {
            let CloudEvent::LiveTranslation {
                snapshot,
                finished_preview_ids,
                ..
            } = event
            else {
                panic!()
            };
            for id in finished_preview_ids {
                assert_ne!(id, snapshot.utterance_id);
                assert!(active.remove(&id));
                cancellations += 1;
            }
            if !snapshot.text.is_empty() || !snapshot.translation.is_empty() {
                active.insert(snapshot.utterance_id);
            }
            assert!(active.len() <= 2);
        };
        for _ in 0..100 {
            for message in [
                json!({"serverContent":{"inputTranscription":{"text":"你好。","languageCode":"zh-Hant"}}}),
                json!({"serverContent":{"inputTranscription":{"text":"Hello.","languageCode":"en"}}}),
            ] {
                collect(
                    normalize_event(&config, &message, &mut state)
                        .unwrap()
                        .unwrap(),
                );
            }
        }
        assert_eq!(cancellations, 100);
        let Some(CloudEvent::LiveTranslation {
            finished_preview_ids,
            ..
        }) = finish(&config, &mut state)
        else {
            panic!()
        };
        for id in finished_preview_ids {
            assert!(active.remove(&id));
        }
        assert!(active.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn source_only_continuations_without_language_codes_stay_separate() {
        let mut state = State::default();
        normalize_event(
            &config(),
            &json!({"serverContent":{"inputTranscription":{"text":"Hello.", "languageCode":"en"}}}),
            &mut state,
        )
        .unwrap();
        normalize_event(
            &config(),
            &json!({"serverContent":{"inputTranscription":{"text":"你好", "languageCode":"zh-Hant"}}}),
            &mut state,
        )
        .unwrap();
        normalize_event(
            &config(),
            &json!({"serverContent":{"outputTranscription":{"text":"哈囉。"}}}),
            &mut state,
        )
        .unwrap();
        let Some(CloudEvent::LiveTranslation { completed, .. }) = normalize_event(
            &config(),
            &json!({"serverContent":{"inputTranscription":{"text":"朋友"}, "turnComplete":true}}),
            &mut state,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(completed[0].transcript.text, "你好朋友");
        assert_eq!(completed[0].transcript.language.as_deref(), Some("zh-Hant"));
        let Some(CloudEvent::LiveTranslation { completed, .. }) = finish(&config(), &mut state)
        else {
            panic!()
        };
        assert_eq!(completed[0].transcript.text, "Hello.");
        assert_eq!(completed[0].transcript.language.as_deref(), Some("en"));
    }
}
