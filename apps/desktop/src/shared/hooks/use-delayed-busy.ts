import { useEffect, useRef, useState } from "react";

export const DEFAULT_BUSY_DELAY_MS = 220;
export const DEFAULT_BUSY_MIN_VISIBLE_MS = 450;

export interface DelayedBusyOptions {
  delayMs?: number;
  minVisibleMs?: number;
}

/**
 * Prevents sub-threshold fast operations (< 220ms) from flashing a 1-frame spinner,
 * while guaranteeing a minimum visible duration (>= 450ms) once a loader is revealed.
 */
export function useDelayedBusy(
  busy: boolean,
  options?: DelayedBusyOptions,
): boolean {
  const delayMs = options?.delayMs ?? DEFAULT_BUSY_DELAY_MS;
  const minVisibleMs = options?.minVisibleMs ?? DEFAULT_BUSY_MIN_VISIBLE_MS;
  const [visible, setVisible] = useState(false);
  const shownAtRef = useRef<number | null>(null);

  useEffect(() => {
    if (busy) {
      if (visible) return;
      if (delayMs <= 0) {
        shownAtRef.current = Date.now();
        setVisible(true);
        return;
      }
      const timer = globalThis.setTimeout(() => {
        shownAtRef.current = Date.now();
        setVisible(true);
      }, delayMs);
      return () => globalThis.clearTimeout(timer);
    }

    if (!visible) {
      shownAtRef.current = null;
      return;
    }

    const elapsed = shownAtRef.current === null ? minVisibleMs : Date.now() - shownAtRef.current;
    const remaining = Math.max(0, minVisibleMs - elapsed);
    if (remaining <= 0) {
      shownAtRef.current = null;
      setVisible(false);
      return;
    }

    const timer = globalThis.setTimeout(() => {
      shownAtRef.current = null;
      setVisible(false);
    }, remaining);
    return () => globalThis.clearTimeout(timer);
  }, [busy, delayMs, minVisibleMs, visible]);

  return visible;
}
