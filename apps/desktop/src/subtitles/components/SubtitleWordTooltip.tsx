import { useLayoutEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { createPortal } from "react-dom";

import type { LearningAnalysisSegment } from "../../learning/types";

export type TooltipAnchorRect = {
  top: number;
  bottom: number;
  left: number;
  width: number;
};

type TooltipPosition = {
  side: "above" | "below";
  top?: number;
  bottom?: number;
  left: number;
  arrowLeft: number;
  ready: boolean;
};

const VIEWPORT_PADDING = 12;
const GAP = 8;

export function SubtitleWordTooltip({
  anchorRect,
  segments,
}: {
  anchorRect: TooltipAnchorRect;
  segments: readonly LearningAnalysisSegment[];
}) {
  const tooltipRef = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<TooltipPosition>({
    side: "above",
    left: anchorRect.left,
    arrowLeft: 16,
    ready: false,
  });

  useLayoutEffect(() => {
    const el = tooltipRef.current;
    if (!el) return;
    const width = el.offsetWidth;
    const height = el.offsetHeight;
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;
    const centerX = anchorRect.left + anchorRect.width / 2;
    const left = Math.min(
      Math.max(VIEWPORT_PADDING, centerX - width / 2),
      Math.max(VIEWPORT_PADDING, viewportWidth - width - VIEWPORT_PADDING),
    );
    const arrowLeft = Math.min(Math.max(14, centerX - left), Math.max(14, width - 14));
    const canPlaceAbove = anchorRect.top >= height + GAP + 40;
    const side = canPlaceAbove || anchorRect.top > viewportHeight - anchorRect.bottom ? "above" : "below";

    setPosition({
      side,
      top: side === "below" ? anchorRect.bottom + GAP : undefined,
      bottom: side === "above" ? viewportHeight - (anchorRect.top - GAP) : undefined,
      left,
      arrowLeft,
      ready: true,
    });
  }, [anchorRect, segments]);

  if (segments.length === 0) return null;

  const style: CSSProperties = {
    left: position.left,
    ...(position.top !== undefined ? { top: position.top } : {}),
    ...(position.bottom !== undefined ? { bottom: position.bottom } : {}),
    ...(position.ready ? {} : { visibility: "hidden" }),
    "--tooltip-arrow-left": `${position.arrowLeft}px`,
  } as CSSProperties;

  return createPortal(
    <div
      ref={tooltipRef}
      className={`subtitle-word-tooltip popover-${position.side}`}
      role="tooltip"
      style={style}
    >
      {segments.map((segment, index) => (
        <div key={index} className="subtitle-word-tooltip-entry">
          <div className="subtitle-word-tooltip-term">
            <strong>{segment.text}</strong>
            {segment.reading && <span className="subtitle-word-tooltip-reading">{segment.reading}</span>}
            {segment.role && <span className="subtitle-word-tooltip-role">{segment.role}</span>}
          </div>
          {segment.explanation && <p>{segment.explanation}</p>}
        </div>
      ))}
    </div>,
    document.body,
  );
}
