import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, RefObject } from "react";
import { createPortal } from "react-dom";
import { Globe2, LoaderCircle, SlidersHorizontal, TriangleAlert } from "lucide-react";
import { useTranslation } from "react-i18next";
import { subtitleVisible } from "../player-history";

import { useVirtualList } from "../../shared/hooks/use-virtual-list";
import type { LookupOrigin } from "../../shared/protocol/lookup";
import { EmptyState } from "../../shared/ui/EmptyState";
import type { ConversationTransitionPhase } from "../../conversations/useConversationTransition";
import { subtitleLearningKey, subtitleSelectionLearningKey } from "../../learning/learning";
import type { LearningTaskType, StreamingLearningAnalysis } from "../../learning/types";
import type { SubtitleQuickAnalysis } from "../subtitle-actions";
import type { Subtitle } from "../types";
import { usePrependScrollAnchor } from "../hooks/usePrependScrollAnchor";
import {
  useSubtitleBoxSelection,
  type SubtitleSelectionRect,
} from "../hooks/useSubtitleBoxSelection";
import {
  estimateSubtitleRowHeight,
  SUBTITLE_LIST_GAP,
  SUBTITLE_OVERSCAN_ITEMS,
  subtitleRowKey,
} from "../hooks/useSubtitleVirtualWindow";
import { ConversationSkeleton } from "./ConversationSkeleton";
import { EmptyLiveView, LivePartials } from "./LivePartials";
import { SubtitleBubble } from "./SubtitleBubble";

export { TopStatus } from "./TopStatus";

const EMPTY_SUBTITLE_SELECTION: Subtitle[] = [];
const EMPTY_NUMBER_SET = new Set<number>();
const EMPTY_TRANSLATING_IDS: number[] = [];
const EMPTY_HIDDEN_TRACKS: readonly string[] = [];
const EMPTY_NUMBER_ARRAY: readonly number[] = [];

