import { useEffect, useRef, useState } from "react";
import type { CSSProperties, RefObject } from "react";
import { createPortal } from "react-dom";
import { BookOpenText, LoaderCircle, RefreshCw, Sparkles, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { isLookupAnchorVisible, placeLookupPopover } from "../../shared/lib/popover-placement";
import { useDismissibleLayer } from "../../shared/hooks/use-dismissible-layer";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { hasPartialLearningAnalysisContent } from "../../learning/analysis-format";
import { LearningAnalysisView } from "../../learning/components/LearningAnalysisView";
import { useStreamingLearningAnalysis } from "../../learning/learning-store";
import type { LearningTaskType, StreamingLearningAnalysis } from "../../learning/types";
import type { SubtitleQuickAnalysis } from "../subtitle-actions";

const ANALYSIS_POPOVER_HEIGHT = 520;

export function SubtitleAnalysisPopover({
  anchorRef,
  entry,
  streaming: streamingProp,
  closing = false,
  onReanalyze,
  onCancel,
  onOpenLearning,
  onClose,
}: {
  anchorRef: RefObject<HTMLElement | null>;
  entry: SubtitleQuickAnalysis;
  streaming?: StreamingLearningAnalysis;
  closing?: boolean;
  onReanalyze?: (taskType: LearningTaskType) => void;
  onCancel?: () => void;
  onOpenLearning?: (itemId: number) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const storeStreaming = useStreamingLearningAnalysis(
    streamingProp === undefined && entry.status === "analyzing" ? entry.itemId : null,
  );
  const streaming = streamingProp ?? storeStreaming;
  const popoverRef = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState(() => anchorForElement(anchorRef.current));
  const [viewport, setViewport] = useState(() => ({
    width: window.innerWidth,
    height: window.innerHeight,
  }));
  const width = Math.min(440, viewport.width - 24);
  const placement = placeLookupPopover({
    anchor,
    popoverHeight: ANALYSIS_POPOVER_HEIGHT,
    viewportHeight: viewport.height,
    viewportTop: 40,
  });
  const detached = placement.maxHeight < 260;
  const maxHeight = detached
    ? Math.min(ANALYSIS_POPOVER_HEIGHT, Math.max(200, viewport.height - 64))
    : placement.height;
  const left = Math.min(
    Math.max(12, anchor.centerX - width / 2),
    viewport.width - width - 12,
  );
  const arrowLeft = Math.min(Math.max(22, anchor.centerX - left - 8), width - 38);
  const positionStyle: CSSProperties = detached
    ? {
        top: Math.max(48, Math.round((viewport.height - maxHeight) / 2)),
        left,
        width,
        maxHeight,
      }
    : placement.side === "below"
      ? {
          top: anchor.bottom + 10,
          left,
          width,
          maxHeight,
          "--arrow-left": `${arrowLeft}px`,
        } as CSSProperties
      : {
          bottom: viewport.height - (anchor.top - 10),
          left,
          width,
          maxHeight,
          "--arrow-left": `${arrowLeft}px`,
        } as CSSProperties;

  useEffect(() => {
    if (closing) return;
    let frameId = 0;
    const syncAnchor = () => {
      const nextWidth = window.innerWidth;
      const nextHeight = window.innerHeight;
      setViewport((current) => (
        current.width === nextWidth && current.height === nextHeight
          ? current
          : { width: nextWidth, height: nextHeight }
      ));
      const rect = anchorRef.current?.getBoundingClientRect();
      if (!rect || !isLookupAnchorVisible(rect, nextWidth, nextHeight, 40)) {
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
      if (event?.type === "scroll" && event.target instanceof Node && popoverRef.current?.contains(event.target)) {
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
  }, [anchorRef, closing, onClose]);

  useDismissibleLayer(!closing, popoverRef, onClose);

  const analyzing = entry.status === "analyzing";
  const stageKey = streaming?.stage === "repairing" ? "learning.ai.repairing" : "learning.ai.analyzing";
  const subtitleText = analyzing
    ? t(stageKey)
    : entry.analysis
      ? `${entry.analysis.provider} · ${entry.analysis.model}`
      : t("errors.learning.analysis");

  return createPortal(
    <div
      ref={popoverRef}
      className={`subtitle-analysis-popover ${detached ? "popover-detached" : `popover-${placement.side}`}${closing ? " closing" : ""}`}
      role="dialog"
      aria-label={t("live.contextMenu.quickAnalysisTitle")}
      aria-hidden={closing || undefined}
      inert={closing || undefined}
      style={positionStyle}
    >
      <header className="subtitle-analysis-popover-header">
        <div className="subtitle-analysis-popover-title">
          <span aria-hidden="true"><Sparkles size={16} /></span>
          <div>
            <h2>{t("live.contextMenu.quickAnalysisTitle")}</h2>
            <p>{subtitleText}</p>
          </div>
        </div>
        <button type="button" aria-label={t("live.contextMenu.closeAnalysis")} onClick={onClose}><X size={18} /></button>
      </header>
      <div className="subtitle-analysis-popover-scroll">
        {analyzing ? (
          <>
            <div className="subtitle-analysis-popover-status" role="status">
              <LoaderCircle className="spinning" size={15} />
              <span>{t(stageKey)}</span>
              {onCancel && (
                <button type="button" onClick={onCancel}>{t("common.cancel")}</button>
              )}
            </div>
            {hasPartialLearningAnalysisContent(streaming?.partial) && (
              <LearningAnalysisView analysis={streaming!.partial} streaming showHeading={false} showDetails={false} showTranslation={false} />
            )}
          </>
        ) : entry.status === "error" ? (
          <InlineAlert
            tone="error"
            compact
            actionLabel={onReanalyze ? t("live.contextMenu.analysisRetry") : undefined}
            onAction={onReanalyze ? () => onReanalyze(entry.taskType) : undefined}
          >
            {entry.error || t("errors.learning.analysis")}
          </InlineAlert>
        ) : entry.analysis ? (
          <LearningAnalysisView analysis={entry.analysis} showHeading={false} showDetails={false} showTranslation={false} />
        ) : null}
      </div>
      {!analyzing && (onReanalyze || (entry.itemId !== null && onOpenLearning)) && (
        <footer className="subtitle-analysis-popover-actions">
          {onReanalyze && (
            <button type="button" onClick={() => onReanalyze(entry.taskType)}>
              <RefreshCw size={14} />{t("learning.ai.reanalyze")}
            </button>
          )}
          {entry.itemId !== null && onOpenLearning && (
            <button
              type="button"
              className="subtitle-analysis-popover-primary"
              onClick={() => {
                onClose();
                onOpenLearning(entry.itemId!);
              }}
            >
              <BookOpenText size={15} />{t("live.contextMenu.openFullAnalysis")}
            </button>
          )}
        </footer>
      )}
      <i className="popover-arrow" aria-hidden="true" />
    </div>,
    document.body,
  );
}

function anchorForElement(element: HTMLElement | null) {
  const rect = element?.getBoundingClientRect();
  if (!rect) return { top: 80, bottom: 80, centerX: window.innerWidth / 2 };
  return { top: rect.top, bottom: rect.bottom, centerX: rect.left + rect.width / 2 };
}
