import type { TFunction } from "i18next";

import { canonicalLanguageTag } from "../../translation/translation-languages.ts";
import type {
  GlossaryEntry,
  GlossarySource,
} from "../types";

export const MAX_GLOSSARY_ENTRIES = 2000;
export const MAX_GLOSSARY_NAME_LENGTH = 100;
export const MAX_GLOSSARY_DESCRIPTION_LENGTH = 300;
export const MAX_GLOSSARY_TERM_LENGTH = 200;
export const MAX_GLOSSARY_NOTE_LENGTH = 120;
export const MAX_GLOSSARY_ALIASES = 32;
export const MAX_GLOSSARY_URL_LENGTH = 2048;
export const GLOSSARY_CATEGORIES = ["person", "world", "game", "custom"] as const;

export interface GlossaryEntryDraft extends GlossaryEntry {
  rowId: string;
  targets: Record<string, string>;
  aliases: string[];
  keep_original: boolean;
  bidirectional: boolean;
  source_lang: string | null;
  note: string | null;
  target: string | null;
}

export interface LocalGlossaryDraft {
  id: string | null;
  name: string;
  entries: GlossaryEntryDraft[];
}

export interface SubscriptionGlossaryDraft {
  id: string | null;
  url: string;
  displayName: string;
}

export interface PublicGlossaryFile {
  version: 1 | 2;
  name?: string;
  description?: string;
  entries: GlossaryEntry[];
}

export function emptyGlossaryEntry(): GlossaryEntry {
  return {
    source: "",
    target: "",
    targets: {},
    aliases: [],
    source_lang: null,
    keep_original: false,
    bidirectional: false,
    category: "custom",
    case_sensitive: false,
    note: null,
  };
}

export function canonicalGlossaryLanguageTag(value: string): string | null {
  const normalized = value.trim().replace(/_/g, "-");
  const canonical = canonicalLanguageTag(normalized);
  if (!canonical) return null;
  const lower = canonical.toLowerCase();
  const parts = lower.split("-");
  const base = parts[0] === "cmn" ? "zh" : parts[0];
  if (base === "zh") {
    if (parts.some((p) => p === "hans" || p === "cn" || p === "sg")) return "zh-Hans";
    if (parts.some((p) => p === "hant" || p === "tw" || p === "hk" || p === "mo")) return "zh-Hant";
    return "zh";
  }
  return canonical;
}

export function normalizeGlossaryEntry(entry: GlossaryEntry): GlossaryEntry {
  const rawTargets = entry.targets ?? {};
  const targets: Record<string, string> = {};
  for (const [lang, value] of Object.entries(rawTargets)) {
    const canonical = canonicalGlossaryLanguageTag(lang);
    const trimmed = value.trim();
    if (canonical && trimmed) targets[canonical] = value;
  }
  const hasTargets = Object.keys(targets).length > 0;
  const legacyTarget = entry.target?.trim() ? entry.target : null;
  const keepOriginal = Boolean(entry.keep_original) || (!hasTargets && entry.target === null);
  const sourceLang = entry.source_lang?.trim()
    ? (canonicalGlossaryLanguageTag(entry.source_lang) ?? entry.source_lang.trim())
    : null;
  const aliases = (entry.aliases ?? []).map((item) => item.trim()).filter(Boolean);
  const note = entry.note?.trim() ? entry.note : null;

  return {
    source: entry.source,
    ...(legacyTarget ? { target: legacyTarget } : {}),
    ...(sourceLang ? { source_lang: sourceLang } : {}),
    ...(aliases.length ? { aliases } : {}),
    ...(hasTargets ? { targets } : {}),
    ...(keepOriginal ? { keep_original: true } : {}),
    ...(entry.bidirectional ? { bidirectional: true } : {}),
    category: entry.category,
    case_sensitive: entry.case_sensitive,
    ...(note ? { note } : {}),
  };
}

