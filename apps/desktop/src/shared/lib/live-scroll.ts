export const LIVE_SCROLL_BOTTOM_THRESHOLD = 48;
export const LIVE_SCROLL_RETURN_MAX_VIEWPORTS = 1.5;
export const LIVE_SCROLL_RETURN_MIN_ANIMATED_DISTANCE = 900;
export const LIVE_SCROLL_RETURN_MIN_DURATION_MS = 240;
export const LIVE_SCROLL_RETURN_MAX_DURATION_MS = 380;

export type LiveScrollSnapshot = {
  scrollTop: number;
  previousScrollTop: number;
  scrollHeight: number;
  clientHeight: number;
};

export type ReturnToBottomPlan = {
  startScrollTop: number;
  durationMs: number;
  maxScrollTop: number;
  jumped: boolean;
};

export function planReturnToBottomScroll({
  scrollTop,
  scrollHeight,
  clientHeight,
}: Omit<LiveScrollSnapshot, "previousScrollTop">): ReturnToBottomPlan {
  const maxScrollTop = Math.max(0, scrollHeight - clientHeight);
  const distance = Math.max(0, maxScrollTop - scrollTop);
  const maxAnimatedDistance = Math.max(
    clientHeight * LIVE_SCROLL_RETURN_MAX_VIEWPORTS,
    LIVE_SCROLL_RETURN_MIN_ANIMATED_DISTANCE,
  );
  const jumped = distance > maxAnimatedDistance;
  const startScrollTop = jumped
    ? Math.max(scrollTop, maxScrollTop - maxAnimatedDistance)
    : scrollTop;
  const animatedDistance = Math.max(0, maxScrollTop - startScrollTop);
  const ratio = Math.min(1, animatedDistance / maxAnimatedDistance);
  const durationMs = Math.round(
    LIVE_SCROLL_RETURN_MIN_DURATION_MS
    + (LIVE_SCROLL_RETURN_MAX_DURATION_MS - LIVE_SCROLL_RETURN_MIN_DURATION_MS) * Math.sqrt(ratio),
  );
  return { startScrollTop, durationMs, maxScrollTop, jumped };
}

function cubicBezier(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  progress: number,
): number {
  if (progress <= 0) return 0;
  if (progress >= 1) return 1;

  const cx = 3 * x1;
  const bx = 3 * (x2 - x1) - cx;
  const ax = 1 - cx - bx;
  const cy = 3 * y1;
  const by = 3 * (y2 - y1) - cy;
  const ay = 1 - cy - by;

  let low = 0;
  let high = 1;
  let t = progress;
  for (let iteration = 0; iteration < 8; iteration += 1) {
    const x = ((ax * t + bx) * t + cx) * t - progress;
    if (Math.abs(x) < 1e-5) break;
    if (x < 0) low = t;
    else high = t;
    const dx = (3 * ax * t + 2 * bx) * t + cx;
    const next = Math.abs(dx) > 1e-6 ? t - x / dx : NaN;
    t = next > low && next < high ? next : (low + high) / 2;
  }

  return ((ay * t + by) * t + cy) * t;
}

export function easeReturnToBottom(progress: number, jumped: boolean): number {
  // Align with --motion-ease-enter (long jump) and --motion-ease-standard (short scroll).
  return jumped
    ? cubicBezier(0.16, 1, 0.3, 1, progress)
    : cubicBezier(0.4, 0, 0.2, 1, progress);
}

export function shouldFollowLiveScroll(
  currentlyFollowing: boolean,
  snapshot: LiveScrollSnapshot,
): boolean {
  // Shorter final text or a taller viewport can clamp the browser's offset.
  // Only movement above that clamped position means the reader scrolled up.
  const maximumScrollTop = Math.max(0, snapshot.scrollHeight - snapshot.clientHeight);
  const previousScrollTop = Math.min(snapshot.previousScrollTop, maximumScrollTop);
  if (snapshot.scrollTop < previousScrollTop - 1) {
    return false;
  }

  if (snapshot.previousScrollTop > maximumScrollTop + 1) {
    return currentlyFollowing;
  }

  const distanceFromBottom = maximumScrollTop - snapshot.scrollTop;
  if (distanceFromBottom <= LIVE_SCROLL_BOTTOM_THRESHOLD) {
    return true;
  }

  return currentlyFollowing;
}
