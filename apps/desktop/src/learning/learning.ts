import type { Lookup } from "../shared/protocol/lookup";
import type {
  LearningCardDraft,
  LearningItem,
  LearningItemCreateInput,
  LearningItemKind,
  LearningItemStatus,
  LearningItemSummary,
  LearningTaskType,
} from "./types";
import type { Subtitle } from "../subtitles/types";
import { canonicalLanguageTag } from "../translation/translation-languages.ts";
import { normalizeLearningLanguage } from "./language-helpers.ts";

export const LEARNING_PAGE_SIZE = 50;

export function explanationLanguageForUiLocale(locale?: string): string {
  return canonicalLanguageTag(locale ?? "") ?? "en-US";
}

export function buildSubtitleLearningCapture(
  subtitles: Subtitle[],
  selectedIds?: Iterable<number>,
  options: {
    mergeFragments?: boolean;
    learningLanguage?: string | null;
    explanationLanguage?: string | null;
  } = {},
): LearningItemCreateInput | null {
  const selected = selectedIds ? new Set(selectedIds) : null;
  const ordered = subtitles
    .filter((subtitle) => subtitle.id !== null && (!selected || selected.has(subtitle.id)))
    .sort(compareSubtitlesChronologically);
  if (!ordered.length) return null;

  const rawSourceLanguages = new Set(ordered.map((subtitle) => subtitle.language));
  const rawSourceLanguage = rawSourceLanguages.size === 1 ? ordered[0]?.language ?? null : null;
  const translationRows = ordered.map((subtitle) => {
    const translation = subtitle.translations.at(-1);
    return !translation || translation.source_group
      ? null
      : {
        text: translation.text.trim(),
        language: translation.target_language?.trim() || null,
        source: subtitle.source ?? "speaker",
      };
  });
  const translations = translationRows
    .map((row) => row?.text ?? "")
    .filter(Boolean);
  const sourceText = options.mergeFragments
    ? combineLearningSubtitleText(ordered)
    : ordered.map((subtitle) => subtitle.text.trim()).filter(Boolean).join("\n");
  if (!sourceText) return null;

  const hasAllTranslations = translationRows.every((row) => Boolean(row?.text));
  const rawTranslationLanguages = new Set(translationRows.map((row) => row?.language ?? null));
  const rawTranslationLanguage = hasAllTranslations && rawTranslationLanguages.size === 1
    ? translationRows[0]?.language ?? null
    : null;

  const normSource = normalizeLearningLanguage(rawSourceLanguage);
  const normTrans = normalizeLearningLanguage(rawTranslationLanguage);
  const prefLearning = options.learningLanguage && options.learningLanguage !== "auto"
    ? normalizeLearningLanguage(options.learningLanguage)
    : null;
  const prefNative = normalizeLearningLanguage(options.explanationLanguage);

  const shouldFlip = Boolean(
    hasAllTranslations
    && normSource
    && normTrans
    && normSource !== normTrans
    && (
      (prefLearning && normTrans === prefLearning && normSource !== prefLearning)
      || (!prefLearning && prefNative && normSource === prefNative && normTrans !== prefNative)
    ),
  );

  if (shouldFlip) {
    const flippedWorkingText = options.mergeFragments
      ? joinTextFragments(translationRows.map((row) => ({
        text: row!.text,
        language: row!.language,
        source: row!.source,
      })))
      : translations.join("\n");
    return {
      kind: ordered.length === 1 || options.mergeFragments ? "sentence" : "excerpt",
      source_text: sourceText,
      working_text: flippedWorkingText,
      selected_text: null,
      source_translation: sourceText,
      source_language: rawTranslationLanguage,
      source_translation_language: rawSourceLanguage,
      source_subtitle_ids: ordered.map((subtitle) => subtitle.id as number),
      dictionary_entries: [],
    };
  }

  return {
    kind: ordered.length === 1 || options.mergeFragments ? "sentence" : "excerpt",
    source_text: sourceText,
    working_text: sourceText,
    selected_text: null,
    source_translation: translations.length ? translations.join("\n") : null,
    source_language: rawSourceLanguage,
    source_translation_language: translations.length ? rawTranslationLanguage : null,
    source_subtitle_ids: ordered.map((subtitle) => subtitle.id as number),
    dictionary_entries: [],
  };
}

export function buildLookupLearningCapture(lookup: Lookup): LearningItemCreateInput {
  return {
    kind: "word",
    source_text: lookup.context.trim(),
    working_text: lookup.context.trim(),
    selected_text: lookup.term.trim() || null,
    source_translation: lookup.origin?.translation?.trim() || null,
    source_language: lookup.origin?.language ?? lookup.entries[0]?.language ?? null,
    source_translation_language: lookup.origin?.translationLanguage ?? null,
    source_subtitle_ids: lookup.origin?.id === null || lookup.origin?.id === undefined
      ? []
      : [lookup.origin.id],
    dictionary_entries: lookup.entries.map((entry) => ({ ...entry })),
  };
}

