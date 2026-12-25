import { useCallback, useEffect, useRef, useState } from "react";

import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import { createPreviewBatcher } from "../shared/hooks/streaming-preview";
import type { Page } from "../shared/protocol/lookup";
import {
  applyLiveToolDone,
  applyLiveToolStart,
  buildCommandHistory,
  commandAiApi,
  extractCommandAiError,
  readNavigatePageParams,
  readNavigateSettingsParams,
  readOpenConversationParams,
  readOpenLearningItemParams,
  readOpenSubtitleParams,
  type CommandPlanStreamStage,
  type CommandReference,
  type LiveToolActivity,
  type PlannedCommandAction,
  type SearchAiTurn,
} from "./command-ai-api";
import type { QuickActionId } from "./types";

export interface SearchAiErrorState {
  message: string;
  code?: string;
  retryQuery?: string;
}

export interface SearchAiState {
  active: boolean;
  draft: string;
  turns: SearchAiTurn[];
  planning: boolean;
  pendingQuery: string | null;
  streamStage: CommandPlanStreamStage | null;
  streamingReply: string;
  liveTools: LiveToolActivity[];
  activeModel: string | null;
  error: SearchAiErrorState | null;
}

const INITIAL_STATE: SearchAiState = {
  active: false,
  draft: "",
  turns: [],
  planning: false,
  pendingQuery: null,
  streamStage: null,
  streamingReply: "",
  liveTools: [],
  activeModel: null,
  error: null,
};

let nextTurnCounter = 0;
function createTurnId(prefix: "u" | "a"): string {
  nextTurnCounter += 1;
  return `${prefix}_${Date.now()}_${nextTurnCounter}`;
}

