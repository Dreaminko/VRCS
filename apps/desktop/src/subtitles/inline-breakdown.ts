import type { AnkiCardInput } from "../anki/types.ts";
import { hoveredCounterpartIds } from "../learning/fill-blank.ts";
import type {
  FillBlankPrepareResponse,
  LearningAnalysisSegment,
} from "../learning/types.ts";

export type InlineOriginalRun =
  | { kind: "text"; text: string }
  | {
      kind: "segment";
      id: number;
      start: number;
      end: number;
      text: string;
      segment: LearningAnalysisSegment;
      learningTokenIds: number[];
    };

export type InlineTranslationRun =
  | { kind: "text"; text: string }
  | { kind: "native"; tokenId: number; text: string };

export type InlineBreakdownData = {
  originalRuns: InlineOriginalRun[];
  translationRuns: InlineTranslationRun[] | null;
  alignments: FillBlankPrepareResponse["alignments"];
};

export type InlineHoverTarget =
  | { side: "original"; segmentId: number }
  | { side: "translation"; nativeId: number };

export type ResolvedBreakdownHover = {
  hoveredOriginalIds: Set<number>;
  alignedOriginalIds: Set<number>;
  hoveredNativeIds: Set<number>;
  alignedNativeIds: Set<number>;
  tooltipSegments: LearningAnalysisSegment[];
};

function buildUtf16ToCharTable(text: string): number[] {
  const table = new Array<number>(text.length + 1);
  let utf16 = 0;
  let chars = 0;
  for (const ch of text) {
    table[utf16] = chars;
    utf16 += ch.length;
    chars += 1;
  }
  table[text.length] = chars;
  return table;
}

export function buildInlineBreakdown(
  originalText: string,
  segments: readonly LearningAnalysisSegment[],
  translationText?: string | null,
  alignment?: FillBlankPrepareResponse | null,
): InlineBreakdownData | null {
  if (!originalText || segments.length === 0) return null;

  const utf16ToChar = buildUtf16ToCharTable(originalText);
  const originalRuns: InlineOriginalRun[] = [];
  let utf16Cursor = 0;
  let matchedCount = 0;

  for (const segment of segments) {
    const raw = segment.text ?? "";
    const trimmed = raw.trim();
    if (!trimmed) continue;

    let needle = raw;
    let found = originalText.indexOf(needle, utf16Cursor);
    if (found === -1 && trimmed !== raw) {
      needle = trimmed;
      found = originalText.indexOf(needle, utf16Cursor);
    }
    if (found === -1) continue;

    if (found > utf16Cursor) {
      originalRuns.push({
        kind: "text",
        text: originalText.slice(utf16Cursor, found),
      });
    }

    const start = utf16ToChar[found] ?? Array.from(originalText.slice(0, found)).length;
    const end = utf16ToChar[found + needle.length]
      ?? (start + Array.from(needle).length);

    originalRuns.push({
      kind: "segment",
      id: matchedCount,
      start,
      end,
      text: needle,
      segment,
      learningTokenIds: [],
    });
    matchedCount += 1;
    utf16Cursor = found + needle.length;
  }

  if (matchedCount === 0) return null;

  if (utf16Cursor < originalText.length) {
    originalRuns.push({
      kind: "text",
      text: originalText.slice(utf16Cursor),
    });
  }

  const trimmedOriginal = originalText.trim();
  const hasMatchingAlignment = Boolean(
    alignment
    && alignment.learning_sentence === trimmedOriginal
    && alignment.alignments.length > 0,
  );

  if (hasMatchingAlignment && alignment) {
    const leadingOriginalSpaces = originalText.length - originalText.trimStart().length;
    const leadOffset = utf16ToChar[leadingOriginalSpaces]
      ?? Array.from(originalText.slice(0, leadingOriginalSpaces)).length;

    for (const run of originalRuns) {
      if (run.kind !== "segment") continue;
      for (const token of alignment.learning_tokens) {
        if (!token.selectable) continue;
        const tokenStart = token.start + leadOffset;
        const tokenEnd = token.end + leadOffset;
        if (tokenStart < run.end && tokenEnd > run.start) {
          run.learningTokenIds.push(token.id);
        }
      }
    }
  }

  let translationRuns: InlineTranslationRun[] | null = null;
  if (
    hasMatchingAlignment
    && alignment
    && translationText
    && alignment.native_sentence === translationText.trim()
  ) {
    const leadingMatch = translationText.match(/^\s*/)?.[0] ?? "";
    const trailingMatch = translationText.match(/\s*$/)?.[0] ?? "";
    const runs: InlineTranslationRun[] = [];
    if (leadingMatch) runs.push({ kind: "text", text: leadingMatch });
    for (const token of alignment.native_tokens) {
      if (token.selectable) {
        runs.push({ kind: "native", tokenId: token.id, text: token.text });
      } else {
        runs.push({ kind: "text", text: token.text });
      }
    }
    if (trailingMatch) runs.push({ kind: "text", text: trailingMatch });
    if (runs.some((run) => run.kind === "native")) {
      translationRuns = runs;
    }
  }

  return {
    originalRuns,
    translationRuns,
    alignments: hasMatchingAlignment && alignment ? alignment.alignments : [],
  };
}

