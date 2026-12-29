import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { RefObject } from "react";

import type { Subtitle } from "../types";

export const VIRTUALIZE_MIN_ITEMS = 40;
export const ESTIMATED_BUBBLE_HEIGHT = 72;
export const ESTIMATED_WORLD_MARKER_HEIGHT = 24;
export const SUBTITLE_LIST_GAP = 22;
export const DEFAULT_OVERSCAN_ITEMS = 6;
const DEFAULT_ROW_SELECTOR = ":scope > .message-group:not(.streaming-message), :scope > .world-marker";
const DEFAULT_FALLBACK_VIEWPORT_HEIGHT = 760;
const HEIGHT_CHANGE_EPSILON = 0.5;
const MAX_SYNC_LAYOUT_RESYNCS = 3;

function measureRowHeight(element: HTMLElement): number {
  return element.offsetHeight > 0
    ? element.offsetHeight
    : element.getBoundingClientRect().height;
}

export interface VirtualWindowRange {
  virtualized: boolean;
  startIndex: number;
  endIndex: number;
  topSpacerHeight: number;
  bottomSpacerHeight: number;
  totalHeight: number;
}

export type VirtualRenderSegment =
  | { type: "spacer"; key: string; height: number }
  | { type: "item"; index: number };

export function estimateSubtitleRowHeight(item: { source?: Subtitle["source"] }): number {
  return item.source === "world" ? ESTIMATED_WORLD_MARKER_HEIGHT : ESTIMATED_BUBBLE_HEIGHT;
}

export function subtitleRowKey(
  subtitle: Pick<Subtitle, "id" | "created_at" | "source">,
  index: number,
): string {
  return subtitle.id !== null
    ? `id:${subtitle.id}`
    : `ephemeral:${subtitle.created_at}:${subtitle.source ?? "speaker"}:${index}`;
}

export function detectPrependDelta(
  previousKeys: readonly string[],
  nextKeys: readonly string[],
): number {
  if (previousKeys.length === 0 || nextKeys.length <= previousKeys.length) return 0;
  const previousFirst = previousKeys[0];
  if (nextKeys[0] === previousFirst) return 0;
  for (let index = 1; index < nextKeys.length; index += 1) {
    if (nextKeys[index] !== previousFirst) continue;
    if (previousKeys.length > 1 && nextKeys[index + 1] !== previousKeys[1]) continue;
    return index;
  }
  return 0;
}

export function detectFrontEvictionDelta(
  previousKeys: readonly string[],
  nextKeys: readonly string[],
): number {
  if (previousKeys.length < 2 || nextKeys.length === 0) return 0;
  const nextFirst = nextKeys[0];
  if (previousKeys[0] === nextFirst) return 0;
  for (let index = 1; index < previousKeys.length; index += 1) {
    if (previousKeys[index] !== nextFirst) continue;
    if (nextKeys.length > 1 && previousKeys[index + 1] !== nextKeys[1]) continue;
    return index;
  }
  return 0;
}

export function listsShareIdentity(
  previousKeys: readonly string[],
  nextKeys: readonly string[],
): boolean {
  if (previousKeys.length === 0 || nextKeys.length === 0) return false;
  if (previousKeys[0] === nextKeys[0]) return true;
  if (previousKeys[previousKeys.length - 1] === nextKeys[nextKeys.length - 1]) return true;
  if (detectPrependDelta(previousKeys, nextKeys) > 0) return true;
  if (detectFrontEvictionDelta(previousKeys, nextKeys) > 0) return true;
  const prevSet = new Set(previousKeys);
  for (let index = 0; index < nextKeys.length; index += 1) {
    if (prevSet.has(nextKeys[index])) return true;
  }
  return false;
}

export function shiftMeasuredHeights(
  heights: ReadonlyMap<number, number>,
  delta: number,
  itemCount: number,
): Map<number, number> {
  const shifted = new Map<number, number>();
  if (itemCount <= 0) return shifted;
  for (const [index, height] of heights) {
    const nextIndex = index + delta;
    if (nextIndex >= 0 && nextIndex < itemCount) {
      shifted.set(nextIndex, height);
    }
  }
  return shifted;
}

