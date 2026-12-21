import assert from "node:assert/strict";
import test from "node:test";

import {
  bottomAnchorScrollTop,
  buildRenderSegments,
  computePrefixOffsets,
  computeVirtualWindow,
  DEFAULT_OVERSCAN_ITEMS,
  detectFrontEvictionDelta,
  detectPrependDelta,
  ESTIMATED_BUBBLE_HEIGHT,
  ESTIMATED_WORLD_MARKER_HEIGHT,
  estimateSubtitleRowHeight,
  listsShareIdentity,
  shiftMeasuredHeights,
  SUBTITLE_LIST_GAP,
  VIRTUALIZE_MIN_ITEMS,
} from "../src/subtitles/hooks/useSubtitleVirtualWindow.ts";

function totalSegmentHeight(
  segments: ReturnType<typeof buildRenderSegments>,
  heights: ArrayLike<number>,
  gap = SUBTITLE_LIST_GAP,
): number {
  if (segments.length === 0) return 0;
  let total = 0;
  for (const segment of segments) {
    total += segment.type === "spacer" ? segment.height : heights[segment.index];
  }
  return total + (segments.length - 1) * gap;
}

test("estimates bubble and world marker row heights matching live-view.css", () => {
  assert.equal(estimateSubtitleRowHeight({ source: "speaker" }), ESTIMATED_BUBBLE_HEIGHT);
  assert.equal(estimateSubtitleRowHeight({ source: "microphone" }), ESTIMATED_BUBBLE_HEIGHT);
  assert.equal(estimateSubtitleRowHeight({ source: "world" }), ESTIMATED_WORLD_MARKER_HEIGHT);
  assert.equal(ESTIMATED_BUBBLE_HEIGHT, 72);
  assert.equal(ESTIMATED_WORLD_MARKER_HEIGHT, 24);
  assert.equal(SUBTITLE_LIST_GAP, 22);
});

test("bypasses virtualization and spacers for small lists at or below threshold", () => {
  const heights = Array.from({ length: VIRTUALIZE_MIN_ITEMS }, () => ESTIMATED_BUBBLE_HEIGHT);
  const offsets = computePrefixOffsets(heights, SUBTITLE_LIST_GAP);
  const range = computeVirtualWindow({
    itemCount: VIRTUALIZE_MIN_ITEMS,
    offsets,
    heights,
    scrollTop: 0,
    viewportHeight: 600,
  });

  assert.equal(range.virtualized, false);
  assert.equal(range.startIndex, 0);
  assert.equal(range.endIndex, VIRTUALIZE_MIN_ITEMS - 1);
  assert.equal(range.topSpacerHeight, 0);
  assert.equal(range.bottomSpacerHeight, 0);
  assert.equal(
    range.totalHeight,
    VIRTUALIZE_MIN_ITEMS * ESTIMATED_BUBBLE_HEIGHT + (VIRTUALIZE_MIN_ITEMS - 1) * SUBTITLE_LIST_GAP,
  );
});

test("computes bounded visible range and exact spacer heights for 400 items", () => {
  const itemCount = 400;
  const heights = Array.from(
    { length: itemCount },
    (_, index) => (index % 20 === 0 ? ESTIMATED_WORLD_MARKER_HEIGHT : ESTIMATED_BUBBLE_HEIGHT),
  );
  const offsets = computePrefixOffsets(heights, SUBTITLE_LIST_GAP);
  const expectedTotal = offsets[itemCount] - SUBTITLE_LIST_GAP;

  // Near top
  const topRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: 0,
    viewportHeight: 760,
    overscan: DEFAULT_OVERSCAN_ITEMS,
  });
  assert.equal(topRange.virtualized, true);
  assert.equal(topRange.startIndex, 0);
  assert.equal(topRange.topSpacerHeight, 0);
  assert.ok(topRange.endIndex < 30, `expected bounded endIndex, got ${topRange.endIndex}`);
  assert.equal(
    totalSegmentHeight(
      buildRenderSegments({
        itemCount,
        startIndex: topRange.startIndex,
        endIndex: topRange.endIndex,
        offsets,
      }),
      heights,
    ),
    expectedTotal,
  );

  // Middle of list
  const midScrollTop = offsets[200];
  const midRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: midScrollTop,
    viewportHeight: 760,
    overscan: DEFAULT_OVERSCAN_ITEMS,
  });
  assert.equal(midRange.virtualized, true);
  assert.equal(midRange.startIndex, 200 - DEFAULT_OVERSCAN_ITEMS);
  assert.ok(midRange.topSpacerHeight > 0);
  assert.ok(midRange.bottomSpacerHeight > 0);
  assert.equal(
    totalSegmentHeight(
      buildRenderSegments({
        itemCount,
        startIndex: midRange.startIndex,
        endIndex: midRange.endIndex,
        offsets,
      }),
      heights,
    ),
    expectedTotal,
  );

  // Bottom of list
  const bottomRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: expectedTotal - 760,
    viewportHeight: 760,
    overscan: DEFAULT_OVERSCAN_ITEMS,
  });
  assert.equal(bottomRange.endIndex, itemCount - 1);
  assert.equal(bottomRange.bottomSpacerHeight, 0);
  assert.ok(bottomRange.startIndex > 370);
  assert.equal(
    totalSegmentHeight(
      buildRenderSegments({
        itemCount,
        startIndex: bottomRange.startIndex,
        endIndex: bottomRange.endIndex,
        offsets,
      }),
      heights,
    ),
    expectedTotal,
  );
});

