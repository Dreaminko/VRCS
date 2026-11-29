import { isTauri } from "@tauri-apps/api/core";

export interface ScreenPoint {
  x: number;
  y: number;
}

const DRAG_REGION_SELECTOR = "[data-tauri-drag-region]";
const INTERACTIVE_SELECTOR = [
  "button",
  "a",
  "input",
  "select",
  "textarea",
  "summary",
  "[role='button']",
  "[role='link']",
  "[contenteditable='true']",
].join(", ");

export const TOUCH_DRAG_THRESHOLD_PX = 3;

export function shouldUseTouchWindowDrag(
  pointerType: string,
  isPrimary: boolean,
  button: number,
): boolean {
  return isPrimary && pointerType !== "mouse" && button <= 0;
}

export function findDragRegionElement(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null;
  const region = target.closest(DRAG_REGION_SELECTOR);
  if (!(region instanceof HTMLElement)) return null;
  const interactive = target.closest(INTERACTIVE_SELECTOR);
  if (interactive && region.contains(interactive)) return null;
  return region;
}

export function exceedsTouchDragThreshold(
  start: ScreenPoint,
  current: ScreenPoint,
  threshold = TOUCH_DRAG_THRESHOLD_PX,
): boolean {
  return Math.hypot(current.x - start.x, current.y - start.y) >= threshold;
}

export function computeDraggedWindowPosition(
  origin: ScreenPoint,
  startCursor: ScreenPoint,
  currentCursor: ScreenPoint,
): ScreenPoint {
  return {
    x: Math.round(origin.x + (currentCursor.x - startCursor.x)),
    y: Math.round(origin.y + (currentCursor.y - startCursor.y)),
  };
}

export function computeClientDeltaWindowPosition(
  currentOrigin: ScreenPoint,
  anchorClient: ScreenPoint,
  currentClient: ScreenPoint,
  scaleFactor: number,
): ScreenPoint {
  const scale = Number.isFinite(scaleFactor) && scaleFactor > 0 ? scaleFactor : 1;
  return {
    x: Math.round(currentOrigin.x + (currentClient.x - anchorClient.x) * scale),
    y: Math.round(currentOrigin.y + (currentClient.y - anchorClient.y) * scale),
  };
}

interface TouchDragSession {
  pointerId: number;
  region: HTMLElement;
  anchorClient: ScreenPoint;
  latestClient: ScreenPoint;
  latestEventTime: number;
  ignoreFallbackBefore: number;
  origin: ScreenPoint | null;
  lastApplied: ScreenPoint | null;
  startCursor: ScreenPoint | null;
  cursorTracked: boolean;
  scaleFactor: number;
  wasMaximized: boolean;
  unmaximizing: boolean;
  moved: boolean;
  cancelled: boolean;
  inFlight: boolean;
  dirty: boolean;
  windowApi: Awaited<ReturnType<typeof loadWindowApi>> | null;
}

async function loadWindowApi() {
  const { cursorPosition, getCurrentWindow, PhysicalPosition } = await import("@tauri-apps/api/window");
  return { appWindow: getCurrentWindow(), cursorPosition, PhysicalPosition };
}

