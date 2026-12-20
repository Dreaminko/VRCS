import type { Subtitle } from "../subtitles/types";

const WEEK_MS = 604_800_000;

export interface SubtitleSearchRecord {
  subtitle: Subtitle;
  createdAtMs: number;
  source: string;
  searchableText: string;
}

export interface SubtitleFilterCriteria {
  language: string;
  source: string;
  range: string;
  query: string;
  now?: number;
}

export function buildSubtitleSearchRecords(
  subtitles: readonly Subtitle[],
): SubtitleSearchRecord[] {
  const records: SubtitleSearchRecord[] = [];
  for (const subtitle of subtitles) {
    if (subtitle.id === null) continue;
    let searchable = subtitle.text;
    for (const translation of subtitle.translations) {
      searchable += `\n${translation.text}`;
    }
    records.push({
      subtitle,
      createdAtMs: Date.parse(subtitle.created_at),
      source: subtitle.source ?? "speaker",
      searchableText: searchable.toLocaleLowerCase(),
    });
  }
  return records;
}

export function filterSubtitleSearchRecords(
  records: readonly SubtitleSearchRecord[],
  { language, source, range, query, now = Date.now() }: SubtitleFilterCriteria,
): Subtitle[] {
  let todayStartMs = 0;
  if (range === "today") {
    const todayStart = new Date(now);
    todayStart.setHours(0, 0, 0, 0);
    todayStartMs = todayStart.getTime();
  }
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const result: Subtitle[] = [];
  for (const record of records) {
    if (language !== "all" && record.subtitle.language !== language) continue;
    if (source !== "all" && record.source !== source) continue;
    if (range === "today" && record.createdAtMs < todayStartMs) continue;
    if (range === "week" && now - record.createdAtMs > WEEK_MS) continue;
    if (normalizedQuery && !record.searchableText.includes(normalizedQuery)) continue;
    result.push(record.subtitle);
  }
  return result;
}
