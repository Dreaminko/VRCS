use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::models::{CardLabels, CardRequest, DictionaryEntry};

use super::fill_blank::{
    FillBlankCardData, FillBlankSectionLabels, FillBlankSpan, apply_blank_spans,
    render_fill_blank_draft,
};
use super::models::{
    LearningAnalysis, LearningItem, LearningKind, MAX_FILL_BLANK_SPANS, MAX_LAYOUT_BLOCKS,
    MAX_SHORT_TEXT_CHARS, non_empty, validate_array_len, validate_identifier, validate_text,
};
use super::prompts::truncate_card_term;
use super::service::{LearningError, learning_error};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningCardType {
    Vocabulary,
    Sentence,
    FillBlank,
    WordForWordBreakdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardTemplateBlock {
    Reading,
    Meaning,
    SourceSentence,
    SentenceTranslation,
    ContextualMeaning,
    Summary,
    WordFacts,
    Segments,
    GrammarPoints,
    MemoryTip,
    Examples,
}

impl CardTemplateBlock {
    fn default_label(self) -> &'static str {
        match self {
            Self::Reading => "Reading",
            Self::Meaning => "Meaning",
            Self::SourceSentence => "Original Sentence",
            Self::SentenceTranslation => "Full Translation",
            Self::ContextualMeaning => "Meaning in Context",
            Self::Summary => "Summary",
            Self::WordFacts => "Details",
            Self::Segments => "Word Breakdown",
            Self::GrammarPoints => "Grammar & Suffix Notes",
            Self::MemoryTip => "Memory Tip",
            Self::Examples => "Examples",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CardTemplateBlockKey {
    Builtin(CardTemplateBlock),
    Custom(String),
}

impl<'de> Deserialize<'de> for CardTemplateBlockKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        if let Some(id) = raw.strip_prefix("custom:") {
            validate_identifier("layout.block", id, 48).map_err(serde::de::Error::custom)?;
            return Ok(Self::Custom(id.to_owned()));
        }
        serde_json::from_value::<CardTemplateBlock>(Value::String(raw))
            .map(Self::Builtin)
            .map_err(|_| serde::de::Error::custom("invalid card template block"))
    }
}

impl Serialize for CardTemplateBlockKey {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Builtin(block) => block.serialize(serializer),
            Self::Custom(id) => serializer.serialize_str(&format!("custom:{id}")),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CardTemplateLayout {
    #[serde(default)]
    pub front: Vec<CardTemplateBlockKey>,
    #[serde(default)]
    pub back: Vec<CardTemplateBlockKey>,
}

impl CardTemplateLayout {
    pub fn validate(&self) -> Result<(), String> {
        validate_array_len("layout.front", self.front.len(), MAX_LAYOUT_BLOCKS)?;
        validate_array_len("layout.back", self.back.len(), MAX_LAYOUT_BLOCKS)?;
        let mut seen = HashSet::new();
        for block in self.front.iter().chain(&self.back) {
            if !seen.insert(block) {
                return Err("layout cannot contain duplicate blocks".into());
            }
        }
        Ok(())
    }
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

    fn from_card(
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

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftSectionLabels {
    pub sentence_and_translation: String,
    pub word_breakdown: String,
    pub grammar_suffix_notes: String,
}

impl DraftSectionLabels {
    pub fn validate(&self) -> Result<(), String> {
        validate_text(
            "section_labels.sentence_and_translation",
            &self.sentence_and_translation,
            1,
            100,
        )?;
        validate_text(
            "section_labels.word_breakdown",
            &self.word_breakdown,
            1,
            100,
        )?;
        validate_text(
            "section_labels.grammar_suffix_notes",
            &self.grammar_suffix_notes,
            1,
            100,
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateLearningDraftRequest {
    pub card_type: LearningCardType,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub layout: Option<CardTemplateLayout>,
    #[serde(default)]
    pub section_labels: Option<DraftSectionLabels>,
    #[serde(default)]
    pub block_labels: Option<HashMap<CardTemplateBlockKey, String>>,
    #[serde(default)]
    pub fill_blank_spans: Option<Vec<FillBlankSpan>>,
    #[serde(default)]
    pub include_native_on_front: Option<bool>,
    #[serde(default)]
    pub fill_blank_labels: Option<FillBlankSectionLabels>,
}

impl CreateLearningDraftRequest {
    fn section_labels_or_default(&self) -> FillBlankSectionLabels {
        self.fill_blank_labels.clone().unwrap_or_default()
    }

    pub fn validate(&self) -> Result<(), String> {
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
        if let Some(spans) = &self.fill_blank_spans {
            validate_array_len("fill_blank_spans", spans.len(), MAX_FILL_BLANK_SPANS)?;
            for span in spans {
                validate_text("fill_blank_spans.text", &span.text, 1, MAX_SHORT_TEXT_CHARS)?;
            }
        }
        if let Some(labels) = &self.fill_blank_labels {
            labels.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub fn generate_draft(
    item: &LearningItem,
    card_type: LearningCardType,
) -> Result<LearningCardDraft, LearningError> {
    generate_draft_with_labels(item, card_type, None)
}

#[cfg(test)]
pub fn generate_draft_with_labels(
    item: &LearningItem,
    card_type: LearningCardType,
    section_labels: Option<&DraftSectionLabels>,
) -> Result<LearningCardDraft, LearningError> {
    generate_draft_with_options(item, card_type, None, None, section_labels, None)
}

pub fn generate_draft_for_request(
    item: &LearningItem,
    request: &CreateLearningDraftRequest,
) -> Result<LearningCardDraft, LearningError> {
    if request.card_type == LearningCardType::FillBlank
        && let Some(spans) = request.fill_blank_spans.as_deref()
        && !spans.is_empty()
    {
        let learning_sentence = item.working_text.trim();
        let (_, sorted_blanks) = apply_blank_spans(learning_sentence, spans)
            .map_err(|detail| learning_error("learning.invalid_request", detail, false))?;
        let native_sentence = item
            .current_analysis()
            .and_then(|value| non_empty(value.sentence_translation.as_deref()))
            .or_else(|| non_empty(item.source_translation.as_deref()))
            .unwrap_or_default()
            .to_owned();
        let correct: Vec<String> = sorted_blanks.iter().map(|span| span.text.clone()).collect();
        let data = FillBlankCardData {
            learning_sentence: learning_sentence.to_owned(),
            native_sentence,
            blanks: sorted_blanks,
            include_native_on_front: request.include_native_on_front.unwrap_or(false),
            choices: vec![correct],
            correct_choice_index: 0,
            vocabulary_breakdown: Vec::new(),
            grammar_notes: Vec::new(),
        };
        let dictionary = select_dictionary_entry(
            &item.dictionary_entries,
            non_empty(item.selected_text.as_deref()).unwrap_or(learning_sentence),
            None,
        );
        let language = item
            .source_language
            .clone()
            .or_else(|| dictionary.map(|entry| entry.language.clone()));
        let dictionary_name = dictionary
            .and_then(|entry| non_empty(entry.dictionary.as_deref()))
            .map(str::to_owned);
        return render_fill_blank_draft(
            data,
            request.section_labels_or_default(),
            request.template_id.clone(),
            dictionary_name,
            language,
        );
    }
    generate_draft_with_options(
        item,
        request.card_type,
        request.template_id.clone(),
        request.layout.as_ref(),
        request.section_labels.as_ref(),
        request.block_labels.as_ref(),
    )
}

pub fn generate_draft_with_options(
    item: &LearningItem,
    card_type: LearningCardType,
    template_id: Option<String>,
    layout: Option<&CardTemplateLayout>,
    section_labels: Option<&DraftSectionLabels>,
    block_labels: Option<&HashMap<CardTemplateBlockKey, String>>,
) -> Result<LearningCardDraft, LearningError> {
    let analysis = item.current_analysis();
    let base_form = analysis.and_then(|value| non_empty(value.base_form.as_deref()));
    let selected = non_empty(item.selected_text.as_deref())
        .or(base_form)
        .unwrap_or(item.working_text.trim());
    let dictionary = select_dictionary_entry(&item.dictionary_entries, selected, base_form);
    // For sentence items, `analysis.reading` covers the entire sentence and must not be used as a fallback reading for vocabulary cards.
    let reading = dictionary
        .and_then(|entry| non_empty(entry.reading.as_deref()))
        .or_else(|| {
            analysis
                .filter(|_| item.kind == LearningKind::Word)
                .and_then(|value| non_empty(value.reading.as_deref()))
        })
        .map(str::to_owned);
    let language = item
        .source_language
        .clone()
        .or_else(|| dictionary.map(|entry| entry.language.clone()));
    let dictionary_name = dictionary
        .and_then(|entry| non_empty(entry.dictionary.as_deref()))
        .map(str::to_owned);
    let meaning = dictionary
        .and_then(|entry| non_empty(Some(&entry.definition)))
        .or_else(|| analysis.and_then(|value| non_empty(value.current_meaning.as_deref())))
        .or_else(|| analysis.and_then(|value| non_empty(Some(&value.summary))))
        .or_else(|| non_empty(item.source_translation.as_deref()))
        .map(str::to_owned)
        .unwrap_or_default();

    let card = if let Some(layout) = layout {
        let (term_head, fill_source, fill_target, resolved_reading) = match card_type {
            LearningCardType::Vocabulary => (
                truncate_card_term(selected, MAX_SHORT_TEXT_CHARS),
                item.working_text.trim(),
                None,
                reading,
            ),
            LearningCardType::Sentence | LearningCardType::WordForWordBreakdown => (
                truncate_card_term(&item.working_text, MAX_SHORT_TEXT_CHARS),
                item.working_text.trim(),
                None,
                reading,
            ),
            LearningCardType::FillBlank => {
                let (source, target) = fill_blank_target(item).ok_or_else(|| {
                    learning_error(
                        "learning.draft_unavailable",
                        "The selected text is not present in the learning item",
                        false,
                    )
                })?;
                (
                    truncate_card_term(&source.replacen(target, "____", 1), MAX_SHORT_TEXT_CHARS),
                    source.trim(),
                    Some(target),
                    fill_blank_reading(item, target),
                )
            }
        };

        let front_reading = layout
            .front
            .contains(&CardTemplateBlockKey::Builtin(CardTemplateBlock::Reading))
            .then_some(resolved_reading.clone())
            .flatten();
        let has_dedicated_reading = layout
            .front
            .iter()
            .chain(&layout.back)
            .any(|block| *block == CardTemplateBlockKey::Builtin(CardTemplateBlock::Reading));

        let resolve_block = |block: &CardTemplateBlockKey| -> Option<String> {
            match block {
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Reading) => {
                    resolved_reading.clone()
                }
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Meaning) => match card_type {
                    LearningCardType::FillBlank => fill_target.map(|target| {
                        if meaning.is_empty() {
                            target.to_owned()
                        } else {
                            format!("{target}\n{meaning}")
                        }
                    }),
                    LearningCardType::Sentence => non_empty(item.source_translation.as_deref())
                        .map(str::to_owned)
                        .or_else(|| analysis.map(|value| value.summary.clone()))
                        .or_else(|| non_empty(Some(&meaning)).map(str::to_owned)),
                    LearningCardType::Vocabulary | LearningCardType::WordForWordBreakdown => {
                        non_empty(Some(&meaning)).map(str::to_owned)
                    }
                },
                CardTemplateBlockKey::Builtin(CardTemplateBlock::SourceSentence) => {
                    non_empty(Some(fill_source)).map(str::to_owned)
                }
                CardTemplateBlockKey::Builtin(CardTemplateBlock::SentenceTranslation) => analysis
                    .and_then(|value| non_empty(value.sentence_translation.as_deref()))
                    .or_else(|| non_empty(item.source_translation.as_deref()))
                    .or_else(|| analysis.and_then(|value| non_empty(Some(&value.summary))))
                    .map(str::to_owned),
                CardTemplateBlockKey::Builtin(CardTemplateBlock::ContextualMeaning) => analysis
                    .and_then(|value| non_empty(value.current_meaning.as_deref()))
                    .map(str::to_owned),
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Summary) => analysis
                    .and_then(|value| non_empty(Some(&value.summary)))
                    .map(str::to_owned),
                CardTemplateBlockKey::Builtin(CardTemplateBlock::WordFacts) => {
                    analysis.and_then(|value| {
                        let mut facts = Vec::new();
                        if !has_dedicated_reading
                            && let Some(r) = non_empty(value.reading.as_deref())
                        {
                            facts.push(format!("- {r}"));
                        }
                        if let Some(base) = non_empty(value.base_form.as_deref()) {
                            facts.push(format!("- {base}"));
                        }
                        if let Some(pos) = non_empty(value.part_of_speech.as_deref()) {
                            facts.push(format!("- {pos}"));
                        }
                        if let Some(reg) = non_empty(value.register.as_deref()) {
                            facts.push(format!("- {reg}"));
                        }
                        (!facts.is_empty()).then(|| facts.join("\n"))
                    })
                }
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Segments) => {
                    analysis.and_then(|value| {
                        let lines = format_segments_lines(value);
                        (!lines.is_empty()).then(|| lines.join("\n"))
                    })
                }
                CardTemplateBlockKey::Builtin(CardTemplateBlock::GrammarPoints) => analysis
                    .and_then(|value| {
                        let lines = format_grammar_lines(value);
                        (!lines.is_empty()).then(|| lines.join("\n"))
                    }),
                CardTemplateBlockKey::Builtin(CardTemplateBlock::MemoryTip) => analysis
                    .and_then(|value| non_empty(value.memory_tip.as_deref()))
                    .map(str::to_owned),
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Examples) => {
                    analysis.and_then(|value| {
                        let lines: Vec<String> = value
                            .examples
                            .iter()
                            .filter_map(|example| {
                                let src = example.source.trim();
                                let tr = example.translation.trim();
                                match (src.is_empty(), tr.is_empty()) {
                                    (true, true) => None,
                                    (false, false) => Some(format!("- {src} — {tr}")),
                                    _ => {
                                        Some(format!("- {}", if src.is_empty() { tr } else { src }))
                                    }
                                }
                            })
                            .collect();
                        (!lines.is_empty()).then(|| lines.join("\n"))
                    })
                }
                CardTemplateBlockKey::Custom(id) => analysis.and_then(|value| {
                    value
                        .custom_blocks
                        .iter()
                        .find(|entry| entry.id == *id)
                        .and_then(|entry| non_empty(Some(&entry.content)))
                        .map(str::to_owned)
                }),
            }
        };

        let mut front_parts = vec![term_head];
        for block in &layout.front {
            if matches!(
                block,
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Reading)
            ) {
                continue;
            }
            if let Some(content) = resolve_block(block) {
                front_parts.push(format!(
                    "【{}】\n{content}",
                    resolve_block_label(block, block_labels, analysis)
                ));
            }
        }
        let back_entries: Vec<(&CardTemplateBlockKey, String)> = layout
            .back
            .iter()
            .filter_map(|block| resolve_block(block).map(|content| (block, content)))
            .collect();
        let definition = match back_entries.as_slice() {
            [] => String::new(),
            [(CardTemplateBlockKey::Builtin(CardTemplateBlock::Meaning), content)] => {
                content.clone()
            }
            entries => entries
                .iter()
                .map(|(block, content)| {
                    format!(
                        "【{}】\n{content}",
                        resolve_block_label(block, block_labels, analysis)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n"),
        };

        CardRequest {
            card_type: Some(card_type),
            term: truncate_card_term(&front_parts.join("\n\n"), 5_000),
            reading: front_reading,
            definition,
            context: String::new(),
            dictionary: dictionary_name,
            language,
            labels: None,
            fill_blank: None,
        }
    } else {
        match card_type {
            LearningCardType::Vocabulary => CardRequest {
                card_type: Some(card_type),
                term: truncate_card_term(selected, MAX_SHORT_TEXT_CHARS),
                reading,
                definition: meaning,
                context: item.working_text.clone(),
                dictionary: dictionary_name,
                language,
                labels: None,
                fill_blank: None,
            },
            LearningCardType::Sentence => CardRequest {
                card_type: Some(card_type),
                term: truncate_card_term(&item.working_text, MAX_SHORT_TEXT_CHARS),
                reading: None,
                definition: non_empty(item.source_translation.as_deref())
                    .map(str::to_owned)
                    .or_else(|| analysis.map(|value| value.summary.clone()))
                    .unwrap_or(meaning),
                context: item.working_text.clone(),
                dictionary: dictionary_name,
                language,
                labels: None,
                fill_blank: None,
            },
            LearningCardType::FillBlank => {
                let (source, target) = fill_blank_target(item).ok_or_else(|| {
                    learning_error(
                        "learning.draft_unavailable",
                        "The selected text is not present in the learning item",
                        false,
                    )
                })?;
                CardRequest {
                    card_type: Some(card_type),
                    term: truncate_card_term(
                        &source.replacen(target, "____", 1),
                        MAX_SHORT_TEXT_CHARS,
                    ),
                    reading: fill_blank_reading(item, target),
                    definition: if meaning.is_empty() {
                        target.to_owned()
                    } else {
                        format!("{target}\n{meaning}")
                    },
                    context: source.to_owned(),
                    dictionary: dictionary_name,
                    language,
                    labels: None,
                    fill_blank: None,
                }
            }
            LearningCardType::WordForWordBreakdown => CardRequest {
                card_type: Some(card_type),
                term: truncate_card_term(&item.working_text, MAX_SHORT_TEXT_CHARS),
                reading: None,
                definition: word_for_word_breakdown_definition(item, analysis, section_labels),
                context: String::new(),
                dictionary: dictionary_name,
                language,
                labels: None,
                fill_blank: None,
            },
        }
    };
    card.validate_draft()
        .map_err(|detail| learning_error("learning.draft_invalid", detail, false))?;
    Ok(LearningCardDraft::from_card(card_type, template_id, card))
}

pub(super) fn resolve_block_label<'a>(
    block: &'a CardTemplateBlockKey,
    block_labels: Option<&'a HashMap<CardTemplateBlockKey, String>>,
    analysis: Option<&'a LearningAnalysis>,
) -> &'a str {
    if let Some(label) = block_labels
        .and_then(|labels| labels.get(block))
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return label;
    }
    match block {
        CardTemplateBlockKey::Builtin(builtin) => builtin.default_label(),
        CardTemplateBlockKey::Custom(id) => analysis
            .and_then(|value| value.custom_blocks.iter().find(|entry| entry.id == *id))
            .and_then(|entry| non_empty(Some(&entry.title)))
            .unwrap_or(id.as_str()),
    }
}

fn format_segments_lines(analysis: &LearningAnalysis) -> Vec<String> {
    analysis
        .segments
        .iter()
        .filter_map(|segment| {
            let text = segment.text.trim();
            let explanation = segment.explanation.trim();
            if text.is_empty() && explanation.is_empty() {
                return None;
            }
            let mut head = text.to_owned();
            if let Some(reading) = non_empty(segment.reading.as_deref()) {
                head.push_str(&format!(" ({reading})"));
            }
            if let Some(role) = non_empty(Some(&segment.role)) {
                head.push_str(&format!(" [{role}]"));
            }
            Some(if explanation.is_empty() {
                format!("- {head}")
            } else {
                format!("- {head}：{explanation}")
            })
        })
        .collect()
}

fn format_grammar_lines(analysis: &LearningAnalysis) -> Vec<String> {
    analysis
        .grammar_points
        .iter()
        .filter_map(|point| {
            let form = point.form.trim();
            let meaning = point.meaning.trim();
            let note = point.note.trim();
            if form.is_empty() && meaning.is_empty() && note.is_empty() {
                return None;
            }
            let mut line = if form.is_empty() {
                format!("- {meaning}")
            } else if meaning.is_empty() {
                format!("- {form}")
            } else {
                format!("- {form}：{meaning}")
            };
            if !note.is_empty() {
                line.push_str(&format!(" — {note}"));
            }
            Some(line)
        })
        .collect()
}

fn word_for_word_breakdown_definition(
    item: &LearningItem,
    analysis: Option<&LearningAnalysis>,
    section_labels: Option<&DraftSectionLabels>,
) -> String {
    let translation = analysis
        .and_then(|value| non_empty(value.sentence_translation.as_deref()))
        .or_else(|| non_empty(item.source_translation.as_deref()))
        .or_else(|| analysis.and_then(|value| non_empty(Some(&value.summary))));
    let segments = analysis.map(format_segments_lines).unwrap_or_default();
    let grammar = analysis.map(format_grammar_lines).unwrap_or_default();

    if translation.is_none() && segments.is_empty() && grammar.is_empty() {
        return String::new();
    }

    let sentence_label = section_labels
        .map(|labels| labels.sentence_and_translation.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("Sentence & Translation");
    let breakdown_label = section_labels
        .map(|labels| labels.word_breakdown.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("Word-for-Word Breakdown");
    let grammar_label = section_labels
        .map(|labels| labels.grammar_suffix_notes.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("Grammar & Suffix Notes");

    let mut blocks = Vec::new();
    let mut sentence_block = format!("【{sentence_label}】\n{}", item.working_text.trim());
    if let Some(translation) = translation {
        sentence_block.push('\n');
        sentence_block.push_str(translation);
    }
    blocks.push(sentence_block);
    if !segments.is_empty() {
        blocks.push(format!("【{breakdown_label}】\n{}", segments.join("\n")));
    }
    if !grammar.is_empty() {
        blocks.push(format!("【{grammar_label}】\n{}", grammar.join("\n")));
    }
    blocks.join("\n\n")
}

fn is_imported_dictionary_entry(entry: &DictionaryEntry) -> bool {
    non_empty(entry.dictionary.as_deref()).is_some()
}

pub(super) fn select_dictionary_entry<'a>(
    entries: &'a [DictionaryEntry],
    selected: &str,
    base_form: Option<&str>,
) -> Option<&'a DictionaryEntry> {
    for imported in [true, false] {
        let mut tier = entries
            .iter()
            .filter(|entry| is_imported_dictionary_entry(entry) == imported);
        if let Some(entry) = tier.clone().find(|entry| entry.term.trim() == selected) {
            return Some(entry);
        }
        if let Some(base) = base_form
            && let Some(entry) = tier.clone().find(|entry| entry.term.trim() == base)
        {
            return Some(entry);
        }
        if let Some(entry) = tier.next() {
            return Some(entry);
        }
    }
    None
}

fn fill_blank_target(item: &LearningItem) -> Option<(&str, &str)> {
    let analysis = item.current_analysis();
    let candidates = item
        .selected_text
        .as_deref()
        .into_iter()
        .chain(analysis.and_then(|value| value.base_form.as_deref()))
        .chain(
            item.dictionary_entries
                .iter()
                .filter(|entry| is_imported_dictionary_entry(entry))
                .chain(
                    item.dictionary_entries
                        .iter()
                        .filter(|entry| !is_imported_dictionary_entry(entry)),
                )
                .map(|entry| entry.term.as_str()),
        )
        .chain(
            analysis
                .into_iter()
                .flat_map(|value| value.grammar_points.iter().map(|point| point.form.as_str())),
        )
        .chain(analysis.into_iter().flat_map(|value| {
            // Only blank predicate/content segments so subject fragments (e.g. a noun with a subject particle) are not chosen as study targets.
            value
                .segments
                .iter()
                .filter(|segment| is_content_segment_role(&segment.role))
                .map(|segment| segment.text.as_str())
        }));
    for candidate in candidates.filter_map(|value| non_empty(Some(value))) {
        for source in [item.working_text.as_str(), item.source_text.as_str()] {
            if source.trim() != candidate && source.contains(candidate) {
                return Some((source, candidate));
            }
        }
    }
    None
}

fn is_content_segment_role(role: &str) -> bool {
    let role = role.to_lowercase();
    ["predicate", "verb", "adjective"]
        .iter()
        .any(|keyword| role.contains(keyword))
}

/// Resolves the reading for the blanked target word rather than falling back to the first dictionary entry.
fn fill_blank_reading(item: &LearningItem, target: &str) -> Option<String> {
    for imported in [true, false] {
        if let Some(reading) = item
            .dictionary_entries
            .iter()
            .filter(|entry| {
                is_imported_dictionary_entry(entry) == imported && entry.term.trim() == target
            })
            .find_map(|entry| non_empty(entry.reading.as_deref()))
        {
            return Some(reading.to_owned());
        }
    }
    if item.kind != LearningKind::Word {
        return None;
    }
    let analysis = item.current_analysis()?;
    let analyzed_word = non_empty(analysis.base_form.as_deref())
        .or_else(|| non_empty(item.selected_text.as_deref()));
    (analyzed_word == Some(target))
        .then(|| non_empty(analysis.reading.as_deref()).map(str::to_owned))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::learning::models::{
        AnalysisConfidence, AnalysisTaskType, CustomAnalysisBlockSpec, LearningGrammarPoint,
        LearningSegment, MAX_CUSTOM_BLOCKS,
    };
    use crate::learning::prompts::{PROMPT_VERSION, analysis_prompt, parse_analysis_response};
    use crate::learning::test_support::{item, profile, request};
    use crate::providers::OPENAI_PROVIDER;

    #[test]
    fn draft_generation_ignores_stale_analysis() {
        let mut item = item();
        item.source_translation = None;
        let output = r#"{"summary":"Old summary","current_meaning":"Old meaning","reading":"old reading","base_form":"old base form","confidence":"high"}"#;
        item.analysis = Some(parse_analysis_response(output, &request(), &profile()).unwrap());
        item.analysis_stale = true;
        let draft = generate_draft(&item, LearningCardType::Vocabulary).unwrap();
        assert_eq!(draft.definition, "to eat");
        assert_eq!(draft.reading.as_deref(), Some("たべる"));
        let sentence = generate_draft(&item, LearningCardType::Sentence).unwrap();
        assert_eq!(sentence.definition, "to eat");
    }

    #[test]
    fn missing_meaning_stays_empty_in_drafts_and_blocks_export() {
        let mut item = item();
        item.dictionary_entries.clear();
        item.source_translation = Some("  ".into());
        let output =
            r#"{"summary":"Old summary","current_meaning":"Old meaning","confidence":"high"}"#;
        item.analysis = Some(parse_analysis_response(output, &request(), &profile()).unwrap());
        item.analysis_stale = true;

        for card_type in [LearningCardType::Vocabulary, LearningCardType::Sentence] {
            let mut draft = generate_draft(&item, card_type).unwrap();
            assert!(draft.definition.is_empty());
            assert!(draft.validate().is_ok());
            assert!(draft.card_request().validate().is_err());
            item.draft = Some(draft.clone());
            assert!(item.validate().is_ok());

            draft.definition = "A supplied translation".into();
            assert!(draft.card_request().validate().is_ok());
            draft.definition = "x".repeat(20_001);
            assert!(draft.validate().is_err());
        }
    }

    #[test]
    fn drafts_use_corrected_context_and_keep_the_collected_original() {
        let mut item = item();
        let original = item.source_text.clone();
        item.working_text = "犬が魚を食べる".into();
        for card_type in [LearningCardType::Vocabulary, LearningCardType::Sentence] {
            let draft = generate_draft(&item, card_type).unwrap();
            assert_eq!(draft.context, item.working_text);
            assert_eq!(item.source_text, original);
        }
    }

    #[test]
    fn generates_basic_drafts_for_all_card_types() {
        let mut item = item();
        item.analysis = Some(LearningAnalysis {
            task_type: AnalysisTaskType::ContextualWordExplanation,
            summary: "食べる means to eat here.".into(),
            sentence_translation: None,
            current_meaning: Some("to eat".into()),
            reading: Some("たべる".into()),
            base_form: Some("食べる".into()),
            part_of_speech: Some("verb".into()),
            register: None,
            segments: Vec::new(),
            grammar_points: Vec::new(),
            uncertainties: Vec::new(),
            memory_tip: None,
            examples: Vec::new(),
            custom_blocks: Vec::new(),
            confidence: AnalysisConfidence::High,
            provider: OPENAI_PROVIDER.into(),
            model: "gpt-test".into(),
            prompt_version: PROMPT_VERSION.into(),
        });

        let vocabulary = generate_draft(&item, LearningCardType::Vocabulary).unwrap();
        assert_eq!(vocabulary.term, "食べる");
        assert_eq!(vocabulary.reading.as_deref(), Some("たべる"));

        let sentence = generate_draft(&item, LearningCardType::Sentence).unwrap();
        assert_eq!(sentence.term, item.working_text);

        let fill = generate_draft(&item, LearningCardType::FillBlank).unwrap();
        assert_eq!(fill.term, "猫が魚を____");
        assert!(fill.definition.contains("食べる"));
        assert_eq!(fill.reading.as_deref(), Some("たべる"));

        let mut undictionaried = item.clone();
        undictionaried.dictionary_entries.clear();
        if let Some(analysis) = &mut undictionaried.analysis {
            analysis.reading = Some("ねこがさかなをたべる".into());
        }
        let sentence_vocabulary =
            generate_draft(&undictionaried, LearningCardType::Vocabulary).unwrap();
        assert_eq!(sentence_vocabulary.reading, None);
        undictionaried.kind = LearningKind::Word;
        if let Some(analysis) = &mut undictionaried.analysis {
            analysis.reading = Some("たべる".into());
        }
        let word_vocabulary =
            generate_draft(&undictionaried, LearningCardType::Vocabulary).unwrap();
        assert_eq!(word_vocabulary.reading.as_deref(), Some("たべる"));

        let mut inflected = item;
        inflected.source_text = "猫が魚を食べました".into();
        inflected.working_text = "猫が魚を食べました".into();
        inflected.selected_text = None;
        inflected.dictionary_entries.clear();
        if let Some(analysis) = &mut inflected.analysis {
            analysis.segments = vec![
                LearningSegment {
                    text: "猫が".into(),
                    reading: None,
                    role: "subject".into(),
                    explanation: "The subject.".into(),
                },
                LearningSegment {
                    text: "食べました".into(),
                    reading: None,
                    role: "predicate".into(),
                    explanation: "polite past".into(),
                },
            ];
        }
        let inflected_fill = generate_draft(&inflected, LearningCardType::FillBlank).unwrap();
        assert_eq!(inflected_fill.term, "猫が魚を____");
        assert!(inflected_fill.definition.starts_with("食べました\n"));
        assert_eq!(inflected_fill.reading, None);

        if let Some(analysis) = &mut inflected.analysis {
            analysis.segments.truncate(1);
        }
        assert_eq!(
            generate_draft(&inflected, LearningCardType::FillBlank)
                .unwrap_err()
                .code,
            "learning.draft_unavailable"
        );

        inflected.analysis = None;
        assert_eq!(
            generate_draft(&inflected, LearningCardType::FillBlank)
                .unwrap_err()
                .code,
            "learning.draft_unavailable"
        );
    }

    #[test]
    fn draft_generation_prioritizes_imported_dictionary_over_builtin_and_ai_analysis() {
        let mut item = item();
        item.kind = LearningKind::Word;
        item.selected_text = Some("食べました".into());
        item.dictionary_entries = vec![
            DictionaryEntry {
                term: "食べました".into(),
                language: "ja".into(),
                definition: "built-in definition".into(),
                reading: None,
                dictionary: None,
            },
            DictionaryEntry {
                term: "食べる".into(),
                language: "ja".into(),
                definition: "imported dictionary definition".into(),
                reading: Some("".into()),
                dictionary: Some("ImportedDict".into()),
            },
        ];
        item.analysis = Some(LearningAnalysis {
            task_type: AnalysisTaskType::ContextualWordExplanation,
            summary: "AI summary".into(),
            sentence_translation: None,
            current_meaning: Some("AI contextual meaning".into()),
            reading: Some("たべました".into()),
            base_form: Some("食べる".into()),
            part_of_speech: Some("verb".into()),
            register: None,
            segments: Vec::new(),
            grammar_points: Vec::new(),
            uncertainties: Vec::new(),
            memory_tip: None,
            examples: Vec::new(),
            custom_blocks: Vec::new(),
            confidence: AnalysisConfidence::High,
            provider: OPENAI_PROVIDER.into(),
            model: "gpt-test".into(),
            prompt_version: PROMPT_VERSION.into(),
        });

        let vocabulary = generate_draft(&item, LearningCardType::Vocabulary).unwrap();
        assert_eq!(vocabulary.definition, "imported dictionary definition");
        assert_eq!(vocabulary.dictionary.as_deref(), Some("ImportedDict"));
        assert_eq!(vocabulary.reading.as_deref(), Some("たべました"));

        item.dictionary_entries
            .retain(|entry| entry.dictionary.is_none());
        let builtin_vocabulary = generate_draft(&item, LearningCardType::Vocabulary).unwrap();
        assert_eq!(builtin_vocabulary.definition, "built-in definition");
        assert_eq!(builtin_vocabulary.dictionary, None);

        item.dictionary_entries.clear();
        let ai_fallback = generate_draft(&item, LearningCardType::Vocabulary).unwrap();
        assert_eq!(ai_fallback.definition, "AI contextual meaning");
    }

    #[test]
    fn word_for_word_breakdown_parses_and_generates_labeled_draft() {
        let mut req = request();
        req.task_type = AnalysisTaskType::WordForWordBreakdown;
        let output = r#"{
          "task_type": "word_for_word_breakdown",
          "summary": "Polite sentence about eating fish.",
          "sentence_translation": "猫在吃鱼。",
          "segments": [
            {"text": "猫が", "reading": "ねこが", "role": "主语", "explanation": "猫（主语标记）"},
            {"text": "食べてます", "reading": "たべてます", "role": "谓语", "explanation": "正在吃"}
          ],
          "grammar_points": [
            {"form": "〜てます", "meaning": "〜ています 的口语缩略", "note": "礼貌体进行时"}
          ],
          "confidence": "high"
        }"#;
        let parsed = parse_analysis_response(output, &req, &profile()).unwrap();
        assert_eq!(parsed.task_type, AnalysisTaskType::WordForWordBreakdown);
        assert_eq!(parsed.sentence_translation.as_deref(), Some("猫在吃鱼。"));
        assert_eq!(parsed.segments[0].reading.as_deref(), Some("ねこが"));

        let mut item = item();
        item.working_text = "猫が食べてます".into();
        item.analysis = Some(parsed);
        let labels = DraftSectionLabels {
            sentence_and_translation: "原句与译文".into(),
            word_breakdown: "逐词拆解".into(),
            grammar_suffix_notes: "语法与词缀说明".into(),
        };
        let draft = generate_draft_with_labels(
            &item,
            LearningCardType::WordForWordBreakdown,
            Some(&labels),
        )
        .unwrap();
        assert_eq!(draft.term, "猫が食べてます");
        assert!(draft.context.is_empty());
        assert!(
            draft
                .definition
                .contains("【原句与译文】\n猫が食べてます\n猫在吃鱼。")
        );
        assert!(
            draft
                .definition
                .contains("【逐词拆解】\n- 猫が (ねこが) [主语]：猫（主语标记）")
        );
        assert!(
            draft
                .definition
                .contains("【语法与词缀说明】\n- 〜てます：〜ています 的口语缩略 — 礼貌体进行时")
        );

        item.source_translation = None;
        item.analysis = None;
        let empty = generate_draft_with_labels(&item, LearningCardType::WordForWordBreakdown, None)
            .unwrap();
        assert!(empty.definition.is_empty());
    }

    #[test]
    fn custom_template_layout_controls_front_back_placement_and_template_id() {
        let mut item = item();
        item.kind = LearningKind::Word;
        item.analysis = Some(LearningAnalysis {
            task_type: AnalysisTaskType::WordForWordBreakdown,
            summary: "Eating fish".into(),
            sentence_translation: Some("猫吃鱼。".into()),
            current_meaning: None,
            reading: Some("たべる".into()),
            base_form: Some("食べる".into()),
            part_of_speech: Some("verb".into()),
            register: None,
            segments: Vec::new(),
            grammar_points: vec![LearningGrammarPoint {
                form: "〜る".into(),
                meaning: "dictionary form".into(),
                note: String::new(),
            }],
            uncertainties: Vec::new(),
            memory_tip: None,
            examples: Vec::new(),
            custom_blocks: Vec::new(),
            confidence: AnalysisConfidence::High,
            provider: OPENAI_PROVIDER.into(),
            model: "gpt-test".into(),
            prompt_version: PROMPT_VERSION.into(),
        });
        let layout = CardTemplateLayout {
            front: vec![CardTemplateBlockKey::Builtin(
                CardTemplateBlock::GrammarPoints,
            )],
            back: vec![
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Reading),
                CardTemplateBlockKey::Builtin(CardTemplateBlock::Meaning),
            ],
        };
        let mut labels = HashMap::new();
        labels.insert(
            CardTemplateBlockKey::Builtin(CardTemplateBlock::Reading),
            "读音".into(),
        );
        labels.insert(
            CardTemplateBlockKey::Builtin(CardTemplateBlock::Meaning),
            "释义".into(),
        );
        labels.insert(
            CardTemplateBlockKey::Builtin(CardTemplateBlock::GrammarPoints),
            "语法说明".into(),
        );

        let draft = generate_draft_with_options(
            &item,
            LearningCardType::Vocabulary,
            Some("kanji_recall".into()),
            Some(&layout),
            None,
            Some(&labels),
        )
        .unwrap();
        assert_eq!(draft.template_id.as_deref(), Some("kanji_recall"));
        assert_eq!(draft.reading, None);
        assert!(
            draft
                .term
                .starts_with("食べる\n\n【语法说明】\n- 〜る：dictionary form")
        );
        assert!(
            draft
                .definition
                .starts_with("【读音】\nたべる\n\n【释义】\nto eat")
        );
        assert!(draft.context.is_empty());
    }

    #[test]
    fn custom_blocks_validate_prompt_normalize_and_render_into_drafts() {
        let mut req = request();
        req.custom_blocks = vec![
            CustomAnalysisBlockSpec {
                id: "blk_1".into(),
                name: "  词源联想 ".into(),
                prompt: "说明词源和联想记忆法".into(),
            },
            CustomAnalysisBlockSpec {
                id: "blk_2".into(),
                name: "敬语对比".into(),
                prompt: "对比常见敬语表达".into(),
            },
        ];
        assert!(req.validate().is_ok());

        let mut dup = req.clone();
        dup.custom_blocks[1].id = "blk_1".into();
        assert!(dup.validate().is_err());

        let mut blank = req.clone();
        blank.custom_blocks[0].prompt = "   ".into();
        assert!(blank.validate().is_err());

        let mut too_many = request();
        too_many.custom_blocks = (0..=MAX_CUSTOM_BLOCKS)
            .map(|i| CustomAnalysisBlockSpec {
                id: format!("blk_{i}"),
                name: format!("Block {i}"),
                prompt: "Explain".into(),
            })
            .collect();
        assert!(too_many.validate().is_err());

        let (instructions, input) = analysis_prompt(&item(), &req, &profile());
        assert!(instructions.contains("CUSTOM_BLOCKS"));
        assert!(instructions.contains(r#""custom_blocks":[{"#));
        let input_json: Value = serde_json::from_str(&input).unwrap();
        assert_eq!(input_json["CUSTOM_BLOCKS"].as_array().unwrap().len(), 2);

        let raw_output = json!({
            "task_type": "sentence_analysis",
            "summary": "Summary",
            "custom_blocks": [
                { "id": "blk_2", "title": "Wrong Title", "content": "  - 召し上がる：尊敬语  " },
                { "id": "unknown", "title": "Ignored", "content": "ignored" },
                { "id": "blk_1", "title": "Old", "content": "  " },
                { "id": "blk_2", "title": "Dup", "content": "duplicate ignored" }
            ],
            "confidence": "high"
        })
        .to_string();
        let parsed = parse_analysis_response(&raw_output, &req, &profile()).unwrap();
        assert_eq!(parsed.custom_blocks.len(), 1);
        assert_eq!(parsed.custom_blocks[0].id, "blk_2");
        assert_eq!(parsed.custom_blocks[0].title, "敬语对比");
        assert_eq!(parsed.custom_blocks[0].content, "- 召し上がる：尊敬语");

        let mut item = item();
        item.analysis = Some(parsed);
        let layout: CardTemplateLayout = serde_json::from_value(json!({
            "front": ["custom:blk_2"],
            "back": ["meaning", "custom:blk_1"]
        }))
        .unwrap();
        let labels: HashMap<CardTemplateBlockKey, String> = serde_json::from_value(json!({
            "meaning": "释义",
            "custom:blk_2": "敬语对照"
        }))
        .unwrap();
        let draft = generate_draft_with_options(
            &item,
            LearningCardType::Sentence,
            None,
            Some(&layout),
            None,
            Some(&labels),
        )
        .unwrap();
        assert!(draft.term.contains("【敬语对照】\n- 召し上がる：尊敬语"));
        assert_eq!(draft.definition, "The cat eats fish");
    }
}
