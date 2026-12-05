import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent, RefObject } from "react";

import { prefersReducedMotion } from "../../app/app-motion";

const HOLD_ACTIVATION_DELAY_MS = 140;
const HOLD_DURATION_MS = 620;
const RETRACT_DURATION_MS = 220;
const COMPLETE_FADE_MS = 260;
const MOVE_CANCEL_PX = 6;

const OTHER_BUBBLE_RADII: readonly [number, number, number, number] = [5, 20, 20, 20];
const SELF_BUBBLE_RADII: readonly [number, number, number, number] = [20, 5, 20, 20];

export type BubbleLongPressRing = {
  width: number;
  height: number;
  path: string;
  phase: "holding" | "retracting" | "complete";
};

export function roundedBubblePath(
  width: number,
  height: number,
  radii: readonly [number, number, number, number],
): string {
  const w = Math.max(4, width);
  const h = Math.max(4, height);
  const maxR = Math.max(0, Math.min((w - 2) / 2, (h - 2) / 2));
  const [tl, tr, br, bl] = radii.map((r) => Math.max(0, Math.min(r, maxR))) as [
    number,
    number,
    number,
    number,
  ];
  const left = 1;
  const top = 1;
  const right = w - 1;
  const bottom = h - 1;

  return [
    `M ${left + tl} ${top}`,
    `L ${right - tr} ${top}`,
    `A ${tr} ${tr} 0 0 1 ${right} ${top + tr}`,
    `L ${right} ${bottom - br}`,
    `A ${br} ${br} 0 0 1 ${right - br} ${bottom}`,
    `L ${left + bl} ${bottom}`,
    `A ${bl} ${bl} 0 0 1 ${left} ${bottom - bl}`,
    `L ${left} ${top + tl}`,
    ...(tl > 0 ? [`A ${tl} ${tl} 0 0 1 ${left + tl} ${top}`] : []),
  ].join(" ");
}

