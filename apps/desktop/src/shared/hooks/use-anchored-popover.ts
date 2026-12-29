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
  viewportBottomInset?: number;
  onClose: () => void;
};

function resolveAnchorRect(anchorSource: PopoverAnchorSource): LookupRect | null {
  if (!anchorSource) return null;
  if ("getBoundingClientRect" in anchorSource) {
    if ("commonAncestorContainer" in anchorSource) {
      const node = anchorSource.commonAncestorContainer;
      if (!node.isConnected || (typeof document !== "undefined" && node === document.documentElement)) {
        return null;
      }
    } else if ("isConnected" in anchorSource && !anchorSource.isConnected) {
      return null;
    }
    return anchorSource.getBoundingClientRect();
  }
  const current = anchorSource.current;
  return current && current.isConnected ? current.getBoundingClientRect() : null;
}

function resolveInitialAnchor(
  anchorSource: PopoverAnchorSource,
  initialAnchor?: LookupAnchor,
): LookupAnchor {
  if (initialAnchor) return initialAnchor;
  const rect = resolveAnchorRect(anchorSource);
  if (rect) return lookupAnchorFromRect(rect);
  const vw = typeof window === "undefined" ? 800 : window.innerWidth;
  return { top: 80, bottom: 80, centerX: vw / 2 };
}

export function detectStickyViewportInsets(anchorNode?: Node | boolean | null): {
  viewportTop: number;
  viewportBottomInset: number;
} {
  if (typeof document === "undefined") {
    return { viewportTop: 40, viewportBottomInset: 0 };
  }
  const inScrollRegion = typeof anchorNode === "boolean"
    ? anchorNode
    : Boolean((anchorNode instanceof Element ? anchorNode : anchorNode?.parentElement ?? null)?.closest(".app-scroll-region"));
  const topChrome = document.querySelector<HTMLElement>(".window-chrome.window-chrome-has-center");
  const bottomDock = inScrollRegion
    ? document.querySelector<HTMLElement>(".app-shell:not([hidden]) .bottom-dock")
    : null;
  const chatboxComposer = inScrollRegion
    ? document.querySelector<HTMLElement>(".app-shell:not([hidden]) .live-chatbox-slot > .chatbox-composer:not(.closing)")
    : null;
  const topHeight = topChrome ? Math.max(40, Math.round(topChrome.getBoundingClientRect().bottom)) : 40;
  let bottomInset = 0;
  if (bottomDock && typeof window !== "undefined") {
    const dockRect = bottomDock.getBoundingClientRect();
    if (dockRect.height > 0 && dockRect.top < window.innerHeight) {
      bottomInset = Math.max(0, Math.round(window.innerHeight - dockRect.top + 8));
    }
  }
  if (chatboxComposer && typeof window !== "undefined") {
    const composerRect = chatboxComposer.getBoundingClientRect();
    if (composerRect.height > 0 && composerRect.top < window.innerHeight) {
      bottomInset = Math.max(bottomInset, Math.round(window.innerHeight - composerRect.top + 8));
    }
  }
  return {
    viewportTop: topHeight,
    viewportBottomInset: bottomInset,
  };
}

export function useAnchoredPopover({
  enabled,
  anchorSource,
  initialAnchor,
  popoverRef,
  viewportTop = 40,
  viewportBottomInset = 0,
  onClose,
}: UseAnchoredPopoverOptions) {
  const [anchor, setAnchor] = useState<LookupAnchor>(() =>
    resolveInitialAnchor(anchorSource, initialAnchor),
  );
  const [viewport, setViewport] = useState<PopoverViewport>(() => ({
    width: typeof window === "undefined" ? 800 : window.innerWidth,
    height: typeof window === "undefined" ? 600 : window.innerHeight,
  }));

  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  const initialTop = initialAnchor?.top;
  const initialBottom = initialAnchor?.bottom;
  const initialCenterX = initialAnchor?.centerX;
  const initialLeft = initialAnchor?.left;
  const initialRight = initialAnchor?.right;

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
      && current.left === initialLeft
      && current.right === initialRight
        ? current
        : {
            top: initialTop,
            bottom: initialBottom,
            centerX: initialCenterX,
            left: initialLeft,
            right: initialRight,
          }
    ));
  }, [initialBottom, initialCenterX, initialLeft, initialRight, initialTop]);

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
      if (!rect || !isLookupAnchorVisible(rect, nextWidth, nextHeight, viewportTop, viewportBottomInset)) {
        onCloseRef.current();
        return;
      }

      const nextAnchor = lookupAnchorFromRect(rect);
      setAnchor((current) => (
        current.top === nextAnchor.top
        && current.bottom === nextAnchor.bottom
        && current.centerX === nextAnchor.centerX
        && current.left === nextAnchor.left
        && current.right === nextAnchor.right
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
  }, [anchorSource, enabled, popoverRef, viewportBottomInset, viewportTop]);

  return { anchor, viewport } as const;
}
