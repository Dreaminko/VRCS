import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type RefObject,
} from "react";
import {
  arrow as floatingArrow,
  autoUpdate,
  flip as floatingFlip,
  hide as floatingHide,
  offset as floatingOffset,
  shift as floatingShift,
  size as floatingSize,
  useDismiss,
  useFloating,
  useInteractions,
  type ElementProps,
  type Middleware,
  type OffsetOptions,
  type OpenChangeReason,
  type Padding,
  type Placement,
  type ReferenceType,
  type Strategy,
  type UseDismissProps,
  type VirtualElement,
} from "@floating-ui/react";

import { INTERFACE_LAYOUT_CHANGE_EVENT } from "../interface-scale-event.ts";
import { isImeComposingEvent } from "../lib/ime.ts";
import type { LookupAnchor } from "../protocol/lookup.ts";

export type PopoverPreferredSide = "auto" | "above" | "below" | "left" | "right";
export type PopoverResolvedSide = "above" | "below" | "left" | "right";

export interface FloatingInsets {
  top: number;
  bottom: number;
}

export interface FloatingRectLike {
  top: number;
  bottom: number;
  left: number;
  right: number;
  width?: number;
  height?: number;
}

export interface FloatingPointAnchor {
  x: number;
  y: number;
}

export type FloatingAnchorSource =
  | HTMLElement
  | RefObject<HTMLElement | null>
  | Range
  | VirtualElement
  | null
  | undefined;

export interface FloatingAvailableSize {
  width: number;
  height: number;
}

export interface UseFloatingLayerOptions {
  open: boolean;
  onOpenChange?: (open: boolean, event?: Event, reason?: OpenChangeReason) => void;
  onClose?: () => void;
  anchor?: FloatingAnchorSource;
  placement?: Placement;
  fallbackPlacements?: Placement[];
  strategy?: Strategy;
  offset?: OffsetOptions;
  margin?: number;
  viewportInsets?: FloatingInsets | "auto" | false;
  insetsAnchor?: Node | boolean | null;
  flip?: boolean | Parameters<typeof floatingFlip>[0];
  shift?: boolean | Parameters<typeof floatingShift>[0];
  size?: boolean;
  arrowRef?: RefObject<HTMLElement | null>;
  arrowPadding?: Padding;
  hideWhenAnchorHidden?: boolean;
  dismiss?: boolean | UseDismissProps;
  extraMiddleware?: Array<Middleware | null | undefined | false>;
  extraInteractions?: ElementProps[];
  onLayoutChange?: () => void;
}

export function resolveFloatingSide(placement: Placement): PopoverResolvedSide {
  const base = placement.split("-")[0];
  if (base === "top") return "above";
  if (base === "left") return "left";
  if (base === "right") return "right";
  return "below";
}

export function toFloatingPlacement(preferredSide: PopoverPreferredSide): Placement {
  switch (preferredSide) {
    case "above":
      return "top";
    case "left":
      return "left-start";
    case "right":
      return "right-start";
    case "below":
    case "auto":
    default:
      return "bottom";
  }
}

export function parseCssLengthPx(raw: string | null | undefined, fallback: number): number {
  if (!raw) return fallback;
  const trimmed = raw.trim();
  if (!trimmed) return fallback;
  const direct = Number.parseFloat(trimmed);
  if (/^-?\d+(?:\.\d+)?(?:px)?$/.test(trimmed) && Number.isFinite(direct)) {
    return Math.max(0, Math.round(direct));
  }
  const pxParts = trimmed.match(/-?\d+(?:\.\d+)?px/g);
  if (pxParts && pxParts.length > 0) {
    const sum = pxParts.reduce((acc, token) => acc + Number.parseFloat(token), 0);
    if (Number.isFinite(sum)) return Math.max(0, Math.round(sum));
  }
  return fallback;
}

