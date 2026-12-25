import { prefersReducedMotion } from "./app-motion";

const GROUP_SELECTOR = ".theme-toggle-group, .time-format-toggle-group";
const ACTIVE_BUTTON_SELECTOR =
  ":scope > button.active, :scope > button[aria-selected='true'], :scope > button[aria-pressed='true']";

interface GroupState {
  measured: boolean;
  prevActive: HTMLButtonElement | null;
  x: number;
  y: number;
  w: number;
  h: number;
}

let installed = false;

export function installSegmentedToggleMotion(): () => void {
  if (installed || typeof document === "undefined") {
    return () => {};
  }
  installed = true;

  const states = new WeakMap<HTMLElement, GroupState>();
  const observed = new Set<HTMLElement>();

  const syncGroup = (group: HTMLElement, allowSlide: boolean) => {
    const active = group.querySelector<HTMLButtonElement>(ACTIVE_BUTTON_SELECTOR);
    let state = states.get(group);
    if (!state) {
      state = { measured: false, prevActive: null, x: -1, y: -1, w: -1, h: -1 };
      states.set(group, state);
    }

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

    const shouldSlide =
      allowSlide
      && state.measured
      && state.prevActive !== null
      && state.prevActive !== active
      && !prefersReducedMotion();

    if (shouldSlide) {
      group.classList.add("is-sliding");
    } else if (!allowSlide) {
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
  };

  const resizeObserver =
    typeof ResizeObserver !== "undefined"
      ? new ResizeObserver((entries) => {
          for (const entry of entries) {
            const target = entry.target as HTMLElement;
            const group = target.matches(GROUP_SELECTOR)
              ? target
              : target.parentElement?.closest<HTMLElement>(GROUP_SELECTOR);
            if (group) syncGroup(group, false);
          }
        })
      : null;

  const trackGroup = (group: HTMLElement) => {
    if (!observed.has(group)) {
      observed.add(group);
      resizeObserver?.observe(group);
    }
    syncGroup(group, false);
  };

  const untrackTree = (node: Node) => {
    if (!(node instanceof HTMLElement)) return;
    if (node.matches(GROUP_SELECTOR) && observed.has(node)) {
      observed.delete(node);
      resizeObserver?.unobserve(node);
    }
    for (const group of node.querySelectorAll<HTMLElement>(GROUP_SELECTOR)) {
      if (observed.has(group)) {
        observed.delete(group);
        resizeObserver?.unobserve(group);
      }
    }
  };

  const scanTree = (node: Node) => {
    if (!(node instanceof HTMLElement)) return;
    if (node.matches(GROUP_SELECTOR)) {
      trackGroup(node);
    }
    for (const group of node.querySelectorAll<HTMLElement>(GROUP_SELECTOR)) {
      trackGroup(group);
    }
  };

  if (document.body) {
    scanTree(document.body);
  }

  const mutationObserver = new MutationObserver((mutations) => {
    const slideGroups = new Set<HTMLElement>();
    const layoutGroups = new Set<HTMLElement>();

    for (const mutation of mutations) {
      if (mutation.type === "attributes" && mutation.target instanceof HTMLElement) {
        const target = mutation.target;
        if (target.tagName === "BUTTON") {
          const parent = target.parentElement;
          if (parent && parent.matches(GROUP_SELECTOR)) {
            slideGroups.add(parent);
          }
        }
      } else if (mutation.type === "childList") {
        if (mutation.target instanceof HTMLElement && mutation.target.matches(GROUP_SELECTOR)) {
          layoutGroups.add(mutation.target);
        }
        for (const removed of mutation.removedNodes) {
          untrackTree(removed);
        }
        for (const added of mutation.addedNodes) {
          scanTree(added);
        }
      }
    }

    for (const group of layoutGroups) {
      if (!slideGroups.has(group)) trackGroup(group);
    }
    for (const group of slideGroups) {
      if (!observed.has(group)) {
        observed.add(group);
        resizeObserver?.observe(group);
      }
      syncGroup(group, true);
    }
  });

  mutationObserver.observe(document.documentElement, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["class", "aria-selected", "aria-pressed"],
  });

  const handleFontsReady = () => {
    for (const group of observed) {
      if (group.isConnected) syncGroup(group, false);
    }
  };
  void document.fonts?.ready.then(handleFontsReady);

  return () => {
    installed = false;
    mutationObserver.disconnect();
    resizeObserver?.disconnect();
    observed.clear();
  };
}
