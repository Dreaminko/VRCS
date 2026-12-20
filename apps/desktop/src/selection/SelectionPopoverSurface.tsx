import { useEffect, useRef, useState } from "react";
import type { CSSProperties, ReactNode } from "react";

import type { SelectionTarget } from "../shared/protocol/lookup";
import {
  isLookupAnchorVisible,
  placeLookupPopover,
} from "../shared/lib/popover-placement";
import { useDismissibleLayer } from "../shared/hooks/use-dismissible-layer";

export function SelectionPopoverSurface({
  target,
  compact = false,
  closing = false,
  className,
  width,
  height,
  label,
  onClose,
  children,
}: {
  target: SelectionTarget;
  compact?: boolean;
  closing?: boolean;
  className: string;
  width: number;
  height: number;
  label: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState(target.anchor);
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  const panelWidth = Math.min(width, viewportWidth - 24);
  const placement = placeLookupPopover({
    anchor,
    popoverHeight: height,
    viewportHeight,
    viewportTop: 40,
  });
  const left = Math.min(
    Math.max(12, anchor.centerX - panelWidth / 2),
    viewportWidth - panelWidth - 12,
  );
  const arrowLeft = Math.min(
    Math.max(22, anchor.centerX - left - 8),
    panelWidth - 38,
  );
  const style = compact ? undefined : {
    left,
    top: placement.top,
    width: panelWidth,
    height: placement.height,
    "--arrow-left": `${arrowLeft}px`,
  };

  useEffect(() => {
    setAnchor(target.anchor);
  }, [target]);

  useEffect(() => {
    if (compact || closing) return;
    let frameId = 0;
    const syncAnchor = () => {
      const rect = target.range.getBoundingClientRect();
      if (!isLookupAnchorVisible(rect, window.innerWidth, window.innerHeight, 40)) {
        onClose();
        return;
      }
      const nextTop = rect.top;
      const nextBottom = rect.bottom;
      const nextCenterX = rect.left + rect.width / 2;
      setAnchor((current) => (
        current.top === nextTop && current.bottom === nextBottom && current.centerX === nextCenterX
          ? current
          : { top: nextTop, bottom: nextBottom, centerX: nextCenterX }
      ));
    };
    const scheduleSync = (event?: Event) => {
      if (event?.type === "scroll" && event.target instanceof Node && ref.current?.contains(event.target)) {
        return;
      }
      if (frameId) return;
      frameId = window.requestAnimationFrame(() => {
        frameId = 0;
        syncAnchor();
      });
    };
    syncAnchor();
    window.addEventListener("scroll", scheduleSync, true);
    window.addEventListener("resize", scheduleSync);
    return () => {
      if (frameId) window.cancelAnimationFrame(frameId);
      window.removeEventListener("scroll", scheduleSync, true);
      window.removeEventListener("resize", scheduleSync);
    };
  }, [closing, compact, onClose, target.range]);

  useDismissibleLayer(!compact && !closing, ref, onClose);

  useEffect(() => {
    if (!compact || closing) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("keydown", closeOnEscape);
    return () => document.removeEventListener("keydown", closeOnEscape);
  }, [closing, compact, onClose]);

  return (
    <div
      ref={ref}
      className={`selection-popover-surface ${className} ${compact ? "compact-inline-selection" : `popover-${placement.side}`}${closing ? " closing" : ""}`}
      style={style as CSSProperties}
      role="dialog"
      aria-label={label}
      aria-hidden={closing || undefined}
      inert={closing || undefined}
    >
      {children}
      {!compact && <i className="popover-arrow" aria-hidden="true" />}
    </div>
  );
}
