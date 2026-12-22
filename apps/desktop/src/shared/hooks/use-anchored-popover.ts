import { useEffect, useRef, useState } from "react";
import type { RefObject } from "react";

import {
  isLookupAnchorVisible,
  lookupAnchorFromRect,
} from "../lib/popover-placement";
import type { LookupAnchor, LookupRect } from "../lib/popover-placement";

export type PopoverAnchorSource = Range | HTMLElement | RefObject<HTMLElement | null> | null;

export type PopoverViewport = {
  width: number;
  height: number;
};

type UseAnchoredPopoverOptions = {
  enabled: boolean;
  anchorSource: PopoverAnchorSource;
  initialAnchor?: LookupAnchor;
  popoverRef: RefObject<HTMLElement | null>;
  viewportTop?: number;
  onClose: () => void;
};

function resolveAnchorRect(anchorSource: PopoverAnchorSource): LookupRect | null {
  if (!anchorSource) return null;
  if ("getBoundingClientRect" in anchorSource) {
    return anchorSource.getBoundingClientRect();
  }
  return anchorSource.current?.getBoundingClientRect() ?? null;
}

function resolveInitialAnchor(
  anchorSource: PopoverAnchorSource,
  initialAnchor?: LookupAnchor,
): LookupAnchor {
  if (initialAnchor) return initialAnchor;
  const rect = resolveAnchorRect(anchorSource);
  if (rect) return lookupAnchorFromRect(rect);
  return { top: 80, bottom: 80, centerX: window.innerWidth / 2 };
}

export function useAnchoredPopover({
  enabled,
  anchorSource,
  initialAnchor,
  popoverRef,
  viewportTop = 40,
  onClose,
}: UseAnchoredPopoverOptions) {
  const [anchor, setAnchor] = useState<LookupAnchor>(() =>
    resolveInitialAnchor(anchorSource, initialAnchor),
  );
  const [viewport, setViewport] = useState<PopoverViewport>(() => ({
    width: window.innerWidth,
    height: window.innerHeight,
  }));

  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  const initialTop = initialAnchor?.top;
  const initialBottom = initialAnchor?.bottom;
  const initialCenterX = initialAnchor?.centerX;

  useEffect(() => {
    if (
      initialTop === undefined
      || initialBottom === undefined
      || initialCenterX === undefined
    ) {
      return;
    }
    setAnchor((current) => (
      current.top === initialTop
      && current.bottom === initialBottom
      && current.centerX === initialCenterX
        ? current
        : { top: initialTop, bottom: initialBottom, centerX: initialCenterX }
    ));
  }, [initialTop, initialBottom, initialCenterX]);

  useEffect(() => {
    if (!enabled) return;
    let frameId = 0;

    const syncAnchor = () => {
      const nextWidth = window.innerWidth;
      const nextHeight = window.innerHeight;
      setViewport((current) => (
        current.width === nextWidth && current.height === nextHeight
          ? current
          : { width: nextWidth, height: nextHeight }
      ));

      const rect = resolveAnchorRect(anchorSource);
      if (!rect || !isLookupAnchorVisible(rect, nextWidth, nextHeight, viewportTop)) {
        onCloseRef.current();
        return;
      }

      const nextAnchor = lookupAnchorFromRect(rect);
      setAnchor((current) => (
        current.top === nextAnchor.top
        && current.bottom === nextAnchor.bottom
        && current.centerX === nextAnchor.centerX
          ? current
          : nextAnchor
      ));
    };

    const scheduleSync = (event?: Event) => {
      if (
        event?.type === "scroll"
        && event.target instanceof Node
        && popoverRef.current?.contains(event.target)
      ) {
        return;
      }
      if (frameId) return;
      frameId = window.requestAnimationFrame(() => {
        frameId = 0;
        syncAnchor();
      });
    };

    syncAnchor();
    window.addEventListener("scroll", scheduleSync, true);
    window.addEventListener("resize", scheduleSync);
    return () => {
      if (frameId) window.cancelAnimationFrame(frameId);
      window.removeEventListener("scroll", scheduleSync, true);
      window.removeEventListener("resize", scheduleSync);
    };
  }, [anchorSource, enabled, popoverRef, viewportTop]);

  return { anchor, viewport } as const;
}
