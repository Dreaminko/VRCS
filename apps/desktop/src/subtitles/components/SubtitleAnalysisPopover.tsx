import { useEffect, useRef, useState } from "react";
import type { CSSProperties, RefObject } from "react";
import { createPortal } from "react-dom";
import { BookOpenText, Sparkles, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { isLookupAnchorVisible, placeLookupPopover } from "../../shared/lib/popover-placement";
import { useDismissibleLayer } from "../../shared/hooks/use-dismissible-layer";
import type { LearningAnalysis } from "../../learning/types";
import { LearningAnalysisView } from "../../learning/components/LearningAnalysisView";

const ANALYSIS_POPOVER_HEIGHT = 520;

export function SubtitleAnalysisPopover({
  anchorRef,
  analysis,
  closing = false,
  onOpenLearning,
  onClose,
}: {
  anchorRef: RefObject<HTMLElement | null>;
  analysis: LearningAnalysis;
  closing?: boolean;
  onOpenLearning?: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const popoverRef = useRef<HTMLDivElement>(null);
  const [anchor, setAnchor] = useState(() => anchorForElement(anchorRef.current));
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  const width = Math.min(440, viewportWidth - 24);
  const placement = placeLookupPopover({
    anchor,
    popoverHeight: ANALYSIS_POPOVER_HEIGHT,
    viewportHeight,
    viewportTop: 40,
  });
  const left = Math.min(
    Math.max(12, anchor.centerX - width / 2),
    viewportWidth - width - 12,
  );
  const arrowLeft = Math.min(Math.max(22, anchor.centerX - left - 8), width - 38);

  useEffect(() => {
    if (closing) return;
    let frameId = 0;
    const syncAnchor = () => {
      const rect = anchorRef.current?.getBoundingClientRect();
      if (!rect || !isLookupAnchorVisible(rect, window.innerWidth, window.innerHeight, 40)) {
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

  return createPortal(
    <div
      ref={popoverRef}
      className={`subtitle-analysis-popover popover-${placement.side}${closing ? " closing" : ""}`}
      role="dialog"
      aria-label={t("live.contextMenu.quickAnalysisTitle")}
      aria-hidden={closing || undefined}
      inert={closing || undefined}
      style={{
        top: placement.top,
        left,
        width,
        height: placement.height,
        "--arrow-left": `${arrowLeft}px`,
      } as CSSProperties}
    >
      <header className="subtitle-analysis-popover-header">
        <div className="subtitle-analysis-popover-title">
          <span aria-hidden="true"><Sparkles size={16} /></span>
          <div>
            <h2>{t("live.contextMenu.quickAnalysisTitle")}</h2>
            <p>{analysis.provider} · {analysis.model} · {t("learning.analysis.confidence", { value: String(analysis.confidence) })}</p>
          </div>
        </div>
        <button type="button" aria-label={t("live.contextMenu.closeAnalysis")} onClick={onClose}><X size={18} /></button>
      </header>
      <div className="subtitle-analysis-popover-scroll">
        <LearningAnalysisView analysis={analysis} showHeading={false} />
      </div>
      {onOpenLearning && (
        <footer className="subtitle-analysis-popover-actions">
          <button type="button" onClick={() => {
            onClose();
            onOpenLearning();
          }}><BookOpenText size={15} />{t("live.contextMenu.openFullAnalysis")}</button>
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
