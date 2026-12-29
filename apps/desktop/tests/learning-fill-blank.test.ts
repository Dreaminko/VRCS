import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import type { TestContext } from "node:test";

import {
  applyNativeTokenSelection,
  beginEditingManualNative,
  buildBlankedSentence,
  buildLocalPrepareFallback,
  cancelManualNativeEdit,
  commitManualNativeDraft,
  createInitialManualNativeState,
  formatFillBlankDraft,
  highlightedNativeIds,
  hoveredCounterpartIds,
  matchSpansToTokenIds,
  pickRandomBlankIds,
  resolveFillBlankSelectionState,
  selectedSpansFromTokenIds,
  shouldShowManualNativeInput,
  shuffleFillBlankCardData,
  toggleLearningToken,
  toggleNativeToken,
  toggleNativeTranslationBlock,
  tokenizeSentenceLocally,
  updateManualNativeDraft,
} from "../src/learning/fill-blank.ts";
import {
  DEFAULT_FILL_BLANK_PREFERENCES,
  learningPreferencesSnapshot,
  readFillBlankPreferences,
  updateFillBlankPreferences,
} from "../src/learning/preferences.ts";
import type { FillBlankCardData, FillBlankSectionLabels } from "../src/learning/types.ts";

const labels: FillBlankSectionLabels = {
  sentence_and_translation: "Sentence & Translation",
  full_translation: "Full Translation",
  correct_answer: "Correct Answer",
  vocabulary_breakdown: "Vocabulary Breakdown",
  grammar_suffix_notes: "Grammar & Suffix Notes",
};

function mockWindow(t: TestContext) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  let saved: string | null = null;
  const target = Object.assign(new EventTarget(), {
    localStorage: {
      getItem: () => saved,
      setItem: (_key: string, value: string) => { saved = value; },
    },
  });
  Object.defineProperty(globalThis, "window", { configurable: true, value: target });
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  });
  return target;
}

test("tokenizes KO, JA, ZH, EN sentences and maps surrogate-pair code points accurately", () => {
  const korean = "고양이는 우주선 안에 넣어진 후 우주로 갔다.";
  const koTokens = tokenizeSentenceLocally(korean, "ko");
  assert.equal(koTokens.map((t) => t.text).join(""), korean);
  assert.ok(koTokens.some((t) => t.selectable && t.text === "우주선"));
  assert.ok(!koTokens.at(-1)!.selectable);

  const japanese = "猫が魚を食べる。";
  const jaTokens = tokenizeSentenceLocally(japanese, "ja");
  assert.equal(jaTokens.map((t) => t.text).join(""), japanese);
  assert.ok(jaTokens.filter((t) => t.selectable).length >= 3);

  const emojiSentence = "🚀 우주선 갔다!";
  const emojiTokens = tokenizeSentenceLocally(emojiSentence, "ko");
  const spaceship = emojiTokens.find((t) => t.text === "우주선")!;
  // 🚀 is 1 Unicode code point (2 UTF-16 code units), plus space = char index 2.
  assert.equal(spaceship.start, 2);
  assert.equal(spaceship.end, 5);
  assert.equal(
    buildBlankedSentence(emojiSentence, [{ start: spaceship.start, end: spaceship.end, text: spaceship.text }]),
    "🚀 ____ 갔다!",
  );
});