export function glossaryEntryDraft(entry: GlossaryEntry = emptyGlossaryEntry()): GlossaryEntryDraft {
  const suffix = typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
  const rawTargets = entry.targets ?? {};
  const targets: Record<string, string> = {};
  for (const [lang, value] of Object.entries(rawTargets)) {
    const canonical = canonicalGlossaryLanguageTag(lang) ?? lang;
    targets[canonical] = value;
  }
  const hasTargets = Object.keys(targets).length > 0;
  const keepOriginal = Boolean(entry.keep_original) || (!hasTargets && entry.target === null);
  return {
    source: entry.source,
    target: entry.target ?? (keepOriginal ? null : ""),
    source_lang: entry.source_lang ?? null,
    aliases: [...(entry.aliases ?? [])],
    targets,
    keep_original: keepOriginal,
    bidirectional: Boolean(entry.bidirectional),
    category: entry.category,
    case_sensitive: entry.case_sensitive,
    note: entry.note ?? null,
    rowId: `entry-${suffix}`,
  };
}

export function glossaryEntryValue(entry: GlossaryEntryDraft): GlossaryEntry {
  return normalizeGlossaryEntry({
    source: entry.source,
    target: entry.target,
    source_lang: entry.source_lang,
    aliases: entry.aliases,
    targets: entry.targets,
    keep_original: entry.keep_original,
    bidirectional: entry.bidirectional,
    category: entry.category,
    case_sensitive: entry.case_sensitive,
    note: entry.note,
  });
}

export function glossarySourceId(type: GlossarySource["type"]): string {
  const suffix = typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
  return `${type}-${suffix}`;
}

export function characterCount(value: string): number {
  return Array.from(value).length;
}

