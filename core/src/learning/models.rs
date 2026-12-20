use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};

use crate::config::ReasoningSetting;
use crate::models::{CardLabels, DictionaryEntry};
use crate::providers;

use super::cards::{CardTemplateBlockKey, CardTemplateLayout, LearningCardDraft};
use super::fill_blank::{
    FillBlankAlignment, FillBlankSectionLabels, FillBlankSpan, FillBlankToken,
};

pub(super) const MAX_ITEM_TEXT_CHARS: usize = 20_000;
pub(super) const MAX_SHORT_TEXT_CHARS: usize = 500;
pub(super) const MAX_SELECTED_TEXT_CHARS: usize = 2_000;
pub(super) const MAX_QUESTION_CHARS: usize = 1_000;
pub(super) const MAX_SELECTION_ANSWER_CHARS: usize = 20_000;
pub(super) const MAX_SELECTION_HISTORY_TURNS: usize = 6;
pub(super) const MAX_LANGUAGE_CHARS: usize = 35;
pub(super) const MAX_DICTIONARY_ENTRIES: usize = 32;
pub(super) const MAX_SUBTITLE_IDS: usize = 200;
pub(super) const MAX_SEGMENTS: usize = 100;
pub(super) const MAX_GRAMMAR_POINTS: usize = 100;
pub(super) const MAX_UNCERTAINTIES: usize = 50;
pub(super) const MAX_EXAMPLES: usize = 20;
pub(super) const MAX_CUSTOM_BLOCKS: usize = 12;
pub(super) const MAX_CUSTOM_BLOCK_NAME_CHARS: usize = 40;
pub(super) const MAX_CUSTOM_BLOCK_PROMPT_CHARS: usize = 500;
pub(super) const MAX_LAYOUT_BLOCKS: usize = 24;
pub(super) const MAX_LLM_RESPONSE_CHARS: usize = 80_000;
pub(super) const MAX_FILL_BLANK_SPANS: usize = 12;
pub(super) const MIN_FILL_BLANK_CHOICES: usize = 1;
pub(super) const MAX_FILL_BLANK_CHOICES: usize = 8;
pub(super) const MAX_FILL_BLANK_TOKENS: usize = 300;
pub(super) const MAX_FILL_BLANK_GRAMMAR_PARTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningKind {
    Word,
    Sentence,
    Excerpt,
}

impl LearningKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::Sentence => "sentence",
            Self::Excerpt => "excerpt",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "word" => Ok(Self::Word),
            "sentence" => Ok(Self::Sentence),
            "excerpt" => Ok(Self::Excerpt),
            _ => Err("Learning item kind is invalid".into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningStatus {
    Collected,
    Analyzed,
    CardDraft,
    Exported,
    Archived,
}

impl LearningStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collected => "collected",
            Self::Analyzed => "analyzed",
            Self::CardDraft => "card_draft",
            Self::Exported => "exported",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "collected" => Ok(Self::Collected),
            "analyzed" => Ok(Self::Analyzed),
            "card_draft" => Ok(Self::CardDraft),
            "exported" => Ok(Self::Exported),
            "archived" => Ok(Self::Archived),
            _ => Err("Learning item status is invalid".into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisTaskType {
    ContextualWordExplanation,
    SentenceAnalysis,
    WordForWordBreakdown,
    SessionReview,
}

impl AnalysisTaskType {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::ContextualWordExplanation => "contextual_word_explanation",
            Self::SentenceAnalysis => "sentence_analysis",
            Self::WordForWordBreakdown => "word_for_word_breakdown",
            Self::SessionReview => "session_review",
        }
    }
}

