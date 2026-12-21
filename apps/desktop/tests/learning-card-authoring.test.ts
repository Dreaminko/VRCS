import assert from "node:assert/strict";
import test from "node:test";

import { executeGenerateBreakdownWithAi } from "../src/learning/card-actions.ts";
import {
  hitTestDropZone,
  type DropBlockLike,
  type DropZoneElementLike,
  type HitTestDocumentLike,
} from "../src/learning/card-template-drag.ts";
import type { CardTemplateLayout, LearningItem, LearningTaskType } from "../src/learning/types.ts";

function fakeBlock(top: number, height: number): DropBlockLike {
  return {
    getBoundingClientRect: () => ({ top, height }),
  };
}

function fakeZoneElement(zone: "front" | "back" | "pool", blocks: DropBlockLike[]): DropZoneElementLike {
  return {
    dataset: { dropZone: zone },
    querySelectorAll: (selector: string) => (selector === "[data-drop-block]" ? blocks : []),
  };
}

function sampleItem(id: number): LearningItem {
  return {
    id,
    kind: "sentence",
    status: "card_draft",
    source_text: "猫が魚を食べる。",
    working_text: "猫が魚を食べる。",
    selected_text: null,
    source_translation: null,
    source_language: "ja",
    source_subtitle_ids: [],
    dictionary_entries: [],
    analysis: null,
    analysis_stale: false,
    draft_stale: false,
    draft: null,
    anki_note_id: null,
    anki_sync_pending: false,
    created_at: "",
    updated_at: "",
  };
}

test("hitTestDropZone guards out-of-bounds drags from front and back using fallback container or bounded index", () => {
  const layout: CardTemplateLayout = {
    front: ["reading", "meaning"],
    back: ["summary", "examples", "memory_tip"],
  };

  // Pointer outside all [data-drop-zone] elements, but fallback container exists in DOM.
  const frontZone = fakeZoneElement("front", [fakeBlock(100, 40), fakeBlock(150, 40)]);
  const backZone = fakeZoneElement("back", [fakeBlock(200, 40), fakeBlock(260, 40), fakeBlock(320, 40)]);
  const docWithFallback: HitTestDocumentLike = {
    elementsFromPoint: () => [{ tagName: "DIV" }],
    querySelector: (selector: string) => {
      if (selector === '[data-drop-zone="front"]') return frontZone;
      if (selector === '[data-drop-zone="back"]') return backZone;
      return null;
    },
  };

  assert.deepEqual(hitTestDropZone(10, 50, "front", layout, docWithFallback), { zone: "front", index: 0 });
  assert.deepEqual(hitTestDropZone(10, 140, "front", layout, docWithFallback), { zone: "front", index: 1 });
  assert.deepEqual(hitTestDropZone(10, 500, "front", layout, docWithFallback), { zone: "front", index: 2 });
  assert.deepEqual(hitTestDropZone(10, 290, "back", layout, docWithFallback), { zone: "back", index: 2 });

  // Pointer outside all [data-drop-zone] elements and no fallback container in DOM -> no TypeError.
  const docWithoutFallback: HitTestDocumentLike = {
    elementsFromPoint: () => [],
    querySelector: () => null,
  };
  assert.deepEqual(hitTestDropZone(0, 0, "front", layout, docWithoutFallback), { zone: "front", index: 2 });
  assert.deepEqual(hitTestDropZone(0, 0, "back", layout, docWithoutFallback), { zone: "back", index: 3 });
  assert.deepEqual(hitTestDropZone(0, 0, "pool", layout, docWithoutFallback), { zone: "pool", index: 0 });
});

test("hitTestDropZone computes insertion index when hovering a drop zone and clamps to layout length", () => {
  const layout: CardTemplateLayout = {
    front: ["reading"],
    back: ["meaning", "examples"],
  };
  const frontZoneWithExtraNode = fakeZoneElement("front", [fakeBlock(100, 40), fakeBlock(160, 40)]);
  const doc: HitTestDocumentLike = {
    elementsFromPoint: () => [frontZoneWithExtraNode],
    querySelector: () => null,
  };

  assert.deepEqual(hitTestDropZone(50, 110, "back", layout, doc), { zone: "front", index: 0 });
  // Even if DOM has more block elements (e.g. during exit animation), index is clamped to layout.front.length.
  assert.deepEqual(hitTestDropZone(50, 300, "back", layout, doc), { zone: "front", index: 1 });
});

