import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { RefObject } from "react";

import {
  buildRenderSegments,
  computePrefixOffsets,
  computeVirtualWindow,
  DEFAULT_OVERSCAN_ITEMS,
  VIRTUALIZE_MIN_ITEMS,
  type VirtualRenderSegment,
} from "../../subtitles/hooks/useSubtitleVirtualWindow";
import type { LearningItemSummary } from "../types";

export const ESTIMATED_INBOX_ROW_HEIGHT = 76;
export const INBOX_LIST_GAP = 0;

const DEFAULT_FALLBACK_VIEWPORT_HEIGHT = 640;
const HEIGHT_CHANGE_EPSILON = 0.5;
const MAX_CACHED_ROW_HEIGHTS = 1000;
const MAX_SYNC_LAYOUT_RESYNCS = 3;
const ROW_SELECTOR = ":scope > .learning-item-row";

function measureRowHeight(element: HTMLElement): number {
  return element.offsetHeight > 0
    ? element.offsetHeight
    : element.getBoundingClientRect().height;
}

export interface UseLearningInboxVirtualWindowOptions {
  items: readonly LearningItemSummary[];
  listRef: RefObject<HTMLDivElement | null>;
  overscan?: number;
  disabled?: boolean;
}

export interface LearningInboxVirtualWindowResult {
  virtualized: boolean;
  startIndex: number;
  endIndex: number;
  topSpacerHeight: number;
  bottomSpacerHeight: number;
  totalHeight: number;
  segments: VirtualRenderSegment[];
  scrollToIndex: (index: number, options?: { block?: "nearest" | "center" }) => void;
  syncScroll: (scrollTop?: number) => void;
}

