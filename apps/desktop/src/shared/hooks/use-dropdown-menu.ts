import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, RefObject } from "react";
import type { Middleware } from "@floating-ui/react";

import { useDropdownMenuMotion } from "./use-dropdown-menu-motion";
import { useFloatingLayer } from "./use-floating-layer";

export type FloatingMenuPosition = Pick<CSSProperties, "bottom" | "left" | "maxHeight" | "right" | "top" | "visibility" | "width">;

const FLOATING_MENU_GAP = 6;
const FLOATING_MENU_MARGIN = 12;

// Owns the dropdown menu ref/motion plus optional fixed-position placement.
// Floating menus are portaled by the caller so they can escape ancestor
// clipping and stacking contexts (for example the overflow on `::details-content`).
export function useDropdownMenu(open: boolean, {
  floating,
  floatingWidth,
  floatingAlign = "start",
  anchorRef,
  onClose,
}: {
  floating: boolean;
  floatingWidth?: number;
  floatingAlign?: "start" | "center";
  anchorRef: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  const boundaryMiddleware = useMemo<Middleware>(() => ({
    name: "floatingBoundaryCheck",
    fn() {
      const anchor = anchorRef.current;
      if (!anchor) return {};
      const boundary = anchor.closest<HTMLElement>("[data-floating-boundary]");
      if (!boundary) return {};
      const rect = anchor.getBoundingClientRect();
      const boundaryRect = boundary.getBoundingClientRect();
      if (rect.bottom <= boundaryRect.top || rect.top >= boundaryRect.bottom) {
        onCloseRef.current();
      }
      return {};
    },
  }), [anchorRef]);

  const layer = useFloatingLayer({
    open: floating && open,
    anchor: anchorRef,
    placement: floatingAlign === "center" ? "bottom" : "bottom-start",
    fallbackPlacements: [floatingAlign === "center" ? "top" : "top-start"],
    offset: FLOATING_MENU_GAP,
    margin: FLOATING_MENU_MARGIN,
    viewportInsets: { top: 40, bottom: 0 },
    size: true,
    extraMiddleware: [boundaryMiddleware],
  });

  const [lastPosition, setLastPosition] = useState<FloatingMenuPosition | null>(null);
  const [lastSide, setLastSide] = useState<"above" | "below">("below");

  const ready = !floating || layer.isPositioned || lastPosition !== null;
  const { menuRef, mounted: menuMounted } = useDropdownMenuMotion(open, ready);

  useLayoutEffect(() => {
    if (!floating) {
      layer.refs.setFloating(null);
      return;
    }
    layer.refs.setFloating(menuRef.current);
  }, [floating, layer.refs, menuMounted, menuRef, open]);

  const computedPosition = useMemo<FloatingMenuPosition | null>(() => {
    if (!floating || !open) return null;
    const viewportWidth = typeof window === "undefined" ? 800 : window.innerWidth;
    const anchorWidth = anchorRef.current?.getBoundingClientRect().width ?? 0;
    const width = Math.min(
      Math.max(anchorWidth, floatingWidth ?? 0),
      Math.max(0, viewportWidth - FLOATING_MENU_MARGIN * 2),
    );
    if (!layer.isPositioned) {
      return {
        bottom: "auto",
        left: 0,
        right: "auto",
        top: 0,
        width,
        visibility: "hidden",
      };
    }
    return {
      bottom: "auto",
      left: Math.round(layer.x),
      maxHeight: layer.availableSize ? layer.availableSize.height : undefined,
      right: "auto",
      top: Math.round(layer.y),
      width,
    };
  }, [anchorRef, floating, floatingWidth, layer.availableSize, layer.isPositioned, layer.x, layer.y, open]);

  const resolvedSide: "above" | "below" = layer.side === "above" ? "above" : "below";

  useEffect(() => {
    if (floating && open && layer.isPositioned && computedPosition) {
      setLastPosition(computedPosition);
      setLastSide(resolvedSide);
    } else if (!menuMounted || !floating) {
      setLastPosition(null);
    }
  }, [computedPosition, floating, layer.isPositioned, menuMounted, open, resolvedSide]);

  const floatingPosition = floating
    ? (open ? (layer.isPositioned ? computedPosition : (lastPosition ?? computedPosition)) : lastPosition)
    : null;
  const floatingSide = open && layer.isPositioned ? resolvedSide : lastSide;

  return { menuRef, menuMounted, floatingPosition, floatingSide };
}
