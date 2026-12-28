import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type TransitionEvent } from "react";
import { ChatboxComposer } from "../chatbox/ChatboxComposer";
import { useHealthSelector } from "../core-client/health-store";
import { shallowEqual } from "../shared/external-store";
import { isUnitextEffectivelyEnabled } from "../settings/feature-availability";
import { ErrorBanner } from "./components/ErrorBanner";
import { CompactView } from "../shell/CompactView";
import { compactFontMetrics, COMPACT_LAYOUT } from "../shell/compact-layout";
import { compactCaptionHeight, compactPanelState, compactWindowSize, subtitlesForCompactView } from "../shell/compact-mode";
import { useSubtitleItems } from "../subtitles/subtitle-store";
import { NATIVE_APP } from "../shared/app-environment";
import { prefersReducedMotion } from "../shared/app-motion";
import { SelectionToolOverlays } from "./SelectionToolOverlays";
import type { AppWorkspace } from "./useAppWorkspace";
import "../styles/compact.css";

const layoutVariables = Object.fromEntries(Object.entries(COMPACT_LAYOUT).map(([name, value]) => [
  `--compact-${name.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`, `${value}px`,
]));

const REVEAL_TRANSITION_FALLBACK_MS = 260;
const SHRINK_VIEWPORT_SYNC_FALLBACK_MS = 60;

function measureTargetChatboxHeight(container: HTMLElement, targetExpanded: boolean): number {
  const detailsReveal = container.querySelector<HTMLElement>(".chatbox-details-reveal");
  const details = container.querySelector<HTMLElement>(".chatbox-details");
  const totalHeight = container.getBoundingClientRect().height;
  const currentRevealHeight = detailsReveal?.getBoundingClientRect().height ?? 0;
  let targetRevealHeight = 0;
  if (targetExpanded && details) {
    const style = getComputedStyle(details);
    targetRevealHeight = details.getBoundingClientRect().height
      + (Number.parseFloat(style.marginTop) || 0)
      + (Number.parseFloat(style.marginBottom) || 0);
  }
  return Math.ceil(Math.max(0, totalHeight - currentRevealHeight + targetRevealHeight));
}

