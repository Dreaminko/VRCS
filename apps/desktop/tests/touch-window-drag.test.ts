import assert from "node:assert/strict";
import test from "node:test";

import {
  computeClientDeltaWindowPosition,
  computeDraggedWindowPosition,
  exceedsTouchDragThreshold,
  shouldUseTouchWindowDrag,
} from "../src/shell/touch-window-drag.ts";

test("uses touch window drag only for primary non-mouse pointers", () => {
  assert.equal(shouldUseTouchWindowDrag("touch", true, 0), true);
  assert.equal(shouldUseTouchWindowDrag("pen", true, 0), true);
  assert.equal(shouldUseTouchWindowDrag("touch", true, -1), true);
  assert.equal(shouldUseTouchWindowDrag("mouse", true, 0), false);
  assert.equal(shouldUseTouchWindowDrag("touch", false, 0), false);
  assert.equal(shouldUseTouchWindowDrag("touch", true, 2), false);
});

test("requires movement beyond threshold before dragging", () => {
  const start = { x: 100, y: 50 };
  assert.equal(exceedsTouchDragThreshold(start, { x: 100, y: 50 }), false);
  assert.equal(exceedsTouchDragThreshold(start, { x: 102, y: 51 }), false);
  assert.equal(exceedsTouchDragThreshold(start, { x: 103, y: 50 }), true);
  assert.equal(exceedsTouchDragThreshold(start, { x: 102, y: 53 }), true);
});

test("computes physical window position directly from OS cursor coordinates", () => {
  assert.deepEqual(
    computeDraggedWindowPosition(
      { x: 200, y: 120 },
      { x: 300, y: 140 },
      { x: 390, y: 95 },
    ),
    { x: 290, y: 75 },
  );

  assert.deepEqual(
    computeDraggedWindowPosition(
      { x: -1920, y: 0 },
      { x: -1500, y: 20 },
      { x: -1437.4, y: 51.2 },
    ),
    { x: -1857, y: 31 },
  );
});

test("computes fallback client-delta window coordinates across DPI scale factors", () => {
  assert.deepEqual(
    computeClientDeltaWindowPosition(
      { x: 200, y: 120 },
      { x: 50, y: 20 },
      { x: 70, y: 10 },
      1.5,
    ),
    { x: 230, y: 105 },
  );

  assert.deepEqual(
    computeClientDeltaWindowPosition(
      { x: 10, y: 20 },
      { x: 50, y: 50 },
      { x: 60, y: 70 },
      0,
    ),
    { x: 20, y: 40 },
  );
});
