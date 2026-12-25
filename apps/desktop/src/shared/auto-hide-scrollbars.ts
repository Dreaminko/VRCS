import { prefersReducedMotion } from "./app-motion";

const IDLE_HIDE_DELAY_MS = 900;
const FADE_IN_MS = 120;
const FADE_OUT_MS = 380;
const SCROLLBAR_HOTZONE_PX = 16;

interface ScrollbarState {
  visibility: number;
  target: number;
  animStart: number;
  animFrom: number;
  animDuration: number;
  hideTimer: number | null;
  pinned: boolean;
}

let installed = false;

function isOverflowScrollable(value: string): boolean {
  return value === "auto" || value === "scroll" || value === "overlay";
}

function hasScrollableOverflow(el: HTMLElement): boolean {
  return (
    (el.clientHeight > 0 && el.scrollHeight > el.clientHeight + 1)
    || (el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 1)
  );
}

function isPointInScrollbarHotzone(
  el: HTMLElement,
  clientX: number,
  clientY: number,
): boolean {
  const canScrollY = el.clientHeight > 0 && el.scrollHeight > el.clientHeight + 1;
  const canScrollX = el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 1;
  if (!canScrollY && !canScrollX) return false;

  const rect = el.getBoundingClientRect();
  if (
    clientX < rect.left
    || clientX > rect.right
    || clientY < rect.top
    || clientY > rect.bottom
  ) {
    return false;
  }

  const nearRightEdge = canScrollY && rect.right - clientX <= SCROLLBAR_HOTZONE_PX;
  const nearBottomEdge = canScrollX && rect.bottom - clientY <= SCROLLBAR_HOTZONE_PX;
  if (!nearRightEdge && !nearBottomEdge) return false;

  const style = window.getComputedStyle(el);
  if (style.scrollbarWidth === "none") return false;
  if (nearRightEdge && isOverflowScrollable(style.overflowY)) {
    return true;
  }
  if (nearBottomEdge && isOverflowScrollable(style.overflowX)) {
    return true;
  }
  return false;
}

function findScrollbarHotzoneElement(
  target: EventTarget | null,
  clientX: number,
  clientY: number,
): HTMLElement | null {
  let node: Element | null = target instanceof Element ? target : null;
  while (node) {
    if (node instanceof HTMLElement && isPointInScrollbarHotzone(node, clientX, clientY)) {
      return node;
    }
    node = node.parentElement;
  }
  return null;
}

function applyVisibility(el: HTMLElement, value: number) {
  if (value <= 0.002) {
    el.style.removeProperty("--scrollbar-visibility");
    return;
  }
  const pct = value >= 0.998 ? "100%" : `${(value * 100).toFixed(1)}%`;
  el.style.setProperty("--scrollbar-visibility", pct);
}

/**
 * Installs a lightweight global controller that fades scrollbars in smoothly
 * while scrolling (or hovering/dragging a scrollbar edge) and fades them out
 * after a period of inactivity.
 */
