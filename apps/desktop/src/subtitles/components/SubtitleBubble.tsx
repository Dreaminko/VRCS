import { memo, useEffect, useRef, useState } from "react";
import { Check, LoaderCircle, Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";

import { timestamp } from "../../app/app-utils";
import type { LookupOrigin } from "../../app/app-types";
import { contentLanguageTag } from "../../app/ui-language";
import { useTimeFormat } from "../../app/useTimeFormat";
import { useTranslationPartials } from "../../core-client/realtime-state";
import {
  subtitleCopyText,
  subtitleSelectionCopyText,
  type SubtitleAnalysisOutcome,
  type SubtitleCopyMode,
} from "../subtitle-actions";
import type { Subtitle } from "../types";
import { useSpeakerIdentity } from "../speaker-state";
import { isAudioTrack, isOtherPlayerSource } from "../player-history";
import { useAnimatedPresence } from "../../shared/hooks/use-animated-presence";
import { SubtitleAnalysisPopover } from "./SubtitleAnalysisPopover";
import { SubtitleContextMenu } from "./SubtitleContextMenu";
import { MessageSourceIcon } from "./MessageSourceIcon";
import { InlineAlert } from "../../shared/ui/InlineAlert";

type SubtitleSource = NonNullable<Subtitle["source"]>;

export const SubtitleBubble = memo(function SubtitleBubble({
  subtitle,
  playerName,
  focused,
  selected,
  selection,
  onClearSelection,
  onSelect,
  onTranslate,
  onAddLearning,
  onOpenLearning,
  onAnalyzeSentence,
  onAddLearningSelection,
  onOpenLearningSelection,
  onAnalyzeSelection,
  onOpenLearningItem,
  onCopyFeedback,
  translating = false,
  watchTranslationPartials = true,
  learningBusy = false,
  learningCaptured = false,
  selectionLearningBusy = false,
  selectionLearningCaptured = false,
}: {
  subtitle: Subtitle;
  playerName?: string;
  focused: boolean;
  selected: boolean;
  selectionActive?: boolean;
  selection: Subtitle[] | null;
  onClearSelection: () => void;
  onSelect: (context: string, origin?: LookupOrigin) => Promise<void>;
  onTranslate?: (subtitleId: number) => void;
  onAddLearning?: (subtitle: Subtitle) => Promise<unknown>;
  onOpenLearning?: (subtitle: Subtitle) => Promise<unknown>;
  onAnalyzeSentence?: (subtitle: Subtitle) => Promise<SubtitleAnalysisOutcome | null>;
  onAddLearningSelection?: (subtitles: Subtitle[]) => Promise<unknown>;
  onOpenLearningSelection?: (subtitles: Subtitle[]) => Promise<unknown>;
  onAnalyzeSelection?: (subtitles: Subtitle[]) => Promise<SubtitleAnalysisOutcome | null>;
  onOpenLearningItem?: (itemId: number) => void;
  onCopyFeedback: (tone: "success" | "error", text: string) => void;
  translating?: boolean;
  watchTranslationPartials?: boolean;
  learningBusy?: boolean;
  learningCaptured?: boolean;
  selectionLearningBusy?: boolean;
  selectionLearningCaptured?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const { timeFormatPreference } = useTimeFormat();
  const source: SubtitleSource = subtitle.source ?? "speaker";
  const speaker = useSpeakerIdentity(subtitle.speaker);
  const mine = !isOtherPlayerSource(source);
  const translationPartials = useTranslationPartials(watchTranslationPartials ? subtitle.id : null);
  const completedTranslations = subtitle.translations.filter(
    (translation) =>
      !translation.source_group || translation.source_group.subtitle_ids.at(-1) === subtitle.id,
  );
  const completedTranslation = completedTranslations[0];
  const fallbackPartial = subtitle.translation_partial
    ? [{ ...subtitle.translation_partial, preferred: true }]
    : [];
  const activePartials = translationPartials.length ? translationPartials : fallbackPartial;
  const partialLanguages = new Set(activePartials.map((partial) => partial.target_language));
  const visibleTranslations = [
    ...activePartials,
    ...completedTranslations.filter(
      (translation) => !partialLanguages.has(translation.target_language),
    ),
  ];
  const selectionMode = Boolean(selection?.length);
  const actionTranslation = selectionMode
    ? subtitleSelectionCopyText(selection!, "translation") || null
    : completedTranslation?.text ?? null;
  const actionLearningBusy = selectionMode ? selectionLearningBusy : learningBusy;
  const actionLearningCaptured = selectionMode ? selectionLearningCaptured : learningCaptured;
  const actionTargetKey = selectionMode
    ? `selection:${selection!.map((item) => item.id).join(",")}`
    : `subtitle:${subtitle.id ?? subtitle.created_at}`;
  const articleRef = useRef<HTMLElement>(null);
  const bubbleRef = useRef<HTMLDivElement>(null);
  const [menuPosition, setMenuPosition] = useState<ReturnType<typeof subtitleContextMenuPosition> | null>(null);
  const [selectedText, setSelectedText] = useState("");
  const [analysisState, setAnalysisState] = useState<"idle" | "analyzing" | "completed" | "error">("idle");
  const [analysisError, setAnalysisError] = useState("");
  const [analysisResult, setAnalysisResult] = useState<Extract<SubtitleAnalysisOutcome, { status: "completed" }> | null>(null);
  const [analysisPopoverOpen, setAnalysisPopoverOpen] = useState(false);
  const analysisAvailable = Boolean(selectionMode ? onAnalyzeSelection : onAnalyzeSentence);
  const analysisAvailableRef = useRef(analysisAvailable);
  analysisAvailableRef.current = analysisAvailable;
  const analysisTargetRef = useRef(actionTargetKey);
  analysisTargetRef.current = actionTargetKey;
  const analysisPresence = useAnimatedPresence(
    analysisAvailable && analysisPopoverOpen && analysisResult ? analysisResult : null,
    140,
  );
  const menuPresence = useAnimatedPresence(menuPosition, 120);
  const origin: LookupOrigin = {
    id: subtitle.id,
    language: subtitle.language,
    source: subtitle.source ?? null,
    createdAt: subtitle.created_at,
    translation: completedTranslation?.source_group
      ? null
      : visibleTranslations[0]?.text ?? null,
  };

  useEffect(() => {
    setMenuPosition(null);
    setAnalysisState("idle");
    setAnalysisError("");
    setAnalysisResult(null);
    setAnalysisPopoverOpen(false);
  }, [actionTargetKey, analysisAvailable]);

  const copyText = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      onCopyFeedback("success", t("live.contextMenu.copySuccess"));
    } catch {
      onCopyFeedback("error", t("live.contextMenu.copyFailed"));
    }
  };

  const copySubtitle = (mode: SubtitleCopyMode) => {
    const text = selectionMode
      ? subtitleSelectionCopyText(selection!, mode)
      : subtitleCopyText(
          mode === "bilingual"
            ? completedTranslation?.source_group?.text ?? subtitle.text
            : subtitle.text,
          completedTranslation?.text ?? null,
          mode,
        );
    void copyText(text);
  };

  const analyzeSentence = async () => {
    const analyze = selectionMode
      ? onAnalyzeSelection && (() => onAnalyzeSelection(selection!))
      : onAnalyzeSentence && (() => onAnalyzeSentence(subtitle));
    if (!analyze || analysisState === "analyzing") return;
    const targetKey = actionTargetKey;
    setAnalysisPopoverOpen(false);
    setAnalysisError("");
    setAnalysisState("analyzing");
    try {
      const outcome = await analyze();
      if (!analysisAvailableRef.current || analysisTargetRef.current !== targetKey) return;
      if (!outcome) {
        setAnalysisState("error");
        return;
      }
      if (outcome.status === "failed") {
        setAnalysisError(outcome.error);
        setAnalysisState("error");
        return;
      }
      if (outcome.status === "completed") {
        setAnalysisResult(outcome);
        setAnalysisState("completed");
        setAnalysisPopoverOpen(true);
      } else {
        setAnalysisState("idle");
      }
    } catch {
      if (analysisAvailableRef.current && analysisTargetRef.current === targetKey) setAnalysisState("error");
    }
  };

  const openContextMenu = (clientX: number, clientY: number) => {
    if (!selected) onClearSelection();
    setAnalysisPopoverOpen(false);
    setSelectedText(selectedTextWithin(articleRef.current));
    setMenuPosition(subtitleContextMenuPosition(clientX, clientY));
  };

  return (
    <article
      ref={articleRef}
      data-subtitle-id={subtitle.id ?? undefined}
      data-popover-open={menuPosition !== null || analysisPopoverOpen ? "true" : undefined}
      className={`message-group source-${source} ${selected ? "subtitle-selected" : ""} ${focused ? "subtitle-search-focused" : ""}`}
      aria-selected={selected}
      aria-current={focused ? "true" : undefined}
      onContextMenu={(event) => {
        event.preventDefault();
        openContextMenu(event.clientX, event.clientY);
      }}
    >
      <div className="message-meta">
        {!mine && <MessageSourceIcon source={source} className="message-source-icon" chatboxLabel={t("chatbox.title")} />}
        {mine && <time>{timestamp(subtitle.created_at, locale, timeFormatPreference)}</time>}
        <span className="speaker-name">{source === "vrchat_chatbox" ? speaker?.display_name || t("live.speakerNumber", { number: (speaker?.index ?? 0) + 1 }) : source === "chatbox" ? playerName || t("chatbox.title") : mine ? playerName || t("live.microphoneMe") : speaker?.display_name || t("live.speakerOther")}</span>
        {source === "speaker" && speaker && !speaker.display_name && <span>{t(isAudioTrack(speaker) ? "live.trackNumber" : "live.speakerNumber", { number: speaker.index + 1 })}</span>}
        {!mine && <time>{timestamp(subtitle.created_at, locale, timeFormatPreference)}</time>}
        {source === "microphone" && <MessageSourceIcon source={source} className="message-source-icon" chatboxLabel={t("chatbox.title")} />}
        {source === "chatbox" && <MessageSourceIcon source={source} className="message-source-icon" chatboxLabel={t("chatbox.title")} />}
      </div>
      <div ref={bubbleRef} className="bubble">
        <p
          className="bubble-original"
          lang={contentLanguageTag(subtitle.language)}
          onMouseUp={(event) => {
            if (event.button === 0) {
              setAnalysisPopoverOpen(false);
              void onSelect(subtitle.text, origin);
            }
          }}
        >{subtitle.text}</p>
        {visibleTranslations.length > 0 && (
          <>
            <div className="bubble-translation-divider" aria-hidden="true" />
            {visibleTranslations.map((translation) => {
              const streaming = activePartials.some(
                (partial) => partial.target_language === translation.target_language,
              );
              const group = "source_group" in translation ? translation.source_group : undefined;
              return (
                <p
                  className={`bubble-translation ${streaming ? "streaming-translation" : ""}`}
                  lang={contentLanguageTag(translation.target_language)}
                  key={translation.target_language}
                >
                  {group && (
                    <small className="bubble-translation-group" data-tooltip={group.text}>
                      {t("live.sharedTranslation", { count: group.subtitle_ids.length })}
                    </small>
                  )}
                  {translation.text}
                  {streaming && <span className="streaming-ellipsis" aria-hidden="true">…</span>}
                </p>
              );
            })}
          </>
        )}
      </div>
      <div className="subtitle-actions">
        {analysisAvailable && analysisState === "analyzing" && (
          <span className="subtitle-analysis-feedback analyzing" role="status">
            <LoaderCircle className="spinning" size={13} />{t("live.contextMenu.analyzing")}
          </span>
        )}
        {analysisAvailable && analysisState === "completed" && analysisResult && (
          <button className="subtitle-analysis-feedback success" type="button" onClick={() => setAnalysisPopoverOpen(true)}>
            <Check size={13} />{t("live.contextMenu.analysisComplete")}
          </button>
        )}
        {analysisState === "error" && (selectionMode ? onAnalyzeSelection : onAnalyzeSentence) && (
          analysisError ? (
            <InlineAlert
              tone="error"
              compact
              className="subtitle-analysis-error"
              actionLabel={t("live.contextMenu.analysisRetry")}
              onAction={() => void analyzeSentence()}
            >
              {analysisError}
            </InlineAlert>
          ) : (
            <button
              className="subtitle-analysis-feedback error"
              type="button"
              onClick={() => void analyzeSentence()}
            >
              <Sparkles size={13} />{t("live.contextMenu.analysisRetry")}
            </button>
          )
        )}
      </div>
      {analysisPresence.mounted && analysisPresence.value && (
        <SubtitleAnalysisPopover
          anchorRef={bubbleRef}
          analysis={analysisPresence.value.analysis}
          closing={analysisPresence.closing}
          onOpenLearning={onOpenLearningItem ? () => onOpenLearningItem(analysisPresence.value!.itemId) : undefined}
          onClose={() => setAnalysisPopoverOpen(false)}
        />
      )}
      {menuPresence.mounted && menuPresence.value && (
        <SubtitleContextMenu
          position={menuPresence.value}
          closing={menuPresence.closing}
          selectedText={selectedText}
          translation={actionTranslation}
          translating={selectionMode ? false : translating}
          learningBusy={actionLearningBusy}
          learningCaptured={actionLearningCaptured}
          analyzing={analysisState === "analyzing"}
          analysisComplete={analysisState === "completed"}
          onCopySelection={() => void copyText(selectedText)}
          onCopyOriginal={() => copySubtitle("original")}
          onCopyTranslation={() => copySubtitle("translation")}
          onCopyBilingual={() => copySubtitle("bilingual")}
          onTranslate={!selectionMode && onTranslate && subtitle.id !== null ? () => onTranslate(subtitle.id!) : undefined}
          onAnalyze={(selectionMode ? onAnalyzeSelection : onAnalyzeSentence) ? () => void analyzeSentence() : undefined}
          onLearning={selectionMode
            ? (onAddLearningSelection || onOpenLearningSelection)
              ? () => {
                  if (actionLearningCaptured && onOpenLearningSelection) void onOpenLearningSelection(selection!);
                  else if (onAddLearningSelection) void onAddLearningSelection(selection!);
                }
              : undefined
            : subtitle.id !== null && (onAddLearning || onOpenLearning)
              ? () => {
                  if (actionLearningCaptured && onOpenLearning) void onOpenLearning(subtitle);
                  else if (onAddLearning) void onAddLearning(subtitle);
                }
              : undefined}
          selectionCount={selectionMode ? selection!.length : undefined}
          onClearSelection={selectionMode ? onClearSelection : undefined}
          onClose={() => setMenuPosition(null)}
        />
      )}
    </article>
  );
});

function selectedTextWithin(root: HTMLElement | null): string {
  const selection = window.getSelection();
  if (!root || !selection?.anchorNode || !selection.focusNode) return "";
  if (!root.contains(selection.anchorNode) || !root.contains(selection.focusNode)) return "";
  return selection.toString().trim();
}

function subtitleContextMenuPosition(clientX: number, clientY: number) {
  const width = 236;
  const expectedHeight = 330;
  const gap = 4;
  const side = window.innerHeight - clientY >= expectedHeight ? "below" : "above";
  return {
    top: side === "below" ? clientY + gap : clientY - gap,
    left: Math.max(8, Math.min(clientX + gap, window.innerWidth - width - 8)),
    side,
  } as const;
}
