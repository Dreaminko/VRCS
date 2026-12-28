import { prefersReducedMotion } from "../app-motion.ts";

export const ACTIVE_SEGMENTED_BUTTON_SELECTOR =
  ":scope > button.active, :scope > button[aria-selected='true'], :scope > button[aria-pressed='true']";

export interface SegmentedButtonLike {
  readonly offsetLeft: number;
  readonly offsetTop: number;
  readonly offsetWidth: number;
  readonly offsetHeight: number;
}

export interface SegmentedGroupLike {
  readonly isConnected: boolean;
  readonly classList: {
    add(...tokens: string[]): void;
    remove(...tokens: string[]): void;
  };
  readonly style: {
    setProperty(property: string, value: string): void;
  };
  querySelector<T extends SegmentedButtonLike = HTMLButtonElement>(selectors: string): T | null;
}

export interface SegmentedToggleSliderState {
  measured: boolean;
  prevActive: SegmentedButtonLike | null;
  x: number;
  y: number;
  w: number;
  h: number;
}

export function createSegmentedToggleSliderState(): SegmentedToggleSliderState {
  return {
    measured: false,
    prevActive: null,
    x: -1,
    y: -1,
    w: -1,
    h: -1,
  };
}

export function syncSegmentedToggleSlider(
  group: SegmentedGroupLike,
  state: SegmentedToggleSliderState,
  allowSlide: boolean,
  isReducedMotion: () => boolean = prefersReducedMotion,
): void {
  const active = group.querySelector<SegmentedButtonLike>(ACTIVE_SEGMENTED_BUTTON_SELECTOR);

  if (!active || !group.isConnected || active.offsetWidth <= 0 || active.offsetHeight <= 0) {
    group.classList.remove("has-slider", "is-sliding");
    state.measured = false;
    state.prevActive = null;
    return;
  }

  const x = active.offsetLeft;
  const y = active.offsetTop;
  const w = active.offsetWidth;
  const h = active.offsetHeight;

  const changed =
    state.x !== x
    || state.y !== y
    || state.w !== w
    || state.h !== h
    || state.prevActive !== active
    || !state.measured;

  if (!changed) {
    return;
  }

  const reduced = isReducedMotion();
  const shouldSlide =
    allowSlide
    && state.measured
    && state.prevActive !== null
    && state.prevActive !== active
    && !reduced;

  if (shouldSlide) {
    group.classList.add("is-sliding");
  } else {
    group.classList.remove("is-sliding");
  }

  if (state.x !== x) {
    group.style.setProperty("--seg-x", `${x}px`);
    state.x = x;
  }
  if (state.y !== y) {
    group.style.setProperty("--seg-y", `${y}px`);
    state.y = y;
  }
  if (state.w !== w) {
    group.style.setProperty("--seg-w", `${w}px`);
    state.w = w;
  }
  if (state.h !== h) {
    group.style.setProperty("--seg-h", `${h}px`);
    state.h = h;
  }

  group.classList.add("has-slider");
  state.measured = true;
  state.prevActive = active;
}
