import { localizedLanguageName } from "../shared/lib/language-catalog.ts";
import type { SettingsDiffChange } from "./command-ai-types.ts";

export type FormattedDiffKind = "changed" | "added" | "removed";

export interface FormattedSettingsDiffRow {
  key: string;
  rawPath: string;
  section?: string;
  label: string;
  kind: FormattedDiffKind;
  before?: string;
  after?: string;
}

type TranslateFn = (key: string) => string;

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function valuesEqual(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== typeof b || a === null || b === null) return false;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, idx) => valuesEqual(item, b[idx]));
  }
  if (isPlainObject(a) && isPlainObject(b)) {
    const aKeys = Object.keys(a);
    const bKeys = Object.keys(b);
    return aKeys.length === bKeys.length && aKeys.every((key) => valuesEqual(a[key], b[key]));
  }
  return false;
}

function isPrimitiveArray(value: unknown): value is Array<string | number | boolean | null> {
  return Array.isArray(value) && value.every((item) => item === null || typeof item !== "object");
}

interface RawExpandedChange {
  rawPath: string;
  kind: FormattedDiffKind;
  before: unknown;
  after: unknown;
}

function expandChange(
  path: string,
  before: unknown,
  after: unknown,
  out: RawExpandedChange[],
): void {
  if (valuesEqual(before, after)) return;

  if (isPlainObject(before) && isPlainObject(after)) {
    const keys = new Set([...Object.keys(before), ...Object.keys(after)]);
    for (const key of keys) {
      const childPath = path ? `${path}.${key}` : key;
      expandChange(childPath, before[key], after[key], out);
    }
    return;
  }

  if (Array.isArray(before) && Array.isArray(after)) {
    if (isPrimitiveArray(before) && isPrimitiveArray(after)) {
      out.push({ rawPath: path, kind: "changed", before, after });
      return;
    }

    const maxLen = Math.max(before.length, after.length);
    for (let i = 0; i < maxLen; i += 1) {
      const itemPath = `${path}[${i}]`;
      if (i >= before.length) {
        out.push({ rawPath: itemPath, kind: "added", before: undefined, after: after[i] });
      } else if (i >= after.length) {
        out.push({ rawPath: itemPath, kind: "removed", before: before[i], after: undefined });
      } else if (isPlainObject(before[i]) && isPlainObject(after[i])) {
        expandChange(itemPath, before[i], after[i], out);
      } else if (!valuesEqual(before[i], after[i])) {
        out.push({ rawPath: itemPath, kind: "changed", before: before[i], after: after[i] });
      }
    }
    return;
  }

  if (before === undefined || before === null) {
    out.push({ rawPath: path, kind: "added", before, after });
    return;
  }
  if (after === undefined || after === null) {
    out.push({ rawPath: path, kind: "removed", before, after });
    return;
  }
  out.push({ rawPath: path, kind: "changed", before, after });
}

