//! Learning notebook domain models, LLM analysis orchestration, streaming,
//! card draft rendering, and fill-in-the-blank pipeline.

mod cards;
mod fill_blank;
mod models;
mod prompts;
mod service;
mod streaming;
mod translation_target;

pub(crate) use cards::{CreateLearningDraftRequest, LearningCardType, generate_draft_for_request};
#[cfg(test)]
pub(crate) use cards::{LearningCardDraft, generate_draft};
#[cfg(test)]
pub(crate) use fill_blank::{FillBlankCardData, FillBlankSpan};
#[cfg(test)]
pub(crate) use models::{
    AnalysisConfidence, AnalysisTaskType, LearningAnalysis, LearningExample, LearningGrammarPoint,
    LearningSegment,
};
pub(crate) use models::{
    AnalyzeLearningItemRequest, CreateLearningItem, ExportLearningItemRequest,
    FillBlankGenerateRequest, FillBlankPrepareRequest, LearningItem, LearningItemSummary,
    LearningKind, LearningStatus, PatchLearningItem, SelectionQueryRequest,
};
pub(crate) use service::{LearningError, LearningService};
pub(crate) use streaming::AnalysisStreamEvent;
pub(crate) use translation_target::resolve_ready_learning_translation_target;

#[cfg(test)]
pub(super) mod test_support {
    use super::models::{AnalysisFocus, LearningLevel};
    use super::*;
    use crate::config::ApiProfile;
    use crate::models::DictionaryEntry;
    use crate::providers::{self, OPENAI_PROVIDER};

    pub(super) fn request() -> AnalyzeLearningItemRequest {
        AnalyzeLearningItemRequest {
            task_type: AnalysisTaskType::SentenceAnalysis,
            profile_id: "profile".into(),
            model: "gpt-test".into(),
            speaking_language: None,
            explanation_language: "en".into(),
            level: LearningLevel::Intermediate,
            focus: AnalysisFocus::Default,
            thinking_enabled: false,
            reasoning_control: None,
            custom_blocks: Vec::new(),
        }
    }

    pub(super) fn selection_request() -> SelectionQueryRequest {
        SelectionQueryRequest {
            selected_text: "食べる".into(),
            source_text: "猫が魚を食べる".into(),
            source_translation: Some("The cat eats fish".into()),
            source_language: Some("ja".into()),
            question: "What does this mean here?".into(),
            history: Vec::new(),
            profile_id: "profile".into(),
            model: "gpt-test".into(),
            explanation_language: "en".into(),
            level: LearningLevel::Intermediate,
            thinking_enabled: false,
            reasoning_control: None,
        }
    }

    pub(super) fn profile() -> ApiProfile {
        ApiProfile {
            id: "profile".into(),
            name: "Profile".into(),
            provider: OPENAI_PROVIDER.into(),
            enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
            ..ApiProfile::default()
        }
    }

    pub(super) fn item() -> LearningItem {
        LearningItem {
            id: 1,
            kind: LearningKind::Sentence,
            status: LearningStatus::Analyzed,
            source_text: "猫が魚を食べる".into(),
            working_text: "猫が魚を食べる".into(),
            selected_text: Some("食べる".into()),
            source_translation: Some("The cat eats fish".into()),
            source_language: Some("ja".into()),
            source_translation_language: Some("en".into()),
            source_subtitle_ids: vec![10],
            dictionary_entries: vec![DictionaryEntry {
                term: "食べる".into(),
                language: "ja".into(),
                definition: "to eat".into(),
                reading: Some("たべる".into()),
                dictionary: Some("Test".into()),
            }],
            analysis: None,
            draft: None,
            analysis_stale: false,
            draft_stale: false,
            anki_note_id: None,
            anki_sync_pending: false,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }
}