export function computePrefixOffsets(
  heights: ArrayLike<number>,
  gap = SUBTITLE_LIST_GAP,
): Float64Array {
  const offsets = new Float64Array(heights.length + 1);
  let total = 0;
  for (let index = 0; index < heights.length; index += 1) {
    offsets[index] = total;
    total += heights[index] + gap;
  }
  offsets[heights.length] = total;
  return offsets;
}

function findFirstVisibleIndex(
  itemCount: number,
  offsets: ArrayLike<number>,
  heights: ArrayLike<number>,
  relativeScrollTop: number,
): number {
  let low = 0;
  let high = itemCount - 1;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (offsets[mid] + heights[mid] <= relativeScrollTop) {
      low = mid + 1;
    } else {
      high = mid;
    }
  }
  return low;
}

function findLastVisibleIndex(
  itemCount: number,
  offsets: ArrayLike<number>,
  viewportBottom: number,
): number {
  let low = 0;
  let high = itemCount - 1;
  while (low < high) {
    const mid = (low + high + 1) >>> 1;
    if (offsets[mid] < viewportBottom) {
      low = mid;
    } else {
      high = mid - 1;
    }
  }
  return low;
}

export function computeVirtualWindow({
  itemCount,
  offsets,
  heights,
  scrollTop,
  viewportHeight,
  listOffsetTop = 0,
  overscan = DEFAULT_OVERSCAN_ITEMS,
  gap = SUBTITLE_LIST_GAP,
  minVirtualizeItems = VIRTUALIZE_MIN_ITEMS,
}: {
  itemCount: number;
  offsets: ArrayLike<number>;
  heights: ArrayLike<number>;
  scrollTop: number;
  viewportHeight: number;
  listOffsetTop?: number;
  overscan?: number;
  gap?: number;
  minVirtualizeItems?: number;
}): VirtualWindowRange {
  if (itemCount <= 0) {
    return {
      virtualized: false,
      startIndex: 0,
      endIndex: -1,
      topSpacerHeight: 0,
      bottomSpacerHeight: 0,
      totalHeight: 0,
    };
  }

  const totalHeight = Math.max(0, offsets[itemCount] - gap);
  if (itemCount <= minVirtualizeItems) {
    return {
      virtualized: false,
      startIndex: 0,
      endIndex: itemCount - 1,
      topSpacerHeight: 0,
      bottomSpacerHeight: 0,
      totalHeight,
    };
  }

  const relativeScrollTop = Math.max(0, scrollTop - listOffsetTop);
  const effectiveViewportHeight = viewportHeight > 0 ? viewportHeight : DEFAULT_FALLBACK_VIEWPORT_HEIGHT;
  const viewportBottom = relativeScrollTop + effectiveViewportHeight;

  const firstVisible = findFirstVisibleIndex(itemCount, offsets, heights, relativeScrollTop);
  const lastVisible = findLastVisibleIndex(itemCount, offsets, viewportBottom);

  const startIndex = Math.max(0, firstVisible - overscan);
  const endIndex = Math.min(itemCount - 1, Math.max(firstVisible, lastVisible) + overscan);

  const topSpacerHeight = startIndex > 0
    ? Math.max(0, offsets[startIndex] - gap)
    : 0;
  const bottomSpacerHeight = endIndex < itemCount - 1
    ? Math.max(0, offsets[itemCount] - offsets[endIndex + 1] - gap)
    : 0;

  return {
    virtualized: true,
    startIndex,
    endIndex,
    topSpacerHeight,
    bottomSpacerHeight,
    totalHeight,
  };
}

