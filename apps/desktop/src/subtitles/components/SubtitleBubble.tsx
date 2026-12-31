import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Check, LoaderCircle, PlusCircle, Sparkles, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { prefersReducedMotion } from "../../shared/app-motion";
import { extractSelectionPlainText } from "../../shared/lib/selection-text";
import { ankiApi } from "../../anki/api";
import { RubyText } from "../../ruby/RubyText";
import { resolveSubtitleRubyHint } from "../../ruby/ruby-store";
import { localizedError, timestamp } from "../../shared/app-utils";
import type { LookupOrigin } from "../../shared/protocol/lookup";
import { contentLanguageTag } from "../../shared/ui-language";
import { useTimeFormat } from "../../shared/useTimeFormat";
import { useTranslationPartials } from "../../core-client/realtime-state";
import { subtitleLearningKey, subtitleSelectionLearningKey } from "../../learning/learning";
import type { LearningTaskType, StreamingLearningAnalysis } from "../../learning/types";
import {
  buildBreakdownAnkiCards,
  buildInlineBreakdown,
  resolveBreakdownHover,
  selectedNativeIdsForBreakdown,
  toggleBreakdownSelection,
  type InlineHoverTarget,
} from "../inline-breakdown";
import {
  subtitleCopyText,
  subtitleSelectionCopyText,
  type SubtitleCopyMode,
  type SubtitleQuickAnalysis,
} from "../subtitle-actions";
import type { Subtitle } from "../types";
import { useSpeakerIdentity } from "../speaker-state";
import { isAudioTrack, isOtherPlayerSource } from "../player-history";
import { useAnimatedPresence } from "../../shared/hooks/use-animated-presence";
import { useBusyMinWidth } from "../../shared/hooks/use-busy-min-width";
import { SubtitleAnalysisPopover } from "./SubtitleAnalysisPopover";
import { SubtitleContextMenu, type ContextMenuPosition } from "./SubtitleContextMenu";
import { SubtitleWordTooltip, type TooltipAnchorRect } from "./SubtitleWordTooltip";
import { useBubbleLongPress } from "./useBubbleLongPress";
import { MessageSourceIcon } from "./MessageSourceIcon";
import { InlineAlert } from "../../shared/ui/InlineAlert";

type SubtitleSource = NonNullable<Subtitle["source"]>;

