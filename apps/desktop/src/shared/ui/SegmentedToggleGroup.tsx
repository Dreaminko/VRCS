import { useEffect, useLayoutEffect, useRef, type HTMLAttributes } from "react";

import {
  createSegmentedToggleSliderState,
  syncSegmentedToggleSlider,
  type SegmentedToggleSliderState,
} from "./segmented-toggle-slider";

export interface SegmentedToggleGroupProps extends HTMLAttributes<HTMLDivElement> {
  /** Base class variant: `"theme"` (`.theme-toggle-group`) or `"time-format"` (`.time-format-toggle-group`). */
  variant?: "theme" | "time-format";
}

/**
 * Local segmented toggle container that measures its active button via a
 * container ref, `useLayoutEffect`, a group-scoped `ResizeObserver`, and
 * `document.fonts.ready` re-measurement.
 */
export function SegmentedToggleGroup({
  variant = "theme",
  role = "group",
  className,
  children,
  ...props
}: SegmentedToggleGroupProps) {
  const groupRef = useRef<HTMLDivElement | null>(null);
  const sliderStateRef = useRef<SegmentedToggleSliderState | null>(null);

  if (sliderStateRef.current === null) {
    sliderStateRef.current = createSegmentedToggleSliderState();
  }

  useLayoutEffect(() => {
    const group = groupRef.current;
    const state = sliderStateRef.current;
    if (!group || !state) return;
    syncSegmentedToggleSlider(group, state, true);
  });

  useEffect(() => {
    const group = groupRef.current;
    const state = sliderStateRef.current;
    if (!group || !state) return;

    const resizeObserver =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            syncSegmentedToggleSlider(group, state, false);
          })
        : null;
    resizeObserver?.observe(group);

    let cancelled = false;
    void document.fonts?.ready.then(() => {
      if (!cancelled && group.isConnected) {
        syncSegmentedToggleSlider(group, state, false);
      }
    });

    return () => {
      cancelled = true;
      resizeObserver?.disconnect();
    };
  }, []);

  const baseClass = variant === "time-format" ? "time-format-toggle-group" : "theme-toggle-group";
  const tokens = className ? className.trim().split(/\s+/) : [];
  const resolvedClassName =
    tokens.includes("theme-toggle-group") || tokens.includes("time-format-toggle-group")
      ? className
      : [baseClass, className].filter(Boolean).join(" ");

  return (
    <div ref={groupRef} role={role} className={resolvedClassName} {...props}>
      {children}
    </div>
  );
}
