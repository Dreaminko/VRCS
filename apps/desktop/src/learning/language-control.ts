import type { DropdownOption } from "../shared/ui/DropdownField";
import {
  TRANSLATION_LANGUAGE_CODES,
  canonicalLanguageTag,
  localizedLanguageName,
} from "../translation/translation-languages.ts";
import type { LearningItemEdits } from "./learning-edits.ts";
import type { LearningPreferences } from "./preferences.ts";

const TRANSLATION_LANGUAGE_SET = new Set<string>(TRANSLATION_LANGUAGE_CODES);

export function normalizeLearningLanguage(value: string | null | undefined): string | null {
  if (!value) return null;
  const tag = canonicalLanguageTag(value);
  if (!tag) return null;
  if (TRANSLATION_LANGUAGE_SET.has(tag)) return tag;
  const lower = tag.toLowerCase();
  if (lower === "zh-cn" || lower === "zh-sg" || lower === "zh") return "zh-Hans";
  if (lower === "zh-tw" || lower === "zh-hk" || lower === "zh-mo") return "zh-Hant";
  const base = tag.split("-")[0];
  if (base && TRANSLATION_LANGUAGE_SET.has(base)) return base;
  return tag;
}

export function isSameBaseLanguage(
  a: string | null | undefined,
  b: string | null | undefined,
): boolean {
  const normA = normalizeLearningLanguage(a);
  const normB = normalizeLearningLanguage(b);
  if (!normA || !normB) return false;
  return normA.split("-")[0]?.toLowerCase() === normB.split("-")[0]?.toLowerCase();
}

export function normalizeLanguageList(values: unknown): string[] {
  if (!Array.isArray(values)) return [];
  const seen = new Set<string>();
  for (const value of values) {
    if (typeof value !== "string") continue;
    const normalized = normalizeLearningLanguage(value);
    if (normalized) seen.add(normalized);
  }
  return [...seen];
}

export function resolveLearningLanguages({
  itemSourceLanguage,
  preferences,
  itemOverride,
  uiLocale,
}: {
  itemSourceLanguage: string | null | undefined;
  preferences: Pick<LearningPreferences, "defaultSpeakingLanguage" | "explanationLanguage">;
  itemOverride?: Pick<LearningItemEdits, "speakingLanguage" | "explanationLanguage">;
  uiLocale?: string;
}) {
  const defaultExplainIn = preferences.explanationLanguage === "ui"
    ? normalizeLearningLanguage(uiLocale) ?? "en"
    : normalizeLearningLanguage(preferences.explanationLanguage) ?? normalizeLearningLanguage(uiLocale) ?? "en";
  const explainInLanguage = normalizeLearningLanguage(itemOverride?.explanationLanguage) ?? defaultExplainIn;

  const rawSpeaking = itemOverride?.speakingLanguage ?? preferences.defaultSpeakingLanguage ?? "auto";
  const configuredSpeaking = rawSpeaking === "auto"
    ? "auto"
    : normalizeLearningLanguage(rawSpeaking) ?? "auto";
  const detectedSourceLanguage = normalizeLearningLanguage(itemSourceLanguage);
  let speakingValue = configuredSpeaking;
  let effectiveSpeakingLanguage = configuredSpeaking === "auto"
    ? detectedSourceLanguage
    : configuredSpeaking;

  if (!itemOverride?.speakingLanguage && detectedSourceLanguage) {
    if (configuredSpeaking !== "auto" && isSameBaseLanguage(detectedSourceLanguage, configuredSpeaking)) {
      speakingValue = configuredSpeaking;
      effectiveSpeakingLanguage = configuredSpeaking;
    } else {
      speakingValue = "auto";
      effectiveSpeakingLanguage = detectedSourceLanguage;
    }
  }
  const canSwap = Boolean(effectiveSpeakingLanguage && effectiveSpeakingLanguage !== explainInLanguage);

  return {
    speakingValue,
    detectedSourceLanguage,
    effectiveSpeakingLanguage,
    explainInLanguage,
    canSwap,
  };
}

