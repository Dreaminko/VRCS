//! Shared learning notebook persistence and card-draft DTOs.

use serde::{Deserialize, Deserializer, Serialize};

use super::{CardLabels, CardRequest, DictionaryEntry};

pub(crate) const MAX_ITEM_TEXT_CHARS: usize = 20_000;
pub(crate) const MAX_SHORT_TEXT_CHARS: usize = 500;
pub(crate) const MAX_LANGUAGE_CHARS: usize = 35;
pub(crate) const MAX_DICTIONARY_ENTRIES: usize = 32;
pub(crate) const MAX_SUBTITLE_IDS: usize = 200;
pub(crate) const MAX_SEGMENTS: usize = 100;
pub(crate) const MAX_GRAMMAR_POINTS: usize = 100;
pub(crate) const MAX_UNCERTAINTIES: usize = 50;
pub(crate) const MAX_EXAMPLES: usize = 20;
pub(crate) const MAX_CUSTOM_BLOCKS: usize = 12;
pub(crate) const MAX_FILL_BLANK_SPANS: usize = 12;
pub(crate) const MIN_FILL_BLANK_CHOICES: usize = 1;
pub(crate) const MAX_FILL_BLANK_CHOICES: usize = 8;
pub(crate) const MAX_FILL_BLANK_GRAMMAR_PARTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningCardType {
    Vocabulary,
    Sentence,
    FillBlank,
    WordForWordBreakdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FillBlankSpan {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FillBlankVocabEntry {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    pub meaning: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FillBlankGrammarPart {
    pub segment: String,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FillBlankGrammarEntry {
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_form: Option<String>,
    #[serde(default)]
    pub parts: Vec<FillBlankGrammarPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FillBlankCardData {
    pub learning_sentence: String,
    #[serde(default)]
    pub native_sentence: String,
    #[serde(default)]
    pub blanks: Vec<FillBlankSpan>,
    #[serde(default)]
    pub include_native_on_front: bool,
    #[serde(default)]
    pub choices: Vec<Vec<String>>,
    #[serde(default)]
    pub correct_choice_index: usize,
    #[serde(default)]
    pub vocabulary_breakdown: Vec<FillBlankVocabEntry>,
    #[serde(default)]
    pub grammar_notes: Vec<FillBlankGrammarEntry>,
}

impl FillBlankCardData {
    pub fn validate(&self) -> Result<(), String> {
        validate_text(
            "fill_blank.learning_sentence",
            &self.learning_sentence,
            1,
            MAX_ITEM_TEXT_CHARS,
        )?;
        validate_text(
            "fill_blank.native_sentence",
            &self.native_sentence,
            0,
            MAX_ITEM_TEXT_CHARS,
        )?;
        apply_blank_spans(&self.learning_sentence, &self.blanks)?;
        if !self.choices.is_empty() {
            if !(MIN_FILL_BLANK_CHOICES..=MAX_FILL_BLANK_CHOICES).contains(&self.choices.len()) {
                return Err(format!(
                    "fill_blank.choices must contain between {MIN_FILL_BLANK_CHOICES} and {MAX_FILL_BLANK_CHOICES} options"
                ));
            }
            if self.correct_choice_index >= self.choices.len() {
                return Err("fill_blank.correct_choice_index is out of bounds".into());
            }
            for choice in &self.choices {
                if choice.len() != self.blanks.len() {
                    return Err("Each fill_blank choice must match the number of blanks".into());
                }
                for item in choice {
                    validate_text("fill_blank.choice_item", item, 1, MAX_SHORT_TEXT_CHARS)?;
                }
            }
        }
        validate_array_len(
            "fill_blank.vocabulary_breakdown",
            self.vocabulary_breakdown.len(),
            MAX_FILL_BLANK_SPANS,
        )?;
        for entry in &self.vocabulary_breakdown {
            validate_text(
                "fill_blank.vocab.text",
                &entry.text,
                1,
                MAX_SHORT_TEXT_CHARS,
            )?;
            validate_optional_text(
                "fill_blank.vocab.reading",
                entry.reading.as_deref(),
                MAX_SHORT_TEXT_CHARS,
            )?;
            validate_text(
                "fill_blank.vocab.meaning",
                &entry.meaning,
                1,
                MAX_ITEM_TEXT_CHARS,
            )?;
        }
        validate_array_len(
            "fill_blank.grammar_notes",
            self.grammar_notes.len(),
            MAX_FILL_BLANK_SPANS,
        )?;
        for entry in &self.grammar_notes {
            validate_text(
                "fill_blank.grammar.target",
                &entry.target,
                1,
                MAX_SHORT_TEXT_CHARS,
            )?;
            validate_optional_text(
                "fill_blank.grammar.base_form",
                entry.base_form.as_deref(),
                MAX_SHORT_TEXT_CHARS,
            )?;
            validate_array_len(
                "fill_blank.grammar.parts",
                entry.parts.len(),
                MAX_FILL_BLANK_GRAMMAR_PARTS,
            )?;
            for part in &entry.parts {
                validate_text(
                    "fill_blank.grammar.part.segment",
                    &part.segment,
                    1,
                    MAX_SHORT_TEXT_CHARS,
                )?;
                validate_text(
                    "fill_blank.grammar.part.explanation",
                    &part.explanation,
                    1,
                    MAX_ITEM_TEXT_CHARS,
                )?;
            }
            validate_optional_text(
                "fill_blank.grammar.summary",
                entry.summary.as_deref(),
                MAX_ITEM_TEXT_CHARS,
            )?;
        }
        Ok(())
    }
}

pub fn apply_blank_spans(
    sentence: &str,
    spans: &[FillBlankSpan],
) -> Result<(String, Vec<FillBlankSpan>), String> {
    if spans.is_empty() {
        return Err("Select at least one word to blank".into());
    }
    if spans.len() > MAX_FILL_BLANK_SPANS {
        return Err(format!(
            "Cannot select more than {MAX_FILL_BLANK_SPANS} blanks"
        ));
    }
    let chars: Vec<char> = sentence.chars().collect();
    let mut sorted = spans.to_vec();
    sorted.sort_by_key(|span| (span.start, span.end));
    let mut blanked = String::with_capacity(sentence.len() + sorted.len() * 4);
    let mut cursor = 0usize;
    for span in &sorted {
        if span.start >= span.end || span.end > chars.len() {
            return Err("Blank span is out of bounds".into());
        }
        if span.start < cursor {
            return Err("Blank spans cannot overlap".into());
        }
        let actual: String = chars[span.start..span.end].iter().collect();
        if actual != span.text {
            return Err("Blank span text does not match the sentence".into());
        }
        for &ch in &chars[cursor..span.start] {
            blanked.push(ch);
        }
        blanked.push_str("____");
        cursor = span.end;
    }
    for &ch in &chars[cursor..] {
        blanked.push(ch);
    }
    Ok((blanked, sorted))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LearningCardDraft {
    pub card_type: LearningCardType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    pub term: String,
    #[serde(default)]
    pub reading: Option<String>,
    pub definition: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub dictionary: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_blank: Option<FillBlankCardData>,
}

impl LearningCardDraft {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(template_id) = &self.template_id {
            validate_identifier("draft.template_id", template_id, 64)?;
        }
        if let Some(fill_blank) = &self.fill_blank {
            fill_blank.validate()?;
        }
        self.card_request().validate_draft()
    }

    pub fn card_request(&self) -> CardRequest {
        self.card_request_with_labels(None)
    }

    pub fn card_request_with_labels(&self, labels: Option<CardLabels>) -> CardRequest {
        CardRequest {
            card_type: Some(self.card_type),
            term: self.term.clone(),
            reading: self.reading.clone(),
            definition: self.definition.clone(),
            context: self.context.clone(),
            dictionary: self.dictionary.clone(),
            language: self.language.clone(),
            labels,
            fill_blank: self.fill_blank.clone(),
        }
    }

    pub(crate) fn from_card(
        card_type: LearningCardType,
        template_id: Option<String>,
        card: CardRequest,
    ) -> Self {
        Self {
            card_type,
            template_id,
            term: card.term,
            reading: card.reading,
            definition: card.definition,
            context: card.context,
            dictionary: card.dictionary,
            language: card.language,
            fill_blank: card.fill_blank,
        }
    }
}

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
    pub(crate) fn as_str(self) -> &'static str {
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
    pub(crate) fn as_str(self) -> &'static str {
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
    pub(crate) fn as_str(self) -> &'static str {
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
    pub(crate) fn current_analysis(&self) -> Option<&LearningAnalysis> {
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

pub(crate) fn validate_identifier(label: &str, value: &str, maximum: usize) -> Result<(), String> {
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

pub(crate) fn validate_text(
    label: &str,
    value: &str,
    minimum: usize,
    maximum: usize,
) -> Result<(), String> {
    super::validate_text(label, value, minimum, maximum)
}

pub(crate) fn validate_optional_text(
    label: &str,
    value: Option<&str>,
    maximum: usize,
) -> Result<(), String> {
    super::validate_optional_text(label, value, maximum)
}

pub(crate) fn validate_array_len(label: &str, length: usize, maximum: usize) -> Result<(), String> {
    if length > maximum {
        return Err(format!(
            "{label} cannot contain more than {maximum} entries"
        ));
    }
    Ok(())
}

pub(crate) fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}