export function readFloatingViewportInsets(anchorNode?: Node | boolean | null): FloatingInsets {
  if (typeof document === "undefined" || typeof window === "undefined" || typeof window.getComputedStyle !== "function") {
    return { top: 40, bottom: 0 };
  }
  const targetElement = anchorNode instanceof Element
    ? anchorNode
    : anchorNode && typeof anchorNode === "object" && "parentElement" in anchorNode
      ? anchorNode.parentElement ?? document.documentElement
      : document.documentElement;
  const computed = window.getComputedStyle(targetElement);
  const top = parseCssLengthPx(computed.getPropertyValue("--floating-inset-top"), 40);
  let bottom = parseCssLengthPx(computed.getPropertyValue("--floating-inset-bottom"), 0);
  if (anchorNode === true && bottom === 0) {
    const rootStyle = window.getComputedStyle(document.documentElement);
    bottom = parseCssLengthPx(rootStyle.getPropertyValue("--bottom-dock-clearance"), 0);
  }
  return { top, bottom };
}

function makeDomRect(x: number, y: number, width: number, height: number): DOMRect {
  if (typeof DOMRect !== "undefined") {
    return new DOMRect(x, y, width, height);
  }
  const rect = {
    x,
    y,
    width,
    height,
    top: y,
    left: x,
    right: x + width,
    bottom: y + height,
    toJSON() {
      return { x, y, width, height, top: y, left: x, right: x + width, bottom: y + height };
    },
  };
  return rect as DOMRect;
}

export function createPointVirtualElement(x: number, y: number, contextElement?: Element): VirtualElement {
  return {
    getBoundingClientRect: () => makeDomRect(x, y, 0, 0),
    contextElement,
  };
}

export function createRectVirtualElement(rect: FloatingRectLike, contextElement?: Element): VirtualElement {
  const width = rect.width ?? Math.max(0, rect.right - rect.left);
  const height = rect.height ?? Math.max(0, rect.bottom - rect.top);
  return {
    getBoundingClientRect: () => makeDomRect(rect.left, rect.top, width, height),
    contextElement,
  };
}

export function createRangeVirtualElement(
  range: Range | null | undefined,
  fallbackAnchor?: LookupAnchor,
): VirtualElement | null {
  if (range) {
    const ancestor = range.commonAncestorContainer;
    const contextElement = ancestor instanceof Element ? ancestor : ancestor?.parentElement ?? undefined;
    return {
      getBoundingClientRect: () => {
        if (!ancestor.isConnected || (typeof document !== "undefined" && ancestor === document.documentElement)) {
          return makeDomRect(0, 0, 0, 0);
        }
        return range.getBoundingClientRect();
      },
      getClientRects: () => range.getClientRects(),
      contextElement,
    };
  }
  if (fallbackAnchor) {
    const left = fallbackAnchor.left ?? fallbackAnchor.centerX;
    const right = fallbackAnchor.right ?? fallbackAnchor.centerX;
    return createRectVirtualElement({
      top: fallbackAnchor.top,
      bottom: fallbackAnchor.bottom,
      left,
      right,
      width: Math.max(0, right - left),
      height: Math.max(0, fallbackAnchor.bottom - fallbackAnchor.top),
    });
  }
  return null;
}

function resolveAnchorKey(anchor: FloatingAnchorSource): unknown {
  if (!anchor) return null;
  if ("current" in anchor) {
    return anchor.current;
  }
  return anchor;
}

interface PositionedFloatingSnapshot {
  anchorKey: unknown;
  x: number;
  y: number;
  strategy: Strategy;
  placement: Placement;
  side: PopoverResolvedSide;
  arrowX: number | undefined;
  arrowY: number | undefined;
}

function resolveReference(anchor: FloatingAnchorSource): ReferenceType | null {
  if (!anchor) return null;
  if (typeof Range !== "undefined" && anchor instanceof Range) {
    return createRangeVirtualElement(anchor);
  }
  if ("current" in anchor) {
    return anchor.current;
  }
  return anchor;
}

function resolveInsetsNode(anchor: FloatingAnchorSource, insetsAnchor?: Node | boolean | null): Node | boolean | null {
  if (insetsAnchor !== undefined) return insetsAnchor;
  if (!anchor) return null;
  if (typeof Range !== "undefined" && anchor instanceof Range) {
    return anchor.commonAncestorContainer;
  }
  if ("current" in anchor) {
    return anchor.current;
  }
  if (typeof Node !== "undefined" && anchor instanceof Node) {
    return anchor;
  }
  if ("contextElement" in anchor && anchor.contextElement) {
    return anchor.contextElement;
  }
  return null;
}

