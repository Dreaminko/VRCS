import assert from "node:assert/strict";
import test from "node:test";

import {
  buildBreakdownAnkiCards,
  buildInlineBreakdown,
  resolveBreakdownHover,
  selectedNativeIdsForBreakdown,
  toggleBreakdownSelection,
} from "../src/subtitles/inline-breakdown.ts";
import {
  combineSubtitleText,
  MAX_CACHED_QUICK_ANALYSES,
  mergeInlineBreakdownFields,
  pruneQuickAnalyses,
  subtitleCopyText,
  subtitleSelectionCopyText,
  type SubtitleQuickAnalysis,
} from "../src/subtitles/subtitle-actions.ts";
import { releaseSelectionRange } from "../src/shared/lib/selection-text.ts";
import type { Subtitle } from "../src/subtitles/types.ts";

test("builds concise subtitle clipboard payloads", () => {
  assert.equal(subtitleCopyText("  原文  ", null, "original"), "原文");
  assert.equal(subtitleCopyText("原文", "  translation  ", "translation"), "translation");
  assert.equal(subtitleCopyText("原文", "translation", "bilingual"), "原文\ntranslation");
  assert.equal(subtitleCopyText("原文", null, "bilingual"), "原文");
});

test("combines selected subtitle fragments in chronological order", () => {
  const subtitles = [
    subtitle({ id: 2, text: "go home.", created_at: "2026-01-01T00:00:02Z" }),
    subtitle({ id: 1, text: "I want to", created_at: "2026-01-01T00:00:01Z" }),
  ];
  assert.equal(combineSubtitleText(subtitles), "I want to go home.");
  assert.equal(subtitleSelectionCopyText(subtitles, "original"), "I want to go home.");
});

test("combines compact scripts without spaces and preserves speaker boundaries", () => {
  assert.equal(combineSubtitleText([
    subtitle({ id: 1, text: "今日は", language: "ja", created_at: "2026-01-01T00:00:01Z" }),
    subtitle({ id: 2, text: "いい天気です。", language: "ja", created_at: "2026-01-01T00:00:02Z" }),
  ]), "今日はいい天気です。");
  assert.equal(combineSubtitleText([
    subtitle({ id: 1, text: "hello", source: "speaker", created_at: "2026-01-01T00:00:01Z" }),
    subtitle({ id: 2, text: "hi", source: "microphone", created_at: "2026-01-01T00:00:02Z" }),
  ]), "hello\nhi");
});

function subtitle(overrides: Partial<Subtitle>): Subtitle {
  return {
    id: 1,
    text: "text",
    language: "en",
    started_at: null,
    ended_at: null,
    created_at: "2026-01-01T00:00:00Z",
    source: "speaker",
    translations: [],
    ...overrides,
  };
}


test("copies a shared translation once with its complete source context", () => {
  const translation = {
    text: "你好，最近怎么样？", source_language: "en", target_language: "zh-Hans",
    provider: "openai" as const, model: null, created_at: "2026-01-01T00:00:00Z",
    source_group: { subtitle_ids: [1, 2], text: "Hello. How are you?" },
  };
  const first = subtitle({ id: 1, text: "Hello.", translations: [translation] });
  const second = subtitle({ id: 2, text: "How are you?", translations: [translation] });
  assert.equal(subtitleSelectionCopyText([first, second], "translation"), translation.text);
  assert.equal(subtitleSelectionCopyText([second], "bilingual"), `${translation.source_group.text}\n${translation.text}`);
  assert.equal(subtitleSelectionCopyText([second], "original"), second.text);
});

test("builds inline breakdown runs preserving whitespace and matching segments sequentially", () => {
  const data = buildInlineBreakdown(
    "  今日は いい天気。 ",
    [
      { text: "今日は", reading: "きょうは", role: "topic", explanation: "今天" },
      { text: "いい", reading: null, role: "adj", explanation: "好" },
      { text: "天気", reading: "てんき", role: "noun", explanation: "天气" },
    ],
  );
  assert.ok(data);
  assert.deepEqual(
    data.originalRuns.map((run) => run.text),
    ["  ", "今日は", " ", "いい", "天気", "。 "],
  );
  assert.equal(data.translationRuns, null);
});