export function buildRenderSegments({
  itemCount,
  startIndex,
  endIndex,
  offsets,
  gap = SUBTITLE_LIST_GAP,
  pinnedIndices = [],
}: {
  itemCount: number;
  startIndex: number;
  endIndex: number;
  offsets: ArrayLike<number>;
  gap?: number;
  pinnedIndices?: readonly number[];
}): VirtualRenderSegment[] {
  if (itemCount <= 0 || endIndex < startIndex) return [];

  const pinnedBefore: number[] = [];
  const pinnedAfter: number[] = [];
  if (pinnedIndices.length > 0) {
    const seen = new Set<number>();
    for (const rawIndex of pinnedIndices) {
      if (rawIndex < 0 || rawIndex >= itemCount || seen.has(rawIndex)) continue;
      seen.add(rawIndex);
      if (rawIndex < startIndex) pinnedBefore.push(rawIndex);
      else if (rawIndex > endIndex) pinnedAfter.push(rawIndex);
    }
    pinnedBefore.sort((left, right) => left - right);
    pinnedAfter.sort((left, right) => left - right);
  }

  const segments: VirtualRenderSegment[] = [];
  const pushSpacer = (fromIndex: number, toIndex: number, key: string) => {
    if (toIndex < fromIndex) return;
    const height = Math.max(0, offsets[toIndex + 1] - offsets[fromIndex] - gap);
    if (height > 0) {
      segments.push({ type: "spacer", key, height });
    }
  };

  let cursor = 0;
  for (const pinned of pinnedBefore) {
    pushSpacer(cursor, pinned - 1, `spacer-${cursor}-${pinned - 1}`);
    segments.push({ type: "item", index: pinned });
    cursor = pinned + 1;
  }

  if (cursor < startIndex) {
    pushSpacer(cursor, startIndex - 1, pinnedBefore.length === 0 ? "spacer-top" : `spacer-${cursor}-${startIndex - 1}`);
  }

  for (let index = startIndex; index <= endIndex; index += 1) {
    segments.push({ type: "item", index });
  }
  cursor = endIndex + 1;

  for (const pinned of pinnedAfter) {
    pushSpacer(cursor, pinned - 1, `spacer-${cursor}-${pinned - 1}`);
    segments.push({ type: "item", index: pinned });
    cursor = pinned + 1;
  }

  if (cursor < itemCount) {
    pushSpacer(cursor, itemCount - 1, pinnedAfter.length === 0 ? "spacer-bottom" : `spacer-${cursor}-${itemCount - 1}`);
  }

  return segments;
}

export function bottomAnchorScrollTop({
  itemCount,
  offsets,
  viewportHeight,
  listOffsetTop = 0,
  gap = SUBTITLE_LIST_GAP,
}: {
  itemCount: number;
  offsets: ArrayLike<number>;
  viewportHeight: number;
  listOffsetTop?: number;
  gap?: number;
}): number {
  if (itemCount <= 0) return listOffsetTop;
  const totalHeight = Math.max(0, offsets[itemCount] - gap);
  const effectiveViewportHeight = viewportHeight > 0 ? viewportHeight : DEFAULT_FALLBACK_VIEWPORT_HEIGHT;
  return listOffsetTop + Math.max(0, totalHeight - effectiveViewportHeight);
}

export interface UseSubtitleVirtualWindowOptions {
  items: readonly Subtitle[];
  scrollContainerRef: RefObject<HTMLDivElement | null>;
  listRef: RefObject<HTMLElement | null>;
  pinnedIndices?: readonly number[];
  overscan?: number;
  gap?: number;
  rowSelector?: string;
  estimateRowHeight?: (item: Subtitle) => number;
  disabled?: boolean;
  anchorBottom?: boolean;
  onStickToBottom?: () => void;
}

export interface SubtitleVirtualWindowResult {
  virtualized: boolean;
  startIndex: number;
  endIndex: number;
  topSpacerHeight: number;
  bottomSpacerHeight: number;
  totalHeight: number;
  segments: VirtualRenderSegment[];
  scrollToIndex: (index: number) => void;
  syncScroll: (scrollTop?: number) => void;
}

function measureListOffsetTop(
  scrollRegion: HTMLElement,
  list: HTMLElement,
  rowSelector: string,
): number {
  const firstListChild = list.querySelector<HTMLElement>(
    `[data-virtual-spacer], ${rowSelector}`,
  );
  const anchor = firstListChild ?? list;
  const scrollRect = scrollRegion.getBoundingClientRect();
  const anchorRect = anchor.getBoundingClientRect();
  return Math.max(0, anchorRect.top - scrollRect.top + scrollRegion.scrollTop);
}

type VisibleRowAnchor = {
  id: string;
  topOffset: number;
};