test("supports bidirectional many-to-many clicking and preserves Learning order", () => {
  const learning = "고양이는 우주선 안에 넣어진 후 우주로 갔다.";
  const native = "The cat went to outer space after being put in a spaceship.";
  const lTokens = tokenizeSentenceLocally(learning, "ko");
  const nTokens = tokenizeSentenceLocally(native, "en");
  const idOf = (tokens: typeof lTokens, word: string) => tokens.find((t) => t.text === word)!.id;

  const alignments = [
    { learning_ids: [idOf(lTokens, "우주선")], native_ids: [idOf(nTokens, "spaceship")] },
    { learning_ids: [idOf(lTokens, "넣어진")], native_ids: [idOf(nTokens, "being"), idOf(nTokens, "put")] },
    { learning_ids: [idOf(lTokens, "갔다")], native_ids: [idOf(nTokens, "went")] },
  ];

  let selected = new Set<number>();
  // Click English words in English order: went -> put -> spaceship
  for (const enWord of ["went", "put", "spaceship"]) {
    const res = toggleNativeToken(selected, idOf(nTokens, enWord), alignments, lTokens);
    assert.equal(res.aligned, true);
    selected = res.nextLearningIds;
  }

  const spans = selectedSpansFromTokenIds(selected, lTokens);
  assert.deepEqual(spans.map((s) => s.text), ["우주선", "넣어진", "갔다"]);
  assert.equal(buildBlankedSentence(learning, spans), "고양이는 ____ 안에 ____ 후 우주로 ____.");

  const syncedNative = highlightedNativeIds(selected, alignments);
  assert.ok(syncedNative.has(idOf(nTokens, "being")));
  assert.ok(syncedNative.has(idOf(nTokens, "put")));

  const hovered = hoveredCounterpartIds("native", idOf(nTokens, "put"), alignments);
  assert.ok(hovered.learning.has(idOf(lTokens, "넣어진")));

  // Clicking unmapped Native token falls back to aligned: false
  const unmapped = toggleNativeToken(selected, idOf(nTokens, "cat"), alignments, lTokens);
  assert.equal(unmapped.aligned, false);

  // Clicking a Learning token directly toggles it off
  selected = toggleLearningToken(selected, idOf(lTokens, "넣어진"), lTokens);
  assert.deepEqual(
    selectedSpansFromTokenIds(selected, lTokens).map((s) => s.text),
    ["우주선", "갔다"],
  );
});

test("random selection picks selectable words and re-rolls", () => {
  const tokens = tokenizeSentenceLocally("고양이는 우주선 안에 넣어진 후 우주로 갔다.", "ko");
  const first = pickRandomBlankIds(tokens, new Set(), () => 0.15);
  assert.ok(first.size >= 1);
  for (const id of first) {
    assert.equal(tokens.find((t) => t.id === id)?.selectable, true);
  }
  const matched = matchSpansToTokenIds(selectedSpansFromTokenIds(first, tokens), tokens);
  assert.deepEqual(matched, first);
});

test("local fallback reuses fresh word-for-word breakdown segments when available", () => {
  const prepared = buildLocalPrepareFallback(
    {
      source_translation: "The cat eats fish.",
      analysis_stale: false,
      analysis: {
        task_type: "word_for_word_breakdown",
        summary: "Summary",
        sentence_translation: "The cat eats fish.",
        segments: [
          { text: "猫が", role: "subject", explanation: "cat" },
          { text: "食べてます", role: "predicate", explanation: "is eating" },
        ],
        grammar_points: [],
        uncertainties: [],
        examples: [],
        confidence: "high",
        provider: "test",
        model: "test",
        prompt_version: "learning-v6",
      },
    },
    "猫が食べてます",
    "",
    "ja",
    "en",
  );
  assert.deepEqual(
    prepared.learning_tokens.filter((t) => t.selectable).map((t) => t.text),
    ["猫が", "食べてます"],
  );
});