test("recomputes offsets accurately after variable-height row updates", () => {
  const itemCount = 100;
  const heights = Array.from({ length: itemCount }, () => ESTIMATED_BUBBLE_HEIGHT);
  const initialOffsets = computePrefixOffsets(heights, SUBTITLE_LIST_GAP);

  // Simulate rows 10 and 11 expanding dynamically (e.g. inline breakdown + multi-line translation)
  heights[10] = 240;
  heights[11] = 180;
  const updatedOffsets = computePrefixOffsets(heights, SUBTITLE_LIST_GAP);
  const delta = (240 - ESTIMATED_BUBBLE_HEIGHT) + (180 - ESTIMATED_BUBBLE_HEIGHT);

  assert.equal(updatedOffsets[10], initialOffsets[10]);
  assert.equal(updatedOffsets[11], initialOffsets[11] + (240 - ESTIMATED_BUBBLE_HEIGHT));
  assert.equal(updatedOffsets[50], initialOffsets[50] + delta);

  const range = computeVirtualWindow({
    itemCount,
    offsets: updatedOffsets,
    heights,
    scrollTop: updatedOffsets[50],
    viewportHeight: 600,
    overscan: 4,
  });
  assert.equal(range.startIndex, 46);
  assert.equal(
    totalSegmentHeight(
      buildRenderSegments({
        itemCount,
        startIndex: range.startIndex,
        endIndex: range.endIndex,
        offsets: updatedOffsets,
      }),
      heights,
    ),
    updatedOffsets[itemCount] - SUBTITLE_LIST_GAP,
  );
});

test("pinned indices above or below the window stay mounted with exact total height", () => {
  const itemCount = 200;
  const heights = Array.from({ length: itemCount }, (_, i) => 60 + (i % 5) * 25);
  const offsets = computePrefixOffsets(heights, SUBTITLE_LIST_GAP);
  const expectedTotal = offsets[itemCount] - SUBTITLE_LIST_GAP;

  // Pin item 5 (above window) and item 190 (below window) while viewing [90..110]
  const segments = buildRenderSegments({
    itemCount,
    startIndex: 90,
    endIndex: 110,
    offsets,
    pinnedIndices: [190, 5, 100],
  });

  const mounted = segments
    .filter((segment): segment is { type: "item"; index: number } => segment.type === "item")
    .map((segment) => segment.index);

  assert.equal(mounted[0], 5);
  assert.equal(mounted[1], 90);
  assert.equal(mounted[mounted.length - 2], 110);
  assert.equal(mounted[mounted.length - 1], 190);
  assert.equal(mounted.length, 23);
  assert.equal(totalSegmentHeight(segments, heights), expectedTotal);
});

test("detects prepend deltas, front eviction deltas, and shifts cached heights", () => {
  const previousKeys = ["id:101", "id:102", "id:103", "id:104"];
  const prependedKeys = ["id:98", "id:99", "id:100", "id:101", "id:102", "id:103", "id:104"];

  assert.equal(detectPrependDelta(previousKeys, prependedKeys), 3);
  assert.equal(detectPrependDelta(previousKeys, [...previousKeys, "id:105"]), 0);
  assert.equal(detectPrependDelta(previousKeys, ["id:500", "id:501", "id:502", "id:503", "id:504"]), 0);

  // Simultaneous prepend + live append
  assert.equal(detectPrependDelta(previousKeys, [...prependedKeys, "id:105"]), 3);

  // Front eviction at 400-item ring buffer cap
  const evictedKeys = ["id:102", "id:103", "id:104", "id:105"];
  assert.equal(detectFrontEvictionDelta(previousKeys, evictedKeys), 1);
  assert.equal(listsShareIdentity(previousKeys, evictedKeys), true);
  assert.equal(listsShareIdentity(previousKeys, ["id:900", "id:901"]), false);

  // Shift cached heights forward on prepend
  const heights = new Map<number, number>([
    [0, 120],
    [2, 95],
    [3, 140],
  ]);
  const shiftedPrepend = shiftMeasuredHeights(heights, 3, 7);
  assert.deepEqual([...shiftedPrepend.entries()], [
    [3, 120],
    [5, 95],
    [6, 140],
  ]);

  // Shift cached heights backward on front eviction
  const shiftedEvict = shiftMeasuredHeights(heights, -1, 4);
  assert.deepEqual([...shiftedEvict.entries()], [
    [1, 95],
    [2, 140],
  ]);
});

