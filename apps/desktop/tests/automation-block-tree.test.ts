import assert from "node:assert/strict";
import test from "node:test";

import {
  createDefaultBlock,
  duplicateBlock,
  hitTestBlockDrop,
  insertBlockAt,
  moveBlock,
} from "../src/automation/block-tree.ts";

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

  // Moving an if_else block inside its own branch must be a no-op.
  const guarded = moveBlock(blocks, ifBlock.id, { containerId: `${ifBlock.id}:else`, index: 0 });
  assert.deepEqual(guarded, blocks);

  // Moving child from then_blocks to else_blocks succeeds.
  const moved = moveBlock(blocks, resetBlock.id, { containerId: `${ifBlock.id}:else`, index: 0 });
  if (moved[0].type !== "if_else") throw new Error("expected if_else");
  assert.equal(moved[0].then_blocks.length, 0);
  assert.equal(moved[0].else_blocks.length, 1);

  // Duplicating produces a distinct ID.
  const duplicated = duplicateBlock(moved, resetBlock.id);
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
