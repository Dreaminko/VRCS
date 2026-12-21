import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";

const RECENT_STORAGE_KEY = "vrcs.global-search.recent.v1";
const MAX_RECENT_ITEMS = 6;

export type RecentSearchItem =
  | {
      key: string;
      kind: "conversation";
      conversationId: string;
      title: string;
    }
  | {
      key: string;
      kind: "subtitle";
      conversationId: string;
      subtitleId: number;
      title: string;
      subtitle?: string;
    }
  | {
      key: string;
      kind: "learning";
      learningId: number;
      title: string;
    }
  | {
      key: string;
      kind: "setting";
      category: SettingsCategory;
      apiTab?: ApiSettingsTab;
      titleKey: string;
      pathKeys: string[];
      detail?: boolean;
    };

function isValidRecentItem(value: unknown): value is RecentSearchItem {
  if (!value || typeof value !== "object") return false;
  const item = value as Record<string, unknown>;
  if (typeof item.key !== "string" || !item.key) return false;
  switch (item.kind) {
    case "conversation":
      return typeof item.conversationId === "string" && typeof item.title === "string";
    case "subtitle":
      return (
        typeof item.conversationId === "string"
        && typeof item.subtitleId === "number"
        && typeof item.title === "string"
      );
    case "learning":
      return typeof item.learningId === "number" && typeof item.title === "string";
    case "setting":
      return (
        typeof item.category === "string"
        && typeof item.titleKey === "string"
        && Array.isArray(item.pathKeys)
      );
    default:
      return false;
  }
}

export function loadRecentSearchItems(): RecentSearchItem[] {
  try {
    const raw = window.localStorage.getItem(RECENT_STORAGE_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(isValidRecentItem).slice(0, MAX_RECENT_ITEMS);
  } catch {
    return [];
  }
}

export function recordRecentSearchItem(
  items: readonly RecentSearchItem[],
  next: RecentSearchItem,
): RecentSearchItem[] {
  const updated = [next, ...items.filter((entry) => entry.key !== next.key)].slice(0, MAX_RECENT_ITEMS);
  try {
    window.localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(updated));
  } catch {
    // Ignore storage write errors in restricted webviews.
  }
  return updated;
}

export function clearRecentSearchItems(): RecentSearchItem[] {
  try {
    window.localStorage.removeItem(RECENT_STORAGE_KEY);
  } catch {
    // Ignore storage errors.
  }
  return [];
}

export function restoreRecentSearchItems(
  current: readonly RecentSearchItem[],
  restored: readonly RecentSearchItem[],
): RecentSearchItem[] {
  const seen = new Set<string>();
  const merged: RecentSearchItem[] = [];
  for (const entry of [...current, ...restored]) {
    if (seen.has(entry.key)) continue;
    seen.add(entry.key);
    merged.push(entry);
    if (merged.length >= MAX_RECENT_ITEMS) break;
  }
  try {
    window.localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(merged));
  } catch {
    // Ignore storage write errors in restricted webviews.
  }
  return merged;
}