test("formats FillBlankCardData, toggles native front, and shuffles choices consistently", () => {
  const sentence = "고양이는 우주선 안에 넣어진 후 우주로 갔다.";
  const tokens = tokenizeSentenceLocally(sentence, "ko");
  const spans = selectedSpansFromTokenIds(
    new Set(
      ["우주선", "넣어진", "갔다"].map((w) => tokens.find((t) => t.text === w)!.id),
    ),
    tokens,
  );
  const data: FillBlankCardData = {
    learning_sentence: sentence,
    native_sentence: "The cat went to outer space after being put in a spaceship.",
    blanks: spans,
    include_native_on_front: false,
    choices: [
      ["개", "소방 호스", "핀란드"],
      ["우주선", "넣어진", "갔다"],
      ["수건", "고추", "숟가락"],
      ["있었다", "스피커", "컵"],
    ],
    correct_choice_index: 1,
    vocabulary_breakdown: [{ text: "우주선", meaning: "Spaceship" }],
    grammar_notes: [
      {
        target: "넣어진",
        base_form: "넣어지다",
        parts: [{ segment: "넣-", explanation: "Verb stem, to put." }],
      },
    ],
  };

  const frontMinimal = formatFillBlankDraft(data, labels, { language: "ko" });
  assert.ok(!frontMinimal.term.includes("The cat went"));
  assert.ok(frontMinimal.term.startsWith("고양이는 ____ 안에 ____ 후 우주로 ____."));
  assert.ok(frontMinimal.definition.includes("【Correct Answer】\n#2. 우주선, 넣어진, 갔다."));
  assert.ok(frontMinimal.definition.includes("【Grammar & Suffix Notes】\n넣어진 (from 넣어지다):\n- 넣-: Verb stem, to put."));

  const frontWithNative = formatFillBlankDraft(
    { ...data, include_native_on_front: true },
    labels,
    { language: "ko" },
  );
  assert.ok(frontWithNative.term.includes("【Full Translation】\nThe cat went"));

  const shuffled = shuffleFillBlankCardData(data, () => 0.25);
  assert.deepEqual(shuffled.choices[shuffled.correct_choice_index], ["우주선", "넣어진", "갔다"]);
  const shuffledDraft = formatFillBlankDraft(shuffled, labels, { language: "ko" });
  assert.ok(
    shuffledDraft.definition.includes(`#${shuffled.correct_choice_index + 1}. 우주선, 넣어진, 갔다.`),
  );

  // Fallback helper toggles native block cleanly without fill_blank metadata.
  const baseTerm = "고양이는 ____ 안에 ____ 후 우주로 ____.\n\n1. 우주선, 넣어진, 갔다";
  const added = toggleNativeTranslationBlock(
    baseTerm,
    "The cat went to outer space after being put in a spaceship.",
    "Full Translation",
    true,
  );
  assert.equal(
    added,
    "고양이는 ____ 안에 ____ 후 우주로 ____.\n\n【Full Translation】\nThe cat went to outer space after being put in a spaceship.\n\n1. 우주선, 넣어진, 갔다",
  );
  assert.equal(
    toggleNativeTranslationBlock(added, "", "Full Translation", false),
    baseTerm,
  );
});

test("persists fillBlank preferences with clamped choice counts and default off front native", (t) => {
  mockWindow(t);
  assert.deepEqual(readFillBlankPreferences(learningPreferencesSnapshot()), DEFAULT_FILL_BLANK_PREFERENCES);
  updateFillBlankPreferences(() => ({ includeNativeOnFront: true, choiceCount: 12 }));
  assert.deepEqual(readFillBlankPreferences(learningPreferencesSnapshot()), {
    includeNativeOnFront: true,
    choiceCount: 8,
  });
  updateFillBlankPreferences(() => ({ includeNativeOnFront: false, choiceCount: 0 }));
  assert.deepEqual(readFillBlankPreferences(learningPreferencesSnapshot()), {
    includeNativeOnFront: false,
    choiceCount: 1,
  });
});

test("local fallback ignores mismatched source_translation_language", () => {
  const prepared = buildLocalPrepareFallback(
    {
      source_translation: "어떻게 하는지 찾아내라.",
      source_language: "en",
      source_translation_language: "ko",
      analysis_stale: false,
      analysis: null,
    },
    "Figure out how to do it.",
    "",
    "en",
    "en",
  );
  assert.equal(prepared.native_sentence, "");
  assert.deepEqual(prepared.native_tokens, []);
});

