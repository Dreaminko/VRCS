import assert from "node:assert/strict";
import test from "node:test";

import {
  autoArrangeFlows,
  createDefaultBlock,
  createFlow,
  duplicateBlock,
  hitTestBlockDrop,
  insertBlockAt,
  moveBlockInFlows,
  normalizeFlows,
  syncDefinitionWithFlows,
} from "../src/automation/block-tree.ts";
import {
  coerceConditionValue,
  createConditionForField,
  hitTestConditionDrop,
  hitTestFlowHeader,
  insertConditionInFlows,
  moveConditionInFlows,
  triggerConditionContainerId,
  wrapConditionInIfBlock,
} from "../src/automation/condition-catalog.ts";

test("block-tree supports nested insertion, safe moves, and duplication", () => {
  const ifBlock = createDefaultBlock("if_else");
  const resetBlock = createDefaultBlock("reset_language_global");

  let blocks = insertBlockAt([], { containerId: "root", index: 0 }, ifBlock);
  blocks = insertBlockAt(blocks, { containerId: `${ifBlock.id}:then`, index: 0 }, resetBlock);
  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].type, "if_else");
  if (blocks[0].type !== "if_else") throw new Error("expected if_else");
  assert.equal(blocks[0].then_blocks.length, 1);
  assert.equal(blocks[0].then_blocks[0].id, resetBlock.id);

  const flows = [createFlow("condition.matched", 40, 40, blocks)];

  // Moving an if_else block inside its own branch must be a no-op.
  const guarded = moveBlockInFlows(flows, ifBlock.id, { containerId: `${ifBlock.id}:else`, index: 0 });
  assert.deepEqual(guarded, flows);

  // Moving child from then_blocks to else_blocks succeeds.
  const moved = moveBlockInFlows(flows, resetBlock.id, { containerId: `${ifBlock.id}:else`, index: 0 });
  const movedBlocks = moved[0].blocks;
  if (movedBlocks[0].type !== "if_else") throw new Error("expected if_else");
  assert.equal(movedBlocks[0].then_blocks.length, 0);
  assert.equal(movedBlocks[0].else_blocks.length, 1);

  // Duplicating produces a distinct ID.
  const duplicated = duplicateBlock(movedBlocks, resetBlock.id);
  if (duplicated[0].type !== "if_else") throw new Error("expected if_else");
  assert.equal(duplicated[0].else_blocks.length, 2);
  assert.notEqual(duplicated[0].else_blocks[0].id, duplicated[0].else_blocks[1].id);
});

test("hitTestBlockDrop resolves nested drop container and midpoint index", () => {
  const doc = {
    elementsFromPoint: () => [
      {
        dataset: { dropContainer: "blk_1:then" },
        children: [
          { dataset: { blockId: "blk_a" }, getBoundingClientRect: () => ({ top: 100, height: 40 }) },
          { dataset: { blockId: "blk_b" }, getBoundingClientRect: () => ({ top: 150, height: 40 }) },
        ],
      },
      { dataset: { dropContainer: "root" }, children: [] },
    ],
  };

  assert.deepEqual(hitTestBlockDrop(200, 110, undefined, doc), {
    containerId: "blk_1:then",
    index: 0,
  });
  assert.deepEqual(hitTestBlockDrop(200, 130, undefined, doc), {
    containerId: "blk_1:then",
    index: 1,
  });
  assert.deepEqual(hitTestBlockDrop(200, 180, undefined, doc), {
    containerId: "blk_1:then",
    index: 2,
  });
  // Dragging blk_1 over its own branch skips blk_1:then and falls back to root.
  assert.deepEqual(hitTestBlockDrop(200, 130, "blk_1", doc), {
    containerId: "root",
    index: 0,
  });
});