function captureVisibleRowAnchor(
  scrollRegion: HTMLElement,
  list: HTMLElement,
): VisibleRowAnchor | null {
  const scrollTopEdge = scrollRegion.getBoundingClientRect().top;
  const scrollPadTop = parseFloat(window.getComputedStyle(scrollRegion).scrollPaddingTop) || 0;
  const visibleTopEdge = scrollTopEdge + scrollPadTop;
  let fallback: VisibleRowAnchor | null = null;
  for (const row of list.querySelectorAll<HTMLElement>("[data-subtitle-id]")) {
    const rect = row.getBoundingClientRect();
    const id = row.dataset.subtitleId;
    if (!id) continue;
    if (!fallback && rect.bottom > scrollTopEdge) {
      fallback = { id, topOffset: rect.top - scrollTopEdge };
    }
    if (rect.bottom > visibleTopEdge) {
      return { id, topOffset: rect.top - scrollTopEdge };
    }
  }
  return fallback;
}

function findSubtitleRowById(list: HTMLElement, id: string): HTMLElement | null {
  for (const row of list.querySelectorAll<HTMLElement>("[data-subtitle-id]")) {
    if (row.dataset.subtitleId === id) return row;
  }
  return null;
}

export function useSubtitleVirtualWindow({
  items,
  scrollContainerRef,
  listRef,
  pinnedIndices,
  overscan = DEFAULT_OVERSCAN_ITEMS,
  gap = SUBTITLE_LIST_GAP,
  rowSelector = DEFAULT_ROW_SELECTOR,
  estimateRowHeight = estimateSubtitleRowHeight,
  disabled = false,
  anchorBottom = false,
  onStickToBottom,
}: UseSubtitleVirtualWindowOptions): SubtitleVirtualWindowResult {
  const measuredHeightsRef = useRef<Map<number, number>>(new Map());
  const committedKeysRef = useRef<string[]>([]);
  const scrollTopRef = useRef(0);
  const viewportHeightRef = useRef(0);
  const listOffsetTopRef = useRef(0);
  const layoutSyncCountRef = useRef(0);
  const hasSyncedScrollRef = useRef(false);
  const needsBottomPinRef = useRef(false);
  const visibleAnchorRef = useRef<VisibleRowAnchor | null>(null);
  const lastDomScrollTopRef = useRef(0);
  const anchorBottomRef = useRef(anchorBottom);
  anchorBottomRef.current = anchorBottom;
  const rangeRef = useRef<{ startIndex: number; endIndex: number }>({ startIndex: 0, endIndex: -1 });
  const [, setVersion] = useState(0);

  const keys = useMemo(
    () => items.map((item, index) => subtitleRowKey(item, index)),
    [items],
  );

  // Purely detect prepend, front eviction, or conversation switch against the last committed keys
  // so React StrictMode double-renders produce identical results without mutating refs during render.
  const previousKeys = committedKeysRef.current;
  const prependDelta = detectPrependDelta(previousKeys, keys);
  const frontEvictionDelta = prependDelta === 0 ? detectFrontEvictionDelta(previousKeys, keys) : 0;
  const listPopulated = previousKeys.length === 0 && keys.length > 0;
  const resetCache = previousKeys.length > 0
    && (
      keys.length === 0
      || (prependDelta === 0 && frontEvictionDelta === 0 && !listsShareIdentity(previousKeys, keys))
    );
  const shouldAnchorBottom = anchorBottom && !disabled && keys.length > 0 && (!hasSyncedScrollRef.current || resetCache || listPopulated);

  const heights = new Float64Array(items.length);
  const currentHeights = measuredHeightsRef.current;
  for (let index = 0; index < items.length; index += 1) {
    let cached: number | undefined;
    if (!resetCache) {
      if (prependDelta > 0) {
        cached = index >= prependDelta ? currentHeights.get(index - prependDelta) : undefined;
      } else if (frontEvictionDelta > 0) {
        cached = currentHeights.get(index + frontEvictionDelta);
      } else {
        cached = currentHeights.get(index);
      }
    }
    heights[index] = cached ?? estimateRowHeight(items[index]);
  }
  const offsets = computePrefixOffsets(heights, gap);

  let effectiveScrollTop = scrollTopRef.current;
  if (shouldAnchorBottom) {
    effectiveScrollTop = bottomAnchorScrollTop({
      itemCount: items.length,
      offsets,
      viewportHeight: viewportHeightRef.current,
      listOffsetTop: listOffsetTopRef.current,
      gap,
    });
  } else if (prependDelta > 0) {
    effectiveScrollTop += offsets[prependDelta];
  } else if (frontEvictionDelta > 0) {
    const fallbackHeight = estimateRowHeight({ source: "speaker" } as Subtitle);
    let evictedHeight = 0;
    for (let index = 0; index < frontEvictionDelta; index += 1) {
      evictedHeight += (currentHeights.get(index) ?? fallbackHeight) + gap;
    }
    effectiveScrollTop = Math.max(0, effectiveScrollTop - evictedHeight);
  }

  const shouldVirtualize = !disabled && items.length > VIRTUALIZE_MIN_ITEMS;
  const windowRange = computeVirtualWindow({
    itemCount: items.length,
    offsets,
    heights,
    scrollTop: effectiveScrollTop,
    viewportHeight: viewportHeightRef.current,
    listOffsetTop: listOffsetTopRef.current,
    overscan,
    gap,
    minVirtualizeItems: shouldVirtualize ? VIRTUALIZE_MIN_ITEMS : Number.MAX_SAFE_INTEGER,
  });

  const segments = windowRange.virtualized
    ? buildRenderSegments({
        itemCount: items.length,
        startIndex: windowRange.startIndex,
        endIndex: windowRange.endIndex,
        offsets,
        gap,
        pinnedIndices,
      })
    : items.map((_, index): VirtualRenderSegment => ({ type: "item", index }));

  const layoutRef = useRef({
    itemCount: items.length,
    offsets,
    heights,
    overscan,
    gap,
    shouldVirtualize,
  });
  layoutRef.current = {
    itemCount: items.length,
    offsets,
    heights,
    overscan,
    gap,
    shouldVirtualize,
  };
  rangeRef.current = { startIndex: windowRange.startIndex, endIndex: windowRange.endIndex };

  const bumpVersion = useCallback(() => {
    setVersion((current) => current + 1);
  }, []);

  const syncScroll = useCallback((explicitScrollTop?: number) => {
    const scrollRegion = scrollContainerRef.current;
    const list = listRef.current;
    if (!scrollRegion) return;

    const nextScrollTop = explicitScrollTop ?? scrollRegion.scrollTop;
    const nextViewportHeight = scrollRegion.clientHeight;
    const nextListOffsetTop = list ? measureListOffsetTop(scrollRegion, list, rowSelector) : listOffsetTopRef.current;

    const viewportChanged = Math.abs(nextViewportHeight - viewportHeightRef.current) >= HEIGHT_CHANGE_EPSILON;
    scrollTopRef.current = nextScrollTop;
    viewportHeightRef.current = nextViewportHeight;
    listOffsetTopRef.current = nextListOffsetTop;

    const {
      itemCount,
      offsets: currentOffsets,
      heights: currentRowHeights,
      overscan: currentOverscan,
      gap: currentGap,
      shouldVirtualize: active,
    } = layoutRef.current;
    if (!active) return;

    const nextWindow = computeVirtualWindow({
      itemCount,
      offsets: currentOffsets,
      heights: currentRowHeights,
      scrollTop: nextScrollTop,
      viewportHeight: nextViewportHeight,
      listOffsetTop: nextListOffsetTop,
      overscan: currentOverscan,
      gap: currentGap,
      minVirtualizeItems: VIRTUALIZE_MIN_ITEMS,
    });

    if (
      viewportChanged
      || nextWindow.startIndex !== rangeRef.current.startIndex
      || nextWindow.endIndex !== rangeRef.current.endIndex
    ) {
      bumpVersion();
    }
  }, [bumpVersion, listRef, rowSelector, scrollContainerRef]);

  const scrollToIndex = useCallback((index: number) => {
    const scrollRegion = scrollContainerRef.current;
    const list = listRef.current;
    const { itemCount, offsets: currentOffsets, heights: currentRowHeights } = layoutRef.current;
    if (!scrollRegion || index < 0 || index >= itemCount) return;

    const listOffsetTop = list ? measureListOffsetTop(scrollRegion, list, rowSelector) : listOffsetTopRef.current;
    const viewportHeight = scrollRegion.clientHeight || viewportHeightRef.current || DEFAULT_FALLBACK_VIEWPORT_HEIGHT;
    const itemTop = listOffsetTop + currentOffsets[index];
    const itemHeight = currentRowHeights[index];
    const targetScrollTop = Math.max(0, itemTop - viewportHeight / 2 + itemHeight / 2);

    scrollRegion.scrollTop = targetScrollTop;
    listOffsetTopRef.current = listOffsetTop;
    viewportHeightRef.current = viewportHeight;
    scrollTopRef.current = scrollRegion.scrollTop;
    lastDomScrollTopRef.current = scrollRegion.scrollTop;
    visibleAnchorRef.current = null;
    layoutSyncCountRef.current = 0;
    bumpVersion();
  }, [bumpVersion, listRef, rowSelector, scrollContainerRef]);

  // Commit shifted heights, synchronously measure mounted rows before window resync, and stabilize anchors.
  useLayoutEffect(() => {
    if (resetCache) {
      measuredHeightsRef.current = new Map();
      visibleAnchorRef.current = null;
      if (keys.length === 0) {
        hasSyncedScrollRef.current = false;
        needsBottomPinRef.current = false;
      }
    } else if (prependDelta > 0) {
      measuredHeightsRef.current = shiftMeasuredHeights(measuredHeightsRef.current, prependDelta, items.length);
      scrollTopRef.current = effectiveScrollTop;
    } else if (frontEvictionDelta > 0) {
      measuredHeightsRef.current = shiftMeasuredHeights(measuredHeightsRef.current, -frontEvictionDelta, items.length);
      scrollTopRef.current = effectiveScrollTop;
    }
    committedKeysRef.current = keys;

    const scrollRegion = scrollContainerRef.current;
    const list = listRef.current;
    let rowHeightsChanged = false;

    if (list && shouldVirtualize) {
      const mountedIndices: number[] = [];
      for (const segment of segments) {
        if (segment.type === "item") mountedIndices.push(segment.index);
      }
      const rowElements = list.querySelectorAll<HTMLElement>(rowSelector);
      if (rowElements.length === mountedIndices.length) {
        for (let position = 0; position < rowElements.length; position += 1) {
          const index = mountedIndices[position];
          const measuredHeight = measureRowHeight(rowElements[position]);
          if (!(measuredHeight > 0)) continue;
          const previous = measuredHeightsRef.current.get(index);
          if (previous !== undefined && Math.abs(previous - measuredHeight) <= HEIGHT_CHANGE_EPSILON) {
            continue;
          }
          measuredHeightsRef.current.set(index, measuredHeight);
          layoutRef.current.heights[index] = measuredHeight;
          rowHeightsChanged = true;
        }
        if (rowHeightsChanged) {
          layoutRef.current.offsets = computePrefixOffsets(layoutRef.current.heights, gap);
          if (anchorBottom) needsBottomPinRef.current = true;
        }
      }
    }

    if (scrollRegion && list) {
      if (!anchorBottom) {
        needsBottomPinRef.current = false;
      } else if (!disabled && keys.length > 0 && (shouldAnchorBottom || needsBottomPinRef.current)) {
        needsBottomPinRef.current = false;
        onStickToBottom?.();
      }

      const prevAnchor = visibleAnchorRef.current;
      if (
        !anchorBottom
        && !disabled
        && !resetCache
        && !listPopulated
        && prependDelta === 0
        && prevAnchor !== null
        && Math.abs(scrollRegion.scrollTop - lastDomScrollTopRef.current) <= HEIGHT_CHANGE_EPSILON
      ) {
        const anchorRow = findSubtitleRowById(list, prevAnchor.id);
        if (anchorRow) {
          const currentOffset = anchorRow.getBoundingClientRect().top - scrollRegion.getBoundingClientRect().top;
          const drift = currentOffset - prevAnchor.topOffset;
          if (Math.abs(drift) > HEIGHT_CHANGE_EPSILON) {
            scrollRegion.scrollTop = Math.max(0, scrollRegion.scrollTop + drift);
          }
        } else if (frontEvictionDelta > 0) {
          scrollRegion.scrollTop = effectiveScrollTop;
        }
      }

      if (!disabled && keys.length > 0) {
        hasSyncedScrollRef.current = true;
      }
      listOffsetTopRef.current = measureListOffsetTop(scrollRegion, list, rowSelector);
      if (viewportHeightRef.current === 0 && scrollRegion.clientHeight > 0) {
        viewportHeightRef.current = scrollRegion.clientHeight;
      }

      const scrollMismatch = prependDelta === 0
        && (
          Math.abs(scrollRegion.scrollTop - scrollTopRef.current) > HEIGHT_CHANGE_EPSILON
          || Math.abs(scrollRegion.scrollTop - effectiveScrollTop) > HEIGHT_CHANGE_EPSILON
        );

      if (rowHeightsChanged) {
        scrollTopRef.current = scrollRegion.scrollTop;
        bumpVersion();
      } else if (scrollMismatch) {
        if (layoutSyncCountRef.current < MAX_SYNC_LAYOUT_RESYNCS) {
          layoutSyncCountRef.current += 1;
          syncScroll(scrollRegion.scrollTop);
        } else {
          scrollTopRef.current = scrollRegion.scrollTop;
        }
      } else {
        layoutSyncCountRef.current = 0;
      }

      lastDomScrollTopRef.current = scrollRegion.scrollTop;
      visibleAnchorRef.current = !anchorBottom && !disabled && keys.length > 0
        ? captureVisibleRowAnchor(scrollRegion, list)
        : null;
    }
  });

  useEffect(() => {
    layoutSyncCountRef.current = 0;
  });

  // Track scrollTop and clientHeight of scrollContainerRef.
  useEffect(() => {
    const scrollRegion = scrollContainerRef.current;
    if (!scrollRegion) return;

    const onScroll = () => {
      layoutSyncCountRef.current = 0;
      lastDomScrollTopRef.current = scrollRegion.scrollTop;
      if (!anchorBottomRef.current && listRef.current) {
        visibleAnchorRef.current = captureVisibleRowAnchor(scrollRegion, listRef.current);
      }
      syncScroll();
    };
    scrollRegion.addEventListener("scroll", onScroll, { passive: true });

    const resizeObserver = typeof ResizeObserver !== "undefined"
      ? new ResizeObserver(() => syncScroll())
      : null;
    resizeObserver?.observe(scrollRegion);

    syncScroll();
    return () => {
      scrollRegion.removeEventListener("scroll", onScroll);
      resizeObserver?.disconnect();
    };
  }, [listRef, scrollContainerRef, syncScroll]);

  const pinnedKey = pinnedIndices?.length ? pinnedIndices.join(",") : "";
  const mountedRangeKey = `${shouldVirtualize ? 1 : 0}:${windowRange.startIndex}:${windowRange.endIndex}:${items.length}:${pinnedKey}`;

  // Observe mounted subtitle rows with a single ResizeObserver for async post-mount height changes.
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list || !shouldVirtualize || typeof ResizeObserver === "undefined") return;

    const mountedIndices: number[] = [];
    for (const segment of segments) {
      if (segment.type === "item") mountedIndices.push(segment.index);
    }

    const rowElements = list.querySelectorAll<HTMLElement>(rowSelector);
    if (rowElements.length !== mountedIndices.length) return;

    const elementToIndex = new WeakMap<Element, number>();

    const recordHeight = (index: number, measuredHeight: number) => {
      if (!(measuredHeight > 0)) return false;
      const previous = measuredHeightsRef.current.get(index);
      if (previous !== undefined && Math.abs(previous - measuredHeight) <= HEIGHT_CHANGE_EPSILON) {
        return false;
      }
      measuredHeightsRef.current.set(index, measuredHeight);
      return true;
    };

    const observer = new ResizeObserver((entries) => {
      let updated = false;
      for (const entry of entries) {
        const index = elementToIndex.get(entry.target);
        if (index === undefined) continue;
        const height = entry.borderBoxSize?.[0]?.blockSize
          ?? measureRowHeight(entry.target as HTMLElement);
        if (recordHeight(index, height)) {
          updated = true;
        }
      }
      if (updated) {
        if (anchorBottomRef.current) needsBottomPinRef.current = true;
        bumpVersion();
      }
    });

    for (let position = 0; position < rowElements.length; position += 1) {
      const element = rowElements[position];
      elementToIndex.set(element, mountedIndices[position]);
      observer.observe(element);
    }

    return () => observer.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- mountedRangeKey captures the exact mounted indices
  }, [bumpVersion, listRef, mountedRangeKey, rowSelector, shouldVirtualize]);

  return {
    virtualized: windowRange.virtualized,
    startIndex: windowRange.startIndex,
    endIndex: windowRange.endIndex,
    topSpacerHeight: windowRange.topSpacerHeight,
    bottomSpacerHeight: windowRange.bottomSpacerHeight,
    totalHeight: windowRange.totalHeight,
    segments,
    scrollToIndex,
    syncScroll,
  };
}
