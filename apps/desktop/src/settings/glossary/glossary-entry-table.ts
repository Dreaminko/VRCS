import type { GlossaryCategory, GlossaryEntry } from "../types";
import type { GlossaryEntryDraft } from "./glossary-utils";

export type GlossaryEntryCategoryFilter = GlossaryCategory | "all";
export type GlossaryEntryMappingFilter = "all" | "translated" | "original";
export type GlossaryEntrySortKey = "category" | "position" | "source" | "target";
export type GlossaryEntrySortDirection = "asc" | "desc";
export type GlossaryEntryBulkAction =
  | `category:${GlossaryCategory}`
  | "case:insensitive"
  | "case:sensitive"
  | "target:keep"
  | "target:translate";

export interface GlossaryEntryViewRow {
  entry: GlossaryEntryDraft;
  index: number;
}

export function isKeepOriginalEntry(entry: GlossaryEntry): boolean {
  return Boolean(entry.keep_original) || (entry.target === null && Object.keys(entry.targets ?? {}).length === 0);
}

function primaryTargetText(entry: GlossaryEntryDraft, primaryLanguage?: string): string {
  if (primaryLanguage && entry.targets[primaryLanguage]) return entry.targets[primaryLanguage];
  const firstTarget = Object.values(entry.targets).find((v) => v.trim());
  return firstTarget ?? entry.target ?? "";
}

export function visibleGlossaryEntries(
  entries: readonly GlossaryEntryDraft[],
  query: string,
  category: GlossaryEntryCategoryFilter,
  mapping: GlossaryEntryMappingFilter,
  sortKey: GlossaryEntrySortKey,
  sortDirection: GlossaryEntrySortDirection,
  primaryLanguage?: string,
): GlossaryEntryViewRow[] {
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const rows = entries
    .map((entry, index) => ({ entry, index }))
    .filter(({ entry }) => {
      if (category !== "all" && entry.category !== category) return false;
      const keepOriginal = isKeepOriginalEntry(entry);
      if (mapping === "original" && !keepOriginal) return false;
      if (mapping === "translated" && keepOriginal && Object.values(entry.targets).every((v) => !v.trim()) && !entry.target?.trim()) {
        return false;
      }
      if (!normalizedQuery) return true;
      const haystack = [
        entry.source,
        entry.target ?? "",
        entry.note ?? "",
        ...entry.aliases,
        ...Object.values(entry.targets),
      ].join("\n").toLocaleLowerCase();
      return haystack.includes(normalizedQuery);
    });

  if (sortKey === "position") return rows;
  const direction = sortDirection === "asc" ? 1 : -1;
  return rows.sort((left, right) => {
    const leftValue = sortValue(left.entry, sortKey, primaryLanguage);
    const rightValue = sortValue(right.entry, sortKey, primaryLanguage);
    return leftValue.localeCompare(rightValue) * direction || left.index - right.index;
  });
}

export function applyGlossaryEntryBulkAction(
  entries: readonly GlossaryEntryDraft[],
  selectedRowIds: ReadonlySet<string>,
  action: GlossaryEntryBulkAction,
): GlossaryEntryDraft[] {
  return entries.map((entry) => {
    if (!selectedRowIds.has(entry.rowId)) return entry;
    if (action.startsWith("category:")) {
      return { ...entry, category: action.slice("category:".length) as GlossaryCategory };
    }
    if (action === "target:keep") return { ...entry, keep_original: true, target: null };
    if (action === "target:translate") return { ...entry, keep_original: false, target: entry.target ?? "" };
    return { ...entry, case_sensitive: action === "case:sensitive" };
  });
}

function sortValue(
  entry: GlossaryEntryDraft,
  sortKey: Exclude<GlossaryEntrySortKey, "position">,
  primaryLanguage?: string,
): string {
  if (sortKey === "source") return entry.source;
  if (sortKey === "target") return primaryTargetText(entry, primaryLanguage);
  return entry.category;
}