test("computes exact zero-gap offsets, custom 76px row estimates, and bounded mounted rows on 450 items", () => {
  const itemCount = 450;
  const estimateLearningRowHeight = () => 76;
  const heights = Array.from({ length: itemCount }, () => estimateLearningRowHeight());
  const offsets = computePrefixOffsets(heights, 0);
  const expectedTotal = itemCount * 76;

  assert.equal(offsets[0], 0);
  assert.equal(offsets[1], 76);
  assert.equal(offsets[itemCount], expectedTotal);

  // Top of list: no top spacer, bounded mounted items
  const topRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: 0,
    viewportHeight: 680,
    overscan: DEFAULT_OVERSCAN_ITEMS,
    gap: 0,
  });
  assert.equal(topRange.virtualized, true);
  assert.equal(topRange.startIndex, 0);
  assert.equal(topRange.topSpacerHeight, 0);
  assert.equal(topRange.totalHeight, expectedTotal);
  const topSegments = buildRenderSegments({
    itemCount,
    startIndex: topRange.startIndex,
    endIndex: topRange.endIndex,
    offsets,
    gap: 0,
  });
  const topMountedCount = topSegments.filter((segment) => segment.type === "item").length;
  assert.ok(topMountedCount > 0 && topMountedCount <= 30, `expected bounded mounted count, got ${topMountedCount}`);
  assert.equal(totalSegmentHeight(topSegments, heights, 0), expectedTotal);

  // Middle of list: both spacers exact with zero gap
  const midScrollTop = offsets[225];
  const midRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: midScrollTop,
    viewportHeight: 680,
    overscan: DEFAULT_OVERSCAN_ITEMS,
    gap: 0,
  });
  assert.equal(midRange.startIndex, 225 - DEFAULT_OVERSCAN_ITEMS);
  assert.equal(midRange.topSpacerHeight, midRange.startIndex * 76);
  assert.equal(midRange.bottomSpacerHeight, (itemCount - 1 - midRange.endIndex) * 76);
  const midSegments = buildRenderSegments({
    itemCount,
    startIndex: midRange.startIndex,
    endIndex: midRange.endIndex,
    offsets,
    gap: 0,
  });
  assert.equal(totalSegmentHeight(midSegments, heights, 0), expectedTotal);

  // Bottom of list: no bottom spacer so :last-child styling is preserved
  const bottomRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: expectedTotal - 680,
    viewportHeight: 680,
    overscan: DEFAULT_OVERSCAN_ITEMS,
    gap: 0,
  });
  assert.equal(bottomRange.endIndex, itemCount - 1);
  assert.equal(bottomRange.bottomSpacerHeight, 0);
  const bottomSegments = buildRenderSegments({
    itemCount,
    startIndex: bottomRange.startIndex,
    endIndex: bottomRange.endIndex,
    offsets,
    gap: 0,
  });
  assert.equal(bottomSegments[bottomSegments.length - 1]?.type, "item");
  assert.equal(totalSegmentHeight(bottomSegments, heights, 0), expectedTotal);
});

test("bottomAnchorScrollTop initializes virtualized lists directly at the bottom window", () => {
  assert.equal(bottomAnchorScrollTop({
    itemCount: 0,
    offsets: new Float64Array([0]),
    viewportHeight: 760,
    listOffsetTop: 80,
  }), 80);

  const itemCount = 120;
  const heights = Array.from({ length: itemCount }, () => ESTIMATED_BUBBLE_HEIGHT);
  const offsets = computePrefixOffsets(heights, SUBTITLE_LIST_GAP);
  const initialScrollTop = bottomAnchorScrollTop({
    itemCount,
    offsets,
    viewportHeight: 760,
    listOffsetTop: 70,
    gap: SUBTITLE_LIST_GAP,
  });
  const bottomRange = computeVirtualWindow({
    itemCount,
    offsets,
    heights,
    scrollTop: initialScrollTop,
    viewportHeight: 760,
    listOffsetTop: 70,
    overscan: DEFAULT_OVERSCAN_ITEMS,
    gap: SUBTITLE_LIST_GAP,
  });

  assert.equal(bottomRange.virtualized, true);
  assert.equal(bottomRange.endIndex, itemCount - 1);
  assert.equal(bottomRange.bottomSpacerHeight, 0);
  assert.ok(bottomRange.startIndex > 90 && bottomRange.startIndex < itemCount);
});