export function CompactEntry({
  compact,
  runtime,
  capture,
  settings,
  selection,
  learning,
  playerDisplay,
  chatbox,
  providers,
}: {
  compact: AppWorkspace["compact"];
  runtime: AppWorkspace["runtime"];
  capture: AppWorkspace["capture"];
  settings: AppWorkspace["settings"];
  selection: AppWorkspace["selection"];
  learning: AppWorkspace["learning"];
  playerDisplay: AppWorkspace["playerDisplay"];
  chatbox: AppWorkspace["chatbox"];
  providers: AppWorkspace["providers"];
}) {
  const { selectionPanelOpen, overlayOpen, resizeCompactWindow } = compact;
  const { captureRequested, networkCaptureRequested } = useHealthSelector(
    (health) => ({
      captureRequested: health?.capture_requested ?? false,
      networkCaptureRequested: health?.network_capture_requested ?? false,
    }),
    shallowEqual,
  );
  const subtitleHistory = useSubtitleItems();
  const compactSubtitles = useMemo(
    () => subtitlesForCompactView(subtitleHistory, selection.target?.context),
    [subtitleHistory, selection.target?.context],
  );
  const { reportError } = runtime;
  const chatboxButtonRef = useRef<HTMLButtonElement>(null);
  const chatboxRef = useRef<HTMLDivElement>(null);
  const errorBannerRef = useRef<HTMLDivElement>(null);
  const chatboxVisible = chatbox.open && !overlayOpen;
  const errorVisible = Boolean(runtime.error) && !overlayOpen && !compact.locked;
  const [chatboxMounted, setChatboxMounted] = useState(chatboxVisible);
  const [chatboxOpen, setChatboxOpen] = useState(chatboxVisible);
  const [heightLocked, setHeightLocked] = useState(chatboxVisible);
  const [expanded, setExpanded] = useState(false);
  const [chatboxHeight, setChatboxHeight] = useState(0);
  const [errorBannerHeight, setErrorBannerHeight] = useState(0);
  const [errorHeightLocked, setErrorHeightLocked] = useState(errorVisible);
  const errorBannerHeightRef = useRef(0);
  errorBannerHeightRef.current = errorVisible ? errorBannerHeight : 0;
  const expandedIntentRef = useRef(false);
  const animatingRef = useRef(false);
  const closingRef = useRef(false);
  const chatboxOpenRef = useRef(chatboxOpen);
  chatboxOpenRef.current = chatboxOpen;
  const compactHeightRef = useRef(compact.height);
  compactHeightRef.current = compact.height;
  const openTokenRef = useRef(0);
  const expandTokenRef = useRef(0);
  const errorUnlockTokenRef = useRef(0);
  const timerRef = useRef<number | null>(null);
  const unlockCleanupRef = useRef<(() => void) | null>(null);
  const errorUnlockCleanupRef = useRef<(() => void) | null>(null);
  const panelState = compactPanelState({
    overlayOpen,
    chatboxMounted,
    chatboxHeight,
    errorVisible,
    errorBannerHeight,
  });

  const clearPendingTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const clearUnlockWait = useCallback(() => {
    unlockCleanupRef.current?.();
    unlockCleanupRef.current = null;
  }, []);

  const clearErrorUnlockWait = useCallback(() => {
    errorUnlockCleanupRef.current?.();
    errorUnlockCleanupRef.current = null;
  }, []);

  const syncSteadyHeight = useCallback(() => {
    const element = chatboxRef.current;
    if (!element) return;
    const next = measureTargetChatboxHeight(element, expandedIntentRef.current);
    setChatboxHeight((current) => (current === next ? current : next));
  }, []);

  const finishClose = useCallback(() => {
    clearPendingTimer();
    clearUnlockWait();
    animatingRef.current = false;
    closingRef.current = false;
    setChatboxMounted(false);
    setChatboxOpen(false);
    if (!chatbox.open) {
      setExpanded(false);
      expandedIntentRef.current = false;
    }
    setChatboxHeight(0);
    if (overlayOpen) {
      setHeightLocked(false);
      return;
    }
    const token = ++openTokenRef.current;
    const nextPanelState = compactPanelState({
      overlayOpen: false,
      chatboxMounted: false,
      chatboxHeight: 0,
      errorVisible,
      errorBannerHeight: errorBannerHeightRef.current,
    });
    const expectedHeight = compactWindowSize(nextPanelState, 0, compactHeightRef.current).height;
    void resizeCompactWindow(nextPanelState).catch(() => undefined).finally(() => {
      if (openTokenRef.current !== token) return;
      const unlock = () => {
        clearUnlockWait();
        if (openTokenRef.current === token) setHeightLocked(false);
      };
      if (!NATIVE_APP || window.innerHeight <= expectedHeight + 1) {
        unlock();
        return;
      }
      const onResize = () => {
        if (window.innerHeight <= expectedHeight + 1) unlock();
      };
      const fallback = window.setTimeout(unlock, SHRINK_VIEWPORT_SYNC_FALLBACK_MS);
      window.addEventListener("resize", onResize);
      unlockCleanupRef.current = () => {
        window.removeEventListener("resize", onResize);
        window.clearTimeout(fallback);
      };
    });
  }, [chatbox.open, clearPendingTimer, clearUnlockWait, errorVisible, overlayOpen, resizeCompactWindow]);

  useLayoutEffect(() => {
    if (chatboxVisible) {
      closingRef.current = false;
      clearPendingTimer();
      clearUnlockWait();
      setHeightLocked(true);
      if (!chatboxMounted) setChatboxMounted(true);
      return;
    }
    if (!chatboxMounted) {
      if (overlayOpen && heightLocked) {
        clearUnlockWait();
        setHeightLocked(false);
      }
      return;
    }
    ++openTokenRef.current;
    ++expandTokenRef.current;
    if (overlayOpen || prefersReducedMotion() || (!chatboxOpenRef.current && !closingRef.current)) {
      finishClose();
      return;
    }
    if (closingRef.current) return;
    closingRef.current = true;
    animatingRef.current = true;
    setChatboxOpen(false);
    timerRef.current = window.setTimeout(finishClose, REVEAL_TRANSITION_FALLBACK_MS);
  }, [chatboxVisible, chatboxMounted, heightLocked, overlayOpen, clearPendingTimer, clearUnlockWait, finishClose]);

  useLayoutEffect(() => {
    if (!chatboxVisible || !chatboxMounted || chatboxOpen) return;
    const element = chatboxRef.current;
    if (!element) return;
    const target = measureTargetChatboxHeight(element, expandedIntentRef.current);
    setChatboxHeight(target);
    if (prefersReducedMotion()) {
      setChatboxOpen(true);
      return;
    }
    const token = ++openTokenRef.current;
    animatingRef.current = true;
    void resizeCompactWindow(compactPanelState({
      overlayOpen: false,
      chatboxMounted: true,
      chatboxHeight: target,
      errorVisible,
      errorBannerHeight: errorBannerHeightRef.current,
    })).then(() => {
      if (openTokenRef.current !== token) return;
      requestAnimationFrame(() => {
        if (openTokenRef.current !== token) return;
        setChatboxOpen(true);
        clearPendingTimer();
        timerRef.current = window.setTimeout(() => {
          if (openTokenRef.current !== token) return;
          animatingRef.current = false;
          syncSteadyHeight();
        }, REVEAL_TRANSITION_FALLBACK_MS);
      });
    }, () => {
      if (openTokenRef.current !== token) return;
      animatingRef.current = false;
      setChatboxMounted(false);
      setHeightLocked(false);
      setChatboxHeight(0);
    });
  }, [chatboxVisible, chatboxMounted, chatboxOpen, clearPendingTimer, errorVisible, resizeCompactWindow, syncSteadyHeight]);

  useLayoutEffect(() => {
    const element = chatboxRef.current;
    if (!chatboxMounted || !element) return;
    const observer = new ResizeObserver(() => {
      if (animatingRef.current || !chatboxVisible || !chatboxOpen) return;
      syncSteadyHeight();
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [chatboxMounted, chatboxVisible, chatboxOpen, syncSteadyHeight]);

  useLayoutEffect(() => {
    const element = errorBannerRef.current;
    if (!errorVisible || !element) {
      setErrorBannerHeight(0);
      return;
    }
    const measure = () => {
      const next = Math.ceil(element.getBoundingClientRect().height);
      setErrorBannerHeight((current) => (current === next ? current : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [errorVisible, runtime.error, runtime.startupFailed]);

  useLayoutEffect(() => {
    if (errorVisible) {
      ++errorUnlockTokenRef.current;
      clearErrorUnlockWait();
      setErrorHeightLocked(true);
      return;
    }
    if (!errorHeightLocked) return;
    if (overlayOpen || compact.locked || chatboxMounted) {
      ++errorUnlockTokenRef.current;
      clearErrorUnlockWait();
      setErrorHeightLocked(false);
      return;
    }
    const token = ++errorUnlockTokenRef.current;
    void resizeCompactWindow(false).catch(() => undefined).finally(() => {
      if (errorUnlockTokenRef.current !== token) return;
      const unlock = () => {
        clearErrorUnlockWait();
        if (errorUnlockTokenRef.current === token) setErrorHeightLocked(false);
      };
      if (!NATIVE_APP || window.innerHeight <= compactHeightRef.current + 1) {
        unlock();
        return;
      }
      const onResize = () => {
        if (window.innerHeight <= compactHeightRef.current + 1) unlock();
      };
      const fallback = window.setTimeout(unlock, SHRINK_VIEWPORT_SYNC_FALLBACK_MS);
      window.addEventListener("resize", onResize);
      errorUnlockCleanupRef.current = () => {
        window.removeEventListener("resize", onResize);
        window.clearTimeout(fallback);
      };
    });
  }, [chatboxMounted, clearErrorUnlockWait, compact.locked, errorHeightLocked, errorVisible, overlayOpen, resizeCompactWindow]);

  useEffect(() => {
    void resizeCompactWindow(panelState).catch((reason) => {
      reportError(reason, "errors.window.compactResize", "window");
    });
  }, [panelState, resizeCompactWindow, reportError]);

  useEffect(() => () => {
    clearPendingTimer();
    clearUnlockWait();
    clearErrorUnlockWait();
  }, [clearErrorUnlockWait, clearPendingTimer, clearUnlockWait]);

  const handleExpandedChange = useCallback((next: boolean) => {
    if (next === expandedIntentRef.current) return;
    expandedIntentRef.current = next;
    clearPendingTimer();
    const element = chatboxRef.current;
    const token = ++expandTokenRef.current;
    if (!element || prefersReducedMotion()) {
      animatingRef.current = false;
      setExpanded(next);
      if (element) setChatboxHeight(measureTargetChatboxHeight(element, next));
      return;
    }
    if (next) {
      animatingRef.current = true;
      const target = measureTargetChatboxHeight(element, true);
      setChatboxHeight(target);
      void resizeCompactWindow(compactPanelState({
        overlayOpen: false,
        chatboxMounted: true,
        chatboxHeight: target,
        errorVisible,
        errorBannerHeight: errorBannerHeightRef.current,
      })).then(() => {
        if (expandTokenRef.current !== token || !expandedIntentRef.current) return;
        setExpanded(true);
        timerRef.current = window.setTimeout(() => {
          if (expandTokenRef.current !== token) return;
          animatingRef.current = false;
          syncSteadyHeight();
        }, REVEAL_TRANSITION_FALLBACK_MS);
      }, () => {
        if (expandTokenRef.current !== token) return;
        animatingRef.current = false;
        expandedIntentRef.current = expanded;
        syncSteadyHeight();
      });
      return;
    }
    if (!expanded) {
      animatingRef.current = false;
      setExpanded(false);
      setChatboxHeight(measureTargetChatboxHeight(element, false));
      return;
    }
    animatingRef.current = true;
    setExpanded(false);
    timerRef.current = window.setTimeout(() => {
      if (expandTokenRef.current !== token || expandedIntentRef.current) return;
      animatingRef.current = false;
      syncSteadyHeight();
    }, REVEAL_TRANSITION_FALLBACK_MS);
  }, [clearPendingTimer, errorVisible, expanded, resizeCompactWindow, syncSteadyHeight]);

  const handleRevealTransitionEnd = useCallback((event: TransitionEvent<HTMLDivElement>) => {
    if (event.propertyName !== "grid-template-rows") return;
    const target = event.target as HTMLElement;
    if (target.classList.contains("compact-chatbox-reveal")) {
      if (!chatboxVisible) {
        finishClose();
      } else {
        clearPendingTimer();
        animatingRef.current = false;
        syncSteadyHeight();
      }
      return;
    }
    if (target.classList.contains("chatbox-details-reveal")) {
      clearPendingTimer();
      animatingRef.current = false;
      syncSteadyHeight();
    }
  }, [chatboxVisible, clearPendingTimer, finishClose, syncSteadyHeight]);

  const closeChatbox = () => {
    chatbox.close();
    requestAnimationFrame(() => chatboxButtonRef.current?.focus());
  };
  const preset = compactFontMetrics(compact.fontSize, {
    rubyScale: settings.value?.ruby?.font_scale,
  });
  const playerLimit = settings.value?.audio.output.mode === "vrchat_players"
    ? settings.value.audio.output.player_audio?.max_visible_players ?? 4
    : undefined;
  const activeExtraHeight = typeof panelState === "number" ? panelState : 0;
  const style = {
    ...layoutVariables,
    "--compact-caption-height": `${compactCaptionHeight(compact.height, activeExtraHeight)}px`,
    "--compact-background-opacity": compact.transparentBackground ? 0 : compact.backgroundOpacity / 100,
    "--compact-original-size": `${preset.original}px`,
    "--compact-original-line": `${preset.originalLine}px`,
    "--compact-original-ruby-line": `${preset.originalRubyLine}px`,
    "--compact-translation-size": `${preset.translation}px`,
    "--compact-translation-line": `${preset.translationLine}px`,
    "--compact-translation-ruby-line": `${preset.translationRubyLine}px`,
  } as CSSProperties;

  return (
    <div style={style} className={`compact-root ${compact.transparentBackground ? "compact-root-transparent" : ""} ${compact.locked ? "compact-root-locked" : ""} ${overlayOpen ? "compact-root-overlay" : ""} ${selectionPanelOpen ? "compact-root-selection" : ""} ${(chatboxMounted || heightLocked) && !overlayOpen && !compact.locked ? "compact-root-chatbox" : ""} ${(errorVisible || errorHeightLocked) && !overlayOpen && !compact.locked ? "compact-root-error" : ""}`}>
      <CompactView
        hiddenTracks={playerDisplay.hiddenTracks}
        hiddenSourceLanguages={playerDisplay.hiddenSourceLanguages}
        transparentBackground={compact.transparentBackground}
        onToggleBackground={compact.toggleCompactBackground}
        backgroundOpacity={compact.backgroundOpacity}
        onBackgroundOpacityChange={compact.setBackgroundOpacity}
        fontSize={compact.fontSize}
        onFontSizeChange={compact.setFontSize}
        locked={compact.locked}
        lockShortcut={compact.lockShortcut}
        onToggleLock={() => void compact.toggleLock()}
        alwaysOnTop={compact.alwaysOnTop}
        alwaysOnTopDisabled={compact.alwaysOnTopAvailable === false}
        onToggleAlwaysOnTop={() => void compact.toggleAlwaysOnTop()}
        playerLimit={playerLimit}
        displayMode={playerLimit !== undefined ? compact.displayMode : undefined}
        onToggleDisplayMode={playerLimit !== undefined ? compact.toggleDisplayMode : undefined}
        onCaptionHeight={compact.ensureCaptionHeight}
        subtitles={compactSubtitles}
        subtitleHistory={subtitleHistory}
        playerName={settings.value?.vrchat_player_id?.trim() || undefined}
        selectionTarget={selection.target}
        running={captureRequested}
        vrchatMuted={runtime.vrchatMuteStatus?.muted === true}
        captureDisabled={!runtime.ready || capture.pending || (!captureRequested && !capture.available)}
        captureReason={capture.unavailableReason}
        networkCaptureVisible={capture.networkCaptureVisible}
        networkCaptureRunning={networkCaptureRequested}
        networkCaptureDisabled={!runtime.ready || capture.networkPending || (!networkCaptureRequested && !capture.networkAvailable)}
        onNetworkCapture={() => void capture.toggleNetworkCapture()}
        chatboxOpen={chatboxVisible}
        chatboxDisabled={!runtime.ready || overlayOpen}
        chatboxButtonRef={chatboxButtonRef}
        onChatbox={settings.value ? () => {
          if (chatbox.open) closeChatbox();
          else {
            selection.clear();
            chatbox.show();
          }
        } : undefined}
        onSelect={selection.selectText}
        onCapture={() => void capture.toggleCapture()}
        onRestore={() => void compact.exitCompact(selection.clear)}
        onClose={() => void compact.closeWindow()}
        onResize={() => void compact.startCompactResize()}
      />
      {chatboxMounted && (
        <div
          className={`motion-reveal compact-chatbox-reveal${chatboxOpen ? " open" : ""}`}
          aria-hidden={!chatboxVisible}
          inert={!chatboxVisible}
          onTransitionEnd={handleRevealTransitionEnd}
        >
          <div className="compact-chatbox-clip">
            <div ref={chatboxRef} id="compact-chatbox" className="compact-chatbox">
              <ChatboxComposer
                inline
                expanded={expanded}
                onExpandedChange={handleExpandedChange}
                onClose={closeChatbox}
                oscEnabled={settings.value?.osc.enabled ?? false}
                unitextEnabled={isUnitextEffectivelyEnabled(settings.value)}
                languageCodes={providers.translationLanguageCodes}
                allowCustomLanguage={providers.allowCustomTranslationLanguage}
                onDraftChange={chatbox.setDraft}
                onTranslate={chatbox.translate}
                onSend={chatbox.send}
              />
            </div>
          </div>
        </div>
      )}
      <SelectionToolOverlays
        selection={selection}
        learning={learning}
        ankiEnabled={Boolean(settings.value?.features.anki && settings.value.anki.enabled)}
        compact
      />
      {runtime.error && (
        <div ref={errorBannerRef} className="compact-error-banner">
          <ErrorBanner
            error={runtime.error}
            retryable={runtime.startupFailed}
            onRetry={() => void runtime.retry()}
            onSuppressForSession={runtime.suppressErrorForSession}
            onClose={runtime.dismissError}
          />
        </div>
      )}
    </div>
  );
}
