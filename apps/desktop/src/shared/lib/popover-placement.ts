export type LookupAnchor = {
  top: number;
  bottom: number;
  centerX: number;
  left?: number;
  right?: number;
};
export type LookupRect = { top: number; bottom: number; left: number; right: number; width: number; height: number };
export type PopoverPreferredSide = "auto" | "above" | "below" | "left" | "right";
export type PopoverResolvedSide = "above" | "below" | "left" | "right";

export const LOOKUP_POPOVER_HEIGHT = 360;

export function lookupAnchorFromRect(
  rect: Pick<LookupRect, "top" | "bottom" | "left" | "width"> & Partial<Pick<LookupRect, "right">>,
): LookupAnchor {
  return {
    top: rect.top,
    bottom: rect.bottom,
    left: rect.left,
    right: rect.right ?? rect.left + rect.width,
    centerX: rect.left + rect.width / 2,
  };
}

export function isLookupAnchorVisible(
  rect: LookupRect,
  viewportWidth: number,
  viewportHeight: number,
  viewportTop = 0,
  viewportBottomInset = 0,
): boolean {
  if (!rect.width && !rect.height) return false;
  return rect.bottom > viewportTop
    && rect.top < viewportHeight - viewportBottomInset
    && rect.right > 0
    && rect.left < viewportWidth;
}

type PlacementInput = {
  anchor: LookupAnchor;
  popoverHeight: number;
  viewportHeight: number;
  viewportTop?: number;
  viewportBottomInset?: number;
  margin?: number;
  gap?: number;
};

export function placeLookupPopover({
  anchor,
  popoverHeight,
  viewportHeight,
  viewportTop = 40,
  viewportBottomInset = 0,
  margin = 12,
  gap = 10,
}: PlacementInput) {
  const effectiveBottom = Math.max(viewportTop + margin, viewportHeight - viewportBottomInset);
  const availableAbove = Math.max(0, anchor.top - gap - viewportTop - margin);
  const availableBelow = Math.max(0, effectiveBottom - margin - anchor.bottom - gap);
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
  preferredSide?: PopoverPreferredSide;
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
  viewportBottomInset = 0,
  margin = 12,
  gap = 10,
  preferredSide = "auto",
  arrowInset = 22,
  arrowSize = 16,
}: AnchoredPopoverPlacementInput): {
  side: PopoverResolvedSide;
  top: number;
  left: number;
  width: number;
  height: number;
  maxHeight: number;
  arrowLeft: number;
  arrowTop: number;
} {
  if (preferredSide === "right" || preferredSide === "left") {
    const anchorLeft = anchor.left ?? anchor.centerX;
    const anchorRight = anchor.right ?? anchor.centerX;
    const availableRight = Math.max(0, viewportWidth - margin - anchorRight - gap);
    const availableLeft = Math.max(0, anchorLeft - gap - margin);
    const minHorizontalWidth = Math.min(popoverWidth, 220);

    let horizontalSide: "right" | "left" | null = null;
    if (preferredSide === "right") {
      if (availableRight >= minHorizontalWidth) horizontalSide = "right";
      else if (availableLeft >= minHorizontalWidth) horizontalSide = "left";
    } else {
      if (availableLeft >= minHorizontalWidth) horizontalSide = "left";
      else if (availableRight >= minHorizontalWidth) horizontalSide = "right";
    }

    if (horizontalSide !== null) {
      const availableWidth = horizontalSide === "right" ? availableRight : availableLeft;
      const width = Math.min(popoverWidth, availableWidth);
      const left = horizontalSide === "right"
        ? anchorRight + gap
        : anchorLeft - gap - width;
      const effectiveBottom = Math.max(viewportTop + margin, viewportHeight - viewportBottomInset);
      const minTop = viewportTop + margin;
      const maxHeight = Math.max(0, effectiveBottom - margin - minTop);
      const visibleHeight = Math.min(popoverHeight, maxHeight);
      const anchorCenterY = (anchor.top + anchor.bottom) / 2;
      const idealTop = anchor.top - 4;
      const maxTop = Math.max(minTop, effectiveBottom - margin - visibleHeight);
      const top = Math.min(Math.max(minTop, idealTop), maxTop);
      const maxArrowTop = Math.max(arrowInset, visibleHeight - arrowInset - arrowSize);
      const arrowTop = Math.min(
        Math.max(arrowInset, anchorCenterY - top - arrowSize / 2),
        maxArrowTop,
      );

      return {
        side: horizontalSide,
        top,
        left,
        width,
        height: visibleHeight,
        maxHeight,
        arrowLeft: arrowInset,
        arrowTop,
      };
    }
  }

  const vertical = placeLookupPopover({
    anchor,
    popoverHeight,
    viewportHeight,
    viewportTop,
    viewportBottomInset,
    margin,
    gap,
  });
  if (preferredSide === "above" || preferredSide === "below") {
    const effectiveBottom = Math.max(viewportTop + margin, viewportHeight - viewportBottomInset);
    const availableAbove = Math.max(0, anchor.top - gap - viewportTop - margin);
    const availableBelow = Math.max(0, effectiveBottom - margin - anchor.bottom - gap);
    const forcedAvailable = preferredSide === "below" ? availableBelow : availableAbove;
    if (forcedAvailable >= Math.min(popoverHeight, 120)) {
      const visibleHeight = Math.min(popoverHeight, forcedAvailable);
      const top = preferredSide === "below" ? anchor.bottom + gap : anchor.top - gap - visibleHeight;
      const horizontal = placeLookupPopoverHorizontally({
        anchorCenterX: anchor.centerX,
        popoverWidth,
        viewportWidth,
        margin,
        arrowInset,
        arrowSize,
      });
      return {
        side: preferredSide,
        top,
        maxHeight: forcedAvailable,
        height: visibleHeight,
        ...horizontal,
        arrowTop: arrowInset,
      };
    }
  }
  const horizontal = placeLookupPopoverHorizontally({
    anchorCenterX: anchor.centerX,
    popoverWidth,
    viewportWidth,
    margin,
    arrowInset,
    arrowSize,
  });

  return { ...vertical, ...horizontal, arrowTop: arrowInset };
}
