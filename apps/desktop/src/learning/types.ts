import type { DictionaryEntry } from "../dictionary/types";
import type { ReasoningSetting } from "../translation/translation-thinking";

export type LearningItemKind = "word" | "sentence" | "excerpt";
export type LearningItemStatus = "collected" | "analyzed" | "card_draft" | "exported" | "archived";
export type LearningCardType = "vocabulary" | "sentence" | "fill_blank" | "word_for_word_breakdown";
export type CardTemplateBaseType = "vocabulary" | "sentence" | "fill_blank";
export type BuiltinCardTemplateBlock =
  | "reading"
  | "meaning"
  | "source_sentence"
  | "sentence_translation"
  | "contextual_meaning"
  | "summary"
  | "word_facts"
  | "segments"
  | "grammar_points"
  | "memory_tip"
  | "examples";

export type CardTemplateBlock = BuiltinCardTemplateBlock | `custom:${string}`;

export interface CustomCardBlock {
  id: string;
  name: string;
  prompt: string;
}

export interface LearningCustomBlockOutput {
  id: string;
  title: string;
  content: string;
}

export interface CardTemplateLayout {
  front: CardTemplateBlock[];
  back: CardTemplateBlock[];
}

export type CardTemplateMap = Record<LearningCardType, CardTemplateLayout>;

export interface CustomCardTemplate extends CardTemplateLayout {
  id: string;
  name: string;
  baseType: CardTemplateBaseType;
}
export type LearningTaskType = "contextual_word_explanation" | "sentence_analysis" | "word_for_word_breakdown" | "session_review";
export type LearningLevel = "beginner" | "intermediate" | "advanced";
export type LearningAnalysisFocus = "default" | "simpler" | "examples" | "compare";
export type LearningAnalysisConfidence = "low" | "medium" | "high";

export interface LearningAnalysisSegment {
  text: string;
  reading?: string | null;
  role: string;
  explanation: string;
}

export interface LearningGrammarPoint {
  form: string;
  meaning: string;
  note: string;
}

export interface LearningExample {
  source: string;
  translation: string;
}

export interface LearningAnalysis {
  task_type: LearningTaskType;
  summary: string;
  sentence_translation?: string | null;
  current_meaning?: string | null;
  reading?: string | null;
  base_form?: string | null;
  part_of_speech?: string | null;
  register?: string | null;
  segments: LearningAnalysisSegment[];
  grammar_points: LearningGrammarPoint[];
  uncertainties: string[];
  memory_tip?: string | null;
  examples: LearningExample[];
  custom_blocks?: LearningCustomBlockOutput[];
  confidence: LearningAnalysisConfidence;
  provider: string;
  model: string;
  prompt_version: string;
}

export type LearningAnalysisStreamStage = "generating" | "repairing";

export interface PartialLearningAnalysis {
  task_type?: LearningTaskType | string | null;
  summary: string;
  sentence_translation?: string | null;
  current_meaning?: string | null;
  reading?: string | null;
  base_form?: string | null;
  part_of_speech?: string | null;
  register?: string | null;
  segments: Partial<LearningAnalysisSegment>[];
  grammar_points: Partial<LearningGrammarPoint>[];
  uncertainties: string[];
  memory_tip?: string | null;
  examples: Partial<LearningExample>[];
  custom_blocks?: Partial<LearningCustomBlockOutput>[];
}

export interface StreamingLearningAnalysis {
  stage: LearningAnalysisStreamStage;
  partial: PartialLearningAnalysis;
}

export interface FillBlankSpan {
  start: number;
  end: number;
  text: string;
}

export interface FillBlankToken {
  id: number;
  text: string;
  start: number;
  end: number;
  selectable: boolean;
  is_content: boolean;
}

export interface FillBlankAlignment {
  learning_ids: number[];
  native_ids: number[];
}

export interface FillBlankVocabEntry {
  text: string;
  reading?: string | null;
  meaning: string;
}

export interface FillBlankGrammarPart {
  segment: string;
  explanation: string;
}

export interface FillBlankGrammarEntry {
  target: string;
  base_form?: string | null;
  parts: FillBlankGrammarPart[];
  summary?: string | null;
}

export interface FillBlankCardData {
  learning_sentence: string;
  native_sentence: string;
  blanks: FillBlankSpan[];
  include_native_on_front: boolean;
  choices: string[][];
  correct_choice_index: number;
  vocabulary_breakdown: FillBlankVocabEntry[];
  grammar_notes: FillBlankGrammarEntry[];
}

export interface FillBlankSectionLabels {
  sentence_and_translation: string;
  full_translation: string;
  correct_answer: string;
  vocabulary_breakdown: string;
  grammar_suffix_notes: string;
}

