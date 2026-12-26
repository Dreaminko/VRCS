import type { DropdownOption } from "../shared/ui/DropdownField";
import {
  localizedLanguageName,
} from "../translation/translation-languages.ts";
import {
  isSameBaseLanguage,
  isSourceTranslationUsable,
  normalizeLanguageList,
  normalizeLearningLanguage,
} from "./language-helpers.ts";
import type { LearningItemEdits } from "./learning-edits.ts";
import type { LearningPreferences } from "./preferences.ts";

export {
  isSameBaseLanguage,
  isSourceTranslationUsable,
  normalizeLanguageList,
  normalizeLearningLanguage,
};

function hasUnambiguousScriptMismatch(text: string, languageTag: string): boolean {
  const trimmed = text.trim();
  if (!trimmed) return false;
  const base = (normalizeLearningLanguage(languageTag) ?? "").toLowerCase().split("-")[0] ?? "";
  let hasLatin = false;
  let hasHangul = false;
  let hasKanaOrHan = false;
  for (const ch of trimmed) {
    const code = ch.codePointAt(0) ?? 0;
    if ((code >= 0x41 && code <= 0x5a) || (code >= 0x61 && code <= 0x7a) || (code >= 0xc0 && code <= 0x24f)) {
      hasLatin = true;
    } else if ((code >= 0xac00 && code <= 0xd7af) || (code >= 0x1100 && code <= 0x11ff) || (code >= 0x3130 && code <= 0x318f)) {
      hasHangul = true;
    } else if ((code >= 0x3040 && code <= 0x30ff) || (code >= 0x4e00 && code <= 0x9fff) || (code >= 0x3400 && code <= 0x4dbf)) {
      hasKanaOrHan = true;
    }
  }
  if (!hasLatin && !hasHangul && !hasKanaOrHan) return false;
  if (base === "ko") return !hasHangul;
  if (base === "ja" || base === "zh" || base === "yue") return !hasKanaOrHan;
  if (["en", "fr", "de", "es", "pt", "it", "nl", "pl", "sv", "da", "nb", "no", "fi", "cs", "ro", "hu", "tr", "vi", "id", "fil"].includes(base)) {
    return !hasLatin && (hasHangul || hasKanaOrHan);
  }
  return false;
}

export function resolveLearningLanguages({
  itemSourceLanguage,
  workingText,
  sourceText,
  preferences,
  itemOverride,
  uiLocale,
}: {
  itemSourceLanguage: string | null | undefined;
  workingText?: string;
  sourceText?: string;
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
  const rawDetectedSource = normalizeLearningLanguage(itemSourceLanguage);
  const textEdited = workingText !== undefined
    && sourceText !== undefined
    && workingText.trim() !== ""
    && workingText.trim() !== sourceText.trim();
  const sourceLanguageStale = Boolean(
    rawDetectedSource
    && (
      (workingText && hasUnambiguousScriptMismatch(workingText, rawDetectedSource))
      || (
        textEdited
        && configuredSpeaking !== "auto"
        && !isSameBaseLanguage(rawDetectedSource, configuredSpeaking)
        && isSameBaseLanguage(rawDetectedSource, explainInLanguage)
      )
    ),
  );
  const detectedSourceLanguage = sourceLanguageStale ? null : rawDetectedSource;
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
