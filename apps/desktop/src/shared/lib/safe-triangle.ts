export interface Point2D {
  x: number;
  y: number;
}

export interface RectBox {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

function crossSign(p1: Point2D, p2: Point2D, p3: Point2D): number {
  return (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y);
}

function pointInTriangle(pt: Point2D, v1: Point2D, v2: Point2D, v3: Point2D): boolean {
  const d1 = crossSign(pt, v1, v2);
  const d2 = crossSign(pt, v2, v3);
  const d3 = crossSign(pt, v3, v1);
  const hasNeg = d1 < 0 || d2 < 0 || d3 < 0;
  const hasPos = d1 > 0 || d2 > 0 || d3 > 0;
  return !(hasNeg && hasPos);
}

/**
 * Checks whether `point` lies inside the safe triangle corridor formed by the previous
 * pointer position `apex` and the near-side top/bottom corners of `submenuRect`, while
 * moving horizontally toward the submenu.
 */
export function isPointInSubmenuSafeTriangle({
  point,
  apex,
  submenuRect,
  flipLeft = false,
  padding = 8,
}: {
  point: Point2D;
  apex: Point2D;
  submenuRect: RectBox;
  flipLeft?: boolean;
  padding?: number;
}): boolean {
  if (flipLeft) {
    if (point.x >= apex.x - 0.5 || point.x < submenuRect.right - 4) return false;
    const nearX = submenuRect.right;
    const topCorner: Point2D = { x: nearX, y: submenuRect.top - padding };
    const bottomCorner: Point2D = { x: nearX, y: submenuRect.bottom + padding };
    return pointInTriangle(point, apex, topCorner, bottomCorner);
  }

  if (point.x <= apex.x + 0.5 || point.x > submenuRect.left + 4) return false;
  const nearX = submenuRect.left;
  const topCorner: Point2D = { x: nearX, y: submenuRect.top - padding };
  const bottomCorner: Point2D = { x: nearX, y: submenuRect.bottom + padding };
  return pointInTriangle(point, apex, topCorner, bottomCorner);
}
