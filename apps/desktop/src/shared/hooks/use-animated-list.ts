import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { prefersReducedMotion } from "../app-motion";

const EXIT_MS = 115;
const MOTION_MS = 190;
const MOTION_EASING = "cubic-bezier(0.16, 1, 0.3, 1)";

interface LayoutPoint {
  left: number;
  top: number;
}

interface ActiveItemAnimation {
  anim: Animation;
  fromX: number;
  fromY: number;
}

function layoutOrigin(element: HTMLElement): LayoutPoint {
  let left = 0;
  let top = 0;
  let current: HTMLElement | null = element;
  while (current) {
    left += current.offsetLeft;
    top += current.offsetTop;
    const parent: Element | null = current.offsetParent;
    if (!(parent instanceof HTMLElement)) break;
    left += parent.clientLeft - parent.scrollLeft;
    top += parent.clientTop - parent.scrollTop;
    current = parent;
  }
  return { left, top };
}

function measurePositions(
  container: HTMLElement | null,
  items: Map<string, HTMLElement>,
): Map<string, LayoutPoint> {
  const positions = new Map<string, LayoutPoint>();
  const origin = container && container.isConnected
    ? layoutOrigin(container)
    : { left: 0, top: 0 };
  for (const [key, element] of items) {
    if (!element.isConnected) continue;
    if (element.offsetParent === null && element !== document.body && element !== document.documentElement) {
      continue;
    }
    const point = layoutOrigin(element);
    positions.set(key, {
      left: point.left - origin.left,
      top: point.top - origin.top,
    });
  }
  return positions;
}

function measureHeight(element: HTMLElement): number | null {
  if (!element.isConnected) return null;
  const height = Number.parseFloat(window.getComputedStyle(element).height);
  return Number.isFinite(height) ? height : null;
}

function cancelItemAnimations(anims: Map<string, ActiveItemAnimation>) {
  for (const entry of anims.values()) {
    entry.anim.cancel();
  }
  anims.clear();
}

export interface UseAnimatedListOptions {
  exitMs?: number;
  motionMs?: number;
  easing?: string;
}

