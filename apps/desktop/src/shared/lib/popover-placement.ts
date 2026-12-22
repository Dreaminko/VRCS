export type LookupAnchor = { top: number; bottom: number; centerX: number };
export type LookupRect = { top: number; bottom: number; left: number; right: number; width: number; height: number };

export const LOOKUP_POPOVER_HEIGHT = 360;

export function lookupAnchorFromRect(
  rect: Pick<LookupRect, "top" | "bottom" | "left" | "width">,
): LookupAnchor {
  return {
    top: rect.top,
    bottom: rect.bottom,
    centerX: rect.left + rect.width / 2,
  };
}

export function isLookupAnchorVisible(
  rect: LookupRect,
  viewportWidth: number,
  viewportHeight: number,
  viewportTop = 0,
): boolean {
  if (!rect.width && !rect.height) return false;
  return rect.bottom > viewportTop
    && rect.top < viewportHeight
    && rect.right > 0
    && rect.left < viewportWidth;
}

type PlacementInput = {
  anchor: LookupAnchor;
  popoverHeight: number;
  viewportHeight: number;
  viewportTop?: number;
  margin?: number;
  gap?: number;
};

export function placeLookupPopover({
  anchor,
  popoverHeight,
  viewportHeight,
  viewportTop = 40,
  margin = 12,
  gap = 10,
}: PlacementInput) {
  const availableAbove = Math.max(0, anchor.top - gap - viewportTop - margin);
  const availableBelow = Math.max(0, viewportHeight - margin - anchor.bottom - gap);
  const side = availableBelow >= popoverHeight || availableBelow >= availableAbove ? "below" : "above";
  const maxHeight = side === "below" ? availableBelow : availableAbove;
  const visibleHeight = Math.min(popoverHeight, maxHeight);
  const top = side === "below" ? anchor.bottom + gap : anchor.top - gap - visibleHeight;

  return { side, top, maxHeight, height: visibleHeight } as const;
}

type HorizontalPlacementInput = {
  anchorCenterX: number;
  popoverWidth: number;
  viewportWidth: number;
  margin?: number;
  arrowInset?: number;
  arrowSize?: number;
};

export function placeLookupPopoverHorizontally({
  anchorCenterX,
  popoverWidth,
  viewportWidth,
  margin = 12,
  arrowInset = 22,
  arrowSize = 16,
}: HorizontalPlacementInput) {
  const width = Math.min(popoverWidth, Math.max(0, viewportWidth - margin * 2));
  const maxLeft = Math.max(margin, viewportWidth - width - margin);
  const left = Math.min(
    Math.max(margin, anchorCenterX - width / 2),
    maxLeft,
  );
  const maxArrowLeft = Math.max(arrowInset, width - arrowInset - arrowSize);
  const arrowLeft = Math.min(
    Math.max(arrowInset, anchorCenterX - left - arrowSize / 2),
    maxArrowLeft,
  );

  return { width, left, arrowLeft } as const;
}

type AnchoredPopoverPlacementInput = PlacementInput & {
  popoverWidth: number;
  viewportWidth: number;
  arrowInset?: number;
  arrowSize?: number;
};

export function placeAnchoredPopover({
  anchor,
  popoverWidth,
  popoverHeight,
  viewportWidth,
  viewportHeight,
  viewportTop = 40,
  margin = 12,
  gap = 10,
  arrowInset = 22,
  arrowSize = 16,
}: AnchoredPopoverPlacementInput) {
  const vertical = placeLookupPopover({
    anchor,
    popoverHeight,
    viewportHeight,
    viewportTop,
    margin,
    gap,
  });
  const horizontal = placeLookupPopoverHorizontally({
    anchorCenterX: anchor.centerX,
    popoverWidth,
    viewportWidth,
    margin,
    arrowInset,
    arrowSize,
  });

  return { ...vertical, ...horizontal } as const;
}
