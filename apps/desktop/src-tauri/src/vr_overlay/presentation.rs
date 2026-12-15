use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use vrcs_core::{
    PresentationEvent, Subtitle, SubtitleTranslation, VrOverlayHeadsetConfig, VrOverlayWristConfig,
    same_translation_language,
};

#[derive(Debug, Clone, PartialEq)]
pub struct PresentationFrame {
    pub content: PresentationContent,
    pub opacity: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PresentationContent {
    Headset(Vec<WristMessage>),
    #[cfg(any(windows, linux_vr, test))]
    Wrist(Vec<WristMessage>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct WristMessage {
    pub speaker: Option<String>,
    pub text: String,
    pub side: MessageSide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<CaptionOriginal>,
}

/// Unformatted source data lets every surface use the same visibility and
/// language-detection rules, even when the caption shows translations only.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct CaptionOriginal {
    pub source: String,
    pub track_id: Option<String>,
    pub text: String,
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_language: Option<String>,
    pub translation_sources: Vec<String>,
    pub live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageSide {
    Left,
    Right,
}

impl PresentationFrame {
    pub fn headset(text: impl Into<String>, opacity: f32) -> Self {
        Self {
            content: PresentationContent::Headset(vec![WristMessage {
                text: text.into(),
                side: MessageSide::Left,
                speaker: None,
                original: None,
            }]),
            opacity,
        }
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn wrist(messages: Vec<WristMessage>) -> Self {
        Self {
            content: PresentationContent::Wrist(messages),
            opacity: 1.0,
        }
    }
}

#[derive(Debug, Clone)]
struct PresentationItem {
    utterance_id: Option<String>,
    source_utterance_id: Option<String>,
    subtitle_id: Option<i64>,
    speaker: Option<vrcs_core::SpeakerIdentity>,
    source: String,
    language: Option<String>,
    translation_sources: BTreeMap<String, String>,
    original: String,
    visibility_original: Option<String>,
    translations: Vec<PresentationTranslation>,
    expires_at: Instant,
}

#[derive(Debug, Clone)]
struct PresentationTranslation {
    original: Option<String>,
    target_language: String,
    text: String,
    preferred: bool,
}

const MAX_TERMINATED_UTTERANCES: usize = 1_024;
// Keep enough candidates to fill the wrist after filtering, without sending
// an entire conversation into rendering on every streaming update.
const MAX_WRIST_CANDIDATES: usize = 128;

#[derive(Default)]
struct TerminatedUtterances(VecDeque<(String, String)>);

impl TerminatedUtterances {
    fn contains(&self, source: &str, utterance_id: &str) -> bool {
        self.0
            .iter()
            .any(|key| key.0 == source && key.1 == utterance_id)
    }

    fn remember(&mut self, source: &str, utterance_id: &str) {
        if self.contains(source, utterance_id) {
            return;
        }
        self.0.push_back((source.into(), utterance_id.into()));
        if self.0.len() > MAX_TERMINATED_UTTERANCES {
            self.0.pop_front();
        }
    }

    fn reset_source(&mut self, source: &str) {
        self.0.retain(|key| key.0 != source);
    }
}

#[derive(Default)]
pub struct HeadsetPresentation {
    recent: VecDeque<PresentationItem>,
    partials: VecDeque<PresentationItem>,
    player_limit: Option<usize>,
    terminated: TerminatedUtterances,
    revision: u64,
}

impl HeadsetPresentation {
    #[cfg(any(windows, linux_vr, test))]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn next_change(&self, now: Instant, config: &VrOverlayHeadsetConfig) -> Option<Instant> {
        self.recent
            .iter()
            .chain(self.partials.iter())
            .filter(|item| {
                source_enabled(&item.source, config)
                    && fade_opacity(now, item.expires_at, config.fade_seconds).is_some()
            })
            .map(|item| {
                if now <= item.expires_at {
                    item.expires_at
                } else {
                    now
                }
            })
            .min()
    }

    pub fn set_player_limit(&mut self, limit: Option<usize>) {
        if self.player_limit != limit {
            self.player_limit = limit;
            self.revision = self.revision.wrapping_add(1);
        }
    }
    pub fn apply(
        &mut self,
        event: PresentationEvent,
        now: Instant,
        config: &VrOverlayHeadsetConfig,
    ) {
        match event {
            PresentationEvent::SpeakerUpdated { speaker } => {
                if update_speaker(
                    self.recent.iter_mut().chain(self.partials.iter_mut()),
                    &speaker,
                ) {
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::LiveTranslationUpdated { source, snapshot }
                if (config.show_partials || config.show_translation_partials)
                    && source_enabled(&source, config)
                    && !self.terminated.contains(&source, &snapshot.utterance_id) =>
            {
                let mut item = item_from_partial(
                    snapshot.utterance_id,
                    source,
                    snapshot.completed_original.unwrap_or(snapshot.text),
                    snapshot.language,
                    expiry(now, config.display_seconds),
                );
                item.speaker = snapshot.speaker;
                item.visibility_original =
                    snapshot.conversation_preview.map(|preview| preview.text);
                item.source_utterance_id = snapshot.source_utterance_id;
                if config.show_translation_partials && !snapshot.translation.is_empty() {
                    item.translations.push(PresentationTranslation {
                        original: None,
                        target_language: snapshot.target_language,
                        text: snapshot.translation,
                        preferred: true,
                    });
                }
                upsert_partial(&mut self.partials, item);
                self.revision = self.revision.wrapping_add(1);
            }
            PresentationEvent::RecognitionPartial {
                utterance_id,
                source,
                text,
                language,
                speaker,
            } if config.show_partials
                && source_enabled(&source, config)
                && !text.trim().is_empty()
                && !self.terminated.contains(&source, &utterance_id) =>
            {
                let mut item = item_from_partial(
                    utterance_id,
                    source,
                    text,
                    language,
                    expiry(now, config.display_seconds),
                );
                item.speaker = speaker;
                upsert_partial(&mut self.partials, item);
                self.revision = self.revision.wrapping_add(1);
            }
            PresentationEvent::RecognitionCancelled {
                utterance_id,
                source,
            } => {
                let previous = self.partials.len();
                self.terminated.remember(&source, &utterance_id);
                self.partials.retain(|item| {
                    item.source != source || item.utterance_id.as_deref() != Some(&utterance_id)
                });
                if self.partials.len() != previous {
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::RecognitionReset { source } => {
                let previous = self.partials.len();
                self.terminated.reset_source(&source);
                self.partials.retain(|item| item.source != source);
                if self.partials.len() != previous {
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::Final {
                utterance_id,
                subtitle,
            } => {
                let previous_partials = self.partials.len();
                if let Some(utterance_id) = utterance_id.as_deref() {
                    self.terminated.remember(&subtitle.source, utterance_id);
                    self.partials.retain(|item| {
                        item.source != subtitle.source
                            || item.utterance_id.as_deref() != Some(utterance_id)
                    });
                }
                if source_enabled(&subtitle.source, config) {
                    self.recent.push_back(item_from_subtitle(
                        subtitle,
                        utterance_id,
                        expiry(now, config.display_seconds),
                    ));
                    while self.recent.len() > MAX_TERMINATED_UTTERANCES {
                        self.recent.pop_front();
                    }
                    self.revision = self.revision.wrapping_add(1);
                } else if self.partials.len() != previous_partials {
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::TranslationPartial {
                subtitle_id,
                text,
                target_language,
                preferred,
            } if config.show_translation_partials => {
                if let Some(item) = self
                    .recent
                    .iter_mut()
                    .find(|item| item.subtitle_id == Some(subtitle_id))
                    && update_translation(item, target_language, text, preferred)
                {
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::TranslationCompleted {
                subtitle_id,
                translation,
                preferred,
            } => {
                if let Some(item) = self
                    .recent
                    .iter_mut()
                    .find(|item| item.subtitle_id == Some(subtitle_id))
                {
                    if update_completed_translation(item, translation, preferred) {
                        item.expires_at = expiry(now, config.display_seconds);
                    }
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::TranslationsReplaced {
                subtitle_id,
                translations,
            } => {
                if let Some(item) = self
                    .recent
                    .iter_mut()
                    .find(|item| item.subtitle_id == Some(subtitle_id))
                {
                    if replace_completed_translations(item, translations) {
                        item.expires_at = expiry(now, config.display_seconds);
                    }
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            _ => {}
        }
    }

    pub fn set_show_partials(&mut self, enabled: bool) {
        if !enabled && !self.partials.is_empty() {
            self.partials.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }

    #[cfg(test)]
    pub fn frame(
        &self,
        now: Instant,
        config: &VrOverlayHeadsetConfig,
    ) -> Option<PresentationFrame> {
        self.frame_with_translation_display(now, config, "all_languages")
    }

    pub fn frame_with_translation_display(
        &self,
        now: Instant,
        config: &VrOverlayHeadsetConfig,
        translation_display: &str,
    ) -> Option<PresentationFrame> {
        // One latest caption per source/track. A preview replaces only its own
        // lane, so another player's update, completion or cancellation is isolated.
        let mut lanes: Vec<(&PresentationItem, Option<&PresentationItem>, bool)> = Vec::new();
        for item in self.recent.iter().filter(|item| {
            source_enabled(&item.source, config)
                && fade_opacity(now, item.expires_at, config.fade_seconds).is_some()
        }) {
            // Unlimited candidates are filtered and capped by the shared
            // caption visibility policy. Keep older visible languages available as well.
            if self.player_limit == Some(0) {
                lanes.push((item, None, false));
                continue;
            }
            if let Some(lane) = lanes
                .iter_mut()
                .find(|(previous, _, _)| same_lane(previous, item))
            {
                *lane = (item, None, false);
            } else {
                lanes.push((item, None, false));
            }
        }
        for item in self.partials.iter().filter(|item| {
            source_enabled(&item.source, config)
                && fade_opacity(now, item.expires_at, config.fade_seconds).is_some()
        }) {
            let completed = self
                .recent
                .iter()
                .find(|completed| matches_original(item, completed));
            if preview_text(
                item,
                translation_display,
                config.show_partials,
                config.show_translation_partials,
                completed,
            )
            .trim()
            .is_empty()
            {
                continue;
            }
            if self.player_limit == Some(0) {
                lanes.push((item, completed, true));
                continue;
            }
            if let Some(lane) = lanes
                .iter_mut()
                .find(|(previous, _, _)| same_lane(previous, item))
            {
                *lane = (item, completed, true);
            } else {
                lanes.push((item, completed, true));
            }
        }
        if self.player_limit.is_none() {
            // Mixed audio keeps its single caption; remote text has its own lanes.
            let latest_audio = lanes
                .iter()
                .copied()
                .filter(|(item, _, _)| item.source != "vrchat_chatbox")
                .rev()
                .find(|(_, _, preview)| *preview)
                .or_else(|| {
                    self.recent
                        .iter()
                        .rev()
                        .find(|item| {
                            item.source != "vrchat_chatbox"
                                && source_enabled(&item.source, config)
                                && fade_opacity(now, item.expires_at, config.fade_seconds).is_some()
                        })
                        .map(|item| (item, None, false))
                });
            lanes.retain(|(item, _, _)| item.source == "vrchat_chatbox");
            if let Some(audio) = latest_audio {
                lanes.insert(0, audio);
            }
        } else {
            lanes.sort_by_key(|(_, _, preview)| !*preview);
            let mut players = Vec::new();
            lanes.retain(|(item, _, _)| {
                if !other_player_source(&item.source) || self.player_limit == Some(0) {
                    return true;
                }
                let player = item.speaker.as_ref().map(|speaker| speaker.id.clone());
                if players.contains(&player) {
                    return true;
                }
                if players.len() >= self.player_limit.unwrap_or(0) {
                    return false;
                }
                players.push(player);
                true
            });
        }
        let mut opacity = 0.0_f32;
        let messages: Vec<_> = lanes
            .into_iter()
            .filter_map(|(item, completed, preview)| {
                let text = if preview {
                    preview_text(
                        item,
                        translation_display,
                        config.show_partials,
                        config.show_translation_partials,
                        completed,
                    )
                } else {
                    display_text(
                        item,
                        selected_caption_mode(
                            config.show_partials,
                            config.show_translation_partials,
                        ),
                        translation_display,
                        "\n",
                    )
                };
                if text.trim().is_empty() {
                    return None;
                }
                opacity = opacity
                    .max(fade_opacity(now, item.expires_at, config.fade_seconds).unwrap_or(0.0));
                Some(WristMessage {
                    text,
                    side: message_side(&item.source),
                    speaker: speaker_label(item),
                    original: Some(caption_original(item, preview, completed)),
                })
            })
            .collect();
        (!messages.is_empty()).then_some(PresentationFrame {
            content: PresentationContent::Headset(messages),
            opacity,
        })
    }
}

#[derive(Default)]
pub struct WristPresentation {
    entries: VecDeque<PresentationItem>,
    partials: VecDeque<PresentationItem>,
    player_limit: Option<usize>,
    terminated: TerminatedUtterances,
    #[cfg(any(windows, linux_vr, test))]
    last_activity: Option<Instant>,
    retention_revision: u64,
    revision: u64,
}

impl WristPresentation {
    #[cfg(any(windows, linux_vr, test))]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn idle_expires_at(&self, config: &VrOverlayWristConfig) -> Option<Instant> {
        (config.idle_hide_seconds > 0).then(|| {
            self.last_activity
                .map(|last| last + Duration::from_secs(config.idle_hide_seconds.into()))
        })?
    }

    pub fn set_player_limit(&mut self, limit: Option<usize>) {
        if self.player_limit != limit {
            self.retention_revision += 1;
            self.revision = self.revision.wrapping_add(1);
        }
        self.player_limit = limit;
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn retention_revision(&self) -> u64 {
        self.retention_revision
    }

    #[cfg(any(windows, linux_vr))]
    pub fn has_candidates(&self) -> bool {
        !self.entries.is_empty() || !self.partials.is_empty()
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn idle_expired(&self, now: Instant, config: &VrOverlayWristConfig) -> bool {
        config.idle_hide_seconds > 0
            && self.last_activity.is_some_and(|last| {
                now.saturating_duration_since(last)
                    >= Duration::from_secs(config.idle_hide_seconds.into())
            })
    }
    pub fn apply(&mut self, event: PresentationEvent, now: Instant, config: &VrOverlayWristConfig) {
        match event {
            PresentationEvent::SpeakerUpdated { speaker } => {
                if update_speaker(
                    self.entries.iter_mut().chain(self.partials.iter_mut()),
                    &speaker,
                ) {
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::LiveTranslationUpdated { source, snapshot }
                if (config.show_partials || config.show_translation_partials)
                    && source_enabled(&source, config)
                    && !self.terminated.contains(&source, &snapshot.utterance_id) =>
            {
                let mut item = item_from_partial(
                    snapshot.utterance_id,
                    source,
                    snapshot.completed_original.unwrap_or(snapshot.text),
                    snapshot.language,
                    now,
                );
                item.speaker = snapshot.speaker;
                item.visibility_original =
                    snapshot.conversation_preview.map(|preview| preview.text);
                item.source_utterance_id = snapshot.source_utterance_id;
                if config.show_translation_partials && !snapshot.translation.is_empty() {
                    item.translations.push(PresentationTranslation {
                        original: None,
                        target_language: snapshot.target_language,
                        text: snapshot.translation,
                        preferred: true,
                    });
                }
                let has_content = !preview_text(
                    &item,
                    "all_languages",
                    config.show_partials,
                    config.show_translation_partials,
                    None,
                )
                .trim()
                .is_empty();
                let replaced = upsert_partial(&mut self.partials, item);
                if !has_content && replaced {
                    self.retention_revision += 1;
                }
                #[cfg(any(windows, linux_vr, test))]
                if has_content {
                    self.last_activity = Some(now);
                }
                self.revision = self.revision.wrapping_add(1);
            }
            PresentationEvent::RecognitionPartial {
                utterance_id,
                source,
                text,
                language,
                speaker,
            } if config.show_partials
                && source_enabled(&source, config)
                && !text.trim().is_empty()
                && !self.terminated.contains(&source, &utterance_id) =>
            {
                let mut item = item_from_partial(utterance_id, source, text, language, now);
                item.speaker = speaker;
                upsert_partial(&mut self.partials, item);
                #[cfg(any(windows, linux_vr, test))]
                {
                    self.last_activity = Some(now);
                }
                self.revision = self.revision.wrapping_add(1);
            }
            PresentationEvent::RecognitionCancelled {
                utterance_id,
                source,
            } => {
                let previous = self.partials.len();
                self.terminated.remember(&source, &utterance_id);
                self.partials.retain(|item| {
                    item.source != source || item.utterance_id.as_deref() != Some(&utterance_id)
                });
                if self.partials.len() != previous {
                    self.retention_revision += 1;
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::RecognitionReset { source } => {
                let previous = self.partials.len();
                self.terminated.reset_source(&source);
                self.partials.retain(|item| item.source != source);
                if self.partials.len() != previous {
                    self.retention_revision += 1;
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::Final {
                utterance_id,
                subtitle,
            } => {
                let previous_partials = self.partials.len();
                if let Some(utterance_id) = utterance_id.as_deref() {
                    self.terminated.remember(&subtitle.source, utterance_id);
                    self.partials.retain(|item| {
                        item.source != subtitle.source
                            || item.utterance_id.as_deref() != Some(utterance_id)
                    });
                    if self.partials.len() != previous_partials {
                        self.retention_revision += 1;
                        self.revision = self.revision.wrapping_add(1);
                    }
                }
                if source_enabled(&subtitle.source, config) {
                    let item = item_from_subtitle(subtitle, utterance_id, now);
                    #[cfg(any(windows, linux_vr, test))]
                    let has_content = !wrist_message(
                        &item,
                        selected_caption_mode(
                            config.show_partials,
                            config.show_translation_partials,
                        ),
                        "all_languages",
                    )
                    .text
                    .trim()
                    .is_empty();
                    self.entries.push_back(item);
                    self.trim(config.max_entries);
                    #[cfg(any(windows, linux_vr, test))]
                    if has_content {
                        self.last_activity = Some(now);
                    }
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::TranslationPartial {
                subtitle_id,
                text,
                target_language,
                preferred,
            } if config.show_translation_partials => {
                if let Some(item) = self
                    .entries
                    .iter_mut()
                    .find(|item| item.subtitle_id == Some(subtitle_id))
                    && update_translation(item, target_language, text, preferred)
                {
                    self.revision = self.revision.wrapping_add(1);
                    #[cfg(any(windows, linux_vr, test))]
                    if source_enabled(&item.source, config) {
                        self.last_activity = Some(now);
                    }
                }
            }
            PresentationEvent::TranslationCompleted {
                subtitle_id,
                translation,
                preferred,
            } => {
                let target_language = translation.target_language.clone();
                let mut matched = false;
                let mut accepted = false;
                let mut visible_languages = String::new();
                if let Some(item) = self
                    .entries
                    .iter_mut()
                    .find(|item| item.subtitle_id == Some(subtitle_id))
                {
                    matched = true;
                    accepted = update_completed_translation(item, translation, preferred);
                    visible_languages = item
                        .translations
                        .iter()
                        .map(|translation| translation.target_language.as_str())
                        .collect::<Vec<_>>()
                        .join(",");
                    #[cfg(any(windows, linux_vr, test))]
                    if accepted && source_enabled(&item.source, config) {
                        self.last_activity = Some(now);
                    }
                    self.revision = self.revision.wrapping_add(1);
                }
                tracing::info!(
                    subtitle_id,
                    %target_language,
                    preferred,
                    matched,
                    accepted,
                    %visible_languages,
                    "VR Overlay diagnostic: wrist translation state"
                );
            }
            PresentationEvent::TranslationsReplaced {
                subtitle_id,
                translations,
            } => {
                if let Some(item) = self
                    .entries
                    .iter_mut()
                    .find(|item| item.subtitle_id == Some(subtitle_id))
                {
                    let accepted = replace_completed_translations(item, translations);
                    #[cfg(any(windows, linux_vr, test))]
                    if accepted && source_enabled(&item.source, config) {
                        self.last_activity = Some(now);
                    }
                    #[cfg(not(any(windows, linux_vr, test)))]
                    let _ = accepted;
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            _ => {}
        }
    }

    pub fn set_max_entries(&mut self, max_entries: u32) {
        self.trim(max_entries);
    }

    pub fn set_show_partials(&mut self, enabled: bool) {
        if !enabled && !self.partials.is_empty() {
            self.retention_revision += 1;
            self.revision = self.revision.wrapping_add(1);
            self.partials.clear();
        }
    }

    #[cfg(test)]
    pub fn frame(&self, now: Instant, config: &VrOverlayWristConfig) -> Option<PresentationFrame> {
        self.frame_with_translation_display(now, config, "all_languages")
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn frame_with_translation_display(
        &self,
        now: Instant,
        config: &VrOverlayWristConfig,
        translation_display: &str,
    ) -> Option<PresentationFrame> {
        if self.idle_expired(now, config) {
            return None;
        }

        let limit = config.max_entries.clamp(3, 10) as usize;
        let mut visible: Vec<&PresentationItem> = Vec::new();
        let mut players: Vec<Option<&str>> = Vec::new();
        for item in self
            .partials
            .iter()
            .chain(self.entries.iter().rev())
            .filter(|item| {
                source_enabled(&item.source, config) && other_player_source(&item.source)
            })
        {
            let player = item.speaker.as_ref().map(|speaker| speaker.id.as_str());
            if !visible.iter().any(|other| same_lane(other, item))
                && (players.contains(&player)
                    || self
                        .player_limit
                        .is_none_or(|limit| limit == 0 || players.len() < limit))
            {
                if !players.contains(&player) {
                    players.push(player);
                }
                visible.push(item);
            }
        }
        let selected = |item: &&PresentationItem| {
            !other_player_source(&item.source) || visible.iter().any(|other| same_lane(other, item))
        };
        let active_count = self.partials.iter().filter(selected).count();
        let mut messages: Vec<WristMessage> = self
            .entries
            .iter()
            .filter(selected)
            .filter(|item| source_enabled(&item.source, config))
            .filter(|item| {
                !self.partials.iter().any(|partial| {
                    partial.source == item.source
                        && partial.source_utterance_id.is_some()
                        && partial.source_utterance_id == item.utterance_id
                        && !preview_text(
                            partial,
                            translation_display,
                            config.show_partials,
                            config.show_translation_partials,
                            Some(item),
                        )
                        .trim()
                        .is_empty()
                })
            })
            .map(|item| {
                wrist_message(
                    item,
                    selected_caption_mode(config.show_partials, config.show_translation_partials),
                    translation_display,
                )
            })
            .chain(
                self.partials
                    .iter()
                    .filter(selected)
                    .filter(|item| source_enabled(&item.source, config))
                    .map(|item| WristMessage {
                        speaker: speaker_label(item),
                        original: Some(caption_original(
                            item,
                            true,
                            self.entries
                                .iter()
                                .find(|completed| matches_original(item, completed)),
                        )),
                        text: preview_text(
                            item,
                            translation_display,
                            config.show_partials,
                            config.show_translation_partials,
                            self.entries.iter().find(|entry| {
                                entry.source == item.source
                                    && item.source_utterance_id.is_some()
                                    && item.source_utterance_id == entry.utterance_id
                            }),
                        ),
                        side: message_side(&item.source),
                    }),
            )
            .filter(|message| !message.text.trim().is_empty())
            .collect();
        let limit = limit.max(active_count);
        if self.player_limit != Some(0) && messages.len() > limit {
            messages.drain(..messages.len() - limit);
        }
        (!messages.is_empty()).then(|| PresentationFrame::wrist(messages))
    }

    fn trim(&mut self, max_entries: u32) {
        let limit = if self.player_limit == Some(0) {
            MAX_WRIST_CANDIDATES
        } else {
            max_entries.clamp(3, 10) as usize
        };
        while self.entries.len() > limit {
            self.retention_revision += 1;
            self.revision = self.revision.wrapping_add(1);
            self.entries.pop_front();
        }
    }
}

fn item_from_subtitle(
    subtitle: Subtitle,
    utterance_id: Option<String>,
    expires_at: Instant,
) -> PresentationItem {
    let translations = subtitle
        .translations
        .iter()
        .enumerate()
        .filter_map(|(index, translation)| {
            if translation
                .source_group
                .as_ref()
                .is_some_and(|group| group.subtitle_ids.last().copied() != subtitle.id)
            {
                return None;
            }
            visible_translation(subtitle.language.as_deref(), translation).map(|text| {
                PresentationTranslation {
                    original: translation
                        .source_group
                        .as_ref()
                        .map(|group| group.text.clone()),
                    target_language: translation.target_language.clone(),
                    text,
                    preferred: index == 0,
                }
            })
        })
        .collect();
    PresentationItem {
        utterance_id,
        source_utterance_id: None,
        subtitle_id: subtitle.id,
        speaker: subtitle.speaker,
        source: subtitle.source,
        language: subtitle.language,
        translation_sources: subtitle
            .translations
            .iter()
            .filter_map(|translation| {
                translation
                    .source_language
                    .as_ref()
                    .map(|language| (translation.target_language.clone(), language.clone()))
            })
            .collect(),
        original: subtitle.text,
        visibility_original: None,
        translations,
        expires_at,
    }
}

fn item_from_partial(
    utterance_id: String,
    source: String,
    text: String,
    language: Option<String>,
    expires_at: Instant,
) -> PresentationItem {
    PresentationItem {
        utterance_id: Some(utterance_id),
        source_utterance_id: None,
        subtitle_id: None,
        speaker: None,
        source,
        language,
        translation_sources: BTreeMap::new(),
        original: text,
        visibility_original: None,
        translations: Vec::new(),
        expires_at,
    }
}

fn visible_translation(
    source_language: Option<&str>,
    translation: &SubtitleTranslation,
) -> Option<String> {
    let same_language = [source_language, translation.source_language.as_deref()]
        .into_iter()
        .flatten()
        .any(|source| same_translation_language(source, &translation.target_language));
    if translation.text.trim().is_empty() || same_language {
        return None;
    }
    Some(translation.text.clone())
}

fn replace_completed_translations(
    item: &mut PresentationItem,
    translations: Vec<SubtitleTranslation>,
) -> bool {
    item.translations.clear();
    item.translation_sources.clear();
    let mut accepted = false;
    for (index, translation) in translations.into_iter().enumerate() {
        accepted |= update_completed_translation(item, translation, index == 0);
    }
    accepted
}

fn update_completed_translation(
    item: &mut PresentationItem,
    translation: SubtitleTranslation,
    preferred: bool,
) -> bool {
    if let Some(language) = &translation.source_language {
        item.translation_sources
            .insert(translation.target_language.clone(), language.clone());
    } else {
        item.translation_sources
            .remove(&translation.target_language);
    }
    let target_language = translation.target_language.clone();
    if translation
        .source_group
        .as_ref()
        .is_some_and(|group| group.subtitle_ids.last().copied() != item.subtitle_id)
    {
        return false;
    }
    let Some(text) = visible_translation(item.language.as_deref(), &translation) else {
        item.translations
            .retain(|current| current.target_language != target_language);
        return false;
    };
    let updated = update_translation(item, target_language.clone(), text, preferred);
    if let Some(current) = item
        .translations
        .iter_mut()
        .find(|current| current.target_language == target_language)
    {
        current.original = translation.source_group.map(|group| group.text);
    }
    updated
}

fn update_translation(
    item: &mut PresentationItem,
    target_language: String,
    text: String,
    preferred: bool,
) -> bool {
    if text.trim().is_empty()
        || item
            .language
            .as_deref()
            .is_some_and(|source| same_translation_language(source, &target_language))
    {
        return false;
    }
    if preferred {
        for translation in &mut item.translations {
            translation.preferred = false;
        }
    }
    if let Some(translation) = item
        .translations
        .iter_mut()
        .find(|translation| translation.target_language == target_language)
    {
        translation.text = text;
        translation.preferred |= preferred;
    } else {
        item.translations.push(PresentationTranslation {
            original: None,
            target_language,
            text,
            preferred,
        });
    }
    item.translations
        .sort_by_key(|translation| !translation.preferred);
    true
}

#[cfg(any(windows, linux_vr, test))]
fn wrist_message(item: &PresentationItem, mode: &str, translation_display: &str) -> WristMessage {
    WristMessage {
        original: Some(caption_original(item, false, None)),
        speaker: speaker_label(item),
        text: display_text(item, mode, translation_display, "\n"),
        side: message_side(&item.source),
    }
}

fn caption_original(
    item: &PresentationItem,
    live: bool,
    completed: Option<&PresentationItem>,
) -> CaptionOriginal {
    let text = item
        .visibility_original
        .as_ref()
        .filter(|text| !text.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| {
            if item.original.trim().is_empty() {
                completed
                    .map(|item| item.original.clone())
                    .unwrap_or_default()
            } else {
                item.original.clone()
            }
        });
    let language = completed
        .and_then(|item| item.language.clone())
        .or_else(|| item.language.clone());
    let detected_language = (!vrcs_core::has_explicit_language(language.as_deref()))
        .then(|| vrcs_core::detect_language(&text).map(str::to_owned))
        .flatten();
    CaptionOriginal {
        source: item.source.clone(),
        track_id: item
            .speaker
            .as_ref()
            .or_else(|| completed.and_then(|item| item.speaker.as_ref()))
            .map(|speaker| speaker.id.clone()),
        text,
        language,
        detected_language,
        translation_sources: completed
            .unwrap_or(item)
            .translation_sources
            .values()
            .cloned()
            .collect(),
        live,
    }
}

fn message_side(source: &str) -> MessageSide {
    match source {
        "microphone" | "chatbox" => MessageSide::Right,
        _ => MessageSide::Left,
    }
}

fn expiry(now: Instant, seconds: f32) -> Instant {
    now + Duration::from_secs_f32(seconds.max(0.0))
}

fn fade_opacity(now: Instant, expires_at: Instant, fade_seconds: f32) -> Option<f32> {
    if now <= expires_at {
        return Some(1.0);
    }
    if fade_seconds <= 0.0 {
        return None;
    }
    let elapsed = now.saturating_duration_since(expires_at).as_secs_f32();
    (elapsed < fade_seconds).then(|| 1.0 - elapsed / fade_seconds)
}

fn display_text(
    item: &PresentationItem,
    mode: &str,
    translation_display: &str,
    separator: &str,
) -> String {
    display_parts(
        &item.original,
        &item.translations,
        mode,
        translation_display,
        separator,
    )
}

fn preview_text(
    item: &PresentationItem,
    translation_display: &str,
    show_original: bool,
    show_translation: bool,
    completed: Option<&PresentationItem>,
) -> String {
    let completed = completed.filter(|completed| {
        item.source == completed.source
            && item.source_utterance_id.is_some()
            && item.source_utterance_id == completed.utterance_id
    });
    // A completed lane can supply this utterance's text, but it must still
    // respect the same selection as its streaming counterpart.
    let original = if show_original {
        completed.map_or(item.original.as_str(), |completed| {
            completed.original.as_str()
        })
    } else {
        ""
    };
    let translations = if show_translation {
        if !item.translations.is_empty() {
            item.translations.as_slice()
        } else {
            completed.map_or(&[][..], |completed| completed.translations.as_slice())
        }
    } else {
        &[][..]
    };
    display_parts(
        original,
        translations,
        "bilingual",
        translation_display,
        "\n",
    )
}

fn selected_caption_mode(show_original: bool, show_translation: bool) -> &'static str {
    // A single enabled lane selects that language for previews and final captions.
    // With both preview switches off, completed captions remain bilingual.
    match (show_original, show_translation) {
        (true, false) => "original",
        (false, true) => "translation",
        _ => "bilingual",
    }
}

fn speaker_label(item: &PresentationItem) -> Option<String> {
    if !matches!(item.source.as_str(), "speaker" | "vrchat_chatbox") {
        return None;
    }
    item.speaker.as_ref().map(|speaker| {
        speaker
            .display_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| format!("#{}", speaker.index.saturating_add(1)))
    })
}

fn same_lane(left: &PresentationItem, right: &PresentationItem) -> bool {
    left.source == right.source
        && left.speaker.as_ref().map(|s| &s.id) == right.speaker.as_ref().map(|s| &s.id)
}

fn matches_original(preview: &PresentationItem, completed: &PresentationItem) -> bool {
    preview.source == completed.source
        && preview.source_utterance_id.is_some()
        && preview.source_utterance_id == completed.utterance_id
}

fn upsert_partial(partials: &mut VecDeque<PresentationItem>, item: PresentationItem) -> bool {
    if let Some(previous) = partials
        .iter_mut()
        .find(|previous| same_lane(previous, &item))
    {
        *previous = item;
        true
    } else {
        partials.push_back(item);
        false
    }
}

fn update_speaker<'a>(
    items: impl Iterator<Item = &'a mut PresentationItem>,
    speaker: &vrcs_core::SpeakerIdentity,
) -> bool {
    let mut updated = false;
    for item in items {
        if item
            .speaker
            .as_ref()
            .is_some_and(|current| current.id == speaker.id)
        {
            item.speaker = Some(speaker.clone());
            updated = true;
        }
    }
    updated
}

fn display_parts(
    original: &str,
    translations: &[PresentationTranslation],
    mode: &str,
    translation_display: &str,
    separator: &str,
) -> String {
    let translations = if translation_display == "preferred_only" {
        translations
            .iter()
            .find(|translation| translation.preferred)
            .into_iter()
            .collect::<Vec<_>>()
    } else {
        translations.iter().collect()
    };
    let translation = (!translations.is_empty()).then(|| {
        translations
            .iter()
            .map(|translation| caption_line(&translation.text))
            .collect::<Vec<_>>()
            .join(separator)
    });
    match mode {
        "translation" => translation.unwrap_or_default(),
        "bilingual" => translation
            .map(|text| {
                let original = translations
                    .iter()
                    .find_map(|translation| translation.original.as_deref())
                    .unwrap_or(original);
                if original.trim().is_empty() {
                    text
                } else {
                    format!("{}{separator}{text}", caption_line(original))
                }
            })
            .unwrap_or_else(|| caption_line(original).into_owned()),
        _ => caption_line(original).into_owned(),
    }
}

fn caption_line(text: &str) -> Cow<'_, str> {
    // Newlines within a transcript are paragraph breaks, not extra languages.
    // The renderer wraps each language according to its configured line limit.
    if text.contains(['\r', '\n']) {
        Cow::Owned(text.split_whitespace().collect::<Vec<_>>().join(" "))
    } else {
        Cow::Borrowed(text)
    }
}

trait SourceConfig {
    fn include_speaker(&self) -> bool;
    fn include_microphone(&self) -> bool;
    fn include_chatbox(&self) -> bool;
}

impl SourceConfig for VrOverlayHeadsetConfig {
    fn include_speaker(&self) -> bool {
        self.include_speaker
    }
    fn include_microphone(&self) -> bool {
        self.include_microphone
    }
    fn include_chatbox(&self) -> bool {
        self.include_chatbox
    }
}

impl SourceConfig for VrOverlayWristConfig {
    fn include_speaker(&self) -> bool {
        self.include_speaker
    }
    fn include_microphone(&self) -> bool {
        self.include_microphone
    }
    fn include_chatbox(&self) -> bool {
        self.include_chatbox
    }
}

fn source_enabled(source: &str, config: &impl SourceConfig) -> bool {
    match source {
        "speaker" | "vrchat_chatbox" => config.include_speaker(),
        "microphone" => config.include_microphone(),
        "chatbox" => config.include_chatbox(),
        _ => false,
    }
}

fn other_player_source(source: &str) -> bool {
    matches!(source, "speaker" | "vrchat_chatbox")
}

#[cfg(test)]
mod tests;
