import { useEffect, useRef } from "react";
import type { RefObject } from "react";

import { isImeComposingEvent } from "../lib/ime";

export function useDismissibleLayer(
  open: boolean,
  rootRef: RefObject<HTMLElement | null>,
  onClose: () => void,
  excludedRef?: RefObject<HTMLElement | null>,
) {
  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    if (!open) return;
    const closeOnOutside = (event: PointerEvent) => {
      const target = event.target as Node;
      if (
        rootRef.current
        && !rootRef.current.contains(target)
        && !excludedRef?.current?.contains(target)
      ) onCloseRef.current();
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (isImeComposingEvent(event)) return;
      if (event.key === "Escape") {
        event.preventDefault();
        onCloseRef.current();
      }
    };
    document.addEventListener("pointerdown", closeOnOutside);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("pointerdown", closeOnOutside);
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [excludedRef, open, rootRef]);
}
