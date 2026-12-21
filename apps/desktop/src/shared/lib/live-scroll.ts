export const LIVE_SCROLL_BOTTOM_THRESHOLD = 48;
export const LIVE_SCROLL_RETURN_MAX_VIEWPORTS = 1.5;
export const LIVE_SCROLL_RETURN_MIN_ANIMATED_DISTANCE = 900;
export const LIVE_SCROLL_RETURN_MIN_DURATION_MS = 160;
export const LIVE_SCROLL_RETURN_MAX_DURATION_MS = 240;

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
    + (LIVE_SCROLL_RETURN_MAX_DURATION_MS - LIVE_SCROLL_RETURN_MIN_DURATION_MS) * ratio,
  );
  return { startScrollTop, durationMs, maxScrollTop, jumped };
}

export function easeOutCubic(progress: number): number {
  const clamped = Math.min(1, Math.max(0, progress));
  return 1 - (1 - clamped) ** 3;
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
