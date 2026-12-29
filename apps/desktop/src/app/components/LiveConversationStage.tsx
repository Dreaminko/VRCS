import { useEffect, useLayoutEffect, useRef, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";

import { HIDDEN_RUBY_CACHE_ENTRIES, pruneRubyAnnotationCache } from "../../ruby/ruby-store";
import { useDocumentHidden } from "../../shared/hooks/use-document-hidden";
import { LiveView } from "../../subtitles/components/SubtitleViews";
import { MAX_SUBTITLE_HISTORY_ITEMS } from "../../subtitles/subtitle-stream";
import { useSubtitleItems, useTranslatingSubtitleIds } from "../../subtitles/subtitle-store";
import type { Subtitle } from "../../subtitles/types";
import { PastConversationNotice } from "./PastConversationNotice";

const EMPTY_SUBTITLES: Subtitle[] = [];

export function LiveConversationStage({
  hidden = false,
  displayedKey,
  committedKey,
  phase,
  direction,
  openedConversationId,
  hasOlder,
  stageWaiting,
  displayedConversationId,
  activeConversationId,
  locale,
  onReturnCurrent,
  liveViewProps,
}: {
  hidden?: boolean;
  displayedKey: string | null;
  committedKey: string | null;
  phase: ComponentProps<typeof LiveView>["transitionPhase"];
  direction: string;
  openedConversationId: string | null;
  hasOlder: boolean;
  stageWaiting: boolean;
  displayedConversationId: string | null;
  activeConversationId: string | null;
  locale: string;
  onReturnCurrent: (conversationId: string) => void;
  liveViewProps: Omit<
    ComponentProps<typeof LiveView>,
    "subtitles" | "hasOlder" | "translatingSubtitleIds" | "transitionPhase" | "hibernated"
  >;
}) {
  const documentHidden = useDocumentHidden();
  const stageHidden = hidden || documentHidden;
  const liveSubtitles = useSubtitleItems(!stageHidden);
  const translatingSubtitleIds = useTranslatingSubtitleIds(!stageHidden);
  const selectedSubtitles = openedConversationId !== null ? liveSubtitles : EMPTY_SUBTITLES;
  const lastLiveSubtitlesRef = useRef<{ key: string | null; subtitles: Subtitle[] }>({
    key: committedKey,
    subtitles: selectedSubtitles,
  });
  const isLive = !stageHidden
    && displayedKey === committedKey
    && (phase === "idle" || phase === "entering");
  if (isLive) {
    lastLiveSubtitlesRef.current = { key: committedKey, subtitles: selectedSubtitles };
  }
  const displayedSubtitles = isLive
    ? selectedSubtitles
    : displayedKey === lastLiveSubtitlesRef.current.key
      ? lastLiveSubtitlesRef.current.subtitles
      : EMPTY_SUBTITLES;

  const wasHiddenRef = useRef(stageHidden);
  const onStickToBottom = liveViewProps.onStickToBottom;
  useLayoutEffect(() => {
    const wasHidden = wasHiddenRef.current;
    wasHiddenRef.current = stageHidden;
    if (wasHidden && !stageHidden) {
      onStickToBottom?.();
    }
  }, [onStickToBottom, stageHidden]);

  useEffect(() => {
    if (stageHidden) {
      pruneRubyAnnotationCache(HIDDEN_RUBY_CACHE_ENTRIES);
    }
  }, [stageHidden]);

  const showPastNotice = !stageWaiting
    && displayedConversationId !== null
    && activeConversationId !== null
    && displayedConversationId !== activeConversationId;

  return (
    <div
      className="conversation-stage"
      data-transition-phase={phase}
      data-transition-direction={direction}
    >
      {showPastNotice && displayedConversationId && activeConversationId && (
        <PastConversationNotice
          conversationId={displayedConversationId}
          locale={locale}
          onReturnCurrent={() => onReturnCurrent(activeConversationId)}
        />
      )}
      <LiveView
        {...liveViewProps}
        subtitles={displayedSubtitles}
        hasOlder={hasOlder && displayedSubtitles.length < MAX_SUBTITLE_HISTORY_ITEMS}
        translatingSubtitleIds={translatingSubtitleIds}
        transitionPhase={phase}
        hibernated={stageHidden}
      />
    </div>
  );
}

export function LiveScrollToBottomButton({
  mounted,
  closing,
  focusedSubtitleId,
  selectedConversationId,
  onOpenConversation,
  onScrollToBottom,
}: {
  mounted: boolean;
  closing: boolean;
  focusedSubtitleId: number | null;
  selectedConversationId: string | null;
  onOpenConversation: (conversationId: string) => void;
  onScrollToBottom: () => void;
}) {
  const { t } = useTranslation();
  if (!mounted) return null;

  return (
    <button
      className={`live-scroll-to-bottom${closing ? " closing" : ""}`}
      type="button"
      disabled={closing}
      aria-hidden={closing || undefined}
      tabIndex={closing ? -1 : undefined}
      aria-label={t(focusedSubtitleId !== null
        ? "live.returnToLatest"
        : "live.returnToBottom")}
      data-tooltip={t(focusedSubtitleId !== null
        ? "live.returnToLatestShort"
        : "live.returnToBottomShort")}
      onClick={() => {
        if (closing) return;
        if (focusedSubtitleId !== null && selectedConversationId) {
          onOpenConversation(selectedConversationId);
        } else {
          onScrollToBottom();
        }
      }}
    >
      <ChevronDown size={20} strokeWidth={2} />
    </button>
  );
}
