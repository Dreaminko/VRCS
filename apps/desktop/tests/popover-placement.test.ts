import assert from "node:assert/strict";
import test from "node:test";
import {
  isLookupAnchorVisible,
  LOOKUP_POPOVER_HEIGHT,
  lookupAnchorFromRect,
  placeAnchoredPopover,
  placeLookupPopover,
  placeLookupPopoverHorizontally,
} from "../src/shared/lib/popover-placement.ts";

test("places the popover below when there is enough space", () => {
  const result = placeLookupPopover({
    anchor: { top: 100, bottom: 120, centerX: 200 },
    popoverHeight: 200,
    viewportHeight: 600,
  });

  assert.equal(result.side, "below");
  assert.equal(result.top, 130);
});

test("places the popover above when the lower space is insufficient", () => {
  const result = placeLookupPopover({
    anchor: { top: 500, bottom: 520, centerX: 200 },
    popoverHeight: 200,
    viewportHeight: 600,
  });

  assert.equal(result.side, "above");
  assert.equal(result.top, 290);
});

test("constrains the popover without overlapping the selection", () => {
  const anchor = { top: 214, bottom: 235, centerX: 86 };
  const popoverHeight = 218;
  const result = placeLookupPopover({ anchor, popoverHeight, viewportHeight: 400 });
  const visibleHeight = Math.min(popoverHeight, result.maxHeight);

  assert.equal(result.side, "above");
  assert.equal(result.top + visibleHeight, anchor.top - 10);
});

test("uses a stable popover height when the viewport has enough space", () => {
  const result = placeLookupPopover({
    anchor: { top: 80, bottom: 100, centerX: 200 },
    popoverHeight: LOOKUP_POPOVER_HEIGHT,
    viewportHeight: 800,
  });

  assert.equal(result.height, LOOKUP_POPOVER_HEIGHT);
});

test("shrinks the fixed popover only when the viewport space is limited", () => {
  const result = placeLookupPopover({
    anchor: { top: 220, bottom: 240, centerX: 200 },
    popoverHeight: LOOKUP_POPOVER_HEIGHT,
    viewportHeight: 420,
  });

  assert.equal(result.height, result.maxHeight);
  assert.ok(result.height < LOOKUP_POPOVER_HEIGHT);
});

test("keeps a partially visible lookup anchor open", () => {
  assert.equal(isLookupAnchorVisible(
    { top: 35, bottom: 55, left: 100, right: 150, width: 50, height: 20 },
    800,
    600,
    40,
  ), true);
});

test("hides the lookup when its anchor leaves the viewport", () => {
  const above = { top: 10, bottom: 40, left: 100, right: 150, width: 50, height: 30 };
  const below = { top: 600, bottom: 620, left: 100, right: 150, width: 50, height: 20 };
  const left = { top: 100, bottom: 120, left: -60, right: 0, width: 60, height: 20 };
  const right = { top: 100, bottom: 120, left: 800, right: 850, width: 50, height: 20 };

  assert.equal(isLookupAnchorVisible(above, 800, 600, 40), false);
  assert.equal(isLookupAnchorVisible(below, 800, 600, 40), false);
  assert.equal(isLookupAnchorVisible(left, 800, 600, 40), false);
  assert.equal(isLookupAnchorVisible(right, 800, 600, 40), false);
});

test("keeps preferred width and centers panel and arrow when viewport has space", () => {
  const result = placeLookupPopoverHorizontally({
    anchorCenterX: 500,
    popoverWidth: 440,
    viewportWidth: 1000,
  });

  assert.equal(result.width, 440);
  assert.equal(result.left, 280);
  assert.equal(result.arrowLeft, 212);
});

test("clamps panel left and arrow inside left and right viewport edges", () => {
  const nearLeft = placeLookupPopoverHorizontally({
    anchorCenterX: 18,
    popoverWidth: 340,
    viewportWidth: 900,
  });
  assert.equal(nearLeft.width, 340);
  assert.equal(nearLeft.left, 12);
  assert.equal(nearLeft.arrowLeft, 22);

  const nearRight = placeLookupPopoverHorizontally({
    anchorCenterX: 890,
    popoverWidth: 440,
    viewportWidth: 900,
  });
  assert.equal(nearRight.width, 440);
  assert.equal(nearRight.left, 900 - 440 - 12);
  assert.equal(nearRight.arrowLeft, 440 - 38);
});

test("re-clamps width, height, position, and arrow as viewport shrinks around a stationary anchor", () => {
  const rect = { top: 260, bottom: 284, left: 320, right: 380, width: 60, height: 24 };
  const anchor = lookupAnchorFromRect(rect);

  const wide = placeAnchoredPopover({
    anchor,
    popoverWidth: 440,
    popoverHeight: 460,
    viewportWidth: 1200,
    viewportHeight: 900,
    viewportTop: 40,
  });
  assert.equal(wide.width, 440);
  assert.equal(wide.height, 460);
  assert.equal(wide.side, "below");
  assert.equal(wide.left, 130);
  assert.equal(wide.top, 294);
  assert.equal(wide.arrowLeft, 212);

  const shrunk = placeAnchoredPopover({
    anchor,
    popoverWidth: 440,
    popoverHeight: 460,
    viewportWidth: 400,
    viewportHeight: 420,
    viewportTop: 40,
  });
  assert.equal(shrunk.width, 376);
  assert.equal(shrunk.left, 12);
  assert.ok(shrunk.left + shrunk.width <= 400 - 12);
  assert.equal(shrunk.arrowLeft, 330);
  assert.equal(shrunk.side, "above");
  assert.equal(shrunk.height, 198);
  assert.equal(shrunk.top, 52);
  assert.ok(shrunk.top >= 40 + 12);
  assert.equal(isLookupAnchorVisible(rect, 400, 420, 40), true);

  // Shrinking further past the stationary anchor marks it invisible so the popover closes
  assert.equal(isLookupAnchorVisible(rect, 320, 420, 40), false);
  assert.equal(isLookupAnchorVisible(rect, 400, 260, 40), false);
});
