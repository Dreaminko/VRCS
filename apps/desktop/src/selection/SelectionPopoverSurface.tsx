import { useEffect, useRef } from "react";
import type { CSSProperties, ReactNode } from "react";

import type { SelectionTarget } from "../shared/protocol/lookup";
import { placeAnchoredPopover } from "../shared/lib/popover-placement";
import { isImeComposingEvent } from "../shared/lib/ime";
import { useAnchoredPopover } from "../shared/hooks/use-anchored-popover";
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
  const { anchor, viewport } = useAnchoredPopover({
    enabled: !compact && !closing,
    anchorSource: target.range,
    initialAnchor: target.anchor,
    popoverRef: ref,
    viewportTop: 40,
    onClose,
  });
  const placement = placeAnchoredPopover({
    anchor,
    popoverWidth: width,
    popoverHeight: height,
    viewportWidth: viewport.width,
    viewportHeight: viewport.height,
    viewportTop: 40,
  });
  const style = compact ? undefined : {
    left: placement.left,
    top: placement.top,
    width: placement.width,
    height: placement.height,
    "--arrow-left": `${placement.arrowLeft}px`,
  };

  useDismissibleLayer(!compact && !closing, ref, onClose);

  useEffect(() => {
    if (!compact || closing) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (isImeComposingEvent(event)) return;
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