test("resolves bidirectional semantic hover between original segments and translation tokens", () => {
  const data = buildInlineBreakdown(
    "今日は いい天気",
    [
      { text: "今日は", reading: "きょうは", role: "topic", explanation: "今天" },
      { text: "いい", reading: null, role: "adj", explanation: "好" },
      { text: "天気", reading: "てんき", role: "noun", explanation: "天气" },
    ],
    "今天天气不错",
    {
      learning_sentence: "今日は いい天気",
      native_sentence: "今天天气不错",
      learning_tokens: [
        { id: 0, text: "今日は", start: 0, end: 3, selectable: true, is_content: true },
        { id: 1, text: " ", start: 3, end: 4, selectable: false, is_content: false },
        { id: 2, text: "いい", start: 4, end: 6, selectable: true, is_content: true },
        { id: 3, text: "天気", start: 6, end: 8, selectable: true, is_content: true },
      ],
      native_tokens: [
        { id: 0, text: "今天", start: 0, end: 2, selectable: true, is_content: true },
        { id: 1, text: "天气", start: 2, end: 4, selectable: true, is_content: true },
        { id: 2, text: "不错", start: 4, end: 6, selectable: true, is_content: true },
      ],
      alignments: [
        { learning_ids: [0], native_ids: [0] },
        { learning_ids: [2, 3], native_ids: [1, 2] },
      ],
      provider: "openai",
      model: "gpt-test",
      prompt_version: "v1",
    },
  );
  assert.ok(data?.translationRuns);

  const fromOriginal = resolveBreakdownHover({ side: "original", segmentId: 1 }, data);
  assert.deepEqual([...fromOriginal.hoveredOriginalIds], [1]);
  assert.deepEqual([...fromOriginal.alignedOriginalIds], [2]);
  assert.deepEqual([...fromOriginal.alignedNativeIds], [1, 2]);
  assert.equal(fromOriginal.tooltipSegments[0]?.text, "いい");

  const fromTranslation = resolveBreakdownHover({ side: "translation", nativeId: 1 }, data);
  assert.deepEqual([...fromTranslation.hoveredNativeIds], [1]);
  assert.deepEqual([...fromTranslation.alignedNativeIds], [2]);
  assert.deepEqual([...fromTranslation.alignedOriginalIds], [1, 2]);
  assert.deepEqual(fromTranslation.tooltipSegments.map((seg) => seg.text), ["いい", "天気"]);
});

test("toggles breakdown word selection directly and via aligned translation tokens", () => {
  const data = buildInlineBreakdown(
    "今日は いい天気",
    [
      { text: "今日は", reading: "きょうは", role: "topic", explanation: "今天" },
      { text: "いい", reading: null, role: "adj", explanation: "好" },
      { text: "天気", reading: "てんき", role: "noun", explanation: "天气" },
    ],
    "今天天气不错",
    {
      learning_sentence: "今日は いい天気",
      native_sentence: "今天天气不错",
      learning_tokens: [
        { id: 0, text: "今日は", start: 0, end: 3, selectable: true, is_content: true },
        { id: 1, text: " ", start: 3, end: 4, selectable: false, is_content: false },
        { id: 2, text: "いい", start: 4, end: 6, selectable: true, is_content: true },
        { id: 3, text: "天気", start: 6, end: 8, selectable: true, is_content: true },
      ],
      native_tokens: [
        { id: 0, text: "今天", start: 0, end: 2, selectable: true, is_content: true },
        { id: 1, text: "天气", start: 2, end: 4, selectable: true, is_content: true },
        { id: 2, text: "不错", start: 4, end: 6, selectable: true, is_content: true },
      ],
      alignments: [
        { learning_ids: [0], native_ids: [0] },
        { learning_ids: [2, 3], native_ids: [1, 2] },
      ],
      provider: "openai",
      model: "gpt-test",
      prompt_version: "v1",
    },
  )!;

  let selected = toggleBreakdownSelection(new Set(), { side: "original", segmentId: 0 }, data);
  assert.deepEqual([...selected], [0]);
  assert.deepEqual([...selectedNativeIdsForBreakdown(selected, data)], [0]);

  selected = toggleBreakdownSelection(selected, { side: "translation", nativeId: 1 }, data);
  assert.deepEqual([...selected], [0, 1, 2]);
  assert.deepEqual([...selectedNativeIdsForBreakdown(selected, data)], [0, 1, 2]);

  selected = toggleBreakdownSelection(selected, { side: "translation", nativeId: 1 }, data);
  assert.deepEqual([...selected], [0]);
});

test("builds one independent Anki vocabulary card per selected breakdown word", () => {
  const data = buildInlineBreakdown(
    "今日は いい天気",
    [
      { text: "今日は", reading: "きょうは", role: "topic", explanation: "今天" },
      { text: "いい", reading: null, role: "adj", explanation: "好" },
      { text: "天気", reading: "てんき", role: "noun", explanation: "天气" },
    ],
  )!;

  const cards = buildBreakdownAnkiCards(new Set([2, 0]), data, {
    originalText: "今日は いい天気",
    translationText: "今天天气不错",
    language: "ja",
    labels: { definition: "Definition", context: "Context" },
  });

  assert.equal(cards.length, 2);
  assert.equal(cards[0]?.segmentId, 0);
  assert.deepEqual(cards[0]?.card, {
    term: "今日は",
    reading: "きょうは",
    definition: "[topic] 今天",
    context: "今日は いい天気\n今天天气不错",
    dictionary: null,
    language: "ja",
    labels: { definition: "Definition", context: "Context" },
  });
  assert.equal(cards[1]?.segmentId, 2);
  assert.equal(cards[1]?.card.term, "天気");
  assert.equal(cards[1]?.card.definition, "[noun] 天气");
});

