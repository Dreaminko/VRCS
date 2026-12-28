import type { FeatureKey, FeatureSettings } from "./types";

export type FeaturePresetId = "translation_only" | "full";
export type FeaturePresetMode = FeaturePresetId | "custom";

export const FEATURE_KEYS: readonly FeatureKey[] = [
  "glossary",
  "learning",
  "automation",
  "anki",
  "ocr",
  "visual_question_answering",
  "vr_overlay",
  "osc_inbound",
  "unitext",
  "external_api",
  "mcp",
  "lan_server",
  "lan_display",
  "vrcx",
];

export const FEATURE_PRESET_MODES: readonly FeaturePresetMode[] = [
  "translation_only",
  "full",
  "custom",
];

type TranslationOnlyManagedKey = Exclude<FeatureKey, "vr_overlay">;

const TRANSLATION_ONLY_VALUES: Record<TranslationOnlyManagedKey, boolean> = {
  glossary: true,
  learning: false,
  automation: false,
  anki: false,
  vrcx: false,
  ocr: false,
  visual_question_answering: false,
  osc_inbound: true,
  unitext: true,
  external_api: false,
  mcp: false,
  lan_server: false,
  lan_display: false,
};

const TRANSLATION_ONLY_KEYS = Object.keys(TRANSLATION_ONLY_VALUES) as TranslationOnlyManagedKey[];

const FULL_FEATURE_VALUES: FeatureSettings = {
  glossary: true,
  learning: true,
  automation: true,
  anki: true,
  vrcx: true,
  ocr: true,
  visual_question_answering: true,
  vr_overlay: true,
  osc_inbound: true,
  unitext: true,
  external_api: true,
  mcp: true,
  lan_server: true,
  lan_display: true,
};

export function applyFeaturePreset(
  features: FeatureSettings,
  preset: FeaturePresetId,
): FeatureSettings {
  if (preset === "full") {
    return { ...FULL_FEATURE_VALUES };
  }
  return {
    ...features,
    ...TRANSLATION_ONLY_VALUES,
    vr_overlay: features.vr_overlay,
  };
}

export function matchFeaturePreset(features: FeatureSettings): FeaturePresetId | null {
  if (FEATURE_KEYS.every((key) => features[key] === FULL_FEATURE_VALUES[key])) {
    return "full";
  }
  if (TRANSLATION_ONLY_KEYS.every((key) => features[key] === TRANSLATION_ONLY_VALUES[key])) {
    return "translation_only";
  }
  return null;
}

export function areFeatureSettingsEqual(a: FeatureSettings, b: FeatureSettings): boolean {
  return FEATURE_KEYS.every((key) => a[key] === b[key]);
}
