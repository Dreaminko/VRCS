import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { learningApi } from "../learning/api";
import { localizedError } from "../shared/app-utils";
import type { LearningPreferences } from "../learning/hooks/useLearningWorkspace";
import type { SelectionTarget } from "../shared/protocol/lookup";
import type { SelectionQueryResponse } from "../learning/types";
import { createPreviewBatcher } from "../shared/hooks/streaming-preview";
import { selectionAiConfigured, selectionQueryInput } from "./selection-ai";

export interface SelectionAiTurn {
  question: string;
  response: SelectionQueryResponse;
}

type QueryState = {
  status: "idle" | "loading" | "streaming" | "success" | "error";
  turns: SelectionAiTurn[];
  streamingQuestion: string;
  streamingAnswer: string;
  error: string;
};

const IDLE_STATE: QueryState = {
  status: "idle",
  turns: [],
  streamingQuestion: "",
  streamingAnswer: "",
  error: "",
};

export function useSelectionAiQuery(preferences: LearningPreferences) {
  const { t } = useTranslation();
  const [state, setState] = useState<QueryState>(IDLE_STATE);
  const turnsRef = useRef<SelectionAiTurn[]>([]);
  turnsRef.current = state.turns;
  const requestRef = useRef(0);
  const controllerRef = useRef<AbortController | null>(null);
  const batcherRef = useRef<ReturnType<typeof createPreviewBatcher<string>> | null>(null);

  const reset = useCallback(() => {
    requestRef.current += 1;
    batcherRef.current?.cancel();
    batcherRef.current = null;
    controllerRef.current?.abort();
    controllerRef.current = null;
    turnsRef.current = [];
    setState(IDLE_STATE);
  }, []);

  const cancel = useCallback(() => {
    requestRef.current += 1;
    batcherRef.current?.cancel();
    batcherRef.current = null;
    controllerRef.current?.abort();
    controllerRef.current = null;
    setState((current) => ({
      ...current,
      status: current.turns.length ? "success" : "idle",
      streamingQuestion: "",
      streamingAnswer: "",
      error: "",
    }));
  }, []);

  const ask = useCallback(async (target: SelectionTarget, question: string) => {
    const normalized = question.trim();
    if (!selectionAiConfigured(preferences) || !normalized) return;
    const requestId = ++requestRef.current;
    batcherRef.current?.cancel();
    controllerRef.current?.abort();
    const controller = new AbortController();
    controllerRef.current = controller;
    const history = turnsRef.current.map((turn) => ({
      question: turn.question,
      answer: turn.response.answer,
    }));
    let accumulated = "";
    let firstToken = true;
    const batcher = createPreviewBatcher<string>((answer) => {
      if (requestId !== requestRef.current) return;
      setState((current) => ({
        ...current,
        status: "streaming",
        streamingQuestion: normalized,
        streamingAnswer: answer,
      }));
    });
    batcherRef.current = batcher;
    setState((current) => ({
      status: "loading",
      turns: current.turns,
      streamingQuestion: normalized,
      streamingAnswer: "",
      error: "",
    }));
    try {
      const response = await learningApi.querySelectionStream(
        selectionQueryInput(target, normalized, preferences, history),
        {
          onDelta: (delta) => {
            if (requestId !== requestRef.current) return;
            accumulated += delta;
            if (firstToken && accumulated.trim()) {
              firstToken = false;
              batcher.cancel();
              setState((current) => ({
                ...current,
                status: "streaming",
                streamingQuestion: normalized,
                streamingAnswer: accumulated,
              }));
              return;
            }
            batcher.push(accumulated, String(requestId));
          },
        },
        controller.signal,
      );
      batcher.cancel();
      if (requestId === requestRef.current) {
        setState((current) => ({
          status: "success",
          turns: [...current.turns, { question: normalized, response }],
          streamingQuestion: "",
          streamingAnswer: "",
          error: "",
        }));
      }
    } catch (reason) {
      batcher.cancel();
      if (controller.signal.aborted || requestId !== requestRef.current) return;
      setState((current) => ({
        status: "error",
        turns: current.turns,
        streamingQuestion: "",
        streamingAnswer: "",
        error: localizedError(reason, t, "errors.learning.query"),
      }));
    } finally {
      if (requestId === requestRef.current) {
        batcherRef.current = null;
        controllerRef.current = null;
      }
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
