import { useRef } from "react";
import type { CSSProperties, RefObject } from "react";
import { createPortal } from "react-dom";
import { BookOpenText, LoaderCircle, RefreshCw, Sparkles, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { placeAnchoredPopover } from "../../shared/lib/popover-placement";
import { detectStickyViewportInsets, useAnchoredPopover } from "../../shared/hooks/use-anchored-popover";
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
  const stickyInsets = detectStickyViewportInsets(anchorRef.current);
  const { anchor, viewport } = useAnchoredPopover({
    enabled: !closing,
    anchorSource: anchorRef,
    popoverRef,
    viewportTop: stickyInsets.viewportTop,
    viewportBottomInset: stickyInsets.viewportBottomInset,
    onClose,
  });
  const placement = placeAnchoredPopover({
    anchor,
    popoverWidth: 440,
    popoverHeight: ANALYSIS_POPOVER_HEIGHT,
    viewportWidth: viewport.width,
    viewportHeight: viewport.height,
    viewportTop: stickyInsets.viewportTop,
    viewportBottomInset: stickyInsets.viewportBottomInset,
    margin: 16,
  });
  const detached = placement.maxHeight < 260;
  const maxHeight = detached
    ? Math.min(ANALYSIS_POPOVER_HEIGHT, Math.max(200, viewport.height - 64))
    : placement.height;
  const positionStyle: CSSProperties = detached
    ? {
        top: Math.max(48, Math.round((viewport.height - maxHeight) / 2)),
        left: placement.left,
        width: placement.width,
        maxHeight,
      }
    : placement.side === "below"
      ? {
          top: anchor.bottom + 10,
          left: placement.left,
          width: placement.width,
          maxHeight,
          "--arrow-left": `${placement.arrowLeft}px`,
        } as CSSProperties
      : {
          bottom: viewport.height - (anchor.top - 10),
          left: placement.left,
          width: placement.width,
          maxHeight,
          "--arrow-left": `${placement.arrowLeft}px`,
        } as CSSProperties;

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
