use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::config::ReasoningSetting;
use crate::models::CardLabels;
#[cfg(test)]
pub(crate) use crate::models::learning::{
    AnalysisConfidence, LearningExample, LearningGrammarPoint, LearningSegment,
};
pub use crate::models::learning::{
    AnalysisFocus, AnalysisTaskType, CreateLearningItem, LearningAnalysis,
    LearningCustomBlockOutput, LearningItem, LearningItemSummary, LearningKind, LearningLevel,
    LearningStatus, PatchLearningItem,
};
#[cfg(test)]
pub(super) use crate::models::learning::{LearningCardDraft, MAX_UNCERTAINTIES};
pub(super) use crate::models::learning::{
    MAX_CUSTOM_BLOCKS, MAX_FILL_BLANK_CHOICES, MAX_FILL_BLANK_SPANS, MAX_ITEM_TEXT_CHARS,
    MAX_LANGUAGE_CHARS, MAX_SHORT_TEXT_CHARS, MIN_FILL_BLANK_CHOICES, non_empty,
    validate_array_len, validate_identifier, validate_optional_text, validate_text,
};
use crate::providers;

use super::cards::{CardTemplateBlockKey, CardTemplateLayout};
use super::fill_blank::{
    FillBlankAlignment, FillBlankSectionLabels, FillBlankSpan, FillBlankToken,
};

pub(super) const MAX_SELECTED_TEXT_CHARS: usize = 2_000;
pub(super) const MAX_QUESTION_CHARS: usize = 1_000;
pub(super) const MAX_SELECTION_ANSWER_CHARS: usize = 20_000;
pub(super) const MAX_SELECTION_HISTORY_TURNS: usize = 6;
pub(super) const MAX_CUSTOM_BLOCK_NAME_CHARS: usize = 40;
pub(super) const MAX_CUSTOM_BLOCK_PROMPT_CHARS: usize = 500;
pub(super) const MAX_LAYOUT_BLOCKS: usize = 24;
pub(super) const MAX_LLM_RESPONSE_CHARS: usize = 80_000;
pub(super) const MAX_FILL_BLANK_TOKENS: usize = 300;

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
