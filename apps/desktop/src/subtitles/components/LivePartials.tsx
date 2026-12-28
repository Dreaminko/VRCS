import { useMemo } from "react";
import { MessageSquare } from "lucide-react";
import { useTranslation } from "react-i18next";

import { contentLanguageTag } from "../../shared/ui-language";
import { useLivePartials } from "../../core-client/realtime-state";
import { RubyText } from "../../ruby/RubyText";
import { resolveSubtitleRubyHint } from "../../ruby/ruby-store";
import { useDocumentHidden } from "../../shared/hooks/use-document-hidden";
import type { SpeakerIdentity, Subtitle } from "../types";
import { useSpeakerIdentity } from "../speaker-state";
import { isAudioTrack, livePartialVisible } from "../player-history";
import { MessageSourceIcon } from "./MessageSourceIcon";

function PartialMeta({ identity, source, playerName }: { identity?: SpeakerIdentity | null; source: Subtitle["source"]; playerName?: string }) {
  const { t } = useTranslation();
  const speaker = useSpeakerIdentity(identity);
  const mine = source === "microphone" || source === "chatbox";
  return <div className="message-meta">
    {!mine && <MessageSourceIcon source={source} className="message-source-icon" chatboxLabel={t("chatbox.title")} />}
    {mine && playerName ? <span className="speaker-name">{playerName}</span> : speaker && <span className="speaker-name">{speaker.display_name || t(isAudioTrack(speaker) ? "live.trackNumber" : "live.speakerNumber", { number: speaker.index + 1 })}</span>}
    {mine && <MessageSourceIcon source={source} className="message-source-icon" chatboxLabel={t("chatbox.title")} />}
  </div>;
}

export function LivePartials({ subtitles, playerName, hiddenTracks = [], hiddenSourceLanguages }: { subtitles: Subtitle[]; playerName?: string; hiddenTracks?: readonly string[]; hiddenSourceLanguages?: readonly string[] }) {
  const { t } = useTranslation();
  const subtitleKeys = useMemo(() => {
    const keys = new Set<string>();
    for (const subtitle of subtitles) {
      if (subtitle.utterance_id) {
        keys.add(`${subtitle.source ?? "speaker"}:${subtitle.utterance_id}`);
      }
    }
    return keys;
  }, [subtitles]);
  const hidden = useDocumentHidden();
  const speaker = useLivePartials("speaker", !hidden);
  const microphone = useLivePartials("microphone", !hidden);
  if (hidden) return null;
  const partials = [...speaker, ...microphone];
  if (!partials.length) {
    if (!subtitles.length) return null;
    return (
      <div className="message-group source-speaker streaming-message">
        <div className="bubble" role="status">{t("live.transcribing")}<span className="streaming-ellipsis" aria-hidden="true">…</span></div>
      </div>
    );
  }
  return partials.filter((partial) => livePartialVisible(partial, hiddenTracks, hiddenSourceLanguages)
    && !(partial.source_utterance_id && subtitleKeys.has(`${partial.source}:${partial.source_utterance_id}`))).map((partial) => {
    const preview = partial.conversation_preview ?? partial;
    const translation = preview.translation;
    if (!preview.text && !translation) return null;
    return (
      <div className={`message-group source-${partial.source} streaming-message`} key={`${partial.source}-${partial.utterance_id}`}>
        <PartialMeta identity={partial.speaker} source={partial.source} playerName={playerName} />
        <div className="bubble">
          {preview.text && (
            <p className="bubble-original" lang={contentLanguageTag(partial.language)}>
              <RubyText
                text={preview.text}
                language={partial.language}
                languageHint={resolveSubtitleRubyHint(partial.source)}
                streaming
              />
              <span className="streaming-ellipsis" aria-hidden="true">…</span>
            </p>
          )}
          {preview.text && translation && <div className="bubble-translation-divider" aria-hidden="true" />}
          {translation && (
            <p className="bubble-translation streaming-translation" lang={contentLanguageTag(partial.target_language)}>
              <RubyText text={translation} language={partial.target_language} streaming />
              <span className="streaming-ellipsis" aria-hidden="true">…</span>
            </p>
          )}
        </div>
      </div>
    );
  });
}

export function EmptyLiveView({ running }: { running: boolean }) {
  const { t } = useTranslation();
  return (
    <div className="empty-state">
      <MessageSquare size={22} />
      <p>{running ? t("live.listening") : t("live.startHint")}</p>
    </div>
  );
}
