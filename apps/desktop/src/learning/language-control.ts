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
  const speakingValue = rawSpeaking === "auto"
    ? "auto"
    : normalizeLearningLanguage(rawSpeaking) ?? "auto";
  const detectedSourceLanguage = normalizeLearningLanguage(itemSourceLanguage);
  const effectiveSpeakingLanguage = speakingValue === "auto" ? detectedSourceLanguage : speakingValue;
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
