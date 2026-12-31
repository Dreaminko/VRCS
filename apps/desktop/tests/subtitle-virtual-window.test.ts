import assert from "node:assert/strict";
import test from "node:test";
import type { VirtualItem } from "@tanstack/react-virtual";

import {
  buildVirtualSegments,
  DEFAULT_OVERSCAN_ITEMS,
  measureElementHeight,
  pruneStaleItemSizes,
  VIRTUALIZE_MIN_ITEMS,
  type VirtualRenderSegment,
} from "../src/shared/hooks/use-virtual-list.ts";
import {
  ESTIMATED_BUBBLE_HEIGHT,
  ESTIMATED_WORLD_MARKER_HEIGHT,
  estimateSubtitleRowHeight,
  SUBTITLE_LIST_GAP,
  SUBTITLE_OVERSCAN_ITEMS,
  subtitleRowKey,
} from "../src/subtitles/hooks/useSubtitleVirtualWindow.ts";

function makeVirtualItems(
  heights: readonly number[],
  indices: readonly number[],
  gap = 0,
  scrollMargin = 0,
): { virtualItems: VirtualItem[]; totalSize: number } {
  const starts: number[] = [];
  let cursor = scrollMargin;
  for (let i = 0; i < heights.length; i += 1) {
    starts.push(cursor);
    cursor += heights[i] + gap;
  }
  const totalSize = heights.length > 0 ? Math.max(0, cursor - scrollMargin - gap) : 0;
  const virtualItems: VirtualItem[] = indices.map((index) => ({
    key: index,
    index,
    start: starts[index],
    end: starts[index] + heights[index],
    size: heights[index],
    lane: 0,
  }));
  return { virtualItems, totalSize };
}

function totalSegmentHeight(
  segments: readonly VirtualRenderSegment[],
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
  assert.equal(VIRTUALIZE_MIN_ITEMS, 40);
  assert.equal(DEFAULT_OVERSCAN_ITEMS, 6);
  assert.equal(SUBTITLE_OVERSCAN_ITEMS, 10);
});

test("estimateSubtitleRowHeight scales cleanly for multiline text and translations", () => {
  const shortEstimate = estimateSubtitleRowHeight({
    source: "speaker",
    text: "Hello there",
    translations: [],
  });
  assert.equal(shortEstimate, ESTIMATED_BUBBLE_HEIGHT);

  const multilineEstimate = estimateSubtitleRowHeight({
    source: "speaker",
    text: "Line one\nLine two\nLine three",
    translations: [],
  });
  assert.ok(multilineEstimate > shortEstimate, "multiline text should increase estimated height");

  const translatedEstimate = estimateSubtitleRowHeight({
    source: "speaker",
    text: "Hello there",
    translations: [{
      text: "こんにちは、これは翻訳されたメッセージです。",
      source_language: "en",
      target_language: "ja",
      provider: "local",
      model: null,
      created_at: "2026-01-01T00:00:00Z",
    }],
  });
  assert.ok(translatedEstimate > shortEstimate, "translation should increase estimated height");

  const partialEstimate = estimateSubtitleRowHeight({
    source: "speaker",
    text: "Hello there",
    translations: [],
    translation_partial: { text: "Streaming translation", target_language: "ja" },
  });
  assert.ok(partialEstimate > shortEstimate, "translation partial should increase estimated height");

  assert.equal(
    estimateSubtitleRowHeight({
      source: "world",
      text: "Very long world name that should still use world marker height",
    }),
    ESTIMATED_WORLD_MARKER_HEIGHT,
  );
});

test("subtitleRowKey produces stable keys for persisted and ephemeral subtitles", () => {
  assert.equal(
    subtitleRowKey({ id: 42, created_at: "2026-01-01T00:00:00Z", source: "speaker" }, 0),
    "id:42",
  );
  assert.equal(
    subtitleRowKey({ id: null, created_at: "2026-01-01T00:00:00Z", source: "world" }, 3),
    "ephemeral:2026-01-01T00:00:00Z:world:3",
  );
  assert.equal(
    subtitleRowKey({ id: null, created_at: "2026-01-01T00:00:00Z", source: undefined }, 1),
    "ephemeral:2026-01-01T00:00:00Z:speaker:1",
  );
});

test("measureElementHeight prefers borderBoxSize and offsetHeight over transformed bounding rects", () => {
  const transformedEl = {
    offsetHeight: 92,
    getBoundingClientRect: () => ({ height: 91.26 }),
  } as unknown as Element;
  assert.equal(measureElementHeight(transformedEl), 92);

  const entry = {
    borderBoxSize: [{ blockSize: 108, inlineSize: 320 }],
  } as unknown as ResizeObserverEntry;
  assert.equal(measureElementHeight(transformedEl, entry), 108);

  const rectOnlyEl = {
    offsetHeight: 0,
    getBoundingClientRect: () => ({ height: 64 }),
  } as unknown as Element;
  assert.equal(measureElementHeight(rectOnlyEl), 64);
});

