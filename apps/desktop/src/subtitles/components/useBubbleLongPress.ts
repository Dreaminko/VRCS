import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";

const HOLD_DURATION_MS = 550;
const MOVE_CANCEL_PX = 6;

function hasTextSelection(): boolean {
  return Boolean(window.getSelection()?.toString().trim());
}

export function useBubbleLongPress({
  enabled,
  onTrigger,
}: {
  enabled: boolean;
  onTrigger: () => void;
}) {
  const [holding, setHolding] = useState(false);
  const onTriggerRef = useRef(onTrigger);
  onTriggerRef.current = onTrigger;

  const timerRef = useRef<number | null>(null);
  const pointerIdRef = useRef<number | null>(null);
  const startPointRef = useRef<{ x: number; y: number } | null>(null);
  const listenersCleanupRef = useRef<(() => void) | null>(null);
  const suppressClickUntilRef = useRef(0);

  const cancel = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    listenersCleanupRef.current?.();
    listenersCleanupRef.current = null;
    pointerIdRef.current = null;
    startPointRef.current = null;
    setHolding(false);
  }, []);

  const onPointerDown = useCallback((event: ReactPointerEvent<HTMLElement>) => {
    if (!enabled || !event.isPrimary) return;
    if (event.pointerType === "mouse" && event.button !== 0) return;
    if (hasTextSelection()) return;

    cancel();

    const targetElement = event.currentTarget;
    pointerIdRef.current = event.pointerId;
    startPointRef.current = { x: event.clientX, y: event.clientY };
    setHolding(true);

    const onPointerMove = (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== pointerIdRef.current || !startPointRef.current) return;
      if (
        Math.hypot(moveEvent.clientX - startPointRef.current.x, moveEvent.clientY - startPointRef.current.y)
        > MOVE_CANCEL_PX
      ) {
        cancel();
      }
    };

    const onPointerEnd = (endEvent: PointerEvent) => {
      if (endEvent.pointerId !== pointerIdRef.current) return;
      cancel();
    };

    const onScroll = (scrollEvent: Event) => {
      const target = scrollEvent.target;
      if (target instanceof Element && !target.contains(targetElement)) return;
      cancel();
    };

    const onBlur = () => cancel();

    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("pointerup", onPointerEnd);
    window.addEventListener("pointercancel", onPointerEnd);
    window.addEventListener("scroll", onScroll, { capture: true, passive: true });
    window.addEventListener("blur", onBlur);

    listenersCleanupRef.current = () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerEnd);
      window.removeEventListener("pointercancel", onPointerEnd);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("blur", onBlur);
    };

    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      if (hasTextSelection()) {
        cancel();
        return;
      }
      cancel();
      suppressClickUntilRef.current = performance.now() + 400;
      onTriggerRef.current();
    }, HOLD_DURATION_MS);
  }, [cancel, enabled]);

  const consumeSuppressedClick = useCallback(() => {
    if (performance.now() <= suppressClickUntilRef.current) {
      suppressClickUntilRef.current = 0;
      return true;
    }
    return false;
  }, []);

  useEffect(() => {
    if (!enabled) cancel();
  }, [cancel, enabled]);

  useEffect(() => cancel, [cancel]);

  return {
    holding,
    onPointerDown,
    cancel,
    consumeSuppressedClick,
  };
}