test("manual native translation state keeps input mounted while typing and switches cleanly on commit and re-edit", () => {
  const item = {
    source_translation: null,
    source_language: "ja",
    source_translation_language: null,
    analysis_stale: false,
    analysis: null,
  };

  let state = createInitialManualNativeState();
  assert.equal(shouldShowManualNativeInput(state, 0), true);

  // Typing character by character updates draft only and never commits prematurely.
  for (const partial of ["T", "Th", "The cat sleeps quietly."]) {
    state = updateManualNativeDraft(state, partial);
    assert.equal(state.draft, partial);
    assert.equal(state.committed, "");
    assert.equal(state.editing, true);

    const prepared = buildLocalPrepareFallback(item, "猫が静かに眠る。", state.committed, "ja", "en");
    assert.equal(prepared.native_tokens.length, 0);
    assert.equal(shouldShowManualNativeInput(state, prepared.native_tokens.length), true);
  }

  // Committing trims the draft, updates committed text, and switches to token chips.
  const firstCommit = commitManualNativeDraft(updateManualNativeDraft(state, "  The cat sleeps quietly.  "));
  assert.equal(firstCommit.committedChanged, true);
  state = firstCommit.next;
  assert.deepEqual(state, {
    draft: "The cat sleeps quietly.",
    committed: "The cat sleeps quietly.",
    editing: false,
  });

  const preparedAfterCommit = buildLocalPrepareFallback(item, "猫が静かに眠る。", state.committed, "ja", "en");
  assert.ok(preparedAfterCommit.native_tokens.length > 0);
  assert.equal(shouldShowManualNativeInput(state, preparedAfterCommit.native_tokens.length), false);

  // Re-editing opens the input even though native tokens already exist.
  state = beginEditingManualNative(state, preparedAfterCommit.native_sentence);
  assert.equal(state.editing, true);
  assert.equal(state.draft, "The cat sleeps quietly.");
  assert.equal(shouldShowManualNativeInput(state, preparedAfterCommit.native_tokens.length), true);

  // Canceling restores the previously committed value and returns to token chips.
  state = updateManualNativeDraft(state, "Unsaved change");
  state = cancelManualNativeEdit(state);
  assert.deepEqual(state, {
    draft: "The cat sleeps quietly.",
    committed: "The cat sleeps quietly.",
    editing: false,
  });
  assert.equal(shouldShowManualNativeInput(state, preparedAfterCommit.native_tokens.length), false);

  // Re-committing unchanged text reports committedChanged = false.
  const noopCommit = commitManualNativeDraft(state);
  assert.equal(noopCommit.committedChanged, false);
});