function containsControl(value: string): boolean {
  return Array.from(value).some((character) => /[\u0000-\u001f\u007f-\u009f]/.test(character));
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function hasOnlyKeys(value: Record<string, unknown>, allowed: readonly string[]): boolean {
  return Object.keys(value).every((key) => allowed.includes(key));
}

const CONTROL_MARKERS = [
  "--- glossary",
  "--- end glossary",
  "<|plamo:",
  "<|im_start|>",
  "<|im_end|>",
];

function containsGlossaryControlMarker(value: string): boolean {
  const lower = value.toLowerCase();
  return CONTROL_MARKERS.some((marker) => lower.includes(marker));
}

export function parsePublicGlossaryFile(value: unknown): PublicGlossaryFile | null {
  if (!isRecord(value) || !Array.isArray(value.entries)) return null;
  if (value.version !== 1 && value.version !== 2) return null;
  if (value.version === 1 && !hasOnlyKeys(value, ["version", "name", "entries"])) return null;
  if (value.name !== undefined && typeof value.name !== "string") return null;
  if (value.description !== undefined && typeof value.description !== "string") return null;

  const entries: GlossaryEntry[] = [];
  for (const item of value.entries) {
    if (!isRecord(item)) return null;
    if (
      value.version === 1
      && !hasOnlyKeys(item, ["source", "target", "category", "case_sensitive"])
    ) {
      return null;
    }
    if (typeof item.source !== "string") return null;
    if (item.target !== undefined && item.target !== null && typeof item.target !== "string") return null;
    if (item.source_lang !== undefined && item.source_lang !== null && typeof item.source_lang !== "string") {
      return null;
    }
    if (item.aliases !== undefined && (!Array.isArray(item.aliases) || item.aliases.some((a) => typeof a !== "string"))) {
      return null;
    }
    let targets: Record<string, string> | undefined;
    if (item.targets !== undefined) {
      if (!isRecord(item.targets)) return null;
      targets = {};
      for (const [lang, target] of Object.entries(item.targets)) {
        if (typeof target !== "string") return null;
        const canonical = canonicalGlossaryLanguageTag(lang);
        if (!canonical) return null;
        targets[canonical] = target;
      }
    }
    if (item.keep_original !== undefined && typeof item.keep_original !== "boolean") return null;
    if (item.bidirectional !== undefined && typeof item.bidirectional !== "boolean") return null;
    if (item.category !== undefined && !GLOSSARY_CATEGORIES.includes(item.category as GlossaryEntry["category"])) {
      return null;
    }
    if (item.case_sensitive !== undefined && typeof item.case_sensitive !== "boolean") return null;
    if (item.note !== undefined && item.note !== null && typeof item.note !== "string") return null;

    const rawEntry: GlossaryEntry = {
      source: item.source,
      target: item.target === undefined ? (value.version === 1 ? null : undefined) : item.target,
      source_lang: item.source_lang ?? null,
      aliases: item.aliases as string[] | undefined,
      targets,
      keep_original: Boolean(item.keep_original) || (value.version === 1 && (item.target === undefined || item.target === null)),
      bidirectional: Boolean(item.bidirectional),
      category: (item.category ?? "custom") as GlossaryEntry["category"],
      case_sensitive: item.case_sensitive ?? false,
      note: item.note ?? null,
    };
    entries.push(normalizeGlossaryEntry(rawEntry));
  }

  return {
    version: value.version,
    ...(value.name === undefined ? {} : { name: value.name }),
    ...(value.description === undefined ? {} : { description: value.description }),
    entries,
  };
}

export interface GlossaryEntryIssue {
  field: "source" | "target";
  message: string;
  row: number;
}

export function glossaryEntryIssues(entries: readonly GlossaryEntry[], t: TFunction): GlossaryEntryIssue[] {
  const issues: GlossaryEntryIssue[] = [];
  const sources = new Set<string>();
  for (const [index, entry] of entries.entries()) {
    const row = index + 1;
    const source = entry.source.trim();
    if (!source) {
      issues.push({ field: "source", message: t("settings.glossary.glossaryValidation.sourceRequired", { row }), row });
    } else if (containsControl(entry.source)) {
      issues.push({ field: "source", message: t("settings.glossary.glossaryValidation.sourceSingleLine", { row }), row });
    } else if (characterCount(source) > MAX_GLOSSARY_TERM_LENGTH || containsGlossaryControlMarker(source)) {
      issues.push({ field: "source", message: t("settings.glossary.glossaryValidation.sourceTooLong", { row }), row });
    }

    const targetValues = [
      ...(entry.target != null ? [entry.target] : []),
      ...Object.values(entry.targets ?? {}),
    ];
    for (const val of targetValues) {
      if (containsControl(val)) {
        issues.push({ field: "target", message: t("settings.glossary.glossaryValidation.targetSingleLine", { row }), row });
        break;
      }
      if (characterCount(val) > MAX_GLOSSARY_TERM_LENGTH || containsGlossaryControlMarker(val)) {
        issues.push({ field: "target", message: t("settings.glossary.glossaryValidation.targetTooLong", { row }), row });
        break;
      }
    }
    if (entry.note && (containsControl(entry.note) || characterCount(entry.note.trim()) > MAX_GLOSSARY_NOTE_LENGTH || containsGlossaryControlMarker(entry.note))) {
      issues.push({ field: "target", message: t("settings.glossary.glossaryValidation.noteInvalid", { row }), row });
    }
    const aliases = entry.aliases ?? [];
    if (aliases.length > MAX_GLOSSARY_ALIASES || aliases.some((a) => containsControl(a) || characterCount(a.trim()) > MAX_GLOSSARY_TERM_LENGTH || containsGlossaryControlMarker(a))) {
      issues.push({ field: "source", message: t("settings.glossary.glossaryValidation.aliasInvalid", { row }), row });
    }

    if (!source) continue;
    const duplicateKey = glossaryEntryDedupKey(entry);
    if (sources.has(duplicateKey)) {
      issues.push({ field: "source", message: t("settings.glossary.glossaryValidation.duplicateSource", { row, source }), row });
    }
    sources.add(duplicateKey);
  }
  return issues;
}

export function validateEntries(entries: GlossaryEntry[], t: TFunction): string {
  if (entries.length > MAX_GLOSSARY_ENTRIES) {
    return t("settings.glossary.glossaryValidation.tooMany", { count: MAX_GLOSSARY_ENTRIES });
  }
  return glossaryEntryIssues(entries, t)[0]?.message ?? "";
}

export function validateLocalDraft(draft: LocalGlossaryDraft, t: TFunction): string {
  const name = draft.name.trim();
  if (!name) return t("settings.glossary.glossaryValidation.nameRequired");
  if (characterCount(name) > MAX_GLOSSARY_NAME_LENGTH) {
    return t("settings.glossary.glossaryValidation.nameTooLong");
  }
  return validateEntries(draft.entries, t);
}

function isLoopbackHostname(hostname: string): boolean {
  const normalized = hostname.toLowerCase();
  if (normalized === "localhost") return true;
  if (normalized === "[::1]" || normalized === "::1") return true;
  const octets = normalized.split(".");
  return octets.length === 4
    && octets[0] === "127"
    && octets.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255);
}

