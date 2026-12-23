import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { subtitlesApi } from "../subtitles/api";
import { chatboxApi } from "./api";
import { localizedError } from "../shared/app-utils";
import {
  type ChatboxDraft,
  applyChatboxPreferences,
  chatboxPreferencesFromDraft,
  clearSentDraft,
} from "./chatbox";
import {
  loadChatboxPreferences,
  saveChatboxPreferences,
} from "./chatbox-preferences";
import {
  type ChatboxContextState,
  computeChatboxEnforceOscLimit,
  getChatboxState,
  isChatboxTranslationFresh,
  resetChatboxStore,
  resolveChatboxDraftInput,
  updateChatboxState,
} from "./chatbox-store";
import { subscribeCoreStreamResync } from "../core-client/useCoreEventStream";
import { LatestWriteQueue } from "../shared/lib/latest-write-queue";
import type { ChatboxPreferences } from "./chatbox";
import type { ActiveLanguageSession } from "../core-client/types";
import type { ChatboxComposeInput } from "./types";
import type { Settings } from "../shared/protocol/settings";

function samePreferences(a: ChatboxPreferences, b: ChatboxPreferences): boolean {
  return a.follow_translation_settings === b.follow_translation_settings
    && a.target_language === b.target_language
    && a.send_mode === b.send_mode
    && a.output_target === b.output_target
    && a.overflow_policy === b.overflow_policy;
}

function sameContext(a: ChatboxContextState, b: ChatboxContextState): boolean {
  return a.available === b.available
    && a.open === b.open
    && a.preferencesReady === b.preferencesReady
    && a.preferredTarget === b.preferredTarget
    && a.roomScopeId === b.roomScopeId
    && a.oscEnabled === b.oscEnabled
    && a.unitextEnabled === b.unitextEnabled
    && a.oscMessageFormat === b.oscMessageFormat
    && a.oscCustomFormat === b.oscCustomFormat
    && a.oscOverflowPolicy === b.oscOverflowPolicy;
}

