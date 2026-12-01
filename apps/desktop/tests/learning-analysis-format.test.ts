import assert from "node:assert/strict";
import test from "node:test";

import {
  CARD_TERM_MAX_LENGTH,
  appendAnalysisToDraft,
  availableAnalysisSections,
  formatAnalysisForCard,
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

test("formats selected sections and appends to back/front with duplicate and length guards", () => {
  assert.deepEqual(availableAnalysisSections(analysis), ["sentenceTranslation", "summary", "segments", "grammar"]);

  const grammarOnly = formatAnalysisForCard(analysis, labels, ["grammar"]);
  assert.equal(grammarOnly, "【语法与词缀说明】\n- 〜て：连接/请求 — 接续助词");

  const draft: LearningCardDraft = {
    card_type: "sentence",
    term: "ちょっと待って",
    definition: "请稍等",
    context: "ちょっと待って",
  };

  const backResult = appendAnalysisToDraft(draft, "back", grammarOnly);
  assert.equal(backResult.appended, true);
  assert.equal(backResult.draft.definition, `请稍等\n\n${grammarOnly}`);

  const duplicateResult = appendAnalysisToDraft(backResult.draft, "back", grammarOnly);
  assert.equal(duplicateResult.appended, false);
  assert.equal(duplicateResult.duplicate, true);

  const longNote = "x".repeat(CARD_TERM_MAX_LENGTH);
  const frontResult = appendAnalysisToDraft(draft, "front", longNote);
  assert.equal(frontResult.appended, true);
  assert.equal(frontResult.truncated, true);
  assert.equal(frontResult.draft.term.length, CARD_TERM_MAX_LENGTH);
  assert.ok(frontResult.draft.term.endsWith("…"));
});