export function installTouchWindowDrag(): () => void {
  if (!isTauri() || typeof document === "undefined") {
    return () => undefined;
  }

  let activeSession: TouchDragSession | null = null;

  const endSession = (session: TouchDragSession | null) => {
    if (!session) return;
    session.cancelled = true;
    session.dirty = false;
    try {
      if (session.region.hasPointerCapture(session.pointerId)) {
        session.region.releasePointerCapture(session.pointerId);
      }
    } catch {
      // Ignore if pointer capture was already released by the browser.
    }
    if (activeSession === session) {
      activeSession = null;
    }
  };

  const pumpMove = (session: TouchDragSession) => {
    if (session.cancelled || session.inFlight || !session.dirty) return;
    if (!session.windowApi || !session.origin || !session.lastApplied || !session.startCursor) return;

    session.dirty = false;
    const { appWindow, cursorPosition, PhysicalPosition } = session.windowApi;

    if (session.wasMaximized) {
      if (session.unmaximizing) return;
      session.unmaximizing = true;
      session.inFlight = true;
      void appWindow
        .unmaximize()
        .then(async () => {
          if (session.cancelled) return;
          const [size, cursor] = await Promise.all([
            appWindow.outerSize(),
            cursorPosition().catch(() => null),
          ]);
          if (session.cancelled) return;
          const scale = session.scaleFactor;
          const nextOrigin = cursor
            ? {
                x: Math.round(cursor.x - size.width / 2),
                y: Math.round(cursor.y - Math.min(20 * scale, size.height / 2)),
              }
            : await appWindow.outerPosition().then((pos) => ({ x: pos.x, y: pos.y }));
          if (session.cancelled) return;
          session.wasMaximized = false;
          session.unmaximizing = false;
          session.origin = nextOrigin;
          session.lastApplied = nextOrigin;
          if (cursor) {
            session.startCursor = { x: cursor.x, y: cursor.y };
            session.cursorTracked = true;
          }
          await appWindow.setPosition(new PhysicalPosition(nextOrigin.x, nextOrigin.y));
          session.ignoreFallbackBefore = performance.now();
        })
        .catch(() => {
          session.wasMaximized = false;
          session.unmaximizing = false;
        })
        .finally(() => {
          session.inFlight = false;
          if (!session.cancelled && session.dirty) {
            pumpMove(session);
          }
        });
      return;
    }

    session.inFlight = true;
    const eventTime = session.latestEventTime;
    const clientSnapshot = { ...session.latestClient };

    void (async () => {
      const cursor = await cursorPosition().catch(() => null);
      if (session.cancelled || !session.origin || !session.lastApplied || !session.startCursor) return;

      let target: ScreenPoint | null = null;
      if (
        cursor
        && (
          session.cursorTracked
          || cursor.x !== session.startCursor.x
          || cursor.y !== session.startCursor.y
        )
      ) {
        session.cursorTracked = true;
        target = computeDraggedWindowPosition(
          session.origin,
          session.startCursor,
          { x: cursor.x, y: cursor.y },
        );
      } else if (eventTime > session.ignoreFallbackBefore) {
        target = computeClientDeltaWindowPosition(
          session.lastApplied,
          session.anchorClient,
          clientSnapshot,
          session.scaleFactor,
        );
      }

      if (!target) return;
      if (target.x === session.lastApplied.x && target.y === session.lastApplied.y) return;

      await appWindow.setPosition(new PhysicalPosition(target.x, target.y));
      if (session.cancelled) return;
      session.lastApplied = target;
      if (!session.cursorTracked) {
        session.ignoreFallbackBefore = performance.now();
      }
    })()
      .catch(() => undefined)
      .finally(() => {
        session.inFlight = false;
        if (!session.cancelled && session.dirty) {
          pumpMove(session);
        }
      });
  };

  const handlePointerDown = (event: PointerEvent) => {
    if (!shouldUseTouchWindowDrag(event.pointerType, event.isPrimary, event.button)) return;
    const region = findDragRegionElement(event.target);
    if (!region) return;

    endSession(activeSession);
    event.preventDefault();
    try {
      region.setPointerCapture(event.pointerId);
    } catch {
      // Continue tracking on window even if capture is rejected.
    }

    const anchor: ScreenPoint = { x: event.clientX, y: event.clientY };
    const session: TouchDragSession = {
      pointerId: event.pointerId,
      region,
      anchorClient: anchor,
      latestClient: { ...anchor },
      latestEventTime: event.timeStamp,
      ignoreFallbackBefore: 0,
      origin: null,
      lastApplied: null,
      startCursor: null,
      cursorTracked: false,
      scaleFactor: window.devicePixelRatio || 1,
      wasMaximized: false,
      unmaximizing: false,
      moved: false,
      cancelled: false,
      inFlight: false,
      dirty: false,
      windowApi: null,
    };
    activeSession = session;

    void loadWindowApi()
      .then(async (windowApi) => {
        if (session.cancelled) return;
        const [position, cursor, scaleFactor, maximized] = await Promise.all([
          windowApi.appWindow.outerPosition(),
          windowApi.cursorPosition(),
          windowApi.appWindow.scaleFactor(),
          windowApi.appWindow.isMaximized().catch(() => false),
        ]);
        if (session.cancelled) return;
        session.windowApi = windowApi;
        session.origin = { x: position.x, y: position.y };
        session.lastApplied = { x: position.x, y: position.y };
        session.startCursor = { x: cursor.x, y: cursor.y };
        session.scaleFactor = scaleFactor;
        session.wasMaximized = maximized;
        if (session.moved) {
          session.dirty = true;
          pumpMove(session);
        }
      })
      .catch(() => {
        endSession(session);
      });
  };

  const handlePointerMove = (event: PointerEvent) => {
    const session = activeSession;
    if (!session || event.pointerId !== session.pointerId) return;
    session.latestClient = { x: event.clientX, y: event.clientY };
    session.latestEventTime = event.timeStamp;
    if (!session.moved) {
      if (!exceedsTouchDragThreshold(session.anchorClient, session.latestClient)) return;
      session.moved = true;
    }
    session.dirty = true;
    pumpMove(session);
  };

  const handlePointerEnd = (event: PointerEvent) => {
    const session = activeSession;
    if (!session || event.pointerId !== session.pointerId) return;
    endSession(session);
  };

  const handleBlur = () => {
    endSession(activeSession);
  };

  document.addEventListener("pointerdown", handlePointerDown);
  window.addEventListener("pointermove", handlePointerMove);
  window.addEventListener("pointerup", handlePointerEnd);
  window.addEventListener("pointercancel", handlePointerEnd);
  window.addEventListener("blur", handleBlur);

  return () => {
    endSession(activeSession);
    document.removeEventListener("pointerdown", handlePointerDown);
    window.removeEventListener("pointermove", handlePointerMove);
    window.removeEventListener("pointerup", handlePointerEnd);
    window.removeEventListener("pointercancel", handlePointerEnd);
    window.removeEventListener("blur", handleBlur);
  };
}
