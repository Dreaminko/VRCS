import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { prefersReducedMotion } from "../../shared/app-motion";
import {
  areBooleanMapsEqual,
  buildCommittedEnabledMap,
  partitionFeatureItems,
  type OrderableFeatureItem,
  type PartitionedFeatureOrder,
} from "../feature-order";

export const FEATURE_COLLAPSE_DURATION_MS = 180;
export const FEATURE_DISABLE_GRACE_MS = 350;
export const FEATURE_FLIP_DURATION_MS = 260;

const FLIP_EASING = "cubic-bezier(0.16, 1, 0.3, 1)";
const SCROLL_TOP_MARGIN = 20;
const SCROLL_BOTTOM_GUARD = 80;

export interface UseDynamicFeatureOrderOptions {
  collapseDurationMs?: number;
  gracePeriodMs?: number;
  flipDurationMs?: number;
  scrollFollowEnabled?: boolean;
}

function childOrderKey(element: HTMLElement): string | null {
  return element.dataset.featureOrderId ? `item:${element.dataset.featureOrderId}` : null;
}

function measureRelativeTops(container: HTMLElement): Map<string, number> {
  const containerTop = container.getBoundingClientRect().top;
  const positions = new Map<string, number>();
  for (const child of Array.from(container.children)) {
    if (!(child instanceof HTMLElement)) continue;
    const key = childOrderKey(child);
    if (!key) continue;
    positions.set(key, child.getBoundingClientRect().top - containerTop);
  }
  return positions;
}