export function useBubbleLongPress({
  enabled,
  bubbleRef,
  mine,
  onTrigger,
}: {
  enabled: boolean;
  bubbleRef: RefObject<HTMLElement | null>;
  mine: boolean;
  onTrigger: () => void;
}) {
  const [ring, setRing] = useState<BubbleLongPressRing | null>(null);
  const pathRef = useRef<SVGPathElement | null>(null);
  const onTriggerRef = useRef(onTrigger);
  onTriggerRef.current = onTrigger;

  const pointerIdRef = useRef<number | null>(null);
  const startPointRef = useRef<{ x: number; y: number } | null>(null);
  const activationTimerRef = useRef<number | null>(null);
  const cleanupTimerRef = useRef<number | null>(null);
  const frameRef = useRef<number | null>(null);
  const progressRef = useRef(0);
  const phaseRef = useRef<"idle" | "pending" | "holding" | "retracting" | "complete">("idle");
  const listenersCleanupRef = useRef<(() => void) | null>(null);
  const bounceAnimationRef = useRef<Animation | null>(null);
  const suppressClickUntilRef = useRef(0);

  const clearTimersAndFrame = useCallback(() => {
    if (activationTimerRef.current !== null) {
      window.clearTimeout(activationTimerRef.current);
      activationTimerRef.current = null;
    }
    if (cleanupTimerRef.current !== null) {
      window.clearTimeout(cleanupTimerRef.current);
      cleanupTimerRef.current = null;
    }
    if (frameRef.current !== null) {
      window.cancelAnimationFrame(frameRef.current);
      frameRef.current = null;
    }
  }, []);

  const detachListeners = useCallback(() => {
    listenersCleanupRef.current?.();
    listenersCleanupRef.current = null;
  }, []);

  const resetAll = useCallback(() => {
    clearTimersAndFrame();
    detachListeners();
    pointerIdRef.current = null;
    startPointRef.current = null;
    progressRef.current = 0;
    phaseRef.current = "idle";
    setRing(null);
  }, [clearTimersAndFrame, detachListeners]);

  const startRetract = useCallback(() => {
    clearTimersAndFrame();
    detachListeners();
    pointerIdRef.current = null;
    startPointRef.current = null;

    const currentProgress = progressRef.current;
    if (phaseRef.current !== "holding" || currentProgress <= 0 || prefersReducedMotion()) {
      progressRef.current = 0;
      phaseRef.current = "idle";
      setRing(null);
      return;
    }

    phaseRef.current = "retracting";
    setRing((current) => (current ? { ...current, phase: "retracting" } : null));

    const startOffset = 1 - currentProgress;
    const duration = Math.max(120, Math.round(currentProgress * RETRACT_DURATION_MS));
    const startedAt = performance.now();

    const tick = (now: number) => {
      if (phaseRef.current !== "retracting") return;
      const t = Math.min(1, (now - startedAt) / duration);
      const eased = 1 - (1 - t) ** 3;
      const offset = startOffset + (1 - startOffset) * eased;
      progressRef.current = Math.max(0, 1 - offset);
      if (pathRef.current) {
        pathRef.current.style.strokeDashoffset = String(offset);
        pathRef.current.style.opacity = String(Math.min(1, progressRef.current / 0.04));
      }
      if (t >= 1) {
        frameRef.current = null;
        progressRef.current = 0;
        phaseRef.current = "idle";
        setRing(null);
        return;
      }
      frameRef.current = window.requestAnimationFrame(tick);
    };

    frameRef.current = window.requestAnimationFrame(tick);
  }, [clearTimersAndFrame, detachListeners]);

  const completeHold = useCallback(() => {
    clearTimersAndFrame();
    detachListeners();
    pointerIdRef.current = null;
    startPointRef.current = null;
    progressRef.current = 1;
    phaseRef.current = "complete";

    if (pathRef.current) {
      pathRef.current.style.strokeDashoffset = "0";
      pathRef.current.style.opacity = "1";
    }
    setRing((current) => (current ? { ...current, phase: "complete" } : null));
    suppressClickUntilRef.current = performance.now() + 400;

    if (!window.getSelection()?.toString().trim()) {
      window.getSelection()?.removeAllRanges();
    }

    const bubble = bubbleRef.current;
    if (bubble && !prefersReducedMotion() && typeof bubble.animate === "function") {
      bounceAnimationRef.current?.cancel();
      const bounce = bubble.animate(
        [
          { transform: "scale(1)", offset: 0, easing: "cubic-bezier(0.22, 1, 0.36, 1)" },
          { transform: "scale(1.028)", offset: 0.38, easing: "cubic-bezier(0.45, 0, 0.55, 1)" },
          { transform: "scale(0.995)", offset: 0.72, easing: "cubic-bezier(0.33, 1, 0.68, 1)" },
          { transform: "scale(1)", offset: 1 },
        ],
        { duration: 480 },
      );
      bounceAnimationRef.current = bounce;
      bounce.onfinish = () => {
        if (bounceAnimationRef.current === bounce) {
          bounceAnimationRef.current = null;
        }
      };
    }

    onTriggerRef.current();

    cleanupTimerRef.current = window.setTimeout(() => {
      cleanupTimerRef.current = null;
      if (phaseRef.current === "complete") {
        progressRef.current = 0;
        phaseRef.current = "idle";
        setRing(null);
      }
    }, COMPLETE_FADE_MS);
  }, [bubbleRef, clearTimersAndFrame, detachListeners]);

  const beginHolding = useCallback(() => {
    if (phaseRef.current !== "pending") return;
    const bubble = bubbleRef.current;
    if (!bubble) {
      resetAll();
      return;
    }

    if (window.getSelection()?.toString().trim()) {
      resetAll();
      return;
    }

    const rect = bubble.getBoundingClientRect();
    if (rect.width < 8 || rect.height < 8) {
      resetAll();
      return;
    }

    const radii = mine ? SELF_BUBBLE_RADII : OTHER_BUBBLE_RADII;
    const width = Math.round(rect.width * 10) / 10;
    const height = Math.round(rect.height * 10) / 10;
    const path = roundedBubblePath(width, height, radii);

    progressRef.current = 0;
    phaseRef.current = "holding";
    setRing({ width, height, path, phase: "holding" });

    let startedAt: number | null = null;
    const tick = (now: number) => {
      if (phaseRef.current !== "holding") return;
      if (window.getSelection()?.toString().trim()) {
        startRetract();
        return;
      }
      const pathEl = pathRef.current;
      if (!pathEl) {
        frameRef.current = window.requestAnimationFrame(tick);
        return;
      }
      if (startedAt === null) {
        startedAt = now;
      }
      const raw = Math.min(1, (now - startedAt) / HOLD_DURATION_MS);
      const eased = raw * raw * (3 - 2 * raw);
      progressRef.current = raw >= 1 ? 1 : eased;
      pathEl.style.strokeDashoffset = String(1 - progressRef.current);
      pathEl.style.opacity = String(Math.min(1, progressRef.current / 0.04));
      if (raw >= 1) {
        completeHold();
        return;
      }
      frameRef.current = window.requestAnimationFrame(tick);
    };

    frameRef.current = window.requestAnimationFrame(tick);
  }, [bubbleRef, completeHold, mine, resetAll, startRetract]);

  const onPointerDown = useCallback((event: ReactPointerEvent<HTMLElement>) => {
    if (!enabled) return;
    if (event.pointerType === "mouse" && event.button !== 0) return;

    resetAll();
    pointerIdRef.current = event.pointerId;
    startPointRef.current = { x: event.clientX, y: event.clientY };
    phaseRef.current = "pending";

    const onPointerMove = (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== pointerIdRef.current || !startPointRef.current) return;
      if (
        Math.hypot(moveEvent.clientX - startPointRef.current.x, moveEvent.clientY - startPointRef.current.y)
        > MOVE_CANCEL_PX
      ) {
        startRetract();
      }
    };
    const onPointerEnd = (endEvent: PointerEvent) => {
      if (endEvent.pointerId !== pointerIdRef.current) return;
      startRetract();
    };
    const onScrollOrBlur = () => startRetract();

    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("pointerup", onPointerEnd);
    window.addEventListener("pointercancel", onPointerEnd);
    window.addEventListener("scroll", onScrollOrBlur, { capture: true, passive: true });
    window.addEventListener("blur", onScrollOrBlur);

    listenersCleanupRef.current = () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerEnd);
      window.removeEventListener("pointercancel", onPointerEnd);
      window.removeEventListener("scroll", onScrollOrBlur, true);
      window.removeEventListener("blur", onScrollOrBlur);
    };

    activationTimerRef.current = window.setTimeout(() => {
      activationTimerRef.current = null;
      beginHolding();
    }, HOLD_ACTIVATION_DELAY_MS);
  }, [beginHolding, enabled, resetAll, startRetract]);

  const cancel = useCallback(() => {
    if (phaseRef.current === "holding") {
      startRetract();
      return;
    }
    if (phaseRef.current === "pending") {
      resetAll();
    }
  }, [resetAll, startRetract]);

  const consumeSuppressedClick = useCallback(() => {
    if (performance.now() <= suppressClickUntilRef.current) {
      suppressClickUntilRef.current = 0;
      return true;
    }
    return false;
  }, []);

  useEffect(() => {
    if (!enabled) resetAll();
  }, [enabled, resetAll]);

  useEffect(() => () => {
    clearTimersAndFrame();
    detachListeners();
    bounceAnimationRef.current?.cancel();
  }, [clearTimersAndFrame, detachListeners]);

  return {
    ring,
    pathRef,
    onPointerDown,
    cancel,
    consumeSuppressedClick,
  };
}
