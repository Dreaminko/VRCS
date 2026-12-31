import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { RefObject } from "react";
import {
  defaultRangeExtractor,
  observeElementRect,
  useVirtualizer,
  type Key,
  type Range,
  type Rect,
  type VirtualItem,
  type Virtualizer,
} from "@tanstack/react-virtual";

export const VIRTUALIZE_MIN_ITEMS = 40;
export const DEFAULT_OVERSCAN_ITEMS = 6;

const DEFAULT_VIEWPORT_HEIGHT = 760;
const OFFSET_EPSILON = 0.5;
const MIN_CACHED_ITEM_SIZES = 512;
const NOOP_MEASURE_ELEMENT = () => {};

function resolveItemKey(index: number, getItemKey?: (index: number) => Key): Key {
  return getItemKey ? getItemKey(index) : index;
}

function listContainsEitherKey(
  count: number,
  getItemKey: ((index: number) => Key) | undefined,
  firstTarget: Key | null,
  secondTarget: Key | null,
): boolean {
  // Scan inward from both ends so append + front-eviction matches prevLastKey in O(1).
  for (let left = 0, right = count - 1; left <= right; left += 1, right -= 1) {
    const leftKey = resolveItemKey(left, getItemKey);
    if (leftKey === firstTarget || leftKey === secondTarget) return true;
    if (right !== left) {
      const rightKey = resolveItemKey(right, getItemKey);
      if (rightKey === firstTarget || rightKey === secondTarget) return true;
    }
  }
  return false;
}

function findIndexByKey(
  count: number,
  getItemKey: ((index: number) => Key) | undefined,
  targetKey: Key,
): number {
  for (let index = 0; index < count; index += 1) {
    if (resolveItemKey(index, getItemKey) === targetKey) return index;
  }
  return -1;
}

export function pruneStaleItemSizes(
  itemSizeCache: Map<Key, number>,
  count: number,
  getItemKey?: (index: number) => Key,
): void {
  if (itemSizeCache.size === 0) return;
  if (count <= 0) {
    itemSizeCache.clear();
    return;
  }
  const activeKeys = new Set<Key>();
  for (let index = 0; index < count; index += 1) {
    activeKeys.add(resolveItemKey(index, getItemKey));
  }
  for (const key of itemSizeCache.keys()) {
    if (!activeKeys.has(key)) {
      itemSizeCache.delete(key);
    }
  }
}

export type VirtualRenderSegment =
  | { type: "spacer"; key: string; height: number }
  | { type: "item"; index: number };

export interface UseVirtualListOptions<TScrollElement extends HTMLElement = HTMLElement> {
  count: number;
  getScrollElement: () => TScrollElement | null;
  listRef?: RefObject<HTMLElement | null>;
  estimateSize: (index: number) => number;
  getItemKey?: (index: number) => Key;
  overscan?: number;
  gap?: number;
  minItems?: number;
  disabled?: boolean;
  pinnedIndices?: readonly number[];
  anchorBottom?: boolean;
  onStickToBottom?: () => void;
  initialViewportHeight?: number;
}

export interface VirtualListScrollOptions {
  align?: "nearest" | "center" | "start" | "end";
  block?: "nearest" | "center" | "start" | "end";
  onSettled?: () => void;
}

export interface VirtualListResult {
  virtualized: boolean;
  startIndex: number;
  endIndex: number;
  topSpacerHeight: number;
  bottomSpacerHeight: number;
  totalHeight: number;
  segments: VirtualRenderSegment[];
  measureElement: (node: HTMLElement | null) => void;
  scrollToIndex: (index: number, options?: VirtualListScrollOptions) => void;
  syncScroll: (scrollTop?: number) => void;
}

/**
 * Custom height reader for TanStack Virtual `measureElement` that prefers
 * untransformed CSS layout dimensions (`borderBoxSize` / `offsetHeight`) over
 * `getBoundingClientRect().height` so ancestor CSS transforms do not skew
 * cached row heights.
 */
