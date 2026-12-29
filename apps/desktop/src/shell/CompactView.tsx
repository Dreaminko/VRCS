import { useTranslation } from "react-i18next";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type Ref } from "react";
import { Lock, LockOpen, Maximize2, MessageSquare, Mic, Minus, Pin, PinOff, Plus, Radar, ScrollText, Square, Users, X } from "lucide-react";

import type { LookupOrigin, SelectionTarget } from "../shared/protocol/lookup";
import type { LiveTranscription } from "../capture/types";
import { useLivePartials } from "../core-client/realtime-state";
import type { SpeakerIdentity, Subtitle } from "../subtitles/types";
import { contentLanguageTag } from "../shared/ui-language";
import { useSpeakerIdentity } from "../subtitles/speaker-state";
import { livePartialVisible, subtitleVisible } from "../subtitles/player-history";
import { MessageSourceIcon } from "../subtitles/components/MessageSourceIcon";
import { selectPlayerHistory, selectPlayerPreviews } from "./player-previews";
import { COMPACT_WINDOW_SIZE, compactLivePreview, type CompactDisplayMode } from "./compact-mode";
import { useBatchedPreview } from "../shared/hooks/streaming-preview";
import { useDocumentHidden } from "../shared/hooks/use-document-hidden";
import { useDropdownMenuMotion } from "../shared/hooks/use-dropdown-menu-motion";
import { COMPACT_FONT_SIZE, normalizeCompactFontSize, playerCaptionMinimumHeight, type CompactTextBudget } from "./compact-layout";
import { useCompactLayout, type CompactGroup } from "./useCompactLayout";
import { CompactBackgroundControls, CompactWindowIcon } from "./CompactBackgroundControls";
import { RubyText } from "../ruby/RubyText";
import { shouldReserveRubyLine, useRubyConfig } from "../ruby/ruby-store";

const EMPTY_PREVIEWS: LiveTranscription[] = [];
const EMPTY_FILTER: readonly string[] = [];
const compactResizeCallbacks = new Map<Element, () => void>();
let sharedCompactResizeObserver: ResizeObserver | null = null;

function observeCompactElementResize(element: Element, onResize: () => void): () => void {
  if (typeof ResizeObserver === "undefined") return () => undefined;
  if (!sharedCompactResizeObserver) {
    sharedCompactResizeObserver = new ResizeObserver((entries) => {
      for (const entry of entries) {
        compactResizeCallbacks.get(entry.target)?.();
      }
    });
  }
  compactResizeCallbacks.set(element, onResize);
  sharedCompactResizeObserver.observe(element);
  return () => {
    compactResizeCallbacks.delete(element);
    sharedCompactResizeObserver?.unobserve(element);
    if (compactResizeCallbacks.size === 0) {
      sharedCompactResizeObserver?.disconnect();
      sharedCompactResizeObserver = null;
    }
  };
}