function areArraysEqual<T>(left: readonly T[], right: readonly T[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function findScrollContainer(element: HTMLElement): HTMLElement | null {
  const appScrollRegion = element.closest<HTMLElement>(".app-scroll-region");
  if (appScrollRegion) return appScrollRegion;

  let current = element.parentElement;
  while (current && current !== document.body && current !== document.documentElement) {
    const style = getComputedStyle(current);
    if (/(auto|scroll)/.test(style.overflowY) && current.scrollHeight > current.clientHeight) {
      return current;
    }
    current = current.parentElement;
  }
  return null;
}

function followEnabledCard(
  container: HTMLElement,
  card: HTMLElement,
  reducedMotion: boolean,
): void {
  const scroller = findScrollContainer(container);
  const cardRect = card.getBoundingClientRect();
  const behavior: ScrollBehavior = reducedMotion ? "auto" : "smooth";

  if (scroller) {
    const scrollerRect = scroller.getBoundingClientRect();
    const aboveViewport = cardRect.top < scrollerRect.top + SCROLL_TOP_MARGIN;
    const belowViewport = cardRect.top > scrollerRect.bottom - SCROLL_BOTTOM_GUARD;
    if (!aboveViewport && !belowViewport) return;
    const targetTop = Math.max(0, scroller.scrollTop + (cardRect.top - scrollerRect.top) - SCROLL_TOP_MARGIN);
    scroller.scrollTo({ top: targetTop, behavior });
    return;
  }

  if (typeof window === "undefined") return;
  const aboveWindow = cardRect.top < SCROLL_TOP_MARGIN;
  const belowWindow = cardRect.top > window.innerHeight - SCROLL_BOTTOM_GUARD;
  if (!aboveWindow && !belowWindow) return;
  const targetTop = Math.max(0, window.scrollY + cardRect.top - SCROLL_TOP_MARGIN);
  window.scrollTo({ top: targetTop, behavior });
}

export function useDynamicFeatureOrder<K extends string>(
  items: readonly OrderableFeatureItem<K>[],
  options: UseDynamicFeatureOrderOptions = {},
): PartitionedFeatureOrder<K> & {
  containerRef: React.RefObject<HTMLDivElement | null>;
  containerProps: {
    onPointerDownCapture: () => void;
    onKeyDownCapture: () => void;
  };
} {
  const {
    collapseDurationMs = FEATURE_COLLAPSE_DURATION_MS,
    gracePeriodMs = FEATURE_DISABLE_GRACE_MS,
    flipDurationMs = FEATURE_FLIP_DURATION_MS,
    scrollFollowEnabled = true,
  } = options;

  const containerRef = useRef<HTMLDivElement | null>(null);
  const [committedEnabled, setCommittedEnabled] = useState<Map<K, boolean>>(
    () => buildCommittedEnabledMap(items),
  );

  // Compute immediate render-time promotions (enabled: false -> true) and list membership sync
  // so DOM reordering happens in the same single commit as SettingsDisclosure opening.
  const effectiveCommitted = useMemo(() => {
    const liveIds = new Set(items.map((item) => item.id));
    let next: Map<K, boolean> | null = null;
    const ensureNext = () => {
      next ??= new Map(committedEnabled);
      return next;
    };

    for (const id of committedEnabled.keys()) {
      if (!liveIds.has(id)) {
        ensureNext().delete(id);
      }
    }

    for (const item of items) {
      const committed = committedEnabled.get(item.id);
      if (committed === undefined) {
        ensureNext().set(item.id, item.enabled);
      } else if (item.enabled && !committed) {
        ensureNext().set(item.id, true);
      }
    }

    return next ?? committedEnabled;
  }, [items, committedEnabled]);

  if (effectiveCommitted !== committedEnabled && !areBooleanMapsEqual(effectiveCommitted, committedEnabled)) {
    setCommittedEnabled(effectiveCommitted);
  }

  const committedRef = useRef(effectiveCommitted);
  committedRef.current = effectiveCommitted;

  const timersRef = useRef(new Map<K, number>());
  const animationsRef = useRef(new Map<HTMLElement, Animation>());
  const lastPositionsRef = useRef<Map<string, number> | null>(null);
  const lastActiveElementRef = useRef<HTMLElement | null>(null);
  const previousOrderedIdsRef = useRef<K[] | null>(null);
  const previousCommittedRef = useRef<Map<K, boolean> | null>(null);

  const cancelItemAnimation = (element: HTMLElement) => {
    const existing = animationsRef.current.get(element);
    if (existing) {
      existing.cancel();
      animationsRef.current.delete(element);
    }
    delete element.dataset.featureMoving;
  };

  const captureCurrentLayout = () => {
    const container = containerRef.current;
    if (!container) return;
    lastPositionsRef.current = measureRelativeTops(container);
    lastActiveElementRef.current = document.activeElement instanceof HTMLElement
      && container.contains(document.activeElement)
      ? document.activeElement
      : null;
  };

  const clearTimer = (id: K) => {
    const timer = timersRef.current.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      timersRef.current.delete(id);
    }
  };

  // Manage disable grace-period timers and cancel timers when items are re-enabled or removed.
  useLayoutEffect(() => {
    const liveIds = new Set(items.map((item) => item.id));
    for (const id of Array.from(timersRef.current.keys())) {
      if (!liveIds.has(id)) {
        clearTimer(id);
      }
    }

    for (const item of items) {
      const committed = committedRef.current.get(item.id) ?? item.enabled;

      if (item.enabled || !committed) {
        clearTimer(item.id);
        continue;
      }

      // item.enabled === false && committed === true: wait for collapse + grace period
      if (!timersRef.current.has(item.id)) {
        const delay = (prefersReducedMotion() ? 0 : collapseDurationMs) + gracePeriodMs;
        const id = item.id;
        const timer = window.setTimeout(() => {
          timersRef.current.delete(id);
          if (committedRef.current.get(id) !== true) return;
          captureCurrentLayout();
          const next = new Map(committedRef.current);
          next.set(id, false);
          committedRef.current = next;
          setCommittedEnabled(next);
        }, delay);
        timersRef.current.set(id, timer);
      }
    }
  }, [items, effectiveCommitted, collapseDurationMs, gracePeriodMs]);

  const partitioned = useMemo(
    () => partitionFeatureItems(items, effectiveCommitted),
    [items, effectiveCommitted],
  );

  // Run FLIP animations, focus preservation, and scroll follow right after DOM reorder.
  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    const prevOrder = previousOrderedIdsRef.current;
    const prevCommitted = previousCommittedRef.current;
    const prevPositions = lastPositionsRef.current;

    previousOrderedIdsRef.current = partitioned.orderedIds;
    previousCommittedRef.current = effectiveCommitted;

    const orderChanged = prevOrder !== null && !areArraysEqual(prevOrder, partitioned.orderedIds);
    if (!orderChanged || !prevPositions) {
      lastPositionsRef.current = measureRelativeTops(container);
      return;
    }

    const children = Array.from(container.children).filter(
      (child): child is HTMLElement => child instanceof HTMLElement,
    );
    for (const child of children) {
      cancelItemAnimation(child);
    }

    const activeElement = lastActiveElementRef.current;
    lastActiveElementRef.current = null;
    if (
      activeElement
      && activeElement.isConnected
      && container.contains(activeElement)
      && document.activeElement !== activeElement
    ) {
      activeElement.focus({ preventScroll: true });
    }

    const promotedIds: K[] = [];
    const demotedIds: K[] = [];
    if (prevCommitted) {
      for (const [id, nextValue] of effectiveCommitted) {
        const prevValue = prevCommitted.get(id);
        if (prevValue === false && nextValue === true) promotedIds.push(id);
        else if (prevValue === true && nextValue === false) demotedIds.push(id);
      }
    }

    const direction: "enable" | "disable" | null = promotedIds.length > 0 && demotedIds.length === 0
      ? "enable"
      : demotedIds.length > 0 && promotedIds.length === 0
        ? "disable"
        : null;
    const movingId: K | null = direction === "enable" && promotedIds.length === 1
      ? promotedIds[0]
      : direction === "disable" && demotedIds.length === 1
        ? demotedIds[0]
        : null;
    const movingKey = movingId ? `item:${movingId}` : null;

    const nextPositions = measureRelativeTops(container);
    lastPositionsRef.current = nextPositions;

    const reducedMotion = prefersReducedMotion();
    let movingElement: HTMLElement | null = null;
    const deltas: Array<{ element: HTMLElement; key: string; deltaY: number }> = [];

    for (const child of children) {
      const key = childOrderKey(child);
      if (!key) continue;
      if (key === movingKey) movingElement = child;

      const prevTop = prevPositions.get(key);
      const nextTop = nextPositions.get(key);
      if (prevTop === undefined || nextTop === undefined) continue;
      const deltaY = prevTop - nextTop;
      if (Math.abs(deltaY) >= 0.5) {
        deltas.push({ element: child, key, deltaY });
      }
    }

    if (scrollFollowEnabled && direction === "enable" && movingElement) {
      followEnabledCard(container, movingElement, reducedMotion);
    }

    if (reducedMotion) return;

    for (const { element, key, deltaY } of deltas) {
      if (!element.animate) continue;
      if (key === movingKey) {
        element.dataset.featureMoving = "true";
      }
      const animation = element.animate(
        [
          { transform: `translateY(${deltaY}px)` },
          { transform: "translateY(0px)" },
        ],
        { duration: flipDurationMs, easing: FLIP_EASING, fill: "both" },
      );
      animationsRef.current.set(element, animation);
      void animation.finished.then(() => {
        if (animationsRef.current.get(element) === animation) {
          cancelItemAnimation(element);
        }
      }, () => {});
    }
  }, [partitioned, effectiveCommitted, flipDurationMs, scrollFollowEnabled]);

  useEffect(() => () => {
    for (const timer of timersRef.current.values()) {
      window.clearTimeout(timer);
    }
    timersRef.current.clear();
    for (const element of Array.from(animationsRef.current.keys())) {
      cancelItemAnimation(element);
    }
  }, []);

  return {
    ...partitioned,
    containerRef,
    containerProps: {
      onPointerDownCapture: captureCurrentLayout,
      onKeyDownCapture: captureCurrentLayout,
    },
  };
}
