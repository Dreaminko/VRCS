import { visibleSettingsCategories } from "../settings/feature-availability.ts";
import type { FeatureSettings } from "../settings/types.ts";
import { API_SETTINGS_TARGETS, GLOSSARY_SETTINGS_TARGETS, LEARNING_SETTINGS_TARGETS } from "./settings-catalog/api-learning.ts";
import { CATEGORY_SETTINGS_TARGETS } from "./settings-catalog/categories.ts";
import { AUDIO_SETTINGS_TARGETS, RECOGNITION_SETTINGS_TARGETS, TRANSLATION_SETTINGS_TARGETS, VISION_OCR_SETTINGS_TARGETS, VR_OVERLAY_SETTINGS_TARGETS } from "./settings-catalog/media-vision.ts";
import { CONNECTIONS_SETTINGS_TARGETS, SYSTEM_SETTINGS_TARGETS } from "./settings-catalog/system-connections.ts";
import type { QuickActionItem, SettingsSearchTarget } from "./types.ts";

export const SETTINGS_TARGETS: SettingsSearchTarget[] = [
  ...CATEGORY_SETTINGS_TARGETS,
  ...VISION_OCR_SETTINGS_TARGETS,
  ...API_SETTINGS_TARGETS,
  ...SYSTEM_SETTINGS_TARGETS,
  ...AUDIO_SETTINGS_TARGETS,
  ...RECOGNITION_SETTINGS_TARGETS,
  ...TRANSLATION_SETTINGS_TARGETS,
  ...VR_OVERLAY_SETTINGS_TARGETS,
  ...GLOSSARY_SETTINGS_TARGETS,
  ...LEARNING_SETTINGS_TARGETS,
  ...CONNECTIONS_SETTINGS_TARGETS,
];

export const QUICK_ACTIONS: QuickActionItem[] = [
  {
    id: "newConversation",
    titleKey: "conversations.create",
    keywordsKey: "globalSearch.quickActionKeywords.newConversation",
    keywords: [],
  },
  {
    id: "toggleChatbox",
    titleKey: "navigation.chatbox",
    keywordsKey: "globalSearch.quickActionKeywords.toggleChatbox",
    keywords: ["chatbox", "osc"],
  },
  {
    id: "enterCompact",
    titleKey: "navigation.compact",
    keywordsKey: "globalSearch.quickActionKeywords.enterCompact",
    keywords: [],
  },
];

function tokenizeFuzzyQuery(query: string): string[] {
  const spaced = query
    .trim()
    .toLocaleLowerCase()
    .replace(/([a-z0-9])([^\x00-\x7f])/gi, "$1 $2")
    .replace(/([^\x00-\x7f])([a-z0-9])/gi, "$1 $2");
  return spaced.split(/\s+/).filter(Boolean);
}

function isSubsequence(needle: string, haystack: string): boolean {
  if (needle.length < 2 || needle.length > haystack.length) return false;
  let needleIdx = 0;
  for (let i = 0; i < haystack.length && needleIdx < needle.length; i += 1) {
    if (haystack[i] === needle[needleIdx]) needleIdx += 1;
  }
  return needleIdx === needle.length;
}

type IndexedSettingsTarget = {
  target: SettingsSearchTarget;
  title: string;
  path: string;
  desc: string;
  keywords: string[];
  combined: string;
  compactTitle: string;
  compactPathTitle: string;
};

const indexedTargetsCache = new WeakMap<(key: string) => string, IndexedSettingsTarget[]>();

function resolveLocalizedKeywords(keywordsKey: string | undefined, t: (key: string) => string): string[] {
  if (!keywordsKey) return [];
  const raw = t(keywordsKey);
  if (!raw || raw === keywordsKey) return [];
  const lowerKey = keywordsKey.toLocaleLowerCase();
  return raw
    .split(/[,，、]/)
    .map((token) => token.trim().toLocaleLowerCase())
    .filter((token) => token.length > 0 && token !== lowerKey);
}

function mergeKeywords(
  item: { keywords: string[]; keywordsKey?: string },
  t: (key: string) => string,
): string[] {
  const merged = new Set<string>();
  for (const kw of item.keywords) {
    const normalized = kw.trim().toLocaleLowerCase();
    if (normalized) merged.add(normalized);
  }
  for (const kw of resolveLocalizedKeywords(item.keywordsKey, t)) {
    merged.add(kw);
  }
  return [...merged];
}

function getIndexedTargets(t: (key: string) => string): IndexedSettingsTarget[] {
  let cached = indexedTargetsCache.get(t);
  if (!cached) {
    cached = SETTINGS_TARGETS.map((target) => {
      const title = t(target.titleKey).toLocaleLowerCase();
      const path = target.pathKeys.map((key) => t(key)).join(" ").toLocaleLowerCase();
      const desc = target.descriptionKey ? t(target.descriptionKey).toLocaleLowerCase() : "";
      const keywords = mergeKeywords(target, t);
      return {
        target,
        title,
        path,
        desc,
        keywords,
        combined: `${path} ${title} ${desc} ${keywords.join(" ")}`,
        compactTitle: title.replace(/\s+/g, ""),
        compactPathTitle: `${path}${title}`.replace(/\s+/g, ""),
      };
    });
    indexedTargetsCache.set(t, cached);
  }
  return cached;
}

function scoreTarget(
  indexed: IndexedSettingsTarget,
  needle: string,
  tokens: string[],
): number {
  const { target, title, path, desc, keywords, combined, compactTitle, compactPathTitle } = indexed;

  let score = 0;
  if (title === needle) score = 100;
  else if (title.startsWith(needle)) score = 92;
  else if (title.includes(needle)) score = 84;
  else if (`${path} ${title}`.includes(needle)) score = 70;
  else if (desc.includes(needle)) score = 60;
  else if (keywords.some((kw) => kw.includes(needle))) score = 55;
  else if (tokens.length > 1 && tokens.every((token) => combined.includes(token))) {
    const titleHits = tokens.filter((token) => title.includes(token)).length;
    const descHits = tokens.filter((token) => desc.includes(token)).length;
    score = 62 + titleHits * 6 + descHits * 2;
  } else {
    const compactNeedle = needle.replace(/\s+/g, "");
    if (isSubsequence(compactNeedle, compactTitle)) score = 46;
    else if (isSubsequence(compactNeedle, compactPathTitle)) score = 38;
  }

  if (score === 0) return 0;
  return score + (target.detail ? 4 : 0);
}

export function matchSettingsTargets(
  query: string,
  features: FeatureSettings | undefined,
  t: (key: string) => string,
): SettingsSearchTarget[] {
  const visible = features ? new Set(visibleSettingsCategories(features)) : null;
  const available = getIndexedTargets(t).filter(({ target }) => {
    if (visible && !visible.has(target.category)) return false;
    if (!features || !target.feature) return true;
    return Boolean(features[target.feature] || (target.secondaryFeature && features[target.secondaryFeature]));
  });
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return available.filter(({ target }) => !target.detail).map(({ target }) => target);

  const tokens = tokenizeFuzzyQuery(needle);
  return available
    .map((indexed) => ({ item: indexed.target, score: scoreTarget(indexed, needle, tokens) }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => b.score - a.score)
    .map((entry) => entry.item);
}

export function matchQuickActions(
  query: string,
  t: (key: string) => string,
): QuickActionItem[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return QUICK_ACTIONS;
  return QUICK_ACTIONS.filter((item) => {
    const title = t(item.titleKey).toLocaleLowerCase();
    const keywords = mergeKeywords(item, t);
    return title.includes(needle)
      || keywords.some((kw) => kw.includes(needle));
  });
}
