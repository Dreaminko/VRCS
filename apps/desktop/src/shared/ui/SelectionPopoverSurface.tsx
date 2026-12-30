import { useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type { CSSProperties, ReactNode } from "react";

import type { SelectionTarget } from "../protocol/lookup";
import { isImeComposingEvent } from "../lib/ime";
import { createRangeVirtualElement, useFloatingLayer } from "../hooks/use-floating-layer";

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
  const arrowRef = useRef<HTMLElement>(null);
  const anchorRegion = target.inScrollRegion !== undefined
    ? target.inScrollRegion
    : (target.range ? target.range.commonAncestorContainer : null);
  const virtualAnchor = useMemo(
    () => createRangeVirtualElement(target.range, target.anchor),
    [target.anchor, target.range],
  );

  const floating = useFloatingLayer({
    open: !compact && !closing,
    onClose,
    anchor: virtualAnchor,
    placement: "bottom",
    fallbackPlacements: ["top"],
    offset: 10,
    margin: 16,
    viewportInsets: compact ? { top: 40, bottom: 0 } : "auto",
    insetsAnchor: anchorRegion,
    size: true,
    arrowRef,
    arrowPadding: 22,
    hideWhenAnchorHidden: true,
    dismiss: !compact && !closing,
  });

  useLayoutEffect(() => {
    floating.refs.setFloating(compact ? null : ref.current);
  }, [compact, floating.refs]);

  useEffect(() => {
    if (!compact || closing) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (isImeComposingEvent(event)) return;
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("keydown", closeOnEscape);
    return () => document.removeEventListener("keydown", closeOnEscape);
  }, [closing, compact, onClose]);

  const resolvedWidth = floating.availableSize
    ? Math.min(width, floating.availableSize.width)
    : width;
  const resolvedHeight = floating.availableSize
    ? Math.min(height, floating.availableSize.height)
    : height;

  const style = compact ? undefined : {
    ...floating.positionStyle,
    width: resolvedWidth,
    height: resolvedHeight,
    "--arrow-left": `${Math.round(floating.arrowX ?? 22)}px`,
  };

  return (
    <div
      ref={ref}
      {...(compact ? {} : floating.getFloatingProps())}
      className={`selection-popover-surface ${className} ${compact ? "compact-inline-selection" : `popover-${floating.side}`}${closing ? " closing" : ""}`}
      style={style as CSSProperties}
      role="dialog"
      aria-label={label}
      aria-hidden={closing || undefined}
      inert={closing || undefined}
    >
      {children}
      {!compact && <i ref={arrowRef} className="popover-arrow" aria-hidden="true" />}
    </div>
  );
}
