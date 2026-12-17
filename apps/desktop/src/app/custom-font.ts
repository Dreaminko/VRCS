import { invoke, isTauri } from "@tauri-apps/api/core";
import { INTERFACE_LAYOUT_CHANGE_EVENT } from "./interface-scale.ts";

export type CustomFontPreference =
  | { mode: "default" }
  | { mode: "system"; family: string; displayName?: string };

export interface SystemFontInfo {
  family: string;
  displayName: string;
}

export const CUSTOM_FONT_STORAGE_KEY = "vrcs.customFont";
export const DEFAULT_CUSTOM_FONT: CustomFontPreference = { mode: "default" };

const listeners = new Set<() => void>();
let initializedCount = 0;
let storageListening = false;
let storageFailed = false;
let fallbackPreference: CustomFontPreference = DEFAULT_CUSTOM_FONT;
let cachedRaw: string | null = null;
let cachedSnapshot: CustomFontPreference = DEFAULT_CUSTOM_FONT;

export function sanitizeFontFamilyName(value: string): string {
  return value
    .replace(/[\u0000-\u001f\u007f]/g, "")
    .trim()
    .slice(0, 128)
    .trim();
}

export function formatCssFontFamily(family: string): string | null {
  const sanitized = sanitizeFontFamilyName(family);
  if (!sanitized) return null;
  const escaped = sanitized.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
  return `"${escaped}"`;
}

export function normalizeCustomFontPreference(value: unknown): CustomFontPreference {
  if (!value || typeof value !== "object") return DEFAULT_CUSTOM_FONT;
  const candidate = value as Record<string, unknown>;
  if (candidate.mode === "system" && typeof candidate.family === "string") {
    const family = sanitizeFontFamilyName(candidate.family);
    if (!family) return DEFAULT_CUSTOM_FONT;
    const displayName = typeof candidate.displayName === "string"
      ? sanitizeFontFamilyName(candidate.displayName)
      : "";
    return displayName && displayName !== family
      ? { mode: "system", family, displayName }
      : { mode: "system", family };
  }
  return DEFAULT_CUSTOM_FONT;
}

export function readCustomFontPreference(): CustomFontPreference {
  try {
    const raw = window.localStorage.getItem(CUSTOM_FONT_STORAGE_KEY);
    if (!raw) {
      cachedRaw = null;
      cachedSnapshot = DEFAULT_CUSTOM_FONT;
      return DEFAULT_CUSTOM_FONT;
    }
    if (raw === cachedRaw) return cachedSnapshot;
    const normalized = normalizeCustomFontPreference(JSON.parse(raw));
    cachedRaw = raw;
    cachedSnapshot = normalized;
    return normalized;
  } catch {
    return DEFAULT_CUSTOM_FONT;
  }
}

export function writeCustomFontPreference(preference: CustomFontPreference): void {
  const normalized = normalizeCustomFontPreference(preference);
  try {
    if (normalized.mode === "default") {
      window.localStorage.removeItem(CUSTOM_FONT_STORAGE_KEY);
      cachedRaw = null;
      cachedSnapshot = DEFAULT_CUSTOM_FONT;
    } else {
      const serialized = JSON.stringify(normalized);
      window.localStorage.setItem(CUSTOM_FONT_STORAGE_KEY, serialized);
      cachedRaw = serialized;
      cachedSnapshot = normalized;
    }
    storageFailed = false;
  } catch {
    storageFailed = true;
    cachedRaw = null;
    cachedSnapshot = normalized;
  }
}

export function currentCustomFontPreference(): CustomFontPreference {
  if (storageFailed) return fallbackPreference;
  try {
    const raw = window.localStorage.getItem(CUSTOM_FONT_STORAGE_KEY);
    if (!raw) {
      cachedRaw = null;
      cachedSnapshot = DEFAULT_CUSTOM_FONT;
      return DEFAULT_CUSTOM_FONT;
    }
    if (raw === cachedRaw) return cachedSnapshot;
    const normalized = normalizeCustomFontPreference(JSON.parse(raw));
    cachedRaw = raw;
    cachedSnapshot = normalized;
    return normalized;
  } catch {
    return fallbackPreference;
  }
}

function notifyListeners(): void {
  for (const listener of listeners) listener();
}