export function swapLearningLanguages(
  effectiveSpeakingLanguage: string | null,
  explainInLanguage: string,
): { speakingLanguage: string; explanationLanguage: string } | null {
  if (!effectiveSpeakingLanguage || !explainInLanguage || effectiveSpeakingLanguage === explainInLanguage) {
    return null;
  }
  return {
    speakingLanguage: explainInLanguage,
    explanationLanguage: effectiveSpeakingLanguage,
  };
}

export function isSourceTranslationUsable(
  item: {
    source_translation?: string | null;
    source_language?: string | null;
    source_translation_language?: string | null;
  },
  speakingLanguage: string | null | undefined,
  explanationLanguage: string,
): boolean {
  if (!item.source_translation?.trim()) return false;
  const normExplain = normalizeLearningLanguage(explanationLanguage) ?? explanationLanguage;
  const normTransLang = normalizeLearningLanguage(item.source_translation_language);
  if (normTransLang) {
    return normTransLang === normExplain;
  }
  const normSourceLang = normalizeLearningLanguage(item.source_language);
  const normSpeaking = normalizeLearningLanguage(speakingLanguage);
  if (normSourceLang && normSourceLang === normExplain && normSpeaking && normSpeaking !== normExplain) {
    return false;
  }
  return true;
}

export function buildSwapItemTextPatch(
  item: {
    working_text: string;
    source_translation?: string | null;
    source_language?: string | null;
    source_translation_language?: string | null;
  },
  currentWorkingText: string,
  fallbackNativeText: string,
  defaultSpeakingLanguage: string,
  explainInLanguage: string,
): {
  working_text: string;
  source_translation: string;
  source_language: string | null;
  source_translation_language: string | null;
} | null {
  const nextWorking = item.source_translation?.trim() || fallbackNativeText.trim();
  const nextTranslation = currentWorkingText.trim() || item.working_text.trim();
  if (!nextWorking || !nextTranslation) return null;

  const currentWorkingLang = normalizeLearningLanguage(item.source_language);
  let nextWorkingLang = normalizeLearningLanguage(item.source_translation_language);
  if (!nextWorkingLang) {
    if (
      defaultSpeakingLanguage !== "auto"
      && currentWorkingLang
      && !isSameBaseLanguage(defaultSpeakingLanguage, currentWorkingLang)
    ) {
      nextWorkingLang = normalizeLearningLanguage(defaultSpeakingLanguage);
    } else if (currentWorkingLang && !isSameBaseLanguage(explainInLanguage, currentWorkingLang)) {
      nextWorkingLang = normalizeLearningLanguage(explainInLanguage);
    }
  }
  return {
    working_text: nextWorking,
    source_translation: nextTranslation,
    source_language: nextWorkingLang,
    source_translation_language: currentWorkingLang,
  };
}

export function buildLanguageDropdownOptions(
  presetCodes: readonly string[],
  activeCode: string,
  locale: string,
  options: {
    autoLabel?: string;
    autoDetectedCode?: string | null;
    formatAutoDetected?: (language: string) => string;
    temporaryDescription?: string;
  } = {},
): DropdownOption[] {
  const items: DropdownOption[] = [];
  if (options.autoLabel) {
    const detectedName = options.autoDetectedCode
      ? localizedLanguageName(options.autoDetectedCode, locale)
      : null;
    items.push({
      value: "auto",
      label: detectedName
        ? (options.formatAutoDetected
          ? options.formatAutoDetected(detectedName)
          : `${detectedName} (${options.autoLabel})`)
        : options.autoLabel,
    });
  }
  const normalizedPresets = normalizeLanguageList(presetCodes);
  const presetSet = new Set(normalizedPresets);
  if (activeCode && activeCode !== "auto" && !presetSet.has(activeCode)) {
    items.push({
      value: activeCode,
      label: localizedLanguageName(activeCode, locale),
      description: options.temporaryDescription,
    });
  }
  for (const code of normalizedPresets) {
    items.push({ value: code, label: localizedLanguageName(code, locale) });
  }
  return items;
}