export function measureElementHeight(
  element: Element,
  entry?: ResizeObserverEntry,
): number {
  const borderBoxBlockSize = entry?.borderBoxSize?.[0]?.blockSize;
  if (typeof borderBoxBlockSize === "number" && borderBoxBlockSize > 0) {
    return borderBoxBlockSize;
  }
  const htmlElement = element as HTMLElement;
  if (typeof htmlElement.offsetHeight === "number" && htmlElement.offsetHeight > 0) {
    return htmlElement.offsetHeight;
  }
  const rectHeight = element.getBoundingClientRect?.().height;
  return typeof rectHeight === "number" && rectHeight > 0 ? rectHeight : 0;
}

/**
 * Converts TanStack Virtual's sorted `VirtualItem[]` into flow-layout segments
 * with gap-adjusted spacer heights so CSS layout classes and `:last-child`
 * semantics remain unchanged.
 */
export function buildVirtualSegments(
  virtualItems: readonly VirtualItem[],
  count: number,
  totalSize: number,
  gap = 0,
  scrollMargin = 0,
): {
  segments: VirtualRenderSegment[];
  topSpacerHeight: number;
  bottomSpacerHeight: number;
} {
  if (count <= 0 || virtualItems.length === 0) {
    return { segments: [], topSpacerHeight: 0, bottomSpacerHeight: 0 };
  }

  const segments: VirtualRenderSegment[] = [];
  let topSpacerHeight = 0;
  let bottomSpacerHeight = 0;

  const firstItem = virtualItems[0];
  if (firstItem.index > 0) {
    const offset = firstItem.start - scrollMargin;
    const height = Math.max(0, offset - gap);
    if (height > 0) {
      topSpacerHeight = height;
      segments.push({ type: "spacer", key: "spacer-top", height });
    }
  }

  for (let i = 0; i < virtualItems.length; i += 1) {
    const item = virtualItems[i];
    if (i > 0) {
      const prev = virtualItems[i - 1];
      if (item.index > prev.index + 1) {
        const span = item.start - prev.end;
        const height = Math.max(0, span - 2 * gap);
        if (height > 0) {
          segments.push({
            type: "spacer",
            key: `spacer-${prev.index + 1}-${item.index - 1}`,
            height,
          });
        }
      }
    }
    segments.push({ type: "item", index: item.index });
  }

  const lastItem = virtualItems[virtualItems.length - 1];
  if (lastItem.index < count - 1) {
    const remaining = totalSize - (lastItem.end - scrollMargin);
    const height = Math.max(0, remaining - gap);
    if (height > 0) {
      bottomSpacerHeight = height;
      segments.push({ type: "spacer", key: "spacer-bottom", height });
    }
  }

  return { segments, topSpacerHeight, bottomSpacerHeight };
}

function observeNonZeroElementRect<TScrollElement extends HTMLElement>(
  instance: Virtualizer<TScrollElement, HTMLElement>,
  cb: (rect: Rect) => void,
) {
  return observeElementRect(instance, (rect) => {
    if (rect.height > 0) {
      cb(rect);
    }
  });
}

function measureListScrollMargin(
  scrollElement: HTMLElement,
  listElement: HTMLElement,
): number {
  if (scrollElement === listElement) return 0;
  const firstChild = listElement.querySelector<HTMLElement>(
    "[data-virtual-spacer], [data-index]",
  );
  const anchor = firstChild ?? listElement;
  const scrollRect = scrollElement.getBoundingClientRect();
  const anchorRect = anchor.getBoundingClientRect();
  return Math.max(0, anchorRect.top - scrollRect.top + scrollElement.scrollTop);
}

interface ReadingAnchor {
  key: Key;
  start: number;
  scrollTop: number;
}

