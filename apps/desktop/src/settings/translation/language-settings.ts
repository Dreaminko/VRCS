import type { ApiProfileView } from "../../providers/types";
import { liveTranslationServiceName } from "../../providers/recognition-services.ts";
import {
  canonicalLanguageTag,
  PLAMO_TRANSLATION_LANGUAGE_CODES,
  TRANSLATION_LANGUAGE_CODES,
} from "../../translation/translation-languages.ts";
import type { Settings, TranslationTargetSettings } from "../types";

function normalizedTargetLanguage(code: string): string {
  const trimmed = code.trim();
  return canonicalLanguageTag(trimmed) ?? trimmed.toLowerCase();
}

export function buildTargetRouteKeys(
  targets: readonly Pick<TranslationTargetSettings, "target_language">[],
): string[] {
  const seen = new Map<string, number>();
  return targets.map((target) => {
    const occurrence = seen.get(target.target_language) ?? 0;
    seen.set(target.target_language, occurrence + 1);
    return `${target.target_language}#${occurrence}`;
  });
}

export function updateTargetLanguageAtIndex(
  targets: TranslationTargetSettings[],
  index: number,
  targetLanguage: string,
): TranslationTargetSettings[] {
  if (index < 0 || index >= targets.length) return targets;
  const nextNormalized = normalizedTargetLanguage(targetLanguage);
  if (targets.some((item, i) => i !== index && normalizedTargetLanguage(item.target_language) === nextNormalized)) {
    return targets;
  }
  return targets.map((item, i) => (i === index ? { ...item, target_language: targetLanguage } : item));
}

export function targetLanguageCodes(target: TranslationTargetSettings, usedLanguages: string[], profiles: ApiProfileView[], liveService?: string): string[] {
  const native = liveTranslationServiceName(liveService);
  const profile = profiles.find((item) => item.id === target.profile_id);
  const codes = native
    ? TRANSLATION_LANGUAGE_CODES.filter((code) => liveService !== "gemini_live_translate" || !["yue-Hant", "nl"].includes(code))
    : target.backend === "plamo_local"
      ? [...PLAMO_TRANSLATION_LANGUAGE_CODES]
      : profile?.capabilities.supported_languages ?? TRANSLATION_LANGUAGE_CODES;
  return codes.filter((code) => code === target.target_language || !usedLanguages.includes(code));
}

export function saveLanguagePreset(settings: Settings, name: string): Settings {
  if (settings.language_presets.length >= 5) return settings;
  return {
    ...settings,
    language_presets: [...settings.language_presets, {
      id: crypto.randomUUID(), name,
      speaker_recognition_languages: [...settings.asr.speaker_languages],
      microphone_recognition_languages: [...settings.asr.microphone_languages],
      translation_mode: settings.translation.mode,
      speaker_targets: structuredClone(settings.translation.speaker_targets),
      microphone_targets: structuredClone(settings.translation.microphone_targets),
      osc_translation_strategy: settings.osc.translation_strategy,
    }],
  };
}

export function applyLanguagePreset(settings: Settings, id: string): Settings {
  const preset = settings.language_presets.find((item) => item.id === id);
  if (!preset) return settings;
  return {
    ...settings,
    asr: {
      ...settings.asr,
      speaker_languages: [...preset.speaker_recognition_languages],
      microphone_languages: [...preset.microphone_recognition_languages],
    },
    translation: { ...settings.translation, mode: preset.translation_mode,
      speaker_targets: structuredClone(preset.speaker_targets),
      microphone_targets: structuredClone(preset.microphone_targets) },
    osc: { ...settings.osc, translation_strategy: preset.osc_translation_strategy },
  };
}