export function normalizeLearningCardDraft(draft: LearningCardDraft): LearningCardDraft {
  const normalized: LearningCardDraft = {
    card_type: draft.card_type,
    term: draft.term.trim(),
    reading: optionalText(draft.reading),
    definition: draft.definition.trim(),
    context: draft.context.trim(),
    dictionary: optionalText(draft.dictionary),
    language: optionalText(draft.language),
  };
  const templateId = optionalText(draft.template_id);
  if (templateId) normalized.template_id = templateId;
  if (draft.fill_blank) normalized.fill_blank = draft.fill_blank;
  return normalized;
}

export function learningItemToSummary(item: LearningItem): LearningItemSummary {
  return {
    id: item.id,
    kind: item.kind,
    status: item.status,
    source_text: item.source_text,
    working_text: item.working_text,
    selected_text: item.selected_text,
    source_translation: item.source_translation,
    source_language: item.source_language,
    source_translation_language: item.source_translation_language,
    analysis_summary: item.analysis?.summary ?? null,
    has_analysis: item.analysis !== null,
    has_draft: item.draft !== null,
    analysis_stale: item.analysis_stale,
    draft_stale: item.draft_stale,
    anki_note_id: item.anki_note_id,
    anki_sync_pending: item.anki_sync_pending,
    created_at: item.created_at,
    updated_at: item.updated_at,
  };
}

export function mergeLearningItemPages<T extends Pick<LearningItemSummary, "id" | "created_at">>(
  current: T[],
  incoming: T[],
): T[] {
  const items = new Map<number, T>();
  for (const item of current) items.set(item.id, item);
  for (const item of incoming) items.set(item.id, item);
  return [...items.values()].sort(compareLearningItemsNewestFirst);
}

export function learningItemMatchesStatus(
  item: Pick<LearningItemSummary, "status">,
  status: LearningItemStatus | "all",
): boolean {
  return status === "all" || item.status === status;
}

export function learningTaskForKind(kind: LearningItemKind): LearningTaskType {
  if (kind === "word") return "contextual_word_explanation";
  if (kind === "excerpt") return "session_review";
  return "sentence_analysis";
}

export function subtitleLearningKey(subtitle: Subtitle): string {
  return `subtitle:${subtitle.id ?? subtitle.created_at}`;
}

export function subtitleSelectionLearningKey(ids: Iterable<number>): string {
  const uniqueIds = [...new Set(ids)].sort((left, right) => left - right);
  return uniqueIds.length === 1 ? `subtitle:${uniqueIds[0]}` : `subtitles:${uniqueIds.join(",")}`;
}

export function lookupLearningKey(lookup: Lookup): string {
  return `lookup:${lookup.origin?.id ?? "none"}:${lookup.term}:${lookup.context}`;
}

export function learningItemCaptureKeys(item: LearningItem): string[] {
  if (item.kind === "word") {
    return [`lookup:${item.source_subtitle_ids[0] ?? "none"}:${item.selected_text ?? ""}:${item.source_text}`];
  }
  const uniqueIds = [...new Set(item.source_subtitle_ids)].sort((left, right) => left - right);
  if (!uniqueIds.length) return [];
  return [uniqueIds.length === 1 ? `subtitle:${uniqueIds[0]}` : `subtitles:${uniqueIds.join(",")}`];
}

function combineLearningSubtitleText(subtitles: Subtitle[]): string {
  return joinTextFragments(subtitles.map((subtitle) => ({
    text: subtitle.text.trim(),
    language: subtitle.language,
    source: subtitle.source ?? "speaker",
  })));
}

function joinTextFragments(
  fragments: readonly { text: string; language: string | null; source: string }[],
): string {
  const rows = fragments.map((fragment) => ({
    text: fragment.text.trim(),
    language: fragment.language?.trim().toLowerCase().split(/[-_]/)[0] ?? "",
    source: fragment.source,
  })).filter((row) => row.text);
  if (!rows.length) return "";
  const first = rows[0]!;
  const sameSource = rows.every((row) => row.source === first.source);
  const sameLanguage = rows.every((row) => row.language === first.language);
  const separator = sameSource && sameLanguage
    ? first.language === "zh" || first.language === "ja" ? "" : " "
    : "\n";
  return rows.map((row) => row.text).join(separator);
}

function compareSubtitlesChronologically(left: Subtitle, right: Subtitle): number {
  const byTime = new Date(left.created_at).getTime() - new Date(right.created_at).getTime();
  if (byTime !== 0) return byTime;
  return (left.id ?? 0) - (right.id ?? 0);
}

function compareLearningItemsNewestFirst(
  left: Pick<LearningItemSummary, "id" | "created_at">,
  right: Pick<LearningItemSummary, "id" | "created_at">,
): number {
  if (left.created_at !== right.created_at) {
    return left.created_at < right.created_at ? 1 : -1;
  }
  return right.id - left.id;
}

function optionalText(value: string | null | undefined): string | null {
  const normalized = value?.trim();
  return normalized ? normalized : null;
}
