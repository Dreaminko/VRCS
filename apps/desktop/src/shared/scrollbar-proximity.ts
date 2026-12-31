export const SCROLLBAR_PROXIMITY_MARGIN_PX = 16;
const FALLBACK_SCROLLBAR_TRACK_PX = 12;
const OVERFLOW_EPSILON_PX = 1;
const MAX_PROXIMITY_RATIO = 0.45;
const SCROLLBAR_HOVER_ATTR = "data-scrollbar-hover";

export interface ScrollbarRectLike {
  left: number;
  right: number;
  top: number;
  bottom: number;
  width: number;
  height: number;
}

export interface ScrollbarComputedStyleLike {
  overflowX: string;
  overflowY: string;
  scrollbarWidth?: string;
  direction?: string;
  borderLeftWidth?: string;
  borderRightWidth?: string;
  borderTopWidth?: string;
  borderBottomWidth?: string;
}

export interface ScrollableElementLike {
  scrollHeight: number;
  clientHeight: number;
  scrollWidth: number;
  clientWidth: number;
  offsetWidth: number;
  offsetHeight: number;
  parentElement: ScrollableElementLike | null;
  getBoundingClientRect(): ScrollbarRectLike;
}

export type ComputedStyleReader = (element: ScrollableElementLike) => ScrollbarComputedStyleLike;

function isScrollableOverflow(value: string): boolean {
  return value === "auto" || value === "scroll" || value === "overlay";
}

function parseBorderPx(value: string | undefined): number {
  const parsed = Number.parseFloat(value ?? "0");
  return Number.isFinite(parsed) && parsed > 0 ? parsed : 0;
}

function computeProximityBand(containerSize: number, trackSize: number, marginPx: number): number {
  const effectiveTrack = trackSize > 0 ? trackSize : FALLBACK_SCROLLBAR_TRACK_PX;
  const desired = effectiveTrack + marginPx;
  const capped = Math.min(containerSize * MAX_PROXIMITY_RATIO, desired);
  return Math.max(trackSize, capped);
}

export function isPointerNearElementScrollbar(
  element: ScrollableElementLike,
  clientX: number,
  clientY: number,
  getStyle: ComputedStyleReader = (el) => getComputedStyle(el as unknown as Element),
  marginPx = SCROLLBAR_PROXIMITY_MARGIN_PX,
): boolean {
  const hasVerticalOverflow = element.scrollHeight > element.clientHeight + OVERFLOW_EPSILON_PX;
  const hasHorizontalOverflow = element.scrollWidth > element.clientWidth + OVERFLOW_EPSILON_PX;
  if (!hasVerticalOverflow && !hasHorizontalOverflow) {
    return false;
  }

  const rect = element.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) {
    return false;
  }
  if (
    clientX < rect.left
    || clientX > rect.right
    || clientY < rect.top
    || clientY > rect.bottom
  ) {
    return false;
  }

  // Fast pre-check before reading computed style: skip if pointer is nowhere near any edge.
  const maxPossibleVerticalBand = Math.max(
    element.offsetWidth - element.clientWidth,
    FALLBACK_SCROLLBAR_TRACK_PX,
  ) + marginPx;
  const maxPossibleHorizontalBand = Math.max(
    element.offsetHeight - element.clientHeight,
    FALLBACK_SCROLLBAR_TRACK_PX,
  ) + marginPx;
  const nearAnyVerticalEdge = hasVerticalOverflow
    && (rect.right - clientX <= maxPossibleVerticalBand || clientX - rect.left <= maxPossibleVerticalBand);
  const nearBottomEdge = hasHorizontalOverflow
    && rect.bottom - clientY <= maxPossibleHorizontalBand;
  if (!nearAnyVerticalEdge && !nearBottomEdge) {
    return false;
  }

  const style = getStyle(element);
  if (style.scrollbarWidth === "none") {
    return false;
  }

  if (hasVerticalOverflow && isScrollableOverflow(style.overflowY)) {
    const borderLeft = parseBorderPx(style.borderLeftWidth);
    const borderRight = parseBorderPx(style.borderRightWidth);
    const trackWidth = Math.max(0, element.offsetWidth - element.clientWidth - borderLeft - borderRight);
    const band = computeProximityBand(rect.width, trackWidth, marginPx);
    const isRtl = style.direction === "rtl";
    if (isRtl) {
      if (clientX - rect.left <= band + borderLeft) {
        return true;
      }
    } else if (rect.right - clientX <= band + borderRight) {
      return true;
    }
  }

  if (hasHorizontalOverflow && isScrollableOverflow(style.overflowX)) {
    const borderTop = parseBorderPx(style.borderTopWidth);
    const borderBottom = parseBorderPx(style.borderBottomWidth);
    const trackHeight = Math.max(0, element.offsetHeight - element.clientHeight - borderTop - borderBottom);
    const band = computeProximityBand(rect.height, trackHeight, marginPx);
    if (rect.bottom - clientY <= band + borderBottom) {
      return true;
    }
  }

  return false;
}