const PATH_LABEL_KEYS: Record<string, string> = {
  "translation.mode": "globalSearch.ai.diffLabels.translationMode",
  "translation.speaker_targets": "globalSearch.ai.diffLabels.speakerTranslationTarget",
  "translation.speaker_targets.target_language": "globalSearch.ai.diffLabels.speakerTargetLanguage",
  "translation.speaker_targets.model": "globalSearch.ai.diffLabels.speakerTranslationModel",
  "translation.speaker_targets.thinking_enabled": "globalSearch.ai.diffLabels.speakerTranslationThinking",
  "translation.microphone_targets": "globalSearch.ai.diffLabels.microphoneTranslationTarget",
  "translation.microphone_targets.target_language": "globalSearch.ai.diffLabels.microphoneTargetLanguage",
  "translation.microphone_targets.model": "globalSearch.ai.diffLabels.microphoneTranslationModel",
  "translation.microphone_targets.thinking_enabled": "globalSearch.ai.diffLabels.microphoneTranslationThinking",
  "asr.backend": "globalSearch.ai.diffLabels.asrBackend",
  "asr.speaker_languages": "globalSearch.ai.diffLabels.speakerRecognitionLanguages",
  "asr.microphone_languages": "globalSearch.ai.diffLabels.microphoneRecognitionLanguages",
  "osc.enabled": "globalSearch.ai.diffLabels.oscEnabled",
  "osc.translation_strategy": "globalSearch.ai.diffLabels.oscTranslationStrategy",
  "osc.overflow_policy": "globalSearch.ai.diffLabels.oscOverflowPolicy",
  "unitext.enabled": "globalSearch.ai.diffLabels.unitextEnabled",
  "vrchat_chatbox.enabled": "globalSearch.ai.diffLabels.chatboxEnabled",
  "vrchat_chatbox.format": "globalSearch.ai.diffLabels.chatboxFormat",
  "vr_overlay.enabled": "globalSearch.ai.diffLabels.vrOverlayEnabled",
  "vr_overlay.backend": "globalSearch.ai.diffLabels.vrOverlayBackend",
  "vr_overlay.translation_display": "globalSearch.ai.diffLabels.vrOverlayTranslationDisplay",
  "vr_overlay.headset.visible": "globalSearch.ai.diffLabels.vrOverlayHeadsetVisible",
  "vr_overlay.wrist.visible": "globalSearch.ai.diffLabels.vrOverlayWristVisible",
  "conversation_titles.auto_generate": "globalSearch.ai.diffLabels.autoTitle",
  "conversation_titles.auto_generate_summary": "globalSearch.ai.diffLabels.autoSummary",
  "conversation_titles.output_language": "globalSearch.ai.diffLabels.titleOutputLanguage",
  "ocr.targets": "globalSearch.ai.diffLabels.ocrTarget",
  "ocr.targets.target_language": "globalSearch.ai.diffLabels.ocrTargetLanguage",
  "vad.silence_seconds": "globalSearch.ai.diffLabels.vadSilenceSeconds",
  "model_defaults.text.model": "globalSearch.ai.diffLabels.defaultTextModel",
  "model_defaults.translation.model": "globalSearch.ai.diffLabels.defaultTranslationModel",
  "model_defaults.vision.model": "globalSearch.ai.diffLabels.defaultVisionModel",
  "features.learning": "globalSearch.ai.diffLabels.featureLearning",
  "features.automation": "globalSearch.ai.diffLabels.featureAutomation",
  "features.glossary": "globalSearch.ai.diffLabels.featureGlossary",
  "features.ocr": "globalSearch.ai.diffLabels.featureOcr",
  "features.visual_question_answering": "globalSearch.ai.diffLabels.featureVision",
  "features.vr_overlay": "globalSearch.ai.diffLabels.featureVrOverlay",
  "features.unitext": "globalSearch.ai.diffLabels.featureUnitext",
  "features.anki": "globalSearch.ai.diffLabels.featureAnki",
  "features.vrcx": "globalSearch.ai.diffLabels.featureVrcx",
  "ruby.enabled": "globalSearch.ai.diffLabels.rubyEnabled",
  "ruby.font_scale": "globalSearch.ai.diffLabels.rubyFontScale",
  "ruby.languages.ja.script": "globalSearch.ai.diffLabels.rubyJaScript",
  "ruby.surfaces.desktop": "globalSearch.ai.diffLabels.rubySurfaceDesktop",
  "ruby.surfaces.compact": "globalSearch.ai.diffLabels.rubySurfaceCompact",
  "ruby.surfaces.vr_headset": "globalSearch.ai.diffLabels.rubySurfaceVrHeadset",
  "ruby.surfaces.vr_panel": "globalSearch.ai.diffLabels.rubySurfaceVrPanel",
  "ruby.surfaces.anki_export": "globalSearch.ai.diffLabels.rubyAnkiExport",
};