test("mergeInlineBreakdownFields replaces inline segments for inline sentence analysis while preserving prior breakdown for popover analysis", () => {
  const breakdownSegments = [
    { text: "今日は", reading: "きょうは", role: "topic", explanation: "今天" },
    { text: "いい", reading: null, role: "adj", explanation: "好" },
    { text: "天気", reading: "てんき", role: "noun", explanation: "天气" },
  ];
  const sentenceSegments = [
    { text: "今日は", reading: "きょうは", role: "话题", explanation: "今天" },
    { text: "いい天気", reading: "いいてんき", role: "谓语", explanation: "好天气" },
  ];
  const makeAnalysis = (
    task_type: "word_for_word_breakdown" | "sentence_analysis",
    segments: typeof breakdownSegments,
  ) => ({
    task_type,
    summary: "summary",
    segments,
    grammar_points: [],
    uncertainties: [],
    examples: [],
    confidence: "high" as const,
    provider: "openai",
    model: "gpt-test",
    prompt_version: "v1",
  });

  const breakdownMerged = mergeInlineBreakdownFields(
    undefined,
    makeAnalysis("word_for_word_breakdown", breakdownSegments),
  );
  assert.equal(breakdownMerged.inlineBreakdownReady, true);
  assert.deepEqual(breakdownMerged.inlineSegments, breakdownSegments);

  const previousEntry: SubtitleQuickAnalysis = {
    key: "subtitle:1",
    anchorSubtitleId: 1,
    sourceText: "今日はいい天気",
    itemId: 10,
    status: "completed",
    taskType: "word_for_word_breakdown",
    analysis: makeAnalysis("word_for_word_breakdown", breakdownSegments),
    error: "",
    ...breakdownMerged,
  };

  const popoverSentenceMerged = mergeInlineBreakdownFields(
    previousEntry,
    makeAnalysis("sentence_analysis", sentenceSegments),
    false,
  );
  assert.equal(popoverSentenceMerged.inlineBreakdownReady, true);
  assert.deepEqual(popoverSentenceMerged.inlineSegments, breakdownSegments);

  const inlineSentenceMerged = mergeInlineBreakdownFields(
    previousEntry,
    makeAnalysis("sentence_analysis", sentenceSegments),
    true,
  );
  assert.equal(inlineSentenceMerged.inlineBreakdownReady, false);
  assert.deepEqual(inlineSentenceMerged.inlineSegments, sentenceSegments);
});

test("pruneQuickAnalyses enforces LRU bound while preserving open and in-flight entries", () => {
  assert.equal(MAX_CACHED_QUICK_ANALYSES, 32);
  const makeEntry = (key: string, status: SubtitleQuickAnalysis["status"] = "completed"): SubtitleQuickAnalysis => ({
    key,
    anchorSubtitleId: 1,
    sourceText: key,
    itemId: 1,
    status,
    taskType: "sentence_analysis",
    analysis: null,
    error: "",
  });

  const entries: Record<string, SubtitleQuickAnalysis> = {
    "subtitle:open": makeEntry("subtitle:open", "completed"),
    "subtitle:busy": makeEntry("subtitle:busy", "analyzing"),
    "subtitle:old-1": makeEntry("subtitle:old-1", "completed"),
    "subtitle:old-2": makeEntry("subtitle:old-2", "error"),
    "subtitle:recent": makeEntry("subtitle:recent", "completed"),
  };
  const pruned = pruneQuickAnalyses(entries, "subtitle:open", 3);
  assert.deepEqual(Object.keys(pruned), [
    "subtitle:open",
    "subtitle:busy",
    "subtitle:recent",
  ]);
});

test("releaseSelectionRange collapses cloned range onto documentElement to release detached nodes", () => {
  const prevDocument = globalThis.document;
  const docEl = { nodeType: 1 };
  let startTarget: unknown = null;
  let startOffset = -1;
  let collapsedToStart = false;
  (globalThis as unknown as { document: unknown }).document = { documentElement: docEl };
  try {
    releaseSelectionRange({
      setStart(node: Node, offset: number) {
        startTarget = node;
        startOffset = offset;
      },
      collapse(toStart?: boolean) {
        collapsedToStart = Boolean(toStart);
      },
    } as unknown as Range);
    assert.equal(startTarget, docEl);
    assert.equal(startOffset, 0);
    assert.equal(collapsedToStart, true);
  } finally {
    (globalThis as unknown as { document: unknown }).document = prevDocument;
  }
});
