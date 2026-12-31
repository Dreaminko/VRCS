import { useCallback, useEffect, useRef, useState } from "react";

import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import { createPreviewBatcher } from "../shared/hooks/streaming-preview";
import type { Page } from "../shared/protocol/lookup";
import {
  MAX_AI_SESSION_TURNS,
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
  open: _open,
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
  const planSeqRef = useRef(0);
  const sessionEpochRef = useRef(0);
  const actionControllersRef = useRef<Map<string, AbortController>>(new Map());
  const actionQueueRef = useRef<Array<{ turnId: string; resolve: () => void }>>([]);
  const activeExecuteRef = useRef<{ turnId: string; resolve: () => void } | null>(null);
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

  const abortAllActions = useCallback(() => {
    sessionEpochRef.current += 1;
    const queued = actionQueueRef.current.splice(0);
    for (const item of queued) {
      item.resolve();
    }
    const active = activeExecuteRef.current;
    activeExecuteRef.current = null;
    if (active) {
      active.resolve();
    }
    const controllers = [...actionControllersRef.current.values()];
    actionControllersRef.current.clear();
    for (const controller of controllers) {
      controller.abort();
    }
  }, []);

  const reset = useCallback(() => {
    planSeqRef.current += 1;
    abortPlan();
    abortAllActions();
    turnsRef.current = [];
    setState(INITIAL_STATE);
  }, [abortAllActions, abortPlan]);

  useEffect(() => () => {
    planSeqRef.current += 1;
    abortPlan();
    abortAllActions();
  }, [abortAllActions, abortPlan]);

  const enter = useCallback(() => {
    if (!coreReady) return;
    setState((current) => (current.active ? current : { ...current, active: true }));
  }, [coreReady]);

  const exit = useCallback(() => {
    setState((current) => (current.active ? { ...current, active: false } : current));
  }, []);

  const setDraft = useCallback((value: string) => {
    setState((current) => (current.draft === value ? current : { ...current, draft: value }));
  }, []);

  const clearConversation = useCallback(() => {
    planSeqRef.current += 1;
    abortPlan();
    abortAllActions();
    turnsRef.current = [];
    setState({
      ...INITIAL_STATE,
      active: true,
    });
  }, [abortAllActions, abortPlan]);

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

      const immediateExecuted = Boolean(
        response.action
        && !response.action.requires_confirmation
        && executeImmediateUiAction(response.action),
      );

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
        actionStatus: immediateExecuted
          ? "executed"
          : response.action
            ? "pending"
            : undefined,
        actionError: null,
      };
      const combinedTurns = [...turnsRef.current, userTurn, assistantTurn];
      const nextTurns = combinedTurns.length > MAX_AI_SESSION_TURNS
        ? combinedTurns.slice(-MAX_AI_SESSION_TURNS)
        : combinedTurns;
      turnsRef.current = nextTurns;

      setState((current) => ({
        ...current,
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

  const updateTurn = useCallback((turnId: string, updater: (turn: SearchAiTurn) => SearchAiTurn) => {
    let changed = false;
    const nextTurns = turnsRef.current.map((turn) => {
      if (turn.id !== turnId) return turn;
      const updated = updater(turn);
      if (updated !== turn) changed = true;
      return updated;
    });
    if (!changed) return;
    turnsRef.current = nextTurns;
    setState((current) => ({ ...current, turns: nextTurns }));
  }, []);

  const drainActionQueue = useCallback(() => {
    if (activeExecuteRef.current !== null) return;

    while (actionQueueRef.current.length > 0) {
      const entry = actionQueueRef.current.shift()!;
      const target = turnsRef.current.find((turn) => turn.id === entry.turnId);
      const action = target?.action;
      if (!target || !action || !action.requires_confirmation || target.actionStatus !== "executing") {
        entry.resolve();
        continue;
      }

      const epoch = sessionEpochRef.current;
      const controller = new AbortController();
      activeExecuteRef.current = entry;
      actionControllersRef.current.set(entry.turnId, controller);

      void (async () => {
        try {
          await commandAiApi.execute(
            {
              kind: action.kind,
              params: action.params,
            },
            controller.signal,
          );
          if (sessionEpochRef.current !== epoch) return;
          if (actionControllersRef.current.get(entry.turnId) !== controller || controller.signal.aborted) {
            return;
          }
          actionControllersRef.current.delete(entry.turnId);
          updateTurn(entry.turnId, (turn) => (
            turn.actionStatus === "executing"
              ? { ...turn, actionStatus: "executed", actionError: null }
              : turn
          ));
        } catch (reason) {
          if (sessionEpochRef.current !== epoch) return;
          const isCurrentController = actionControllersRef.current.get(entry.turnId) === controller;
          if (isCurrentController) {
            actionControllersRef.current.delete(entry.turnId);
          }
          if (controller.signal.aborted) {
            updateTurn(entry.turnId, (turn) => (
              turn.actionStatus === "executing"
                ? { ...turn, actionStatus: "pending", actionError: null }
                : turn
            ));
          } else if (isCurrentController) {
            const err = extractCommandAiError(reason);
            updateTurn(entry.turnId, (turn) => (
              turn.actionStatus === "executing"
                ? { ...turn, actionStatus: "error", actionError: err.message }
                : turn
            ));
          }
        } finally {
          if (sessionEpochRef.current === epoch && activeExecuteRef.current === entry) {
            activeExecuteRef.current = null;
            entry.resolve();
            drainActionQueue();
          }
        }
      })();
      return;
    }
  }, [updateTurn]);

  const confirmAction = useCallback((turnId: string): Promise<void> => {
    const target = turnsRef.current.find((turn) => turn.id === turnId);
    const action = target?.action;
    if (!target || !action || !action.requires_confirmation) return Promise.resolve();
    if (target.actionStatus !== "pending" && target.actionStatus !== "error") return Promise.resolve();

    updateTurn(turnId, (turn) => ({
      ...turn,
      actionStatus: "executing",
      actionError: null,
    }));

    return new Promise<void>((resolve) => {
      actionQueueRef.current.push({ turnId, resolve });
      drainActionQueue();
    });
  }, [drainActionQueue, updateTurn]);

  const cancelAction = useCallback((turnId: string) => {
    const queuedIndex = actionQueueRef.current.findIndex((item) => item.turnId === turnId);
    if (queuedIndex !== -1) {
      const [removed] = actionQueueRef.current.splice(queuedIndex, 1);
      removed?.resolve();
    }

    const controller = actionControllersRef.current.get(turnId);
    if (controller) {
      actionControllersRef.current.delete(turnId);
      controller.abort();
    }

    updateTurn(turnId, (turn) => (
      turn.actionStatus === "executing"
        ? { ...turn, actionStatus: "pending", actionError: null }
        : turn
    ));

    if (activeExecuteRef.current?.turnId === turnId) {
      const active = activeExecuteRef.current;
      activeExecuteRef.current = null;
      active.resolve();
      drainActionQueue();
    }
  }, [drainActionQueue, updateTurn]);

  const dismissAction = useCallback((turnId: string) => {
    const target = turnsRef.current.find((turn) => turn.id === turnId);
    if (!target) return;
    if (target.actionStatus === "executing") {
      cancelAction(turnId);
      return;
    }
    if (target.actionStatus !== "pending" && target.actionStatus !== "error") return;
    updateTurn(turnId, (turn) => ({
      ...turn,
      actionStatus: "dismissed",
      actionError: null,
    }));
  }, [cancelAction, updateTurn]);

  const hasThread = state.turns.length > 0 || state.planning || state.error !== null;

  return {
    state,
    active: state.active,
    hasThread,
    enter,
    exit,
    setDraft,
    submit,
    cancelPlanning,
    confirmAction,
    cancelAction,
    dismissAction,
    dismissError,
    clearConversation,
    reset,
    activateReference,
  };
}