test("executeGenerateBreakdownWithAi forwards Study tab language overrides to workspace.analyze", async () => {
  const analyzeCalls: Array<{
    itemId: number;
    taskType: LearningTaskType;
    focus: undefined;
    languages?: { speakingLanguage?: string | null; explanationLanguage?: string };
  }> = [];
  const generatedCalls: Array<{ itemId: number; cardType: "word_for_word_breakdown" }> = [];
  const accepted: LearningItem[] = [];
  let generatedCount = 0;
  let clearedAutoSave = false;
  let showedBack = false;

  const returnedItem = sampleItem(42);
  const ok = await executeGenerateBreakdownWithAi({
    itemId: 42,
    canUseAi: true,
    speakingLanguage: "ja",
    explanationLanguage: "zh-CN",
    clearAutoSaveTimer: () => { clearedAutoSave = true; },
    prepareWorkingText: async () => true,
    clearAppendFeedback: () => {},
    clearEditingBlock: () => {},
    showBack: () => { showedBack = true; },
    analyze: async (itemId, taskType, focus, languages) => {
      analyzeCalls.push({ itemId, taskType, focus, languages });
      return returnedItem;
    },
    generateDraft: async (itemId, cardType) => {
      generatedCalls.push({ itemId, cardType });
      return returnedItem;
    },
    acceptItem: (item) => { accepted.push(item); },
    onGenerated: () => { generatedCount += 1; },
  });

  assert.equal(ok, true);
  assert.equal(clearedAutoSave, true);
  assert.equal(showedBack, true);
  assert.deepEqual(analyzeCalls, [
    {
      itemId: 42,
      taskType: "word_for_word_breakdown",
      focus: undefined,
      languages: { speakingLanguage: "ja", explanationLanguage: "zh-CN" },
    },
  ]);
  assert.deepEqual(generatedCalls, [{ itemId: 42, cardType: "word_for_word_breakdown" }]);
  assert.deepEqual(accepted, [returnedItem]);
  assert.equal(generatedCount, 1);
});

test("executeGenerateBreakdownWithAi forwards null speakingLanguage and skips when guarded", async () => {
  const analyzeCalls: Array<{ speakingLanguage?: string | null; explanationLanguage?: string } | undefined> = [];
  const returnedItem = sampleItem(7);

  const okWithAuto = await executeGenerateBreakdownWithAi({
    itemId: 7,
    canUseAi: true,
    speakingLanguage: null,
    explanationLanguage: "ko",
    clearAutoSaveTimer: () => {},
    prepareWorkingText: async () => true,
    clearAppendFeedback: () => {},
    clearEditingBlock: () => {},
    showBack: () => {},
    analyze: async (_id, _task, _focus, languages) => {
      analyzeCalls.push(languages);
      return returnedItem;
    },
    generateDraft: async () => returnedItem,
    acceptItem: () => {},
    onGenerated: () => {},
  });
  assert.equal(okWithAuto, true);
  assert.deepEqual(analyzeCalls, [{ speakingLanguage: null, explanationLanguage: "ko" }]);

  let calledAnalyze = false;
  const skippedNoAi = await executeGenerateBreakdownWithAi({
    itemId: 7,
    canUseAi: false,
    speakingLanguage: "ja",
    explanationLanguage: "en-US",
    clearAutoSaveTimer: () => {},
    prepareWorkingText: async () => true,
    clearAppendFeedback: () => {},
    clearEditingBlock: () => {},
    showBack: () => {},
    analyze: async () => {
      calledAnalyze = true;
      return returnedItem;
    },
    generateDraft: async () => returnedItem,
    acceptItem: () => {},
    onGenerated: () => {},
  });
  assert.equal(skippedNoAi, false);
  assert.equal(calledAnalyze, false);
});
