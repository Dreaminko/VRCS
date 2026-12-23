//! Learning notebook domain models, LLM analysis orchestration, streaming,
//! card draft rendering, and fill-in-the-blank pipeline.

mod cards;
mod fill_blank;
mod models;
mod prompts;
mod service;
mod streaming;
mod translation_target;

#[allow(unused_imports)]
pub use cards::{
    CardTemplateBlock, CardTemplateBlockKey, CardTemplateLayout, CreateLearningDraftRequest,
    DraftSectionLabels, LearningCardDraft, LearningCardType, generate_draft_for_request,
    generate_draft_with_options,
};
#[cfg(test)]
#[allow(unused_imports)]
pub use cards::{generate_draft, generate_draft_with_labels};
#[allow(unused_imports)]
pub use fill_blank::{
    FillBlankAlignment, FillBlankCardData, FillBlankGrammarEntry, FillBlankGrammarPart,
    FillBlankSectionLabels, FillBlankSpan, FillBlankToken, FillBlankVocabEntry, apply_blank_spans,
    render_fill_blank_draft, shuffle_choices_with_seed, validate_and_dedup_distractors,
};
#[allow(unused_imports)]
pub use models::{
    AnalysisConfidence, AnalysisFocus, AnalysisTaskType, AnalyzeLearningItemRequest,
    CreateLearningItem, CustomAnalysisBlockSpec, ExportLearningItemRequest,
    FillBlankGenerateRequest, FillBlankPrepareRequest, FillBlankPrepareResponse, LearningAnalysis,
    LearningCustomBlockOutput, LearningExample, LearningGrammarPoint, LearningItem,
    LearningItemSummary, LearningKind, LearningLevel, LearningSegment, LearningStatus,
    PatchLearningItem, SelectionQueryRequest, SelectionQueryResponse, SelectionQueryTurn,
};
#[allow(unused_imports)]
pub use prompts::{FILL_BLANK_PROMPT_VERSION, PROMPT_VERSION, SELECTION_QUERY_PROMPT_VERSION};
#[allow(unused_imports)]
pub use service::{LearningError, LearningService};
#[allow(unused_imports)]
pub use streaming::{
    AnalysisStreamEvent, PartialLearningAnalysis, PartialLearningCustomBlockOutput,
    PartialLearningExample, PartialLearningGrammarPoint, PartialLearningSegment,
    extract_partial_analysis,
};
#[allow(unused_imports)]
pub use translation_target::resolve_ready_learning_translation_target;

#[cfg(test)]
pub(super) mod test_support {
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
