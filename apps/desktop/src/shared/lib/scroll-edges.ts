export const DEFAULT_SCROLL_EDGE_THRESHOLD = 2;
export const DEFAULT_SCROLL_EDGE_RAMP = 28;

export type ScrollEdgeMetrics = {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
};

export type ScrollEdgeState = {
  top: boolean;
  bottom: boolean;
  topProgress: number;
  bottomProgress: number;
};

export const NO_SCROLL_EDGES: ScrollEdgeState = {
  top: false,
  bottom: false,
  topProgress: 0,
  bottomProgress: 0,
};

function clampProgress(distance: number, ramp: number): number {
  if (distance <= 0) return 0;
  if (distance >= ramp) return 1;
  return distance / ramp;
}

export function measureScrollEdges(
  metrics: ScrollEdgeMetrics,
  threshold = DEFAULT_SCROLL_EDGE_THRESHOLD,
  ramp = DEFAULT_SCROLL_EDGE_RAMP,
): ScrollEdgeState {
  const { scrollTop, scrollHeight, clientHeight } = metrics;
  if (
    !Number.isFinite(scrollTop) ||
    !Number.isFinite(scrollHeight) ||
    !Number.isFinite(clientHeight) ||
    !Number.isFinite(threshold) ||
    !Number.isFinite(ramp) ||
    threshold < 0 ||
    ramp <= 0 ||
    clientHeight <= 0 ||
    scrollHeight <= 0 ||
    scrollHeight - clientHeight <= threshold
  ) {
    return NO_SCROLL_EDGES;
  }

  const topDistance = scrollTop - threshold;
  const remaining = scrollHeight - clientHeight - scrollTop;
  const bottomDistance = remaining - threshold;

  const top = topDistance > 0;
  const bottom = bottomDistance > 0;

  return {
    top,
    bottom,
    topProgress: top ? clampProgress(topDistance, ramp) : 0,
    bottomProgress: bottom ? clampProgress(bottomDistance, ramp) : 0,
  };
}
