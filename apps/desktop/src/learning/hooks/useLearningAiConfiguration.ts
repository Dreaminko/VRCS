import { useMemo } from "react";
import { useTranslation } from "react-i18next";

import { DEFAULT_CARD_TEMPLATES, cloneCardTemplateMap } from "../analysis-format";
import { normalizeLearningLanguage } from "../language-control";
import { useStoreValue, type SubscribableStore } from "../../shared/external-store";
import { learningModelSelection } from "../../shared/protocol/model-selection";
import type { Settings } from "../../shared/protocol/settings";
import type { CardTemplateLayout, CustomCardBlock, CustomCardTemplate, LearningCardType } from "../types";
import {
  learningPreferencesSnapshot, normalizeLearningLevel, readCardTemplatePreferences,
  readFillBlankPreferences, readLearningPreferences, subscribeLearningPreferences,
  updateCardTemplatePreferences, updateFillBlankPreferences,
  updateLearningPreferences as setPreferences,
  type FillBlankPreferences,
} from "../preferences";

export type { LearningPreferences } from "../preferences";

const learningPreferencesStore: SubscribableStore<string | null> = {
  subscribe: subscribeLearningPreferences,
  getSnapshot: learningPreferencesSnapshot,
};

export function useLearningAiConfiguration(settings?: Settings | null) {
  const { i18n } = useTranslation();
  const serialized = useStoreValue(learningPreferencesStore);
  const saved = useMemo(() => readLearningPreferences(serialized), [serialized]);
  const templates = useMemo(() => readCardTemplatePreferences(serialized), [serialized]);
  const fillBlankPreferences = useMemo(() => readFillBlankPreferences(serialized), [serialized]);
  const binding = learningModelSelection(settings);
  const resolvedExplainIn = saved.explanationLanguage === "ui"
    ? normalizeLearningLanguage(i18n.resolvedLanguage) ?? "en"
    : normalizeLearningLanguage(saved.explanationLanguage) ?? "en";
  const preferences = useMemo(() => ({
    ...saved,
    profileId: binding.profile_id ?? "",
    model: binding.model,
    thinkingEnabled: binding.thinking_enabled,
    reasoningControl: binding.reasoning_control ?? null,
    explanationLanguage: resolvedExplainIn,
  }), [
    saved,
    binding.profile_id,
    binding.model,
    binding.thinking_enabled,
    binding.reasoning_control,
    resolvedExplainIn,
  ]);
  return {
    preferences,
    speakingLanguages: saved.speakingLanguages,
    defaultSpeakingLanguage: saved.defaultSpeakingLanguage,
    explainInLanguages: saved.explainInLanguages,
    explanationLanguagePreference: saved.explanationLanguage === "ui"
      ? "ui"
      : normalizeLearningLanguage(saved.explanationLanguage) ?? "ui",
    setSpeakingConfig: (speakingLanguages: string[], defaultSpeakingLanguage: string) => setPreferences((current) => ({
      ...current,
      speakingLanguages,
      defaultSpeakingLanguage,
    })),
    setExplainInConfig: (explainInLanguages: string[], explanationLanguage: string) => setPreferences((current) => ({
      ...current,
      explainInLanguages,
      explanationLanguage,
    })),
    setExplanationLanguage: (explanationLanguage: string) => setPreferences((current) => ({ ...current, explanationLanguage })),
    setExplanationLevel: (explanationLevel: string) => setPreferences((current) => ({
      ...current, explanationLevel: normalizeLearningLevel(explanationLevel),
    })),
    setShowOriginalSource: (showOriginalSource: boolean) => setPreferences((current) => ({
      ...current,
      showOriginalSource,
    })),
    cardTemplates: templates.cardTemplates,
    customCardTemplates: templates.customCardTemplates,
    customCardBlocks: templates.customCardBlocks,
    fillBlankPreferences,
    setFillBlankPreferences: (patch: Partial<FillBlankPreferences>) => updateFillBlankPreferences((current) => ({
      ...current,
      ...patch,
    })),
    setCardTemplate: (cardType: LearningCardType, layout: CardTemplateLayout) => updateCardTemplatePreferences((current) => {
      const nextTemplates = cloneCardTemplateMap(current.cardTemplates);
      nextTemplates[cardType] = layout;
      return { ...current, cardTemplates: nextTemplates };
    }),
    resetCardTemplate: (cardType: LearningCardType) => updateCardTemplatePreferences((current) => {
      const nextTemplates = cloneCardTemplateMap(current.cardTemplates);
      nextTemplates[cardType] = {
        front: [...DEFAULT_CARD_TEMPLATES[cardType].front],
        back: [...DEFAULT_CARD_TEMPLATES[cardType].back],
      };
      return { ...current, cardTemplates: nextTemplates };
    }),
    saveCustomCardTemplate: (template: CustomCardTemplate) => updateCardTemplatePreferences((current) => {
      const exists = current.customCardTemplates.some((item) => item.id === template.id);
      const customCardTemplates = exists
        ? current.customCardTemplates.map((item) => (item.id === template.id ? template : item))
        : [...current.customCardTemplates, template];
      return { ...current, customCardTemplates };
    }),
    deleteCustomCardTemplate: (id: string) => updateCardTemplatePreferences((current) => ({
      ...current,
      customCardTemplates: current.customCardTemplates.filter((item) => item.id !== id),
    })),
    saveCustomCardBlock: (block: CustomCardBlock) => updateCardTemplatePreferences((current) => {
      const exists = current.customCardBlocks.some((item) => item.id === block.id);
      const customCardBlocks = exists
        ? current.customCardBlocks.map((item) => (item.id === block.id ? block : item))
        : [...current.customCardBlocks, block];
      return { ...current, customCardBlocks };
    }),
    deleteCustomCardBlock: (id: string) => updateCardTemplatePreferences((current) => ({
      ...current,
      customCardBlocks: current.customCardBlocks.filter((item) => item.id !== id),
    })),
  };
}
