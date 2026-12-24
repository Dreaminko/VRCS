import type { TFunction } from "i18next";

import { localizedLanguageName } from "./lib/language-catalog.ts";
import { ApiError, formatApiErrorMessage } from "./protocol/api-error.ts";
import {
  currentTimeFormatPreference,
  resolveTimeFormat,
  timeFormatIntlOptions,
  type ResolvedTimeFormat,
  type TimeFormatPreference,
} from "./time-format.ts";

const timeFormatters = new Map<string, Intl.DateTimeFormat>();
const dateTimeFormatters = new Map<string, Intl.DateTimeFormat>();

function getDateTimeFormatter(
  cache: Map<string, Intl.DateTimeFormat>,
  locale: string,
  resolvedFormat: ResolvedTimeFormat,
  options: Intl.DateTimeFormatOptions,
): Intl.DateTimeFormat {
  const key = `${locale}|${resolvedFormat}`;
  let formatter = cache.get(key);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, options);
    if (cache.size >= 32) cache.clear();
    cache.set(key, formatter);
  }
  return formatter;
}

export function timestamp(
  value: string,
  locale: string,
  timeFormat: TimeFormatPreference = currentTimeFormatPreference(),
): string {
  const resolved = resolveTimeFormat(timeFormat);
  return getDateTimeFormatter(timeFormatters, locale, resolved, {
    hour: "2-digit",
    minute: "2-digit",
    ...timeFormatIntlOptions(resolved),
  }).format(new Date(value));
}

const ERROR_CODE_PATTERN = /^[a-z0-9_]+(?:\.[a-zA-Z0-9_]+)+$/;

const ADDRESS_IN_USE_PATTERN = /address already in use|\bos error (?:48|98|10048)\b|EADDRINUSE/i;

export function matchBackendErrorKey(message: string): string | null {
  const trimmed = message.trim();
  if (!trimmed) return null;

  if (trimmed.startsWith("External API token is required")) {
    return "errors.externalApi.tokenRequired";
  }
  if (trimmed.startsWith("LAN server token is required")) {
    return "errors.lanServer.tokenRequired";
  }
  if (trimmed.startsWith("MCP token is required")) {
    return "errors.mcp.token_required";
  }

  if (
    trimmed.startsWith("Invalid External API listen address:")
    || trimmed.startsWith("Invalid LAN server listen address:")
    || trimmed.startsWith("Invalid MCP listen address:")
  ) {
    return "errors.backend.invalidListenAddress";
  }

  if (
    trimmed.startsWith("Failed to listen for External API on ")
    || trimmed.startsWith("Failed to listen for LAN server on ")
    || trimmed.startsWith("Failed to listen for MCP on ")
    || trimmed.startsWith("Failed to read the External API listen address:")
    || trimmed.startsWith("Failed to read LAN server listen address:")
    || trimmed.startsWith("Failed to read the MCP listen address:")
  ) {
    return ADDRESS_IN_USE_PATTERN.test(trimmed)
      ? "errors.backend.portInUse"
      : "errors.backend.listenFailed";
  }

  if (ADDRESS_IN_USE_PATTERN.test(trimmed)) {
    return "errors.backend.portInUse";
  }

  if (trimmed.startsWith("Local llama-server exited:")) {
    return "errors.localLlama.serverExited";
  }
  if (trimmed.startsWith("Qwen ASR runtime exited:")) {
    return "errors.asr.runtimeExited";
  }

  if (trimmed === "OCR download task terminated unexpectedly") {
    return "errors.ocr.downloadInterrupted";
  }
  if (trimmed === "Download task terminated unexpectedly") {
    return "errors.backend.downloadInterrupted";
  }

  if (trimmed === "VRCX-0 heartbeat timed out") {
    return "errors.vrcx.heartbeatTimeout";
  }
  if (trimmed === "VRCX-0 connection closed") {
    return "errors.vrcx.connectionClosed";
  }
  if (trimmed === "VRCX-0 integration became unavailable") {
    return "errors.vrcx.unavailable";
  }

  return null;
}

function resolveLocaleFromT(t: TFunction, key: string): string {
  try {
    const details = t(key, { returnDetails: true } as never) as unknown;
    if (
      details
      && typeof details === "object"
      && "usedLng" in details
      && typeof details.usedLng === "string"
      && details.usedLng.trim()
    ) {
      return details.usedLng;
    }
  } catch {
    // Fall back to en-US when a lightweight mock translation function is passed.
  }
  return "en-US";
}

