import { useEffect, useRef, useState } from "react";
import { prefersReducedMotion } from "../../app/app-motion";

export interface AnimatedPresence<T> {
  mounted: boolean;
  closing: boolean;
  value: T | null;
}

export function useAnimatedPresence<T>(
  value: T | null | undefined | false,
  durationMs: number,
): AnimatedPresence<T> {
  const active = Boolean(value);
  const [retained, setRetained] = useState<T | null>(() => (active ? (value as T) : null));
  const lastActiveRef = useRef<T | null>(active ? (value as T) : null);
  const timerRef = useRef<number | null>(null);

  if (active) {
    lastActiveRef.current = value as T;
  }

  useEffect(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    if (active) {
      setRetained(value as T);
      return;
    }
    if (lastActiveRef.current === null || durationMs <= 0 || prefersReducedMotion()) {
      lastActiveRef.current = null;
      setRetained(null);
      return;
    }
    setRetained(lastActiveRef.current);
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      lastActiveRef.current = null;
      setRetained(null);
    }, durationMs);
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [active, durationMs, value]);

  if (active) {
    return { mounted: true, closing: false, value: value as T };
  }

  const allowExit = durationMs > 0 && !prefersReducedMotion();
  const current = allowExit ? (retained ?? lastActiveRef.current) : null;
  return {
    mounted: current !== null,
    closing: current !== null,
    value: current,
  };
}