const SECTION_CATEGORY_KEYS: Record<string, string> = {
  audio: "settings.categories.audio",
  vad: "settings.categories.audio",
  asr: "settings.categories.recognition",
  translation: "settings.categories.translation",
  local_translation: "settings.categories.translation",
  glossary: "settings.categories.glossary",
  osc: "settings.categories.connections",
  unitext: "settings.categories.connections",
  vrchat_chatbox: "settings.categories.connections",
  vrcx: "settings.categories.connections",
  vr_overlay: "settings.categories.vrOverlay",
  ocr: "settings.categories.vision",
  vision: "settings.categories.vision",
  learning_ai: "settings.categories.learning",
  dictionary: "settings.categories.learning",
  anki: "settings.categories.learning",
  model_defaults: "settings.categories.api",
  conversation_titles: "settings.categories.system",
  features: "settings.categories.system",
  ruby: "settings.categories.system",
};

function translateOrUndefined(t: TranslateFn, key: string): string | undefined {
  const result = t(key);
  return result && result !== key ? result : undefined;
}

function humanizeSegment(segment: string): string {
  return segment
    .replace(/\[(\d+)\]/g, (_, n: string) => ` #${Number(n) + 1}`)
    .replace(/_/g, " ")
    .trim();
}

function normalizePathWithoutIndices(rawPath: string): { normalized: string; firstIndex: number | null } {
  let firstIndex: number | null = null;
  const normalized = rawPath.replace(/\[(\d+)\]/g, (_, idx: string) => {
    if (firstIndex === null) firstIndex = Number(idx);
    return "";
  });
  return { normalized, firstIndex };
}

function formatLabel(rawPath: string, t: TranslateFn): { section?: string; label: string } {
  const { normalized, firstIndex } = normalizePathWithoutIndices(rawPath);
  const exactKey = PATH_LABEL_KEYS[normalized];
  if (exactKey) {
    const translated = translateOrUndefined(t, exactKey);
    if (translated) {
      const label = firstIndex !== null && firstIndex > 0
        ? `${translated} #${firstIndex + 1}`
        : translated;
      return { label };
    }
  }

  const segments = rawPath.split(".").filter(Boolean);
  const top = segments[0] ?? "";
  const sectionKey = SECTION_CATEGORY_KEYS[top];
  const section = sectionKey ? translateOrUndefined(t, sectionKey) : undefined;
  const rest = (section && segments.length > 1 ? segments.slice(1) : segments)
    .map(humanizeSegment)
    .join(" · ");
  return {
    section,
    label: rest || rawPath,
  };
}

function isLanguagePath(normalizedPath: string): boolean {
  return (
    normalizedPath.endsWith("target_language")
    || normalizedPath.endsWith("source_language")
    || normalizedPath.endsWith("output_language")
    || normalizedPath.endsWith("recognition_language")
    || normalizedPath.endsWith("_languages")
    || normalizedPath.endsWith(".language")
  );
}

function formatLanguageCode(code: string, locale: string, t: TranslateFn): string {
  const trimmed = code.trim();
  if (!trimmed) return translateOrUndefined(t, "globalSearch.ai.diffValues.notSet") ?? "—";
  if (trimmed === "auto") {
    return translateOrUndefined(t, "globalSearch.ai.diffValues.auto") ?? "Auto";
  }
  if (trimmed === "same" || trimmed === "original") {
    return translateOrUndefined(t, "globalSearch.ai.diffValues.followSource") ?? trimmed;
  }
  return localizedLanguageName(trimmed, locale);
}

function formatEnumValue(normalizedPath: string, value: string, t: TranslateFn): string | undefined {
  if (normalizedPath === "translation.mode") {
    return translateOrUndefined(t, `settings.translation.modes.${value}`);
  }
  if (normalizedPath === "osc.translation_strategy") {
    return translateOrUndefined(t, `globalSearch.ai.diffValues.oscStrategy.${value}`);
  }
  if (normalizedPath === "osc.overflow_policy") {
    return translateOrUndefined(t, `globalSearch.ai.diffValues.overflowPolicy.${value}`);
  }
  if (normalizedPath === "vrchat_chatbox.format") {
    return translateOrUndefined(t, `globalSearch.ai.diffValues.chatboxFormat.${value}`);
  }
  if (normalizedPath === "vr_overlay.translation_display") {
    return translateOrUndefined(t, `globalSearch.ai.diffValues.overlayDisplay.${value}`);
  }
  if (normalizedPath === "ruby.languages.ja.script") {
    return translateOrUndefined(t, `settings.ruby.scripts.${value}`);
  }
  if (normalizedPath === "ruby.surfaces.anki_export") {
    return translateOrUndefined(t, `settings.ruby.ankiModes.${value}`);
  }
  return undefined;
}