export const LiveView = memo(function LiveView({
  subtitles,
  playerName,
  hiddenTracks = EMPTY_HIDDEN_TRACKS,
  hiddenSourceLanguages,
  onClearFilters,
  scrollContainerRef,
  running,
  hasOlder,
  loading,
  loadingOlder,
  onLoadOlder,
  onSelect,
  onTranslate,
  onAddLearning,
  onOpenLearning,
  onAnalyzeSentence,
  onAddLearningSelection,
  onOpenLearningSelection,
  onAnalyzeSelection,
  quickAnalyses,
  openQuickAnalysisKey = null,
  streamingAnalysisByItem,
  onReanalyzeQuickAnalysis,
  onCancelQuickAnalysis,
  onOpenQuickAnalysis,
  onCloseQuickAnalysis,
  onDismissQuickAnalysis,
  onOpenLearningItem,
  ankiEnabled = false,
  isLearningBusy,
  isLearningCaptured,
  isLearningSelectionBusy,
  isLearningSelectionCaptured,
  translatingSubtitleIds = EMPTY_TRANSLATING_IDS,
  focusedSubtitleId = null,
  transitionPhase,
  hibernated = false,
  onStickToBottom,
}: {
  subtitles: Subtitle[];
  playerName?: string;
  hiddenTracks?: readonly string[];
  hiddenSourceLanguages?: readonly string[];
  onClearFilters?: () => void;
  scrollContainerRef: RefObject<HTMLDivElement | null>;
  running: boolean;
  hasOlder: boolean;
  loading: boolean;
  loadingOlder: boolean;
  onLoadOlder: () => Promise<void>;
  onSelect: (context: string, origin?: LookupOrigin) => Promise<void>;
  onTranslate?: (subtitleId: number) => void;
  onAddLearning?: (subtitle: Subtitle) => Promise<unknown>;
  onOpenLearning?: (subtitle: Subtitle) => Promise<unknown>;
  onAnalyzeSentence?: (subtitle: Subtitle, options?: { taskType?: LearningTaskType; force?: boolean; openPopover?: boolean; nativeText?: string | null }) => Promise<unknown>;
  onAddLearningSelection?: (subtitles: Subtitle[]) => Promise<unknown>;
  onOpenLearningSelection?: (subtitles: Subtitle[]) => Promise<unknown>;
  onAnalyzeSelection?: (subtitles: Subtitle[], anchorSubtitleId: number | null, options?: { taskType?: LearningTaskType; force?: boolean; openPopover?: boolean }) => Promise<unknown>;
  quickAnalyses?: Record<string, SubtitleQuickAnalysis>;
  openQuickAnalysisKey?: string | null;
  streamingAnalysisByItem?: Record<number, StreamingLearningAnalysis | undefined>;
  onReanalyzeQuickAnalysis?: (key: string, taskType?: LearningTaskType) => Promise<unknown>;
  onCancelQuickAnalysis?: (key: string) => void;
  onOpenQuickAnalysis?: (key: string) => void;
  onCloseQuickAnalysis?: () => void;
  onDismissQuickAnalysis?: (key: string) => void;
  onOpenLearningItem?: (itemId: number) => void;
  ankiEnabled?: boolean;
  isLearningBusy?: (subtitle: Subtitle) => boolean;
  isLearningCaptured?: (subtitle: Subtitle) => boolean;
  isLearningSelectionBusy?: (subtitles: Subtitle[]) => boolean;
  isLearningSelectionCaptured?: (subtitles: Subtitle[]) => boolean;
  translatingSubtitleIds?: number[];
  focusedSubtitleId?: number | null;
  transitionPhase?: ConversationTransitionPhase;
  hibernated?: boolean;
  onStickToBottom?: () => void;
}) {
  const { t } = useTranslation();
  const chronological = useMemo(() => {
    const visible: Subtitle[] = [];
    for (let index = subtitles.length - 1; index >= 0; index -= 1) {
      const subtitle = subtitles[index];
      if (subtitleVisible(subtitle, hiddenTracks, hiddenSourceLanguages)) visible.push(subtitle);
    }
    return visible;
  }, [subtitles, hiddenTracks, hiddenSourceLanguages]);
  const selectableIds = useMemo(
    () => chronological.flatMap((subtitle) => (
      subtitle.id === null || subtitle.source === "world" ? [] : [subtitle.id]
    )),
    [chronological],
  );
  const {
    containerRef,
    selectedIds,
    dragRect,
    selecting,
    clearSelection,
    pointerHandlers,
  } = useSubtitleBoxSelection(selectableIds);
  const pinnedIndices = useMemo(() => {
    if (!openQuickAnalysisKey) return EMPTY_NUMBER_ARRAY;
    const openEntry = quickAnalyses?.[openQuickAnalysisKey];
    const anchorId = openEntry?.anchorSubtitleId ?? null;
    const pinned: number[] = [];
    for (let index = 0; index < chronological.length; index += 1) {
      const subtitle = chronological[index];
      if (subtitle.source === "world") continue;
      if (
        (anchorId !== null && subtitle.id === anchorId)
        || subtitleLearningKey(subtitle) === openQuickAnalysisKey
      ) {
        pinned.push(index);
      }
    }
    return pinned.length ? pinned : EMPTY_NUMBER_ARRAY;
  }, [chronological, openQuickAnalysisKey, quickAnalyses]);
  const stickToBottom = focusedSubtitleId === null && Boolean(onStickToBottom);
  const getScrollElement = useCallback(() => scrollContainerRef.current, [scrollContainerRef]);
  const estimateSize = useCallback(
    (index: number) => {
      const subtitle = chronological[index];
      return subtitle ? estimateSubtitleRowHeight(subtitle) : estimateSubtitleRowHeight({});
    },
    [chronological],
  );
  const getItemKey = useCallback(
    (index: number) => {
      const subtitle = chronological[index];
      return subtitle ? subtitleRowKey(subtitle, index) : index;
    },
    [chronological],
  );
  const virtualWindow = useVirtualList({
    count: chronological.length,
    getScrollElement,
    listRef: containerRef,
    estimateSize,
    getItemKey,
    overscan: SUBTITLE_OVERSCAN_ITEMS,
    gap: SUBTITLE_LIST_GAP,
    pinnedIndices,
    disabled: transitionPhase === "waiting" || transitionPhase === "skeleton",
    anchorBottom: stickToBottom,
    onStickToBottom: stickToBottom ? onStickToBottom : undefined,
  });
  const prependWithScrollAnchor = usePrependScrollAnchor(
    loadingOlder,
    scrollContainerRef,
    containerRef,
    virtualWindow.syncScroll,
  );
  const translatingIds = useMemo(
    () => (translatingSubtitleIds.length ? new Set(translatingSubtitleIds) : EMPTY_NUMBER_SET),
    [translatingSubtitleIds],
  );
  const selectedSubtitles = useMemo(
    () => (selectedIds.size > 1
      ? chronological.filter((subtitle) => subtitle.id !== null && selectedIds.has(subtitle.id))
      : EMPTY_SUBTITLE_SELECTION),
    [chronological, selectedIds],
  );
  const multiSelectionActive = selectedSubtitles.length > 1;
  const selectionKey = multiSelectionActive
    ? subtitleSelectionLearningKey(selectedSubtitles.flatMap((item) => item.id === null ? [] : [item.id]))
    : null;
  const anchoredMultiAnalyses = useMemo(() => {
    const map = new Map<number, SubtitleQuickAnalysis>();
    if (!quickAnalyses) return map;
    for (const entry of Object.values(quickAnalyses)) {
      if (entry.anchorSubtitleId !== null && entry.key.startsWith("subtitles:")) {
        map.set(entry.anchorSubtitleId, entry);
      }
    }
    return map;
  }, [quickAnalyses]);
  const selectionLearningBusy = multiSelectionActive
    ? (isLearningSelectionBusy?.(selectedSubtitles) ?? false)
    : false;
  const selectionLearningCaptured = multiSelectionActive
    ? (isLearningSelectionCaptured?.(selectedSubtitles) ?? false)
    : false;
  const feedbackTimerRef = useRef<number | null>(null);
  const feedbackSequenceRef = useRef(0);
  const [copyFeedback, setCopyFeedback] = useState<{
    id: number;
    tone: "success" | "error";
    text: string;
  } | null>(null);

  useEffect(() => () => {
    if (feedbackTimerRef.current !== null) window.clearTimeout(feedbackTimerRef.current);
  }, []);

  useEffect(() => {
    if (multiSelectionActive) window.getSelection()?.removeAllRanges();
  }, [multiSelectionActive]);

  const scrolledFocusedIdRef = useRef<number | null>(null);

  useLayoutEffect(() => {
    scrolledFocusedIdRef.current = null;
  }, [focusedSubtitleId, loading, transitionPhase]);

  useLayoutEffect(() => {
    if (
      focusedSubtitleId === null
      || loading
      || transitionPhase === "exiting"
      || transitionPhase === "waiting"
      || transitionPhase === "skeleton"
      || scrolledFocusedIdRef.current === focusedSubtitleId
    ) return;
    const target = containerRef.current
      ?.querySelector<HTMLElement>(`[data-subtitle-id="${focusedSubtitleId}"]`);
    if (target) {
      scrolledFocusedIdRef.current = focusedSubtitleId;
      target.scrollIntoView({ block: "center" });
      return;
    }
    const focusIndex = chronological.findIndex((subtitle) => subtitle.id === focusedSubtitleId);
    if (focusIndex !== -1) {
      virtualWindow.scrollToIndex(focusIndex, { align: "center" });
    }
  }, [
    chronological,
    containerRef,
    focusedSubtitleId,
    loading,
    transitionPhase,
    virtualWindow.endIndex,
    virtualWindow.scrollToIndex,
    virtualWindow.startIndex,
  ]);

  const showCopyFeedback = useCallback((tone: "success" | "error", text: string) => {
    if (feedbackTimerRef.current !== null) window.clearTimeout(feedbackTimerRef.current);
    feedbackSequenceRef.current += 1;
    setCopyFeedback({ id: feedbackSequenceRef.current, tone, text });
    feedbackTimerRef.current = window.setTimeout(() => {
      setCopyFeedback(null);
      feedbackTimerRef.current = null;
    }, 2_200);
  }, []);

  const loadOlderMessages = useCallback(async () => {
    if (loadingOlder) return;
    await prependWithScrollAnchor(onLoadOlder);
  }, [loadingOlder, onLoadOlder, prependWithScrollAnchor]);

  return (
    <section
      ref={containerRef}
      className={`conversation ${selecting ? "box-selecting" : ""} ${multiSelectionActive ? "multi-selection-active" : ""}`}
      data-virtualized={virtualWindow.virtualized ? "true" : undefined}
      aria-label={t("live.title")}
      {...pointerHandlers}
    >
      {dragRect && createPortal(
        <div className="subtitle-selection-rect" style={selectionOverlayStyle(dragRect)} aria-hidden="true" />,
        document.body,
      )}
      {copyFeedback && (
        <div
          key={copyFeedback.id}
          className={`subtitle-copy-toast ${copyFeedback.tone}`}
          role={copyFeedback.tone === "error" ? "alert" : "status"}
        >
          {copyFeedback.tone === "error" && <TriangleAlert size={14} aria-hidden="true" />}
          <span>{copyFeedback.text}</span>
        </div>
      )}
      {hasOlder && transitionPhase !== "waiting" && transitionPhase !== "skeleton" && (
            <div className="conversation-load-older">
              <button
                className="secondary-button"
                type="button"
                aria-busy={loadingOlder || undefined}
                disabled={loadingOlder}
                onClick={() => void loadOlderMessages()}
              >
                {loadingOlder && <LoaderCircle className="spinning" size={14} />}
                {t(loadingOlder
                  ? "conversations.loadingOlderMessages"
                  : "conversations.loadOlderMessages")}
              </button>
            </div>
          )}
      {transitionPhase === "waiting" ? null : transitionPhase === "skeleton" ? (
        <ConversationSkeleton />
      ) : chronological.length ? (
        <>
          {virtualWindow.segments.map((segment) => {
            if (segment.type === "spacer") {
              return (
                <div
                  key={segment.key}
                  data-virtual-spacer="true"
                  aria-hidden="true"
                  style={{ height: segment.height, flexShrink: 0, pointerEvents: "none" }}
                />
              );
            }
            const index = segment.index;
            const subtitle = chronological[index];
            if (!subtitle) return null;
            if (subtitle.source === "world") {
              return (
                <div
                  key={subtitle.id ?? `${subtitle.created_at}-${index}`}
                  ref={virtualWindow.measureElement}
                  data-index={index}
                  className={`world-marker ${subtitle.id === focusedSubtitleId ? "subtitle-search-focused" : ""}`}
                  data-subtitle-id={subtitle.id ?? undefined}
                >
                  <span className="world-marker-line" aria-hidden="true" />
                  <span className="world-marker-label">
                    <Globe2 size={14} aria-hidden="true" />
                    {t("live.enteredWorld", { name: subtitle.text })}
                  </span>
                  <span className="world-marker-line" aria-hidden="true" />
                </div>
              );
            }
            const selected = subtitle.id !== null && selectedIds.has(subtitle.id);
            const translating = subtitle.id !== null && translatingIds.has(subtitle.id);
            const openEntry = openQuickAnalysisKey ? quickAnalyses?.[openQuickAnalysisKey] : undefined;
            const singleAnalysis = quickAnalyses?.[subtitleLearningKey(subtitle)];
            const anchoredMulti = subtitle.id !== null ? anchoredMultiAnalyses.get(subtitle.id) : undefined;
            const selectedMulti = selected && selectionKey ? quickAnalyses?.[selectionKey] : undefined;
            const analysis = selected && multiSelectionActive && selectedMulti?.anchorSubtitleId === subtitle.id
              ? selectedMulti
              : openEntry && openEntry.anchorSubtitleId === subtitle.id
                ? openEntry
                : singleAnalysis ?? anchoredMulti;
            const analysisPopoverOpen = Boolean(analysis && openQuickAnalysisKey === analysis.key);
            const streamingAnalysis = analysis?.status === "analyzing" && analysis.itemId !== null
              ? streamingAnalysisByItem?.[analysis.itemId]
              : undefined;
            return (
              <SubtitleBubble
                key={subtitle.id ?? `${subtitle.created_at}-${index}`}
                rowRef={virtualWindow.measureElement}
                dataIndex={index}
                subtitle={subtitle}
                playerName={playerName}
                focused={subtitle.id === focusedSubtitleId}
                selected={selected}
                selection={selected && selectedSubtitles.length > 1 ? selectedSubtitles : null}
                analysis={analysis}
                analysisPopoverOpen={analysisPopoverOpen}
                streamingAnalysis={streamingAnalysis}
                onClearSelection={clearSelection}
                onSelect={onSelect}
                onTranslate={onTranslate}
                onAddLearning={onAddLearning}
                onOpenLearning={onOpenLearning}
                onAnalyzeSentence={onAnalyzeSentence}
                onAddLearningSelection={onAddLearningSelection}
                onOpenLearningSelection={onOpenLearningSelection}
                onAnalyzeSelection={onAnalyzeSelection}
                onReanalyzeQuickAnalysis={onReanalyzeQuickAnalysis}
                onCancelQuickAnalysis={onCancelQuickAnalysis}
                onOpenQuickAnalysis={onOpenQuickAnalysis}
                onCloseQuickAnalysis={onCloseQuickAnalysis}
                onDismissQuickAnalysis={onDismissQuickAnalysis}
                onOpenLearningItem={onOpenLearningItem}
                ankiEnabled={ankiEnabled}
                onCopyFeedback={showCopyFeedback}
                learningBusy={isLearningBusy?.(subtitle)}
                learningCaptured={isLearningCaptured?.(subtitle)}
                selectionLearningBusy={selectionLearningBusy}
                selectionLearningCaptured={selectionLearningCaptured}
                translating={translating}
                watchTranslationPartials={!hibernated && (translating || index >= chronological.length - 20)}
              />
            );
          })}
        </>
      ) : loading ? (
        <ConversationSkeleton />
      ) : subtitles.length ? (
        <EmptyState
          variant="filtered"
          icon={<SlidersHorizontal size={22} />}
          message={t("live.players.filteredEmpty")}
          secondaryAction={onClearFilters ? {
            label: t("common.clearFilters"),
            onClick: onClearFilters,
          } : undefined}
        />
      ) : (
        <EmptyLiveView running={running} />
      )}
      {running && transitionPhase !== "exiting" && transitionPhase !== "waiting" && transitionPhase !== "skeleton" && (
        <LivePartials subtitles={subtitles} playerName={playerName} hiddenTracks={hiddenTracks} hiddenSourceLanguages={hiddenSourceLanguages} />
      )}
    </section>
  );
});

function selectionOverlayStyle(rect: SubtitleSelectionRect): CSSProperties {
  return {
    top: rect.top,
    left: rect.left,
    width: rect.width,
    height: rect.height,
  };
}
