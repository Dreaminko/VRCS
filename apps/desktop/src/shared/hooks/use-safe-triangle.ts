import { useCallback, useEffect, useRef } from "react";

import { isPointInSubmenuSafeTriangle, type Point2D } from "../lib/safe-triangle";

const MAX_HISTORY_POINTS = 4;

export function useSafeTriangleSubmenu({
  onClose,
  graceMs = 300,
  maxRestMs = 900,
}: {
  onClose: () => void;
  graceMs?: number;
  maxRestMs?: number;
}) {
  const historyRef = useRef<Point2D[]>([]);
  const graceTimerRef = useRef<ReturnType<typeof globalThis.setTimeout> | null>(null);
  const restTimerRef = useRef<ReturnType<typeof globalThis.setTimeout> | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  const cancelPendingClose = useCallback(() => {
    if (graceTimerRef.current !== null) {
      globalThis.clearTimeout(graceTimerRef.current);
      graceTimerRef.current = null;
    }
    if (restTimerRef.current !== null) {
      globalThis.clearTimeout(restTimerRef.current);
      restTimerRef.current = null;
    }
  }, []);

  useEffect(() => cancelPendingClose, [cancelPendingClose]);

  const recordPointer = useCallback((clientX: number, clientY: number) => {
    const history = historyRef.current;
    const last = history[history.length - 1];
    if (last && Math.hypot(clientX - last.x, clientY - last.y) < 3) {
      return;
    }
    history.push({ x: clientX, y: clientY });
    if (history.length > MAX_HISTORY_POINTS) {
      history.shift();
    }
  }, []);

  const handleSiblingPointerEnter = useCallback((
    clientX: number,
    clientY: number,
    submenuElement: HTMLElement | null,
    flipLeft = false,
  ) => {
    if (!submenuElement) {
      cancelPendingClose();
      onCloseRef.current();
      return;
    }

    const history = historyRef.current;
    const apex = history[0] ?? history[history.length - 1];
    const rect = submenuElement.getBoundingClientRect();
    const inCorridor = Boolean(
      apex && isPointInSubmenuSafeTriangle({
        point: { x: clientX, y: clientY },
        apex,
        submenuRect: rect,
        flipLeft,
      }),
    );

    if (!inCorridor) {
      cancelPendingClose();
      onCloseRef.current();
      return;
    }

    if (graceTimerRef.current !== null) {
      globalThis.clearTimeout(graceTimerRef.current);
    }
    graceTimerRef.current = globalThis.setTimeout(() => {
      graceTimerRef.current = null;
      cancelPendingClose();
      onCloseRef.current();
    }, graceMs);

    if (restTimerRef.current === null) {
      restTimerRef.current = globalThis.setTimeout(() => {
        restTimerRef.current = null;
        cancelPendingClose();
        onCloseRef.current();
      }, maxRestMs);
    }
  }, [cancelPendingClose, graceMs, maxRestMs]);

  return {
    recordPointer,
    cancelPendingClose,
    handleSiblingPointerEnter,
  };
}