function summarizeObjectItem(
  obj: Record<string, unknown>,
  locale: string,
  t: TranslateFn,
): string {
  if (typeof obj.target_language === "string" && obj.target_language.trim()) {
    const lang = formatLanguageCode(obj.target_language, locale, t);
    const model = typeof obj.model === "string" && obj.model.trim() ? obj.model.trim() : null;
    return model ? `${lang} (${model})` : lang;
  }
  if (typeof obj.name === "string" && obj.name.trim()) {
    return obj.name.trim();
  }
  const entries = Object.entries(obj)
    .filter(([, val]) => val !== null && val !== undefined && typeof val !== "object")
    .slice(0, 3)
    .map(([key, val]) => `${humanizeSegment(key)}: ${String(val)}`);
  if (entries.length > 0) return entries.join(", ");
  try {
    const encoded = JSON.stringify(obj);
    return encoded.length > 80 ? `${encoded.slice(0, 77)}…` : encoded;
  } catch {
    return String(obj);
  }
}

function formatValue(
  rawPath: string,
  value: unknown,
  locale: string,
  t: TranslateFn,
): string {
  const { normalized } = normalizePathWithoutIndices(rawPath);
  if (value === null || value === undefined || value === "") {
    return translateOrUndefined(t, "globalSearch.ai.diffValues.notSet") ?? "—";
  }
  if (typeof value === "boolean") {
    return translateOrUndefined(t, value ? "globalSearch.ai.diffValues.on" : "globalSearch.ai.diffValues.off")
      ?? (value ? "On" : "Off");
  }
  if (typeof value === "number") {
    if (normalized.endsWith("_ms")) return `${value} ms`;
    if (normalized.endsWith("_seconds")) return `${value} s`;
    if (normalized.endsWith("_dbfs")) return `${value} dBFS`;
    if (normalized.endsWith("_m")) return `${value} m`;
    if (normalized.endsWith("_deg")) return `${value}°`;
    return String(value);
  }
  if (typeof value === "string") {
    const enumLabel = formatEnumValue(normalized, value, t);
    if (enumLabel) return enumLabel;
    if (isLanguagePath(normalized)) return formatLanguageCode(value, locale, t);
    return value;
  }
  if (Array.isArray(value)) {
    if (value.length === 0) {
      return translateOrUndefined(t, "globalSearch.ai.diffValues.notSet") ?? "—";
    }
    const separator = locale.startsWith("zh") || locale.startsWith("ja") ? "、" : ", ";
    return value
      .map((item) => {
        if (typeof item === "string" && isLanguagePath(normalized)) {
          return formatLanguageCode(item, locale, t);
        }
        if (isPlainObject(item)) return summarizeObjectItem(item, locale, t);
        return String(item);
      })
      .join(separator);
  }
  if (isPlainObject(value)) {
    return summarizeObjectItem(value, locale, t);
  }
  return String(value);
}

export function formatSettingsDiffChanges(
  changes: readonly SettingsDiffChange[],
  locale: string,
  t: TranslateFn,
): FormattedSettingsDiffRow[] {
  const expanded: RawExpandedChange[] = [];
  for (const change of changes) {
    expandChange(change.path, change.before, change.after, expanded);
  }

  return expanded.map((item, idx) => {
    const { section, label } = formatLabel(item.rawPath, t);
    return {
      key: `${item.rawPath}:${idx}`,
      rawPath: item.rawPath,
      section,
      label,
      kind: item.kind,
      before: item.kind === "added" ? undefined : formatValue(item.rawPath, item.before, locale, t),
      after: item.kind === "removed" ? undefined : formatValue(item.rawPath, item.after, locale, t),
    };
  });
}
