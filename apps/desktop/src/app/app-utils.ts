import type { TFunction } from "i18next";

import { ApiError, formatApiErrorMessage } from "../core-client/api-error.ts";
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

export function localizedError(
  reason: unknown,
  t: TFunction,
  fallbackKey: string,
): string {
  const missing = "__VRCS_UNTRANSLATED_ERROR__";
  const resolveCode = (code: string, params?: Record<string, unknown>) => {
    if (code.startsWith("platform.")) {
      return t(code, { ...params, defaultValue: missing });
    }
    if (code.startsWith("desktop_ocr.")) {
      return t(`ocrWindow.errors.${code.slice("desktop_ocr.".length)}`, {
        ...params,
        defaultValue: missing,
      });
    }
    if (code.startsWith("desktop_vision.")) {
      return t(`visionWindow.errors.${code.slice("desktop_vision.".length)}`, {
        ...params,
        defaultValue: missing,
      });
    }
    const direct = t(`errors.${code}`, { ...params, defaultValue: missing });
    if (direct !== missing) return direct;
    if (code.startsWith("asr.qwen_model.")) {
      return t(`errors.asr.model.${code.slice("asr.qwen_model.".length)}`, {
        ...params,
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