export function installAutoHideScrollbars(): () => void {
  if (installed || typeof document === "undefined" || typeof window === "undefined") {
    return () => {};
  }
  installed = true;

  const states = new WeakMap<HTMLElement, ScrollbarState>();
  const animating = new Set<HTMLElement>();
  const tracked = new Set<HTMLElement>();
  let rafId: number | null = null;
  let pointerFrameId: number | null = null;
  let pendingPointer: { target: EventTarget | null; clientX: number; clientY: number } | null = null;
  let hoveredElement: HTMLElement | null = null;
  let draggingElement: HTMLElement | null = null;

  const getState = (el: HTMLElement): ScrollbarState => {
    let state = states.get(el);
    if (!state) {
      state = {
        visibility: 0,
        target: 0,
        animStart: 0,
        animFrom: 0,
        animDuration: 0,
        hideTimer: null,
        pinned: false,
      };
      states.set(el, state);
    }
    return state;
  };

  const clearHideTimer = (state: ScrollbarState) => {
    if (state.hideTimer !== null) {
      window.clearTimeout(state.hideTimer);
      state.hideTimer = null;
    }
  };

  const ensureRaf = () => {
    if (rafId !== null || animating.size === 0) return;
    rafId = window.requestAnimationFrame(stepAnimations);
  };

  const animateTo = (el: HTMLElement, target: number, duration: number) => {
    const state = getState(el);
    if (target > 0) tracked.add(el);

    if (prefersReducedMotion() || duration <= 0) {
      state.visibility = target;
      state.target = target;
      animating.delete(el);
      applyVisibility(el, target);
      if (target === 0 && !state.pinned) {
        tracked.delete(el);
      }
      return;
    }

    if (state.target === target && (animating.has(el) || Math.abs(state.visibility - target) < 0.002)) {
      return;
    }

    const distance = Math.abs(target - state.visibility);
    state.target = target;
    state.animFrom = state.visibility;
    state.animStart = performance.now();
    state.animDuration = Math.max(40, duration * distance);
    animating.add(el);
    ensureRaf();
  };

  const scheduleHide = (el: HTMLElement) => {
    const state = getState(el);
    clearHideTimer(state);
    if (state.pinned) return;
    state.hideTimer = window.setTimeout(() => {
      state.hideTimer = null;
      if (!el.isConnected) {
        animating.delete(el);
        tracked.delete(el);
        return;
      }
      if (!state.pinned) {
        animateTo(el, 0, FADE_OUT_MS);
      }
    }, IDLE_HIDE_DELAY_MS);
  };

  const reveal = (el: HTMLElement) => {
    const state = getState(el);
    animateTo(el, 1, FADE_IN_MS);
    if (!state.pinned) {
      scheduleHide(el);
    } else {
      clearHideTimer(state);
    }
  };

  const setPinned = (el: HTMLElement, pinned: boolean) => {
    const state = getState(el);
    if (state.pinned === pinned) return;
    state.pinned = pinned;
    if (pinned) {
      clearHideTimer(state);
      animateTo(el, 1, FADE_IN_MS);
    } else {
      scheduleHide(el);
    }
  };

  const stepAnimations = (now: number) => {
    rafId = null;
    for (const el of Array.from(animating)) {
      if (!el.isConnected) {
        const detached = states.get(el);
        if (detached) clearHideTimer(detached);
        animating.delete(el);
        tracked.delete(el);
        continue;
      }

      const state = states.get(el);
      if (!state) {
        animating.delete(el);
        tracked.delete(el);
        continue;
      }

      const raw = state.animDuration > 0 ? (now - state.animStart) / state.animDuration : 1;
      const t = Math.min(1, Math.max(0, raw));
      const eased = state.target > state.animFrom
        ? 1 - (1 - t) * (1 - t) * (1 - t)
        : 1 - (1 - t) * (1 - t);
      state.visibility = state.animFrom + (state.target - state.animFrom) * eased;
      applyVisibility(el, state.visibility);

      if (t >= 1) {
        state.visibility = state.target;
        applyVisibility(el, state.target);
        animating.delete(el);
        if (state.target === 0 && !state.pinned && state.hideTimer === null) {
          tracked.delete(el);
        }
      }
    }

    if (animating.size > 0) {
      ensureRaf();
    }
  };

  const onScroll = (event: Event) => {
    const target = event.target;
    const el = target instanceof HTMLElement
      ? target
      : target === document
        ? (document.scrollingElement as HTMLElement | null)
        : null;
    if (!el || !hasScrollableOverflow(el)) return;
    reveal(el);
  };

  const updateHoveredHotzone = () => {
    pointerFrameId = null;
    const pointer = pendingPointer;
    pendingPointer = null;
    if (!pointer) return;

    const next = findScrollbarHotzoneElement(pointer.target, pointer.clientX, pointer.clientY);
    if (next === hoveredElement) return;

    const prev = hoveredElement;
    hoveredElement = next;
    if (prev && prev !== draggingElement) {
      setPinned(prev, false);
    }
    if (next) {
      setPinned(next, true);
    }
  };

  const onPointerMove = (event: PointerEvent) => {
    pendingPointer = {
      target: event.target,
      clientX: event.clientX,
      clientY: event.clientY,
    };
    if (pointerFrameId === null) {
      pointerFrameId = window.requestAnimationFrame(updateHoveredHotzone);
    }
  };

  const onPointerDown = (event: PointerEvent) => {
    const hit = findScrollbarHotzoneElement(event.target, event.clientX, event.clientY);
    if (!hit) return;
    draggingElement = hit;
    setPinned(hit, true);
  };

  const releaseDrag = () => {
    if (!draggingElement) return;
    const prev = draggingElement;
    draggingElement = null;
    if (prev !== hoveredElement) {
      setPinned(prev, false);
    }
  };

  const releaseHover = () => {
    if (pointerFrameId !== null) {
      window.cancelAnimationFrame(pointerFrameId);
      pointerFrameId = null;
      pendingPointer = null;
    }
    if (hoveredElement && hoveredElement !== draggingElement) {
      setPinned(hoveredElement, false);
    }
    hoveredElement = null;
  };

  const onWindowBlur = () => {
    releaseDrag();
    releaseHover();
  };

  document.addEventListener("scroll", onScroll, { capture: true, passive: true });
  document.addEventListener("pointermove", onPointerMove, { capture: true, passive: true });
  document.addEventListener("pointerdown", onPointerDown, { capture: true, passive: true });
  document.addEventListener("pointerleave", releaseHover, { passive: true });
  window.addEventListener("pointerup", releaseDrag, { passive: true });
  window.addEventListener("pointercancel", releaseDrag, { passive: true });
  window.addEventListener("blur", onWindowBlur, { passive: true });

  return () => {
    installed = false;
    document.removeEventListener("scroll", onScroll, { capture: true });
    document.removeEventListener("pointermove", onPointerMove, { capture: true });
    document.removeEventListener("pointerdown", onPointerDown, { capture: true });
    document.removeEventListener("pointerleave", releaseHover);
    window.removeEventListener("pointerup", releaseDrag);
    window.removeEventListener("pointercancel", releaseDrag);
    window.removeEventListener("blur", onWindowBlur);
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    if (pointerFrameId !== null) {
      window.cancelAnimationFrame(pointerFrameId);
      pointerFrameId = null;
    }
    for (const el of tracked) {
      const state = states.get(el);
      if (state) clearHideTimer(state);
      el.style.removeProperty("--scrollbar-visibility");
    }
    animating.clear();
    tracked.clear();
  };
}
