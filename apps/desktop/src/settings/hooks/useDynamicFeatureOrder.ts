import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { prefersReducedMotion } from "../../shared/app-motion";
import { useAnimatedList } from "../../shared/hooks/use-animated-list";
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

export interface UseDynamicFeatureOrderOptions {
  collapseDurationMs?: number;
  gracePeriodMs?: number;
  flipDurationMs?: number;
  scrollFollowEnabled?: boolean;
}

function areArraysEqual<T>(left: readonly T[], right: readonly T[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

export function useDynamicFeatureOrder<K extends string>(
  items: readonly OrderableFeatureItem<K>[],
  options: UseDynamicFeatureOrderOptions = {},
): PartitionedFeatureOrder<K> & {
  bindContainerRef: (element: HTMLDivElement | null) => void;
  bindItemRef: (id: K) => (element: HTMLDivElement | null) => void;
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
  const itemElementsRef = useRef(new Map<K, HTMLDivElement>());
  const [committedEnabled, setCommittedEnabled] = useState<Map<K, boolean>>(
    () => buildCommittedEnabledMap(items),
  );

  // Derive immediate promotions (enabled: false -> true) and list membership sync
  // without mutating React state during render.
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

  const committedRef = useRef(effectiveCommitted);
  committedRef.current = effectiveCommitted;

  const timersRef = useRef(new Map<K, number>());
  const lastActiveElementRef = useRef<HTMLElement | null>(null);
  const previousOrderedIdsRef = useRef<K[] | null>(null);
  const previousCommittedRef = useRef<Map<K, boolean> | null>(null);

  const captureFocus = useCallback(() => {
    const container = containerRef.current;
    if (!container) return;
    lastActiveElementRef.current = document.activeElement instanceof HTMLElement
      && container.contains(document.activeElement)
      ? document.activeElement
      : null;
  }, []);

  const clearTimer = useCallback((id: K) => {
    const timer = timersRef.current.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      timersRef.current.delete(id);
    }
  }, []);

  // Sync immediate promotions/membership changes and manage disable grace-period timers.
  useEffect(() => {
    if (effectiveCommitted !== committedEnabled && !areBooleanMapsEqual(effectiveCommitted, committedEnabled)) {
      setCommittedEnabled(effectiveCommitted);
    }

    const liveIds = new Set(items.map((item) => item.id));
    for (const id of Array.from(timersRef.current.keys())) {
      if (!liveIds.has(id)) {
        clearTimer(id);
      }
    }

    for (const item of items) {
      const committed = effectiveCommitted.get(item.id) ?? item.enabled;

      if (item.enabled || !committed) {
        clearTimer(item.id);
        continue;
      }

      if (!timersRef.current.has(item.id)) {
        const delay = (prefersReducedMotion() ? 0 : collapseDurationMs) + gracePeriodMs;
        const id = item.id;
        const timer = window.setTimeout(() => {
          timersRef.current.delete(id);
          if (committedRef.current.get(id) !== true) return;
          captureFocus();
          setCommittedEnabled((current) => {
            if (current.get(id) !== true) return current;
            const next = new Map(current);
            next.set(id, false);
            return next;
          });
        }, delay);
        timersRef.current.set(id, timer);
      }
    }
  }, [items, committedEnabled, effectiveCommitted, collapseDurationMs, gracePeriodMs, captureFocus, clearTimer]);

  useEffect(() => () => {
    for (const timer of timersRef.current.values()) {
      window.clearTimeout(timer);
    }
    timersRef.current.clear();
  }, []);

  const partitioned = useMemo(
    () => partitionFeatureItems(items, effectiveCommitted),
    [items, effectiveCommitted],
  );

  // Restore focus and scroll newly enabled cards into view before useAnimatedList applies FLIP transforms.
  useLayoutEffect(() => {
    const container = containerRef.current;
    const prevOrder = previousOrderedIdsRef.current;
    const prevCommitted = previousCommittedRef.current;

    previousOrderedIdsRef.current = partitioned.orderedIds;
    previousCommittedRef.current = effectiveCommitted;

    if (!container || !prevOrder || areArraysEqual(prevOrder, partitioned.orderedIds)) {
      return;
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

    if (!scrollFollowEnabled || !prevCommitted) return;

    const promotedIds: K[] = [];
    const demotedIds: K[] = [];
    for (const [id, nextValue] of effectiveCommitted) {
      const prevValue = prevCommitted.get(id);
      if (prevValue === false && nextValue === true) promotedIds.push(id);
      else if (prevValue === true && nextValue === false) demotedIds.push(id);
    }

    if (promotedIds.length === 1 && demotedIds.length === 0) {
      const movingElement = itemElementsRef.current.get(promotedIds[0]);
      movingElement?.scrollIntoView({
        behavior: prefersReducedMotion() ? "auto" : "smooth",
        block: "nearest",
      });
    }
  }, [partitioned, effectiveCommitted, scrollFollowEnabled]);

  const animatedList = useAnimatedList(partitioned.orderedIds, true, {
    motionMs: flipDurationMs,
  });

  const bindContainerRef = useCallback((element: HTMLDivElement | null) => {
    containerRef.current = element;
    animatedList.bindContainerRef(element);
  }, [animatedList.bindContainerRef]);

  const bindItemRef = useCallback((id: K) => {
    const bindAnimatedItem = animatedList.bindItemRef(id);
    return (element: HTMLDivElement | null) => {
      if (element) itemElementsRef.current.set(id, element);
      else itemElementsRef.current.delete(id);
      bindAnimatedItem(element);
    };
  }, [animatedList.bindItemRef]);

  return {
    ...partitioned,
    bindContainerRef,
    bindItemRef,
    containerProps: {
      onPointerDownCapture: captureFocus,
      onKeyDownCapture: captureFocus,
    },
  };
}
