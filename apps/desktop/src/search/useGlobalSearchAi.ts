import { useCallback, useEffect, useRef, useState } from "react";

import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import type { Page } from "../shared/protocol/lookup";
import {
  commandAiApi,
  extractCommandAiError,
  readNavigatePageParams,
  readNavigateSettingsParams,
  type CommandPlanResponse,
  type PlannedCommandAction,
} from "./command-ai-api";
import type { QuickActionId } from "./types";

export type SearchAiStatus =
  | "idle"
  | "planning"
  | "ready"
  | "executing"
  | "executed"
  | "error";

export interface SearchAiState {
  status: SearchAiStatus;
  query: string;
  plan: CommandPlanResponse | null;
  error: { message: string; code?: string } | null;
}

const INITIAL_STATE: SearchAiState = {
  status: "idle",
  query: "",
  plan: null,
  error: null,
};

export function useGlobalSearchAi({
  open,
  coreReady,
  page,
  locale,
  onSelectPage,
  onSelectSettings,
  onQuickAction,
  onCloseSearch,
}: {
  open: boolean;
  coreReady: boolean;
  page: Page;
  locale: string;
  onSelectPage: (page: Page) => void;
  onSelectSettings: (category: SettingsCategory, apiTab?: ApiSettingsTab, highlightText?: string) => void;
  onQuickAction: (action: QuickActionId) => void;
  onCloseSearch: (blurInput?: boolean) => void;
}) {
  const [state, setState] = useState<SearchAiState>(INITIAL_STATE);
  const controllerRef = useRef<AbortController | null>(null);
  const requestSeqRef = useRef(0);

  const abortInFlight = useCallback(() => {
    controllerRef.current?.abort();
    controllerRef.current = null;
  }, []);

  const reset = useCallback(() => {
    requestSeqRef.current += 1;
    abortInFlight();
    setState(INITIAL_STATE);
  }, [abortInFlight]);

  useEffect(() => {
    if (!open) {
      reset();
    }
  }, [open, reset]);

  useEffect(() => () => abortInFlight(), [abortInFlight]);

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
      default:
        return false;
    }
  }, [onCloseSearch, onQuickAction, onSelectPage, onSelectSettings]);

  const submit = useCallback(async (rawQuery: string) => {
    const trimmed = rawQuery.trim();
    if (!trimmed || !coreReady) return;

    const seq = requestSeqRef.current + 1;
    requestSeqRef.current = seq;
    abortInFlight();
    const controller = new AbortController();
    controllerRef.current = controller;

    setState({
      status: "planning",
      query: trimmed,
      plan: null,
      error: null,
    });

    try {
      const response = await commandAiApi.plan(
        {
          query: trimmed,
          locale,
          current_page: page,
        },
        controller.signal,
      );
      if (requestSeqRef.current !== seq) return;
      controllerRef.current = null;

      if (response.action && !response.action.requires_confirmation) {
        if (executeImmediateUiAction(response.action)) {
          setState(INITIAL_STATE);
          return;
        }
      }

      setState({
        status: "ready",
        query: trimmed,
        plan: response,
        error: null,
      });
    } catch (reason) {
      if (requestSeqRef.current !== seq || controller.signal.aborted) return;
      controllerRef.current = null;
      setState({
        status: "error",
        query: trimmed,
        plan: null,
        error: extractCommandAiError(reason),
      });
    }
  }, [abortInFlight, coreReady, executeImmediateUiAction, locale, page]);

  const confirm = useCallback(async () => {
    const action = state.plan?.action;
    if (!action || !action.requires_confirmation || state.status !== "ready") return;

    const seq = requestSeqRef.current + 1;
    requestSeqRef.current = seq;
    abortInFlight();
    const controller = new AbortController();
    controllerRef.current = controller;

    setState((current) => ({
      ...current,
      status: "executing",
      error: null,
    }));

    try {
      await commandAiApi.execute(
        {
          kind: action.kind,
          params: action.params,
        },
        controller.signal,
      );
      if (requestSeqRef.current !== seq) return;
      controllerRef.current = null;
      setState((current) => ({
        ...current,
        status: "executed",
        error: null,
      }));
    } catch (reason) {
      if (requestSeqRef.current !== seq || controller.signal.aborted) return;
      controllerRef.current = null;
      setState((current) => ({
        ...current,
        status: "error",
        error: extractCommandAiError(reason),
      }));
    }
  }, [abortInFlight, state.plan?.action, state.status]);

  return {
    state,
    active: state.status !== "idle",
    submit,
    confirm,
    reset,
  };
}
