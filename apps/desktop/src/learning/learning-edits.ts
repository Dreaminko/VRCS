import { normalizeLearningCardDraft } from "./learning.ts";
import type { LearningCardDraft, LearningCardType, LearningItem } from "./types.ts";

export interface LearningItemEdits {
  workingText?: string;
  cardType?: LearningCardType;
  templateId?: string | null;
  draft?: LearningCardDraft;
  speakingLanguage?: string;
  explanationLanguage?: string;
}

export function updateLearningItemEdits(
  edits: Record<number, LearningItemEdits>,
  itemId: number,
  patch: LearningItemEdits,
): Record<number, LearningItemEdits> {
  return { ...edits, [itemId]: { ...edits[itemId], ...patch } };
}

export function learningItemEditor(item: LearningItem, edits?: LearningItemEdits) {
  const draft = edits?.draft ?? item.draft;
  const dirty = JSON.stringify(draft && normalizeLearningCardDraft(draft))
    !== JSON.stringify(item.draft && normalizeLearningCardDraft(item.draft));
  const defaultCardType: LearningCardType = !item.analysis_stale && item.analysis?.task_type === "word_for_word_breakdown"
    ? "word_for_word_breakdown"
    : item.kind === "word"
      ? "vocabulary"
      : "sentence";
  const templateId = edits && "templateId" in edits
    ? (edits.templateId ?? null)
    : (draft?.template_id ?? null);
  return {
    workingText: edits?.workingText ?? item.working_text,
    cardType: edits?.cardType ?? draft?.card_type ?? defaultCardType,
    templateId,
    draft,
    dirty,
  };
}