export function useGlobalSearchAi({
  open,
  coreReady,
  page,
  locale,
  selectedConversationId,
  onSelectConversation,
  onSelectSubtitle,
  onSelectLearningItem,
  onSelectPage,
  onSelectSettings,
  onQuickAction,
  onCloseSearch,
}: {
  open: boolean;
  coreReady: boolean;
  page: Page;
  locale: string;
  selectedConversationId?: string;
  onSelectConversation: (conversationId: string) => void;
  onSelectSubtitle: (conversationId: string, subtitleId: number) => void;
  onSelectLearningItem: (itemId: number) => void;
  onSelectPage: (page: Page) => void;
  onSelectSettings: (category: SettingsCategory, apiTab?: ApiSettingsTab, highlightText?: string) => void;
  onQuickAction: (action: QuickActionId) => void;
  onCloseSearch: (blurInput?: boolean) => void;
}) {
  const [state, setState] = useState<SearchAiState>(INITIAL_STATE);
  const turnsRef = useRef<SearchAiTurn[]>([]);
  const planControllerRef = useRef<AbortController | null>(null);
  const executeControllerRef = useRef<AbortController | null>(null);
  const planSeqRef = useRef(0);
  const executeSeqRef = useRef(0);
  const replyBatcherRef = useRef<ReturnType<typeof createPreviewBatcher<string>> | null>(null);

  const cancelReplyBatcher = useCallback(() => {
    replyBatcherRef.current?.cancel();
    replyBatcherRef.current = null;
  }, []);

  const abortPlan = useCallback(() => {
    cancelReplyBatcher();
    planControllerRef.current?.abort();
    planControllerRef.current = null;
  }, [cancelReplyBatcher]);

  const abortExecute = useCallback(() => {
    executeControllerRef.current?.abort();
    executeControllerRef.current = null;
  }, []);

  const reset = useCallback(() => {
    planSeqRef.current += 1;
    executeSeqRef.current += 1;
    abortPlan();
    abortExecute();
    turnsRef.current = [];
    setState(INITIAL_STATE);
  }, [abortExecute, abortPlan]);

  useEffect(() => {
    if (!open) {
      reset();
    }
  }, [open, reset]);

  useEffect(() => () => {
    abortPlan();
    abortExecute();
  }, [abortExecute, abortPlan]);

  const enter = useCallback(() => {
    if (!coreReady) return;
    setState((current) => (current.active ? current : { ...current, active: true }));
  }, [coreReady]);

  const setDraft = useCallback((value: string) => {
    setState((current) => (current.draft === value ? current : { ...current, draft: value }));
  }, []);

  const clearConversation = useCallback(() => {
    planSeqRef.current += 1;
    executeSeqRef.current += 1;
    abortPlan();
    abortExecute();
    turnsRef.current = [];
    setState({
      ...INITIAL_STATE,
      active: true,
    });
  }, [abortExecute, abortPlan]);

  const cancelPlanning = useCallback(() => {
    planSeqRef.current += 1;
    abortPlan();
    setState((current) => {
      if (!current.planning) return current;
      const restoredDraft = current.draft.trim()
        ? current.draft
        : (current.pendingQuery ?? "");
      return {
        ...current,
        planning: false,
        pendingQuery: null,
        streamStage: null,
        streamingReply: "",
        liveTools: [],
        draft: restoredDraft,
      };
    });
  }, [abortPlan]);

  const dismissError = useCallback(() => {
    setState((current) => (current.error ? { ...current, error: null } : current));
  }, []);

  const executeImmediateUiAction = useCallback((action: PlannedCommandAction): boolean => {
    switch (action.kind) {
      case "navigate_page": {
        const targetPage = readNavigatePageParams(action.params);
        if (!targetPage) return false;
        onSelectPage(targetPage);
        onCloseSearch(true);
        return true;
      }
      case "navigate_settings": {
        const target = readNavigateSettingsParams(action.params);
        if (!target) return false;
        onSelectSettings(target.category, target.apiTab, target.highlightText);
        onCloseSearch(true);
        return true;
      }
      case "toggle_chatbox":
        onCloseSearch(true);
        onQuickAction("toggleChatbox");
        return true;
      case "enter_compact":
        onCloseSearch(true);
        onQuickAction("enterCompact");
        return true;
      case "open_conversation": {
        const conversationId = readOpenConversationParams(action.params);
        if (!conversationId) return false;
        onSelectConversation(conversationId);
        onCloseSearch(true);
        return true;
      }
      case "open_subtitle": {
        const target = readOpenSubtitleParams(action.params);
        if (!target) return false;
        onSelectSubtitle(target.conversationId, target.subtitleId);
        onCloseSearch(true);
        return true;
      }
      case "open_learning_item": {
        const itemId = readOpenLearningItemParams(action.params);
        if (!itemId) return false;
        onSelectLearningItem(itemId);
        onCloseSearch(true);
        return true;
      }
      default:
        return false;
    }
  }, [
    onCloseSearch,
    onQuickAction,
    onSelectConversation,
    onSelectLearningItem,
    onSelectPage,
    onSelectSettings,
    onSelectSubtitle,
  ]);

  const activateReference = useCallback((reference: CommandReference) => {
    switch (reference.kind) {
      case "conversation":
        onSelectConversation(reference.conversation_id);
        break;
      case "subtitle":
        onSelectSubtitle(reference.conversation_id, reference.subtitle_id);
        break;
      case "learning_item":
        onSelectLearningItem(reference.item_id);
        break;
    }
    onCloseSearch(true);
  }, [onCloseSearch, onSelectConversation, onSelectLearningItem, onSelectSubtitle]);

  const submit = useCallback(async (rawQuery: string) => {
    const trimmed = rawQuery.trim();
    if (!trimmed || !coreReady) return;

    const seq = planSeqRef.current + 1;
    planSeqRef.current = seq;
    abortPlan();
    const controller = new AbortController();
    planControllerRef.current = controller;

    const priorTurns = turnsRef.current;
    const history = buildCommandHistory(priorTurns);

    let receivedFirstPartial = false;
    const batcher = createPreviewBatcher<string>((reply) => {
      if (planSeqRef.current !== seq) return;
      setState((current) => (
        current.planning && current.streamingReply !== reply
          ? { ...current, streamingReply: reply }
          : current
      ));
    });
    replyBatcherRef.current = batcher;

    setState((current) => ({
      ...current,
      active: true,
      draft: "",
      planning: true,
      pendingQuery: trimmed,
      streamStage: "thinking",
      streamingReply: "",
      liveTools: [],
      error: null,
    }));

    try {
      const response = await commandAiApi.planStream(
        {
          query: trimmed,
          locale,
          current_page: page,
          selected_conversation_id: selectedConversationId || undefined,
          history: history.length > 0 ? history : undefined,
        },
        {
          onStage: (stage) => {
            if (planSeqRef.current !== seq) return;
            setState((current) => (
              current.planning && current.streamStage !== stage
                ? { ...current, streamStage: stage }
                : current
            ));
          },
          onToolStart: (event) => {
            if (planSeqRef.current !== seq) return;
            setState((current) => (
              current.planning
                ? { ...current, liveTools: applyLiveToolStart(current.liveTools, event) }
                : current
            ));
          },
          onToolDone: (event) => {
            if (planSeqRef.current !== seq) return;
            setState((current) => (
              current.planning
                ? { ...current, liveTools: applyLiveToolDone(current.liveTools, event) }
                : current
            ));
          },
          onPartialReply: (reply) => {
            if (planSeqRef.current !== seq) return;
            if (!receivedFirstPartial) {
              receivedFirstPartial = true;
              setState((current) => (
                current.planning ? { ...current, streamingReply: reply } : current
              ));
              return;
            }
            batcher.push(reply, String(seq));
          },
        },
        controller.signal,
      );
      if (planSeqRef.current !== seq) return;
      cancelReplyBatcher();
      planControllerRef.current = null;

      if (response.action && !response.action.requires_confirmation) {
        if (executeImmediateUiAction(response.action)) {
          turnsRef.current = [];
          setState(INITIAL_STATE);
          return;
        }
      }

      const userTurn: SearchAiTurn = {
        id: createTurnId("u"),
        role: "user",
        content: trimmed,
      };
      const assistantTurn: SearchAiTurn = {
        id: createTurnId("a"),
        role: "assistant",
        content: response.reply,
        model: response.model,
        toolTraces: response.tool_traces ?? [],
        references: response.references ?? [],
        action: response.action ?? null,
        actionStatus: response.action ? "pending" : undefined,
        actionError: null,
      };
      const nextTurns = [...turnsRef.current, userTurn, assistantTurn];
      turnsRef.current = nextTurns;

      setState((current) => ({
        ...current,
        active: true,
        turns: nextTurns,
        planning: false,
        pendingQuery: null,
        streamStage: null,
        streamingReply: "",
        liveTools: [],
        activeModel: response.model || current.activeModel,
        error: null,
      }));
    } catch (reason) {
      if (planSeqRef.current !== seq || controller.signal.aborted) return;
      cancelReplyBatcher();
      planControllerRef.current = null;
      const err = extractCommandAiError(reason);
      setState((current) => ({
        ...current,
        active: true,
        planning: false,
        pendingQuery: null,
        streamStage: null,
        streamingReply: "",
        liveTools: [],
        error: {
          ...err,
          retryQuery: trimmed,
        },
      }));
    }
  }, [abortPlan, cancelReplyBatcher, coreReady, executeImmediateUiAction, locale, page, selectedConversationId]);

  const confirmAction = useCallback(async (turnId: string) => {
    const target = turnsRef.current.find((turn) => turn.id === turnId);
    const action = target?.action;
    if (!target || !action || !action.requires_confirmation) return;
    if (target.actionStatus !== "pending" && target.actionStatus !== "error") return;

    const seq = executeSeqRef.current + 1;
    executeSeqRef.current = seq;
    abortExecute();
    const controller = new AbortController();
    executeControllerRef.current = controller;

    const markTurn = (patch: Partial<SearchAiTurn>) => {
      const nextTurns = turnsRef.current.map((turn) => (
        turn.id === turnId ? { ...turn, ...patch } : turn
      ));
      turnsRef.current = nextTurns;
      setState((current) => ({ ...current, turns: nextTurns }));
    };

    markTurn({ actionStatus: "executing", actionError: null });

    try {
      await commandAiApi.execute(
        {
          kind: action.kind,
          params: action.params,
        },
        controller.signal,
      );
      if (executeSeqRef.current !== seq) return;
      executeControllerRef.current = null;
      markTurn({ actionStatus: "executed", actionError: null });
    } catch (reason) {
      if (executeSeqRef.current !== seq || controller.signal.aborted) return;
      executeControllerRef.current = null;
      const err = extractCommandAiError(reason);
      markTurn({ actionStatus: "error", actionError: err.message });
    }
  }, [abortExecute]);

  const dismissAction = useCallback((turnId: string) => {
    const nextTurns = turnsRef.current.map((turn) => (
      turn.id === turnId && (turn.actionStatus === "pending" || turn.actionStatus === "error")
        ? { ...turn, actionStatus: "dismissed" as const, actionError: null }
        : turn
    ));
    turnsRef.current = nextTurns;
    setState((current) => ({ ...current, turns: nextTurns }));
  }, []);

  return {
    state,
    active: state.active,
    enter,
    setDraft,
    submit,
    cancelPlanning,
    confirmAction,
    dismissAction,
    dismissError,
    clearConversation,
    reset,
    activateReference,
  };
}