test("blocks offline native token selection, clears stale pending native text, and computes canGenerate accurately", () => {
  const learning = "고양이는 우주선 안에 넣어진 후 우주로 갔다.";
  const native = "The cat went to outer space after being put in a spaceship.";
  const lTokens = tokenizeSentenceLocally(learning, "ko");
  const nTokens = tokenizeSentenceLocally(native, "en");
  const idOf = (tokens: typeof lTokens, word: string) => tokens.find((t) => t.text === word)!.id;
  const alignments = [
    { learning_ids: [idOf(lTokens, "우주선")], native_ids: [idOf(nTokens, "spaceship")] },
  ];

  // Offline: native selection is blocked and stale pendingNativeTexts are cleared.
  const offlineClick = applyNativeTokenSelection({
    canUseAi: false,
    selectedLearningIds: new Set(),
    pendingNativeTexts: ["cat"],
    nativeTokenId: idOf(nTokens, "spaceship"),
    nativeTokenText: "spaceship",
    alignments,
    learningTokens: lTokens,
  });
  assert.equal(offlineClick.blocked, true);
  assert.equal(offlineClick.aligned, false);
  assert.equal(offlineClick.nextLearningIds.size, 0);
  assert.deepEqual(offlineClick.nextPendingNativeTexts, []);

  // Offline summary: stale pending native text never enables canGenerate or pending preview.
  assert.deepEqual(
    resolveFillBlankSelectionState({
      canUseAi: false,
      selectedBlankCount: 0,
      pendingNativeTexts: ["cat"],
    }),
    {
      canSelectNative: false,
      selectedNativeTexts: [],
      showPendingNativePreview: false,
      canGenerate: false,
    },
  );

  // Offline summary: selecting a learning-side blank enables canGenerate while keeping native read-only.
  assert.deepEqual(
    resolveFillBlankSelectionState({
      canUseAi: false,
      selectedBlankCount: 1,
      pendingNativeTexts: ["cat"],
    }),
    {
      canSelectNative: false,
      selectedNativeTexts: [],
      showPendingNativePreview: false,
      canGenerate: true,
    },
  );

  // Online: aligned native click updates learning IDs; unaligned native click toggles pendingNativeTexts.
  const onlineAligned = applyNativeTokenSelection({
    canUseAi: true,
    selectedLearningIds: new Set(),
    pendingNativeTexts: [],
    nativeTokenId: idOf(nTokens, "spaceship"),
    nativeTokenText: "spaceship",
    alignments,
    learningTokens: lTokens,
  });
  assert.equal(onlineAligned.blocked, false);
  assert.equal(onlineAligned.aligned, true);
  assert.ok(onlineAligned.nextLearningIds.has(idOf(lTokens, "우주선")));

  const onlinePending = applyNativeTokenSelection({
    canUseAi: true,
    selectedLearningIds: new Set(),
    pendingNativeTexts: [],
    nativeTokenId: idOf(nTokens, "cat"),
    nativeTokenText: "cat",
    alignments: [],
    learningTokens: lTokens,
  });
  assert.equal(onlinePending.blocked, false);
  assert.equal(onlinePending.aligned, false);
  assert.deepEqual(onlinePending.nextPendingNativeTexts, ["cat"]);

  // Online summary: pending native text enables canGenerate and shows pending preview when no blanks selected.
  assert.deepEqual(
    resolveFillBlankSelectionState({
      canUseAi: true,
      selectedBlankCount: 0,
      pendingNativeTexts: onlinePending.nextPendingNativeTexts,
    }),
    {
      canSelectNative: true,
      selectedNativeTexts: ["cat"],
      showPendingNativePreview: true,
      canGenerate: true,
    },
  );

  // Online summary: once a learning blank is selected, pending preview hides while canGenerate stays true.
  assert.deepEqual(
    resolveFillBlankSelectionState({
      canUseAi: true,
      selectedBlankCount: 1,
      pendingNativeTexts: onlinePending.nextPendingNativeTexts,
    }),
    {
      canSelectNative: true,
      selectedNativeTexts: ["cat"],
      showPendingNativePreview: false,
      canGenerate: true,
    },
  );
});

test("FillBlankBuilder uses a multi-line textarea that stretches to match the learning lane height", () => {
  const componentSource = readFileSync(
    new URL("../src/learning/components/FillBlankBuilder.tsx", import.meta.url),
    "utf8",
  );
  const cssSource = readFileSync(
    new URL("../src/styles/layout/learning-workspace.css", import.meta.url),
    "utf8",
  );

  assert.match(
    componentSource,
    /className="learning-field learning-fill-blank-native-field"[\s\S]*?<textarea\b/,
    "FillBlankBuilder manual native editor should render a multi-line <textarea>",
  );
  assert.doesNotMatch(
    componentSource,
    /className="learning-field[^"]*"[\s\S]*?<input\b[\s\S]*?manualNativeInputRef/,
    "FillBlankBuilder manual native editor should not use a single-line <input>",
  );
  assert.match(
    cssSource,
    /\.learning-fill-blank-lane\s*\{[^}]*display:\s*flex;[^}]*flex-direction:\s*column;/,
    ".learning-fill-blank-lane should use column flex layout so the editor fills remaining lane height",
  );
  assert.match(
    cssSource,
    /\.learning-field\.learning-fill-blank-native-field\s+textarea\s*\{[^}]*flex:\s*1\s+0\s+auto;[^}]*min-height:\s*\d+px;/,
    ".learning-fill-blank-native-field textarea should grow to match lane height while maintaining a multi-line min-height",
  );
});

