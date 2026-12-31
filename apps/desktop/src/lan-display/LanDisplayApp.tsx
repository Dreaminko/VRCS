import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowDown } from "lucide-react";

import type { JaRubyScript } from "../shared/protocol/ruby.ts";
import { isImeComposingEvent } from "../shared/lib/ime.ts";
import {
  apiFetch,
  apiRequestJson,
  consumeHashQrKey,
  copyTextUniversal,
  resolveLanApiError,
  WakeLockController,
} from "./api.ts";
import { AuthScreen } from "./components/AuthScreen.tsx";
import { ChatboxComposer } from "./components/ChatboxComposer.tsx";
import { CompactStage } from "./components/CompactStage.tsx";
import { SubtitleStage } from "./components/SubtitleStage.tsx";
import { Topbar } from "./components/Topbar.tsx";
import { TranslationPanel } from "./components/TranslationPanel.tsx";
import { ViewSettingsPanel } from "./components/ViewSettingsPanel.tsx";
import {
  buildCopyPayloadForSubtitle,
  buildInitialTransDraft,
  collectActiveTargetLanguages,
  computeComposerSendState,
  effectiveChatTarget,
  isChatTranslationFresh,
  isTransDraftDirty,
  preferredMicTarget,
  subtitleKey,
} from "./helpers.ts";
import { loadPrefs, normalizeCompactFontSize, savePrefs } from "./prefs.ts";
import { effectiveRubyEnabled, effectiveRubyScript, LanRubyEngine } from "./ruby.ts";
import {
  attachScrollFollowGuards,
  COMPACT_BOTTOM_THRESHOLD,
  isEditableTarget,
  prefersReducedMotion,
  STAGE_BOTTOM_THRESHOLD,
} from "./scroll-guards.ts";
import {
  DEFAULT_CAPTURE_STATE,
  DEFAULT_HOST_CONFIG,
  DEFAULT_LAN_RUBY,
  FOLLOW_TRANSLATION_VALUE,
  INITIAL_CHAT_DRAFT,
} from "./types.ts";
import type {
  ActivePanel,
  BootstrapResponse,
  CaptureStateSnapshot,
  ChatboxPreviewResponse,
  ChatboxStateSnapshot,
  ChatDraftState,
  ChatOutputTarget,
  ChatSendMode,
  ConnectionStatus,
  ControlSnapshotPayload,
  HostConfig,
  LanDisplayPrefs,
  LanRubySnapshot,
  LanSubtitle,
  PartialSubtitleEntry,
  PendingTransDiscardAction,
  ToastMessage,
  TranslationDraftState,
  TranslationStateSnapshot,
} from "./types.ts";