export function CompactView({ transparentBackground, onToggleBackground, backgroundOpacity, onBackgroundOpacityChange, fontSize, onFontSizeChange, locked = false, lockShortcut, onToggleLock, alwaysOnTop = true, alwaysOnTopDisabled = false, onToggleAlwaysOnTop, subtitles, subtitleHistory, playerName, selectionTarget, playerLimit, displayMode, onToggleDisplayMode, hiddenTracks = EMPTY_FILTER, hiddenSourceLanguages = EMPTY_FILTER, onCaptionHeight, running, vrchatMuted, captureDisabled, captureReason, networkCaptureVisible = false, networkCaptureRunning = false, networkCaptureDisabled = false, onNetworkCapture, chatboxOpen, chatboxDisabled, chatboxButtonRef, onChatbox, onSelect, onCapture, onRestore, onClose, onResize }: {
  transparentBackground: boolean;
  onToggleBackground: () => void;
  backgroundOpacity: number;
  onBackgroundOpacityChange: (value: number) => void;
  fontSize: number;
  onFontSizeChange: (size: number) => void;
  locked?: boolean;
  lockShortcut?: string | null;
  onToggleLock?: () => void;
  alwaysOnTop?: boolean;
  alwaysOnTopDisabled?: boolean;
  onToggleAlwaysOnTop?: () => void;
  subtitles: Subtitle[];
  subtitleHistory: Subtitle[];
  playerName?: string;
  selectionTarget: SelectionTarget | null;
  playerLimit?: number;
  displayMode?: CompactDisplayMode;
  onToggleDisplayMode?: () => void;
  hiddenTracks?: readonly string[];
  hiddenSourceLanguages?: readonly string[];
  onCaptionHeight?: (minimum: number) => Promise<void> | void;
  running: boolean;
  vrchatMuted: boolean;
  captureDisabled: boolean;
  captureReason?: string | null;
  networkCaptureVisible?: boolean;
  networkCaptureRunning?: boolean;
  networkCaptureDisabled?: boolean;
  onNetworkCapture?: () => void;
  chatboxOpen?: boolean;
  chatboxDisabled?: boolean;
  chatboxButtonRef?: Ref<HTMLButtonElement>;
  onChatbox?: () => void;
  onSelect: (context: string, origin?: LookupOrigin) => Promise<void>;
  onCapture: () => void;
  onRestore: () => void;
  onClose: () => void;
  onResize: () => void;
}) {
  const { t } = useTranslation();
  const stackRef = useRef<HTMLDivElement>(null);
  const rubyConfig = useRubyConfig();
  const compactRubyEnabled = rubyConfig.enabled && rubyConfig.languages.ja.enabled && rubyConfig.surfaces.compact;
  const jaScript = rubyConfig.languages.ja.script;
  const reserveOriginalClass = (group: CompactGroup) =>
    compactRubyEnabled && shouldReserveRubyLine(group.text, jaScript, group.language, group.languageHint)
      ? "compact-original compact-ruby-line"
      : "compact-original";
  const reserveTranslationClass = (group: CompactGroup) =>
    compactRubyEnabled && shouldReserveRubyLine(group.translation, jaScript, group.targetLanguage)
      ? "compact-translation compact-ruby-line"
      : "compact-translation";
  const perPlayerEnabled = playerLimit !== undefined;
  const fixedPlayerMode = perPlayerEnabled && (displayMode ?? "fixed") === "fixed";
  const scrollPlayerMode = perPlayerEnabled && !fixedPlayerMode;
  const documentHidden = useDocumentHidden();
  const microphonePartials = useLivePartials("microphone", !documentHidden);
  const speakerPartials = useLivePartials("speaker", !documentHidden);
  const previews = useMemo(() => selectPlayerPreviews(
    speakerPartials.map(partial => compactLivePreview(partial, subtitleHistory)!)
      .filter(partial => livePartialVisible(partial, hiddenTracks, hiddenSourceLanguages)),
    microphonePartials.map(partial => compactLivePreview(partial, subtitleHistory)!), playerLimit, scrollPlayerMode),
    [speakerPartials, microphonePartials, playerLimit, scrollPlayerMode, subtitleHistory, hiddenTracks, hiddenSourceLanguages]);
  const batched = useBatchedPreview(previews, "compact-previews", previews.some(partial => partial.utterance_id.includes("qwen-preview-"))) ?? EMPTY_PREVIEWS;
  // A hidden/currently filtered lane must disappear immediately, even while a
  // previous Qwen snapshot is waiting for its next display batch.
  const visiblePreviews = useMemo(() => batched.filter(partial => previews.some(current =>
    current.source === partial.source && current.utterance_id === partial.utterance_id)), [batched, previews]);
  const visibleSubtitles = useMemo(() => {
    const filtered = subtitles.filter(subtitle => subtitleVisible(subtitle, hiddenTracks, hiddenSourceLanguages));
    return fixedPlayerMode ? selectPlayerHistory(filtered, previews, playerLimit) : filtered;
  }, [subtitles, previews, playerLimit, fixedPlayerMode, hiddenTracks, hiddenSourceLanguages]);
  const layout = useCompactLayout({
    subtitles: visibleSubtitles,
    previews: visiblePreviews,
    fontSize,
    selectionTarget,
    transparentBackground,
    perPlayer: fixedPlayerMode,
    scrollStream: scrollPlayerMode,
  });
  const captionTracks = layout.visibleGroups.filter(group => group.source !== "chatbox").length;
  const minimumRows = captionTracks + Number(layout.visibleGroups.some(group => group.source === "chatbox"));
  useEffect(() => {
    if (locked || layout.frozen) return;
    const minimum = playerCaptionMinimumHeight(layout.parallel ? minimumRows : 1, fontSize, layout.rubyFlags);
    void onCaptionHeight?.(minimum > COMPACT_WINDOW_SIZE.height ? minimum : 0);
  }, [layout.parallel, layout.frozen, layout.rubyFlags, minimumRows, fontSize, locked, onCaptionHeight]);
  const latest = layout.visibleGroups.at(-1);
  const visibleKeys = layout.visibleGroups.map(group => group.key).join("\0");
  const followingRef = useRef(true);
  const previousLatestKeyRef = useRef<string | undefined>(undefined);
  const followTailRef = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    if (layout.scrollable) followingRef.current = true;
  }, [fixedPlayerMode, scrollPlayerMode, layout.scrollable]);
  useLayoutEffect(() => {
    if (!layout.scrollable || layout.frozen) return;
    if (previousLatestKeyRef.current !== latest?.key) {
      previousLatestKeyRef.current = latest?.key;
      if (latest?.source === "chatbox") followingRef.current = true;
    }
    followTailRef.current?.();
  }, [layout.scrollable, layout.frozen, latest?.key, latest?.source, visibleKeys]);
  const stackObserverRef = useRef<ResizeObserver | null>(null);
  const observedRowsRef = useRef(new Set<Element>());
  useLayoutEffect(() => {
    const stack = stackRef.current;
    if (!layout.scrollable || layout.frozen || !stack) {
      followTailRef.current = null;
      return;
    }
    let lastScrollTop = stack.scrollTop;
    const followTail = () => {
      if (!followingRef.current) return;
      stack.scrollTop = stack.scrollHeight;
      lastScrollTop = stack.scrollTop;
    };
    followTailRef.current = followTail;
    const trackScroll = () => {
      const atBottom = stack.scrollHeight - stack.scrollTop - stack.clientHeight <= 4;
      if (atBottom) followingRef.current = true;
      else if (stack.scrollTop < lastScrollTop) followingRef.current = false;
      lastScrollTop = stack.scrollTop;
    };
    followTail();
    const observer = new ResizeObserver(followTail);
    stackObserverRef.current = observer;
    observer.observe(stack);
    for (const row of stack.children) {
      observer.observe(row);
      observedRowsRef.current.add(row);
    }
    stack.addEventListener("scroll", trackScroll);
    return () => {
      followTailRef.current = null;
      stackObserverRef.current = null;
      observedRowsRef.current.clear();
      observer.disconnect();
      stack.removeEventListener("scroll", trackScroll);
    };
  }, [layout.scrollable, layout.frozen]);
  useLayoutEffect(() => {
    const stack = stackRef.current;
    const observer = stackObserverRef.current;
    if (!layout.scrollable || layout.frozen || !stack || !observer) return;
    const currentRows = new Set<Element>(stack.children);
    for (const row of observedRowsRef.current) {
      if (!currentRows.has(row)) {
        observer.unobserve(row);
        observedRowsRef.current.delete(row);
      }
    }
    for (const row of currentRows) {
      if (!observedRowsRef.current.has(row)) {
        observer.observe(row);
        observedRowsRef.current.add(row);
      }
    }
  }, [layout.scrollable, layout.frozen, visibleKeys]);
  const statusLabel = vrchatMuted ? t("status.pausedVrchatMuted") : latest?.language?.toUpperCase() ?? t("common.auto");
  const captureLabel = t(running ? "capture.pause" : "capture.start");
  const networkLabel = t(networkCaptureRunning ? "capture.networkStop" : "capture.networkStart");
  const displayModeLabel = t(fixedPlayerMode ? "window.compactModeScroll" : "window.compactModeFixed");
  const pinned = !alwaysOnTopDisabled && alwaysOnTop !== false;
  const alwaysOnTopLabel = alwaysOnTopDisabled
    ? t("platform.window_stacking_unavailable")
    : t(pinned ? "window.alwaysOnTopDisable" : "window.alwaysOnTopEnable");
  const lockLabel = lockShortcut
    ? t(locked ? "window.compactLocked" : "window.compactUnlocked", { shortcut: lockShortcut })
    : undefined;
  useEffect(() => {
    if (locked && document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  }, [locked]);
  return (
    <div className="compact-shell">
      <header className="compact-header" data-tauri-drag-region>
        <div className="compact-header-leading" data-tauri-drag-region>
          <div className="compact-actions">
            <button
              className="compact-capture-button"
              type="button"
              aria-label={captureLabel}
              aria-pressed={running}
              data-tooltip={!running && captureReason ? t(captureReason) : captureLabel}
              disabled={captureDisabled}
              onClick={onCapture}
            >
              {running ? <Square size={13} /> : <Mic size={14} />}
            </button>
            {networkCaptureVisible && onNetworkCapture && (
              <button
                className={`compact-network-button${networkCaptureRunning ? " active" : ""}`}
                type="button"
                aria-label={networkLabel}
                aria-pressed={networkCaptureRunning}
                data-tooltip={networkLabel}
                disabled={networkCaptureDisabled}
                onClick={onNetworkCapture}
              >
                <CompactWindowIcon icon={Radar} />
              </button>
            )}
          </div>
          <div className={`compact-status ${running ? "running" : ""} ${vrchatMuted ? "muted" : ""}`} data-tooltip={statusLabel} data-tauri-drag-region>
            <i aria-hidden="true" data-tauri-drag-region />
            <span data-tauri-drag-region>{statusLabel}</span>
          </div>
        </div>
        <div className="compact-window-actions">
          {onChatbox && <button ref={chatboxButtonRef} className="compact-chatbox-toggle" type="button"
            aria-label={t("chatbox.title")} data-tooltip={t("chatbox.title")} aria-expanded={chatboxOpen}
            aria-controls={chatboxOpen ? "compact-chatbox" : undefined} disabled={chatboxDisabled} onClick={onChatbox}>
            <CompactWindowIcon icon={MessageSquare} />
          </button>}
          {perPlayerEnabled && onToggleDisplayMode && (
            <button
              type="button"
              className="compact-display-mode-toggle"
              aria-label={displayModeLabel}
              data-tooltip={displayModeLabel}
              aria-pressed={fixedPlayerMode}
              onClick={onToggleDisplayMode}
            >
              <CompactWindowIcon icon={fixedPlayerMode ? Users : ScrollText} />
            </button>
          )}
          <CompactFontMenu value={fontSize} onChange={onFontSizeChange} disabled={locked} />
          <CompactBackgroundControls transparentBackground={transparentBackground} onToggleBackground={onToggleBackground}
            opacity={backgroundOpacity} onOpacityChange={onBackgroundOpacityChange} />
          {onToggleAlwaysOnTop && (
            <button
              type="button"
              className="compact-always-on-top-toggle"
              aria-label={alwaysOnTopLabel}
              data-tooltip={alwaysOnTopLabel}
              aria-pressed={pinned}
              disabled={alwaysOnTopDisabled}
              onClick={onToggleAlwaysOnTop}
            >
              <CompactWindowIcon icon={pinned ? Pin : PinOff} />
            </button>
          )}
          {lockLabel && onToggleLock && (
            <button
              type="button"
              className="compact-lock-toggle"
              aria-label={lockLabel}
              data-tooltip={lockLabel}
              aria-pressed={locked}
              onClick={onToggleLock}
            >
              <CompactWindowIcon icon={locked ? Lock : LockOpen} />
            </button>
          )}
          <button type="button" aria-label={t("window.restore")} data-tooltip={t("window.restore")} onClick={onRestore}><CompactWindowIcon icon={Maximize2} /></button>
          <button className="compact-close-button" type="button" aria-label={t("window.close")} data-tooltip={t("window.close")} onClick={onClose}><CompactWindowIcon icon={X} /></button>
        </div>
      </header>
      <div className="compact-body">
        <div ref={layout.contentRef} className="compact-content">
          <div ref={stackRef} className={`compact-subtitle-stack${layout.parallel ? " compact-parallel" : ""}${layout.scrollable ? " compact-scrollable" : ""}`}>
            {layout.visibleGroups.map((group, index) => (
              <CompactSubtitleRow key={group.key} group={group} playerName={playerName}
                originalClassName={reserveOriginalClass(group)}
                translationClassName={reserveTranslationClass(group)}
                current={(Boolean(layout.parallel) && group.source !== "chatbox")
                  || (scrollPlayerMode && Boolean(group.live))
                  || index === layout.visibleGroups.length - 1}
                budget={layout.parallel || index === layout.visibleGroups.length - 1 ? layout.latestBudget : undefined}
                frozen={layout.frozen} onSelect={onSelect} />
            ))}
            {layout.visibleGroups.length === 0 && (
              <div className="compact-subtitle-row compact-subtitle-current">
                <p className="compact-original compact-placeholder">{t("live.waiting")}</p>
              </div>
            )}
          </div>
          {layout.measurementGroups.length > 0 && (
            <div ref={layout.measureRef} className="compact-measurements" aria-hidden="true" inert>
              {layout.measurementGroups.map((group, index) => (
                <div key={group.key} className={`compact-subtitle-row ${index === layout.measurementGroups.length - 1 ? "compact-subtitle-current" : "compact-subtitle-history"}`}>
                  <CompactSpeaker speaker={group.speaker} source={group.source} playerName={playerName} />
                  {group.text && (
                    <p className={reserveOriginalClass(group)} lang={contentLanguageTag(group.language)}>
                      <RubyText
                        surface="compact"
                        text={group.text}
                        language={group.language}
                        languageHint={group.languageHint}
                        streaming={Boolean(group.live)}
                      />
                    </p>
                  )}
                  {group.translation && (
                    <p className={reserveTranslationClass(group)} lang={contentLanguageTag(group.targetLanguage)}>
                      <RubyText
                        surface="compact"
                        text={group.translation}
                        language={group.targetLanguage}
                        streaming={group.streaming || Boolean(group.live)}
                      />
                      {group.streaming && <span className="streaming-ellipsis">…</span>}
                    </p>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
      <div hidden={locked} className="compact-resize-grip" data-tooltip={t("window.resize")} onPointerDown={(event) => {
        if (event.button !== 0 || !event.isPrimary) return;
        event.preventDefault();
        event.stopPropagation();
        onResize();
      }}>
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="12" cy="4" r="1" /><circle cx="8" cy="8" r="1" /><circle cx="12" cy="8" r="1" />
          <circle cx="4" cy="12" r="1" /><circle cx="8" cy="12" r="1" /><circle cx="12" cy="12" r="1" />
        </svg>
      </div>
    </div>
  );
}

function CompactFontMenu({ value, onChange, disabled }: {
  value: number;
  onChange: (size: number) => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(String(value));
  const controlRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const { menuRef, mounted: menuMounted } = useDropdownMenuMotion(open);
  const label = t("window.subtitleFontSizeCurrent", { size: value });
  const closeAndFocusTrigger = useCallback(() => {
    setOpen(false);
    buttonRef.current?.focus({ preventScroll: true });
  }, []);
  const applyValue = useCallback((next: number) => {
    const clamped = normalizeCompactFontSize(next);
    setDraft(String(clamped));
    onChange(clamped);
  }, [onChange]);

  useLayoutEffect(() => {
    if (!open || !menuMounted) return;
    inputRef.current?.focus({ preventScroll: true });
    inputRef.current?.select();
  }, [open, menuMounted]);

  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!controlRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      closeAndFocusTrigger();
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape, true);
    };
  }, [open, closeAndFocusTrigger]);

  const show = () => {
    setDraft(String(value));
    setOpen(true);
  };

  const trimmedDraft = draft.trim();
  const parsedDraft = Number(trimmedDraft);
  const isDraftInvalid = trimmedDraft === ""
    || !Number.isInteger(parsedDraft)
    || parsedDraft < COMPACT_FONT_SIZE.min
    || parsedDraft > COMPACT_FONT_SIZE.max;

  return (
    <div ref={controlRef} className="compact-font-control" onBlur={(event) => {
      if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false);
    }}>
      <button ref={buttonRef} type="button" className="compact-font-button" aria-label={label} data-tooltip={open ? undefined : label}
        aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? "compact-font-menu" : undefined} disabled={disabled}
        onClick={() => { if (open) setOpen(false); else show(); }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp") { event.preventDefault(); show(); }
        }}>Aa</button>
      {menuMounted && <div ref={menuRef} id="compact-font-menu" className="compact-font-menu"
        role="dialog" aria-label={t("window.subtitleFontSize")}
        aria-hidden={!open || undefined} inert={!open || undefined}>
        <div className={`compact-font-stepper${isDraftInvalid ? " is-invalid" : ""}`}>
          <button
            type="button"
            className="compact-font-step-button"
            disabled={value <= COMPACT_FONT_SIZE.min}
            aria-label={`${t("window.subtitleFontSize")} -1 px`}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => applyValue(value - 1)}
          >
            <Minus size={12} strokeWidth={2.25} aria-hidden="true" />
          </button>
          <div className="compact-font-input" onMouseDown={(event) => {
            if (event.target !== inputRef.current) {
              event.preventDefault();
              inputRef.current?.focus({ preventScroll: true });
            }
          }}>
            <input id="compact-font-size" ref={inputRef} type="number" inputMode="numeric" required
              aria-label={t("window.subtitleFontSize")}
              min={COMPACT_FONT_SIZE.min} max={COMPACT_FONT_SIZE.max} step={1} value={draft}
              onChange={(event) => {
                setDraft(event.currentTarget.value);
                const next = event.currentTarget.valueAsNumber;
                if (event.currentTarget.validity.valid && Number.isFinite(next)) onChange(next);
              }}
              onKeyDown={(event) => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                event.stopPropagation();
                if (!event.currentTarget.reportValidity()) return;
                closeAndFocusTrigger();
              }} />
            <span className="compact-font-unit" aria-hidden="true">px</span>
          </div>
          <button
            type="button"
            className="compact-font-step-button"
            disabled={value >= COMPACT_FONT_SIZE.max}
            aria-label={`${t("window.subtitleFontSize")} +1 px`}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => applyValue(value + 1)}
          >
            <Plus size={12} strokeWidth={2.25} aria-hidden="true" />
          </button>
        </div>
      </div>}
    </div>
  );
}