export function findScrollbarProximityTarget<T extends ScrollableElementLike>(
  startElement: T | null,
  clientX: number,
  clientY: number,
  getStyle?: ComputedStyleReader,
  marginPx = SCROLLBAR_PROXIMITY_MARGIN_PX,
): T | null {
  let current: ScrollableElementLike | null = startElement;
  while (current) {
    if (isPointerNearElementScrollbar(current, clientX, clientY, getStyle, marginPx)) {
      return current as T;
    }
    current = current.parentElement;
  }
  return null;
}

function resolveStartElement(target: EventTarget | null): HTMLElement | null {
  if (!target || typeof Element === "undefined") return null;
  if (target instanceof HTMLElement) return target;
  if (target instanceof Element) return target.parentElement;
  if (typeof Node !== "undefined" && target instanceof Node) return target.parentElement;
  return null;
}

export function installScrollbarProximityHover(
  doc: Document = document,
  win: Window = window,
): () => void {
  if (typeof doc === "undefined" || typeof win === "undefined") {
    return () => undefined;
  }

  let hoveredElement: HTMLElement | null = null;
  let draggingElement: HTMLElement | null = null;
  let rafId: number | null = null;
  let pendingMove: {
    target: EventTarget | null;
    clientX: number;
    clientY: number;
    buttons: number;
  } | null = null;

  const setHoveredElement = (next: HTMLElement | null) => {
    const normalizedNext = next && next.isConnected ? next : null;
    if (hoveredElement === normalizedNext) return;
    if (hoveredElement && hoveredElement.isConnected) {
      hoveredElement.setAttribute(SCROLLBAR_HOVER_ATTR, "false");
    }
    hoveredElement = normalizedNext;
    if (hoveredElement) {
      hoveredElement.setAttribute(SCROLLBAR_HOVER_ATTR, "true");
    }
  };

  const evaluateAt = (target: EventTarget | null, clientX: number, clientY: number) => {
    const startElement = resolveStartElement(target);
    const match = findScrollbarProximityTarget(startElement, clientX, clientY);
    setHoveredElement(match);
  };

  const flushMove = () => {
    rafId = null;
    const move = pendingMove;
    pendingMove = null;
    if (!move) return;

    if (draggingElement) {
      if (!draggingElement.isConnected || (move.buttons & 1) === 0) {
        draggingElement = null;
      } else {
        setHoveredElement(draggingElement);
        return;
      }
    }

    evaluateAt(move.target, move.clientX, move.clientY);
  };

  const handlePointerMove = (event: PointerEvent) => {
    if (event.pointerType === "touch") return;
    pendingMove = {
      target: event.target,
      clientX: event.clientX,
      clientY: event.clientY,
      buttons: event.buttons,
    };
    if (rafId === null) {
      rafId = win.requestAnimationFrame(flushMove);
    }
  };

  const handlePointerDown = (event: PointerEvent) => {
    if (event.pointerType === "touch" || event.button !== 0) return;
    const match = findScrollbarProximityTarget(
      resolveStartElement(event.target),
      event.clientX,
      event.clientY,
    );
    if (match) {
      draggingElement = match;
      setHoveredElement(match);
    }
  };

  const handlePointerUp = (event: PointerEvent | MouseEvent) => {
    if (!draggingElement) return;
    draggingElement = null;
    evaluateAt(event.target, event.clientX, event.clientY);
  };

  const handlePointerCancel = () => {
    draggingElement = null;
    setHoveredElement(null);
  };

  const handlePointerLeave = () => {
    if (draggingElement) return;
    pendingMove = null;
    setHoveredElement(null);
  };

  const handleBlur = () => {
    draggingElement = null;
    pendingMove = null;
    setHoveredElement(null);
  };

  doc.addEventListener("pointermove", handlePointerMove, { passive: true });
  doc.addEventListener("pointerdown", handlePointerDown, { passive: true });
  win.addEventListener("pointerup", handlePointerUp, { passive: true });
  win.addEventListener("mouseup", handlePointerUp, { passive: true });
  win.addEventListener("pointercancel", handlePointerCancel, { passive: true });
  doc.documentElement.addEventListener("pointerleave", handlePointerLeave, { passive: true });
  doc.addEventListener("mouseleave", handlePointerLeave, { passive: true });
  win.addEventListener("blur", handleBlur);

  return () => {
    if (rafId !== null) {
      win.cancelAnimationFrame(rafId);
      rafId = null;
    }
    pendingMove = null;
    draggingElement = null;
    setHoveredElement(null);
    doc.removeEventListener("pointermove", handlePointerMove);
    doc.removeEventListener("pointerdown", handlePointerDown);
    win.removeEventListener("pointerup", handlePointerUp);
    win.removeEventListener("mouseup", handlePointerUp);
    win.removeEventListener("pointercancel", handlePointerCancel);
    doc.documentElement.removeEventListener("pointerleave", handlePointerLeave);
    doc.removeEventListener("mouseleave", handlePointerLeave);
    win.removeEventListener("blur", handleBlur);
  };
}
