import { canonicalLanguageTag } from "../translation/translation-languages.ts";
import {
  DEFAULT_FILL_BLANK_CHOICE_COUNT,
  clampFillBlankChoiceCount,
} from "./fill-blank.ts";
import {
  BUILTIN_CARD_TYPES,
  DEFAULT_CARD_TEMPLATES,
  cloneCardTemplateMap,
  normalizeCardTemplateLayout,
  normalizeCustomCardBlocks,
  normalizeCustomCardTemplates,
} from "./analysis-format.ts";
import { normalizeLanguageList, normalizeLearningLanguage } from "./language-helpers.ts";
import type { CardTemplateMap, CustomCardBlock, CustomCardTemplate, LearningLevel } from "./types";
import type { ReasoningSetting } from "../translation/translation-thinking";
import type { LearningAiSettings } from "../shared/protocol/settings";

const LEARNING_PREFERENCES_KEY = "vrcs.learning.preferences.v1";
const PREFERENCES_CHANGED = "vrcs:learning-preferences-changed";

export interface CardTemplatePreferences {
  cardTemplates: CardTemplateMap;
  customCardTemplates: CustomCardTemplate[];
  customCardBlocks: CustomCardBlock[];
}

export interface FillBlankPreferences {
  includeNativeOnFront: boolean;
  choiceCount: number;
}

export const DEFAULT_FILL_BLANK_PREFERENCES: FillBlankPreferences = {
  includeNativeOnFront: false,
  choiceCount: DEFAULT_FILL_BLANK_CHOICE_COUNT,
};

export interface LearningPreferences {
  profileId: string;
  model: string;
  speakingLanguages: string[];
  defaultSpeakingLanguage: string;
  explainInLanguages: string[];
  explanationLanguage: string;
  explanationLevel: LearningLevel;
  showOriginalSource: boolean;
  thinkingEnabled: boolean;
  reasoningControl: ReasoningSetting | null;
}

const DEFAULT_PREFERENCES: LearningPreferences = {
  profileId: "",
  model: "",
  speakingLanguages: [],
  defaultSpeakingLanguage: "auto",
  explainInLanguages: [],
  explanationLanguage: "ui",
  explanationLevel: "beginner",
  showOriginalSource: true,
  thinkingEnabled: false,
  reasoningControl: null,
};

export function learningPreferencesSnapshot(): string | null {
  try {
    return window.localStorage.getItem(LEARNING_PREFERENCES_KEY);
  } catch {
    return null;
  }
}

export function readLearningPreferences(serialized: string | null): LearningPreferences {
  try {
    const parsed = JSON.parse(serialized ?? "null") as Partial<LearningPreferences> | null;
    if (!parsed) return { ...DEFAULT_PREFERENCES };
    const speakingLanguages = normalizeLanguageList(parsed.speakingLanguages);
    const parsedDefaultSpeaking = typeof parsed.defaultSpeakingLanguage === "string"
      && parsed.defaultSpeakingLanguage !== "auto"
      ? normalizeLearningLanguage(parsed.defaultSpeakingLanguage)
      : null;
    if (parsedDefaultSpeaking && !speakingLanguages.includes(parsedDefaultSpeaking)) {
      speakingLanguages.unshift(parsedDefaultSpeaking);
    }

    const explainInLanguages = normalizeLanguageList(parsed.explainInLanguages);
    const rawExplainIn = typeof parsed.explanationLanguage === "string"
      && parsed.explanationLanguage !== "ui"
      ? parsed.explanationLanguage
      : null;
    const explanationLanguage = rawExplainIn
      ? (Array.isArray(parsed.explainInLanguages)
        ? normalizeLearningLanguage(rawExplainIn)
        : canonicalLanguageTag(rawExplainIn)) ?? "ui"
      : "ui";
    const normalizedExplainIn = explanationLanguage !== "ui"
      ? normalizeLearningLanguage(explanationLanguage)
      : null;
    if (normalizedExplainIn && !explainInLanguages.includes(normalizedExplainIn)) {
      explainInLanguages.unshift(normalizedExplainIn);
    }

    return {
      profileId: typeof parsed.profileId === "string" ? parsed.profileId : "",
      model: typeof parsed.model === "string" ? parsed.model : "",
      speakingLanguages,
      defaultSpeakingLanguage: parsedDefaultSpeaking ?? "auto",
      explainInLanguages,
      explanationLanguage,
      explanationLevel: normalizeLearningLevel(parsed.explanationLevel),
      showOriginalSource: parsed.showOriginalSource !== false,
      thinkingEnabled: parsed.thinkingEnabled === true,
      reasoningControl: readReasoningControl(parsed.reasoningControl),
    };
  } catch {
    return { ...DEFAULT_PREFERENCES };
  }
}

