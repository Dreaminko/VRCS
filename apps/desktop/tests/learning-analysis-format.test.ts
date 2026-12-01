import assert from "node:assert/strict";
import test from "node:test";

import {
  CARD_TERM_MAX_LENGTH,
  DEFAULT_CARD_TEMPLATES,
  appendAnalysisToDraft,
  applyAnalysisLayoutToDraft,
  availableAnalysisSections,
  formatAnalysisForCard,
  moveTemplateBlock,
  type AnalysisFormatLabels,
} from "../src/learning/analysis-format.ts";
import type { LearningAnalysis, LearningCardDraft } from "../src/learning/types.ts";

const labels: AnalysisFormatLabels = {
  sentenceTranslation: "整句翻译",
  meaning: "语境释义",
  summary: "摘要",
  facts: "详情",
  reading: "读音",
  baseForm: "原形",
  partOfSpeech: "词性",
  register: "语域",
  segments: "逐词对照释义",
  grammar: "语法与词缀说明",
  memoryTip: "记忆提示",
  examples: "例句",
};

const analysis: LearningAnalysis = {
  task_type: "word_for_word_breakdown",
  summary: "礼貌请求对方稍等。",
  sentence_translation: "请稍等一下。",
  segments: [
    { text: "ちょっと", reading: "ちょっと", role: "副词", explanation: "稍微" },
    { text: "待って", reading: "まって", role: "动词て形", explanation: "等待" },
  ],
  grammar_points: [
    { form: "〜て", meaning: "连接/请求", note: "接续助词" },
  ],
  uncertainties: [],
  examples: [],
  confidence: "high",
  provider: "openai",
  model: "gpt-test",
  prompt_version: "learning-v4",
};

test("formats selected sections in requested order and guards duplicates and length", () => {
  assert.deepEqual(availableAnalysisSections(analysis), ["sentenceTranslation", "summary", "segments", "grammar"]);

  const ordered = formatAnalysisForCard(analysis, labels, ["grammar", "sentenceTranslation"]);
  assert.equal(ordered, "【语法与词缀说明】\n- 〜て：连接/请求 — 接续助词\n\n【整句翻译】\n请稍等一下。");

  const draft: LearningCardDraft = {
    card_type: "sentence",
    term: "ちょっと待って",
    definition: "请稍等",
    context: "ちょっと待って",
  };

  const backResult = appendAnalysisToDraft(draft, "back", ordered);
  assert.equal(backResult.appended, true);
  assert.equal(backResult.draft.definition, `请稍等\n\n${ordered}`);

  const duplicateResult = appendAnalysisToDraft(backResult.draft, "back", ordered);
  assert.equal(duplicateResult.appended, false);
  assert.equal(duplicateResult.duplicate, true);

  const longNote = "x".repeat(CARD_TERM_MAX_LENGTH);
  const frontResult = appendAnalysisToDraft(draft, "front", longNote);
  assert.equal(frontResult.appended, true);
  assert.equal(frontResult.truncated, true);
  assert.equal(frontResult.draft.term.length, CARD_TERM_MAX_LENGTH);
  assert.ok(frontResult.draft.term.endsWith("…"));
});

test("moves template blocks cleanly and applies layout across front and back", () => {
  const movedToFront = moveTemplateBlock(DEFAULT_CARD_TEMPLATES.vocabulary, "grammar_points", "front", 0);
  assert.deepEqual(movedToFront.front, ["grammar_points", "reading"]);
  assert.deepEqual(movedToFront.back, ["meaning", "source_sentence"]);

  const movedBack = moveTemplateBlock(movedToFront, "reading", "back", 1);
  assert.deepEqual(movedBack.front, ["grammar_points"]);
  assert.deepEqual(movedBack.back, ["meaning", "reading", "source_sentence"]);

  const draft: LearningCardDraft = {
    card_type: "vocabulary",
    term: "待って",
    definition: "等待",
    context: "",
  };
  const applied = applyAnalysisLayoutToDraft(draft, analysis, labels, {
    front: ["grammar_points"],
    back: ["sentence_translation"],
  });
  assert.equal(applied.appendedFront, true);
  assert.equal(applied.appendedBack, true);
  assert.ok(applied.draft.term.includes("【语法与词缀说明】"));
  assert.ok(applied.draft.definition.includes("【整句翻译】"));

  // Default templates without AI blocks fall back to appending available AI sections to back.
  const fallback = applyAnalysisLayoutToDraft(draft, analysis, labels, DEFAULT_CARD_TEMPLATES.vocabulary);
  assert.equal(fallback.appendedFront, false);
  assert.equal(fallback.appendedBack, true);
  assert.ok(fallback.draft.definition.includes("【逐词对照释义】"));
});
