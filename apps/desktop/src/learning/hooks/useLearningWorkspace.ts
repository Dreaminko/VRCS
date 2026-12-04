import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import type {
  CardTemplateLayout,
  LearningAnalysisFocus,
  LearningCardType,
  LearningTaskType,
} from "../types";
import { activeCustomCardBlocks } from "../analysis-format";
import { useLearningAiConfiguration } from "./useLearningAiConfiguration";
import { useLearningCapture } from "./useLearningCapture";
import { useLearningInbox } from "./useLearningInbox";
import { updateLearningItemEdits, type LearningItemEdits } from "../learning-edits";
import type { Settings } from "../../settings/types";

export type { LearningPreferences } from "./useLearningAiConfiguration";

export function useLearningWorkspace(active: boolean, ready = active, settings?: Settings | null) {
  const { i18n } = useTranslation();
  const inbox = useLearningInbox(active, ready);
  const capture = useLearningCapture(ready, inbox.applyItem);
  const ai = useLearningAiConfiguration(settings);
  const [itemEdits, setItemEdits] = useState<Record<number, LearningItemEdits>>({});
  const editItem = useCallback((itemId: number, patch: LearningItemEdits) => {
    setItemEdits((current) => updateLearningItemEdits(current, itemId, patch));
  }, []);

  const analyze = useCallback((
    itemId: number,
    taskType: LearningTaskType,
    focus?: LearningAnalysisFocus,
    languages?: { speakingLanguage?: string | null; explanationLanguage?: string },
  ) => {
    if (!ai.preferences.profileId || !ai.preferences.model.trim()) {
      return Promise.resolve(null);
    }
    const speakingLanguage = languages && "speakingLanguage" in languages
      ? languages.speakingLanguage ?? null
      : ai.preferences.defaultSpeakingLanguage !== "auto"
        ? ai.preferences.defaultSpeakingLanguage
        : null;
    const customBlocks = activeCustomCardBlocks(
      ai.cardTemplates,
      ai.customCardTemplates,
      ai.customCardBlocks,
    );
    return inbox.analyze(itemId, {
      task_type: taskType,
      focus,
      profile_id: ai.preferences.profileId,
      model: ai.preferences.model.trim(),
      ...(speakingLanguage ? { speaking_language: speakingLanguage } : {}),
      explanation_language: languages?.explanationLanguage || ai.preferences.explanationLanguage,
      level: ai.preferences.explanationLevel,
      thinking_enabled: ai.preferences.thinkingEnabled,
      reasoning_control: ai.preferences.reasoningControl,
      ...(customBlocks.length > 0 ? { custom_blocks: customBlocks } : {}),
    });
  }, [ai.cardTemplates, ai.customCardBlocks, ai.customCardTemplates, ai.preferences, inbox.analyze]);

  const generateDraft = useCallback((
    itemId: number,
    cardType: LearningCardType,
    options?: { templateId?: string | null; layout?: CardTemplateLayout },
  ) => {
    const custom = options?.templateId
      ? ai.customCardTemplates.find((entry) => entry.id === options.templateId)
      : undefined;
    const layout = options?.layout ?? (
      custom ? { front: custom.front, back: custom.back } : ai.cardTemplates[cardType]
    );
    return inbox.generateDraft(itemId, cardType, {
      templateId: custom ? custom.id : null,
      layout,
      customCardBlocks: ai.customCardBlocks,
    });
  }, [ai.cardTemplates, ai.customCardBlocks, ai.customCardTemplates, inbox.generateDraft]);

  const deleteItem = useCallback(async (itemId: number): Promise<boolean> => {
    const result = await inbox.deleteItem(itemId);
    if (!result.deleted) return false;
    setItemEdits((current) => {
      const next = { ...current };
      delete next[itemId];
      return next;
    });
    await capture.refreshAfterDelete(result.item);
    return true;
  }, [capture.refreshAfterDelete, inbox.deleteItem]);

  const clearError = useCallback(() => {
    inbox.clearError();
    capture.clearError();
  }, [capture.clearError, inbox.clearError]);
  const locale = i18n.resolvedLanguage ?? "en-US";

  return useMemo(() => ({
    itemEdits,
    editItem,
    items: inbox.items,
    selectedItem: inbox.selectedItem,
    selectedId: inbox.selectedId,
    setSelectedId: inbox.setSelectedId,
    statusFilter: inbox.statusFilter,
    setStatusFilter: inbox.setStatusFilter,
    kindFilter: inbox.kindFilter,
    setKindFilter: inbox.setKindFilter,
    searchQuery: inbox.searchQuery,
    setSearchQuery: inbox.setSearchQuery,
    loading: inbox.loading,
    loadingMore: inbox.loadingMore,
    hasMore: inbox.hasMore,
    reload: inbox.reload,
    loadMore: inbox.loadMore,
    error: inbox.error || capture.error,
    clearError,
    itemErrors: inbox.itemErrors,
    getItemError: inbox.getItemError,
    busyByItem: inbox.busyByItem,
    streamingAnalysisByItem: inbox.streamingAnalysisByItem,
    isItemBusy: inbox.isItemBusy,
    isCollecting: capture.isCollecting,
    isCaptured: capture.isCaptured,
    captureBusyKeys: capture.captureBusyKeys,
    preferences: ai.preferences,
    setExplanationLevel: ai.setExplanationLevel,
    cardTemplates: ai.cardTemplates,
    customCardTemplates: ai.customCardTemplates,
    customCardBlocks: ai.customCardBlocks,
    collectSubtitle: capture.collectSubtitle,
    collectSubtitles: capture.collectSubtitles,
    collectLookup: capture.collectLookup,
    updateWorkingText: inbox.updateWorkingText,
    analyze,
    cancelAnalysis: inbox.cancelAnalysis,
    generateDraft,
    saveDraft: inbox.saveDraft,
    exportItem: inbox.exportItem,
    archiveItem: inbox.archiveItem,
    restoreItem: inbox.restoreItem,
    deleteItem,
    applyItem: inbox.applyItem,
    locale,
  }), [
    ai.cardTemplates,
    ai.customCardBlocks,
    ai.customCardTemplates,
    ai.preferences,
    ai.setExplanationLevel,
    analyze,
    capture,
    clearError,
    deleteItem,
    editItem,
    generateDraft,
    inbox,
    itemEdits,
    locale,
  ]);
}

export type LearningWorkspaceController = ReturnType<typeof useLearningWorkspace>;