function readReasoningControl(value: unknown): ReasoningSetting | null {
  if (!value || typeof value !== "object") return null;
  const control = value as { type?: unknown; value?: unknown };
  if (control.type === "effort" && typeof control.value === "string"
    && /^[a-z0-9_]{1,32}$/.test(control.value)) {
    return { type: "effort", value: control.value };
  }
  if (control.type === "budget_tokens" && typeof control.value === "number"
    && Number.isSafeInteger(control.value)
    && (control.value === -1 || (control.value > 0 && control.value <= 4_294_967_295))) {
    return { type: "budget_tokens", value: control.value };
  }
  return null;
}

export function normalizeLearningLevel(value: unknown): LearningLevel {
  if (value === "beginner" || value === "intermediate" || value === "advanced") return value;
  if (value === "brief") return "beginner";
  if (value === "standard") return "intermediate";
  if (value === "detailed") return "advanced";
  return DEFAULT_PREFERENCES.explanationLevel;
}

export function updateLearningPreferences(
  update: (current: LearningPreferences) => LearningPreferences,
): void {
  const serialized = learningPreferencesSnapshot();
  const updated = update(readLearningPreferences(serialized));
  let stored: Record<string, unknown> = {};
  try { stored = JSON.parse(serialized ?? "{}") ?? {}; } catch { /* Replace invalid preferences. */ }
  const speakingLanguages = normalizeLanguageList(updated.speakingLanguages);
  const defaultSpeakingLanguage = updated.defaultSpeakingLanguage === "auto"
    ? "auto"
    : normalizeLearningLanguage(updated.defaultSpeakingLanguage) ?? "auto";
  if (defaultSpeakingLanguage !== "auto" && !speakingLanguages.includes(defaultSpeakingLanguage)) {
    speakingLanguages.unshift(defaultSpeakingLanguage);
  }
  const explainInLanguages = normalizeLanguageList(updated.explainInLanguages);
  const explanationLanguage = updated.explanationLanguage === "ui"
    ? "ui"
    : normalizeLearningLanguage(updated.explanationLanguage) ?? "ui";
  if (explanationLanguage !== "ui" && !explainInLanguages.includes(explanationLanguage)) {
    explainInLanguages.unshift(explanationLanguage);
  }
  const next = JSON.stringify({
    ...stored,
    speakingLanguages,
    defaultSpeakingLanguage,
    explainInLanguages,
    explanationLanguage,
    explanationLevel: updated.explanationLevel,
    showOriginalSource: updated.showOriginalSource !== false,
  });
  if (next === serialized) return;
  window.localStorage.setItem(LEARNING_PREFERENCES_KEY, next);
  window.dispatchEvent(new Event(PREFERENCES_CHANGED));
}

export function readCardTemplatePreferences(serialized: string | null): CardTemplatePreferences {
  const cardTemplates = cloneCardTemplateMap();
  let customCardTemplates: CustomCardTemplate[] = [];
  let customCardBlocks: CustomCardBlock[] = [];
  try {
    const parsed = JSON.parse(serialized ?? "null") as {
      cardTemplates?: Partial<Record<string, unknown>>;
      customCardTemplates?: unknown;
      customCardBlocks?: unknown;
    } | null;
    if (parsed && typeof parsed === "object") {
      customCardBlocks = normalizeCustomCardBlocks(parsed.customCardBlocks);
      const validCustomBlockIds = new Set(customCardBlocks.map((block) => block.id));
      if (parsed.cardTemplates && typeof parsed.cardTemplates === "object") {
        for (const cardType of BUILTIN_CARD_TYPES) {
          if (cardType in parsed.cardTemplates) {
            cardTemplates[cardType] = normalizeCardTemplateLayout(
              parsed.cardTemplates[cardType],
              DEFAULT_CARD_TEMPLATES[cardType],
              validCustomBlockIds,
            );
          }
        }
      }
      customCardTemplates = normalizeCustomCardTemplates(parsed.customCardTemplates, validCustomBlockIds);
    }
  } catch { /* Fall back to default templates. */ }
  return { cardTemplates, customCardTemplates, customCardBlocks };
}

