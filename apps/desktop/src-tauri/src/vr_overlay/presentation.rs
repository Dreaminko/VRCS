use std::borrow::{Borrow, Cow};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
#[cfg(any(windows, linux_vr, test))]
use std::ops::Bound;
use std::time::{Duration, Instant};

use vrcs_core::{
    PresentationEvent, Subtitle, SubtitleTranslation, VrOverlayHeadsetConfig, VrOverlayWristConfig,
    same_translation_language,
};

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq)]
pub struct PresentationFrame {
    pub content: PresentationContent,
    pub opacity: f32,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PresentationContent {
    Headset(Vec<WristMessage>),
    #[cfg(any(windows, linux_vr, test))]
    Wrist(Vec<WristMessage>),
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionLineKind {
    Original,
    Translation,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct CaptionLine {
    pub kind: CaptionLineKind,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preset_ruby: Vec<vrcs_core::RubyRun>,
}

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct WristMessage {
    pub speaker: Option<String>,
    pub text: String,
    pub side: MessageSide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<CaptionOriginal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<CaptionLine>,
}

/// Unformatted source data lets every surface use the same visibility and
/// language-detection rules, even when the caption shows translations only.
#[cfg(any(windows, linux_vr, test))]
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

#[cfg(any(windows, linux_vr, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageSide {
    Left,
    Right,
}

#[cfg(any(windows, linux_vr, test))]
impl PresentationFrame {
    pub fn headset(text: impl Into<String>, opacity: f32) -> Self {
        Self {
            content: PresentationContent::Headset(vec![WristMessage {
                text: text.into(),
                side: MessageSide::Left,
                speaker: None,
                original: None,
                lines: Vec::new(),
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
// Retain recently faded headset captions briefly so late translation completions
// or replacements can still attach and revive them.
const HEADSET_TRANSLATION_GRACE_WINDOW: Duration = Duration::from_secs(30);

#[cfg(any(windows, linux_vr, test))]
type LaneKey<'a> = (&'a str, Option<&'a str>);

#[cfg(any(windows, linux_vr, test))]
fn lane_key(item: &PresentationItem) -> LaneKey<'_> {
    (
        item.source.as_str(),
        item.speaker.as_ref().map(|speaker| speaker.id.as_str()),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UtteranceKey {
    source: String,
    utterance_id: String,
}

impl UtteranceKey {
    fn new(source: impl Into<String>, utterance_id: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            utterance_id: utterance_id.into(),
        }
    }
}

trait UtteranceKeyRef {
    fn key_parts(&self) -> (&str, &str);
}

impl UtteranceKeyRef for UtteranceKey {
    fn key_parts(&self) -> (&str, &str) {
        (self.source.as_str(), self.utterance_id.as_str())
    }
}

impl UtteranceKeyRef for (&str, &str) {
    fn key_parts(&self) -> (&str, &str) {
        *self
    }
}

impl Hash for UtteranceKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key_parts().hash(state);
    }
}

impl<'a> Borrow<dyn UtteranceKeyRef + 'a> for UtteranceKey {
    fn borrow(&self) -> &(dyn UtteranceKeyRef + 'a) {
        self
    }
}

impl PartialEq for dyn UtteranceKeyRef + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.key_parts() == other.key_parts()
    }
}

impl Eq for dyn UtteranceKeyRef + '_ {}

impl Hash for dyn UtteranceKeyRef + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key_parts().hash(state);
    }
}

#[derive(Default)]
struct TerminatedUtterances {
    order: VecDeque<UtteranceKey>,
    lookup: HashSet<UtteranceKey>,
}

impl TerminatedUtterances {
    fn contains(&self, source: &str, utterance_id: &str) -> bool {
        let key: &dyn UtteranceKeyRef = &(source, utterance_id);
        self.lookup.contains(key)
    }

    fn remember(&mut self, source: &str, utterance_id: &str) {
        if self.contains(source, utterance_id) {
            return;
        }
        let key = UtteranceKey::new(source, utterance_id);
        self.lookup.insert(key.clone());
        self.order.push_back(key);
        if self.order.len() > MAX_TERMINATED_UTTERANCES
            && let Some(evicted) = self.order.pop_front()
        {
            self.lookup.remove(&evicted);
        }
    }

    fn reset_source(&mut self, source: &str) {
        self.order.retain(|key| key.source != source);
        self.lookup.retain(|key| key.source != source);
    }
}

#[cfg(any(windows, linux_vr, test))]
struct HeadsetLane<'a> {
    item: &'a PresentationItem,
    completed: Option<&'a PresentationItem>,
    preview_text: Option<String>,
}

#[derive(Default)]
pub struct HeadsetPresentation {
    recent: BTreeMap<u64, PresentationItem>,
    next_seq: u64,
    by_subtitle_id: HashMap<i64, u64>,
    by_utterance: HashMap<UtteranceKey, u64>,
    by_expires_at: BTreeSet<(Instant, u64)>,
    partials: VecDeque<PresentationItem>,
    player_limit: Option<usize>,
    terminated: TerminatedUtterances,
    revision: u64,
}

impl HeadsetPresentation {
    #[cfg(any(windows, linux_vr))]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn push_recent(&mut self, item: PresentationItem) {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        if let Some(subtitle_id) = item.subtitle_id {
            self.by_subtitle_id.insert(subtitle_id, seq);
        }
        if let Some(utterance_id) = item.utterance_id.as_deref() {
            self.by_utterance
                .insert(UtteranceKey::new(item.source.clone(), utterance_id), seq);
        }
        self.by_expires_at.insert((item.expires_at, seq));
        self.recent.insert(seq, item);
        while self.recent.len() > MAX_TERMINATED_UTTERANCES {
            if let Some((&oldest_seq, _)) = self.recent.first_key_value() {
                self.remove_recent(oldest_seq);
            } else {
                break;
            }
        }
    }

    fn remove_recent(&mut self, seq: u64) {
        let Some(removed) = self.recent.remove(&seq) else {
            return;
        };
        self.by_expires_at.remove(&(removed.expires_at, seq));
        if let Some(subtitle_id) = removed.subtitle_id
            && self.by_subtitle_id.get(&subtitle_id) == Some(&seq)
        {
            self.by_subtitle_id.remove(&subtitle_id);
        }
        if let Some(utterance_id) = removed.utterance_id.as_deref() {
            let key: &dyn UtteranceKeyRef = &(removed.source.as_str(), utterance_id);
            if self.by_utterance.get(key) == Some(&seq) {
                self.by_utterance.remove(key);
            }
        }
    }

    fn prune_expired(&mut self, now: Instant, config: &VrOverlayHeadsetConfig) {
        let Some(cutoff) =
            now.checked_sub(fade_duration(config.fade_seconds) + HEADSET_TRANSLATION_GRACE_WINDOW)
        else {
            return;
        };
        while let Some(&(expires_at, seq)) = self.by_expires_at.first() {
            if expires_at < cutoff {
                self.remove_recent(seq);
            } else {
                break;
            }
        }
    }

    #[cfg(any(windows, linux_vr, test))]
    fn recent_by_utterance(&self, source: &str, utterance_id: &str) -> Option<&PresentationItem> {
        let key: &dyn UtteranceKeyRef = &(source, utterance_id);
        let seq = self.by_utterance.get(key)?;
        self.recent.get(seq)
    }

    #[cfg(any(windows, linux_vr, test))]
    fn active_expiry_start(now: Instant, fade_seconds: f32) -> Bound<(Instant, u64)> {
        if fade_seconds <= 0.0 {
            Bound::Included((now, 0))
        } else if !fade_seconds.is_finite() {
            Bound::Unbounded
        } else {
            // Pad by 1 ms so floating-point rounding in fade_opacity is authoritative.
            match now.checked_sub(Duration::from_secs_f32(fade_seconds) + Duration::from_millis(1))
            {
                Some(lower) => Bound::Included((lower, 0)),
                None => Bound::Unbounded,
            }
        }
    }

    #[cfg(any(windows, linux_vr, test))]
    pub fn next_change(&self, now: Instant, config: &VrOverlayHeadsetConfig) -> Option<Instant> {
        // `by_expires_at` is ordered by ascending `expires_at`, and `min_at(e)` is
        // monotonically non-decreasing in `e`, so the first active recent item is minimal.
        let recent_next = self
            .by_expires_at
            .range((
                Self::active_expiry_start(now, config.fade_seconds),
                Bound::Unbounded,
            ))
            .filter_map(|&(_, seq)| self.recent.get(&seq))
            .find(|item| {
                source_enabled(&item.source, config)
                    && fade_opacity(now, item.expires_at, config.fade_seconds).is_some()
            })
            .map(|item| {
                if now <= item.expires_at {
                    item.expires_at
                } else {
                    now
                }
            });
        let partial_next = self
            .partials
            .iter()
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
            .min();
        match (recent_next, partial_next) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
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
        self.prune_expired(now, config);
        match event {
            PresentationEvent::SpeakerUpdated { speaker } => {
                if update_speaker(
                    self.recent.values_mut().chain(self.partials.iter_mut()),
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
                    self.push_recent(item_from_subtitle(
                        subtitle,
                        utterance_id,
                        expiry(now, config.display_seconds),
                    ));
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
                if let Some(&seq) = self.by_subtitle_id.get(&subtitle_id)
                    && let Some(item) = self.recent.get_mut(&seq)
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
                if let Some(&seq) = self.by_subtitle_id.get(&subtitle_id)
                    && let Some(item) = self.recent.get_mut(&seq)
                {
                    if update_completed_translation(item, translation, preferred) {
                        let old_expires_at = item.expires_at;
                        let new_expires_at = expiry(now, config.display_seconds);
                        if new_expires_at != old_expires_at {
                            self.by_expires_at.remove(&(old_expires_at, seq));
                            item.expires_at = new_expires_at;
                            self.by_expires_at.insert((new_expires_at, seq));
                        }
                    }
                    self.revision = self.revision.wrapping_add(1);
                }
            }
            PresentationEvent::TranslationsReplaced {
                subtitle_id,
                translations,
            } => {
                if let Some(&seq) = self.by_subtitle_id.get(&subtitle_id)
                    && let Some(item) = self.recent.get_mut(&seq)
                {
                    if replace_completed_translations(item, translations) {
                        let old_expires_at = item.expires_at;
                        let new_expires_at = expiry(now, config.display_seconds);
                        if new_expires_at != old_expires_at {
                            self.by_expires_at.remove(&(old_expires_at, seq));
                            item.expires_at = new_expires_at;
                            self.by_expires_at.insert((new_expires_at, seq));
                        }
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

    #[cfg(any(windows, linux_vr, test))]
    pub fn frame_with_translation_display(
        &self,
        now: Instant,
        config: &VrOverlayHeadsetConfig,
        translation_display: &str,
    ) -> Option<PresentationFrame> {
        // One latest caption per source/track. A preview replaces only its own
        // lane, so another player's update, completion or cancellation is isolated.
        let mut active_recent_seqs: Vec<u64> = self
            .by_expires_at
            .range((
                Self::active_expiry_start(now, config.fade_seconds),
                Bound::Unbounded,
            ))
            .filter_map(|&(_, seq)| {
                let item = self.recent.get(&seq)?;
                (source_enabled(&item.source, config)
                    && fade_opacity(now, item.expires_at, config.fade_seconds).is_some())
                .then_some(seq)
            })
            .collect();
        active_recent_seqs.sort_unstable();

        let mut lanes: Vec<HeadsetLane<'_>> = Vec::new();
        let mut lane_indices: HashMap<LaneKey<'_>, usize> = HashMap::new();
        let mut latest_recent_audio: Option<&PresentationItem> = None;

        for seq in active_recent_seqs {
            let item = &self.recent[&seq];
            if item.source != "vrchat_chatbox" {
                latest_recent_audio = Some(item);
            }
            let lane = HeadsetLane {
                item,
                completed: None,
                preview_text: None,
            };
            // Unlimited candidates are filtered and capped by the shared
            // caption visibility policy. Keep older visible languages available as well.
            if self.player_limit == Some(0) {
                lanes.push(lane);
                continue;
            }
            let key = lane_key(item);
            if let Some(&index) = lane_indices.get(&key) {
                lanes[index] = lane;
            } else {
                lane_indices.insert(key, lanes.len());
                lanes.push(lane);
            }
        }
        for item in self.partials.iter().filter(|item| {
            source_enabled(&item.source, config)
                && fade_opacity(now, item.expires_at, config.fade_seconds).is_some()
        }) {
            let completed = item
                .source_utterance_id
                .as_deref()
                .and_then(|utterance_id| self.recent_by_utterance(&item.source, utterance_id));
            let text = preview_text(
                item,
                translation_display,
                config.show_partials,
                config.show_translation_partials,
                completed,
            );
            if text.trim().is_empty() {
                continue;
            }
            let lane = HeadsetLane {
                item,
                completed,
                preview_text: Some(text),
            };
            if self.player_limit == Some(0) {
                lanes.push(lane);
                continue;
            }
            let key = lane_key(item);
            if let Some(&index) = lane_indices.get(&key) {
                lanes[index] = lane;
            } else {
                lane_indices.insert(key, lanes.len());
                lanes.push(lane);
            }
        }
        if self.player_limit.is_none() {
            // Mixed audio keeps its single caption; remote text has its own lanes.
            let latest_audio = lanes
                .iter()
                .rposition(|lane| {
                    lane.item.source != "vrchat_chatbox" && lane.preview_text.is_some()
                })
                .map(|index| lanes.remove(index))
                .or_else(|| {
                    latest_recent_audio.map(|item| HeadsetLane {
                        item,
                        completed: None,
                        preview_text: None,
                    })
                });
            lanes.retain(|lane| lane.item.source == "vrchat_chatbox");
            if let Some(audio) = latest_audio {
                lanes.insert(0, audio);
            }
        } else {
            lanes.sort_by_key(|lane| lane.preview_text.is_none());
            let mut players: HashSet<Option<&str>> = HashSet::new();
            lanes.retain(|lane| {
                if !other_player_source(&lane.item.source) || self.player_limit == Some(0) {
                    return true;
                }
                let player = lane
                    .item
                    .speaker
                    .as_ref()
                    .map(|speaker| speaker.id.as_str());
                if players.contains(&player) {
                    return true;
                }
                if players.len() >= self.player_limit.unwrap_or(0) {
                    return false;
                }
                players.insert(player);
                true
            });
        }
        let mut opacity = 0.0_f32;
        let messages: Vec<_> = lanes
            .into_iter()
            .filter_map(|lane| {
                let preview = lane.preview_text.is_some();
                let mode = selected_caption_mode(
                    config.show_partials,
                    config.show_translation_partials,
                );
                let text = lane.preview_text.unwrap_or_else(|| {
                    display_text(lane.item, mode, translation_display, "\n")
                });
                if text.trim().is_empty() {
                    return None;
                }
                let lines = if preview {
                    preview_lines(
                        lane.item,
                        translation_display,
                        config.show_partials,
                        config.show_translation_partials,
                        lane.completed,
                    )
                } else {
                    display_lines(
                        &lane.item.original,
                        lane.item.language.as_deref(),
                        &lane.item.translations,
                        mode,
                        translation_display,
                    )
                };
                opacity = opacity.max(
                    fade_opacity(now, lane.item.expires_at, config.fade_seconds).unwrap_or(0.0),
                );
                Some(WristMessage {
                    text,
                    side: message_side(&lane.item.source),
                    speaker: speaker_label(lane.item),
                    original: Some(caption_original(lane.item, preview, lane.completed)),
                    lines,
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
    entries_head_seq: u64,
    entries_by_subtitle_id: HashMap<i64, u64>,
    entries_by_utterance: HashMap<UtteranceKey, u64>,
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

    fn entry_index(&self, seq: u64) -> Option<usize> {
        let index = usize::try_from(seq.checked_sub(self.entries_head_seq)?).ok()?;
        (index < self.entries.len()).then_some(index)
    }

    fn push_entry(&mut self, item: PresentationItem) {
        let seq = self.entries_head_seq + self.entries.len() as u64;
        if let Some(subtitle_id) = item.subtitle_id {
            self.entries_by_subtitle_id.insert(subtitle_id, seq);
        }
        if let Some(utterance_id) = item.utterance_id.as_deref() {
            self.entries_by_utterance
                .insert(UtteranceKey::new(item.source.clone(), utterance_id), seq);
        }
        self.entries.push_back(item);
    }

    fn entry_mut_by_subtitle_id(&mut self, subtitle_id: i64) -> Option<&mut PresentationItem> {
        let seq = *self.entries_by_subtitle_id.get(&subtitle_id)?;
        let index = self.entry_index(seq)?;
        self.entries.get_mut(index)
    }

    #[cfg(any(windows, linux_vr, test))]
    fn entry_by_utterance(&self, source: &str, utterance_id: &str) -> Option<&PresentationItem> {
        let key: &dyn UtteranceKeyRef = &(source, utterance_id);
        let seq = *self.entries_by_utterance.get(key)?;
        let index = self.entry_index(seq)?;
        self.entries.get(index)
    }

    #[cfg(any(windows, linux_vr))]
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
                    self.push_entry(item);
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
                if let Some(item) = self.entry_mut_by_subtitle_id(subtitle_id)
                    && update_translation(item, target_language, text, preferred)
                {
                    let source_active = source_enabled(&item.source, config);
                    self.revision = self.revision.wrapping_add(1);
                    #[cfg(any(windows, linux_vr, test))]
                    if source_active {
                        self.last_activity = Some(now);
                    }
                    #[cfg(not(any(windows, linux_vr, test)))]
                    let _ = source_active;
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
                if let Some(item) = self.entry_mut_by_subtitle_id(subtitle_id) {
                    matched = true;
                    accepted = update_completed_translation(item, translation, preferred);
                    visible_languages = item
                        .translations
                        .iter()
                        .map(|translation| translation.target_language.as_str())
                        .collect::<Vec<_>>()
                        .join(",");
                    let source_active = source_enabled(&item.source, config);
                    #[cfg(any(windows, linux_vr, test))]
                    if accepted && source_active {
                        self.last_activity = Some(now);
                    }
                    #[cfg(not(any(windows, linux_vr, test)))]
                    let _ = source_active;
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
                if let Some(item) = self.entry_mut_by_subtitle_id(subtitle_id) {
                    let accepted = replace_completed_translations(item, translations);
                    let source_active = source_enabled(&item.source, config);
                    #[cfg(any(windows, linux_vr, test))]
                    if accepted && source_active {
                        self.last_activity = Some(now);
                    }
                    #[cfg(not(any(windows, linux_vr, test)))]
                    let _ = (accepted, source_active);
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
        let mut visible_lanes: HashSet<LaneKey<'_>> = HashSet::new();
        let mut players: HashSet<Option<&str>> = HashSet::new();
        for item in self
            .partials
            .iter()
            .chain(self.entries.iter().rev())
            .filter(|item| {
                source_enabled(&item.source, config) && other_player_source(&item.source)
            })
        {
            let lane = lane_key(item);
            let player = item.speaker.as_ref().map(|speaker| speaker.id.as_str());
            if !visible_lanes.contains(&lane)
                && (players.contains(&player)
                    || self
                        .player_limit
                        .is_none_or(|limit| limit == 0 || players.len() < limit))
            {
                players.insert(player);
                visible_lanes.insert(lane);
            }
        }
        let selected = |item: &&PresentationItem| {
            !other_player_source(&item.source) || visible_lanes.contains(&lane_key(item))
        };
        let active_count = self.partials.iter().filter(selected).count();

        let mut hidden_entry_utterances: HashSet<(&str, &str)> = HashSet::new();
        let mut precomputed_partials: Vec<(&PresentationItem, Option<&PresentationItem>, String)> =
            Vec::with_capacity(self.partials.len());
        for partial in &self.partials {
            let completed = partial
                .source_utterance_id
                .as_deref()
                .and_then(|utterance_id| self.entry_by_utterance(&partial.source, utterance_id));
            let text = preview_text(
                partial,
                translation_display,
                config.show_partials,
                config.show_translation_partials,
                completed,
            );
            if text.trim().is_empty() {
                continue;
            }
            if let Some(source_utterance_id) = partial.source_utterance_id.as_deref() {
                hidden_entry_utterances.insert((partial.source.as_str(), source_utterance_id));
            }
            if selected(&partial) && source_enabled(&partial.source, config) {
                precomputed_partials.push((partial, completed, text));
            }
        }

        let mut messages: Vec<WristMessage> = self
            .entries
            .iter()
            .filter(selected)
            .filter(|item| source_enabled(&item.source, config))
            .filter(|item| {
                !item.utterance_id.as_deref().is_some_and(|utterance_id| {
                    hidden_entry_utterances.contains(&(item.source.as_str(), utterance_id))
                })
            })
            .map(|item| {
                wrist_message(
                    item,
                    selected_caption_mode(config.show_partials, config.show_translation_partials),
                    translation_display,
                )
            })
            .filter(|message| !message.text.trim().is_empty())
            .chain(
                precomputed_partials
                    .into_iter()
                    .map(|(item, completed, text)| WristMessage {
                        speaker: speaker_label(item),
                        original: Some(caption_original(item, true, completed)),
                        lines: preview_lines(
                            item,
                            translation_display,
                            config.show_partials,
                            config.show_translation_partials,
                            completed,
                        ),
                        text,
                        side: message_side(&item.source),
                    }),
            )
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
            let evicted_seq = self.entries_head_seq;
            self.entries_head_seq = self.entries_head_seq.wrapping_add(1);
            if let Some(evicted) = self.entries.pop_front() {
                if let Some(subtitle_id) = evicted.subtitle_id
                    && self.entries_by_subtitle_id.get(&subtitle_id) == Some(&evicted_seq)
                {
                    self.entries_by_subtitle_id.remove(&subtitle_id);
                }
                if let Some(utterance_id) = evicted.utterance_id.as_deref() {
                    let key: &dyn UtteranceKeyRef = &(evicted.source.as_str(), utterance_id);
                    if self.entries_by_utterance.get(key) == Some(&evicted_seq) {
                        self.entries_by_utterance.remove(key);
                    }
                }
            }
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
        lines: display_lines(
            &item.original,
            item.language.as_deref(),
            &item.translations,
            mode,
            translation_display,
        ),
    }
}

#[cfg(any(windows, linux_vr, test))]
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

#[cfg(any(windows, linux_vr, test))]
fn message_side(source: &str) -> MessageSide {
    match source {
        "microphone" | "chatbox" => MessageSide::Right,
        _ => MessageSide::Left,
    }
}

fn fade_duration(seconds: f32) -> Duration {
    if seconds.is_finite() && seconds > 0.0 {
        Duration::from_secs_f32(seconds)
    } else {
        Duration::ZERO
    }
}

fn expiry(now: Instant, seconds: f32) -> Instant {
    now + fade_duration(seconds)
}

#[cfg(any(windows, linux_vr, test))]
fn fade_opacity(now: Instant, expires_at: Instant, fade_seconds: f32) -> Option<f32> {
    if now <= expires_at {
        return Some(1.0);
    }
    if fade_seconds <= 0.0 {
        return None;
    }
    let elapsed = now.saturating_duration_since(expires_at).as_secs_f32();
    (elapsed < fade_seconds).then_some(1.0 - elapsed / fade_seconds)
}

#[cfg(any(windows, linux_vr, test))]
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

#[cfg(any(windows, linux_vr, test))]
fn preview_lines(
    item: &PresentationItem,
    translation_display: &str,
    show_original: bool,
    show_translation: bool,
    completed: Option<&PresentationItem>,
) -> Vec<CaptionLine> {
    let completed = completed.filter(|completed| {
        item.source == completed.source
            && item.source_utterance_id.is_some()
            && item.source_utterance_id == completed.utterance_id
    });
    let original = if show_original {
        completed.map_or(item.original.as_str(), |completed| {
            completed.original.as_str()
        })
    } else {
        ""
    };
    let original_language = completed
        .and_then(|completed| completed.language.as_deref())
        .or(item.language.as_deref());
    let translations = if show_translation {
        if !item.translations.is_empty() {
            item.translations.as_slice()
        } else {
            completed.map_or(&[][..], |completed| completed.translations.as_slice())
        }
    } else {
        &[][..]
    };
    display_lines(
        original,
        original_language,
        translations,
        "bilingual",
        translation_display,
    )
}

#[cfg(any(windows, linux_vr, test))]
fn display_lines(
    original: &str,
    original_language: Option<&str>,
    translations: &[PresentationTranslation],
    mode: &str,
    translation_display: &str,
) -> Vec<CaptionLine> {
    let translations: Vec<&PresentationTranslation> = if translation_display == "preferred_only" {
        translations
            .iter()
            .find(|translation| translation.preferred)
            .into_iter()
            .collect()
    } else {
        translations.iter().collect()
    };
    let build_translation_lines = || -> Vec<CaptionLine> {
        translations
            .iter()
            .map(|translation| CaptionLine {
                kind: CaptionLineKind::Translation,
                text: caption_line(&translation.text).into_owned(),
                language: Some(translation.target_language.clone()),
                preset_ruby: Vec::new(),
            })
            .collect()
    };
    let build_original_line = |raw: &str| -> Option<CaptionLine> {
        (!raw.trim().is_empty()).then(|| CaptionLine {
            kind: CaptionLineKind::Original,
            text: caption_line(raw).into_owned(),
            language: original_language.map(str::to_owned),
            preset_ruby: Vec::new(),
        })
    };
    match mode {
        "translation" => build_translation_lines(),
        "bilingual" => {
            if !translations.is_empty() {
                let effective_orig = translations
                    .iter()
                    .find_map(|translation| translation.original.as_deref())
                    .unwrap_or(original);
                let mut out = Vec::with_capacity(translations.len() + 1);
                if let Some(orig_line) = build_original_line(effective_orig) {
                    out.push(orig_line);
                }
                out.extend(build_translation_lines());
                out
            } else {
                build_original_line(original).into_iter().collect()
            }
        }
        _ => build_original_line(original).into_iter().collect(),
    }
}

#[cfg(any(windows, linux_vr, test))]
fn selected_caption_mode(show_original: bool, show_translation: bool) -> &'static str {
    // A single enabled lane selects that language for previews and final captions.
    // With both preview switches off, completed captions remain bilingual.
    match (show_original, show_translation) {
        (true, false) => "original",
        (false, true) => "translation",
        _ => "bilingual",
    }
}

#[cfg(any(windows, linux_vr, test))]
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

#[cfg(any(windows, linux_vr, test))]
fn other_player_source(source: &str) -> bool {
    matches!(source, "speaker" | "vrchat_chatbox")
}

#[cfg(test)]
mod tests;