/** Animates container height changes, item FLIP reordering, and delayed item exits. */
export function useAnimatedList(
  keys: readonly string[],
  enabled = true,
  options?: UseAnimatedListOptions,
) {
  const exitMs = options?.exitMs ?? EXIT_MS;
  const motionMs = options?.motionMs ?? MOTION_MS;
  const easing = options?.easing ?? MOTION_EASING;
  const [removingKeys, setRemovingKeys] = useState<string[]>([]);
  const timersRef = useRef<Map<string, number>>(new Map());
  const containerRef = useRef<HTMLElement | null>(null);
  const prevHeightRef = useRef<number | null>(null);
  const heightAnimRef = useRef<Animation | null>(null);
  const itemRefs = useRef<Map<string, HTMLElement>>(new Map());
  const itemAnimsRef = useRef<Map<string, ActiveItemAnimation>>(new Map());
  const prevPositionsRef = useRef<Map<string, LayoutPoint>>(new Map());

  const layoutKey = enabled ? keys.join("\0") : "";

  useEffect(() => () => {
    for (const timer of timersRef.current.values()) {
      window.clearTimeout(timer);
    }
    timersRef.current.clear();
    heightAnimRef.current?.cancel();
    heightAnimRef.current = null;
    cancelItemAnimations(itemAnimsRef.current);
    if (containerRef.current) containerRef.current.style.overflow = "";
  }, []);

  useEffect(() => {
    setRemovingKeys((current) => current.filter((key) => keys.includes(key)));
  }, [layoutKey]);

  useEffect(() => {
    const container = containerRef.current;
    if (!enabled || !container || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (!heightAnimRef.current) {
        const nextHeight = measureHeight(container);
        if (nextHeight !== null) prevHeightRef.current = nextHeight;
        if (itemAnimsRef.current.size === 0) {
          prevPositionsRef.current = measurePositions(container, itemRefs.current);
        }
      }
    });
    observer.observe(container);
    return () => observer.disconnect();
  }, [enabled]);

  useLayoutEffect(() => {
    if (!enabled) {
      prevPositionsRef.current.clear();
      prevHeightRef.current = null;
      heightAnimRef.current?.cancel();
      heightAnimRef.current = null;
      cancelItemAnimations(itemAnimsRef.current);
      if (containerRef.current) containerRef.current.style.overflow = "";
      return;
    }

    const container = containerRef.current;
    const activeHeight = container && heightAnimRef.current
      ? measureHeight(container)
      : null;
    if (container && heightAnimRef.current) {
      heightAnimRef.current.cancel();
      heightAnimRef.current = null;
      container.style.overflow = "";
    }

    const activeOffsets = new Map<string, { x: number; y: number }>();
    for (const [key, entry] of itemAnimsRef.current) {
      const progress = entry.anim.effect?.getComputedTiming().progress;
      if (typeof progress === "number" && Number.isFinite(progress)) {
        activeOffsets.set(key, {
          x: entry.fromX * (1 - progress),
          y: entry.fromY * (1 - progress),
        });
      }
      entry.anim.cancel();
    }
    itemAnimsRef.current.clear();

    const nextHeight = container ? measureHeight(container) : null;
    const nextPositions = measurePositions(container, itemRefs.current);
    const reduced = prefersReducedMotion();

    if (container) {
      const prevHeight = activeHeight ?? prevHeightRef.current;
      if (!reduced && prevHeight !== null && nextHeight !== null && Math.abs(prevHeight - nextHeight) >= 1) {
        container.style.overflow = "hidden";
        const anim = container.animate?.(
          [{ height: `${prevHeight}px` }, { height: `${nextHeight}px` }],
          { duration: motionMs, easing },
        );
        if (anim) {
          heightAnimRef.current = anim;
          const finish = () => {
            if (heightAnimRef.current === anim) {
              heightAnimRef.current = null;
              container.style.overflow = "";
            }
          };
          anim.onfinish = finish;
          anim.oncancel = finish;
        } else {
          container.style.overflow = "";
        }
      }
      prevHeightRef.current = nextHeight;
    }

    if (!reduced && prevPositionsRef.current.size > 0) {
      for (const [key, nextPos] of nextPositions) {
        const prevPos = prevPositionsRef.current.get(key);
        const element = itemRefs.current.get(key);
        if (!prevPos || !element) continue;
        const offset = activeOffsets.get(key);
        const dx = (prevPos.left + (offset?.x ?? 0)) - nextPos.left;
        const dy = (prevPos.top + (offset?.y ?? 0)) - nextPos.top;
        if (Math.abs(dx) < 1 && Math.abs(dy) < 1) continue;
        const anim = element.animate?.(
          [
            { transform: `translate(${dx}px, ${dy}px)` },
            { transform: "translate(0, 0)" },
          ],
          { duration: motionMs, easing },
        );
        if (anim) {
          const entry: ActiveItemAnimation = { anim, fromX: dx, fromY: dy };
          itemAnimsRef.current.set(key, entry);
          const finish = () => {
            if (itemAnimsRef.current.get(key) === entry) {
              itemAnimsRef.current.delete(key);
            }
          };
          anim.onfinish = finish;
          anim.oncancel = finish;
        }
      }
    }
    prevPositionsRef.current = nextPositions;
  }, [layoutKey, enabled, motionMs, easing]);

  const bindContainerRef = (element: HTMLElement | null) => {
    containerRef.current = element;
  };

  const bindItemRef = (key: string) => (element: HTMLElement | null) => {
    if (element) itemRefs.current.set(key, element);
    else itemRefs.current.delete(key);
  };

  const isRemoving = (key: string) => removingKeys.includes(key);

  const scheduleRemove = (key: string, commit: () => void) => {
    if (prefersReducedMotion()) {
      commit();
      return;
    }
    if (timersRef.current.has(key)) return;
    setRemovingKeys((current) => (current.includes(key) ? current : [...current, key]));
    const timer = window.setTimeout(() => {
      timersRef.current.delete(key);
      setRemovingKeys((current) => current.filter((item) => item !== key));
      commit();
    }, exitMs);
    timersRef.current.set(key, timer);
  };

  const clearPendingRemovals = () => {
    for (const timer of timersRef.current.values()) {
      window.clearTimeout(timer);
    }
    timersRef.current.clear();
    setRemovingKeys([]);
  };

  return {
    bindContainerRef,
    bindItemRef,
    isRemoving,
    scheduleRemove,
    clearPendingRemovals,
  };
}