export function updateCardTemplatePreferences(
  update: (current: CardTemplatePreferences) => CardTemplatePreferences,
): void {
  const serialized = learningPreferencesSnapshot();
  const updated = update(readCardTemplatePreferences(serialized));
  let stored: Record<string, unknown> = {};
  try { stored = JSON.parse(serialized ?? "{}") ?? {}; } catch { /* Replace invalid preferences. */ }
  const customCardBlocks = normalizeCustomCardBlocks(updated.customCardBlocks);
  const validCustomBlockIds = new Set(customCardBlocks.map((block) => block.id));
  const cardTemplates = cloneCardTemplateMap();
  for (const cardType of BUILTIN_CARD_TYPES) {
    cardTemplates[cardType] = normalizeCardTemplateLayout(
      updated.cardTemplates[cardType],
      DEFAULT_CARD_TEMPLATES[cardType],
      validCustomBlockIds,
    );
  }
  const customCardTemplates = normalizeCustomCardTemplates(updated.customCardTemplates, validCustomBlockIds);
  const nextObj: Record<string, unknown> = {
    ...stored,
    cardTemplates,
    customCardTemplates,
    customCardBlocks,
  };
  if (JSON.stringify(cardTemplates) === JSON.stringify(DEFAULT_CARD_TEMPLATES)) {
    delete nextObj.cardTemplates;
  }
  if (customCardTemplates.length === 0) {
    delete nextObj.customCardTemplates;
  }
  if (customCardBlocks.length === 0) {
    delete nextObj.customCardBlocks;
  }
  const next = JSON.stringify(nextObj);
  if (next === serialized) return;
  window.localStorage.setItem(LEARNING_PREFERENCES_KEY, next);
  window.dispatchEvent(new Event(PREFERENCES_CHANGED));
}

export function readFillBlankPreferences(serialized: string | null): FillBlankPreferences {
  try {
    const parsed = JSON.parse(serialized ?? "null") as {
      fillBlank?: { includeNativeOnFront?: unknown; choiceCount?: unknown };
    } | null;
    const raw = parsed?.fillBlank;
    if (!raw || typeof raw !== "object") return { ...DEFAULT_FILL_BLANK_PREFERENCES };
    return {
      includeNativeOnFront: raw.includeNativeOnFront === true,
      choiceCount: clampFillBlankChoiceCount(raw.choiceCount),
    };
  } catch {
    return { ...DEFAULT_FILL_BLANK_PREFERENCES };
  }
}

export function updateFillBlankPreferences(
  update: (current: FillBlankPreferences) => FillBlankPreferences,
): void {
  const serialized = learningPreferencesSnapshot();
  const updated = update(readFillBlankPreferences(serialized));
  const normalized: FillBlankPreferences = {
    includeNativeOnFront: updated.includeNativeOnFront === true,
    choiceCount: clampFillBlankChoiceCount(updated.choiceCount),
  };
  let stored: Record<string, unknown> = {};
  try { stored = JSON.parse(serialized ?? "{}") ?? {}; } catch { /* Replace invalid preferences. */ }
  const nextObj: Record<string, unknown> = { ...stored };
  if (
    normalized.includeNativeOnFront === DEFAULT_FILL_BLANK_PREFERENCES.includeNativeOnFront
    && normalized.choiceCount === DEFAULT_FILL_BLANK_PREFERENCES.choiceCount
  ) {
    delete nextObj.fillBlank;
  } else {
    nextObj.fillBlank = normalized;
  }
  const next = JSON.stringify(nextObj);
  if (next === serialized) return;
  window.localStorage.setItem(LEARNING_PREFERENCES_KEY, next);
  window.dispatchEvent(new Event(PREFERENCES_CHANGED));
}

export function legacyLearningBinding(serialized: string | null): LearningAiSettings | null {
  const saved = readLearningPreferences(serialized);
  if (!saved.profileId && !saved.model) return null;
  return { profile_id: saved.profileId || null, model: saved.model, use_default_model: false,
    thinking_enabled: saved.thinkingEnabled, reasoning_control: saved.reasoningControl };
}

export function clearLegacyLearningBinding(): void {
  const serialized = learningPreferencesSnapshot();
  if (!serialized) return;
  try {
    const stored = JSON.parse(serialized);
    for (const key of ["profileId", "model", "thinkingEnabled", "reasoningControl"]) delete stored[key];
    window.localStorage.setItem(LEARNING_PREFERENCES_KEY, JSON.stringify(stored));
    window.dispatchEvent(new Event(PREFERENCES_CHANGED));
  } catch { /* Leave unreadable preferences unchanged. */ }
}

export function subscribeLearningPreferences(listener: () => void): () => void {
  const onStorage = (event: StorageEvent) => {
    if (event.key === null || event.key === LEARNING_PREFERENCES_KEY) listener();
  };
  window.addEventListener(PREFERENCES_CHANGED, listener);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(PREFERENCES_CHANGED, listener);
    window.removeEventListener("storage", onStorage);
  };
}