function CompactSpeaker({ speaker: identity, source, playerName }: { speaker?: SpeakerIdentity | null; source?: string; playerName?: string }) {
  const { t } = useTranslation();
  const speaker = useSpeakerIdentity(identity);
  const label = source === "vrchat_chatbox" ? speaker?.display_name || t("live.speakerNumber", { number: (speaker?.index ?? 0) + 1 }) : source === "chatbox" ? playerName || t("chatbox.title") : speaker?.display_name || (source === "microphone" ? playerName || t("live.microphoneMe")
    : speaker ? t("live.trackNumber", { number: speaker.index + 1 }) : t("live.speakerOther"));
  return <div className="compact-speaker">{source && <MessageSourceIcon source={source} size={12} chatboxLabel={t("chatbox.title")} className="compact-source-icon" />}{label}</div>;
}

function CompactSubtitleRow({ group, playerName, originalClassName, translationClassName, current, budget, frozen, onSelect }: {
  group: CompactGroup;
  playerName?: string;
  originalClassName: string;
  translationClassName: string;
  current: boolean;
  budget?: CompactTextBudget;
  frozen: boolean;
  onSelect: (context: string, origin?: LookupOrigin) => Promise<void>;
}) {
  return (
    <div className={`compact-subtitle-row ${current ? "compact-subtitle-current" : "compact-subtitle-history"}`}>
      <CompactSpeaker speaker={group.speaker} source={group.source} playerName={playerName} />
      {group.text && <CompactText className={originalClassName} lang={contentLanguageTag(group.language)} text={group.text}
        rubyLanguage={group.language} rubyHint={group.languageHint} live={Boolean(group.live)}
        height={budget?.original} frozen={frozen} onMouseUp={() => void onSelect(group.context, group.origin)} />}
      {group.translation && <CompactText className={translationClassName} lang={contentLanguageTag(group.targetLanguage)}
        text={group.translation} rubyLanguage={group.targetLanguage} live={Boolean(group.live)}
        streaming={group.streaming} height={budget?.translation} frozen={frozen} />}
    </div>
  );
}

