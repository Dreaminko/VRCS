import type {
  FillBlankPrepareResponse,
  LearningAnalysis,
  LearningAnalysisSegment,
  LearningTaskType,
} from "../learning/types";
import type { Subtitle } from "./types";

export type SubtitleCopyMode = "original" | "translation" | "bilingual";

export type SubtitleQuickAnalysis = {
  key: string;
  anchorSubtitleId: number | null;
  sourceText: string;
  itemId: number | null;
  status: "analyzing" | "completed" | "error";
  taskType: LearningTaskType;
  analysis: LearningAnalysis | null;
  error: string;
  inlineSegments?: LearningAnalysisSegment[];
  inlineBreakdownReady?: boolean;
  alignment?: FillBlankPrepareResponse | null;
  alignmentNativeText?: string | null;
};

export const MAX_CACHED_QUICK_ANALYSES = 32;

export function pruneQuickAnalyses(
  entries: Record<string, SubtitleQuickAnalysis>,
  openKey: string | null,
  maxEntries = MAX_CACHED_QUICK_ANALYSES,
): Record<string, SubtitleQuickAnalysis> {
  const keys = Object.keys(entries);
  if (keys.length <= maxEntries) return entries;
  let excess = keys.length - maxEntries;
  const next: Record<string, SubtitleQuickAnalysis> = {};
  for (const key of keys) {
    const entry = entries[key];
    if (excess > 0 && key !== openKey && entry.status !== "analyzing") {
      excess -= 1;
      continue;
    }
    next[key] = entry;
  }
  return next;
}

export function mergeInlineBreakdownFields(
  previous: SubtitleQuickAnalysis | undefined,
  analysis: LearningAnalysis,
  replaceInlineSegments = false,
) {
  const isBreakdown = analysis.task_type === "word_for_word_breakdown";
  const keepPreviousBreakdown = !isBreakdown
    && !replaceInlineSegments
    && Boolean(previous?.inlineBreakdownReady)
    && Boolean(previous?.inlineSegments?.length);
  return {
    inlineSegments: keepPreviousBreakdown ? previous!.inlineSegments : analysis.segments,
    inlineBreakdownReady: isBreakdown || (keepPreviousBreakdown && Boolean(previous?.inlineBreakdownReady)),
  };
}

export function subtitleCopyText(
  original: string,
  translation: string | null,
  mode: SubtitleCopyMode,
): string {
  const normalizedOriginal = original.trim();
  const normalizedTranslation = translation?.trim() ?? "";
  if (mode === "translation") return normalizedTranslation;
  if (mode === "bilingual" && normalizedTranslation) {
    return `${normalizedOriginal}\n${normalizedTranslation}`;
  }
  return normalizedOriginal;
}

export function subtitleSelectionCopyText(
  subtitles: Subtitle[],
  mode: SubtitleCopyMode,
): string {
  if (mode === "original") return combineSubtitleText(subtitles);
  const seen = new Set<string>();
  const grouped = chronologicalSubtitles(subtitles).flatMap((subtitle) => {
    const translation = subtitle.translations.at(-1);
    const group = translation?.source_group;
    if (!group) return [subtitle];
    const key = `${translation.target_language}:${group.subtitle_ids.join(",")}`;
    if (seen.has(key)) return [];
    seen.add(key);
    return [{ ...subtitle, text: group.text }];
  });
  const original = combineSubtitleText(grouped);
  const translation = combineSubtitleTranslations(grouped);
  return subtitleCopyText(original, translation || null, mode);
}

export function combineSubtitleText(subtitles: Subtitle[]): string {
  const rows = chronologicalSubtitles(subtitles)
    .map((subtitle) => ({
      text: subtitle.text.trim(),
      language: subtitle.language,
      source: subtitle.source ?? "speaker",
    }))
    .filter((row) => row.text);
  return combineRows(rows);
}

function combineSubtitleTranslations(subtitles: Subtitle[]): string {
  const rows = chronologicalSubtitles(subtitles)
    .map((subtitle) => {
      const translation = subtitle.translations.at(-1);
      return translation
        ? { text: translation.text.trim(), language: translation.target_language, source: subtitle.source ?? "speaker" }
        : null;
    })
    .filter((row): row is NonNullable<typeof row> => Boolean(row?.text));
  return combineRows(rows);
}

function combineRows(rows: Array<{ text: string; language: string | null; source: string }>): string {
  if (!rows.length) return "";
  const first = rows[0]!;
  const sameSource = rows.every((row) => row.source === first.source);
  const sameLanguage = rows.every((row) => languageFamily(row.language) === languageFamily(first.language));
  if (!sameSource || !sameLanguage) return rows.map((row) => row.text).join("\n");
  return rows.map((row) => row.text).join(compactScript(first.language) ? "" : " ");
}

function chronologicalSubtitles(subtitles: Subtitle[]): Subtitle[] {
  return [...subtitles].sort((left, right) => {
    const byTime = new Date(left.created_at).getTime() - new Date(right.created_at).getTime();
    return byTime || (left.id ?? 0) - (right.id ?? 0);
  });
}

function languageFamily(language: string | null): string {
  return language?.trim().toLowerCase().split(/[-_]/)[0] ?? "";
}

function compactScript(language: string | null): boolean {
  const family = languageFamily(language);
  return family === "zh" || family === "ja";
}
