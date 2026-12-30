import type { JaRubyScript } from "../shared/protocol/ruby.ts";
import type {
  LanDisplayMode,
  LanDisplayPrefs,
  LanFontScale,
  LanLocale,
  LanTheme,
} from "./types.ts";

export const STORAGE_KEY = "vrcs.lanDisplay.prefs.v1";
export const COMPACT_FONT_MIN = 14;
export const COMPACT_FONT_MAX = 64;
export const COMPACT_FONT_DEFAULT = 26;

const SUPPORTED_LOCALES: readonly LanLocale[] = ["zh-CN", "zh-Hant", "ja-JP", "en-US"];
const SUPPORTED_THEMES: readonly LanTheme[] = ["dark", "oled", "light"];
const SUPPORTED_SCALES: readonly LanFontScale[] = ["sm", "md", "lg", "xl"];
const SUPPORTED_DISPLAY_MODES: readonly LanDisplayMode[] = [
  "translation_first",
  "translation_only",
  "original_first",
];
const SUPPORTED_RUBY_SCRIPTS: readonly JaRubyScript[] = [
  "hiragana",
  "katakana",
  "romaji_hepburn",
];

export function detectDefaultLocale(navLanguage?: string): LanLocale {
  const nav = (navLanguage ?? (typeof navigator !== "undefined" ? navigator.language : "") ?? "zh-CN").toLowerCase();
  if (nav.startsWith("ja")) return "ja-JP";
  if (nav.includes("hant") || nav.includes("tw") || nav.includes("hk") || nav.includes("mo")) {
    return "zh-Hant";
  }
  if (nav.startsWith("zh")) return "zh-CN";
  return "en-US";
}

export function normalizeCompactFontSize(size: unknown): number {
  const n = Number(size);
  if (!Number.isFinite(n)) return COMPACT_FONT_DEFAULT;
  return Math.max(COMPACT_FONT_MIN, Math.min(COMPACT_FONT_MAX, Math.round(n)));
}

export function defaultPrefs(navLanguage?: string): LanDisplayPrefs {
  return {
    locale: detectDefaultLocale(navLanguage),
    theme: "dark",
    scale: "md",
    displayMode: "translation_first",
    showPartials: true,
    rubyEnabled: null,
    rubyScript: null,
    targetFilter: "all",
    showSpeaker: true,
    showMic: true,
    showChatbox: true,
    compactFontSize: COMPACT_FONT_DEFAULT,
    compactScrollMode: "fit",
  };
}

export function parsePrefsJson(raw: string | null | undefined, navLanguage?: string): LanDisplayPrefs {
  const fallback = defaultPrefs(navLanguage);
  if (!raw) return fallback;
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    return {
      locale: SUPPORTED_LOCALES.includes(parsed.locale as LanLocale)
        ? (parsed.locale as LanLocale)
        : fallback.locale,
      theme: SUPPORTED_THEMES.includes(parsed.theme as LanTheme)
        ? (parsed.theme as LanTheme)
        : fallback.theme,
      scale: SUPPORTED_SCALES.includes(parsed.scale as LanFontScale)
        ? (parsed.scale as LanFontScale)
        : fallback.scale,
      displayMode: SUPPORTED_DISPLAY_MODES.includes(parsed.displayMode as LanDisplayMode)
        ? (parsed.displayMode as LanDisplayMode)
        : fallback.displayMode,
      showPartials: parsed.showPartials !== false,
      rubyEnabled: typeof parsed.rubyEnabled === "boolean" ? parsed.rubyEnabled : null,
      rubyScript: SUPPORTED_RUBY_SCRIPTS.includes(parsed.rubyScript as JaRubyScript)
        ? (parsed.rubyScript as JaRubyScript)
        : null,
      targetFilter: typeof parsed.targetFilter === "string" ? parsed.targetFilter : "all",
      showSpeaker: parsed.showSpeaker !== false,
      showMic: parsed.showMic !== false,
      showChatbox: parsed.showChatbox !== false,
      compactFontSize: normalizeCompactFontSize(parsed.compactFontSize),
      compactScrollMode: parsed.compactScrollMode === "scroll" ? "scroll" : "fit",
    };
  } catch {
    return fallback;
  }
}

export function loadPrefs(): LanDisplayPrefs {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(STORAGE_KEY) : null;
    return parsePrefsJson(raw);
  } catch {
    return defaultPrefs();
  }
}

export function savePrefs(prefs: LanDisplayPrefs): void {
  try {
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
    }
  } catch {
    // Ignore storage quota or private-mode errors
  }
}
