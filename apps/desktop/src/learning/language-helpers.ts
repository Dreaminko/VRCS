import {
  TRANSLATION_LANGUAGE_CODES,
  canonicalLanguageTag,
} from "../shared/lib/language-catalog.ts";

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
