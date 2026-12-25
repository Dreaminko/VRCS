import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { prefersReducedMotion } from "../shared/app-motion";

const BODY_HEIGHT_DURATION_MS = 190;
const BODY_HEIGHT_EASING = "cubic-bezier(0.22, 1, 0.36, 1)";
const MIN_HEIGHT_DELTA_PX = 2;

function measureHeight(element: HTMLElement): number | null {
  if (!element.isConnected) return null;
  const height = Number.parseFloat(window.getComputedStyle(element).height);
  return Number.isFinite(height) ? height : null;
}

/** Smoothly animates `.global-search-body` height changes across search content updates. */
export function useGlobalSearchBodyMotion(
  bodyRef: RefObject<HTMLDivElement | null>,
  enabled: boolean,
  contentSignature: string,
) {
  const prevHeightRef = useRef<number | null>(null);
  const lastSignatureRef = useRef<string | null>(null);
  const heightAnimRef = useRef<Animation | null>(null);

  useEffect(() => {
    const body = bodyRef.current;
    if (!enabled || !body || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (!heightAnimRef.current) {
        const nextHeight = measureHeight(body);
        if (nextHeight !== null) prevHeightRef.current = nextHeight;
      }
    });
    observer.observe(body);
    return () => observer.disconnect();
  }, [bodyRef, enabled]);

  useLayoutEffect(() => {
    const body = bodyRef.current;
    if (!enabled || !body) {
      heightAnimRef.current?.cancel();
      heightAnimRef.current = null;
      prevHeightRef.current = null;
      lastSignatureRef.current = null;
      return;
    }

    const signatureChanged = lastSignatureRef.current !== null
      && lastSignatureRef.current !== contentSignature;
    lastSignatureRef.current = contentSignature;
    if (!signatureChanged) {
      // Let ResizeObserver record the initial baseline height after paint instead of forcing
      // synchronous layout during the popover's opening frame.
      return;
    }

    const activeHeight = heightAnimRef.current ? measureHeight(body) : null;
    if (heightAnimRef.current) {
      heightAnimRef.current.cancel();
      heightAnimRef.current = null;
    }

    const nextHeight = measureHeight(body);
    const prevHeight = activeHeight ?? prevHeightRef.current;

    if (
      !prefersReducedMotion()
      && prevHeight !== null
      && nextHeight !== null
      && Math.abs(nextHeight - prevHeight) >= MIN_HEIGHT_DELTA_PX
      && typeof body.animate === "function"
    ) {
      const animation = body.animate(
        [{ height: `${prevHeight}px` }, { height: `${nextHeight}px` }],
        { duration: BODY_HEIGHT_DURATION_MS, easing: BODY_HEIGHT_EASING },
      );
      heightAnimRef.current = animation;
      const finish = () => {
        if (heightAnimRef.current === animation) {
          heightAnimRef.current = null;
        }
      };
      animation.onfinish = finish;
      animation.oncancel = finish;
    }

    if (nextHeight !== null) {
      prevHeightRef.current = nextHeight;
    }
  }, [bodyRef, contentSignature, enabled]);

  useEffect(() => () => {
    heightAnimRef.current?.cancel();
    heightAnimRef.current = null;
  }, []);
}