test("condition-catalog supports inserting, moving, wrapping, and hit-testing condition blocks", () => {
  const regionCond = createConditionForField("world_region");
  const hourCond = createConditionForField("current_hour");
  assert.equal(regionCond.field, "world_region");
  assert.equal(hourCond.operator, "between");
  assert.deepEqual(hourCond.value, [22, 6]);
  assert.deepEqual(coerceConditionValue("day_of_week", "in_list", "sat"), ["sat"]);

  const ifA = wrapConditionInIfBlock(regionCond);
  const ifB = createDefaultBlock("if_else");
  let flows = [createFlow("condition.matched", 40, 40, [ifA, ifB])];
  flows = insertConditionInFlows(flows, ifA.id, 1, hourCond);
  if (flows[0].blocks[0].type !== "if_else") throw new Error("expected if_else");
  assert.equal(flows[0].blocks[0].conditions.length, 2);

  // Move hourCond from ifA[1] to ifB[0].
  flows = moveConditionInFlows(flows, ifA.id, 1, ifB.id, 0);
  if (flows[0].blocks[0].type !== "if_else" || flows[0].blocks[1].type !== "if_else") {
    throw new Error("expected if_else");
  }
  assert.equal(flows[0].blocks[0].conditions.length, 1);
  assert.equal(flows[0].blocks[1].conditions[0].field, "current_hour");

  const doc = {
    elementsFromPoint: () => [
      {
        dataset: { conditionContainer: ifA.id },
        children: [
          { dataset: { conditionIndex: "0" }, getBoundingClientRect: () => ({ top: 100, height: 32 }) },
        ],
      },
      { dataset: { dropContainer: "root" }, children: [] },
    ],
  };
  assert.deepEqual(hitTestConditionDrop(150, 120, true, doc), {
    kind: "condition",
    blockId: ifA.id,
    index: 1,
  });

  const headerDoc = {
    elementsFromPoint: () => [{ dataset: { flowHeader: "flow_1" } }],
  };
  assert.equal(hitTestFlowHeader(100, 50, headerDoc), "flow_1");
  assert.deepEqual(hitTestConditionDrop(100, 50, true, headerDoc), {
    kind: "condition",
    blockId: "trigger:flow_1",
    index: 999,
  });
});

test("multi-flow helpers move blocks and conditions across flows and arrange cleanly", () => {
  const ifA = wrapConditionInIfBlock(createConditionForField("world_region"));
  const notifyB = createDefaultBlock("notify");
  const ifB = createDefaultBlock("if_else");
  let flows = [
    createFlow("vrchat.world_entered", 10, 20, [ifA]),
    createFlow("vrchat.world_left", 500, 90, [ifB, notifyB]),
  ];

  // Move notifyB from flow[1] into flow[0] root stack
  flows = moveBlockInFlows(flows, notifyB.id, { containerId: `flow:${flows[0].id}`, index: 1 });
  assert.equal(flows[0].blocks.length, 2);
  assert.equal(flows[1].blocks.length, 1);

  // Move condition from ifA (flow 0) into ifB (flow 1)
  flows = moveConditionInFlows(flows, ifA.id, 0, ifB.id, 0);
  if (flows[0].blocks[0].type !== "if_else" || flows[1].blocks[0].type !== "if_else") {
    throw new Error("expected if_else");
  }
  assert.equal(flows[0].blocks[0].conditions.length, 0);
  assert.equal(flows[1].blocks[0].conditions[0].field, "world_region");

  // Insert and move condition directly into / out of a Flow Trigger Hat
  const hatContainer = triggerConditionContainerId(flows[0].id);
  flows = insertConditionInFlows(flows, hatContainer, 0, createConditionForField("member_names"));
  assert.equal(flows[0].trigger.conditions?.length, 1);
  assert.equal(flows[0].trigger.conditions?.[0].field, "member_names");

  flows = moveConditionInFlows(flows, hatContainer, 0, ifB.id, 0);
  assert.equal(flows[0].trigger.conditions?.length, 0);
  if (flows[1].blocks[0].type !== "if_else") throw new Error("expected if_else");
  assert.equal(flows[1].blocks[0].conditions[0].field, "member_names");

  const arranged = autoArrangeFlows(flows);
  assert.equal(arranged[0].x, 40);
  assert.equal(arranged[0].y, 40);
  assert.ok(arranged[1].x > arranged[0].x);

  // Empty canvas (`flows: []`) stays empty instead of resurrecting a placeholder flow
  const emptyDef = syncDefinitionWithFlows(
    {
      format_version: 1,
      trigger: { type: "condition.matched", cooldown_ms: 1500, stop_propagation_on_match: false },
      blocks: [],
      flows: [],
    },
    [],
  );
  assert.deepEqual(normalizeFlows(emptyDef), []);
});
