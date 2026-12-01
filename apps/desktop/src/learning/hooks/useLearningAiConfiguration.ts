import { useMemo, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import { normalizeLearningLanguage } from "../language-control";
import { learningModelSelection } from "../../settings/model-selection";
import type { Settings } from "../../settings/types";
import {
  learningPreferencesSnapshot, normalizeLearningLevel, readLearningPreferences,
  subscribeLearningPreferences, updateLearningPreferences as setPreferences,
} from "../preferences";

export type { LearningPreferences } from "../preferences";

export function useLearningAiConfiguration(settings?: Settings | null) {
  const { i18n } = useTranslation();
  const serialized = useSyncExternalStore(subscribeLearningPreferences, learningPreferencesSnapshot);
  const saved = useMemo(() => readLearningPreferences(serialized), [serialized]);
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
  };
}