export function useLearningInboxVirtualWindow({
  items,
  listRef,
  overscan = DEFAULT_OVERSCAN_ITEMS,
  disabled = false,
}: UseLearningInboxVirtualWindowOptions): LearningInboxVirtualWindowResult {
  const measuredHeightsRef = useRef<Map<number, number>>(new Map());
  const scrollTopRef = useRef(0);
  const viewportHeightRef = useRef(0);
  const layoutSyncCountRef = useRef(0);
  const rangeRef = useRef<{ startIndex: number; endIndex: number }>({ startIndex: 0, endIndex: -1 });
  const [, setVersion] = useState(0);

  const heights = new Float64Array(items.length);
  const measuredHeights = measuredHeightsRef.current;
  for (let index = 0; index < items.length; index += 1) {
    heights[index] = measuredHeights.get(items[index].id) ?? ESTIMATED_INBOX_ROW_HEIGHT;
  }
  const offsets = computePrefixOffsets(heights, INBOX_LIST_GAP);

  const shouldVirtualize = !disabled && items.length > VIRTUALIZE_MIN_ITEMS;
  const windowRange = computeVirtualWindow({
    itemCount: items.length,
    offsets,
    heights,
    scrollTop: scrollTopRef.current,
    viewportHeight: viewportHeightRef.current,
    listOffsetTop: 0,
    overscan,
    gap: INBOX_LIST_GAP,
    minVirtualizeItems: shouldVirtualize ? VIRTUALIZE_MIN_ITEMS : Number.MAX_SAFE_INTEGER,
  });

  const segments = windowRange.virtualized
    ? buildRenderSegments({
        itemCount: items.length,
        startIndex: windowRange.startIndex,
        endIndex: windowRange.endIndex,
        offsets,
        gap: INBOX_LIST_GAP,
      })
    : items.map((_, index): VirtualRenderSegment => ({ type: "item", index }));

  const layoutRef = useRef({
    itemCount: items.length,
    offsets,
    heights,
    overscan,
    shouldVirtualize,
  });
  layoutRef.current = {
    itemCount: items.length,
    offsets,
    heights,
    overscan,
    shouldVirtualize,
  };
  rangeRef.current = { startIndex: windowRange.startIndex, endIndex: windowRange.endIndex };

  const bumpVersion = useCallback(() => {
    setVersion((current) => current + 1);
  }, []);

  const syncScroll = useCallback((explicitScrollTop?: number) => {
    const list = listRef.current;
    if (!list) return;

    const nextScrollTop = explicitScrollTop ?? list.scrollTop;
    const nextViewportHeight = list.clientHeight;
    const viewportChanged = Math.abs(nextViewportHeight - viewportHeightRef.current) >= HEIGHT_CHANGE_EPSILON;

    scrollTopRef.current = nextScrollTop;
    viewportHeightRef.current = nextViewportHeight;

    const {
      itemCount,
      offsets: currentOffsets,
      heights: currentRowHeights,
      overscan: currentOverscan,
      shouldVirtualize: active,
    } = layoutRef.current;
    if (!active) return;

    const nextWindow = computeVirtualWindow({
      itemCount,
      offsets: currentOffsets,
      heights: currentRowHeights,
      scrollTop: nextScrollTop,
      viewportHeight: nextViewportHeight,
      listOffsetTop: 0,
      overscan: currentOverscan,
      gap: INBOX_LIST_GAP,
      minVirtualizeItems: VIRTUALIZE_MIN_ITEMS,
    });

    if (
      viewportChanged
      || nextWindow.startIndex !== rangeRef.current.startIndex
      || nextWindow.endIndex !== rangeRef.current.endIndex
    ) {
      bumpVersion();
    }
  }, [bumpVersion, listRef]);

  const scrollToIndex = useCallback((
    index: number,
    options?: { block?: "nearest" | "center" },
  ) => {
    const list = listRef.current;
    const { itemCount, offsets: currentOffsets, heights: currentRowHeights } = layoutRef.current;
    if (!list || index < 0 || index >= itemCount) return;

    const viewportHeight = list.clientHeight || viewportHeightRef.current || DEFAULT_FALLBACK_VIEWPORT_HEIGHT;
    const itemTop = currentOffsets[index];
    const itemHeight = currentRowHeights[index];
    const itemBottom = itemTop + itemHeight;
    const currentScrollTop = list.scrollTop;
    const block = options?.block ?? "nearest";

    let targetScrollTop = currentScrollTop;
    if (block === "center") {
      targetScrollTop = Math.max(0, itemTop - viewportHeight / 2 + itemHeight / 2);
    } else if (itemTop < currentScrollTop) {
      targetScrollTop = itemTop;
    } else if (itemBottom > currentScrollTop + viewportHeight) {
      targetScrollTop = Math.max(0, itemBottom - viewportHeight);
    }

    const scrollChanged = Math.abs(targetScrollTop - currentScrollTop) >= HEIGHT_CHANGE_EPSILON;
    if (scrollChanged) {
      list.scrollTop = targetScrollTop;
    }

    viewportHeightRef.current = viewportHeight;
    scrollTopRef.current = list.scrollTop;
    layoutSyncCountRef.current = 0;

    const outsideMountedRange = index < rangeRef.current.startIndex || index > rangeRef.current.endIndex;
    if (scrollChanged || outsideMountedRange) {
      bumpVersion();
    }
  }, [bumpVersion, listRef]);

  useLayoutEffect(() => {
    if (measuredHeightsRef.current.size > MAX_CACHED_ROW_HEIGHTS) {
      const activeIds = new Set(items.map((item) => item.id));
      for (const id of measuredHeightsRef.current.keys()) {
        if (!activeIds.has(id)) {
          measuredHeightsRef.current.delete(id);
        }
      }
    }

    const list = listRef.current;
    if (!list) return;
    if (viewportHeightRef.current === 0 && list.clientHeight > 0) {
      viewportHeightRef.current = list.clientHeight;
    }
    if (Math.abs(list.scrollTop - scrollTopRef.current) > HEIGHT_CHANGE_EPSILON) {
      if (layoutSyncCountRef.current < MAX_SYNC_LAYOUT_RESYNCS) {
        layoutSyncCountRef.current += 1;
        syncScroll(list.scrollTop);
      } else {
        scrollTopRef.current = list.scrollTop;
      }
    } else {
      layoutSyncCountRef.current = 0;
    }
  });

  useEffect(() => {
    layoutSyncCountRef.current = 0;
  });

  useEffect(() => {
    const list = listRef.current;
    if (!list) return;

    const onScroll = () => {
      layoutSyncCountRef.current = 0;
      syncScroll();
    };
    list.addEventListener("scroll", onScroll, { passive: true });

    const resizeObserver = typeof ResizeObserver !== "undefined"
      ? new ResizeObserver(() => syncScroll())
      : null;
    resizeObserver?.observe(list);

    syncScroll();
    return () => {
      list.removeEventListener("scroll", onScroll);
      resizeObserver?.disconnect();
    };
  }, [listRef, syncScroll]);

  const mountedItemIds: number[] = [];
  if (shouldVirtualize) {
    for (const segment of segments) {
      if (segment.type === "item") {
        const candidate = items[segment.index];
        if (candidate) mountedItemIds.push(candidate.id);
      }
    }
  }
  const mountedIdsKey = mountedItemIds.join(",");

  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list || !shouldVirtualize || typeof ResizeObserver === "undefined") return;

    const rowElements = list.querySelectorAll<HTMLElement>(ROW_SELECTOR);
    if (rowElements.length !== mountedItemIds.length) return;

    const elementToId = new WeakMap<Element, number>();
    let changed = false;

    const recordHeight = (itemId: number, measuredHeight: number) => {
      if (!(measuredHeight > 0)) return false;
      const previous = measuredHeightsRef.current.get(itemId);
      if (previous !== undefined && Math.abs(previous - measuredHeight) <= HEIGHT_CHANGE_EPSILON) {
        return false;
      }
      measuredHeightsRef.current.set(itemId, measuredHeight);
      return true;
    };

    const observer = new ResizeObserver((entries) => {
      let updated = false;
      for (const entry of entries) {
        const itemId = elementToId.get(entry.target);
        if (itemId === undefined) continue;
        const height = entry.borderBoxSize?.[0]?.blockSize
          ?? measureRowHeight(entry.target as HTMLElement);
        if (recordHeight(itemId, height)) {
          updated = true;
        }
      }
      if (updated) bumpVersion();
    });

    for (let position = 0; position < rowElements.length; position += 1) {
      const element = rowElements[position];
      const itemId = mountedItemIds[position];
      elementToId.set(element, itemId);
      const rectHeight = measureRowHeight(element);
      if (recordHeight(itemId, rectHeight)) {
        changed = true;
      }
      observer.observe(element);
    }

    if (changed) bumpVersion();

    return () => observer.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- mountedIdsKey captures the exact mounted item IDs
  }, [bumpVersion, listRef, mountedIdsKey, shouldVirtualize]);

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