function CompactText({ className, lang, text, rubyLanguage, rubyHint, live = false, streaming = false, height, frozen, onMouseUp }: {
  className: string;
  lang?: string;
  text: string;
  rubyLanguage?: string | null;
  rubyHint?: string | null;
  live?: boolean;
  streaming?: boolean;
  height?: number;
  frozen: boolean;
  onMouseUp?: () => void;
}) {
  const ref = useRef<HTMLParagraphElement>(null);
  const followTail = useCallback(() => {
    const element = ref.current;
    if (!element || frozen) return;
    if (height === undefined) { element.scrollTop = 0; return; }
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed
      && (element.contains(selection.anchorNode) || element.contains(selection.focusNode))) return;
    element.scrollTop = element.scrollHeight;
    element.scrollLeft = 0;
  }, [height, frozen]);
  const followTailRef = useRef(followTail);
  followTailRef.current = followTail;

  useLayoutEffect(() => {
    followTail();
  }, [text, streaming, followTail]);

  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || frozen || height === undefined) return;
    return observeCompactElementResize(element, () => followTailRef.current());
  }, [height !== undefined, frozen]);

  return (
    <p ref={ref} className={className} lang={lang} onMouseUp={onMouseUp} style={height === undefined ? undefined : { height }}>
      <RubyText surface="compact" text={text} language={rubyLanguage} languageHint={rubyHint} streaming={streaming || live} />
      {streaming && <span className="streaming-ellipsis" aria-hidden="true">…</span>}
    </p>
  );
}
