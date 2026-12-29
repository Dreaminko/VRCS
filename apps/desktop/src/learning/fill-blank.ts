import { isSourceTranslationUsable } from "./language-helpers.ts";
import type {
  FillBlankAlignment,
  FillBlankCardData,
  FillBlankPrepareResponse,
  FillBlankSectionLabels,
  FillBlankSpan,
  FillBlankToken,
  LearningCardDraft,
  LearningItem,
} from "./types.ts";

export const MIN_FILL_BLANK_CHOICES = 1;
export const MAX_FILL_BLANK_CHOICES = 8;
export const DEFAULT_FILL_BLANK_CHOICE_COUNT = 4;
export const MAX_FILL_BLANK_BLANKS = 12;
export const FILL_BLANK_PREPARE_DEBOUNCE_MS = 250;

export interface ManualNativeState {
  draft: string;
  committed: string;
  editing: boolean;
}

export function createInitialManualNativeState(): ManualNativeState {
  return { draft: "", committed: "", editing: false };
}

export function updateManualNativeDraft(
  state: ManualNativeState,
  draft: string,
): ManualNativeState {
  return {
    ...state,
    draft,
    editing: true,
  };
}

export function beginEditingManualNative(
  state: ManualNativeState,
  currentNativeSentence: string,
): ManualNativeState {
  return {
    ...state,
    draft: state.committed || currentNativeSentence,
    editing: true,
  };
}

export function commitManualNativeDraft(
  state: ManualNativeState,
): { next: ManualNativeState; committedChanged: boolean } {
  const trimmed = state.draft.trim();
  const committedChanged = trimmed !== state.committed;
  return {
    next: {
      draft: trimmed,
      committed: trimmed,
      editing: false,
    },
    committedChanged,
  };
}

export function cancelManualNativeEdit(
  state: ManualNativeState,
): ManualNativeState {
  return {
    ...state,
    draft: state.committed,
    editing: false,
  };
}

export function shouldShowManualNativeInput(
  state: ManualNativeState,
  nativeTokenCount: number,
): boolean {
  return state.editing || nativeTokenCount === 0;
}

const CARD_TERM_MAX_LENGTH = 5_000;

export function clampFillBlankChoiceCount(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return DEFAULT_FILL_BLANK_CHOICE_COUNT;
  }
  const rounded = Math.round(value);
  return Math.max(MIN_FILL_BLANK_CHOICES, Math.min(MAX_FILL_BLANK_CHOICES, rounded));
}

function buildUtf16ToCharOffsetTable(text: string): number[] {
  const table = new Array<number>(text.length + 1);
  let utf16Index = 0;
  let charIndex = 0;
  for (const ch of text) {
    table[utf16Index] = charIndex;
    utf16Index += ch.length;
    charIndex += 1;
  }
  table[text.length] = charIndex;
  return table;
}

