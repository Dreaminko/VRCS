import { useCallback, useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import type {
  CardTemplateLayout,
  FillBlankPrepareResponse,
  FillBlankSectionLabels,
  FillBlankSpan,
  LearningAnalysisFocus,
  LearningCardType,
  LearningTaskType,
} from "../types";
import { activeCustomCardBlocks, cardBlockLabels } from "../analysis-format";
import { learningApi } from "../api";
import { useLearningAiConfiguration } from "./useLearningAiConfiguration";
import { useLearningCapture } from "./useLearningCapture";
import { useLearningInbox } from "./useLearningInbox";
import type { LearningItemEdits } from "../learning-edits";
import {
  clearAllLearningItemEdits,
  clearLearningItemEdits,
  patchLearningItemEdits,
} from "../learning-store-core";
import type { Settings } from "../../shared/protocol/settings";

export type { LearningPreferences } from "./useLearningAiConfiguration";
export type { FillBlankPreferences } from "../preferences";

const MAX_FILL_BLANK_PREPARE_CACHE = 24;

export function useLearningWorkspace(active: boolean, ready = active, settings?: Settings | null) {
  const { t, i18n } = useTranslation();
  const ai = useLearningAiConfiguration(settings);
  const inbox = useLearningInbox(active, ready);
  const capture = useLearningCapture(ready, inbox.applyItem, {
    learningLanguage: ai.preferences.defaultSpeakingLanguage,
    explanationLanguage: ai.preferences.explanationLanguage,
  });
  const prepareCacheRef = useRef(new Map<string, FillBlankPrepareResponse>());
  const editItem = useCallback((itemId: number, patch: LearningItemEdits) => {
    patchLearningItemEdits(itemId, patch);
  }, []);

  useEffect(() => {
    if (!ready) {
      prepareCacheRef.current.clear();
      clearAllLearningItemEdits();
    }
  }, [ready]);

  const fillBlankSectionLabels = useCallback((): FillBlankSectionLabels => ({
    sentence_and_translation: t("learning.card.sections.sentenceAndTranslation"),
    full_translation: t("learning.card.sections.fullTranslation"),
    correct_answer: t("learning.card.sections.correctAnswer"),
    vocabulary_breakdown: t("learning.card.sections.vocabularyBreakdown"),
    grammar_suffix_notes: t("learning.card.sections.grammarSuffixNotes"),
  }), [t]);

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

  const translateItem = useCallback((
    itemId: number,
    options?: { targetLanguage?: string; speakingLanguage?: string | null },
  ) => {
    const speakingLanguage = options && "speakingLanguage" in options
      ? options.speakingLanguage ?? null
      : ai.preferences.defaultSpeakingLanguage !== "auto"
        ? ai.preferences.defaultSpeakingLanguage
        : null;
    const targetLanguage = options?.targetLanguage || ai.preferences.explanationLanguage;
    return inbox.translateItem(itemId, {
      target_language: targetLanguage,
      ...(speakingLanguage ? { speaking_language: speakingLanguage } : {}),
    });
  }, [ai.preferences.defaultSpeakingLanguage, ai.preferences.explanationLanguage, inbox.translateItem]);

  const generateDraft = useCallback((
    itemId: number,
    cardType: LearningCardType,
    options?: {
      templateId?: string | null;
      layout?: CardTemplateLayout;
      fillBlankSpans?: FillBlankSpan[];
      includeNativeOnFront?: boolean;
    },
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
      fillBlankSpans: options?.fillBlankSpans,
      includeNativeOnFront: options?.includeNativeOnFront,
      ...(cardType === "fill_blank" ? { fillBlankLabels: fillBlankSectionLabels() } : {}),
    });
  }, [ai.cardTemplates, ai.customCardBlocks, ai.customCardTemplates, fillBlankSectionLabels, inbox.generateDraft]);

  const prepareFillBlank = useCallback(async (
    itemId: number,
    options: {
      workingText: string;
      nativeText?: string | null;
      speakingLanguage?: string | null;
      explanationLanguage?: string;
    },
    signal?: AbortSignal,
  ): Promise<FillBlankPrepareResponse | null> => {
    if (!ai.preferences.profileId || !ai.preferences.model.trim()) {
      return null;
    }
    const speakingLanguage = "speakingLanguage" in options
      ? options.speakingLanguage ?? null
      : ai.preferences.defaultSpeakingLanguage !== "auto"
        ? ai.preferences.defaultSpeakingLanguage
        : null;
    const explanationLanguage = options.explanationLanguage || ai.preferences.explanationLanguage;
    const nativeText = options.nativeText?.trim() || "";
    const cacheKey = [
      itemId,
      options.workingText.trim(),
      nativeText,
      speakingLanguage ?? "",
      explanationLanguage,
    ].join("|");
    const cached = prepareCacheRef.current.get(cacheKey);
    if (cached) {
      prepareCacheRef.current.delete(cacheKey);
      prepareCacheRef.current.set(cacheKey, cached);
      return cached;
    }

    const response = await learningApi.prepareFillBlank(
      itemId,
      {
        profile_id: ai.preferences.profileId,
        model: ai.preferences.model.trim(),
        ...(speakingLanguage ? { speaking_language: speakingLanguage } : {}),
        explanation_language: explanationLanguage,
        ...(nativeText ? { native_text: nativeText } : {}),
        thinking_enabled: false,
        reasoning_control: null,
      },
      signal,
    );
    if (prepareCacheRef.current.size >= MAX_FILL_BLANK_PREPARE_CACHE) {
      const oldestKey = prepareCacheRef.current.keys().next().value;
      if (oldestKey !== undefined) prepareCacheRef.current.delete(oldestKey);
    }
    prepareCacheRef.current.set(cacheKey, response);
    return response;
  }, [
    ai.preferences.defaultSpeakingLanguage,
    ai.preferences.explanationLanguage,
    ai.preferences.model,
    ai.preferences.profileId,
  ]);

  const generateFillBlank = useCallback((
    itemId: number,
    options: {
      nativeSentence?: string | null;
      blanks: FillBlankSpan[];
      selectedNativeTexts?: string[];
      choiceCount: number;
      includeNativeOnFront: boolean;
      speakingLanguage?: string | null;
      explanationLanguage?: string;
      templateId?: string | null;
      layout?: CardTemplateLayout;
    },
  ) => {
    if (!ai.preferences.profileId || !ai.preferences.model.trim()) {
      return Promise.resolve(null);
    }
    const speakingLanguage = "speakingLanguage" in options
      ? options.speakingLanguage ?? null
      : ai.preferences.defaultSpeakingLanguage !== "auto"
        ? ai.preferences.defaultSpeakingLanguage
        : null;
    const custom = options.templateId
      ? ai.customCardTemplates.find((entry) => entry.id === options.templateId)
      : undefined;
    const layout = options.layout ?? (
      custom ? { front: custom.front, back: custom.back } : ai.cardTemplates.fill_blank
    );
    return inbox.generateFillBlank(itemId, {
      profile_id: ai.preferences.profileId,
      model: ai.preferences.model.trim(),
      ...(speakingLanguage ? { speaking_language: speakingLanguage } : {}),
      explanation_language: options.explanationLanguage || ai.preferences.explanationLanguage,
      level: ai.preferences.explanationLevel,
      thinking_enabled: ai.preferences.thinkingEnabled,
      reasoning_control: ai.preferences.reasoningControl,
      ...(options.nativeSentence?.trim() ? { native_sentence: options.nativeSentence.trim() } : {}),
      blanks: options.blanks,
      ...(options.selectedNativeTexts?.length ? { selected_native_texts: options.selectedNativeTexts } : {}),
      choice_count: options.choiceCount,
      include_native_on_front: options.includeNativeOnFront,
      ...(custom ? { template_id: custom.id } : {}),
      layout,
      section_labels: fillBlankSectionLabels(),
      block_labels: cardBlockLabels(t, ai.customCardBlocks),
    });
  }, [ai.cardTemplates, ai.customCardBlocks, ai.customCardTemplates, ai.preferences, fillBlankSectionLabels, inbox.generateFillBlank, t]);

  const deleteItem = useCallback(async (itemId: number): Promise<boolean> => {
    const result = await inbox.deleteItem(itemId);
    if (!result.deleted) return false;
    clearLearningItemEdits(itemId);
    await capture.refreshAfterDelete(result.item);
    return true;
  }, [capture.refreshAfterDelete, inbox.deleteItem]);

  const clearError = useCallback(() => {
    inbox.clearError();
    capture.clearError();
  }, [capture.clearError, inbox.clearError]);
  const locale = i18n.resolvedLanguage ?? "en-US";

  return useMemo(() => ({
    editItem,
    items: inbox.items,
    selectedItem: inbox.selectedItem,
    selectedId: inbox.selectedId,
    setSelectedId: inbox.setSelectedId,
    detailLoading: inbox.detailLoading,
    detailError: inbox.detailError,
    retrySelectedItem: inbox.retrySelectedItem,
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
    isItemBusy: inbox.isItemBusy,
    isCollecting: capture.isCollecting,
    isCaptured: capture.isCaptured,
    captureBusyKeys: capture.captureBusyKeys,
    preferences: ai.preferences,
    setExplanationLevel: ai.setExplanationLevel,
    fillBlankPreferences: ai.fillBlankPreferences,
    setFillBlankPreferences: ai.setFillBlankPreferences,
    cardTemplates: ai.cardTemplates,
    customCardTemplates: ai.customCardTemplates,
    customCardBlocks: ai.customCardBlocks,
    collectSubtitle: capture.collectSubtitle,
    collectSubtitles: capture.collectSubtitles,
    collectLookup: capture.collectLookup,
    patchItem: inbox.patchItem,
    updateWorkingText: inbox.updateWorkingText,
    analyze,
    cancelAnalysis: inbox.cancelAnalysis,
    translateItem,
    generateDraft,
    prepareFillBlank,
    generateFillBlank,
    fillBlankSectionLabels,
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
    ai.fillBlankPreferences,
    ai.preferences,
    ai.setExplanationLevel,
    ai.setFillBlankPreferences,
    analyze,
    capture,
    clearError,
    deleteItem,
    editItem,
    fillBlankSectionLabels,
    generateDraft,
    generateFillBlank,
    inbox,
    locale,
    prepareFillBlank,
    translateItem,
  ]);
}

export type LearningWorkspaceController = ReturnType<typeof useLearningWorkspace>;