export interface FillBlankPrepareInput {
  profile_id: string;
  model: string;
  speaking_language?: string | null;
  explanation_language: string;
  native_text?: string | null;
  thinking_enabled?: boolean;
  reasoning_control?: ReasoningSetting | null;
}

export interface FillBlankPrepareResponse {
  learning_sentence: string;
  native_sentence: string;
  learning_tokens: FillBlankToken[];
  native_tokens: FillBlankToken[];
  alignments: FillBlankAlignment[];
  provider: string;
  model: string;
  prompt_version: string;
}

export interface FillBlankGenerateInput {
  profile_id: string;
  model: string;
  speaking_language?: string | null;
  explanation_language: string;
  level: LearningLevel;
  thinking_enabled?: boolean;
  reasoning_control?: ReasoningSetting | null;
  native_sentence?: string | null;
  blanks: FillBlankSpan[];
  selected_native_texts?: string[];
  choice_count: number;
  include_native_on_front: boolean;
  template_id?: string | null;
  layout?: CardTemplateLayout;
  section_labels?: FillBlankSectionLabels;
  block_labels?: Record<string, string>;
}

export interface LearningCardDraft {
  card_type: LearningCardType;
  template_id?: string | null;
  term: string;
  reading?: string | null;
  definition: string;
  context: string;
  dictionary?: string | null;
  language?: string | null;
  fill_blank?: FillBlankCardData | null;
}

export interface LearningItem {
  id: number;
  kind: LearningItemKind;
  status: LearningItemStatus;
  source_text: string;
  working_text: string;
  selected_text: string | null;
  source_translation: string | null;
  source_language: string | null;
  source_translation_language?: string | null;
  source_subtitle_ids: number[];
  dictionary_entries: DictionaryEntry[];
  analysis: LearningAnalysis | null;
  draft: LearningCardDraft | null;
  analysis_stale: boolean;
  draft_stale: boolean;
  anki_note_id: number | null;
  anki_sync_pending: boolean;
  created_at: string;
  updated_at: string;
}

export interface LearningItemSummary {
  id: number;
  kind: LearningItemKind;
  status: LearningItemStatus;
  source_text: string;
  working_text: string;
  selected_text: string | null;
  source_translation: string | null;
  source_language: string | null;
  source_translation_language?: string | null;
  analysis_summary: string | null;
  has_analysis: boolean;
  has_draft: boolean;
  analysis_stale: boolean;
  draft_stale: boolean;
  anki_note_id: number | null;
  anki_sync_pending: boolean;
  created_at: string;
  updated_at: string;
}

export interface LearningItemCreateInput {
  kind: LearningItemKind;
  source_text: string;
  working_text: string;
  selected_text: string | null;
  source_translation: string | null;
  source_language: string | null;
  source_translation_language?: string | null;
  source_subtitle_ids: number[];
  dictionary_entries: DictionaryEntry[];
}

export interface LearningItemPatchInput {
  working_text?: string;
  source_translation?: string | null;
  source_language?: string | null;
  source_translation_language?: string | null;
  draft?: LearningCardDraft | null;
}

export interface LearningTranslateInput {
  target_language: string;
  speaking_language?: string | null;
}

export interface LearningAnalysisInput {
  task_type: LearningTaskType;
  focus?: LearningAnalysisFocus;
  profile_id: string;
  model: string;
  speaking_language?: string | null;
  explanation_language: string;
  level: LearningLevel;
  thinking_enabled?: boolean;
  reasoning_control?: ReasoningSetting | null;
  custom_blocks?: CustomCardBlock[];
}

export interface SelectionQueryTurn {
  question: string;
  answer: string;
}

export interface SelectionQueryInput {
  selected_text: string;
  source_text: string;
  source_translation: string | null;
  source_language: string | null;
  question: string;
  history?: SelectionQueryTurn[];
  profile_id: string;
  model: string;
  explanation_language: string;
  level: LearningLevel;
  thinking_enabled?: boolean;
  reasoning_control?: ReasoningSetting | null;
  custom_blocks?: CustomCardBlock[];
}

export interface SelectionQueryResponse {
  answer: string;
  provider: string;
  model: string;
  prompt_version: string;
}

export interface DraftSectionLabels {
  sentence_and_translation: string;
  word_breakdown: string;
  grammar_suffix_notes: string;
}

export interface LearningDraftInput {
  card_type: LearningCardType;
  template_id?: string | null;
  layout?: CardTemplateLayout;
  section_labels?: DraftSectionLabels;
  block_labels?: Record<string, string>;
  fill_blank_spans?: FillBlankSpan[];
  include_native_on_front?: boolean;
  fill_blank_labels?: FillBlankSectionLabels;
}

export interface LearningExportInput {
  labels?: {
    definition: string;
    context: string;
  };
}
