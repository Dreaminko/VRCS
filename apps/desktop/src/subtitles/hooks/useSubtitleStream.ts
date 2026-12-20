import { useMemo } from "react";

import { useConversationHistory } from "../../conversations/useConversationHistory";
import { useCoreEventStream } from "../../core-client/useCoreEventStream";
import { clearSpeakerIdentities, publishSpeakerIdentity } from "../speaker-state";
import { parseSubtitleStreamMessage } from "../subtitle-stream";

export function useSubtitleStream({
  coreConfigured,
  reportError,
  clearErrorFrom,
}: {
  coreConfigured: boolean;
  reportError: (
    reason: unknown,
    fallbackKey: string,
    source?: string,
  ) => void;
  clearErrorFrom: (source: string) => void;
}) {
  const history = useConversationHistory({
    coreConfigured,
    reportError,
    clearErrorFrom,
  });
  const handlers = useMemo(() => ({
    onConnected: () => {
      history.clearTranslating();
      void history.refreshOpenConversation();
    },
    onDisconnected: history.clearTranslating,
    onSpeakerUpdated: publishSpeakerIdentity,
    onResetSpeakers: clearSpeakerIdentities,
    onSubtitle: history.receiveSubtitle,
    onTranslationStarted: history.translationStarted,
    onTranslationCompleted: history.translationCompleted,
    onTranslationsReplaced: history.translationsReplaced,
    onTranslationFailed: history.translationFailed,
  }), [
    history.clearTranslating,
    history.receiveSubtitle,
    history.refreshOpenConversation,
    history.translationCompleted,
    history.translationFailed,
    history.translationsReplaced,
    history.translationStarted,
  ]);
  const stream = useCoreEventStream({
    coreConfigured,
    parseMessage: parseSubtitleStreamMessage,
    handlers,
    reportError,
    clearErrorFrom,
  });

  return {
    connection: stream.connection,
    openedConversationId: history.openedConversationId,
    targetViewKey: history.targetViewKey,
    committedViewKey: history.committedViewKey,
    hasOlderSubtitles: history.hasOlderSubtitles,
    loadingConversationSubtitles: history.loadingConversationSubtitles,
    loadingOlderSubtitles: history.loadingOlderSubtitles,
    focusedSubtitleId: history.focusedSubtitleId,
    openConversation: history.openConversation,
    openConversationAt: history.openConversationAt,
    loadOlderSubtitles: history.loadOlderSubtitles,
    vrchatMuteStatus: stream.vrchatMuteStatus,
    clearPartials: stream.clearPartials,
    translateSubtitle: history.translateSubtitle,
  };
}