export function validateSubscriptionDraft(draft: SubscriptionGlossaryDraft, t: TFunction): string {
  const url = draft.url.trim();
  if (!url) return t("settings.glossary.glossaryValidation.urlRequired");
  if (url.length > MAX_GLOSSARY_URL_LENGTH) {
    return t("settings.glossary.glossaryValidation.urlInvalid");
  }
  try {
    const parsed = new URL(url);
    if (!parsed.hostname || parsed.username || parsed.password || parsed.hash) {
      return t("settings.glossary.glossaryValidation.urlInvalid");
    }
    if (parsed.protocol !== "https:" && !(parsed.protocol === "http:" && isLoopbackHostname(parsed.hostname))) {
      return t("settings.glossary.glossaryValidation.urlInvalid");
    }
  } catch {
    return t("settings.glossary.glossaryValidation.urlInvalid");
  }
  if (characterCount(draft.displayName.trim()) > MAX_GLOSSARY_NAME_LENGTH) {
    return t("settings.glossary.glossaryValidation.displayNameTooLong");
  }
  return "";
}

export function glossaryEntryDedupKey(entry: GlossaryEntry): string {
  const source = entry.source.trim();
  const sourceLang = entry.source_lang
    ? (canonicalGlossaryLanguageTag(entry.source_lang) ?? entry.source_lang.trim())
    : "";
  return `${entry.case_sensitive ? source : source.toLowerCase()}\0${entry.case_sensitive}\0${sourceLang}`;
}

export type GlossaryImportMode = "replace" | "merge_skip" | "merge_overwrite";

export interface GlossaryImportMergeResult {
  entries: GlossaryEntry[];
  added: number;
  overwritten: number;
  skipped: number;
  truncated: number;
}

export function mergeImportedGlossaryEntries(
  existing: readonly GlossaryEntry[],
  incoming: readonly GlossaryEntry[],
  mode: GlossaryImportMode,
): GlossaryImportMergeResult {
  if (mode === "replace") {
    const kept = incoming.slice(0, MAX_GLOSSARY_ENTRIES).map(normalizeGlossaryEntry);
    return {
      entries: kept,
      added: kept.length,
      overwritten: 0,
      skipped: 0,
      truncated: Math.max(0, incoming.length - kept.length),
    };
  }

  const next = existing
    .filter((entry) => entry.source.trim().length > 0)
    .map(normalizeGlossaryEntry)
    .slice(0, MAX_GLOSSARY_ENTRIES);
  const indexByKey = new Map<string, number>();
  next.forEach((entry, index) => {
    const key = glossaryEntryDedupKey(entry);
    if (!indexByKey.has(key)) indexByKey.set(key, index);
  });

  let added = 0;
  let overwritten = 0;
  let skipped = 0;
  let truncated = 0;

  for (const raw of incoming) {
    const entry = normalizeGlossaryEntry(raw);
    const key = glossaryEntryDedupKey(entry);
    const matchIndex = indexByKey.get(key);
    if (matchIndex !== undefined) {
      if (mode === "merge_overwrite") {
        next[matchIndex] = entry;
        overwritten += 1;
      } else {
        skipped += 1;
      }
      continue;
    }
    if (next.length >= MAX_GLOSSARY_ENTRIES) {
      truncated += 1;
      continue;
    }
    indexByKey.set(key, next.length);
    next.push(entry);
    added += 1;
  }

  return { entries: next, added, overwritten, skipped, truncated };
}

export function exportFileName(name: string): string {
  const safeName = name.trim().replace(/[<>:"/\\|?*\u0000-\u001f]/g, "-").replace(/[. ]+$/g, "");
  return `${safeName || "glossary"}.json`;
}