fn omitted_analysis_task_type() -> AnalysisTaskType {
    AnalysisTaskType::SentenceAnalysis
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningLevel {
    Beginner,
    Intermediate,
    Advanced,
}

impl LearningLevel {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Beginner => "beginner",
            Self::Intermediate => "intermediate",
            Self::Advanced => "advanced",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisFocus {
    #[default]
    Default,
    Simpler,
    Examples,
    Compare,
}

impl AnalysisFocus {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Simpler => "simpler",
            Self::Examples => "examples",
            Self::Compare => "compare",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisConfidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LearningSegment {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    pub role: String,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LearningGrammarPoint {
    pub form: String,
    pub meaning: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LearningExample {
    pub source: String,
    pub translation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LearningCustomBlockOutput {
    pub id: String,
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LearningAnalysis {
    /// May be omitted by model output; always overwritten with the requested task type after parsing.
    #[serde(default = "omitted_analysis_task_type")]
    pub task_type: AnalysisTaskType,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence_translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_meaning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_form: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of_speech: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
    #[serde(default)]
    pub segments: Vec<LearningSegment>,
    #[serde(default)]
    pub grammar_points: Vec<LearningGrammarPoint>,
    #[serde(default)]
    pub uncertainties: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_tip: Option<String>,
    #[serde(default)]
    pub examples: Vec<LearningExample>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_blocks: Vec<LearningCustomBlockOutput>,
    pub confidence: AnalysisConfidence,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub prompt_version: String,
}

impl LearningAnalysis {
    pub fn validate(&self) -> Result<(), String> {
        validate_text("analysis.summary", &self.summary, 1, MAX_ITEM_TEXT_CHARS)?;
        validate_optional_text(
            "analysis.sentence_translation",
            self.sentence_translation.as_deref(),
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_optional_text(
            "analysis.current_meaning",
            self.current_meaning.as_deref(),
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_optional_text(
            "analysis.reading",
            self.reading.as_deref(),
            MAX_SHORT_TEXT_CHARS,
        )?;
        validate_optional_text(
            "analysis.base_form",
            self.base_form.as_deref(),
            MAX_SHORT_TEXT_CHARS,
        )?;
        validate_optional_text(
            "analysis.part_of_speech",
            self.part_of_speech.as_deref(),
            100,
        )?;
        validate_optional_text("analysis.register", self.register.as_deref(), 100)?;
        validate_array_len("analysis.segments", self.segments.len(), MAX_SEGMENTS)?;
        for segment in &self.segments {
            validate_text(
                "analysis.segment.text",
                &segment.text,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
            validate_optional_text(
                "analysis.segment.reading",
                segment.reading.as_deref(),
                MAX_SHORT_TEXT_CHARS,
            )?;
            validate_text("analysis.segment.role", &segment.role, 1, 100)?;
            validate_text(
                "analysis.segment.explanation",
                &segment.explanation,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
        }
        validate_array_len(
            "analysis.grammar_points",
            self.grammar_points.len(),
            MAX_GRAMMAR_POINTS,
        )?;
        for point in &self.grammar_points {
            validate_text("analysis.grammar.form", &point.form, 1, 500)?;
            validate_text(
                "analysis.grammar.meaning",
                &point.meaning,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
            validate_text("analysis.grammar.note", &point.note, 0, MAX_ITEM_TEXT_CHARS)?;
        }
        validate_array_len(
            "analysis.uncertainties",
            self.uncertainties.len(),
            MAX_UNCERTAINTIES,
        )?;
        for uncertainty in &self.uncertainties {
            validate_text("analysis.uncertainty", uncertainty, 1, MAX_ITEM_TEXT_CHARS)?;
        }
        validate_optional_text(
            "analysis.memory_tip",
            self.memory_tip.as_deref(),
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_array_len("analysis.examples", self.examples.len(), MAX_EXAMPLES)?;
        for example in &self.examples {
            validate_text(
                "analysis.example.source",
                &example.source,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
            validate_text(
                "analysis.example.translation",
                &example.translation,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
        }
        validate_array_len(
            "analysis.custom_blocks",
            self.custom_blocks.len(),
            MAX_CUSTOM_BLOCKS,
        )?;
        for block in &self.custom_blocks {
            validate_identifier("analysis.custom_block.id", &block.id, 48)?;
            validate_text("analysis.custom_block.title", &block.title, 1, 100)?;
            validate_text(
                "analysis.custom_block.content",
                &block.content,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
        }
        validate_text("analysis.provider", &self.provider, 1, 100)?;
        validate_text("analysis.model", &self.model, 1, 200)?;
        validate_text("analysis.prompt_version", &self.prompt_version, 1, 100)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningItem {
    pub id: i64,
    pub kind: LearningKind,
    pub status: LearningStatus,
    pub source_text: String,
    pub working_text: String,
    pub selected_text: Option<String>,
    pub source_translation: Option<String>,
    pub source_language: Option<String>,
    #[serde(default)]
    pub source_translation_language: Option<String>,
    pub source_subtitle_ids: Vec<i64>,
    pub dictionary_entries: Vec<DictionaryEntry>,
    pub analysis: Option<LearningAnalysis>,
    pub draft: Option<LearningCardDraft>,
    #[serde(default)]
    pub analysis_stale: bool,
    #[serde(default)]
    pub draft_stale: bool,
    pub anki_note_id: Option<i64>,
    /// Indicates the draft was modified after export and needs re-exporting to overwrite the Anki note.
    #[serde(default)]
    pub anki_sync_pending: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningItemSummary {
    pub id: i64,
    pub kind: LearningKind,
    pub status: LearningStatus,
    pub source_text: String,
    pub working_text: String,
    pub selected_text: Option<String>,
    pub source_translation: Option<String>,
    pub source_language: Option<String>,
    #[serde(default)]
    pub source_translation_language: Option<String>,
    pub analysis_summary: Option<String>,
    pub has_analysis: bool,
    pub has_draft: bool,
    #[serde(default)]
    pub analysis_stale: bool,
    #[serde(default)]
    pub draft_stale: bool,
    pub anki_note_id: Option<i64>,
    #[serde(default)]
    pub anki_sync_pending: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl LearningItem {
    pub(super) fn current_analysis(&self) -> Option<&LearningAnalysis> {
        self.analysis.as_ref().filter(|_| !self.analysis_stale)
    }

    /// Marks an exported item as pending sync when its draft changes, keeping the original note ID for overwriting.
    pub fn mark_anki_sync_pending_if_changed(&mut self, draft: Option<&LearningCardDraft>) {
        if self.anki_note_id.is_some() && self.draft.as_ref() != draft {
            self.anki_sync_pending = true;
        }
    }

    pub fn active_status(&self) -> LearningStatus {
        if self.anki_note_id.is_some() {
            LearningStatus::Exported
        } else if self.draft.is_some() {
            LearningStatus::CardDraft
        } else if self.analysis.is_some() {
            LearningStatus::Analyzed
        } else {
            LearningStatus::Collected
        }
    }

    pub fn capture_keys(&self) -> Vec<String> {
        learning_capture_keys(
            self.kind,
            &self.source_subtitle_ids,
            self.selected_text.as_deref(),
            &self.source_text,
        )
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id <= 0 {
            return Err("Learning item ID must be positive".into());
        }
        validate_item_fields(ItemFieldRefs {
            source_text: &self.source_text,
            working_text: &self.working_text,
            selected_text: self.selected_text.as_deref(),
            source_translation: self.source_translation.as_deref(),
            source_language: self.source_language.as_deref(),
            source_translation_language: self.source_translation_language.as_deref(),
            source_subtitle_ids: &self.source_subtitle_ids,
            dictionary_entries: &self.dictionary_entries,
        })?;
        if let Some(analysis) = &self.analysis {
            analysis.validate()?;
        }
        if let Some(draft) = &self.draft {
            draft.validate()?;
        }
        if self.anki_note_id.is_some_and(|id| id <= 0) {
            return Err("Anki note ID must be positive".into());
        }
        validate_text("created_at", &self.created_at, 1, 64)?;
        validate_text("updated_at", &self.updated_at, 1, 64)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateLearningItem {
    pub kind: LearningKind,
    pub source_text: String,
    #[serde(default)]
    pub working_text: Option<String>,
    #[serde(default)]
    pub selected_text: Option<String>,
    #[serde(default)]
    pub source_translation: Option<String>,
    #[serde(default)]
    pub source_language: Option<String>,
    #[serde(default)]
    pub source_translation_language: Option<String>,
    #[serde(default)]
    pub source_subtitle_ids: Vec<i64>,
    #[serde(default)]
    pub dictionary_entries: Vec<DictionaryEntry>,
}

impl CreateLearningItem {
    pub fn capture_keys(&self) -> Vec<String> {
        learning_capture_keys(
            self.kind,
            &self.source_subtitle_ids,
            self.selected_text.as_deref(),
            &self.source_text,
        )
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_item_fields(ItemFieldRefs {
            source_text: &self.source_text,
            working_text: self.working_text.as_deref().unwrap_or(&self.source_text),
            selected_text: self.selected_text.as_deref(),
            source_translation: self.source_translation.as_deref(),
            source_language: self.source_language.as_deref(),
            source_translation_language: self.source_translation_language.as_deref(),
            source_subtitle_ids: &self.source_subtitle_ids,
            dictionary_entries: &self.dictionary_entries,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchLearningItem {
    #[serde(default, deserialize_with = "deserialize_present_value")]
    pub working_text: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_option")]
    pub source_translation: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_present_option")]
    pub source_language: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_present_option")]
    pub source_translation_language: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_present_option")]
    pub draft: Option<Option<LearningCardDraft>>,
}

impl PatchLearningItem {
    pub fn validate(&self) -> Result<(), String> {
        if self.working_text.is_none()
            && self.source_translation.is_none()
            && self.source_language.is_none()
            && self.source_translation_language.is_none()
            && self.draft.is_none()
        {
            return Err("Learning item patch must contain at least one supported field".into());
        }
        if let Some(working_text) = &self.working_text {
            validate_text("working_text", working_text, 1, MAX_ITEM_TEXT_CHARS)?;
        }
        if let Some(source_translation) = &self.source_translation {
            validate_optional_text(
                "source_translation",
                source_translation.as_deref(),
                MAX_ITEM_TEXT_CHARS,
            )?;
        }
        if let Some(source_language) = &self.source_language {
            validate_optional_text(
                "source_language",
                source_language.as_deref(),
                MAX_LANGUAGE_CHARS,
            )?;
        }
        if let Some(source_translation_language) = &self.source_translation_language {
            validate_optional_text(
                "source_translation_language",
                source_translation_language.as_deref(),
                MAX_LANGUAGE_CHARS,
            )?;
        }
        if let Some(Some(draft)) = &self.draft {
            draft.validate()?;
        }
        Ok(())
    }
}

fn learning_capture_keys(
    kind: LearningKind,
    subtitle_ids: &[i64],
    selected_text: Option<&str>,
    source_text: &str,
) -> Vec<String> {
    if kind == LearningKind::Word {
        let origin_id = subtitle_ids
            .first()
            .map(i64::to_string)
            .unwrap_or_else(|| "none".into());
        return vec![format!(
            "lookup:{origin_id}:{}:{source_text}",
            selected_text.unwrap_or("")
        )];
    }
    let mut sorted_ids = subtitle_ids.to_vec();
    sorted_ids.sort_unstable();
    sorted_ids.dedup();
    match sorted_ids.as_slice() {
        [] => Vec::new(),
        [id] => vec![format!("subtitle:{id}")],
        ids => vec![format!(
            "subtitles:{}",
            ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        )],
    }
}

fn deserialize_present_value<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn deserialize_present_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CustomAnalysisBlockSpec {
    pub id: String,
    pub name: String,
    pub prompt: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalyzeLearningItemRequest {
    pub task_type: AnalysisTaskType,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub speaking_language: Option<String>,
    pub explanation_language: String,
    pub level: LearningLevel,
    #[serde(default)]
    pub focus: AnalysisFocus,
    #[serde(default)]
    pub thinking_enabled: bool,
    #[serde(default)]
    pub reasoning_control: Option<ReasoningSetting>,
    #[serde(default)]
    pub custom_blocks: Vec<CustomAnalysisBlockSpec>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionQueryTurn {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionQueryRequest {
    pub selected_text: String,
    pub source_text: String,
    #[serde(default)]
    pub source_translation: Option<String>,
    #[serde(default)]
    pub source_language: Option<String>,
    pub question: String,
    #[serde(default)]
    pub history: Vec<SelectionQueryTurn>,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub model: String,
    pub explanation_language: String,
    pub level: LearningLevel,
    #[serde(default)]
    pub thinking_enabled: bool,
    #[serde(default)]
    pub reasoning_control: Option<ReasoningSetting>,
}

impl SelectionQueryRequest {
    pub fn validate(&self) -> Result<(), String> {
        validate_text(
            "selected_text",
            &self.selected_text,
            1,
            MAX_SELECTED_TEXT_CHARS,
        )?;
        validate_text("source_text", &self.source_text, 1, MAX_ITEM_TEXT_CHARS)?;
        validate_optional_text(
            "source_translation",
            self.source_translation.as_deref(),
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_optional_text(
            "source_language",
            self.source_language.as_deref(),
            MAX_LANGUAGE_CHARS,
        )?;
        validate_text("question", &self.question, 1, MAX_QUESTION_CHARS)?;
        validate_array_len("history", self.history.len(), MAX_SELECTION_HISTORY_TURNS)?;
        for turn in &self.history {
            validate_text("history.question", &turn.question, 1, MAX_QUESTION_CHARS)?;
            validate_text(
                "history.answer",
                &turn.answer,
                1,
                MAX_SELECTION_ANSWER_CHARS,
            )?;
            if turn.question.trim().is_empty() || turn.answer.trim().is_empty() {
                return Err("history turns cannot be blank".into());
            }
        }
        for (label, value) in [
            ("selected_text", self.selected_text.as_str()),
            ("source_text", self.source_text.as_str()),
            ("question", self.question.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(format!("{label} cannot be blank"));
            }
        }
        validate_identifier("profile_id", &self.profile_id, 64)?;
        validate_text("model", &self.model, 1, 200)?;
        if self.model.trim() != self.model || self.model.chars().any(char::is_control) {
            return Err("model must be a single-line identifier".into());
        }
        if !providers::is_valid_translation_language(&self.explanation_language) {
            return Err("explanation_language is invalid".into());
        }
        if let Some(control) = &self.reasoning_control {
            control.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectionQueryResponse {
    pub answer: String,
    pub provider: String,
    pub model: String,
    pub prompt_version: &'static str,
}

impl AnalyzeLearningItemRequest {
    pub fn validate(&self) -> Result<(), String> {
        validate_identifier("profile_id", &self.profile_id, 64)?;
        validate_text("model", &self.model, 1, 200)?;
        if self.model.trim() != self.model || self.model.chars().any(char::is_control) {
            return Err("model must be a single-line identifier".into());
        }
        if let Some(speaking_language) = &self.speaking_language
            && !providers::is_valid_translation_language(speaking_language)
        {
            return Err("speaking_language is invalid".into());
        }
        if !providers::is_valid_translation_language(&self.explanation_language) {
            return Err("explanation_language is invalid".into());
        }
        if let Some(control) = &self.reasoning_control {
            control.validate()?;
        }
        validate_array_len("custom_blocks", self.custom_blocks.len(), MAX_CUSTOM_BLOCKS)?;
        let mut seen_custom_ids = HashSet::new();
        for block in &self.custom_blocks {
            validate_identifier("custom_blocks.id", &block.id, 48)?;
            if !seen_custom_ids.insert(block.id.as_str()) {
                return Err("custom_blocks cannot contain duplicate ids".into());
            }
            validate_text(
                "custom_blocks.name",
                block.name.trim(),
                1,
                MAX_CUSTOM_BLOCK_NAME_CHARS,
            )?;
            validate_text(
                "custom_blocks.prompt",
                block.prompt.trim(),
                1,
                MAX_CUSTOM_BLOCK_PROMPT_CHARS,
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillBlankPrepareRequest {
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub speaking_language: Option<String>,
    pub explanation_language: String,
    #[serde(default)]
    pub native_text: Option<String>,
    #[serde(default)]
    pub thinking_enabled: bool,
    #[serde(default)]
    pub reasoning_control: Option<ReasoningSetting>,
}

impl FillBlankPrepareRequest {
    pub fn validate(&self) -> Result<(), String> {
        validate_identifier("profile_id", &self.profile_id, 64)?;
        validate_text("model", &self.model, 1, 200)?;
        if self.model.trim() != self.model || self.model.chars().any(char::is_control) {
            return Err("model must be a single-line identifier".into());
        }
        if let Some(speaking_language) = &self.speaking_language
            && !providers::is_valid_translation_language(speaking_language)
        {
            return Err("speaking_language is invalid".into());
        }
        if !providers::is_valid_translation_language(&self.explanation_language) {
            return Err("explanation_language is invalid".into());
        }
        validate_optional_text(
            "native_text",
            self.native_text.as_deref(),
            MAX_ITEM_TEXT_CHARS,
        )?;
        if let Some(control) = &self.reasoning_control {
            control.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FillBlankPrepareResponse {
    pub learning_sentence: String,
    pub native_sentence: String,
    pub learning_tokens: Vec<FillBlankToken>,
    pub native_tokens: Vec<FillBlankToken>,
    pub alignments: Vec<FillBlankAlignment>,
    pub provider: String,
    pub model: String,
    pub prompt_version: String,
}

fn default_fill_blank_choice_count() -> usize {
    4
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillBlankGenerateRequest {
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub speaking_language: Option<String>,
    pub explanation_language: String,
    pub level: LearningLevel,
    #[serde(default)]
    pub thinking_enabled: bool,
    #[serde(default)]
    pub reasoning_control: Option<ReasoningSetting>,
    #[serde(default)]
    pub native_sentence: Option<String>,
    #[serde(default)]
    pub blanks: Vec<FillBlankSpan>,
    #[serde(default)]
    pub selected_native_texts: Vec<String>,
    #[serde(default = "default_fill_blank_choice_count")]
    pub choice_count: usize,
    #[serde(default)]
    pub include_native_on_front: bool,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub layout: Option<CardTemplateLayout>,
    #[serde(default)]
    pub section_labels: Option<FillBlankSectionLabels>,
    #[serde(default)]
    pub block_labels: Option<HashMap<CardTemplateBlockKey, String>>,
}

impl FillBlankGenerateRequest {
    pub fn validate(&self) -> Result<(), String> {
        validate_identifier("profile_id", &self.profile_id, 64)?;
        validate_text("model", &self.model, 1, 200)?;
        if self.model.trim() != self.model || self.model.chars().any(char::is_control) {
            return Err("model must be a single-line identifier".into());
        }
        if let Some(speaking_language) = &self.speaking_language
            && !providers::is_valid_translation_language(speaking_language)
        {
            return Err("speaking_language is invalid".into());
        }
        if !providers::is_valid_translation_language(&self.explanation_language) {
            return Err("explanation_language is invalid".into());
        }
        if let Some(control) = &self.reasoning_control {
            control.validate()?;
        }
        validate_optional_text(
            "native_sentence",
            self.native_sentence.as_deref(),
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_array_len("blanks", self.blanks.len(), MAX_FILL_BLANK_SPANS)?;
        for span in &self.blanks {
            validate_text("blanks.text", &span.text, 1, MAX_SHORT_TEXT_CHARS)?;
        }
        validate_array_len(
            "selected_native_texts",
            self.selected_native_texts.len(),
            MAX_FILL_BLANK_SPANS,
        )?;
        for text in &self.selected_native_texts {
            validate_text("selected_native_texts.item", text, 1, MAX_SHORT_TEXT_CHARS)?;
        }
        if self.blanks.is_empty() && self.selected_native_texts.is_empty() {
            return Err("Select at least one word in the Learning or Native sentence".into());
        }
        if !(MIN_FILL_BLANK_CHOICES..=MAX_FILL_BLANK_CHOICES).contains(&self.choice_count) {
            return Err(format!(
                "choice_count must be between {MIN_FILL_BLANK_CHOICES} and {MAX_FILL_BLANK_CHOICES}"
            ));
        }
        if let Some(template_id) = &self.template_id {
            validate_identifier("template_id", template_id, 64)?;
        }
        if let Some(layout) = &self.layout {
            layout.validate()?;
        }
        if let Some(labels) = &self.section_labels {
            labels.validate()?;
        }
        if let Some(block_labels) = &self.block_labels {
            validate_array_len("block_labels", block_labels.len(), 32)?;
            for label in block_labels.values() {
                validate_text("block_labels.value", label, 1, 100)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportLearningItemRequest {
    #[serde(default)]
    pub labels: Option<CardLabels>,
}

struct ItemFieldRefs<'a> {
    source_text: &'a str,
    working_text: &'a str,
    selected_text: Option<&'a str>,
    source_translation: Option<&'a str>,
    source_language: Option<&'a str>,
    source_translation_language: Option<&'a str>,
    source_subtitle_ids: &'a [i64],
    dictionary_entries: &'a [DictionaryEntry],
}

fn validate_item_fields(fields: ItemFieldRefs<'_>) -> Result<(), String> {
    validate_text("source_text", fields.source_text, 1, MAX_ITEM_TEXT_CHARS)?;
    validate_text("working_text", fields.working_text, 1, MAX_ITEM_TEXT_CHARS)?;
    validate_optional_text("selected_text", fields.selected_text, MAX_ITEM_TEXT_CHARS)?;
    validate_optional_text(
        "source_translation",
        fields.source_translation,
        MAX_ITEM_TEXT_CHARS,
    )?;
    validate_optional_text(
        "source_language",
        fields.source_language,
        MAX_LANGUAGE_CHARS,
    )?;
    validate_optional_text(
        "source_translation_language",
        fields.source_translation_language,
        MAX_LANGUAGE_CHARS,
    )?;
    validate_array_len(
        "source_subtitle_ids",
        fields.source_subtitle_ids.len(),
        MAX_SUBTITLE_IDS,
    )?;
    if fields.source_subtitle_ids.iter().any(|id| *id <= 0) {
        return Err("source_subtitle_ids must contain positive integers".into());
    }
    validate_array_len(
        "dictionary_entries",
        fields.dictionary_entries.len(),
        MAX_DICTIONARY_ENTRIES,
    )?;
    for entry in fields.dictionary_entries {
        validate_text("dictionary.term", &entry.term, 1, MAX_SHORT_TEXT_CHARS)?;
        validate_text(
            "dictionary.language",
            &entry.language,
            1,
            MAX_LANGUAGE_CHARS,
        )?;
        validate_text(
            "dictionary.definition",
            &entry.definition,
            1,
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_optional_text(
            "dictionary.reading",
            entry.reading.as_deref(),
            MAX_SHORT_TEXT_CHARS,
        )?;
        validate_optional_text(
            "dictionary.dictionary",
            entry.dictionary.as_deref(),
            MAX_SHORT_TEXT_CHARS,
        )?;
    }
    Ok(())
}

pub(super) fn validate_identifier(label: &str, value: &str, maximum: usize) -> Result<(), String> {
    if value.is_empty()
        || value.len() > maximum
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(format!("{label} is invalid"));
    }
    Ok(())
}

pub(super) fn validate_text(
    label: &str,
    value: &str,
    minimum: usize,
    maximum: usize,
) -> Result<(), String> {
    let length = value.chars().count();
    if !(minimum..=maximum).contains(&length) {
        return Err(format!(
            "{label} length must be between {minimum} and {maximum} characters"
        ));
    }
    Ok(())
}

pub(super) fn validate_optional_text(
    label: &str,
    value: Option<&str>,
    maximum: usize,
) -> Result<(), String> {
    if value.is_some_and(|value| value.chars().count() > maximum) {
        return Err(format!("{label} cannot exceed {maximum} characters"));
    }
    Ok(())
}

pub(super) fn validate_array_len(label: &str, length: usize, maximum: usize) -> Result<(), String> {
    if length > maximum {
        return Err(format!(
            "{label} cannot contain more than {maximum} entries"
        ));
    }
    Ok(())
}

pub(super) fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::learning::test_support::{request, selection_request};

    #[test]
    fn old_learning_requests_default_to_disabled_thinking() {
        let analysis: AnalyzeLearningItemRequest = serde_json::from_value(json!({
            "task_type": "sentence_analysis", "profile_id": "profile", "model": "gpt-test",
            "explanation_language": "en", "level": "intermediate"
        }))
        .unwrap();
        assert!(!analysis.thinking_enabled);
        assert!(analysis.reasoning_control.is_none());
        let selection: SelectionQueryRequest = serde_json::from_value(json!({
            "selected_text": "eat", "source_text": "I eat", "question": "Explain",
            "profile_id": "profile", "model": "gpt-test",
            "explanation_language": "en", "level": "intermediate"
        }))
        .unwrap();
        assert!(!selection.thinking_enabled);
        assert!(selection.reasoning_control.is_none());
    }

    #[test]
    fn learning_requests_accept_explicit_reasoning_controls() {
        let analysis: AnalyzeLearningItemRequest = serde_json::from_value(json!({
            "task_type": "sentence_analysis", "profile_id": "profile", "model": "gpt-test",
            "explanation_language": "en", "level": "intermediate", "thinking_enabled": true,
            "reasoning_control": { "type": "effort", "value": "high" }
        }))
        .unwrap();
        assert!(analysis.thinking_enabled);
        assert_eq!(
            analysis.reasoning_control,
            Some(ReasoningSetting::Effort("high".into()))
        );
        let selection: SelectionQueryRequest = serde_json::from_value(json!({
            "selected_text": "eat", "source_text": "I eat", "question": "Explain",
            "profile_id": "profile", "model": "gpt-test",
            "explanation_language": "en", "level": "intermediate", "thinking_enabled": true,
            "reasoning_control": { "type": "budget_tokens", "value": 4096 }
        }))
        .unwrap();
        assert!(selection.thinking_enabled);
        assert_eq!(
            selection.reasoning_control,
            Some(ReasoningSetting::BudgetTokens(4096))
        );
    }

    #[test]
    fn learning_requests_reject_invalid_reasoning_controls() {
        for control in [
            ReasoningSetting::Effort(String::new()),
            ReasoningSetting::Effort(" high ".into()),
            ReasoningSetting::BudgetTokens(0),
            ReasoningSetting::BudgetTokens(-2),
        ] {
            let mut analysis = request();
            analysis.reasoning_control = Some(control.clone());
            assert!(analysis.validate().is_err());
            let mut selection = selection_request();
            selection.reasoning_control = Some(control);
            assert!(selection.validate().is_err());
        }
    }

    #[test]
    fn validates_selection_query_boundaries() {
        let mut request = selection_request();
        assert!(request.validate().is_ok());

        request.question = " ".into();
        assert!(request.validate().is_err());
        request = selection_request();
        request.selected_text = "x".repeat(MAX_SELECTED_TEXT_CHARS + 1);
        assert!(request.validate().is_err());
    }

    #[test]
    fn patch_rejects_status_and_distinguishes_missing_and_null_draft() {
        let missing: PatchLearningItem =
            serde_json::from_str(r#"{"working_text":"updated"}"#).unwrap();
        assert!(missing.draft.is_none());
        assert!(serde_json::from_str::<PatchLearningItem>(r#"{"status":"archived"}"#).is_err());
        let cleared: PatchLearningItem = serde_json::from_str(r#"{"draft":null}"#).unwrap();
        assert_eq!(cleared.draft, Some(None));
        let labels = serde_json::from_str::<LearningCardDraft>(
            r#"{"card_type":"vocabulary","term":"x","definition":"y","labels":null}"#,
        );
        assert!(labels.is_err());
        assert!(serde_json::from_str::<PatchLearningItem>(r#"{"working_text":null}"#).is_err());
        assert!(serde_json::from_str::<PatchLearningItem>(r#"{"status":null}"#).is_err());
    }
}
