import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../shared/app-utils";
import { ApiError } from "./api-error";
import {
  clearAllRuntimeErrors,
  clearRuntimeErrorSource,
  createRuntimeErrorState,
  dismissLatestRuntimeError,
  latestRuntimeError,
  reportRuntimeErrorEntry,
  suppressLatestRuntimeError,
} from "./runtime-errors";

export type ReportRuntimeError = (
  reason: unknown,
  fallbackKey: string,
  source?: string,
) => void;

function extractErrorCode(reason: unknown): string | null {
  if (
    reason
    && typeof reason === "object"
    && "code" in reason
    && typeof reason.code === "string"
    && reason.code
  ) {
    return reason.code;
  }
  return null;
}

export function useRuntimeErrors() {
  const { t } = useTranslation();
  const tRef = useRef(t);
  tRef.current = t;
  const [state, setState] = useState(createRuntimeErrorState);
  const latest = latestRuntimeError(state);
  const error = latest?.message ?? null;
  const errorCode = latest?.code ?? null;

  const reportError = useCallback<ReportRuntimeError>((
    reason,
    fallbackKey,
    source = "general",
  ) => {
    const message = localizedError(reason, tRef.current, fallbackKey);
    const code = extractErrorCode(reason);
    const detail = reason instanceof ApiError ? reason.detail : undefined;
    setState((current) => reportRuntimeErrorEntry(current, source, { message, code, detail }));
  }, []);

  const reportMessage = useCallback((source: string, message: string) => {
    setState((current) => reportRuntimeErrorEntry(current, source, { message, code: null }));
  }, []);

  const clearError = useCallback(() => {
    setState(clearAllRuntimeErrors);
  }, []);

  const dismissError = useCallback(() => {
    setState(dismissLatestRuntimeError);
  }, []);

  const suppressErrorForSession = useCallback(() => {
    setState(suppressLatestRuntimeError);
  }, []);

  const clearErrorFrom = useCallback((source: string) => {
    setState((current) => clearRuntimeErrorSource(current, source));
  }, []);

  return {
    error,
    errorCode,
    errorDetail: latest?.detail,
    reportError,
    reportMessage,
    dismissError,
    suppressErrorForSession,
    clearError,
    clearErrorFrom,
  };
}
