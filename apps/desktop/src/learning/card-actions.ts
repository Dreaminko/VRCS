import type { LearningItem, LearningTaskType } from "./types.ts";

export interface GenerateBreakdownWithAiParams {
  itemId: number;
  canUseAi: boolean;
  speakingLanguage: string | null;
  explanationLanguage: string;
  clearAutoSaveTimer: () => void;
  prepareWorkingText: () => Promise<boolean>;
  clearAppendFeedback: () => void;
  clearEditingBlock: () => void;
  showBack: () => void;
  analyze: (
    itemId: number,
    taskType: LearningTaskType,
    focus?: undefined,
    languages?: { speakingLanguage?: string | null; explanationLanguage?: string },
  ) => Promise<LearningItem | null>;
  generateDraft: (
    itemId: number,
    cardType: "word_for_word_breakdown",
  ) => Promise<LearningItem | null>;
  acceptItem: (item: LearningItem) => void;
  onGenerated: () => void;
}

export async function executeGenerateBreakdownWithAi({
  itemId,
  canUseAi,
  speakingLanguage,
  explanationLanguage,
  clearAutoSaveTimer,
  prepareWorkingText,
  clearAppendFeedback,
  clearEditingBlock,
  showBack,
  analyze,
  generateDraft,
  acceptItem,
  onGenerated,
}: GenerateBreakdownWithAiParams): Promise<boolean> {
  clearAutoSaveTimer();
  if (!canUseAi || !await prepareWorkingText()) return false;
  clearAppendFeedback();
  clearEditingBlock();
  showBack();
  const analyzed = await analyze(itemId, "word_for_word_breakdown", undefined, {
    speakingLanguage,
    explanationLanguage,
  });
  if (!analyzed) return false;
  const generated = await generateDraft(itemId, "word_for_word_breakdown");
  if (!generated) return false;
  acceptItem(generated);
  onGenerated();
  return true;
}