export function useVirtualList<TScrollElement extends HTMLElement = HTMLElement>({
  count,
  getScrollElement,
  listRef,
  estimateSize,
  getItemKey,
  overscan = DEFAULT_OVERSCAN_ITEMS,
  gap = 0,
  minItems = VIRTUALIZE_MIN_ITEMS,
  disabled = false,
  pinnedIndices,
  anchorBottom = false,
  onStickToBottom,
  initialViewportHeight = DEFAULT_VIEWPORT_HEIGHT,
}: UseVirtualListOptions<TScrollElement>): VirtualListResult {
  const shouldVirtualize = !disabled && count > minItems;
  const [scrollMargin, setScrollMargin] = useState(0);
  const [, setLayoutSyncTick] = useState(0);

  const anchorBottomRef = useRef(anchorBottom);
  anchorBottomRef.current = anchorBottom;
  const onStickToBottomRef = useRef(onStickToBottom);
  onStickToBottomRef.current = onStickToBottom;
  const hasInitializedBottomRef = useRef(false);
  const prevCountRef = useRef(count);
  const prevFirstKeyRef = useRef<Key | null>(null);
  const prevLastKeyRef = useRef<Key | null>(null);
  const readingAnchorRef = useRef<ReadingAnchor | null>(null);
  const pendingPrependAnchorRef = useRef<{ key: Key; viewportOffset: number; remainingPasses: number } | null>(null);

  const rangeExtractor = useCallback((range: Range): number[] => {
    const base = defaultRangeExtractor(range);
    if (!pinnedIndices || pinnedIndices.length === 0) return base;
    const merged = new Set(base);
    for (const index of pinnedIndices) {
      if (index >= 0 && index < range.count) {
        merged.add(index);
      }
    }
    return [...merged].sort((left, right) => left - right);
  }, [pinnedIndices]);

  const virtualizer = useVirtualizer<TScrollElement, HTMLElement>({
    count: shouldVirtualize ? count : 0,
    getScrollElement,
    estimateSize,
    getItemKey,
    overscan,
    gap,
    scrollMargin,
    enabled: shouldVirtualize,
    rangeExtractor,
    observeElementRect: observeNonZeroElementRect,
    measureElement: measureElementHeight,
    initialRect: { width: 0, height: initialViewportHeight },
    useFlushSync: false,
  });

  // When reading history (!anchorBottom), adjust scroll position whenever an item
  // above the visible viewport changes size (e.g. delayed multiline translations or
  // unmeasured rows mounted while scrolling upward). On first measurement, also
  // compensate rows straddling the top fold (item.start < currentOffset) so the
  // estimate-to-actual delta does not shift visible rows below them. When following
  // bottom, defer to onStickToBottom instead.
  virtualizer.shouldAdjustScrollPositionOnItemSizeChange = (item, _delta, instance) => {
    if (anchorBottomRef.current || pendingPrependAnchorRef.current) return false;
    const currentOffset = instance.scrollOffset ?? 0;
    const isFirstMeasure = !instance.itemSizeCache.has(item.key);
    return isFirstMeasure ? item.start < currentOffset : item.end <= currentOffset;
  };

  // Keep scrollMargin synced when scroll container and list container differ.
  useLayoutEffect(() => {
    if (!shouldVirtualize || !listRef) return;
    const scrollElement = getScrollElement();
    const listElement = listRef.current;
    if (!scrollElement || !listElement || scrollElement === listElement) return;
    const measured = measureListScrollMargin(scrollElement, listElement);
    setScrollMargin((current) => (Math.abs(current - measured) > OFFSET_EPSILON ? measured : current));
  });

  const syncScroll = useCallback((explicitScrollTop?: number) => {
    const scrollElement = getScrollElement();
    if (!scrollElement) return;
    const targetOffset = explicitScrollTop ?? scrollElement.scrollTop;
    if (shouldVirtualize) {
      if (Math.abs((virtualizer.scrollOffset ?? 0) - targetOffset) > OFFSET_EPSILON) {
        virtualizer.scrollToOffset(targetOffset, { behavior: "auto" });
      } else {
        virtualizer.measure();
      }
    }
  }, [getScrollElement, shouldVirtualize, virtualizer]);

  const scrollToIndex = useCallback((
    index: number,
    options?: VirtualListScrollOptions,
  ) => {
    if (index < 0 || index >= count) return;
    const requestedAlign = options?.align ?? options?.block ?? "nearest";
    if (shouldVirtualize) {
      const tanstackAlign = requestedAlign === "nearest" ? "auto" : requestedAlign;
      virtualizer.scrollToIndex(index, {
        align: tanstackAlign,
        behavior: "auto",
        onSettled: options?.onSettled ? () => options.onSettled?.() : undefined,
      });
      return;
    }
    const scrollElement = getScrollElement();
    const container = listRef?.current ?? scrollElement;
    const target = container?.querySelector<HTMLElement>(`[data-index="${index}"]`);
    target?.scrollIntoView({
      block: requestedAlign === "center" ? "center" : requestedAlign === "start" ? "start" : requestedAlign === "end" ? "end" : "nearest",
    });
    options?.onSettled?.();
  }, [count, getScrollElement, listRef, shouldVirtualize, virtualizer]);

  // Synchronize bottom anchoring and reading-history anchor preservation across list updates.
  const firstKey = count > 0 ? resolveItemKey(0, getItemKey) : null;
  const lastKey = count > 0 ? resolveItemKey(count - 1, getItemKey) : null;

  useLayoutEffect(() => {
    const scrollElement = getScrollElement();
    const prevCount = prevCountRef.current;
    const prevFirstKey = prevFirstKeyRef.current;
    const prevLastKey = prevLastKeyRef.current;
    const listPopulated = prevCount === 0 && count > 0;
    const listReset = prevCount > 0 && (count === 0 || (
      firstKey !== prevFirstKey
      && lastKey !== prevLastKey
      && (!shouldVirtualize || !listContainsEitherKey(count, getItemKey, prevFirstKey, prevLastKey))
    ));

    prevCountRef.current = count;
    prevFirstKeyRef.current = firstKey;
    prevLastKeyRef.current = lastKey;

    if (
      listReset
      || virtualizer.itemSizeCache.size > Math.max(count * 2, MIN_CACHED_ITEM_SIZES)
    ) {
      pruneStaleItemSizes(virtualizer.itemSizeCache, shouldVirtualize ? count : 0, getItemKey);
    }

    if (count === 0) {
      hasInitializedBottomRef.current = false;
      readingAnchorRef.current = null;
      pendingPrependAnchorRef.current = null;
      return;
    }

    if (!scrollElement || disabled) return;

    if (anchorBottom) {
      readingAnchorRef.current = null;
      pendingPrependAnchorRef.current = null;
      const needsStick = !hasInitializedBottomRef.current || listPopulated || listReset || count !== prevCount || lastKey !== prevLastKey;
      if (needsStick) {
        hasInitializedBottomRef.current = true;
        onStickToBottomRef.current?.();
        // If onStickToBottom moved scrollTop (or no-oped), ensure virtualizer reflects actual DOM scrollTop.
        if (shouldVirtualize && Math.abs((virtualizer.scrollOffset ?? 0) - scrollElement.scrollTop) > OFFSET_EPSILON) {
          virtualizer.scrollToOffset(scrollElement.scrollTop, { behavior: "auto" });
        }
      }
      return;
    }

    // Reading history (!anchorBottom): if items were prepended or front-evicted above
    // the current reading anchor, align scrollTop so the anchor row stays at the exact
    // same viewport offset even as newly mounted prepended rows measure.
    if (shouldVirtualize && !listPopulated && !listReset) {
      if (readingAnchorRef.current && firstKey !== prevFirstKey) {
        const anchor = readingAnchorRef.current;
        pendingPrependAnchorRef.current = {
          key: anchor.key,
          viewportOffset: anchor.start - anchor.scrollTop,
          remainingPasses: 3,
        };
      }

      const pending = pendingPrependAnchorRef.current;
      if (pending) {
        const anchorIndex = findIndexByKey(count, getItemKey, pending.key);
        const nextMeasurement = anchorIndex >= 0
          ? virtualizer.measurementsCache[anchorIndex]
          : undefined;
        if (!nextMeasurement || pending.remainingPasses <= 0) {
          pendingPrependAnchorRef.current = null;
        } else {
          const targetScrollTop = Math.max(0, nextMeasurement.start - pending.viewportOffset);
          if (Math.abs(targetScrollTop - scrollElement.scrollTop) > OFFSET_EPSILON) {
            pending.remainingPasses -= 1;
            scrollElement.scrollTop = targetScrollTop;
            virtualizer.scrollOffset = targetScrollTop;
            virtualizer.scrollToOffset(targetScrollTop, { behavior: "auto" });
            setLayoutSyncTick((tick) => tick + 1);
            return;
          }
          pendingPrependAnchorRef.current = null;
        }
      }
    } else {
      pendingPrependAnchorRef.current = null;
    }

    if (shouldVirtualize) {
      const currentScrollTop = scrollElement.scrollTop;
      const virtualItems = virtualizer.getVirtualItems();
      const firstVisible = virtualItems.find((item) => item.end > currentScrollTop + OFFSET_EPSILON)
        ?? virtualItems[0];
      readingAnchorRef.current = firstVisible
        ? { key: firstVisible.key, start: firstVisible.start, scrollTop: currentScrollTop }
        : null;
    } else {
      readingAnchorRef.current = null;
    }
  });

  // Also refresh reading anchor whenever the user scrolls while reading history.
  const virtualItems = shouldVirtualize ? virtualizer.getVirtualItems() : [];
  const totalHeight = shouldVirtualize ? virtualizer.getTotalSize() : 0;

  const { segments, topSpacerHeight, bottomSpacerHeight, startIndex, endIndex } = useMemo(() => {
    if (!shouldVirtualize) {
      const unvirtualizedSegments: VirtualRenderSegment[] = Array.from(
        { length: count },
        (_, index) => ({ type: "item", index }),
      );
      return {
        segments: unvirtualizedSegments,
        topSpacerHeight: 0,
        bottomSpacerHeight: 0,
        startIndex: 0,
        endIndex: count - 1,
      };
    }

    const built = buildVirtualSegments(virtualItems, count, totalHeight, gap, scrollMargin);
    const first = virtualItems[0]?.index ?? 0;
    const last = virtualItems[virtualItems.length - 1]?.index ?? -1;
    return {
      ...built,
      startIndex: first,
      endIndex: last,
    };
  }, [count, gap, scrollMargin, shouldVirtualize, totalHeight, virtualItems]);

  const countRef = useRef(count);
  countRef.current = count;

  const measureElementSync = useCallback((node: HTMLElement | null) => {
    virtualizer.measureElement(node);
    // Because buildVirtualSegments renders rows in normal flex flow below a top spacer,
    // mounting an unmeasured row above the viewport immediately shifts all bubbles below
    // it by (actualHeight - estimatedHeight) on commit. TanStack Virtual skips its
    // synchronous resizeItem() inside measureElement() while isScrolling is true (deferring
    // to ResizeObserver), which paints a 1-frame shift before scrollTop snaps back.
    // Measuring synchronously here applies the scrollTop compensation before paint.
    if (!node || !node.isConnected || !virtualizer.isScrolling) return;
    const indexAttr = node.getAttribute(virtualizer.options.indexAttribute);
    if (indexAttr === null) return;
    const index = Number(indexAttr);
    if (!Number.isInteger(index) || index < 0 || index >= countRef.current) return;
    const measuredSize = measureElementHeight(node);
    if (measuredSize > 0) {
      virtualizer.resizeItem(index, measuredSize);
    }
  }, [virtualizer]);

  const measureElement = shouldVirtualize ? measureElementSync : NOOP_MEASURE_ELEMENT;

  return {
    virtualized: shouldVirtualize,
    startIndex,
    endIndex,
    topSpacerHeight,
    bottomSpacerHeight,
    totalHeight,
    segments,
    measureElement,
    scrollToIndex,
    syncScroll,
  };
}