export function tokenizeSentenceLocally(
  text: string,
  language?: string | null,
): FillBlankToken[] {
  if (!text) return [];
  const utf16ToChar = buildUtf16ToCharOffsetTable(text);
  const tokens: FillBlankToken[] = [];

  const SegmenterCtor = (Intl as {
    Segmenter?: new (
      locale?: string,
      options?: { granularity: "word" | "sentence" | "grapheme" },
    ) => {
      segment: (input: string) => Iterable<{ segment: string; index: number; isWordLike?: boolean }>;
    };
  }).Segmenter;

  if (SegmenterCtor) {
    try {
      const segmenter = new SegmenterCtor(language || undefined, { granularity: "word" });
      for (const part of segmenter.segment(text)) {
        const start = utf16ToChar[part.index] ?? Array.from(text.slice(0, part.index)).length;
        const end = utf16ToChar[part.index + part.segment.length]
          ?? (start + Array.from(part.segment).length);
        const selectable = Boolean(part.isWordLike);
        tokens.push({
          id: tokens.length,
          text: part.segment,
          start,
          end,
          selectable,
          is_content: selectable,
        });
      }
      return tokens;
    } catch {
      // Fall through to Unicode regex tokenizer if language tag is rejected.
    }
  }

  const pattern = /([\p{L}\p{N}]+(?:['’-][\p{L}\p{N}]+)*|[^\p{L}\p{N}]+)/gu;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    const segment = match[0];
    const start = utf16ToChar[match.index] ?? Array.from(text.slice(0, match.index)).length;
    const end = utf16ToChar[match.index + segment.length]
      ?? (start + Array.from(segment).length);
    const selectable = /[\p{L}\p{N}]/u.test(segment);
    tokens.push({
      id: tokens.length,
      text: segment,
      start,
      end,
      selectable,
      is_content: selectable,
    });
  }
  return tokens;
}

function tokensFromBreakdownSegments(
  sentence: string,
  segments: readonly { text: string; role: string }[],
): FillBlankToken[] | null {
  if (!sentence || segments.length === 0) return null;
  const chars = Array.from(sentence);
  const utf16ToChar = buildUtf16ToCharOffsetTable(sentence);
  let utf16Cursor = 0;
  let charCursor = 0;
  const tokens: FillBlankToken[] = [];

  for (const segment of segments) {
    const needle = segment.text;
    if (!needle) continue;
    const foundUtf16 = sentence.indexOf(needle, utf16Cursor);
    if (foundUtf16 === -1) continue;
    const matchStart = utf16ToChar[foundUtf16] ?? Array.from(sentence.slice(0, foundUtf16)).length;
    const matchEnd = utf16ToChar[foundUtf16 + needle.length]
      ?? (matchStart + Array.from(needle).length);
    if (matchStart > charCursor) {
      tokens.push({
        id: tokens.length,
        text: chars.slice(charCursor, matchStart).join(""),
        start: charCursor,
        end: matchStart,
        selectable: false,
        is_content: false,
      });
    }
    const selectable = /[\p{L}\p{N}]/u.test(needle);
    const roleLower = segment.role.toLowerCase();
    const isParticle = roleLower.includes("particle")
      || roleLower.includes("punctuation")
      || roleLower.includes("助词")
      || roleLower.includes("助詞");
    tokens.push({
      id: tokens.length,
      text: needle,
      start: matchStart,
      end: matchEnd,
      selectable,
      is_content: selectable && !isParticle,
    });
    utf16Cursor = foundUtf16 + needle.length;
    charCursor = matchEnd;
  }

  if (charCursor < chars.length) {
    tokens.push({
      id: tokens.length,
      text: chars.slice(charCursor).join(""),
      start: charCursor,
      end: chars.length,
      selectable: false,
      is_content: false,
    });
  }
  return tokens.some((token) => token.selectable) ? tokens : null;
}

export function buildLocalPrepareFallback(
  item: Pick<LearningItem, "analysis" | "analysis_stale" | "source_translation"> & {
    source_language?: string | null;
    source_translation_language?: string | null;
  },
  workingText: string,
  nativeText: string,
  speakingLanguage?: string | null,
  explanationLanguage?: string | null,
): FillBlankPrepareResponse {
  const learningSentence = workingText.trim();
  const usableTranslation = !explanationLanguage
    || isSourceTranslationUsable(item, speakingLanguage, explanationLanguage)
    ? item.source_translation?.trim() || ""
    : "";
  const resolvedNative = (
    nativeText.trim()
    || (!item.analysis_stale ? item.analysis?.sentence_translation?.trim() : "")
    || usableTranslation
  );
  const analysisSegments = !item.analysis_stale && item.analysis?.task_type === "word_for_word_breakdown"
    ? item.analysis.segments
    : [];
  const learningTokens = (analysisSegments.length > 0
    ? tokensFromBreakdownSegments(learningSentence, analysisSegments)
    : null) ?? tokenizeSentenceLocally(learningSentence, speakingLanguage);
  const nativeTokens = tokenizeSentenceLocally(resolvedNative, explanationLanguage);
  return {
    learning_sentence: learningSentence,
    native_sentence: resolvedNative,
    learning_tokens: learningTokens,
    native_tokens: nativeTokens,
    alignments: [],
    provider: "local",
    model: "intl-segmenter",
    prompt_version: "local-v1",
  };
}

export function toggleLearningToken(
  selectedIds: ReadonlySet<number>,
  tokenId: number,
  learningTokens: readonly FillBlankToken[],
): Set<number> {
  const token = learningTokens.find((entry) => entry.id === tokenId);
  const next = new Set(selectedIds);
  if (!token?.selectable) return next;
  if (next.has(tokenId)) {
    next.delete(tokenId);
    return next;
  }
  if (next.size >= MAX_FILL_BLANK_BLANKS) return next;
  next.add(tokenId);
  return next;
}

export function toggleNativeToken(
  selectedLearningIds: ReadonlySet<number>,
  nativeTokenId: number,
  alignments: readonly FillBlankAlignment[],
  learningTokens: readonly FillBlankToken[],
): { nextLearningIds: Set<number>; aligned: boolean } {
  const selectableSet = new Set(
    learningTokens.filter((token) => token.selectable).map((token) => token.id),
  );
  const linkedLearningIds = new Set<number>();
  for (const alignment of alignments) {
    if (alignment.native_ids.includes(nativeTokenId)) {
      for (const learningId of alignment.learning_ids) {
        if (selectableSet.has(learningId)) linkedLearningIds.add(learningId);
      }
    }
  }
  if (linkedLearningIds.size === 0) {
    return { nextLearningIds: new Set(selectedLearningIds), aligned: false };
  }
  const next = new Set(selectedLearningIds);
  const allSelected = Array.from(linkedLearningIds).every((id) => next.has(id));
  if (allSelected) {
    for (const id of linkedLearningIds) next.delete(id);
  } else {
    for (const id of linkedLearningIds) {
      if (next.size >= MAX_FILL_BLANK_BLANKS) break;
      next.add(id);
    }
  }
  return { nextLearningIds: next, aligned: true };
}

export interface FillBlankSelectionSummary {
  canSelectNative: boolean;
  selectedNativeTexts: string[];
  showPendingNativePreview: boolean;
  canGenerate: boolean;
}

export function resolveFillBlankSelectionState({
  canUseAi,
  selectedBlankCount,
  pendingNativeTexts,
}: {
  canUseAi: boolean;
  selectedBlankCount: number;
  pendingNativeTexts: readonly string[];
}): FillBlankSelectionSummary {
  const canSelectNative = canUseAi;
  const selectedNativeTexts = canSelectNative ? [...pendingNativeTexts] : [];
  return {
    canSelectNative,
    selectedNativeTexts,
    showPendingNativePreview: canSelectNative && selectedBlankCount === 0 && selectedNativeTexts.length > 0,
    canGenerate: selectedBlankCount > 0 || (canSelectNative && selectedNativeTexts.length > 0),
  };
}

export function applyNativeTokenSelection({
  canUseAi,
  selectedLearningIds,
  pendingNativeTexts,
  nativeTokenId,
  nativeTokenText,
  alignments,
  learningTokens,
}: {
  canUseAi: boolean;
  selectedLearningIds: ReadonlySet<number>;
  pendingNativeTexts: readonly string[];
  nativeTokenId: number;
  nativeTokenText: string;
  alignments: readonly FillBlankAlignment[];
  learningTokens: readonly FillBlankToken[];
}): {
  nextLearningIds: Set<number>;
  nextPendingNativeTexts: string[];
  aligned: boolean;
  blocked: boolean;
} {
  if (!canUseAi) {
    return {
      nextLearningIds: new Set(selectedLearningIds),
      nextPendingNativeTexts: [],
      aligned: false,
      blocked: true,
    };
  }
  const result = toggleNativeToken(
    selectedLearningIds,
    nativeTokenId,
    alignments,
    learningTokens,
  );
  if (result.aligned) {
    return {
      nextLearningIds: result.nextLearningIds,
      nextPendingNativeTexts: [...pendingNativeTexts],
      aligned: true,
      blocked: false,
    };
  }
  const nextPendingNativeTexts = pendingNativeTexts.includes(nativeTokenText)
    ? pendingNativeTexts.filter((entry) => entry !== nativeTokenText)
    : [...pendingNativeTexts, nativeTokenText];
  return {
    nextLearningIds: result.nextLearningIds,
    nextPendingNativeTexts,
    aligned: false,
    blocked: false,
  };
}

export function highlightedNativeIds(
  selectedLearningIds: ReadonlySet<number>,
  alignments: readonly FillBlankAlignment[],
): Set<number> {
  const result = new Set<number>();
  if (selectedLearningIds.size === 0) return result;
  for (const alignment of alignments) {
    if (alignment.learning_ids.some((id) => selectedLearningIds.has(id))) {
      for (const nativeId of alignment.native_ids) {
        result.add(nativeId);
      }
    }
  }
  return result;
}

export function hoveredCounterpartIds(
  side: "learning" | "native",
  tokenId: number,
  alignments: readonly FillBlankAlignment[],
): { learning: Set<number>; native: Set<number> } {
  const learning = new Set<number>();
  const native = new Set<number>();
  for (const alignment of alignments) {
    const matches = side === "learning"
      ? alignment.learning_ids.includes(tokenId)
      : alignment.native_ids.includes(tokenId);
    if (!matches) continue;
    for (const id of alignment.learning_ids) learning.add(id);
    for (const id of alignment.native_ids) native.add(id);
  }
  return { learning, native };
}

export function pickRandomBlankIds(
  learningTokens: readonly FillBlankToken[],
  currentIds: ReadonlySet<number>,
  rng: () => number = Math.random,
): Set<number> {
  const contentCandidates = learningTokens.filter((token) => token.selectable && token.is_content);
  const candidates = contentCandidates.length > 0
    ? contentCandidates
    : learningTokens.filter((token) => token.selectable);
  if (candidates.length === 0) return new Set();

  const desiredCount = candidates.length <= 2
    ? 1
    : candidates.length <= 4
      ? Math.min(2, Math.max(1, Math.floor(rng() * 2) + 1))
      : Math.min(3, Math.max(2, Math.floor(rng() * 2) + 2));

  const drawSet = () => {
    const pool = [...candidates];
    for (let i = pool.length - 1; i > 0; i -= 1) {
      const j = Math.floor(rng() * (i + 1));
      [pool[i], pool[j]] = [pool[j]!, pool[i]!];
    }
    return new Set(pool.slice(0, desiredCount).map((token) => token.id));
  };

  let picked = drawSet();
  const sameAsCurrent = (candidate: ReadonlySet<number>) => (
    candidate.size === currentIds.size
    && Array.from(candidate).every((id) => currentIds.has(id))
  );
  for (let attempt = 0; attempt < 4 && sameAsCurrent(picked); attempt += 1) {
    picked = drawSet();
  }
  return picked;
}

export function selectedSpansFromTokenIds(
  selectedIds: ReadonlySet<number>,
  learningTokens: readonly FillBlankToken[],
): FillBlankSpan[] {
  return learningTokens
    .filter((token) => token.selectable && selectedIds.has(token.id))
    .sort((left, right) => left.start - right.start)
    .map((token) => ({ start: token.start, end: token.end, text: token.text }));
}

export function matchSpansToTokenIds(
  spans: readonly FillBlankSpan[],
  learningTokens: readonly FillBlankToken[],
): Set<number> {
  const next = new Set<number>();
  for (const span of spans) {
    const exact = learningTokens.find(
      (token) => token.selectable && token.start === span.start && token.end === span.end,
    );
    if (exact) {
      next.add(exact.id);
      continue;
    }
    const overlapping = learningTokens.filter(
      (token) => token.selectable && token.start < span.end && token.end > span.start,
    );
    for (const token of overlapping) {
      if (next.size < MAX_FILL_BLANK_BLANKS) next.add(token.id);
    }
  }
  return next;
}

export function buildBlankedSentence(
  sentence: string,
  blanks: readonly FillBlankSpan[],
): string {
  if (!sentence || blanks.length === 0) return sentence;
  const chars = Array.from(sentence);
  const sorted = [...blanks].sort((left, right) => left.start - right.start);
  const out: string[] = [];
  let cursor = 0;
  for (const span of sorted) {
    if (span.start < cursor || span.start >= span.end || span.end > chars.length) continue;
    out.push(chars.slice(cursor, span.start).join(""));
    out.push("____");
    cursor = span.end;
  }
  out.push(chars.slice(cursor).join(""));
  return out.join("");
}

export function shuffleFillBlankCardData(
  data: FillBlankCardData,
  rng: () => number = Math.random,
): FillBlankCardData {
  if (data.choices.length <= 1) return data;
  const indexed = data.choices.map((choice, index) => ({
    choice: [...choice],
    isCorrect: index === data.correct_choice_index,
  }));
  const shuffleOnce = () => {
    const arr = indexed.map((entry) => ({ ...entry }));
    for (let i = arr.length - 1; i > 0; i -= 1) {
      const j = Math.floor(rng() * (i + 1));
      [arr[i], arr[j]] = [arr[j]!, arr[i]!];
    }
    return arr;
  };
  let next = shuffleOnce();
  if (next.every((entry, idx) => entry.choice.join("\0") === data.choices[idx]?.join("\0"))) {
    next = shuffleOnce();
  }
  const correctIndex = Math.max(0, next.findIndex((entry) => entry.isCorrect));
  return {
    ...data,
    choices: next.map((entry) => entry.choice),
    correct_choice_index: correctIndex,
  };
}

export function formatFillBlankDraft(
  data: FillBlankCardData,
  labels: FillBlankSectionLabels,
  base: Pick<LearningCardDraft, "template_id" | "dictionary" | "language">,
): LearningCardDraft {
  const blanked = buildBlankedSentence(data.learning_sentence, data.blanks).trim();
  const nativeTrimmed = data.native_sentence.trim();
  const frontBlocks = [blanked];
  if (data.include_native_on_front && nativeTrimmed) {
    frontBlocks.push(`【${labels.full_translation.trim()}】\n${nativeTrimmed}`);
  }
  if (data.choices.length > 0) {
    frontBlocks.push(
      data.choices.map((tuple, idx) => `${idx + 1}. ${tuple.join(", ")}`).join("\n"),
    );
  }
  let term = frontBlocks.join("\n\n");
  if (term.length > CARD_TERM_MAX_LENGTH) {
    term = `${term.slice(0, CARD_TERM_MAX_LENGTH - 1)}…`;
  }

  const backBlocks: string[] = [];
  const sentenceBlock = nativeTrimmed
    ? `【${labels.sentence_and_translation.trim()}】\n${data.learning_sentence.trim()}\n${nativeTrimmed}`
    : `【${labels.sentence_and_translation.trim()}】\n${data.learning_sentence.trim()}`;
  backBlocks.push(sentenceBlock);

  const correctTuple = data.choices[data.correct_choice_index];
  if (correctTuple && correctTuple.length > 0) {
    backBlocks.push(
      `【${labels.correct_answer.trim()}】\n#${data.correct_choice_index + 1}. ${correctTuple.join(", ")}.`,
    );
  }

  if (data.vocabulary_breakdown.length > 0) {
    const lines = data.vocabulary_breakdown.map((entry) => {
      const text = entry.text.trim();
      const meaning = entry.meaning.trim();
      const reading = entry.reading?.trim();
      return reading ? `- ${text} (${reading})：${meaning}` : `- ${text}：${meaning}`;
    });
    backBlocks.push(`【${labels.vocabulary_breakdown.trim()}】\n${lines.join("\n")}`);
  }

  if (data.grammar_notes.length > 0) {
    const grammarLines: string[] = [];
    for (const entry of data.grammar_notes) {
      const target = entry.target.trim();
      if (!target) continue;
      const baseForm = entry.base_form?.trim();
      grammarLines.push(baseForm && baseForm !== target ? `${target} (from ${baseForm}):` : `${target}:`);
      for (const part of entry.parts) {
        const seg = part.segment.trim();
        const exp = part.explanation.trim();
        if (seg && exp) grammarLines.push(`- ${seg}: ${exp}`);
      }
      const summary = entry.summary?.trim();
      if (summary) grammarLines.push(`- ${summary}`);
    }
    if (grammarLines.length > 0) {
      backBlocks.push(`【${labels.grammar_suffix_notes.trim()}】\n${grammarLines.join("\n")}`);
    }
  }

  return {
    card_type: "fill_blank",
    ...(base.template_id ? { template_id: base.template_id } : {}),
    term,
    reading: null,
    definition: backBlocks.join("\n\n"),
    context: "",
    dictionary: base.dictionary ?? null,
    language: base.language ?? null,
    fill_blank: data,
  };
}

export function toggleNativeTranslationBlock(
  term: string,
  nativeSentence: string,
  headingLabel: string,
  include: boolean,
): string {
  const blocks = term
    .replace(/\r\n?/g, "\n")
    .trim()
    .split(/\n\s*\n/)
    .map((block) => block.trim())
    .filter(Boolean);
  if (blocks.length === 0) return term;

  const headingPrefix = `【${headingLabel.trim()}】`;
  const isNativeBlock = (block: string) => (
    block === headingPrefix || block.startsWith(`${headingPrefix}\n`)
  );
  const withoutNative = [
    blocks[0]!,
    ...blocks.slice(1).filter((block) => !isNativeBlock(block)),
  ];

  if (!include) {
    return withoutNative.join("\n\n");
  }
  const nativeTrimmed = nativeSentence.trim();
  if (!nativeTrimmed) {
    return withoutNative.join("\n\n");
  }
  const inserted = [
    withoutNative[0]!,
    `${headingPrefix}\n${nativeTrimmed}`,
    ...withoutNative.slice(1),
  ].join("\n\n");
  return inserted.length > CARD_TERM_MAX_LENGTH
    ? `${inserted.slice(0, CARD_TERM_MAX_LENGTH - 1)}…`
    : inserted;
}