test("buildVirtualSegments computes exact gap-adjusted spacers across top, middle, and bottom windows", () => {
  const itemCount = 400;
  const heights = Array.from(
    { length: itemCount },
    (_, index) => (index % 20 === 0 ? ESTIMATED_WORLD_MARKER_HEIGHT : ESTIMATED_BUBBLE_HEIGHT),
  );
  const expectedTotal = heights.reduce((sum, h) => sum + h, 0) + (itemCount - 1) * SUBTITLE_LIST_GAP;

  // Top window: no top spacer, bottom spacer present
  const top = makeVirtualItems(heights, Array.from({ length: 18 }, (_, i) => i), SUBTITLE_LIST_GAP, 48);
  assert.equal(top.totalSize, expectedTotal);
  const topBuilt = buildVirtualSegments(top.virtualItems, itemCount, top.totalSize, SUBTITLE_LIST_GAP, 48);
  assert.equal(topBuilt.topSpacerHeight, 0);
  assert.ok(topBuilt.bottomSpacerHeight > 0);
  assert.equal(topBuilt.segments[0]?.type, "item");
  assert.equal(topBuilt.segments.at(-1)?.type, "spacer");
  assert.equal(totalSegmentHeight(topBuilt.segments, heights, SUBTITLE_LIST_GAP), expectedTotal);

  // Middle window: both top and bottom spacers present
  const mid = makeVirtualItems(heights, Array.from({ length: 20 }, (_, i) => 194 + i), SUBTITLE_LIST_GAP, 48);
  const midBuilt = buildVirtualSegments(mid.virtualItems, itemCount, mid.totalSize, SUBTITLE_LIST_GAP, 48);
  assert.ok(midBuilt.topSpacerHeight > 0);
  assert.ok(midBuilt.bottomSpacerHeight > 0);
  assert.equal(totalSegmentHeight(midBuilt.segments, heights, SUBTITLE_LIST_GAP), expectedTotal);

  // Bottom window: top spacer present, no bottom spacer so :last-child styling is preserved
  const bottom = makeVirtualItems(heights, Array.from({ length: 20 }, (_, i) => 380 + i), SUBTITLE_LIST_GAP, 48);
  const bottomBuilt = buildVirtualSegments(bottom.virtualItems, itemCount, bottom.totalSize, SUBTITLE_LIST_GAP, 48);
  assert.ok(bottomBuilt.topSpacerHeight > 0);
  assert.equal(bottomBuilt.bottomSpacerHeight, 0);
  assert.equal(bottomBuilt.segments.at(-1)?.type, "item");
  assert.equal(totalSegmentHeight(bottomBuilt.segments, heights, SUBTITLE_LIST_GAP), expectedTotal);
});

test("buildVirtualSegments preserves pinned indices above and below the visible window with exact total height", () => {
  const itemCount = 200;
  const heights = Array.from({ length: itemCount }, (_, i) => 60 + (i % 5) * 25);
  const expectedTotal = heights.reduce((sum, h) => sum + h, 0) + (itemCount - 1) * SUBTITLE_LIST_GAP;

  // Pin index 5 (above window [90..110]) and index 190 (below window)
  const indices = [5, ...Array.from({ length: 21 }, (_, i) => 90 + i), 190];
  const { virtualItems, totalSize } = makeVirtualItems(heights, indices, SUBTITLE_LIST_GAP);
  const { segments } = buildVirtualSegments(virtualItems, itemCount, totalSize, SUBTITLE_LIST_GAP);

  const mounted = segments
    .filter((segment): segment is { type: "item"; index: number } => segment.type === "item")
    .map((segment) => segment.index);

  assert.equal(mounted[0], 5);
  assert.equal(mounted[1], 90);
  assert.equal(mounted[mounted.length - 2], 110);
  assert.equal(mounted[mounted.length - 1], 190);
  assert.equal(mounted.length, 23);
  assert.equal(totalSegmentHeight(segments, heights, SUBTITLE_LIST_GAP), expectedTotal);
});

test("buildVirtualSegments computes exact zero-gap spacers for learning lists", () => {
  const itemCount = 450;
  const heights = Array.from({ length: itemCount }, () => 76);
  const expectedTotal = itemCount * 76;

  const mid = makeVirtualItems(heights, Array.from({ length: 21 }, (_, i) => 219 + i), 0);
  const midBuilt = buildVirtualSegments(mid.virtualItems, itemCount, mid.totalSize, 0);
  assert.equal(midBuilt.topSpacerHeight, 219 * 76);
  assert.equal(midBuilt.bottomSpacerHeight, (itemCount - 240) * 76);
  assert.equal(totalSegmentHeight(midBuilt.segments, heights, 0), expectedTotal);

  const bottom = makeVirtualItems(heights, Array.from({ length: 15 }, (_, i) => 435 + i), 0);
  const bottomBuilt = buildVirtualSegments(bottom.virtualItems, itemCount, bottom.totalSize, 0);
  assert.equal(bottomBuilt.bottomSpacerHeight, 0);
  assert.equal(bottomBuilt.segments.at(-1)?.type, "item");
  assert.equal(totalSegmentHeight(bottomBuilt.segments, heights, 0), expectedTotal);
});

test("pruneStaleItemSizes evicts front-evicted and reset keys while keeping active measurements", () => {
  const cache = new Map<string | number, number>([
    ["id:1", 84],
    ["id:2", 96],
    ["id:3", 72],
    ["id:4", 110],
  ]);
  const active = ["id:3", "id:4", "id:5"];
  pruneStaleItemSizes(cache, active.length, (i) => active[i]);
  assert.deepEqual([...cache.entries()], [
    ["id:3", 72],
    ["id:4", 110],
  ]);

  pruneStaleItemSizes(cache, 0, (i) => active[i]);
  assert.equal(cache.size, 0);
});
