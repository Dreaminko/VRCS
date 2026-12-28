import { useEffect, useRef, useState } from "react";

import { prefersReducedMotion } from "../app-motion";

const BASE_CHARS_PER_MS = 0.14; // ~140 chars/s baseline
const CATCHUP_WINDOW_MS = 230;  // keep ~0.23s behind large bursts
const FLUSH_WINDOW_MS = 160;    // finish remainder within ~160ms on stream end

function clampToCodePointBoundary(text: string, index: number): number {
  if (index <= 0) return 0;
  if (index >= text.length) return text.length;
  const prev = text.charCodeAt(index - 1);
  if (prev >= 0xd800 && prev <= 0xdbff) {
    return Math.min(text.length, index + 1);
  }
  return index;
}

/**
 * Smooths bursty LLM token chunks via an adaptive `requestAnimationFrame` character
 * buffer (~0.23s cushion while streaming, fast <=160ms flush on completion).
 * For generative AI replies only — never use on latency-critical live ASR captions.
 */
export function useSmoothStreamText(rawText: string, active: boolean): string {
  const [displayed, setDisplayed] = useState(rawText);
  const displayedRef = useRef(rawText);
  const carryCharsRef = useRef(0);

  useEffect(() => {
    if (
      !rawText
      || prefersReducedMotion()
      || typeof window === "undefined"
      || typeof window.requestAnimationFrame !== "function"
    ) {
      carryCharsRef.current = 0;
      displayedRef.current = rawText;
      setDisplayed(rawText);
      return;
    }

    // If a brand-new reply replaced the buffer (not a prefix continuation), snap or restart cleanly.
    if (!rawText.startsWith(displayedRef.current)) {
      carryCharsRef.current = 0;
      const startText = active ? "" : rawText;
      displayedRef.current = startText;
      setDisplayed(startText);
      if (!active) return;
    }

    if (displayedRef.current.length >= rawText.length) {
      return;
    }

    let rafId: number | null = null;
    let lastTime = performance.now();

    const step = (now: number) => {
      rafId = null;
      const current = displayedRef.current;
      const backlog = rawText.length - current.length;
      if (backlog <= 0) {
        carryCharsRef.current = 0;
        return;
      }

      const dt = Math.min(64, Math.max(4, now - lastTime));
      lastTime = now;

      const ratePerMs = active
        ? Math.max(BASE_CHARS_PER_MS, backlog / CATCHUP_WINDOW_MS)
        : Math.max(0.45, backlog / FLUSH_WINDOW_MS);

      const totalAdvance = carryCharsRef.current + dt * ratePerMs;
      const wholeChars = Math.floor(totalAdvance);
      carryCharsRef.current = totalAdvance - wholeChars;

      if (wholeChars > 0) {
        const nextLen = clampToCodePointBoundary(
          rawText,
          Math.min(rawText.length, current.length + wholeChars),
        );
        const nextSlice = rawText.slice(0, nextLen);
        displayedRef.current = nextSlice;
        setDisplayed(nextSlice);
      }

      if (displayedRef.current.length < rawText.length) {
        rafId = window.requestAnimationFrame(step);
      }
    };

    rafId = window.requestAnimationFrame(step);
    return () => {
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
      }
    };
  }, [active, rawText]);

  return displayed;
}
