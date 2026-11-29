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
  startPointer: ScreenPoint,
  currentPointer: ScreenPoint,
  scaleFactor: number,
): ScreenPoint {
  const scale = Number.isFinite(scaleFactor) && scaleFactor > 0 ? scaleFactor : 1;
  return {
    x: Math.round(origin.x + (currentPointer.x - startPointer.x) * scale),
    y: Math.round(origin.y + (currentPointer.y - startPointer.y) * scale),
  };
}

interface TouchDragSession {
  pointerId: number;
  region: HTMLElement;
  startPointer: ScreenPoint;
  latestPointer: ScreenPoint;
  origin: ScreenPoint | null;
  scaleFactor: number;
  wasMaximized: boolean;
  unmaximizing: boolean;
  moved: boolean;
  cancelled: boolean;
  rafId: number | null;
  inFlight: boolean;
  pendingPosition: ScreenPoint | null;
  appWindow: Awaited<ReturnType<typeof loadWindowApi>>["appWindow"] | null;
  PhysicalPosition: Awaited<ReturnType<typeof loadWindowApi>>["PhysicalPosition"] | null;
}

async function loadWindowApi() {
  const { getCurrentWindow, PhysicalPosition } = await import("@tauri-apps/api/window");
  return { appWindow: getCurrentWindow(), PhysicalPosition };
}

export function installTouchWindowDrag(): () => void {
  if (!isTauri() || typeof document === "undefined") {
    return () => undefined;
  }

  let activeSession: TouchDragSession | null = null;

  const endSession = (session: TouchDragSession | null) => {
    if (!session) return;
    session.cancelled = true;
    session.pendingPosition = null;
    if (session.rafId !== null) {
      window.cancelAnimationFrame(session.rafId);
      session.rafId = null;
    }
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

  const flushPosition = (session: TouchDragSession) => {
    if (session.cancelled || session.inFlight || !session.pendingPosition) return;
    if (!session.appWindow || !session.PhysicalPosition) return;

    const target = session.pendingPosition;
    session.pendingPosition = null;
    session.inFlight = true;
    void session.appWindow
      .setPosition(new session.PhysicalPosition(target.x, target.y))
      .catch(() => undefined)
      .finally(() => {
        session.inFlight = false;
        if (!session.cancelled && session.pendingPosition) {
          flushPosition(session);
        }
      });
  };

  const scheduleDragUpdate = (session: TouchDragSession) => {
    if (session.cancelled || !session.origin || !session.appWindow || !session.PhysicalPosition) return;
    if (!session.moved) {
      if (!exceedsTouchDragThreshold(session.startPointer, session.latestPointer)) return;
      session.moved = true;
    }
    if (session.wasMaximized) {
      if (session.unmaximizing) return;
      session.unmaximizing = true;
      void session.appWindow
        .unmaximize()
        .then(async () => {
          if (session.cancelled || !session.appWindow) return;
          const size = await session.appWindow.outerSize();
          if (session.cancelled) return;
          const scale = session.scaleFactor;
          session.wasMaximized = false;
          session.unmaximizing = false;
          session.startPointer = { ...session.latestPointer };
          session.origin = {
            x: Math.round(session.latestPointer.x * scale - size.width / 2),
            y: Math.round(session.latestPointer.y * scale - Math.min(20 * scale, size.height / 2)),
          };
          session.pendingPosition = { ...session.origin };
          flushPosition(session);
        })
        .catch(() => {
          session.wasMaximized = false;
          session.unmaximizing = false;
        });
      return;
    }

    session.pendingPosition = computeDraggedWindowPosition(
      session.origin,
      session.startPointer,
      session.latestPointer,
      session.scaleFactor,
    );
    if (session.rafId !== null) return;
    session.rafId = window.requestAnimationFrame(() => {
      session.rafId = null;
      flushPosition(session);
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

    const startPoint: ScreenPoint = { x: event.screenX, y: event.screenY };
    const session: TouchDragSession = {
      pointerId: event.pointerId,
      region,
      startPointer: startPoint,
      latestPointer: { ...startPoint },
      origin: null,
      scaleFactor: window.devicePixelRatio || 1,
      wasMaximized: false,
      unmaximizing: false,
      moved: false,
      cancelled: false,
      rafId: null,
      inFlight: false,
      pendingPosition: null,
      appWindow: null,
      PhysicalPosition: null,
    };
    activeSession = session;

    void loadWindowApi()
      .then(async ({ appWindow, PhysicalPosition }) => {
        if (session.cancelled) return;
        const [position, scaleFactor, maximized] = await Promise.all([
          appWindow.outerPosition(),
          appWindow.scaleFactor(),
          appWindow.isMaximized().catch(() => false),
        ]);
        if (session.cancelled) return;
        session.appWindow = appWindow;
        session.PhysicalPosition = PhysicalPosition;
        session.origin = { x: position.x, y: position.y };
        session.scaleFactor = scaleFactor;
        session.wasMaximized = maximized;
        scheduleDragUpdate(session);
      })
      .catch(() => {
        endSession(session);
      });
  };

  const handlePointerMove = (event: PointerEvent) => {
    const session = activeSession;
    if (!session || event.pointerId !== session.pointerId) return;
    session.latestPointer = { x: event.screenX, y: event.screenY };
    scheduleDragUpdate(session);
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