export function buildCollisionPadding(margin: number, insets: FloatingInsets): Padding {
  return {
    top: insets.top + margin,
    bottom: insets.bottom + margin,
    left: margin,
    right: margin,
  };
}

export function useFloatingLayer({
  open,
  onOpenChange,
  onClose,
  anchor,
  placement = "bottom",
  fallbackPlacements,
  strategy = "fixed",
  offset: offsetValue = 8,
  margin = 12,
  viewportInsets = "auto",
  insetsAnchor,
  flip: flipOption = true,
  shift: shiftOption = true,
  size: trackSize = false,
  arrowRef,
  arrowPadding = 16,
  hideWhenAnchorHidden = false,
  dismiss = false,
  extraMiddleware,
  extraInteractions,
  onLayoutChange,
}: UseFloatingLayerOptions) {
  const [availableSize, setAvailableSize] = useState<FloatingAvailableSize | null>(null);
  const onCloseRef = useRef(onClose);
  const onOpenChangeRef = useRef(onOpenChange);
  const onLayoutChangeRef = useRef(onLayoutChange);

  useEffect(() => {
    onCloseRef.current = onClose;
    onOpenChangeRef.current = onOpenChange;
    onLayoutChangeRef.current = onLayoutChange;
  }, [onClose, onLayoutChange, onOpenChange]);

  const readLiveInsets = useCallback((): FloatingInsets => {
    if (viewportInsets === false) return { top: 0, bottom: 0 };
    if (viewportInsets !== "auto") return viewportInsets;
    return readFloatingViewportInsets(resolveInsetsNode(anchor, insetsAnchor));
  }, [anchor, insetsAnchor, viewportInsets]);

  const resolvedInsets = useMemo<FloatingInsets>(
    () => readLiveInsets(),
    [readLiveInsets],
  );

  const handleOpenChange = useCallback((nextOpen: boolean, event?: Event, reason?: OpenChangeReason) => {
    if (!nextOpen && reason === "escape-key" && isImeComposingEvent(event as KeyboardEvent | undefined)) {
      return;
    }
    onOpenChangeRef.current?.(nextOpen, event, reason);
    if (!nextOpen) {
      onCloseRef.current?.();
    }
  }, []);

  const middleware = useMemo<Middleware[]>(() => {
    const list: Middleware[] = [];
    if (offsetValue !== undefined) {
      list.push(floatingOffset(offsetValue));
    }
    if (flipOption !== false) {
      const flipConfig = typeof flipOption === "object" ? flipOption : {};
      list.push(floatingFlip(() => ({
        padding: buildCollisionPadding(margin, readLiveInsets()),
        ...(fallbackPlacements ? { fallbackPlacements } : {}),
        ...flipConfig,
      })));
    }
    if (shiftOption !== false) {
      const shiftConfig = typeof shiftOption === "object" ? shiftOption : {};
      list.push(floatingShift(() => ({
        padding: buildCollisionPadding(margin, readLiveInsets()),
        ...shiftConfig,
      })));
    }
    if (trackSize) {
      list.push(floatingSize(() => ({
        padding: buildCollisionPadding(margin, readLiveInsets()),
        apply({ availableWidth, availableHeight }) {
          const nextWidth = Math.max(0, Math.floor(availableWidth));
          const nextHeight = Math.max(0, Math.floor(availableHeight));
          setAvailableSize((current) => (
            current && current.width === nextWidth && current.height === nextHeight
              ? current
              : { width: nextWidth, height: nextHeight }
          ));
        },
      })));
    }
    if (arrowRef) {
      list.push(floatingArrow({
        element: arrowRef,
        padding: arrowPadding,
      }));
    }
    if (hideWhenAnchorHidden) {
      list.push(floatingHide(() => {
        const insets = readLiveInsets();
        return {
          padding: {
            top: insets.top,
            bottom: insets.bottom,
            left: 0,
            right: 0,
          },
        };
      }));
    }
    if (extraMiddleware) {
      for (const item of extraMiddleware) {
        if (item) list.push(item);
      }
    }
    return list;
  }, [
    arrowPadding,
    arrowRef,
    extraMiddleware,
    fallbackPlacements,
    flipOption,
    hideWhenAnchorHidden,
    margin,
    offsetValue,
    readLiveInsets,
    shiftOption,
    trackSize,
  ]);

  const floating = useFloating({
    open,
    onOpenChange: handleOpenChange,
    placement,
    strategy,
    middleware,
    whileElementsMounted: open ? autoUpdate : undefined,
  });

  const reference = resolveReference(anchor);
  useLayoutEffect(() => {
    if (anchor === undefined) return;
    floating.refs.setReference(reference);
  }, [anchor, floating.refs, reference]);

  const dismissProps: UseDismissProps = typeof dismiss === "object"
    ? {
        enabled: open,
        outsidePressEvent: "pointerdown",
        ...dismiss,
      }
    : {
        enabled: Boolean(dismiss) && open,
        outsidePressEvent: "pointerdown",
      };

  const dismissInteraction = useDismiss(floating.context, dismissProps);
  const interactions = useInteractions([
    dismissInteraction,
    ...(extraInteractions ?? []),
  ]);

  const referenceHidden = Boolean(floating.middlewareData.hide?.referenceHidden);
  useEffect(() => {
    if (!open || !hideWhenAnchorHidden || !referenceHidden) return;
    onCloseRef.current?.();
  }, [hideWhenAnchorHidden, open, referenceHidden]);

  useEffect(() => {
    if (!open || typeof window === "undefined") return;
    const handleLayoutChange = () => {
      if (onLayoutChangeRef.current) {
        onLayoutChangeRef.current();
      } else {
        floating.update();
      }
    };
    window.addEventListener(INTERFACE_LAYOUT_CHANGE_EVENT, handleLayoutChange);
    return () => {
      window.removeEventListener(INTERFACE_LAYOUT_CHANGE_EVENT, handleLayoutChange);
    };
  }, [floating.update, open]);

  const anchorKey = resolveAnchorKey(anchor);
  const lastPositionedRef = useRef<PositionedFloatingSnapshot | null>(null);
  if (lastPositionedRef.current && lastPositionedRef.current.anchorKey !== anchorKey) {
    lastPositionedRef.current = null;
  }
  if (open && floating.isPositioned) {
    lastPositionedRef.current = {
      anchorKey,
      x: floating.x,
      y: floating.y,
      strategy: floating.strategy,
      placement: floating.placement,
      side: resolveFloatingSide(floating.placement),
      arrowX: floating.middlewareData.arrow?.x,
      arrowY: floating.middlewareData.arrow?.y,
    };
  }

  const preserved = !open && !floating.isPositioned ? lastPositionedRef.current : null;
  const isPositioned = floating.isPositioned || preserved !== null;
  const x = preserved ? preserved.x : floating.x;
  const y = preserved ? preserved.y : floating.y;
  const resolvedStrategy = preserved ? preserved.strategy : floating.strategy;
  const resolvedPlacement = preserved ? preserved.placement : floating.placement;
  const side = preserved ? preserved.side : resolveFloatingSide(floating.placement);
  const arrowX = preserved ? preserved.arrowX : floating.middlewareData.arrow?.x;
  const arrowY = preserved ? preserved.arrowY : floating.middlewareData.arrow?.y;

  const positionStyle = useMemo<CSSProperties>(() => ({
    position: resolvedStrategy,
    top: isPositioned ? y : 0,
    left: isPositioned ? x : 0,
    ...(isPositioned ? {} : { visibility: "hidden" as const }),
  }), [isPositioned, resolvedStrategy, x, y]);

  return useMemo(() => ({
    ...floating,
    ...interactions,
    x,
    y,
    strategy: resolvedStrategy,
    placement: resolvedPlacement,
    isPositioned,
    side,
    arrowX,
    arrowY,
    availableSize,
    insets: resolvedInsets,
    referenceHidden,
    positionStyle,
  }), [
    arrowX,
    arrowY,
    availableSize,
    floating,
    interactions,
    isPositioned,
    positionStyle,
    referenceHidden,
    resolvedInsets,
    resolvedPlacement,
    resolvedStrategy,
    side,
    x,
    y,
  ]);
}
