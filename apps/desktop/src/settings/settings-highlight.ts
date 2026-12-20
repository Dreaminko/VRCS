export interface HighlightTargetOptions {
  panelId: string;
  targetText: string;
  observeRoot: Node | null;
  reducedMotion: boolean;
  timeoutMs?: number;
  highlightDurationMs?: number;
  getElementById?: (id: string) => HTMLElement | null;
  createObserver?: (callback: () => void) => { observe: (target: Node, options: MutationObserverInit) => void; disconnect: () => void };
  requestFrame?: (callback: () => void) => number;
  cancelFrame?: (id: number) => void;
  setTimer?: (callback: () => void, ms: number) => number;
  clearTimer?: (id: number) => void;
}

const PRIMARY_SELECTOR = "strong, label, h2, h3, h4, .preference-toggle-title";
const CONTAINER_SELECTOR = ".preference-toggle, .field, .settings-row, .settings-card, .section-heading";
const HIGHLIGHT_CLASS = "settings-search-highlight";

function findMatchingElement(panel: HTMLElement, selector: string, targetText: string): HTMLElement | null {
  let partial: HTMLElement | null = null;
  for (const el of panel.querySelectorAll<HTMLElement>(selector)) {
    const text = el.textContent?.trim().toLocaleLowerCase();
    if (text === targetText) return el;
    if (!partial && text && text.includes(targetText)) partial = el;
  }
  return partial;
}

export function observeAndHighlightSetting({
  panelId,
  targetText,
  observeRoot,
  reducedMotion,
  timeoutMs = 5000,
  highlightDurationMs = 1600,
  getElementById = (id) => document.getElementById(id),
  createObserver = (callback) => new MutationObserver(() => callback()),
  requestFrame = (callback) => window.requestAnimationFrame(callback),
  cancelFrame = (id) => window.cancelAnimationFrame(id),
  setTimer = (callback, ms) => window.setTimeout(callback, ms),
  clearTimer = (id) => window.clearTimeout(id),
}: HighlightTargetOptions): () => void {
  const normalizedTarget = targetText.trim().toLocaleLowerCase();
  if (!normalizedTarget) return () => undefined;

  let disposed = false;
  let completed = false;
  let clearHighlightTimer: number | undefined;
  let giveUpTimer: number | undefined;
  let frameId: number | undefined;
  let highlighted: HTMLElement | null = null;
  let observer: { observe: (target: Node, options: MutationObserverInit) => void; disconnect: () => void } | null = null;

  const stopObserving = () => {
    if (observer) {
      observer.disconnect();
      observer = null;
    }
    if (giveUpTimer !== undefined) {
      clearTimer(giveUpTimer);
      giveUpTimer = undefined;
    }
  };

  const tryLocateAndHighlight = (): boolean => {
    if (disposed || completed) return true;
    const panel = getElementById(panelId);
    if (!panel) return false;
    const matched = findMatchingElement(panel, PRIMARY_SELECTOR, normalizedTarget)
      ?? findMatchingElement(panel, "span", normalizedTarget);
    if (!matched) return false;

    completed = true;
    stopObserving();

    const container = matched.closest<HTMLElement>(CONTAINER_SELECTOR) ?? matched;
    container.scrollIntoView({
      behavior: reducedMotion ? "auto" : "smooth",
      block: "center",
    });
    container.classList.remove(HIGHLIGHT_CLASS);
    void container.offsetWidth;
    container.classList.add(HIGHLIGHT_CLASS);
    highlighted = container;
    clearHighlightTimer = setTimer(() => {
      container.classList.remove(HIGHLIGHT_CLASS);
    }, highlightDurationMs);
    return true;
  };

  frameId = requestFrame(() => {
    frameId = undefined;
    if (tryLocateAndHighlight()) return;
    if (disposed || !observeRoot) return;
    observer = createObserver(() => {
      void tryLocateAndHighlight();
    });
    observer.observe(observeRoot, { childList: true, subtree: true });
    giveUpTimer = setTimer(() => {
      giveUpTimer = undefined;
      stopObserving();
    }, timeoutMs);
  });

  return () => {
    disposed = true;
    if (frameId !== undefined) cancelFrame(frameId);
    stopObserving();
    if (clearHighlightTimer !== undefined) clearTimer(clearHighlightTimer);
    highlighted?.classList.remove(HIGHLIGHT_CLASS);
  };
}
