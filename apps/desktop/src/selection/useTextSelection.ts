import { useCallback, useEffect, useRef, useState } from "react";

import { extractSelectionPlainText, releaseSelectionRange } from "../shared/lib/selection-text";
import type { LookupOrigin, SelectionTarget } from "../shared/protocol/lookup";

export { releaseSelectionRange };

const SELECTION_BOUNDARY_PUNCTUATION = (
  /^[\s.,!?;:，。！？；：“”'"「」『』（）()]+|[\s.,!?;:，。！？；：“”'"「」『』（）()]+$/g
);

export function useTextSelection() {
  const [target, setTarget] = useState<SelectionTarget | null>(null);
  const activeRangeRef = useRef<Range | null>(null);

  const releaseActiveRange = useCallback(() => {
    releaseSelectionRange(activeRangeRef.current);
    activeRangeRef.current = null;
  }, []);

  useEffect(() => releaseActiveRange, [releaseActiveRange]);

  const captureSelection = useCallback((
    context: string,
    origin?: LookupOrigin,
  ): SelectionTarget | null => {
    const selection = window.getSelection();
    const selectedText = extractSelectionPlainText(selection)
      .replace(SELECTION_BOUNDARY_PUNCTUATION, "");
    if (!selection || !selectedText || selection.rangeCount === 0) return null;

    const range = selection.getRangeAt(0).cloneRange();
    const rect = range.getBoundingClientRect();
    if (!rect.width && !rect.height) return null;

    releaseActiveRange();
    activeRangeRef.current = range;

    const container = range.commonAncestorContainer;
    const anchorEl = container instanceof Element ? container : container.parentElement;
    const inScrollRegion = Boolean(anchorEl?.closest(".app-scroll-region"));

    const next = {
      selectedText,
      context,
      origin,
      inScrollRegion,
      range,
      anchor: {
        top: rect.top,
        bottom: rect.bottom,
        centerX: rect.left + rect.width / 2,
      },
    } satisfies SelectionTarget;
    setTarget(next);

    return next;
  }, [releaseActiveRange]);

  const clearSelection = useCallback(() => {
    releaseActiveRange();
    setTarget(null);
    window.getSelection()?.removeAllRanges();
  }, [releaseActiveRange]);

  return { target, captureSelection, clearSelection };
}
