import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { RefObject } from "react";

import {
  DEFAULT_SCROLL_EDGE_RAMP,
  DEFAULT_SCROLL_EDGE_THRESHOLD,
  measureScrollEdges,
} from "../lib/scroll-edges";

type EdgeVisibility = {
  top: boolean;
  bottom: boolean;
};

export type UseScrollEdgesOptions = {
  targetRef?: RefObject<HTMLElement | null>;
  threshold?: number;
  ramp?: number;
};

const INITIAL_VISIBILITY: EdgeVisibility = { top: false, bottom: false };

function formatProgress(value: number): string {
  if (value <= 0) return "0";
  if (value >= 1) return "1";
  return value.toFixed(3);
}

export function useScrollEdges<T extends HTMLElement>(
  ref: RefObject<T | null>,
  contentKey?: unknown,
  options?: UseScrollEdgesOptions,
): EdgeVisibility & { update: () => void } {
  const [edges, setEdges] = useState<EdgeVisibility>(INITIAL_VISIBILITY);
  const lastProgressRef = useRef({ top: "", bottom: "" });
  const frameRef = useRef<number | null>(null);
  const targetRef = options?.targetRef;
  const threshold = options?.threshold ?? DEFAULT_SCROLL_EDGE_THRESHOLD;
  const ramp = options?.ramp ?? DEFAULT_SCROLL_EDGE_RAMP;

  const measureNow = useCallback(() => {
    const element = ref.current;
    const measured = element
      ? measureScrollEdges(
          {
            scrollTop: element.scrollTop,
            scrollHeight: element.scrollHeight,
            clientHeight: element.clientHeight,
          },
          threshold,
          ramp,
        )
      : null;

    const nextTop = measured?.top ?? false;
    const nextBottom = measured?.bottom ?? false;
    const nextTopProgress = formatProgress(measured?.topProgress ?? 0);
    const nextBottomProgress = formatProgress(measured?.bottomProgress ?? 0);

    const target = targetRef?.current ?? element?.parentElement ?? null;
    if (target) {
      if (lastProgressRef.current.top !== nextTopProgress) {
        lastProgressRef.current.top = nextTopProgress;
        target.style.setProperty("--sidebar-fade-top", nextTopProgress);
      }
      if (lastProgressRef.current.bottom !== nextBottomProgress) {
        lastProgressRef.current.bottom = nextBottomProgress;
        target.style.setProperty("--sidebar-fade-bottom", nextBottomProgress);
      }
    }

    setEdges((current) =>
      current.top === nextTop && current.bottom === nextBottom
        ? current
        : { top: nextTop, bottom: nextBottom },
    );
  }, [ramp, ref, targetRef, threshold]);

  const update = useCallback(() => {
    if (frameRef.current !== null) return;
    frameRef.current = window.requestAnimationFrame(() => {
      frameRef.current = null;
      measureNow();
    });
  }, [measureNow]);

  useEffect(() => () => {
    if (frameRef.current !== null) {
      window.cancelAnimationFrame(frameRef.current);
      frameRef.current = null;
    }
  }, []);

  useLayoutEffect(() => {
    lastProgressRef.current = { top: "", bottom: "" };
    measureNow();
    const element = ref.current;
    if (element && typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(update);
      observer.observe(element);
      return () => observer.disconnect();
    }
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, [ref, contentKey, measureNow, update]);

  return { ...edges, update };
}
