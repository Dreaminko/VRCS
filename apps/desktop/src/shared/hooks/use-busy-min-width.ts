import { useCallback, useEffect, useRef, useState } from "react";

/**
 * Captures a button's resting pixel width before entering a busy/loading state
 * so swapping its label or icon to a spinner does not shrink the button and shift neighbors.
 */
export function useBusyMinWidth<T extends HTMLElement = HTMLButtonElement>(busy: boolean) {
  const elementRef = useRef<T | null>(null);
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const idleWidthRef = useRef<number>(0);
  const [lockedWidth, setLockedWidth] = useState<number | undefined>(undefined);

  const ref = useCallback((node: T | null) => {
    elementRef.current = node;
    if (node && !busyRef.current && node.offsetWidth > 0) {
      idleWidthRef.current = node.offsetWidth;
    }
  }, []);

  useEffect(() => {
    const node = elementRef.current;
    if (!busy) {
      if (node && node.offsetWidth > 0) {
        idleWidthRef.current = node.offsetWidth;
      }
      setLockedWidth(undefined);
      return;
    }
    if (idleWidthRef.current > 0) {
      setLockedWidth(idleWidthRef.current);
    } else if (node && node.offsetWidth > 0) {
      setLockedWidth(node.offsetWidth);
    }
  }, [busy]);

  const effectiveWidth = busy ? (lockedWidth ?? (idleWidthRef.current > 0 ? idleWidthRef.current : undefined)) : undefined;

  return {
    ref,
    minWidthStyle: effectiveWidth ? { minWidth: `${effectiveWidth}px` } : undefined,
  };
}
