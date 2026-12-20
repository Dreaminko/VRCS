import { useRef, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";

import type { ConversationSummary } from "../../conversations/conversations";
import { LiveView } from "../../subtitles/components/SubtitleViews";
import { MAX_SUBTITLE_HISTORY_ITEMS } from "../../subtitles/subtitle-stream";
import { useSubtitleItems, useTranslatingSubtitleIds } from "../../subtitles/subtitle-store";
import type { Subtitle } from "../../subtitles/types";
import { PastConversationNotice } from "./PastConversationNotice";

const EMPTY_SUBTITLES: Subtitle[] = [];

export function LiveConversationStage({
  displayedKey,
  committedKey,
  phase,
  direction,
  openedConversationId,
  hasOlder,
  stageWaiting,
  displayedConversation,
  activeConversation,
  locale,
  onReturnCurrent,
  liveViewProps,
}: {
  displayedKey: string | null;
  committedKey: string | null;
  phase: ComponentProps<typeof LiveView>["transitionPhase"];
  direction: string;
  openedConversationId: string | null;
  hasOlder: boolean;
  stageWaiting: boolean;
  displayedConversation: ConversationSummary | null;
  activeConversation: ConversationSummary | null;
  locale: string;
  onReturnCurrent: (conversationId: string) => void;
  liveViewProps: Omit<
    ComponentProps<typeof LiveView>,
    "subtitles" | "hasOlder" | "translatingSubtitleIds" | "transitionPhase"
  >;
}) {
  const liveSubtitles = useSubtitleItems();
  const translatingSubtitleIds = useTranslatingSubtitleIds();
  const selectedSubtitles = openedConversationId !== null ? liveSubtitles : EMPTY_SUBTITLES;
  const lastLiveSubtitlesRef = useRef<{ key: string | null; subtitles: Subtitle[] }>({
    key: committedKey,
    subtitles: selectedSubtitles,
  });
  const isLive = displayedKey === committedKey && (phase === "idle" || phase === "entering");
  if (isLive) {
    lastLiveSubtitlesRef.current = { key: committedKey, subtitles: selectedSubtitles };
  }
  const displayedSubtitles = isLive
    ? selectedSubtitles
    : displayedKey === lastLiveSubtitlesRef.current.key
      ? lastLiveSubtitlesRef.current.subtitles
      : EMPTY_SUBTITLES;

  const showPastNotice = !stageWaiting
    && Boolean(displayedConversation)
    && Boolean(activeConversation)
    && displayedConversation!.id !== activeConversation!.id;

  return (
    <div
      className="conversation-stage"
      data-transition-phase={phase}
      data-transition-direction={direction}
    >
      {showPastNotice && displayedConversation && activeConversation && (
        <PastConversationNotice
          conversation={displayedConversation}
          locale={locale}
          onReturnCurrent={() => onReturnCurrent(activeConversation.id)}
        />
      )}
      <LiveView
        {...liveViewProps}
        subtitles={displayedSubtitles}
        hasOlder={hasOlder && displayedSubtitles.length < MAX_SUBTITLE_HISTORY_ITEMS}
        translatingSubtitleIds={translatingSubtitleIds}
        transitionPhase={phase}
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