export const SubtitleBubble = memo(function SubtitleBubble({
  subtitle,
  playerName,
  focused,
  selected,
  selection,
  analysis,
  analysisPopoverOpen = false,
  streamingAnalysis,
  ankiEnabled = false,
  onClearSelection,
  onSelect,
  onTranslate,
  onAddLearning,
  onOpenLearning,
  onAnalyzeSentence,
  onAddLearningSelection,
  onOpenLearningSelection,
  onAnalyzeSelection,
  onReanalyzeQuickAnalysis,
  onCancelQuickAnalysis,
  onOpenQuickAnalysis,
  onCloseQuickAnalysis,
  onDismissQuickAnalysis,
  onOpenLearningItem,
  onCopyFeedback,
  translating = false,
  watchTranslationPartials = true,
  learningBusy = false,
  learningCaptured = false,
  selectionLearningBusy = false,
  selectionLearningCaptured = false,
  rowRef,
  dataIndex,
}: {
  subtitle: Subtitle;
  playerName?: string;
  focused: boolean;
  selected: boolean;
  selection: Subtitle[] | null;
  analysis?: SubtitleQuickAnalysis;
  analysisPopoverOpen?: boolean;
  streamingAnalysis?: StreamingLearningAnalysis;
  ankiEnabled?: boolean;
  onClearSelection: () => void;
  onSelect: (context: string, origin?: LookupOrigin) => Promise<void>;
  onTranslate?: (subtitleId: number) => void;
  onAddLearning?: (subtitle: Subtitle) => Promise<unknown>;
  onOpenLearning?: (subtitle: Subtitle) => Promise<unknown>;
  onAnalyzeSentence?: (subtitle: Subtitle, options?: { taskType?: LearningTaskType; force?: boolean; openPopover?: boolean; nativeText?: string | null }) => Promise<unknown>;
  onAddLearningSelection?: (subtitles: Subtitle[]) => Promise<unknown>;
  onOpenLearningSelection?: (subtitles: Subtitle[]) => Promise<unknown>;
  onAnalyzeSelection?: (subtitles: Subtitle[], anchorSubtitleId: number | null, options?: { taskType?: LearningTaskType; force?: boolean; openPopover?: boolean }) => Promise<unknown>;
  onReanalyzeQuickAnalysis?: (key: string, taskType?: LearningTaskType) => Promise<unknown>;
  onCancelQuickAnalysis?: (key: string) => void;
  onOpenQuickAnalysis?: (key: string) => void;
  onCloseQuickAnalysis?: () => void;
  onDismissQuickAnalysis?: (key: string) => void;
  onOpenLearningItem?: (itemId: number) => void;
  onCopyFeedback: (tone: "success" | "error", text: string) => void;
  translating?: boolean;
  watchTranslationPartials?: boolean;
  learningBusy?: boolean;
  learningCaptured?: boolean;
  selectionLearningBusy?: boolean;
  selectionLearningCaptured?: boolean;
  rowRef?: (node: HTMLElement | null) => void;
  dataIndex?: number;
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
  const singleTranslationText = completedTranslation && !completedTranslation.source_group
    ? completedTranslation.text
    : null;
  const actionLearningBusy = selectionMode ? selectionLearningBusy : learningBusy;
  const actionLearningCaptured = selectionMode ? selectionLearningCaptured : learningCaptured;
  const singleSubtitleKey = subtitleLearningKey(subtitle);
  const actionTargetKey = selectionMode
    ? subtitleSelectionLearningKey(selection!.flatMap((item) => item.id === null ? [] : [item.id]))
    : singleSubtitleKey;
  const articleRef = useRef<HTMLElement>(null);
  const bubbleRef = useRef<HTMLDivElement>(null);
  const prevBubbleHeightRef = useRef<number | null>(null);
  const prevTokenLayoutKeyRef = useRef<string | null>(null);
  const heightAnimationRef = useRef<Animation | null>(null);
  const [menuPosition, setMenuPosition] = useState<ContextMenuPosition | null>(null);
  const [selectedText, setSelectedText] = useState("");
  const [hoveredWord, setHoveredWord] = useState<(InlineHoverTarget & { rect: TooltipAnchorRect }) | null>(null);
  const [selectedSegmentIds, setSelectedSegmentIds] = useState<Set<number>>(() => new Set());
  const [sentSegmentIds, setSentSegmentIds] = useState<Set<number>>(() => new Set());
  const [ankiSending, setAnkiSending] = useState(false);
  const ankiButtonLock = useBusyMinWidth(ankiSending);
  const [ankiError, setAnkiError] = useState("");
  const analysisAvailable = Boolean(selectionMode ? onAnalyzeSelection : onAnalyzeSentence);
  const targetAnalysis = analysis?.key === actionTargetKey ? analysis : undefined;
  const singleAnalysis = analysis?.key === singleSubtitleKey ? analysis : undefined;
  const analyzingTarget = targetAnalysis?.status === "analyzing";
  const analyzingTask = analyzingTarget ? targetAnalysis?.taskType ?? null : null;
  const completedSentenceAnalysis = targetAnalysis?.status === "completed" && targetAnalysis.taskType === "sentence_analysis";
  const breakdownComplete = Boolean(targetAnalysis?.inlineBreakdownReady);
  const inlineBreakdown = useMemo(() => {
    const segments = singleAnalysis?.inlineSegments;
    if (!segments?.length) return null;
    return buildInlineBreakdown(subtitle.text, segments, singleTranslationText, singleAnalysis?.alignment);
  }, [singleAnalysis?.alignment, singleAnalysis?.inlineSegments, singleTranslationText, subtitle.text]);
  const tokenLayoutKey = `${Boolean(inlineBreakdown)}:${Boolean(inlineBreakdown?.translationRuns)}`;
  const hoverState = useMemo(
    () => (hoveredWord && inlineBreakdown ? resolveBreakdownHover(hoveredWord, inlineBreakdown) : null),
    [hoveredWord, inlineBreakdown],
  );
  const selectedNativeIds = useMemo(
    () => (inlineBreakdown && selectedSegmentIds.size > 0
      ? selectedNativeIdsForBreakdown(selectedSegmentIds, inlineBreakdown)
      : null),
    [inlineBreakdown, selectedSegmentIds],
  );
  const analysisPresence = useAnimatedPresence(
    analysisPopoverOpen && analysis ? analysis : null,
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
    translationLanguage: completedTranslation?.source_group
      ? null
      : visibleTranslations[0]?.target_language ?? null,
  };

  useEffect(() => {
    setMenuPosition(null);
  }, [actionTargetKey]);

  const hasTargetAnalysis = Boolean(targetAnalysis);

  useLayoutEffect(() => {
    if (!hasTargetAnalysis && prevTokenLayoutKeyRef.current === null) {
      prevTokenLayoutKeyRef.current = tokenLayoutKey;
      return;
    }
    const bubble = bubbleRef.current;
    if (!bubble) return;
    const nextHeight = bubble.getBoundingClientRect().height;
    const prevKey = prevTokenLayoutKeyRef.current;
    const prevHeight = prevBubbleHeightRef.current;
    prevTokenLayoutKeyRef.current = tokenLayoutKey;
    prevBubbleHeightRef.current = nextHeight;

    if (
      prevKey === null
      || prevKey === tokenLayoutKey
      || prevHeight === null
      || Math.abs(nextHeight - prevHeight) < 1
      || prefersReducedMotion()
      || typeof bubble.animate !== "function"
    ) {
      return;
    }

    heightAnimationRef.current?.cancel();
    const animation = bubble.animate(
      [
        { height: `${prevHeight}px`, overflow: "hidden" },
        { height: `${nextHeight}px`, overflow: "hidden" },
      ],
      {
        duration: 380,
        easing: "cubic-bezier(0.22, 1, 0.36, 1)",
      },
    );
    heightAnimationRef.current = animation;
    animation.onfinish = () => {
      if (heightAnimationRef.current === animation) {
        heightAnimationRef.current = null;
      }
    };
  }, [tokenLayoutKey, hasTargetAnalysis]);

  useEffect(() => () => {
    heightAnimationRef.current?.cancel();
  }, []);

  useEffect(() => {
    setSelectedSegmentIds(new Set());
    setSentSegmentIds(new Set());
    setAnkiError("");
  }, [singleAnalysis?.inlineSegments]);

  useEffect(() => {
    if (!inlineBreakdown || analysisPopoverOpen || menuPosition !== null) {
      setHoveredWord(null);
    }
  }, [analysisPopoverOpen, inlineBreakdown, menuPosition]);

  useEffect(() => {
    if (!hoveredWord) return;
    const clearHover = () => setHoveredWord(null);
    window.addEventListener("scroll", clearHover, { capture: true, passive: true });
    return () => window.removeEventListener("scroll", clearHover, true);
  }, [hoveredWord]);

  useEffect(() => {
    if (selectedSegmentIds.size === 0 || analysisPopoverOpen || menuPosition !== null) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setSelectedSegmentIds(new Set());
        setAnkiError("");
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [analysisPopoverOpen, menuPosition, selectedSegmentIds.size]);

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

  const triggerAnalysis = (force = false, options?: { openPopover?: boolean }) => {
    const openPopover = options?.openPopover ?? true;
    if (selectionMode) {
      void onAnalyzeSelection?.(selection!, subtitle.id, { force, openPopover });
      return;
    }
    void onAnalyzeSentence?.(subtitle, {
      taskType: "sentence_analysis",
      nativeText: singleTranslationText,
      openPopover,
      force,
    });
  };

  const triggerBreakdown = () => {
    if (selectionMode || !onAnalyzeSentence) return;
    void onAnalyzeSentence(subtitle, {
      taskType: "word_for_word_breakdown",
      nativeText: singleTranslationText,
      openPopover: false,
      force: breakdownComplete,
    });
  };

  const longPress = useBubbleLongPress({
    enabled: !selectionMode && Boolean(onAnalyzeSentence) && !analyzingTarget && menuPosition === null,
    secondaryEnabled: analysisAvailable && !analyzingTarget && menuPosition === null,
    bubbleRef,
    mine,
    onTrigger: () => {
      if (bubbleRef.current) {
        prevBubbleHeightRef.current = bubbleRef.current.getBoundingClientRect().height;
      }
      triggerBreakdown();
    },
    onSecondaryTrigger: () => {
      if (!selected) onClearSelection();
      setHoveredWord(null);
      if (bubbleRef.current) {
        prevBubbleHeightRef.current = bubbleRef.current.getBoundingClientRect().height;
      }
      triggerAnalysis(completedSentenceAnalysis, { openPopover: false });
    },
    onDeferredContextMenu: (clientX, clientY) => {
      openContextMenu(clientX, clientY);
    },
  });

  const handleWordClick = (target: InlineHoverTarget) => {
    if (longPress.consumeSuppressedClick()) return;
    if (!ankiEnabled || !inlineBreakdown || ankiSending) return;
    if (extractSelectionPlainText(window.getSelection())) return;
    setAnkiError("");
    setSelectedSegmentIds((current) => toggleBreakdownSelection(current, target, inlineBreakdown));
  };

  const clearWordSelection = () => {
    if (ankiSending) return;
    setSelectedSegmentIds(new Set());
    setAnkiError("");
  };

  const dismissAnalysis = (key: string) => {
    if (ankiSending || !onDismissQuickAnalysis) return;
    if (bubbleRef.current) {
      prevBubbleHeightRef.current = bubbleRef.current.getBoundingClientRect().height;
    }
    setHoveredWord(null);
    setSelectedSegmentIds(new Set());
    setSentSegmentIds(new Set());
    setAnkiError("");
    onDismissQuickAnalysis(key);
  };

  const sendSelectedToAnki = async () => {
    if (!ankiEnabled || !inlineBreakdown || ankiSending || selectedSegmentIds.size === 0) return;
    const cards = buildBreakdownAnkiCards(selectedSegmentIds, inlineBreakdown, {
      originalText: subtitle.text,
      translationText: singleTranslationText,
      language: subtitle.language,
      labels: {
        definition: t("anki.card.definition"),
        context: t("anki.card.context"),
      },
    });
    if (cards.length === 0) return;

    setAnkiSending(true);
    setAnkiError("");
    const succeededIds: number[] = [];
    try {
      for (const entry of cards) {
        await ankiApi.createCard(entry.card);
        succeededIds.push(entry.segmentId);
      }
      onCopyFeedback("success", t("live.contextMenu.sentWordsToAnki", { count: succeededIds.length }));
    } catch (reason) {
      setAnkiError(localizedError(reason, t, "errors.anki.createCard"));
    } finally {
      if (succeededIds.length > 0) {
        setSentSegmentIds((current) => {
          const next = new Set(current);
          for (const id of succeededIds) next.add(id);
          return next;
        });
        setSelectedSegmentIds((current) => {
          const next = new Set(current);
          for (const id of succeededIds) next.delete(id);
          return next;
        });
      }
      setAnkiSending(false);
    }
  };

  const openContextMenu = (clientX: number, clientY: number) => {
    if (!selected) onClearSelection();
    if (analysisPopoverOpen) onCloseQuickAnalysis?.();
    longPress.cancel();
    if (bubbleRef.current) {
      prevBubbleHeightRef.current = bubbleRef.current.getBoundingClientRect().height;
    }
    setHoveredWord(null);
    setSelectedText(selectedTextWithin(articleRef.current));
    setMenuPosition({ x: clientX, y: clientY });
  };

  const wordHoverAnchor = (target: HTMLElement): TooltipAnchorRect => {
    const frame = target.querySelector<HTMLElement>(".bubble-word-frame") ?? target;
    const frameRect = frame.getBoundingClientRect();
    let top = frameRect.top;
    for (const rt of target.querySelectorAll("rt")) {
      const rtTop = rt.getBoundingClientRect().top;
      if (rtTop < top) top = rtTop;
    }
    return { top, bottom: frameRect.bottom, left: frameRect.left, width: frameRect.width };
  };

  const handleBubbleWordClick = (event: { target: EventTarget | null }) => {
    const token = event.target instanceof Element
      ? event.target.closest<HTMLElement>(".bubble-word-token[data-word-side]")
      : null;
    if (!token) return;
    const id = Number(token.dataset.wordId);
    if (!Number.isFinite(id)) return;
    if (token.dataset.wordSide === "original") {
      handleWordClick({ side: "original", segmentId: id });
    } else if (token.dataset.wordSide === "translation") {
      handleWordClick({ side: "translation", nativeId: id });
    }
  };

  const handleBubbleWordOver = (event: { target: EventTarget | null; relatedTarget: EventTarget | null }) => {
    const token = event.target instanceof Element
      ? event.target.closest<HTMLElement>(".bubble-word-token[data-word-side]")
      : null;
    if (!token) {
      if (hoveredWord !== null) setHoveredWord(null);
      return;
    }
    if (event.relatedTarget instanceof Node && token.contains(event.relatedTarget)) {
      return;
    }
    const id = Number(token.dataset.wordId);
    if (!Number.isFinite(id)) return;
    if (token.dataset.wordSide === "original") {
      setHoveredWord({ side: "original", segmentId: id, rect: wordHoverAnchor(token) });
    } else if (token.dataset.wordSide === "translation") {
      setHoveredWord({ side: "translation", nativeId: id, rect: wordHoverAnchor(token) });
    }
  };

  const handleBubbleWordOut = (event: { target: EventTarget | null; relatedTarget: EventTarget | null }) => {
    const token = event.target instanceof Element
      ? event.target.closest<HTMLElement>(".bubble-word-token[data-word-side]")
      : null;
    if (!token) return;
    const nextToken = event.relatedTarget instanceof Element
      ? event.relatedTarget.closest<HTMLElement>(".bubble-word-token[data-word-side]")
      : null;
    if (nextToken === token) return;
    if (!nextToken) setHoveredWord(null);
  };

  const showWordTooltip = Boolean(
    hoveredWord
    && hoverState
    && hoverState.tooltipSegments.length > 0
    && !analysisPopoverOpen
    && menuPosition === null,
  );
  const showActionsBar = Boolean(analysis || (ankiEnabled && selectedSegmentIds.size > 0) || ankiError);
  const actionsSnapshot = useMemo(() => (
    showActionsBar
      ? {
          analysis,
          ankiError,
          selectedCount: ankiEnabled ? selectedSegmentIds.size : 0,
        }
      : null
  ), [analysis, ankiEnabled, ankiError, selectedSegmentIds.size, showActionsBar]);
  const actionsPresence = useAnimatedPresence(actionsSnapshot, 180);
  const originalRubyHint = useMemo(
    () => resolveSubtitleRubyHint(source, subtitle.translations),
    [source, subtitle.translations],
  );

  const setArticleElement = useCallback((node: HTMLElement | null) => {
    articleRef.current = node;
    rowRef?.(node);
  }, [rowRef]);

  return (
    <article
      ref={setArticleElement}
      data-index={dataIndex}
      data-subtitle-id={subtitle.id ?? undefined}
      data-popover-open={menuPosition !== null || analysisPopoverOpen ? "true" : undefined}
      className={`message-group source-${source} ${selected ? "subtitle-selected" : ""} ${focused ? "subtitle-search-focused" : ""}`}
      aria-selected={selected}
      aria-current={focused ? "true" : undefined}
      onContextMenu={(event) => {
        event.preventDefault();
        if (longPress.handleContextMenu(event.clientX, event.clientY)) return;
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
      <div
        ref={bubbleRef}
        className="bubble"
        onPointerDown={longPress.onPointerDown}
        onClick={inlineBreakdown ? handleBubbleWordClick : undefined}
        onMouseOver={inlineBreakdown ? handleBubbleWordOver : undefined}
        onMouseOut={inlineBreakdown ? handleBubbleWordOut : undefined}
        onMouseDown={() => setHoveredWord(null)}
        onMouseLeave={() => setHoveredWord(null)}
      >
        {longPress.ring && (
          <svg
            className={`bubble-long-press-ring is-${longPress.ring.phase}`}
            data-action={longPress.ring.action}
            viewBox={`0 0 ${longPress.ring.width} ${longPress.ring.height}`}
            aria-hidden="true"
          >
            <path
              ref={longPress.pathRef}
              d={longPress.ring.path}
              pathLength={1}
              strokeDasharray="1 2"
              strokeDashoffset={1}
              style={{ opacity: 0 }}
            />
          </svg>
        )}
        <p
          className="bubble-original"
          lang={contentLanguageTag(subtitle.language)}
          onMouseUp={(event) => {
            if (event.button === 0) {
              if (analysisPopoverOpen) onCloseQuickAnalysis?.();
              void onSelect(subtitle.text, origin);
            }
          }}
        >
          {inlineBreakdown
            ? inlineBreakdown.originalRuns.map((run, runIndex) => {
                if (run.kind === "text") {
                  return (
                    <RubyText
                      key={`txt-${runIndex}`}
                      text={run.text}
                      language={subtitle.language}
                      languageHint={originalRubyHint}
                    />
                  );
                }
                const isSelectedWord = selectedSegmentIds.has(run.id);
                const isSentWord = !isSelectedWord && sentSegmentIds.has(run.id);
                const isHovered = Boolean(hoverState?.hoveredOriginalIds.has(run.id));
                const isAligned = !isHovered && Boolean(hoverState?.alignedOriginalIds.has(run.id));
                const tokenStyle = {
                  "--token-enter-delay": `${Math.min(run.id, 16) * 32}ms`,
                } as CSSProperties;
                return (
                  <span
                    key={`seg-${run.id}`}
                    data-word-side="original"
                    data-word-id={run.id}
                    style={tokenStyle}
                    className={`bubble-word-token${ankiEnabled ? " is-selectable" : ""}${isSelectedWord ? " is-selected" : ""}${isSentWord ? " is-sent" : ""}${isHovered ? " is-hovered" : ""}${isAligned ? " is-aligned-hover" : ""}`}
                  >
                    <span className="bubble-word-frame">
                      <RubyText
                        text={run.text}
                        language={subtitle.language}
                        languageHint={originalRubyHint}
                        overrideReading={run.segment.reading}
                      />
                    </span>
                  </span>
                );
              })
            : (
                <RubyText
                  text={subtitle.text}
                  language={subtitle.language}
                  languageHint={originalRubyHint}
                />
              )}
        </p>
        {visibleTranslations.length > 0 && (
          <>
            <div className="bubble-translation-divider" aria-hidden="true" />
            {visibleTranslations.map((translation) => {
              const streaming = activePartials.some(
                (partial) => partial.target_language === translation.target_language,
              );
              const group = "source_group" in translation ? translation.source_group : undefined;
              const useAlignedRuns = !group
                && !streaming
                && Boolean(inlineBreakdown?.translationRuns)
                && translation.target_language === completedTranslation?.target_language
                && translation.text === singleTranslationText;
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
                  {useAlignedRuns
                    ? inlineBreakdown!.translationRuns!.map((run, runIndex) => {
                        if (run.kind === "text") {
                          return (
                            <RubyText
                              key={`nat-txt-${runIndex}`}
                              text={run.text}
                              language={translation.target_language}
                            />
                          );
                        }
                        const isSelectedWord = Boolean(selectedNativeIds?.has(run.tokenId));
                        const isHovered = Boolean(hoverState?.hoveredNativeIds.has(run.tokenId));
                        const isAligned = !isHovered && Boolean(hoverState?.alignedNativeIds.has(run.tokenId));
                        const tokenStyle = {
                          "--token-enter-delay": `${Math.min(run.tokenId, 16) * 26}ms`,
                        } as CSSProperties;
                        return (
                          <span
                            key={`nat-${run.tokenId}`}
                            data-word-side="translation"
                            data-word-id={run.tokenId}
                            style={tokenStyle}
                            className={`bubble-word-token${ankiEnabled ? " is-selectable" : ""}${isSelectedWord ? " is-selected" : ""}${isHovered ? " is-hovered" : ""}${isAligned ? " is-aligned-hover" : ""}`}
                          >
                            <span className="bubble-word-frame">
                              <RubyText
                                text={run.text}
                                language={translation.target_language}
                              />
                            </span>
                          </span>
                        );
                      })
                    : (
                        <RubyText
                          text={translation.text}
                          language={translation.target_language}
                          streaming={streaming}
                        />
                      )}
                  {streaming && <span className="streaming-ellipsis" aria-hidden="true">…</span>}
                </p>
              );
            })}
          </>
        )}
      </div>
      {actionsPresence.mounted && actionsPresence.value && (
        <div className={`subtitle-actions-reveal${actionsPresence.closing ? " closing" : ""}`}>
          <div className="subtitle-actions-clip">
            <div className="subtitle-actions">
              {actionsPresence.value.analysis?.status === "analyzing" && (
                <>
                  <button
                    key="analyzing"
                    className="subtitle-analysis-feedback analyzing"
                    type="button"
                    onClick={() => onOpenQuickAnalysis?.(actionsPresence.value!.analysis!.key)}
                  >
                    <LoaderCircle className="spinning" size={13} />{t("live.contextMenu.analyzing")}
                  </button>
                  {onCancelQuickAnalysis && (
                    <button
                      key="analyzing-cancel"
                      className="subtitle-analysis-cancel"
                      type="button"
                      onClick={() => onCancelQuickAnalysis(actionsPresence.value!.analysis!.key)}
                    >
                      {t("common.cancel")}
                    </button>
                  )}
                </>
              )}
              {actionsPresence.value.analysis?.status === "completed" && (
                <>
                  <button
                    key="completed"
                    className="subtitle-analysis-feedback success"
                    type="button"
                    onClick={() => onOpenQuickAnalysis?.(actionsPresence.value!.analysis!.key)}
                  >
                    <Check size={13} />{t("live.contextMenu.analysisComplete")}
                  </button>
                  {onDismissQuickAnalysis && (
                    <button
                      key="completed-exit"
                      className="subtitle-analysis-cancel"
                      type="button"
                      disabled={ankiSending}
                      onClick={() => dismissAnalysis(actionsPresence.value!.analysis!.key)}
                    >
                      <X size={12} aria-hidden="true" />{t("live.contextMenu.exitAnalysis")}
                    </button>
                  )}
                </>
              )}
              {actionsPresence.value.analysis?.status === "error" && (
                actionsPresence.value.analysis.error ? (
                  <InlineAlert
                    key="error-alert"
                    tone="error"
                    compact
                    className="subtitle-analysis-error"
                    actionLabel={t("live.contextMenu.analysisRetry")}
                    onAction={() => void onReanalyzeQuickAnalysis?.(
                      actionsPresence.value!.analysis!.key,
                      actionsPresence.value!.analysis!.taskType,
                    )}
                    onClose={onDismissQuickAnalysis
                      ? () => dismissAnalysis(actionsPresence.value!.analysis!.key)
                      : undefined}
                  >
                    {actionsPresence.value.analysis.error}
                  </InlineAlert>
                ) : (
                  <>
                    <button
                      key="error"
                      className="subtitle-analysis-feedback error"
                      type="button"
                      onClick={() => void onReanalyzeQuickAnalysis?.(
                        actionsPresence.value!.analysis!.key,
                        actionsPresence.value!.analysis!.taskType,
                      )}
                    >
                      <Sparkles size={13} />{t("live.contextMenu.analysisRetry")}
                    </button>
                    {onDismissQuickAnalysis && (
                      <button
                        key="error-exit"
                        className="subtitle-analysis-cancel"
                        type="button"
                        disabled={ankiSending}
                        onClick={() => dismissAnalysis(actionsPresence.value!.analysis!.key)}
                      >
                        <X size={12} aria-hidden="true" />{t("live.contextMenu.exitAnalysis")}
                      </button>
                    )}
                  </>
                )
              )}
              {actionsPresence.value.selectedCount > 0 && (
                <>
                  <button
                    ref={ankiButtonLock.ref}
                    style={ankiButtonLock.minWidthStyle}
                    className="subtitle-anki-send"
                    type="button"
                    aria-busy={ankiSending || undefined}
                    disabled={ankiSending}
                    onClick={() => void sendSelectedToAnki()}
                  >
                    {ankiSending
                      ? <><LoaderCircle className="spinning" size={13} />{t("dictionary.anki.adding")}</>
                      : <><PlusCircle size={13} />{t("live.contextMenu.sendWordsToAnki", { count: actionsPresence.value.selectedCount })}</>}
                  </button>
                  <button
                    className="subtitle-analysis-cancel"
                    type="button"
                    disabled={ankiSending}
                    onClick={clearWordSelection}
                  >
                    {t("live.contextMenu.clearSelection")}
                  </button>
                </>
              )}
              {actionsPresence.value.ankiError && (
                <InlineAlert
                  tone="error"
                  compact
                  className="subtitle-analysis-error"
                  actionLabel={ankiEnabled && actionsPresence.value.selectedCount > 0 ? t("dictionary.anki.retry") : undefined}
                  onAction={ankiEnabled && actionsPresence.value.selectedCount > 0 ? () => void sendSelectedToAnki() : undefined}
                  onClose={() => setAnkiError("")}
                >
                  {actionsPresence.value.ankiError}
                </InlineAlert>
              )}
            </div>
          </div>
        </div>
      )}
      {showWordTooltip && (
        <SubtitleWordTooltip
          anchorRect={hoveredWord!.rect}
          segments={hoverState!.tooltipSegments}
        />
      )}
      {analysisPresence.mounted && analysisPresence.value && (
        <SubtitleAnalysisPopover
          anchorRef={bubbleRef}
          entry={analysisPresence.value}
          streaming={streamingAnalysis}
          closing={analysisPresence.closing}
          onReanalyze={onReanalyzeQuickAnalysis
            ? (taskType) => void onReanalyzeQuickAnalysis(analysisPresence.value!.key, taskType)
            : undefined}
          onCancel={onCancelQuickAnalysis
            ? () => onCancelQuickAnalysis(analysisPresence.value!.key)
            : undefined}
          onOpenLearning={onOpenLearningItem}
          onClose={() => onCloseQuickAnalysis?.()}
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
          analyzing={analyzingTarget}
          analyzingTask={analyzingTask}
          analysisComplete={completedSentenceAnalysis}
          onCopySelection={() => void copyText(selectedText)}
          onCopyOriginal={() => copySubtitle("original")}
          onCopyTranslation={() => copySubtitle("translation")}
          onCopyBilingual={() => copySubtitle("bilingual")}
          onTranslate={!selectionMode && onTranslate && subtitle.id !== null ? () => onTranslate(subtitle.id!) : undefined}
          onAnalyze={analysisAvailable ? () => triggerAnalysis(completedSentenceAnalysis) : undefined}
          onBreakdown={!selectionMode && onAnalyzeSentence ? triggerBreakdown : undefined}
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
  return extractSelectionPlainText(window.getSelection(), root);
}
