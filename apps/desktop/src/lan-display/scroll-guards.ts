export const STAGE_BOTTOM_THRESHOLD = 48;
export const COMPACT_BOTTOM_THRESHOLD = 24;
export const TOUCH_UNPIN_SLOP_PX = 8;

export function prefersReducedMotion(): boolean {
  return Boolean(
    typeof window !== "undefined"
    && window.matchMedia
    && window.matchMedia("(prefers-reduced-motion: reduce)").matches,
  );
}

export function isEditableTarget(target: EventTarget | null): boolean {
  return Boolean(
    target instanceof Element
    && target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]'),
  );
}

export function isPortraitRotatedRoot(rootEl: HTMLElement | null, landscapeMode: boolean): boolean {
  return Boolean(
    landscapeMode
    && rootEl
    && typeof window !== "undefined"
    && window.matchMedia("(orientation: portrait)").matches
    && getComputedStyle(rootEl).transform !== "none",
  );
}

export function isScrollbarPointerDown(
  el: HTMLElement,
  event: PointerEvent,
  landscapeMode: boolean,
): boolean {
  if (event.button !== 0 || event.target !== el) return false;
  const bounds = el.getBoundingClientRect();
  if (!el.offsetWidth || !bounds.width) return false;
  const rootEl = document.getElementById("app");
  if (isPortraitRotatedRoot(rootEl, landscapeMode)) {
    const scale = bounds.height / el.offsetWidth;
    const contentTop = bounds.top + el.clientLeft * scale;
    const contentBottom = contentTop + el.clientWidth * scale;
    return event.clientY < contentTop || event.clientY >= contentBottom;
  }
  const scale = bounds.width / el.offsetWidth;
  const contentLeft = bounds.left + el.clientLeft * scale;
  const contentRight = contentLeft + el.clientWidth * scale;
  return event.clientX < contentLeft || event.clientX >= contentRight;
}

export interface ScrollFollowGuardOptions {
  threshold: number;
  isActive: () => boolean;
  isPinned: () => boolean;
  setPinned: (pinned: boolean) => void;
  isAnimating?: () => boolean;
  isLandscapeMode: () => boolean;
  getPrevTop: () => number;
  setPrevTop: (value: number) => void;
}

export function attachScrollFollowGuards(
  el: HTMLElement,
  opts: ScrollFollowGuardOptions,
): () => void {
  let touchLast: { x: number; y: number } | null = null;
  let touchDownAccum = 0;
  let pointerActive = false;

  const pauseIfScrollable = () => {
    if (opts.isActive() && el.scrollTop > 0) opts.setPinned(false);
  };

  const resumeIfAtBottom = () => {
    if (!opts.isActive() || opts.isPinned()) return;
    const maxTop = Math.max(0, el.scrollHeight - el.clientHeight);
    if (maxTop - el.scrollTop <= opts.threshold) opts.setPinned(true);
  };

  const onWheel = (ev: WheelEvent) => {
    if (!opts.isActive() || ev.defaultPrevented || ev.ctrlKey) return;
    if (ev.deltaY < 0) pauseIfScrollable();
    else if (ev.deltaY > 0) resumeIfAtBottom();
  };

  const onPointerDown = (ev: PointerEvent) => {
    if (!opts.isActive()) return;
    pointerActive = true;
    if (ev.button === 1 || isScrollbarPointerDown(el, ev, opts.isLandscapeMode())) {
      pauseIfScrollable();
    }
  };

  const onPointerEnd = () => {
    pointerActive = false;
  };

  const onTouchStart = (ev: TouchEvent) => {
    const pt = ev.touches.length === 1 ? ev.touches[0] : null;
    touchLast = pt ? { x: pt.clientX, y: pt.clientY } : null;
    touchDownAccum = 0;
  };

  const onTouchMove = (ev: TouchEvent) => {
    const pt = ev.touches.length === 1 ? ev.touches[0] : null;
    if (opts.isActive() && touchLast && pt && !ev.defaultPrevented) {
      const rotated = isPortraitRotatedRoot(document.getElementById("app"), opts.isLandscapeMode());
      const dy = rotated ? -(pt.clientX - touchLast.x) : (pt.clientY - touchLast.y);
      const dx = rotated ? (pt.clientY - touchLast.y) : (pt.clientX - touchLast.x);
      if (dy > 0 && dy >= Math.abs(dx)) {
        touchDownAccum += dy;
        if (touchDownAccum >= TOUCH_UNPIN_SLOP_PX) pauseIfScrollable();
      } else if (dy < -2) {
        touchDownAccum = 0;
        resumeIfAtBottom();
      }
    }
    touchLast = pt ? { x: pt.clientX, y: pt.clientY } : null;
  };

  const onTouchEnd = () => {
    touchLast = null;
    touchDownAccum = 0;
  };

  const onScroll = () => {
    if (!opts.isActive()) return;
    const maxTop = Math.max(0, el.scrollHeight - el.clientHeight);
    const curTop = el.scrollTop;
    const animating = Boolean(opts.isAnimating && opts.isAnimating());
    if (opts.isPinned()) {
      if (pointerActive && !animating && curTop < Math.min(opts.getPrevTop(), maxTop) - 1) {
        opts.setPinned(false);
      }
    } else if (!animating) {
      if (maxTop <= 1 || (curTop > opts.getPrevTop() && maxTop - curTop <= opts.threshold)) {
        opts.setPinned(true);
      }
    }
    opts.setPrevTop(curTop);
  };

  el.addEventListener("wheel", onWheel, { passive: true });
  el.addEventListener("pointerdown", onPointerDown);
  window.addEventListener("pointerup", onPointerEnd);
  window.addEventListener("pointercancel", onPointerEnd);
  el.addEventListener("touchstart", onTouchStart, { passive: true });
  el.addEventListener("touchmove", onTouchMove, { passive: true });
  el.addEventListener("touchend", onTouchEnd);
  el.addEventListener("touchcancel", onTouchEnd);
  el.addEventListener("scroll", onScroll, { passive: true });

  return () => {
    el.removeEventListener("wheel", onWheel);
    el.removeEventListener("pointerdown", onPointerDown);
    window.removeEventListener("pointerup", onPointerEnd);
    window.removeEventListener("pointercancel", onPointerEnd);
    el.removeEventListener("touchstart", onTouchStart);
    el.removeEventListener("touchmove", onTouchMove);
    el.removeEventListener("touchend", onTouchEnd);
    el.removeEventListener("touchcancel", onTouchEnd);
    el.removeEventListener("scroll", onScroll);
  };
}

export function fitRecentCompactGroups(
  heights: readonly number[],
  availableHeight: number,
  gap: number,
): number {
  let count = 0;
  let used = 0;
  for (let i = heights.length - 1; i >= 0 && availableHeight > 0; i -= 1) {
    const next = used + (count > 0 ? gap : 0) + heights[i];
    if (next > availableHeight) break;
    used = next;
    count += 1;
  }
  return Math.max(1, count);
}