export function useChatboxWorkspace(
  settings: Settings | null,
  roomScopeId: string | null = null,
  languageSession?: ActiveLanguageSession,
) {
  const { t } = useTranslation();
  const available = settings !== null;
  const availableRef = useRef(available);
  availableRef.current = available;
  const [open, setOpen] = useState(false);
  const [preferencesReady, setPreferencesReady] = useState(false);
  const preferencesReadyRef = useRef(preferencesReady);
  preferencesReadyRef.current = preferencesReady;
  const preferencesRequested = useRef(false);
  const previewRequest = useRef(0);
  const previewTimerRef = useRef<number | null>(null);
  const syncQueueRef = useRef<LatestWriteQueue<ChatboxPreferences> | null>(null);
  syncQueueRef.current ??= new LatestWriteQueue((preferences) =>
    chatboxApi.syncPreferences(preferences).then(() => undefined, () => undefined)
  );

  const effectiveTranslation = languageSession && languageSession.kind !== "global"
    ? languageSession.translation
    : settings?.translation;
  const preferredTarget = effectiveTranslation?.microphone_targets[0]?.target_language ?? "ja";
  const oscEnabled = Boolean(settings?.osc?.enabled);
  const unitextEnabled = Boolean(settings?.features?.unitext !== false && settings?.unitext?.enabled);
  const oscMessageFormat = settings?.osc?.message_format ?? "original_newline_translation";
  const oscCustomFormat = settings?.osc?.custom_format ?? null;
  const oscOverflowPolicy = settings?.osc?.overflow_policy ?? "split";

  const context: ChatboxContextState = useMemo(() => ({
    available,
    open,
    preferencesReady,
    preferredTarget,
    roomScopeId,
    oscEnabled,
    unitextEnabled,
    oscMessageFormat,
    oscCustomFormat,
    oscOverflowPolicy,
  }), [
    available,
    open,
    oscCustomFormat,
    oscEnabled,
    oscMessageFormat,
    oscOverflowPolicy,
    preferencesReady,
    preferredTarget,
    roomScopeId,
    unitextEnabled,
  ]);

  const clearPreviewTimer = useCallback(() => {
    if (previewTimerRef.current !== null) {
      window.clearTimeout(previewTimerRef.current);
      previewTimerRef.current = null;
    }
  }, []);

  const schedulePreview = useCallback(() => {
    clearPreviewTimer();
    const requestId = ++previewRequest.current;
    const state = getChatboxState();
    const { draft, context: ctx } = state;
    if (!ctx.available || !ctx.preferencesReady || !ctx.open) return;
    const resolvedDraft = resolveChatboxDraftInput(draft, ctx);
    const translationFresh = isChatboxTranslationFresh(state, resolvedDraft);
    if (draft.send_mode !== "original" && !translationFresh) return;
    const enforceOscLimit = computeChatboxEnforceOscLimit(draft, ctx);
    previewTimerRef.current = window.setTimeout(() => {
      previewTimerRef.current = null;
      void chatboxApi.previewChatbox(resolvedDraft).then(
        (value) => {
          if (requestId === previewRequest.current) {
            updateChatboxState((current) => ({
              ...current,
              remotePreview: { draft: resolvedDraft, enforceOscLimit, value },
            }));
          }
        },
        () => {
          if (requestId === previewRequest.current) {
            updateChatboxState((current) => (
              current.remotePreview === null ? current : { ...current, remotePreview: null }
            ));
          }
        },
      );
    }, 180);
  }, [clearPreviewTimer]);

  useEffect(() => () => {
    clearPreviewTimer();
    ++previewRequest.current;
  }, [clearPreviewTimer]);

  useEffect(() => {
    const previous = getChatboxState().context;
    if (!sameContext(previous, context)) {
      updateChatboxState((current) => ({ ...current, context }));
    }
    schedulePreview();
  }, [context, schedulePreview]);

  useEffect(() => {
    if (!available) {
      setOpen(false);
      setPreferencesReady(false);
      preferencesReadyRef.current = false;
      preferencesRequested.current = false;
      clearPreviewTimer();
      ++previewRequest.current;
      resetChatboxStore();
      return;
    }
    if (preferencesRequested.current) return;
    preferencesRequested.current = true;
    void loadChatboxPreferences(preferredTarget).then((preferences) => {
      if (!availableRef.current) return;
      const nextState = updateChatboxState((current) => ({
        ...current,
        draft: applyChatboxPreferences(current.draft, preferences),
        context: { ...current.context, preferencesReady: true },
      }));
      preferencesReadyRef.current = true;
      setPreferencesReady(true);
      void syncQueueRef.current?.enqueue(chatboxPreferencesFromDraft(nextState.draft));
      schedulePreview();
    }, () => {
      preferencesRequested.current = false;
    });
  }, [available, clearPreviewTimer, preferredTarget, schedulePreview]);

  useEffect(() => {
    if (!available || !preferencesReady) return;
    return subscribeCoreStreamResync(() => {
      const preferences = chatboxPreferencesFromDraft(getChatboxState().draft);
      void syncQueueRef.current?.enqueue(preferences);
    });
  }, [available, preferencesReady]);

  const changeDraft = useCallback((next: ChatboxDraft) => {
    if (!preferencesReadyRef.current) return;
    const currentState = getChatboxState();
    const current = currentState.draft;
    const nextTranslationBasis = next.translation !== current.translation
      ? (next.translation?.trim()
          ? {
              original: next.original,
              targetLanguage: next.follow_translation_settings
                ? currentState.context.preferredTarget
                : next.target_language,
              roomScopeId: currentState.context.roomScopeId,
            }
          : null)
      : currentState.translationBasis;
    const currentPreferences = chatboxPreferencesFromDraft(current);
    const nextPreferences = chatboxPreferencesFromDraft(next);
    if (!samePreferences(currentPreferences, nextPreferences)) {
      void saveChatboxPreferences(nextPreferences);
      if (availableRef.current) {
        void syncQueueRef.current?.enqueue(nextPreferences);
      }
    }
    updateChatboxState((state) => ({
      ...state,
      draft: next,
      translationBasis: nextTranslationBasis,
      feedback: null,
    }));
    schedulePreview();
  }, [schedulePreview]);

  const show = useCallback(() => {
    if (!availableRef.current) return;
    setOpen(true);
    updateChatboxState((state) => (
      state.feedback === null ? state : { ...state, feedback: null }
    ));
  }, []);

  const close = useCallback(() => setOpen(false), []);

  const requestTranslation = useCallback(async <T extends ChatboxComposeInput>(input: T) => {
    const requestRoom = getChatboxState().context.roomScopeId;
    const result = await subtitlesApi.previewTranslation(
      input.original,
      input.source_language,
      input.target_language ?? undefined,
    );
    if (!availableRef.current) return null;
    const latest = getChatboxState();
    const latestResolved = resolveChatboxDraftInput(latest.draft, latest.context);
    if (
      latest.context.roomScopeId !== requestRoom
      || latestResolved.target_language !== input.target_language
      || latest.draft.original !== input.original
    ) {
      updateChatboxState((state) => ({
        ...state,
        feedback: { tone: "error", text: t("chatbox.translationContextChanged") },
      }));
      return null;
    }
    return {
      ...input,
      translation: result.text,
      translation_origin: {
        provider: result.provider,
        model: result.model,
      },
      source_language: result.source_language,
      target_language: result.target_language,
    };
  }, [t]);

  const rememberTranslation = useCallback((input: ChatboxComposeInput) => {
    if (!availableRef.current) return;
    const latest = getChatboxState();
    const latestResolved = resolveChatboxDraftInput(latest.draft, latest.context);
    if (latest.draft.original !== input.original || latestResolved.target_language !== input.target_language) {
      return;
    }
    updateChatboxState((state) => ({
      ...state,
      draft: {
        ...state.draft,
        translation: input.translation,
        translation_origin: input.translation_origin,
        source_language: input.source_language,
      },
      translationBasis: {
        original: input.original,
        targetLanguage: input.target_language,
        roomScopeId: state.context.roomScopeId,
      },
    }));
    schedulePreview();
  }, [schedulePreview]);

  const translate = useCallback(async () => {
    const currentState = getChatboxState();
    if (!preferencesReadyRef.current || !availableRef.current || !currentState.draft.original.trim() || currentState.busy !== null) return;
    const resolvedDraft = resolveChatboxDraftInput(currentState.draft, currentState.context);
    updateChatboxState((state) => ({ ...state, busy: "translate", feedback: null }));
    try {
      const translation = await requestTranslation(resolvedDraft);
      if (translation) rememberTranslation(translation);
    } catch (reason) {
      updateChatboxState((state) => ({
        ...state,
        feedback: { tone: "error", text: localizedError(reason, t, "chatbox.errors.translate") },
      }));
    } finally {
      updateChatboxState((state) => (state.busy === null ? state : { ...state, busy: null }));
    }
  }, [rememberTranslation, requestTranslation, t]);

  const send = useCallback(async () => {
    const currentState = getChatboxState();
    const currentDraft = currentState.draft;
    const currentResolved = resolveChatboxDraftInput(currentDraft, currentState.context);
    if (!preferencesReadyRef.current || !availableRef.current || !currentDraft.original.trim() || currentState.busy !== null) return false;
    const translationFresh = isChatboxTranslationFresh(currentState, currentResolved);
    // The core also saves unused translations in send history.
    let outgoing = currentDraft.send_mode === "original"
      ? { ...currentResolved, translation: null, translation_origin: null, source_language: null }
      : currentResolved;
    let stage: "translate" | "send" = "send";
    updateChatboxState((state) => ({ ...state, busy: "send", feedback: null }));
    try {
      if (currentDraft.send_mode !== "original" && !translationFresh) {
        stage = "translate";
        updateChatboxState((state) => ({ ...state, busy: stage }));
        const translation = await requestTranslation(currentResolved);
        if (!translation) return false;
        outgoing = translation;
        rememberTranslation(outgoing);
      }
      if (!availableRef.current) return false;
      stage = "send";
      updateChatboxState((state) => ({ ...state, busy: stage }));
      await chatboxApi.sendChatbox(outgoing);
      updateChatboxState((state) => ({
        ...state,
        draft: clearSentDraft(state.draft),
        remotePreview: null,
        translationBasis: null,
      }));
      schedulePreview();
      return true;
    } catch (reason) {
      updateChatboxState((state) => ({
        ...state,
        feedback: {
          tone: "error",
          text: localizedError(
            reason,
            t,
            stage === "translate" ? "chatbox.errors.translate" : "chatbox.errors.send",
          ),
        },
      }));
      return false;
    } finally {
      updateChatboxState((state) => (state.busy === null ? state : { ...state, busy: null }));
    }
  }, [rememberTranslation, requestTranslation, schedulePreview, t]);

  return useMemo(() => ({
    open: available && preferencesReady && open,
    preferredTarget,
    setDraft: changeDraft,
    show,
    close,
    translate,
    send,
  }), [
    available,
    changeDraft,
    close,
    open,
    preferencesReady,
    preferredTarget,
    send,
    show,
    translate,
  ]);
}