function formatErrorParams(
  code: string,
  params: Record<string, unknown> | undefined,
  t: TFunction,
): Record<string, unknown> | undefined {
  if (!params || code !== "settings.recognition_language_unsupported") {
    return params;
  }
  const locale = resolveLocaleFromT(t, `errors.${code}`);
  const formatted: Record<string, unknown> = { ...params };
  if (typeof params.language === "string" && params.language.trim()) {
    formatted.language = localizedLanguageName(params.language, locale);
  }
  if (Array.isArray(params.supported)) {
    const names = params.supported
      .filter((item): item is string => typeof item === "string" && item.trim().length > 0)
      .map((item) => localizedLanguageName(item, locale));
    formatted.supported = names.join(" / ");
  }
  return formatted;
}

export function localizedError(
  reason: unknown,
  t: TFunction,
  fallbackKey: string,
): string {
  const missing = "__VRCS_UNTRANSLATED_ERROR__";
  const resolveCode = (code: string, params?: Record<string, unknown>) => {
    const resolvedParams = formatErrorParams(code, params, t);
    if (code.startsWith("platform.")) {
      return t(code, { ...resolvedParams, defaultValue: missing });
    }
    if (code.startsWith("desktop_ocr.")) {
      return t(`ocrWindow.errors.${code.slice("desktop_ocr.".length)}`, {
        ...resolvedParams,
        defaultValue: missing,
      });
    }
    if (code.startsWith("desktop_vision.")) {
      return t(`visionWindow.errors.${code.slice("desktop_vision.".length)}`, {
        ...resolvedParams,
        defaultValue: missing,
      });
    }
    const direct = t(`errors.${code}`, { ...resolvedParams, defaultValue: missing });
    if (direct !== missing) return direct;
    if (code.startsWith("asr.qwen_model.")) {
      return t(`errors.asr.model.${code.slice("asr.qwen_model.".length)}`, {
        ...resolvedParams,
        defaultValue: missing,
      });
    }
    return missing;
  };
  if (reason instanceof ApiError) {
    const localized = resolveCode(reason.code, reason.params);
    if (localized === missing) return reason.detail || t(fallbackKey);
    return formatApiErrorMessage(
      reason,
      localized,
      (detail) => t("errors.audio.diagnostic_detail", { detail }),
    );
  }
  if (
    reason
    && typeof reason === "object"
    && "code" in reason
    && typeof reason.code === "string"
  ) {
    const params = "params" in reason
      && reason.params
      && typeof reason.params === "object"
      && !Array.isArray(reason.params)
      ? (reason.params as Record<string, unknown>)
      : undefined;
    const detail = "detail" in reason && typeof reason.detail === "string" ? reason.detail : "";
    const localized = resolveCode(reason.code, params);
    if (localized !== missing) {
      return detail
        ? formatApiErrorMessage(
            new ApiError({ code: reason.code, params, detail, status: 0 }),
            localized,
            (item) => t("errors.audio.diagnostic_detail", { detail: item }),
          )
        : localized;
    }
    return detail || t(fallbackKey);
  }
  if (typeof reason === "string") {
    if (ERROR_CODE_PATTERN.test(reason)) {
      const localized = resolveCode(reason);
      if (localized !== missing) return localized;
    }
    const matchedKey = matchBackendErrorKey(reason);
    if (matchedKey) {
      const localized = t(matchedKey, { defaultValue: missing });
      if (localized !== missing) return localized;
    }
    return t(fallbackKey);
  }
  if (reason instanceof Error) {
    if (
      reason.name === "TimeoutError"
      || reason instanceof TypeError
      || reason instanceof SyntaxError
    ) {
      return t(fallbackKey);
    }
    if (ERROR_CODE_PATTERN.test(reason.message)) {
      const localized = resolveCode(reason.message);
      if (localized !== missing) return localized;
    }
    return reason.message || t(fallbackKey);
  }
  return t(fallbackKey);
}

export function conversationTime(
  value: string,
  locale: string,
  todayLabel: string,
  yesterdayLabel: string,
  timeFormat: TimeFormatPreference = currentTimeFormatPreference(),
) {
  const date = new Date(value);
  const today = new Date();
  const yesterday = new Date(today);
  yesterday.setDate(today.getDate() - 1);
  const sameDay = (left: Date, right: Date) => left.toDateString() === right.toDateString();
  if (sameDay(date, today)) return `${todayLabel} ${timestamp(value, locale, timeFormat)}`;
  if (sameDay(date, yesterday)) return `${yesterdayLabel} ${timestamp(value, locale, timeFormat)}`;
  const resolved = resolveTimeFormat(timeFormat);
  return getDateTimeFormatter(dateTimeFormatters, locale, resolved, {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    ...timeFormatIntlOptions(resolved),
  }).format(date);
}

export function contextExcerpt(context: string, term: string): string {
  return context.split(/(?<=[。！？.!?])/).find((sentence) => sentence.includes(term))?.trim() ?? context;
}
