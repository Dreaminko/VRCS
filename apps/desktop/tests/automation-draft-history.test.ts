import assert from "node:assert/strict";
import test from "node:test";

import {
  commitDraftHistoryBoundary,
  createDraftHistory,
  isEditableKeyboardTarget,
  isFlowNonEmpty,
  MAX_DRAFT_HISTORY,
  pushDraftHistory,
  redoDraftHistory,
  undoDraftHistory,
} from "../src/automation/draft-history.ts";
import { createDefaultBlock, createFlow } from "../src/automation/block-tree.ts";
import { createConditionForField } from "../src/automation/condition-catalog.ts";

test("draft history supports bounded undo/redo, clears future on new edit, and ignores no-ops", () => {
  let state = createDraftHistory({ name: "Rule 0", count: 0 });
  assert.equal(state.past.length, 0);
  assert.equal(state.future.length, 0);

  // No-op push does not add history entry
  const noop = pushDraftHistory(state, { name: "Rule 0", count: 0 });
  assert.equal(noop, state);

  state = pushDraftHistory(state, { name: "Rule 1", count: 1 });
  state = pushDraftHistory(state, { name: "Rule 2", count: 2 });
  assert.equal(state.past.length, 2);
  assert.equal(state.present.name, "Rule 2");

  // Undo twice
  state = undoDraftHistory(state);
  assert.equal(state.present.name, "Rule 1");
  assert.equal(state.future.length, 1);

  state = undoDraftHistory(state);
  assert.equal(state.present.name, "Rule 0");
  assert.equal(state.past.length, 0);
  assert.equal(state.future.length, 2);

  // Undo at beginning is a no-op
  assert.equal(undoDraftHistory(state), state);

  // Redo once
  state = redoDraftHistory(state);
  assert.equal(state.present.name, "Rule 1");
  assert.equal(state.past.length, 1);
  assert.equal(state.future.length, 1);

  // New edit clears redo stack
  state = pushDraftHistory(state, { name: "Rule 1b", count: 10 });
  assert.equal(state.future.length, 0);
  assert.equal(state.present.name, "Rule 1b");
  assert.equal(redoDraftHistory(state), state);
});

test("draft history caps past snapshots at MAX_DRAFT_HISTORY (50)", () => {
  let state = createDraftHistory({ step: 0 });
  for (let i = 1; i <= MAX_DRAFT_HISTORY + 15; i += 1) {
    state = pushDraftHistory(state, { step: i });
  }
  assert.equal(state.past.length, MAX_DRAFT_HISTORY);
  assert.equal(state.present.step, MAX_DRAFT_HISTORY + 15);
  assert.equal(state.past[0].step, 15);
});

test("draft history coalesces rapid typing and flow drags into single undo entries", () => {
  let state = createDraftHistory({ name: "Initial", x: 40 });

  // Rapid typing within 600ms coalesces into 1 undo entry
  state = pushDraftHistory(state, { name: "Initial A", x: 40 }, { coalesceKey: "draft:name", now: 1000 });
  state = pushDraftHistory(state, { name: "Initial AB", x: 40 }, { coalesceKey: "draft:name", now: 1150 });
  state = pushDraftHistory(state, { name: "Initial ABC", x: 40 }, { coalesceKey: "draft:name", now: 1300 });
  assert.equal(state.past.length, 1);
  assert.equal(state.past[0].name, "Initial");
  assert.equal(state.present.name, "Initial ABC");

  // After explicit boundary (e.g. blur), next edit creates a new undo entry
  state = commitDraftHistoryBoundary(state);
  state = pushDraftHistory(state, { name: "Initial ABCD", x: 40 }, { coalesceKey: "draft:name", now: 1350 });
  assert.equal(state.past.length, 2);
  assert.equal(state.past[1].name, "Initial ABC");

  // Long flow drag with Infinity coalesceWindowMs stays 1 entry until boundary
  state = pushDraftHistory(
    state,
    { name: "Initial ABCD", x: 80 },
    { coalesceKey: "flow:move:f1", now: 2000, coalesceWindowMs: Number.POSITIVE_INFINITY },
  );
  state = pushDraftHistory(
    state,
    { name: "Initial ABCD", x: 240 },
    { coalesceKey: "flow:move:f1", now: 12000, coalesceWindowMs: Number.POSITIVE_INFINITY },
  );
  assert.equal(state.past.length, 3);
  assert.equal(state.present.x, 240);

  // Undo reverts the entire drag in one step
  state = undoDraftHistory(state);
  assert.equal(state.present.x, 40);
});

test("isFlowNonEmpty detects blocks and trigger conditions", () => {
  const emptyFlow = createFlow("vrchat.world_entered", 40, 40, [], []);
  assert.equal(isFlowNonEmpty(emptyFlow), false);

  const flowWithBlock = createFlow("vrchat.world_entered", 40, 40, [createDefaultBlock("wait")], []);
  assert.equal(isFlowNonEmpty(flowWithBlock), true);

  const flowWithCondition = createFlow(
    "condition.matched",
    40,
    40,
    [],
    [createConditionForField("world_name")],
  );
  assert.equal(isFlowNonEmpty(flowWithCondition), true);
});

test("isEditableKeyboardTarget distinguishes editable fields from canvas controls", () => {
  assert.equal(isEditableKeyboardTarget(null), false);
  assert.equal(isEditableKeyboardTarget({ tagName: "BUTTON" } as unknown as EventTarget), false);
  assert.equal(isEditableKeyboardTarget({ tagName: "DIV" } as unknown as EventTarget), false);
  assert.equal(isEditableKeyboardTarget({ tagName: "INPUT" } as unknown as EventTarget), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "textarea" } as unknown as EventTarget), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "SELECT" } as unknown as EventTarget), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "DIV", isContentEditable: true } as unknown as EventTarget), true);
  assert.equal(
    isEditableKeyboardTarget({
      tagName: "SPAN",
      closest: (sel: string) => (sel.includes("contenteditable") ? {} : null),
    } as unknown as EventTarget),
    true,
  );
});