export function LanDisplayApp() {
  const { t, i18n } = useTranslation();

  // Preferences
  const [prefs, setPrefs] = useState<LanDisplayPrefs>(() => loadPrefs());

  // Auth & connection
  const [authChecked, setAuthChecked] = useState(false);
  const [requireAuth, setRequireAuth] = useState(false);
  const [authenticated, setAuthenticated] = useState(false);
  const [pinInput, setPinInput] = useState("");
  const [pinError, setPinError] = useState("");
  const [pinBusy, setPinBusy] = useState(false);
  const [connection, setConnection] = useState<ConnectionStatus>("connecting");

  // Host & subtitle state
  const [hostConfig, setHostConfig] = useState<HostConfig>(DEFAULT_HOST_CONFIG);
  const [captureState, setCaptureState] = useState<CaptureStateSnapshot>(DEFAULT_CAPTURE_STATE);
  const [ruby, setRuby] = useState<LanRubySnapshot>(DEFAULT_LAN_RUBY);
  const [translationState, setTranslationState] = useState<TranslationStateSnapshot | null>(null);
  const [chatboxState, setChatboxState] = useState<ChatboxStateSnapshot | null>(null);
  const [subtitles, setSubtitles] = useState<LanSubtitle[]>([]);
  const [hasMoreHistory, setHasMoreHistory] = useState(false);
  const [nextBeforeId, setNextBeforeId] = useState<number | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [partials, setPartials] = useState<Map<string, PartialSubtitleEntry>>(() => new Map());
  const [translationPartials, setTranslationPartials] = useState<Map<number, Map<string, string>>>(
    () => new Map(),
  );
  const [translatingIds, setTranslatingIds] = useState<Set<number>>(() => new Set());
  const [failedTranslations, setFailedTranslations] = useState<Map<number, Set<string>>>(
    () => new Map(),
  );
  const [enteringKeys, setEnteringKeys] = useState<Set<string>>(() => new Set());

  // UI & layout state
  const [pinnedBottom, setPinnedBottom] = useState(true);
  const [compactPinnedBottom, setCompactPinnedBottom] = useState(true);
  const [unreadCount, setUnreadCount] = useState(0);
  const [activePanel, setActivePanel] = useState<ActivePanel>(null);
  const [filterMenuOpen, setFilterMenuOpen] = useState(false);
  const [composerDetailsOpen, setComposerDetailsOpen] = useState(false);
  const [landscapeMode, setLandscapeMode] = useState(false);
  const [compactChatboxOpen, setCompactChatboxOpen] = useState(false);
  const [compactFontOpen, setCompactFontOpen] = useState(false);
  const [compactHeaderIdle, setCompactHeaderIdle] = useState(false);
  const [compactSelectionFrozen, setCompactSelectionFrozen] = useState(false);
  const [compactReflowTick, setCompactReflowTick] = useState(0);
  const [keepAwake, setKeepAwake] = useState(false);
  const [copiedSubId, setCopiedSubId] = useState<number | null>(null);
  const [toast, setToast] = useState<ToastMessage | null>(null);

  // Chatbox & translation drafts
  const [chatDraft, setChatDraft] = useState<ChatDraftState>(INITIAL_CHAT_DRAFT);
  const [clearingUnitext, setClearingUnitext] = useState(false);
  const [transDraft, setTransDraft] = useState<TranslationDraftState | null>(null);
  const [transBaseline, setTransBaseline] = useState<TranslationDraftState | null>(null);
  const [transBusy, setTransBusy] = useState(false);
  const [transError, setTransError] = useState("");
  const [pendingTransDiscard, setPendingTransDiscard] = useState<PendingTransDiscardAction | null>(
    null,
  );

  // Ruby engine
  const rubyEngineRef = useRef<LanRubyEngine | null>(null);
  if (!rubyEngineRef.current) {
    rubyEngineRef.current = new LanRubyEngine();
  }
  const rubyEngine = rubyEngineRef.current;
  const [rubyVersion, setRubyVersion] = useState(0);

  // DOM & controller refs
  const stageRef = useRef<HTMLElement | null>(null);
  const compactContentRef = useRef<HTMLDivElement | null>(null);
  const compactStackRef = useRef<HTMLDivElement | null>(null);
  const composerShellRef = useRef<HTMLDivElement | null>(null);
  const composerInputRef = useRef<HTMLTextAreaElement | null>(null);
  const wakeLockRef = useRef<WakeLockController | null>(null);
  if (!wakeLockRef.current) {
    wakeLockRef.current = new WakeLockController();
  }

  // Mutable refs for event handlers / WS / timers
  const prefsRef = useRef(prefs);
  prefsRef.current = prefs;
  const hostConfigRef = useRef(hostConfig);
  hostConfigRef.current = hostConfig;
  const translationStateRef = useRef(translationState);
  translationStateRef.current = translationState;
  const chatboxStateRef = useRef(chatboxState);
  chatboxStateRef.current = chatboxState;
  const chatDraftRef = useRef(chatDraft);
  chatDraftRef.current = chatDraft;
  const landscapeModeRef = useRef(landscapeMode);
  landscapeModeRef.current = landscapeMode;
  const pinnedBottomRef = useRef(pinnedBottom);
  pinnedBottomRef.current = pinnedBottom;
  const compactPinnedBottomRef = useRef(compactPinnedBottom);
  compactPinnedBottomRef.current = compactPinnedBottom;
  const activePanelRef = useRef(activePanel);
  activePanelRef.current = activePanel;
  const clearingUnitextRef = useRef(false);
  const transBusyRef = useRef(false);
  const transDirty = useMemo(
    () => isTransDraftDirty(transDraft, transBaseline),
    [transDraft, transBaseline],
  );
  const transDirtyRef = useRef(transDirty);
  transDirtyRef.current = transDirty;
  const pendingTransDiscardRef = useRef(pendingTransDiscard);
  pendingTransDiscardRef.current = pendingTransDiscard;
  const filterMenuOpenRef = useRef(filterMenuOpen);
  filterMenuOpenRef.current = filterMenuOpen;
  const composerDetailsOpenRef = useRef(composerDetailsOpen);
  composerDetailsOpenRef.current = composerDetailsOpen;
  const compactFontOpenRef = useRef(compactFontOpen);
  compactFontOpenRef.current = compactFontOpen;
  const compactChatboxOpenRef = useRef(compactChatboxOpen);
  compactChatboxOpenRef.current = compactChatboxOpen;
  const authenticatedRef = useRef(authenticated);
  authenticatedRef.current = authenticated;
  const requireAuthRef = useRef(requireAuth);
  requireAuthRef.current = requireAuth;
  const connectionRef = useRef(connection);
  connectionRef.current = connection;
  const conversationIdRef = useRef<string | null>(null);

  const stagePrevScrollTopRef = useRef(0);
  const compactPrevScrollTopRef = useRef(0);
  const stageReturnRafRef = useRef<number | null>(null);
  const pendingOlderAnchorRef = useRef<{ prevScrollHeight: number; prevScrollTop: number } | null>(
    null,
  );
  const enteredNativeFullscreenRef = useRef(false);
  const compactIdleTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const previewTimerRef = useRef<number | null>(null);
  const previewSeqRef = useRef(0);
  const prefsSyncTimerRef = useRef<number | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const wsReconnectTimerRef = useRef<number | null>(null);
  const wsBackoffMsRef = useRef(800);

  const rubyEnabled = effectiveRubyEnabled(ruby, prefs);
  const rubyScript: JaRubyScript = effectiveRubyScript(ruby, prefs);

  useEffect(() => {
    rubyEngine.setEnabledCheck(() => effectiveRubyEnabled(ruby, prefsRef.current));
  }, [rubyEngine, ruby]);

  useEffect(() => {
    return rubyEngine.subscribe(() => {
      setRubyVersion(rubyEngine.getVersion());
    });
  }, [rubyEngine]);

  // Sync i18next language & persist prefs
  useEffect(() => {
    savePrefs(prefs);
    if (i18n.language !== prefs.locale) {
      void i18n.changeLanguage(prefs.locale);
    }
  }, [prefs, i18n]);

  useEffect(() => {
    if (!transDirty && pendingTransDiscard !== null) {
      setPendingTransDiscard(null);
    }
  }, [transDirty, pendingTransDiscard]);

  // Apply theme, scale, compact font vars, and landscape class to document
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.setAttribute("data-theme", prefs.theme);
    root.setAttribute("data-scale", prefs.scale);
    root.setAttribute("lang", prefs.locale);
    const cSize = normalizeCompactFontSize(prefs.compactFontSize);
    root.style.setProperty("--compact-primary-size", `${cSize}px`);
    root.style.setProperty("--compact-secondary-size", `${Math.round(cSize * 0.86)}px`);
    const appRoot = document.getElementById("app");
    if (appRoot) {
      appRoot.classList.toggle("is-landscape-mode", Boolean(landscapeMode));
    }
    const metaTheme = document.getElementById("meta-theme-color");
    if (metaTheme) {
      metaTheme.setAttribute(
        "content",
        prefs.theme === "light" ? "#f5f8fb" : prefs.theme === "oled" ? "#000000" : "#282c33",
      );
    }
  }, [prefs.theme, prefs.scale, prefs.locale, prefs.compactFontSize, landscapeMode]);

  const showToast = useCallback((text: string, tone: "normal" | "error" = "normal") => {
    if (toastTimerRef.current !== null) window.clearTimeout(toastTimerRef.current);
    setToast({ text, tone });
    toastTimerRef.current = window.setTimeout(() => {
      toastTimerRef.current = null;
      setToast(null);
    }, 2300);
  }, []);

  const cancelStageReturnAnimation = useCallback(() => {
    if (stageReturnRafRef.current !== null) {
      cancelAnimationFrame(stageReturnRafRef.current);
      stageReturnRafRef.current = null;
    }
  }, []);

  const setStagePinned = useCallback(
    (pinned: boolean) => {
      if (!pinned) cancelStageReturnAnimation();
      pinnedBottomRef.current = pinned;
      setPinnedBottom(pinned);
      if (pinned) setUnreadCount(0);
    },
    [cancelStageReturnAnimation],
  );

  const setCompactPinned = useCallback((pinned: boolean) => {
    compactPinnedBottomRef.current = pinned;
    setCompactPinnedBottom(pinned);
    if (pinned) setUnreadCount(0);
  }, []);

  const autoScrollStageToBottom = useCallback(() => {
    if (landscapeModeRef.current || !pinnedBottomRef.current || stageReturnRafRef.current !== null) {
      return;
    }
    const stage = stageRef.current;
    if (!stage) return;
    stage.scrollTop = stage.scrollHeight;
    stagePrevScrollTopRef.current = stage.scrollTop;
  }, []);

  const autoScrollCompactToBottom = useCallback(() => {
    if (
      !landscapeModeRef.current ||
      prefsRef.current.compactScrollMode !== "scroll" ||
      !compactPinnedBottomRef.current
    ) {
      return;
    }
    const stackEl = compactStackRef.current;
    if (!stackEl) return;
    stackEl.scrollTop = stackEl.scrollHeight;
    compactPrevScrollTopRef.current = stackEl.scrollTop;
  }, []);

  const scrollToBottom = useCallback(
    (instant: boolean) => {
      const stage = stageRef.current;
      if (!stage) return;
      cancelStageReturnAnimation();
      setStagePinned(true);
      const maxTop = Math.max(0, stage.scrollHeight - stage.clientHeight);
      if (instant || prefersReducedMotion() || maxTop - stage.scrollTop <= 1) {
        stage.scrollTop = stage.scrollHeight;
        stagePrevScrollTopRef.current = stage.scrollTop;
        return;
      }

      const maxAnimatedDist = Math.max(stage.clientHeight * 1.5, 900);
      if (maxTop - stage.scrollTop > maxAnimatedDist) {
        stage.scrollTop = Math.max(stage.scrollTop, maxTop - maxAnimatedDist);
        stagePrevScrollTopRef.current = stage.scrollTop;
      }
      const startTop = stage.scrollTop;
      const ratio = Math.min(1, Math.max(0, maxTop - startTop) / maxAnimatedDist);
      const durationMs = Math.round(240 + 140 * Math.sqrt(ratio));
      let startTime: number | null = null;

      const step = (ts: number) => {
        const el = stageRef.current;
        if (!el || !pinnedBottomRef.current || landscapeModeRef.current) {
          stageReturnRafRef.current = null;
          return;
        }
        if (startTime === null) startTime = ts;
        const progress = durationMs > 0 ? Math.min(1, (ts - startTime) / durationMs) : 1;
        if (progress >= 1) {
          stageReturnRafRef.current = null;
          el.scrollTop = el.scrollHeight;
          stagePrevScrollTopRef.current = el.scrollTop;
          return;
        }
        const ease = 1 - Math.pow(1 - progress, 3);
        const liveMax = Math.max(0, el.scrollHeight - el.clientHeight);
        const nextTop = startTop + (liveMax - startTop) * ease;
        el.scrollTop = liveMax <= el.scrollTop ? liveMax : Math.max(el.scrollTop, nextTop);
        stagePrevScrollTopRef.current = el.scrollTop;
        stageReturnRafRef.current = requestAnimationFrame(step);
      };
      stageReturnRafRef.current = requestAnimationFrame(step);
    },
    [cancelStageReturnAnimation, setStagePinned],
  );

  const scheduleCompactReflow = useCallback(() => {
    if (!landscapeModeRef.current) return;
    setCompactReflowTick((v) => v + 1);
  }, []);

  const syncComposerClearance = useCallback(() => {
    const root = document.documentElement;
    const shell = composerShellRef.current;
    const composerVisible =
      Boolean(hostConfigRef.current.effective_permissions.allow_chatbox_send) &&
      (!landscapeModeRef.current || compactChatboxOpenRef.current);
    if (!composerVisible || !shell) {
      root.style.setProperty("--composer-clearance", landscapeModeRef.current ? "12px" : "22px");
      if (landscapeModeRef.current) scheduleCompactReflow();
      return;
    }
    const h = Math.max(54, Math.round(shell.offsetHeight || 54));
    root.style.setProperty(
      "--composer-clearance",
      `${h + (landscapeModeRef.current ? 18 : 26)}px`,
    );
    if (landscapeModeRef.current) {
      if (prefsRef.current.compactScrollMode === "scroll") autoScrollCompactToBottom();
      else scheduleCompactReflow();
    } else if (pinnedBottomRef.current) {
      autoScrollStageToBottom();
    }
  }, [autoScrollCompactToBottom, autoScrollStageToBottom, scheduleCompactReflow]);

  // Preserve scroll anchor after prepending older history, or auto-scroll when pinned
  useLayoutEffect(() => {
    if (pendingOlderAnchorRef.current && stageRef.current) {
      const { prevScrollHeight, prevScrollTop } = pendingOlderAnchorRef.current;
      pendingOlderAnchorRef.current = null;
      const stage = stageRef.current;
      const delta = stage.scrollHeight - prevScrollHeight;
      stage.scrollTop = prevScrollTop + Math.max(0, delta);
      stagePrevScrollTopRef.current = stage.scrollTop;
      if (stage.scrollHeight - stage.scrollTop - stage.clientHeight > STAGE_BOTTOM_THRESHOLD) {
        setStagePinned(false);
      }
      return;
    }
    if (!landscapeMode && pinnedBottom) {
      autoScrollStageToBottom();
    }
  }, [subtitles, partials, translationPartials, rubyVersion, landscapeMode, pinnedBottom, autoScrollStageToBottom, setStagePinned]);

  // Chatbox preference sync & preview
  const scheduleChatPreferencesSync = useCallback((draft: ChatDraftState) => {
    if (prefsSyncTimerRef.current !== null) window.clearTimeout(prefsSyncTimerRef.current);
    prefsSyncTimerRef.current = window.setTimeout(() => {
      prefsSyncTimerRef.current = null;
      if (!hostConfigRef.current.effective_permissions.allow_chatbox_send) return;
      void apiFetch("/api/v1/chatbox/preferences", {
        method: "PUT",
        body: JSON.stringify({
          follow_translation_settings: draft.followTranslationSettings,
          target_language:
            draft.customTargetLanguage || preferredMicTarget(translationStateRef.current, draft),
          send_mode: draft.sendMode,
          output_target: draft.outputTarget,
          overflow_policy: draft.overflowPolicy || "split",
        }),
      }).catch(() => undefined);
    }, 260);
  }, []);

  const scheduleChatPreview = useCallback((draftOverride?: ChatDraftState) => {
    if (previewTimerRef.current !== null) window.clearTimeout(previewTimerRef.current);
    const seq = ++previewSeqRef.current;
    const d = draftOverride || chatDraftRef.current;
    const ts = translationStateRef.current;
    if (!d.original.trim()) {
      setChatDraft((prev) => (prev.preview === null ? prev : { ...prev, preview: null }));
      return;
    }
    if (d.sendMode !== "original" && !isChatTranslationFresh(ts, d)) {
      setChatDraft((prev) => (prev.preview === null ? prev : { ...prev, preview: null }));
      return;
    }
    previewTimerRef.current = window.setTimeout(async () => {
      previewTimerRef.current = null;
      const cs = chatboxStateRef.current || {};
      try {
        const res = await apiFetch("/api/v1/chatbox/preview", {
          method: "POST",
          body: JSON.stringify({
            original: d.original,
            translation: d.sendMode === "original" ? null : d.translation,
            translation_origin: d.translationOrigin,
            source_language: d.sourceLanguage,
            target_language: effectiveChatTarget(translationStateRef.current, d),
            send_mode: d.sendMode,
            output_target: d.outputTarget,
            message_format: cs.message_format || "original_newline_translation",
            custom_format: cs.custom_format || null,
            overflow_policy: cs.osc_overflow_policy || d.overflowPolicy || "split",
          }),
        });
        if (seq !== previewSeqRef.current) return;
        if (res.ok) {
          const preview = (await res.json()) as ChatboxPreviewResponse;
          setChatDraft((prev) => ({ ...prev, preview }));
        }
      } catch {
        // Ignore transient preview errors
      }
    }, 160);
  }, []);

  const applyControlSnapshot = useCallback((data: ControlSnapshotPayload) => {
    if (data.host_config) {
      hostConfigRef.current = data.host_config;
      setHostConfig(data.host_config);
      const perms = data.host_config.effective_permissions;
      if (!perms.allow_chatbox_send) setComposerDetailsOpen(false);
      if (activePanelRef.current === "translation" && !perms.allow_translation_control) {
        setActivePanel(null);
      }
    }
    if (data.capture_state) {
      setCaptureState(data.capture_state);
    }
    if (data.ruby) {
      setRuby(data.ruby);
      document.documentElement.style.setProperty(
        "--vrcs-ruby-scale",
        String(data.ruby.font_scale || 0.55),
      );
    }
    if (data.translation_state) {
      translationStateRef.current = data.translation_state;
      setTranslationState(data.translation_state);
    }
    if (data.chatbox_state) {
      chatboxStateRef.current = data.chatbox_state;
      setChatboxState(data.chatbox_state);
      const p = data.chatbox_state.preferences;
      if (p && !chatDraftRef.current.initialized) {
        const nextTs = data.translation_state || translationStateRef.current;
        setChatDraft((prev) => {
          if (prev.initialized) return prev;
          return {
            ...prev,
            initialized: true,
            followTranslationSettings: p.follow_translation_settings !== false,
            customTargetLanguage: p.target_language || preferredMicTarget(nextTs, prev),
            sendMode: p.send_mode || "bilingual",
            outputTarget: p.output_target || "both",
            overflowPolicy:
              p.overflow_policy || data.chatbox_state?.osc_overflow_policy || "split",
          };
        });
      }
    }
  }, []);

  const disconnectWebSocket = useCallback(() => {
    if (wsReconnectTimerRef.current !== null) {
      window.clearTimeout(wsReconnectTimerRef.current);
      wsReconnectTimerRef.current = null;
    }
    if (wsRef.current) {
      wsRef.current.onclose = null;
      try {
        wsRef.current.close();
      } catch {
        // Ignore close errors
      }
      wsRef.current = null;
    }
  }, []);

  const loadBootstrapRef = useRef<() => Promise<void>>(async () => undefined);
  const checkAuthAndLoadRef = useRef<() => Promise<void>>(async () => undefined);
  const connectWebSocketRef = useRef<(isReconnect?: boolean) => void>(() => undefined);

  const scheduleWsReconnect = useCallback(() => {
    if (wsReconnectTimerRef.current !== null) return;
    const delay = wsBackoffMsRef.current + Math.floor(Math.random() * 200);
    wsBackoffMsRef.current = Math.min(wsBackoffMsRef.current * 1.8, 6000);
    wsReconnectTimerRef.current = window.setTimeout(() => {
      wsReconnectTimerRef.current = null;
      if (!authenticatedRef.current && requireAuthRef.current) {
        void checkAuthAndLoadRef.current();
      } else {
        connectWebSocketRef.current(true);
      }
    }, delay);
  }, []);

  const loadBootstrap = useCallback(async () => {
    const res = await apiFetch("/api/v1/bootstrap");
    if (res.status === 401) {
      setAuthenticated(false);
      disconnectWebSocket();
      return;
    }
    if (!res.ok) throw new Error("bootstrap_failed");
    const data = (await res.json()) as BootstrapResponse;
    const prevConv = conversationIdRef.current;
    conversationIdRef.current = data.conversation_id || null;
    if (prevConv !== conversationIdRef.current) {
      cancelStageReturnAnimation();
      setEnteringKeys(new Set());
      setStagePinned(true);
      setCompactPinned(true);
      setUnreadCount(0);
    }
    setSubtitles(Array.isArray(data.subtitles) ? data.subtitles : []);
    setHasMoreHistory(Boolean(data.has_more));
    setNextBeforeId(data.next_before_id ?? null);
    setLoadingOlder(false);
    setPartials(new Map());
    setTranslationPartials(new Map());
    setTranslatingIds(new Set());
    setFailedTranslations(new Map());
    rubyEngine.clearStreamState();
    applyControlSnapshot(data);
    requestAnimationFrame(() => {
      if (landscapeModeRef.current) {
        if (compactPinnedBottomRef.current) autoScrollCompactToBottom();
      } else if (pinnedBottomRef.current) {
        scrollToBottom(true);
      }
    });
  }, [
    applyControlSnapshot,
    autoScrollCompactToBottom,
    cancelStageReturnAnimation,
    disconnectWebSocket,
    rubyEngine,
    scrollToBottom,
    setCompactPinned,
    setStagePinned,
  ]);
  loadBootstrapRef.current = loadBootstrap;

  const clearSubtitleTransientState = useCallback(
    (subId: number) => {
      setTranslatingIds((prev) => {
        if (!prev.has(subId)) return prev;
        const next = new Set(prev);
        next.delete(subId);
        return next;
      });
      setTranslationPartials((prev) => {
        if (!prev.has(subId)) return prev;
        const next = new Map(prev);
        next.delete(subId);
        return next;
      });
      setFailedTranslations((prev) => {
        if (!prev.has(subId)) return prev;
        const next = new Map(prev);
        next.delete(subId);
        return next;
      });
      rubyEngine.deleteStreamPrefix(`tr:sub:${subId}:`);
    },
    [rubyEngine],
  );

  const handleWsMessage = useCallback(
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    (msg: any) => {
      switch (msg.type) {
        case "connected":
          applyControlSnapshot(msg);
          break;
        case "auth_revoked":
          setAuthenticated(false);
          disconnectWebSocket();
          void checkAuthAndLoadRef.current();
          break;
        case "resync_required":
        case "conversation_switched":
          void loadBootstrapRef.current().catch(() => undefined);
          break;
        case "capture_state_updated":
          if (msg.capture_state) setCaptureState(msg.capture_state);
          break;
        case "vrchat_mute_status":
          if (msg.capture_state) setCaptureState(msg.capture_state);
          setChatboxState((prev) => (prev ? { ...prev, vrchat_mute_status: msg.status } : prev));
          break;
        case "translation_state_updated":
          applyControlSnapshot(msg);
          scheduleChatPreview();
          break;
        case "speaker_updated":
          if (msg.speaker && msg.speaker.id) {
            setSubtitles((prev) =>
              prev.map((s) =>
                s.speaker && s.speaker.id === msg.speaker.id
                  ? { ...s, speaker: msg.speaker }
                  : s,
              ),
            );
            setPartials((prev) => {
              let changed = false;
              const next = new Map(prev);
              for (const [k, p] of next.entries()) {
                if (p.speaker && p.speaker.id === msg.speaker.id) {
                  next.set(k, { ...p, speaker: msg.speaker });
                  changed = true;
                }
              }
              return changed ? next : prev;
            });
          }
          break;
        case "partial":
          setPartials((prev) => {
            const next = new Map(prev);
            const src = msg.source || "speaker";
            next.set(`${src}:${msg.utterance_id}`, {
              utterance_id: msg.utterance_id,
              source_utterance_id: msg.utterance_id,
              source: src,
              text: msg.text || "",
              language: msg.language || msg.detected_language || null,
              speaker: msg.speaker || null,
            });
            return next;
          });
          break;
        case "live_translation_updated":
          setPartials((prev) => {
            const next = new Map(prev);
            const src = msg.source || "speaker";
            const uid = msg.source_utterance_id || msg.utterance_id;
            if (
              msg.source_utterance_id &&
              msg.utterance_id &&
              msg.source_utterance_id !== msg.utterance_id
            ) {
              next.delete(`${src}:${msg.utterance_id}`);
            }
            const previewOrig =
              msg.conversation_preview?.text || msg.completed_original || msg.text || "";
            const previewTrans =
              msg.conversation_preview?.translation || msg.translation || "";
            next.set(`${src}:${uid}`, {
              utterance_id: uid,
              source_utterance_id: msg.source_utterance_id || uid,
              source: src,
              text: previewOrig,
              language: msg.language || msg.detected_language || null,
              translation: previewTrans,
              target_language: msg.target_language || "",
              speaker: msg.speaker || null,
            });
            return next;
          });
          break;
        case "recognition_cancelled":
        case "failed":
          if (msg.utterance_id) {
            const key = `${msg.source || "speaker"}:${msg.utterance_id}`;
            rubyEngine.deleteStreamKey(`partial:${key}`);
            setPartials((prev) => {
              if (!prev.has(key)) return prev;
              const next = new Map(prev);
              next.delete(key);
              return next;
            });
          }
          break;
        case "recognition_reset":
          setPartials((prev) => {
            const next = new Map(prev);
            for (const key of Array.from(next.keys())) {
              if (!msg.source || key.startsWith(`${msg.source}:`)) {
                next.delete(key);
                rubyEngine.deleteStreamKey(`partial:${key}`);
              }
            }
            return next;
          });
          break;
        case "subtitle": {
          const sub = msg.subtitle as LanSubtitle | undefined;
          if (!sub) break;
          const src = sub.source || "speaker";
          const uid = msg.utterance_id || sub.utterance_id;
          setPartials((prev) => {
            const next = new Map(prev);
            if (uid) {
              next.delete(`${src}:${uid}`);
              rubyEngine.deleteStreamKey(`partial:${src}:${uid}`);
            } else {
              for (const [k, p] of Array.from(next.entries())) {
                if (p.source === src) next.delete(k);
              }
            }
            return next;
          });

          setSubtitles((prev) => {
            const existingIdx =
              sub.id != null ? prev.findIndex((x) => x.id === sub.id) : -1;
            if (existingIdx >= 0) {
              const next = prev.slice();
              next[existingIdx] = sub;
              return next;
            }
            const next = [...prev, sub];
            const key = subtitleKey(sub, next.length - 1);
            setEnteringKeys((ek) => {
              const nextEk = new Set(ek);
              nextEk.add(key);
              return nextEk;
            });
            const inCompactScroll =
              landscapeModeRef.current && prefsRef.current.compactScrollMode === "scroll";
            const following = inCompactScroll
              ? compactPinnedBottomRef.current
              : pinnedBottomRef.current;
            if (!following && (!landscapeModeRef.current || inCompactScroll)) {
              setUnreadCount((c) => c + 1);
            }
            if (next.length > 600) {
              const evicted = next.splice(0, next.length - 600);
              for (const old of evicted) {
                if (old && old.id != null) clearSubtitleTransientState(old.id);
              }
              setHasMoreHistory(true);
            }
            return next;
          });
          break;
        }
        case "translation_started":
          if (msg.subtitle_id != null) {
            setTranslatingIds((prev) => {
              const next = new Set(prev);
              next.add(msg.subtitle_id);
              return next;
            });
            setFailedTranslations((prev) => {
              const existing = prev.get(msg.subtitle_id);
              if (!existing || !existing.has(msg.target_language)) return prev;
              const next = new Map(prev);
              const nextSet = new Set(existing);
              nextSet.delete(msg.target_language);
              next.set(msg.subtitle_id, nextSet);
              return next;
            });
          }
          break;
        case "translation_partial":
          if (msg.subtitle_id != null) {
            setTranslationPartials((prev) => {
              const next = new Map(prev);
              const inner = new Map(next.get(msg.subtitle_id) || []);
              inner.set(msg.target_language, msg.text || "");
              next.set(msg.subtitle_id, inner);
              return next;
            });
          }
          break;
        case "translation_completed":
          if (msg.subtitle_id != null && msg.translation) {
            setTranslatingIds((prev) => {
              if (!prev.has(msg.subtitle_id)) return prev;
              const next = new Set(prev);
              next.delete(msg.subtitle_id);
              return next;
            });
            setTranslationPartials((prev) => {
              const inner = prev.get(msg.subtitle_id);
              if (!inner || !inner.has(msg.translation.target_language)) return prev;
              const next = new Map(prev);
              const nextInner = new Map(inner);
              nextInner.delete(msg.translation.target_language);
              if (nextInner.size === 0) next.delete(msg.subtitle_id);
              else next.set(msg.subtitle_id, nextInner);
              return next;
            });
            rubyEngine.deleteStreamKey(
              `tr:sub:${msg.subtitle_id}:${msg.translation.target_language}`,
            );
            setSubtitles((prev) =>
              prev.map((s) => {
                if (s.id !== msg.subtitle_id) return s;
                const list = Array.isArray(s.translations) ? s.translations.slice() : [];
                const idx = list.findIndex(
                  (x) => x.target_language === msg.translation.target_language,
                );
                if (idx >= 0) list[idx] = msg.translation;
                else list.push(msg.translation);
                return { ...s, translations: list };
              }),
            );
          }
          break;
        case "translations_replaced":
          if (msg.subtitle_id != null && Array.isArray(msg.translations)) {
            clearSubtitleTransientState(msg.subtitle_id);
            setSubtitles((prev) =>
              prev.map((s) =>
                s.id === msg.subtitle_id ? { ...s, translations: msg.translations } : s,
              ),
            );
          }
          break;
        case "translation_failed":
          if (msg.subtitle_id != null) {
            setTranslatingIds((prev) => {
              if (!prev.has(msg.subtitle_id)) return prev;
              const next = new Set(prev);
              next.delete(msg.subtitle_id);
              return next;
            });
            setTranslationPartials((prev) => {
              const inner = prev.get(msg.subtitle_id);
              if (!inner || !inner.has(msg.target_language)) return prev;
              const next = new Map(prev);
              const nextInner = new Map(inner);
              nextInner.delete(msg.target_language);
              if (nextInner.size === 0) next.delete(msg.subtitle_id);
              else next.set(msg.subtitle_id, nextInner);
              return next;
            });
            rubyEngine.deleteStreamKey(`tr:sub:${msg.subtitle_id}:${msg.target_language}`);
            setFailedTranslations((prev) => {
              const next = new Map(prev);
              const nextSet = new Set(next.get(msg.subtitle_id) || []);
              nextSet.add(msg.target_language || "default");
              next.set(msg.subtitle_id, nextSet);
              return next;
            });
          }
          break;
      }
    },
    [
      applyControlSnapshot,
      clearSubtitleTransientState,
      disconnectWebSocket,
      rubyEngine,
      scheduleChatPreview,
    ],
  );

  const connectWebSocket = useCallback(
    (isReconnect = false) => {
      disconnectWebSocket();
      setConnection("connecting");
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      const socket = new WebSocket(`${proto}//${window.location.host}/api/v1/ws`);
      wsRef.current = socket;

      socket.onopen = () => {
        wsBackoffMsRef.current = 800;
        setConnection("connected");
        if (isReconnect) {
          void loadBootstrapRef.current().catch(() => undefined);
        }
      };

      socket.onmessage = (ev) => {
        try {
          handleWsMessage(JSON.parse(ev.data));
        } catch {
          // Ignore malformed WS frame
        }
      };

      socket.onclose = () => {
        if (wsRef.current !== socket) return;
        wsRef.current = null;
        setConnection("disconnected");
        scheduleWsReconnect();
      };
    },
    [disconnectWebSocket, handleWsMessage, scheduleWsReconnect],
  );
  connectWebSocketRef.current = connectWebSocket;

  const checkAuthAndLoad = useCallback(async () => {
    try {
      const res = await apiFetch("/api/v1/auth/status");
      if (!res.ok) throw new Error("status_failed");
      const data = (await res.json()) as {
        require_auth?: boolean;
        authenticated?: boolean;
      };
      setAuthChecked(true);
      setRequireAuth(Boolean(data.require_auth));
      setAuthenticated(Boolean(data.authenticated));
      if (data.authenticated) {
        await loadBootstrapRef.current();
        connectWebSocketRef.current(false);
      } else {
        disconnectWebSocket();
      }
    } catch {
      setAuthChecked(true);
      setConnection("disconnected");
      scheduleWsReconnect();
    }
  }, [disconnectWebSocket, scheduleWsReconnect]);
  checkAuthAndLoadRef.current = checkAuthAndLoad;

  // Boot effect
  useEffect(() => {
    let active = true;
    (async () => {
      const qrKey = consumeHashQrKey();
      if (qrKey) {
        try {
          await apiFetch("/api/v1/session", {
            method: "POST",
            body: JSON.stringify({ key: qrKey }),
          });
        } catch {
          // Check auth status next
        }
      }
      if (active) {
        await checkAuthAndLoadRef.current();
      }
    })();

    return () => {
      active = false;
      disconnectWebSocket();
      cancelStageReturnAnimation();
    };
  }, [cancelStageReturnAnimation, disconnectWebSocket]);

  // Visual viewport & visibility/online reconnect
  useEffect(() => {
    const syncViewport = () => {
      const vv = window.visualViewport;
      if (!vv) return;
      document.documentElement.style.setProperty("--app-vh", `${Math.round(vv.height)}px`);
      if (vv.offsetTop > 0) window.scrollTo(0, 0);
      if (landscapeModeRef.current) {
        scheduleCompactReflow();
      } else if (pinnedBottomRef.current) {
        autoScrollStageToBottom();
      }
    };

    if (window.visualViewport) {
      window.visualViewport.addEventListener("resize", syncViewport);
      window.visualViewport.addEventListener("scroll", syncViewport);
      syncViewport();
    }

    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        void wakeLockRef.current?.reacquireIfNeeded();
        if (authenticatedRef.current && connectionRef.current !== "connected") {
          wsBackoffMsRef.current = 800;
          connectWebSocketRef.current(true);
        }
      }
    };

    const onOnline = () => {
      if (authenticatedRef.current && connectionRef.current !== "connected") {
        wsBackoffMsRef.current = 800;
        connectWebSocketRef.current(true);
      }
    };

    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("online", onOnline);
    return () => {
      if (window.visualViewport) {
        window.visualViewport.removeEventListener("resize", syncViewport);
        window.visualViewport.removeEventListener("scroll", syncViewport);
      }
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("online", onOnline);
    };
  }, [autoScrollStageToBottom, scheduleCompactReflow]);

  // Bind stage scroll guards, ResizeObserver, and keyboard scroll shortcuts
  const showMainShell = authChecked && (authenticated || !requireAuth);

  useEffect(() => {
    if (!showMainShell) return;
    const stage = stageRef.current;
    if (!stage) return;
    stagePrevScrollTopRef.current = stage.scrollTop;

    const detachGuards = attachScrollFollowGuards(stage, {
      threshold: STAGE_BOTTOM_THRESHOLD,
      isActive: () => !landscapeModeRef.current,
      isPinned: () => pinnedBottomRef.current,
      setPinned: setStagePinned,
      isAnimating: () => stageReturnRafRef.current !== null,
      isLandscapeMode: () => landscapeModeRef.current,
      getPrevTop: () => stagePrevScrollTopRef.current,
      setPrevTop: (v) => {
        stagePrevScrollTopRef.current = v;
      },
    });

    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.defaultPrevented || ev.altKey || ev.metaKey) return;
      if (
        activePanelRef.current ||
        filterMenuOpenRef.current ||
        composerDetailsOpenRef.current ||
        document.querySelector(".dropdown-menu-floating")
      ) {
        return;
      }
      const inCompactScroll =
        landscapeModeRef.current && prefsRef.current.compactScrollMode === "scroll";
      const activeEl = inCompactScroll
        ? compactStackRef.current
        : !landscapeModeRef.current
          ? stageRef.current
          : null;
      if (!activeEl) return;
      const target = ev.target instanceof Element ? ev.target : null;
      if (
        target &&
        target !== document.body &&
        target !== document.documentElement &&
        !activeEl.contains(target)
      ) {
        return;
      }
      if (isEditableTarget(target)) return;
      if (ev.ctrlKey && ev.key !== "Home" && ev.key !== "End") return;
      const reverseSpace =
        ev.key === " " && ev.shiftKey && !target?.closest('button, a[href], [role="button"]');
      if (
        ev.key === "ArrowUp" ||
        ev.key === "PageUp" ||
        ev.key === "Home" ||
        reverseSpace
      ) {
        if (activeEl.scrollTop > 0) {
          if (inCompactScroll) setCompactPinned(false);
          else setStagePinned(false);
        }
      } else if (ev.key === "End" || ev.key === "ArrowDown" || ev.key === "PageDown") {
        const maxTop = Math.max(0, activeEl.scrollHeight - activeEl.clientHeight);
        const threshold = inCompactScroll ? COMPACT_BOTTOM_THRESHOLD : STAGE_BOTTOM_THRESHOLD;
        if (ev.key === "End" || maxTop - activeEl.scrollTop <= threshold) {
          if (inCompactScroll) setCompactPinned(true);
          else setStagePinned(true);
        }
      }
    };
    document.addEventListener("keydown", onKeyDown);

    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver === "function") {
      ro = new ResizeObserver(() => {
        if (landscapeModeRef.current) return;
        if (pinnedBottomRef.current) {
          autoScrollStageToBottom();
        } else if (stage.scrollHeight - stage.clientHeight <= 1) {
          setStagePinned(true);
        }
      });
      ro.observe(stage);
      if (stage.firstElementChild) {
        ro.observe(stage.firstElementChild, { box: "border-box" });
      }
    }

    return () => {
      detachGuards();
      document.removeEventListener("keydown", onKeyDown);
      ro?.disconnect();
    };
  }, [showMainShell, autoScrollStageToBottom, setCompactPinned, setStagePinned]);

  // Bind compact stage observers & scroll guards
  useEffect(() => {
    if (!showMainShell) return;
    const contentEl = compactContentRef.current;
    const stackEl = compactStackRef.current;
    if (!contentEl && !stackEl) return;

    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver === "function") {
      ro = new ResizeObserver(() => {
        if (!landscapeModeRef.current) return;
        if (prefsRef.current.compactScrollMode === "scroll") {
          if (compactPinnedBottomRef.current) {
            autoScrollCompactToBottom();
          } else if (stackEl && stackEl.scrollHeight - stackEl.clientHeight <= 1) {
            setCompactPinned(true);
          }
          return;
        }
        scheduleCompactReflow();
      });
      if (contentEl) ro.observe(contentEl);
      if (stackEl) ro.observe(stackEl);
    }

    let detachGuards: (() => void) | null = null;
    if (stackEl) {
      compactPrevScrollTopRef.current = stackEl.scrollTop;
      detachGuards = attachScrollFollowGuards(stackEl, {
        threshold: COMPACT_BOTTOM_THRESHOLD,
        isActive: () =>
          landscapeModeRef.current && prefsRef.current.compactScrollMode === "scroll",
        isPinned: () => compactPinnedBottomRef.current,
        setPinned: setCompactPinned,
        isLandscapeMode: () => landscapeModeRef.current,
        getPrevTop: () => compactPrevScrollTopRef.current,
        setPrevTop: (v) => {
          compactPrevScrollTopRef.current = v;
        },
      });
    }

    return () => {
      ro?.disconnect();
      detachGuards?.();
    };
  }, [showMainShell, autoScrollCompactToBottom, scheduleCompactReflow, setCompactPinned]);

  // Bind composer shell ResizeObserver
  useEffect(() => {
    if (!showMainShell) return;
    const shell = composerShellRef.current;
    let ro: ResizeObserver | null = null;
    if (shell && typeof ResizeObserver === "function") {
      ro = new ResizeObserver(() => syncComposerClearance());
      ro.observe(shell);
    }
    syncComposerClearance();
    return () => {
      ro?.disconnect();
    };
  }, [showMainShell, landscapeMode, compactChatboxOpen, hostConfig, syncComposerClearance]);

  // Compact header idle timer & selection freeze
  const wakeCompactHeader = useCallback(() => {
    if (!landscapeModeRef.current) return;
    setCompactHeaderIdle(false);
    if (compactIdleTimerRef.current !== null) {
      window.clearTimeout(compactIdleTimerRef.current);
      compactIdleTimerRef.current = null;
    }
    if (
      compactFontOpenRef.current ||
      compactChatboxOpenRef.current ||
      composerDetailsOpenRef.current ||
      activePanelRef.current
    ) {
      return;
    }
    compactIdleTimerRef.current = window.setTimeout(() => {
      compactIdleTimerRef.current = null;
      if (
        !landscapeModeRef.current ||
        compactFontOpenRef.current ||
        compactChatboxOpenRef.current ||
        composerDetailsOpenRef.current
      ) {
        return;
      }
      setCompactHeaderIdle(true);
    }, 3500);
  }, []);

  const setLandscapeModeAsync = useCallback(
    async (enable: boolean) => {
      if (enable) {
        cancelStageReturnAnimation();
        landscapeModeRef.current = true;
        setLandscapeMode(true);
        setCompactChatboxOpen(false);
        setCompactFontOpen(false);
        setCompactHeaderIdle(false);
        setCompactPinned(true);
        setUnreadCount(0);
        setActivePanel(null);
        setFilterMenuOpen(false);
        setComposerDetailsOpen(false);
        wakeCompactHeader();

        const docEl = document.documentElement as HTMLElement & {
          webkitRequestFullscreen?: (options?: FullscreenOptions) => Promise<void>;
        };
        const doc = document as Document & { webkitFullscreenElement?: Element | null };
        const reqFs = docEl.requestFullscreen || docEl.webkitRequestFullscreen;
        if (typeof reqFs === "function" && !doc.fullscreenElement && !doc.webkitFullscreenElement) {
          try {
            await reqFs.call(docEl, { navigationUI: "hide" });
            enteredNativeFullscreenRef.current = true;
          } catch {
            enteredNativeFullscreenRef.current = false;
          }
        }
        const orient = screen.orientation as ScreenOrientation & {
          lock?: (orientation: string) => Promise<void>;
        };
        if (orient && typeof orient.lock === "function") {
          try {
            await orient.lock("landscape");
          } catch {
            // CSS portrait fallback handles rotation
          }
        }
        scheduleCompactReflow();
        return;
      }

      landscapeModeRef.current = false;
      setLandscapeMode(false);
      setCompactChatboxOpen(false);
      setCompactFontOpen(false);
      setCompactHeaderIdle(false);
      if (compactIdleTimerRef.current !== null) {
        window.clearTimeout(compactIdleTimerRef.current);
        compactIdleTimerRef.current = null;
      }

      if (screen.orientation && typeof screen.orientation.unlock === "function") {
        try {
          screen.orientation.unlock();
        } catch {
          // Ignore unlock failure
        }
      }
      const doc = document as Document & {
        webkitFullscreenElement?: Element | null;
        webkitExitFullscreen?: () => Promise<void>;
      };
      if (doc.fullscreenElement || doc.webkitFullscreenElement) {
        enteredNativeFullscreenRef.current = false;
        const exitFs = doc.exitFullscreen || doc.webkitExitFullscreen;
        if (typeof exitFs === "function") {
          try {
            await exitFs.call(doc);
          } catch {
            // Ignore exit failure
          }
        }
      }
      requestAnimationFrame(() => {
        if (pinnedBottomRef.current) scrollToBottom(true);
      });
    },
    [cancelStageReturnAnimation, scheduleCompactReflow, scrollToBottom, setCompactPinned, wakeCompactHeader],
  );

  // Global fullscreenchange, user activity wake, selection freeze, and Escape stack
  useEffect(() => {
    const onNativeFullscreenChange = () => {
      const doc = document as Document & { webkitFullscreenElement?: Element | null };
      const inFs = Boolean(doc.fullscreenElement || doc.webkitFullscreenElement);
      if (!inFs && enteredNativeFullscreenRef.current && landscapeModeRef.current) {
        enteredNativeFullscreenRef.current = false;
        void setLandscapeModeAsync(false);
      } else if (landscapeModeRef.current) {
        scheduleCompactReflow();
      }
    };
    document.addEventListener("fullscreenchange", onNativeFullscreenChange);
    document.addEventListener("webkitfullscreenchange", onNativeFullscreenChange);

    const onActivity = () => {
      if (landscapeModeRef.current) wakeCompactHeader();
    };
    const activityEvents = ["pointerdown", "pointermove", "touchstart", "wheel", "keydown"] as const;
    activityEvents.forEach((ev) => document.addEventListener(ev, onActivity, { passive: true }));

    const onSelectionChange = () => {
      if (!landscapeModeRef.current) return;
      const compactEl = document.getElementById("compact-stage");
      const sel = window.getSelection();
      const hasSel = Boolean(
        compactEl &&
          sel &&
          !sel.isCollapsed &&
          (compactEl.contains(sel.anchorNode) || compactEl.contains(sel.focusNode)),
      );
      setCompactSelectionFrozen((prev) => {
        if (prev !== hasSel && !hasSel) {
          scheduleCompactReflow();
        }
        return hasSel;
      });
    };
    document.addEventListener("selectionchange", onSelectionChange);

    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || isImeComposingEvent(event)) return;
      if (document.querySelector(".dropdown-menu-floating")) return;
      if (compactFontOpenRef.current) {
        event.preventDefault();
        setCompactFontOpen(false);
        wakeCompactHeader();
      } else if (activePanelRef.current) {
        event.preventDefault();
        if (activePanelRef.current === "translation") {
          if (pendingTransDiscardRef.current) {
            setPendingTransDiscard(null);
          } else if (transDirtyRef.current) {
            setPendingTransDiscard({ kind: "close" });
          } else {
            setActivePanel(null);
          }
        } else {
          setActivePanel(null);
        }
      } else if (filterMenuOpenRef.current) {
        event.preventDefault();
        setFilterMenuOpen(false);
      } else if (composerDetailsOpenRef.current) {
        event.preventDefault();
        setComposerDetailsOpen(false);
        composerInputRef.current?.focus();
      } else if (landscapeModeRef.current && compactChatboxOpenRef.current) {
        event.preventDefault();
        setCompactChatboxOpen(false);
        wakeCompactHeader();
      } else if (landscapeModeRef.current) {
        event.preventDefault();
        void setLandscapeModeAsync(false);
      }
    };
    document.addEventListener("keydown", onEscape);

    return () => {
      document.removeEventListener("fullscreenchange", onNativeFullscreenChange);
      document.removeEventListener("webkitfullscreenchange", onNativeFullscreenChange);
      activityEvents.forEach((ev) => document.removeEventListener(ev, onActivity));
      document.removeEventListener("selectionchange", onSelectionChange);
      document.removeEventListener("keydown", onEscape);
    };
  }, [scheduleCompactReflow, setLandscapeModeAsync, wakeCompactHeader]);

  // PIN Auth handlers
  const submitPin = useCallback(
    async (code: string) => {
      if (pinBusy || code.length !== 6) return;
      setPinBusy(true);
      setPinError("");
      try {
        const res = await apiFetch("/api/v1/session", {
          method: "POST",
          body: JSON.stringify({ pin: code }),
        });
        if (res.ok) {
          setPinInput("");
          setAuthenticated(true);
          setPinBusy(false);
          await loadBootstrapRef.current();
          connectWebSocketRef.current(false);
          return;
        }
        setPinInput("");
        setPinError(
          res.status === 429 ? t("lanDisplay.authRateLimited") : t("lanDisplay.authInvalid"),
        );
      } catch {
        setPinError(t("lanDisplay.disconnected"));
      }
      setPinBusy(false);
    },
    [pinBusy, t],
  );

  const handlePinKey = useCallback(
    (key: string) => {
      if (pinBusy) return;
      setPinError("");
      if (key === "C") {
        setPinInput("");
      } else if (key === "⌫") {
        setPinInput((prev) => prev.slice(0, -1));
      } else if (/^\d$/.test(key)) {
        setPinInput((prev) => {
          if (prev.length >= 6) return prev;
          const next = prev + key;
          if (next.length === 6) {
            void submitPin(next);
          }
          return next;
        });
      }
    },
    [pinBusy, submitPin],
  );

  const handlePinPaste = useCallback(
    (digits: string) => {
      setPinError("");
      setPinInput(digits);
      if (digits.length === 6) {
        void submitPin(digits);
      }
    },
    [submitPin],
  );

  // Actions
  const handleToggleAwake = useCallback(async () => {
    const wantEnable = !keepAwake;
    const next = await wakeLockRef.current!.setEnabled(wantEnable);
    setKeepAwake(next);
    if (wantEnable && !next) {
      showToast(t("lanDisplay.wakeLockFailed"), "error");
    }
  }, [keepAwake, showToast, t]);

  const handleLoadOlder = useCallback(async () => {
    if (loadingOlder || !hasMoreHistory || nextBeforeId == null) return;
    setLoadingOlder(true);
    const stage = stageRef.current;
    const prevScrollHeight = stage ? stage.scrollHeight : 0;
    const prevScrollTop = stage ? stage.scrollTop : 0;
    const result = await apiRequestJson<{
      subtitles?: LanSubtitle[];
      has_more?: boolean;
      next_before_id?: number | null;
    }>(`/api/v1/subtitles?before_id=${encodeURIComponent(nextBeforeId)}`);
    if (result.kind === "ok") {
      const data = result.data;
      const older = Array.isArray(data.subtitles) ? data.subtitles : [];
      setSubtitles((prev) => {
        const existingIds = new Set(prev.map((s) => s.id).filter((id) => id != null));
        const uniqueOlder = older.filter((s) => s.id == null || !existingIds.has(s.id));
        if (uniqueOlder.length > 0) {
          cancelStageReturnAnimation();
          pendingOlderAnchorRef.current = { prevScrollHeight, prevScrollTop };
          return uniqueOlder.concat(prev);
        }
        return prev;
      });
      setHasMoreHistory(Boolean(data.has_more));
      setNextBeforeId(data.next_before_id ?? null);
    } else {
      showToast(resolveLanApiError(result, t, "lanDisplay.loadOlderFailed"), "error");
    }
    setLoadingOlder(false);
  }, [cancelStageReturnAnimation, hasMoreHistory, loadingOlder, nextBeforeId, showToast, t]);

  const handleCopySubtitle = useCallback(
    async (sub: LanSubtitle) => {
      if (sub.id == null) return;
      const payload = buildCopyPayloadForSubtitle(
        sub,
        hostConfigRef.current,
        prefsRef.current,
        translationPartials,
      );
      const ok = await copyTextUniversal(payload);
      if (ok) {
        const id = sub.id;
        setCopiedSubId(id);
        showToast(t("lanDisplay.copySuccess"));
        window.setTimeout(() => {
          setCopiedSubId((cur) => (cur === id ? null : cur));
        }, 1600);
      } else {
        showToast(t("lanDisplay.copyFailed"), "error");
      }
    },
    [showToast, t, translationPartials],
  );

  const handleTranslateSubtitle = useCallback(
    async (id: number) => {
      if (!Number.isInteger(id) || translatingIds.has(id)) return;
      setTranslatingIds((prev) => {
        const next = new Set(prev);
        next.add(id);
        return next;
      });
      const result = await apiRequestJson(`/api/v1/subtitles/${id}/translate`, {
        method: "POST",
        body: "{}",
      });
      if (result.kind !== "ok") {
        setTranslatingIds((prev) => {
          const next = new Set(prev);
          next.delete(id);
          return next;
        });
        if (result.kind !== "network") {
          setFailedTranslations((prev) => {
            const next = new Map(prev);
            const set = new Set(next.get(id) || []);
            set.add("default");
            next.set(id, set);
            return next;
          });
        }
        showToast(resolveLanApiError(result, t, "lanDisplay.transFailed"), "error");
      }
    },
    [showToast, t, translatingIds],
  );

  // Chatbox actions
  const handleChatTranslate = useCallback(async () => {
    const d = chatDraftRef.current;
    if (!d.original.trim() || d.busyStage !== null) return;
    const reqOriginal = d.original;
    const reqTarget = effectiveChatTarget(translationStateRef.current, d);
    setChatDraft((prev) => ({ ...prev, busyStage: "translate", error: "" }));
    const result = await apiRequestJson<{
      text?: string;
      provider?: string;
      model?: string | null;
      source_language?: string | null;
    }>("/api/v1/chatbox/translate", {
      method: "POST",
      body: JSON.stringify({
        text: reqOriginal,
        target_language: reqTarget,
      }),
    });
    if (result.kind === "ok") {
      const data = result.data;
      setChatDraft((prev) => {
        const next: ChatDraftState = {
          ...prev,
          translation: data.text || "",
          translationOrigin: { provider: data.provider || "api", model: data.model || null },
          sourceLanguage: data.source_language || null,
          translationBasis: { original: reqOriginal, targetLanguage: reqTarget },
          busyStage: null,
        };
        scheduleChatPreview(next);
        return next;
      });
      return;
    }
    setChatDraft((prev) => ({
      ...prev,
      busyStage: null,
      error: resolveLanApiError(result, t, "lanDisplay.transFailed"),
    }));
  }, [scheduleChatPreview, t]);

  const handleChatSubmit = useCallback(async () => {
    const d = chatDraftRef.current;
    const ts = translationStateRef.current;
    const s = computeComposerSendState(chatboxStateRef.current, ts, d);
    if (!s.canSend) return;

    const usesTranslation = d.sendMode !== "original";
    const fresh = isChatTranslationFresh(ts, d);
    const autoTranslate = usesTranslation && !fresh;
    const targetLang = effectiveChatTarget(ts, d);

    setChatDraft((prev) => ({
      ...prev,
      busyStage: autoTranslate ? "translate" : "send",
      error: "",
    }));

    const result = await apiRequestJson<{
      original?: string;
      translation?: string;
    }>("/api/v1/chatbox/send", {
      method: "POST",
      body: JSON.stringify({
        original: d.original,
        translation: !usesTranslation ? null : fresh ? d.translation : null,
        translation_origin: fresh ? d.translationOrigin : null,
        source_language: fresh ? d.sourceLanguage : null,
        target_language: usesTranslation ? targetLang : null,
        send_mode: d.sendMode,
        output_target: d.outputTarget,
        auto_translate: autoTranslate,
      }),
    });
    if (result.kind === "ok") {
      const data = result.data;
      setChatDraft((prev) => ({
        ...prev,
        recent: [
          {
            original: data.original || d.original,
            translation: data.translation || (fresh ? d.translation : ""),
          },
          ...prev.recent,
        ].slice(0, 5),
        original: "",
        translation: "",
        translationOrigin: null,
        sourceLanguage: null,
        translationBasis: null,
        preview: null,
        busyStage: null,
      }));
      requestAnimationFrame(() => composerInputRef.current?.focus());
      if (landscapeModeRef.current) {
        setCompactPinned(true);
        autoScrollCompactToBottom();
      } else {
        scrollToBottom(true);
      }
      showToast(t("lanDisplay.sentToast"));
      return;
    }
    setChatDraft((prev) => ({
      ...prev,
      busyStage: null,
      error: resolveLanApiError(result, t, "lanDisplay.sendFailed"),
    }));
  }, [autoScrollCompactToBottom, scrollToBottom, setCompactPinned, showToast, t]);

  const handleClearUnitext = useCallback(async () => {
    if (clearingUnitextRef.current) return;
    clearingUnitextRef.current = true;
    setClearingUnitext(true);
    try {
      const result = await apiRequestJson("/api/v1/chatbox/clear-unitext", {
        method: "POST",
        body: "{}",
      });
      if (result.kind === "ok") {
        showToast(t("lanDisplay.unitextClearedToast"));
      } else {
        showToast(resolveLanApiError(result, t, "lanDisplay.clearUnitextFailed"), "error");
      }
    } finally {
      clearingUnitextRef.current = false;
      setClearingUnitext(false);
    }
  }, [showToast, t]);

  // Translation settings panel actions
  const resetTransDraftFromSnapshot = useCallback((snapshot: TranslationStateSnapshot) => {
    const initial = buildInitialTransDraft(snapshot);
    setTransDraft(initial);
    setTransBaseline(initial);
    setPendingTransDiscard(null);
  }, []);

  const requestCloseTranslationPanel = useCallback(() => {
    if (transDirtyRef.current) {
      setPendingTransDiscard({ kind: "close" });
      return;
    }
    setPendingTransDiscard(null);
    setActivePanel(null);
  }, []);

  const handleOpenPanel = useCallback(
    (panel: "view" | "translation") => {
      if (activePanelRef.current === "translation" && panel === "translation" && transDirtyRef.current) {
        setPendingTransDiscard({ kind: "close" });
        return;
      }
      if (panel === "translation" && translationStateRef.current) {
        resetTransDraftFromSnapshot(translationStateRef.current);
        setTransError("");
      } else {
        setPendingTransDiscard(null);
      }
      setActivePanel((prev) => (prev === panel ? null : panel));
      setFilterMenuOpen(false);
      setComposerDetailsOpen(false);
    },
    [resetTransDraftFromSnapshot],
  );

  const handleSwitchSession = useCallback(
    async (mode: "global" | "preset", presetId?: string) => {
      if (transBusyRef.current) return;
      transBusyRef.current = true;
      setTransBusy(true);
      setTransError("");
      setPendingTransDiscard(null);
      try {
        const body =
          mode === "preset" ? { mode: "preset", preset_id: presetId } : { mode: "global" };
        const result = await apiRequestJson<ControlSnapshotPayload>("/api/v1/language-session", {
          method: "POST",
          body: JSON.stringify(body),
        });
        if (result.kind === "ok") {
          applyControlSnapshot(result.data);
          if (result.data.translation_state) {
            resetTransDraftFromSnapshot(result.data.translation_state);
          }
          showToast(t("lanDisplay.savedToast"));
        } else {
          setTransError(resolveLanApiError(result, t, "lanDisplay.switchSessionFailed"));
        }
      } finally {
        transBusyRef.current = false;
        setTransBusy(false);
        scheduleChatPreview();
      }
    },
    [applyControlSnapshot, resetTransDraftFromSnapshot, scheduleChatPreview, showToast, t],
  );

  const requestSwitchSession = useCallback(
    (mode: "global" | "preset", presetId?: string) => {
      if (transBusyRef.current) return;
      if (transDirtyRef.current) {
        setPendingTransDiscard({ kind: "switch", mode, presetId });
        return;
      }
      void handleSwitchSession(mode, presetId);
    },
    [handleSwitchSession],
  );

  const handleConfirmTransDiscard = useCallback(() => {
    const action = pendingTransDiscardRef.current;
    if (!action || transBusyRef.current) return;
    setPendingTransDiscard(null);
    if (action.kind === "close") {
      setActivePanel(null);
      return;
    }
    void handleSwitchSession(action.mode, action.presetId);
  }, [handleSwitchSession]);

  const handleCancelTransDiscard = useCallback(() => {
    setPendingTransDiscard(null);
  }, []);

  const handleCommitTransSettings = useCallback(async () => {
    const ts = translationStateRef.current;
    if (!transDraft || !ts || transBusyRef.current) return;
    transBusyRef.current = true;
    setTransBusy(true);
    setTransError("");
    setPendingTransDiscard(null);
    const payload: Record<string, unknown> = {
      expected_revision: ts.revision,
      translation_mode: transDraft.translation_mode,
      speaker_targets: transDraft.speaker_targets,
      microphone_targets: transDraft.microphone_targets,
      osc_quick: {
        enabled: transDraft.osc_enabled,
        preserve_original_text: transDraft.osc_preserve_original,
        unitext_enabled: transDraft.unitext_enabled,
      },
    };
    if (transDraft.new_preset_name.trim()) {
      payload.save_as_preset_name = transDraft.new_preset_name.trim();
    }
    try {
      const result = await apiRequestJson<ControlSnapshotPayload>("/api/v1/translation-settings", {
        method: "PATCH",
        body: JSON.stringify(payload),
      });
      if (result.kind === "ok") {
        applyControlSnapshot(result.data);
        if (result.data.translation_state) {
          resetTransDraftFromSnapshot(result.data.translation_state);
        }
        showToast(t("lanDisplay.savedToast"));
      } else if (result.kind === "http" && result.status === 409 && result.code === "settings.stale") {
        await loadBootstrapRef.current();
        if (translationStateRef.current) {
          resetTransDraftFromSnapshot(translationStateRef.current);
        }
        setTransError(resolveLanApiError(result, t, "lanDisplay.settingsStaleReloaded"));
      } else {
        setTransError(resolveLanApiError(result, t, "lanDisplay.saveSettingsFailed"));
      }
    } finally {
      transBusyRef.current = false;
      setTransBusy(false);
      scheduleChatPreview();
    }
  }, [
    applyControlSnapshot,
    resetTransDraftFromSnapshot,
    scheduleChatPreview,
    showToast,
    t,
    transDraft,
  ]);

  const activeTargetLanguages = useMemo(
    () => collectActiveTargetLanguages(translationState, subtitles),
    [translationState, subtitles],
  );

  // Reset invalid targetFilter if active languages changed
  useEffect(() => {
    if (
      prefs.targetFilter !== "all" &&
      activeTargetLanguages.length > 0 &&
      !activeTargetLanguages.includes(prefs.targetFilter)
    ) {
      setPrefs((prev) => ({ ...prev, targetFilter: "all" }));
    }
  }, [activeTargetLanguages, prefs.targetFilter]);

  if (!authChecked) {
    return (
      <div className="stage-empty">
        <div className="empty-stage">
          <strong>{t("lanDisplay.connecting")}</strong>
        </div>
      </div>
    );
  }

  if (!authenticated && requireAuth) {
    return (
      <AuthScreen
        pinInput={pinInput}
        pinError={pinError}
        pinBusy={pinBusy}
        onPinKey={handlePinKey}
        onPinPaste={handlePinPaste}
        onPinSubmit={() => void submitPin(pinInput)}
      />
    );
  }

  const inCompactScroll = landscapeMode && prefs.compactScrollMode === "scroll";
  const isPinnedForLatestBtn = landscapeMode
    ? !inCompactScroll || compactPinnedBottom
    : pinnedBottom;
  const composerVisible =
    Boolean(hostConfig.effective_permissions.allow_chatbox_send) &&
    (!landscapeMode || compactChatboxOpen);

  return (
    <>
      <Topbar
        landscapeMode={landscapeMode}
        compactHeaderIdle={compactHeaderIdle}
        compactChatboxOpen={compactChatboxOpen}
        compactFontOpen={compactFontOpen}
        filterMenuOpen={filterMenuOpen}
        keepAwake={keepAwake}
        activePanel={activePanel}
        connection={connection}
        captureState={captureState}
        hostConfig={hostConfig}
        translationState={translationState}
        prefs={prefs}
        activeTargetLanguages={activeTargetLanguages}
        onEnterLandscape={() => void setLandscapeModeAsync(true)}
        onExitLandscape={() => void setLandscapeModeAsync(false)}
        onToggleCompactChatbox={() => {
          setCompactChatboxOpen((prev) => {
            const next = !prev;
            if (!next) setComposerDetailsOpen(false);
            else requestAnimationFrame(() => composerInputRef.current?.focus());
            return next;
          });
          setCompactFontOpen(false);
          wakeCompactHeader();
        }}
        onToggleCompactScroll={() => {
          setPrefs((prev) => ({
            ...prev,
            compactScrollMode: prev.compactScrollMode === "scroll" ? "fit" : "scroll",
          }));
          setCompactPinned(true);
          wakeCompactHeader();
        }}
        onToggleCompactFont={() => {
          setCompactFontOpen((prev) => !prev);
          wakeCompactHeader();
        }}
        onCloseCompactFont={() => {
          setCompactFontOpen(false);
          wakeCompactHeader();
        }}
        onStepCompactFont={(delta) => {
          setPrefs((prev) => ({
            ...prev,
            compactFontSize: normalizeCompactFontSize(prev.compactFontSize + delta),
          }));
          wakeCompactHeader();
        }}
        onToggleAwake={() => void handleToggleAwake()}
        onOpenPanel={handleOpenPanel}
        onToggleFilterMenu={() => {
          setFilterMenuOpen((prev) => {
            const next = !prev;
            if (next) setComposerDetailsOpen(false);
            return next;
          });
        }}
        onCloseFilterMenu={() => setFilterMenuOpen(false)}
        onTogglePref={(key) => {
          setPrefs((prev) => ({ ...prev, [key]: !prev[key] }));
        }}
        onFilterLang={(lang) => {
          setPrefs((prev) => ({ ...prev, targetFilter: lang }));
        }}
        onResetFilters={() => {
          setPrefs((prev) => ({
            ...prev,
            showSpeaker: true,
            showMic: true,
            showChatbox: true,
            targetFilter: "all",
          }));
        }}
      />

      <div className="stage-wrap">
        <SubtitleStage
          stageRef={stageRef}
          hidden={landscapeMode}
          subtitles={subtitles}
          partials={partials}
          translationPartials={translationPartials}
          translatingIds={translatingIds}
          failedTranslations={failedTranslations}
          copiedSubId={copiedSubId}
          hasMoreHistory={hasMoreHistory}
          loadingOlder={loadingOlder}
          hostConfig={hostConfig}
          captureState={captureState}
          translationState={translationState}
          chatboxState={chatboxState}
          prefs={prefs}
          rubyEngine={rubyEngine}
          rubyEnabled={rubyEnabled}
          rubyScript={rubyScript}
          rubyVersion={rubyVersion}
          enteringKeys={enteringKeys}
          onAnimationDone={(key) => {
            setEnteringKeys((prev) => {
              if (!prev.has(key)) return prev;
              const next = new Set(prev);
              next.delete(key);
              return next;
            });
          }}
          onLoadOlder={() => void handleLoadOlder()}
          onResetFilters={() => {
            setPrefs((prev) => ({
              ...prev,
              showSpeaker: true,
              showMic: true,
              showChatbox: true,
              targetFilter: "all",
            }));
          }}
          onCopySubtitle={(sub) => void handleCopySubtitle(sub)}
          onTranslateSubtitle={(id) => void handleTranslateSubtitle(id)}
        />

        <CompactStage
          visible={landscapeMode}
          contentRef={compactContentRef}
          stackRef={compactStackRef}
          selectionFrozen={compactSelectionFrozen}
          reflowTick={compactReflowTick}
          subtitles={subtitles}
          partials={partials}
          translationPartials={translationPartials}
          translatingIds={translatingIds}
          failedTranslations={failedTranslations}
          hostConfig={hostConfig}
          captureState={captureState}
          translationState={translationState}
          chatboxState={chatboxState}
          prefs={prefs}
          rubyEngine={rubyEngine}
          rubyEnabled={rubyEnabled}
          rubyScript={rubyScript}
          rubyVersion={rubyVersion}
          compactPinnedBottom={compactPinnedBottom}
          onCompactAutoScroll={autoScrollCompactToBottom}
          onSetCompactPinned={setCompactPinned}
        />

        <div className="scroll-btn-host" id="scroll-btn-host">
          {!isPinnedForLatestBtn && (
            <button
              type="button"
              className="scroll-latest-btn"
              data-action="scroll-latest"
              onClick={() => {
                if (inCompactScroll) {
                  setCompactPinned(true);
                  autoScrollCompactToBottom();
                } else {
                  scrollToBottom(false);
                }
              }}
            >
              <ArrowDown aria-hidden="true" />
              <span>
                {unreadCount > 0
                  ? `${t("lanDisplay.jumpLatest")} (${unreadCount})`
                  : t("lanDisplay.jumpLatest")}
              </span>
            </button>
          )}
        </div>

        <ChatboxComposer
          visible={composerVisible}
          detailsOpen={composerDetailsOpen}
          landscapeMode={landscapeMode}
          shellRef={composerShellRef}
          inputRef={composerInputRef}
          chatDraft={chatDraft}
          chatboxState={chatboxState}
          translationState={translationState}
          clearingUnitext={clearingUnitext}
          onToggleDetails={() => {
            setComposerDetailsOpen((prev) => {
              const next = !prev;
              if (next) setFilterMenuOpen(false);
              return next;
            });
          }}
          onCloseDetails={() => setComposerDetailsOpen(false)}
          onOriginalChange={(value) => {
            setChatDraft((prev) => {
              const next = { ...prev, original: value, error: "" };
              scheduleChatPreview(next);
              return next;
            });
          }}
          onTranslationChange={(value) => {
            setChatDraft((prev) => {
              const next: ChatDraftState = {
                ...prev,
                translation: value,
                translationBasis: value.trim()
                  ? {
                      original: prev.original,
                      targetLanguage: effectiveChatTarget(translationStateRef.current, prev),
                    }
                  : null,
                error: "",
              };
              scheduleChatPreview(next);
              return next;
            });
          }}
          onTargetChange={(val) => {
            setChatDraft((prev) => {
              const next: ChatDraftState =
                val === FOLLOW_TRANSLATION_VALUE
                  ? { ...prev, followTranslationSettings: true, preview: null }
                  : {
                      ...prev,
                      followTranslationSettings: false,
                      customTargetLanguage: val,
                      preview: null,
                    };
              scheduleChatPreferencesSync(next);
              scheduleChatPreview(next);
              return next;
            });
          }}
          onSendModeChange={(mode: ChatSendMode) => {
            setChatDraft((prev) => {
              const next = { ...prev, sendMode: mode, preview: null, error: "" };
              scheduleChatPreferencesSync(next);
              scheduleChatPreview(next);
              return next;
            });
          }}
          onOutputTargetChange={(target: ChatOutputTarget) => {
            setChatDraft((prev) => {
              const next = { ...prev, outputTarget: target, preview: null };
              scheduleChatPreferencesSync(next);
              scheduleChatPreview(next);
              return next;
            });
          }}
          onTranslate={() => void handleChatTranslate()}
          onSubmit={() => void handleChatSubmit()}
          onLoadRecent={(idx) => {
            const item = chatDraftRef.current.recent[idx];
            if (!item) return;
            setChatDraft((prev) => {
              const next: ChatDraftState = {
                ...prev,
                original: item.original,
                translation: item.translation || "",
                translationBasis: item.translation
                  ? {
                      original: item.original,
                      targetLanguage: effectiveChatTarget(translationStateRef.current, prev),
                    }
                  : null,
              };
              scheduleChatPreview(next);
              return next;
            });
            requestAnimationFrame(() => composerInputRef.current?.focus());
          }}
          onClearUnitext={() => void handleClearUnitext()}
          onHeightChange={syncComposerClearance}
        />
      </div>

      <div id="panel-host">
        {activePanel === "view" && (
          <ViewSettingsPanel
            prefs={prefs}
            hostConfig={hostConfig}
            ruby={ruby}
            keepAwake={keepAwake}
            onClose={() => setActivePanel(null)}
            onSetPref={(key, val) => {
              setPrefs((prev) => ({ ...prev, [key]: val }));
            }}
            onTogglePref={(key) => {
              setPrefs((prev) => ({ ...prev, [key]: !prev[key] }));
            }}
            onToggleAwake={() => void handleToggleAwake()}
            onToggleRuby={() => {
              setPrefs((prev) => ({ ...prev, rubyEnabled: !effectiveRubyEnabled(ruby, prev) }));
            }}
            onSetRubyScript={(script) => {
              setPrefs((prev) => ({ ...prev, rubyScript: script }));
            }}
          />
        )}
        {activePanel === "translation" && translationState && transDraft && (
          <TranslationPanel
            translationState={translationState}
            draft={transDraft}
            busy={transBusy}
            dirty={transDirty}
            error={transError}
            pendingDiscard={pendingTransDiscard}
            onClose={requestCloseTranslationPanel}
            onSwitchSession={requestSwitchSession}
            onUpdateDraft={(updater) =>
              setTransDraft((prev) => (prev ? updater(prev) : prev))
            }
            onCommit={() => void handleCommitTransSettings()}
            onConfirmDiscard={handleConfirmTransDiscard}
            onCancelDiscard={handleCancelTransDiscard}
          />
        )}
      </div>

      <div id="toast-host">
        {toast && (
          <div
            className={`toast${toast.tone === "error" ? " error" : ""}`}
            role="status"
          >
            {toast.text}
          </div>
        )}
      </div>
    </>
  );
}