function dispatchLayoutChange(): void {
  if (typeof window !== "undefined" && typeof Event === "function") {
    window.dispatchEvent(new Event(INTERFACE_LAYOUT_CHANGE_EVENT));
  }
}

export function applyCustomFontToDocument(preference: CustomFontPreference): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  if (preference.mode === "system") {
    const cssFamily = formatCssFontFamily(preference.family);
    if (cssFamily) {
      root.style.setProperty("--font-ui-custom", cssFamily);
      root.setAttribute("data-custom-font", "true");
      dispatchLayoutChange();
      return;
    }
  }
  root.style.removeProperty("--font-ui-custom");
  root.removeAttribute("data-custom-font");
  dispatchLayoutChange();
}

function handleStorageChange(event: StorageEvent): void {
  if (event.key !== null && event.key !== CUSTOM_FONT_STORAGE_KEY) return;
  storageFailed = false;
  const next = readCustomFontPreference();
  fallbackPreference = next;
  applyCustomFontToDocument(next);
  notifyListeners();
}

function syncStorageListener(): void {
  if (typeof window === "undefined") return;
  const shouldListen = listeners.size > 0 || initializedCount > 0;
  if (shouldListen && !storageListening) {
    window.addEventListener("storage", handleStorageChange);
    storageListening = true;
  } else if (!shouldListen && storageListening) {
    window.removeEventListener("storage", handleStorageChange);
    storageListening = false;
  }
}

export function subscribeCustomFontPreference(listener: () => void): () => void {
  listeners.add(listener);
  syncStorageListener();
  return () => {
    listeners.delete(listener);
    syncStorageListener();
  };
}

export function initializeCustomFont(): () => void {
  const initial = readCustomFontPreference();
  fallbackPreference = initial;
  applyCustomFontToDocument(initial);
  if (isTauri()) {
    if (initial.mode === "system") {
      void invoke("set_custom_font", { mode: "system", family: initial.family }).catch(() => undefined);
    } else {
      void invoke("set_custom_font", { mode: "default", family: null }).catch(() => undefined);
    }
  }
  initializedCount += 1;
  syncStorageListener();
  return () => {
    initializedCount = Math.max(0, initializedCount - 1);
    syncStorageListener();
  };
}

const systemFontCache = new Map<string, SystemFontInfo[]>();
const systemFontInFlight = new Map<string, Promise<SystemFontInfo[]>>();

export function getCachedSystemFonts(locale?: string): SystemFontInfo[] | null {
  const key = locale?.trim() || "";
  return systemFontCache.get(key) ?? null;
}

export async function listSystemFonts(locale?: string): Promise<SystemFontInfo[]> {
  if (!isTauri()) return [];
  const key = locale?.trim() || "";
  const cached = systemFontCache.get(key);
  if (cached) return cached;
  const pending = systemFontInFlight.get(key);
  if (pending) return pending;

  const request = invoke<SystemFontInfo[]>("list_system_fonts", {
    locale: key || null,
  })
    .then((fonts) => {
      systemFontCache.set(key, fonts);
      return fonts;
    })
    .finally(() => {
      systemFontInFlight.delete(key);
    });

  systemFontInFlight.set(key, request);
  return request;
}

export async function selectDefaultFont(): Promise<void> {
  writeCustomFontPreference(DEFAULT_CUSTOM_FONT);
  fallbackPreference = DEFAULT_CUSTOM_FONT;
  applyCustomFontToDocument(DEFAULT_CUSTOM_FONT);
  notifyListeners();
  if (isTauri()) {
    await invoke("set_custom_font", { mode: "default", family: null });
  }
}

export async function selectSystemFont(family: string, displayName?: string): Promise<void> {
  const cleaned = sanitizeFontFamilyName(family);
  if (!cleaned) {
    await selectDefaultFont();
    return;
  }
  const cleanedDisplay = displayName ? sanitizeFontFamilyName(displayName) : "";
  const pref: CustomFontPreference = cleanedDisplay && cleanedDisplay !== cleaned
    ? { mode: "system", family: cleaned, displayName: cleanedDisplay }
    : { mode: "system", family: cleaned };
  writeCustomFontPreference(pref);
  fallbackPreference = pref;
  applyCustomFontToDocument(pref);
  notifyListeners();
  if (isTauri()) {
    await invoke("set_custom_font", { mode: "system", family: cleaned });
  }
}
