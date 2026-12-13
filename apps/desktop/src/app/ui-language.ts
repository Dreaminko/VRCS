import { isTauri } from "@tauri-apps/api/core";

export type UiLocale = string;
export type UiLanguagePreference = "system" | UiLocale;

const UI_LANGUAGE_KEY = "uiLanguage";
const WEB_STORAGE_KEY = "vrcs.ui-language";
const DEFAULT_CONTENT_LOCALES: Readonly<Record<string, string>> = {
  en: "en-US",
  ja: "ja-JP",
  ko: "ko-KR",
  zh: "zh-CN",
};

const canonicalContentTags = new Map<string, string | undefined>();

export function contentLanguageTag(language: string | null | undefined): string | undefined {
  const normalized = language?.trim().replaceAll("_", "-");
  if (!normalized || normalized.toLowerCase() === "auto") return undefined;

  const defaultLocale = DEFAULT_CONTENT_LOCALES[normalized.toLowerCase()];
  if (defaultLocale) return defaultLocale;

  if (canonicalContentTags.has(normalized)) return canonicalContentTags.get(normalized);
  let canonical: string | undefined;
  try {
    canonical = Intl.getCanonicalLocales(normalized)[0];
  } catch {
    canonical = undefined;
  }
  if (canonicalContentTags.size >= 256) canonicalContentTags.clear();
  canonicalContentTags.set(normalized, canonical);
  return canonical;
}

export function isUiLanguagePreference(
  value: unknown,
  supportedLocales: readonly string[],
): value is UiLanguagePreference {
  return value === "system"
    || (typeof value === "string" && supportedLocales.includes(value));
}

function chineseScriptVariant(locale: string): "hant" | "hans" | null {
  const parts = locale.trim().replaceAll("_", "-").toLowerCase().split("-").filter(Boolean);
  if (parts[0] !== "zh" && parts[0] !== "cmn") return null;
  for (const tag of parts.slice(1)) {
    if (tag === "hant" || tag === "tw" || tag === "hk" || tag === "mo") return "hant";
    if (tag === "hans" || tag === "cn" || tag === "sg") return "hans";
  }
  return null;
}

export function resolveUiLocale(
  preference: UiLanguagePreference,
  supportedLocales: readonly string[],
  systemLanguages: readonly string[] = typeof navigator === "undefined" ? [] : navigator.languages,
  fallbackLocale = "en-US",
): UiLocale {
  if (preference !== "system" && supportedLocales.includes(preference)) return preference;

  const normalizedLocales = supportedLocales.map((locale) => {
    const normalized = locale.trim().replaceAll("_", "-").toLowerCase();
    return {
      locale,
      normalized,
      language: normalized.split("-")[0],
      zhVariant: chineseScriptVariant(locale),
    };
  });
  for (const language of systemLanguages) {
    const normalized = language.trim().replaceAll("_", "-").toLowerCase();
    const exact = normalizedLocales.find((candidate) => candidate.normalized === normalized);
    if (exact) return exact.locale;
    const zhVariant = chineseScriptVariant(language);
    if (zhVariant) {
      const sameVariant = normalizedLocales.find((candidate) => candidate.zhVariant === zhVariant);
      if (sameVariant) return sameVariant.locale;
    }
    const languageCode = normalized.split("-")[0];
    const sameLanguage = normalizedLocales.find(
      (candidate) => candidate.language === languageCode,
    );
    if (sameLanguage) return sameLanguage.locale;
  }
  return supportedLocales.includes(fallbackLocale)
    ? fallbackLocale
    : supportedLocales[0] ?? fallbackLocale;
}

export async function loadUiLanguagePreference(
  supportedLocales: readonly string[],
): Promise<UiLanguagePreference> {
  if (!isTauri()) {
    const stored = globalThis.localStorage?.getItem(WEB_STORAGE_KEY);
    return isUiLanguagePreference(stored, supportedLocales) ? stored : "system";
  }

  const { load } = await import("@tauri-apps/plugin-store");
  const store = await load("preferences.json", { autoSave: false });
  const stored = await store.get(UI_LANGUAGE_KEY);
  return isUiLanguagePreference(stored, supportedLocales) ? stored : "system";
}

export async function saveUiLanguagePreference(
  preference: UiLanguagePreference,
): Promise<void> {
  if (!isTauri()) {
    globalThis.localStorage?.setItem(WEB_STORAGE_KEY, preference);
    return;
  }

  const { load } = await import("@tauri-apps/plugin-store");
  const store = await load("preferences.json", { autoSave: false });
  await store.set(UI_LANGUAGE_KEY, preference);
  await store.save();
}
