import type { SubtitleSearchHit } from "./types";

export function isSubtitleSearchable(query: string): boolean {
  return query.trim().length > 0;
}

export function mergeSubtitleSearchHits(
  current: SubtitleSearchHit[],
  incoming: SubtitleSearchHit[],
): SubtitleSearchHit[] {
  const merged = new Map<string, SubtitleSearchHit>();
  for (const hit of [...current, ...incoming]) {
    const key = `${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? hit.subtitle.created_at}`;
    if (!merged.has(key)) merged.set(key, hit);
  }
  return [...merged.values()];
}

export function subtitleSearchMatchRange(
  text: string,
  query: string,
): { start: number; end: number } | null {
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const start = text.toLocaleLowerCase().indexOf(normalizedQuery);
  if (!normalizedQuery || start < 0) return null;
  return { start, end: start + query.trim().length };
}

export function extractPositiveSearchTerms(query: string): string[] {
  const terms: string[] = [];
  let index = 0;
  while (index < query.length) {
    while (index < query.length && /\s/.test(query[index]!)) index += 1;
    if (index >= query.length) break;
    let excluded = false;
    if (query[index] === "-") {
      index += 1;
      if (index >= query.length || /\s/.test(query[index]!)) continue;
      excluded = true;
    }
    let token = "";
    if (query[index] === '"') {
      index += 1;
      const start = index;
      while (index < query.length && query[index] !== '"') index += 1;
      token = query.slice(start, index);
      if (query[index] === '"') index += 1;
    } else {
      const start = index;
      while (index < query.length && !/\s/.test(query[index]!)) index += 1;
      token = query.slice(start, index);
    }
    const trimmed = token.trim();
    if (!excluded && trimmed) terms.push(trimmed);
  }
  return terms;
}

export function subtitleSearchMatchRanges(
  text: string,
  query: string,
): Array<{ start: number; end: number }> {
  const terms = extractPositiveSearchTerms(query);
  if (!terms.length || !text) return [];
  const lowerText = text.toLocaleLowerCase();
  const raw: Array<{ start: number; end: number }> = [];
  for (const term of terms) {
    const lowerTerm = term.toLocaleLowerCase();
    if (!lowerTerm) continue;
    let offset = 0;
    while (offset < lowerText.length) {
      const found = lowerText.indexOf(lowerTerm, offset);
      if (found < 0) break;
      raw.push({ start: found, end: found + term.length });
      offset = found + Math.max(1, lowerTerm.length);
    }
  }
  if (!raw.length) return [];
  raw.sort((a, b) => a.start - b.start || b.end - a.end);
  const merged: Array<{ start: number; end: number }> = [];
  for (const range of raw) {
    const prev = merged[merged.length - 1];
    if (!prev || range.start > prev.end) {
      merged.push({ ...range });
    } else if (range.end > prev.end) {
      prev.end = range.end;
    }
  }
  return merged;
}

export function buildSearchSnippet(
  text: string,
  query: string,
  maxLength = 140,
): { text: string; prefixEllipsis: boolean; suffixEllipsis: boolean } {
  if (text.length <= maxLength) {
    return { text, prefixEllipsis: false, suffixEllipsis: false };
  }
  const ranges = subtitleSearchMatchRanges(text, query);
  const first = ranges[0];
  if (!first) {
    return {
      text: text.slice(0, maxLength).trimEnd(),
      prefixEllipsis: false,
      suffixEllipsis: true,
    };
  }
  const leadContext = Math.floor(maxLength * 0.35);
  let start = Math.max(0, first.start - leadContext);
  let end = start + maxLength;
  if (end > text.length) {
    end = text.length;
    start = Math.max(0, end - maxLength);
  }
  return {
    text: text.slice(start, end),
    prefixEllipsis: start > 0,
    suffixEllipsis: end < text.length,
  };
}
