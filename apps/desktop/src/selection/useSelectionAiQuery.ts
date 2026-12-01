import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { learningApi } from "../learning/api";
import { localizedError } from "../app/app-utils";
import type { LearningPreferences } from "../learning/hooks/useLearningWorkspace";
import type { SelectionTarget } from "../app/app-types";
import type { SelectionQueryResponse } from "../learning/types";
import { selectionAiConfigured, selectionQueryInput } from "./selection-ai";

export interface SelectionAiTurn {
  question: string;
  response: SelectionQueryResponse;
}

type QueryState = {
  status: "idle" | "loading" | "success" | "error";
  turns: SelectionAiTurn[];
  error: string;
};

const IDLE_STATE: QueryState = { status: "idle", turns: [], error: "" };

export function useSelectionAiQuery(preferences: LearningPreferences) {
  const { t } = useTranslation();
  const [state, setState] = useState<QueryState>(IDLE_STATE);
  const turnsRef = useRef<SelectionAiTurn[]>([]);
  turnsRef.current = state.turns;
  const requestRef = useRef(0);
  const controllerRef = useRef<AbortController | null>(null);

  const reset = useCallback(() => {
    requestRef.current += 1;
    controllerRef.current?.abort();
    controllerRef.current = null;
    turnsRef.current = [];
    setState(IDLE_STATE);
  }, []);

  const cancel = useCallback(() => {
    requestRef.current += 1;
    controllerRef.current?.abort();
    controllerRef.current = null;
    setState((current) => ({
      ...current,
      status: current.turns.length ? "success" : "idle",
      error: "",
    }));
  }, []);

  const ask = useCallback(async (target: SelectionTarget, question: string) => {
    const normalized = question.trim();
    if (!selectionAiConfigured(preferences) || !normalized) return;
    const requestId = ++requestRef.current;
    controllerRef.current?.abort();
    const controller = new AbortController();
    controllerRef.current = controller;
    const history = turnsRef.current.map((turn) => ({
      question: turn.question,
      answer: turn.response.answer,
    }));
    setState((current) => ({ status: "loading", turns: current.turns, error: "" }));
    try {
      const response = await learningApi.querySelection(
        selectionQueryInput(target, normalized, preferences, history),
        controller.signal,
      );
      if (requestId === requestRef.current) {
        setState((current) => ({
          status: "success",
          turns: [...current.turns, { question: normalized, response }],
          error: "",
        }));
      }
    } catch (reason) {
      if (controller.signal.aborted || requestId !== requestRef.current) return;
      setState((current) => ({
        status: "error",
        turns: current.turns,
        error: localizedError(reason, t, "errors.learning.query"),
      }));
    } finally {
      if (requestId === requestRef.current) controllerRef.current = null;
    }
  }, [preferences, t]);

  useEffect(() => reset, [reset]);

  return {
    ...state,
    response: state.turns.at(-1)?.response ?? null,
    ask,
    cancel,
    reset,
  };
}

export type SelectionAiQueryController = ReturnType<typeof useSelectionAiQuery>;
