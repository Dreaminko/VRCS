import { useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type { CSSProperties, KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import {
  BookOpenText,
  BookPlus,
  Captions,
  Copy,
  Languages,
  Layers2,
  LoaderCircle,
  RefreshCw,
  Sparkles,
  SquareDashedText,
  WholeWord,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import type { LearningTaskType } from "../../learning/types";
import { createPointVirtualElement, useFloatingLayer } from "../../shared/hooks/use-floating-layer";

export type ContextMenuPosition = {
  x: number;
  y: number;
};

export function SubtitleContextMenu({
  position,
  closing = false,
  selectedText,
  translation,
  translating,
  learningBusy,
  learningCaptured,
  analyzing,
  analyzingTask = null,
  analysisComplete,
  selectionCount,
  onCopySelection,
  onCopyOriginal,
  onCopyTranslation,
  onCopyBilingual,
  onTranslate,
  onAnalyze,
  onBreakdown,
  onLearning,
  onClearSelection,
  onClose,
}: {
  position: ContextMenuPosition;
  closing?: boolean;
  selectedText: string;
  translation: string | null;
  translating: boolean;
  learningBusy: boolean;
  learningCaptured: boolean;
  analyzing: boolean;
  analyzingTask?: LearningTaskType | null;
  analysisComplete: boolean;
  selectionCount?: number;
  onCopySelection: () => void;
  onCopyOriginal: () => void;
  onCopyTranslation: () => void;
  onCopyBilingual: () => void;
  onTranslate?: () => void;
  onAnalyze?: () => void;
  onBreakdown?: () => void;
  onLearning?: () => void;
  onClearSelection?: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const menuRef = useRef<HTMLDivElement>(null);
  const selectionMode = selectionCount !== undefined;
  const analyzingSentence = analyzing && analyzingTask !== "word_for_word_breakdown";
  const analyzingBreakdown = analyzing && analyzingTask === "word_for_word_breakdown";

  const virtualAnchor = useMemo(
    () => createPointVirtualElement(position.x, position.y),
    [position.x, position.y],
  );

  const floating = useFloatingLayer({
    open: !closing,
    onClose,
    anchor: virtualAnchor,
    placement: "bottom-start",
    fallbackPlacements: ["top-start", "bottom-end", "top-end"],
    offset: 4,
    margin: 8,
    viewportInsets: false,
    dismiss: {
      enabled: !closing,
      escapeKey: true,
      outsidePressEvent: "pointerdown",
      ancestorScroll: true,
    },
    onLayoutChange: onClose,
  });

  useLayoutEffect(() => {
    floating.refs.setFloating(menuRef.current);
  }, [floating.refs]);

  useEffect(() => {
    if (closing) return;
    menuRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  }, [closing]);

  const choose = (action: () => void) => {
    if (closing) return;
    onClose();
    action();
  };

  return createPortal(
    <div
      ref={menuRef}
      {...floating.getFloatingProps({
        className: `subtitle-context-menu ${floating.side === "above" ? "above" : ""}${closing ? " closing" : ""}`,
        role: "menu",
        "aria-label": t("live.contextMenu.label"),
        "aria-hidden": closing || undefined,
        inert: closing || undefined,
        style: floating.positionStyle as CSSProperties,
        onKeyDown: moveMenuFocus,
      })}
    >
      {selectionMode && (
        <div className="subtitle-context-menu-summary">
          {t("live.contextMenu.selectedSubtitles", { count: selectionCount })}
        </div>
      )}
      {selectedText && (
        <button type="button" role="menuitem" onClick={() => choose(onCopySelection)}>
          <SquareDashedText size={15} />{t("live.contextMenu.copySelection")}
        </button>
      )}
      <button type="button" role="menuitem" onClick={() => choose(onCopyOriginal)}>
        <Copy size={15} />{t(selectionMode ? "live.contextMenu.copySelectedOriginal" : "live.contextMenu.copyOriginal")}
      </button>
      {translation && (
        <>
          <button type="button" role="menuitem" onClick={() => choose(onCopyTranslation)}>
            <Captions size={15} />{t(selectionMode ? "live.contextMenu.copySelectedTranslation" : "live.contextMenu.copyTranslation")}
          </button>
          <button type="button" role="menuitem" onClick={() => choose(onCopyBilingual)}>
            <Layers2 size={15} />{t(selectionMode ? "live.contextMenu.copySelectedBilingual" : "live.contextMenu.copyBilingual")}
          </button>
        </>
      )}
      {(onTranslate || onAnalyze || onBreakdown || onLearning) && <div className="subtitle-context-menu-separator" role="separator" />}
      {onTranslate && (
        <button type="button" role="menuitem" aria-busy={translating || undefined} disabled={translating} onClick={() => choose(onTranslate)}>
          {translating ? <LoaderCircle className="spinning" size={15} /> : <Languages size={15} />}
          {t(translating ? "translation.translating" : translation ? "translation.retry" : "translation.action")}
        </button>
      )}
      {onAnalyze && (
        <button type="button" role="menuitem" aria-busy={analyzingSentence || undefined} disabled={analyzing} onClick={() => choose(onAnalyze)}>
          {analyzingSentence ? <LoaderCircle className="spinning" size={15} /> : analysisComplete ? <RefreshCw size={15} /> : <Sparkles size={15} />}
          {t(analyzingSentence
            ? "live.contextMenu.analyzing"
            : analysisComplete
              ? selectionMode ? "live.contextMenu.reanalyzeSelected" : "live.contextMenu.reanalyze"
              : selectionMode ? "live.contextMenu.analyzeSelected" : "live.contextMenu.analyze")}
        </button>
      )}
      {onBreakdown && (
        <button type="button" role="menuitem" aria-busy={analyzingBreakdown || undefined} disabled={analyzing} onClick={() => choose(onBreakdown)}>
          {analyzingBreakdown ? <LoaderCircle className="spinning" size={15} /> : <WholeWord size={15} />}
          {t("learning.ai.tasks.word_for_word_breakdown")}
        </button>
      )}
      {onLearning && (
        <button type="button" role="menuitem" aria-busy={learningBusy || undefined} disabled={learningBusy} onClick={() => choose(onLearning)}>
          {learningBusy ? <LoaderCircle className="spinning" size={15} /> : learningCaptured ? <BookOpenText size={15} /> : <BookPlus size={15} />}
          {t(learningBusy
            ? "learning.actions.adding"
            : learningCaptured
              ? "live.contextMenu.openLearning"
              : selectionMode ? "live.contextMenu.addSelectedLearning" : "learning.actions.add")}
        </button>
      )}
      {onClearSelection && (
        <>
          <div className="subtitle-context-menu-separator" role="separator" />
          <button type="button" role="menuitem" onClick={() => choose(onClearSelection)}>
            <X size={15} />{t("live.contextMenu.clearSelection")}
          </button>
        </>
      )}
    </div>,
    document.body,
  );
}

function moveMenuFocus(event: KeyboardEvent<HTMLDivElement>) {
  const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
  if (!buttons.length) return;
  const currentIndex = buttons.indexOf(document.activeElement as HTMLButtonElement);
  let nextIndex = currentIndex;
  if (event.key === "ArrowDown") nextIndex = (currentIndex + 1) % buttons.length;
  else if (event.key === "ArrowUp") nextIndex = (currentIndex - 1 + buttons.length) % buttons.length;
  else if (event.key === "Home") nextIndex = 0;
  else if (event.key === "End") nextIndex = buttons.length - 1;
  else return;
  event.preventDefault();
  buttons[nextIndex]?.focus();
}