export function resolveBreakdownHover(
  target: InlineHoverTarget,
  data: InlineBreakdownData,
): ResolvedBreakdownHover {
  const hoveredOriginalIds = new Set<number>();
  const alignedOriginalIds = new Set<number>();
  const hoveredNativeIds = new Set<number>();
  const alignedNativeIds = new Set<number>();
  const tooltipSegments: LearningAnalysisSegment[] = [];

  if (target.side === "original") {
    const hoveredRun = data.originalRuns.find(
      (run): run is Extract<InlineOriginalRun, { kind: "segment" }> =>
        run.kind === "segment" && run.id === target.segmentId,
    );
    if (!hoveredRun) {
      return {
        hoveredOriginalIds,
        alignedOriginalIds,
        hoveredNativeIds,
        alignedNativeIds,
        tooltipSegments,
      };
    }

    hoveredOriginalIds.add(hoveredRun.id);
    tooltipSegments.push(hoveredRun.segment);

    if (data.alignments.length > 0 && hoveredRun.learningTokenIds.length > 0) {
      const counterpartLearningIds = new Set<number>();
      for (const lid of hoveredRun.learningTokenIds) {
        const counterparts = hoveredCounterpartIds("learning", lid, data.alignments);
        for (const nid of counterparts.native) alignedNativeIds.add(nid);
        for (const clid of counterparts.learning) counterpartLearningIds.add(clid);
      }
      for (const run of data.originalRuns) {
        if (run.kind !== "segment" || run.id === hoveredRun.id) continue;
        if (run.learningTokenIds.some((lid) => counterpartLearningIds.has(lid))) {
          alignedOriginalIds.add(run.id);
        }
      }
    }

    return {
      hoveredOriginalIds,
      alignedOriginalIds,
      hoveredNativeIds,
      alignedNativeIds,
      tooltipSegments,
    };
  }

  hoveredNativeIds.add(target.nativeId);
  if (data.alignments.length > 0) {
    const counterparts = hoveredCounterpartIds("native", target.nativeId, data.alignments);
    for (const nid of counterparts.native) {
      if (nid !== target.nativeId) alignedNativeIds.add(nid);
    }
    const seenSegments = new Set<LearningAnalysisSegment>();
    for (const run of data.originalRuns) {
      if (run.kind !== "segment") continue;
      if (run.learningTokenIds.some((lid) => counterparts.learning.has(lid))) {
        alignedOriginalIds.add(run.id);
        if (!seenSegments.has(run.segment)) {
          seenSegments.add(run.segment);
          tooltipSegments.push(run.segment);
        }
      }
    }
  }

  return {
    hoveredOriginalIds,
    alignedOriginalIds,
    hoveredNativeIds,
    alignedNativeIds,
    tooltipSegments,
  };
}

export function toggleBreakdownSelection(
  selectedIds: ReadonlySet<number>,
  target: InlineHoverTarget,
  data: InlineBreakdownData,
): Set<number> {
  const next = new Set(selectedIds);
  if (target.side === "original") {
    const exists = data.originalRuns.some(
      (run) => run.kind === "segment" && run.id === target.segmentId,
    );
    if (!exists) return next;
    if (next.has(target.segmentId)) next.delete(target.segmentId);
    else next.add(target.segmentId);
    return next;
  }

  if (data.alignments.length === 0) return next;
  const counterparts = hoveredCounterpartIds("native", target.nativeId, data.alignments);
  const linkedIds = data.originalRuns
    .filter((run): run is Extract<InlineOriginalRun, { kind: "segment" }> =>
      run.kind === "segment" && run.learningTokenIds.some((lid) => counterparts.learning.has(lid)))
    .map((run) => run.id);
  if (linkedIds.length === 0) return next;

  const allSelected = linkedIds.every((id) => next.has(id));
  if (allSelected) {
    for (const id of linkedIds) next.delete(id);
  } else {
    for (const id of linkedIds) next.add(id);
  }
  return next;
}

export function selectedNativeIdsForBreakdown(
  selectedIds: ReadonlySet<number>,
  data: InlineBreakdownData,
): Set<number> {
  const nativeIds = new Set<number>();
  if (selectedIds.size === 0 || data.alignments.length === 0) return nativeIds;
  for (const run of data.originalRuns) {
    if (run.kind !== "segment" || !selectedIds.has(run.id)) continue;
    for (const lid of run.learningTokenIds) {
      const counterparts = hoveredCounterpartIds("learning", lid, data.alignments);
      for (const nid of counterparts.native) nativeIds.add(nid);
    }
  }
  return nativeIds;
}

export function buildBreakdownAnkiCards(
  selectedIds: ReadonlySet<number>,
  data: InlineBreakdownData,
  options: {
    originalText: string;
    translationText?: string | null;
    language?: string | null;
    labels: { definition: string; context: string };
  },
): Array<{ segmentId: number; card: AnkiCardInput }> {
  const original = options.originalText.trim();
  const translation = options.translationText?.trim() ?? "";
  const context = translation ? `${original}\n${translation}` : original;
  const cards: Array<{ segmentId: number; card: AnkiCardInput }> = [];

  for (const run of data.originalRuns) {
    if (run.kind !== "segment" || !selectedIds.has(run.id)) continue;
    const term = run.segment.text.trim();
    if (!term) continue;
    const role = run.segment.role.trim();
    const explanation = run.segment.explanation.trim();
    const definition = role && explanation
      ? `[${role}] ${explanation}`
      : explanation || role || term;
    cards.push({
      segmentId: run.id,
      card: {
        term,
        reading: run.segment.reading?.trim() || null,
        definition,
        context,
        dictionary: null,
        language: options.language ?? null,
        labels: options.labels,
      },
    });
  }

  return cards;
}
