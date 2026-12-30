import { Download, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../shared/app-utils";
import { providersApi } from "../providers/api";
import type { QwenRuntimeStatus } from "../providers/types";
import { formatBytes } from "../shared/lib/format-bytes";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { InlineAlert } from "../shared/ui/InlineAlert";

const NOTICE_CLOSE_MS = 160;
export const RUNTIME_POLL_BASE_MS = 750;
export const RUNTIME_POLL_MAX_MS = 12_000;

export function nextRuntimePollDelay(currentDelayMs: number, succeeded: boolean): number {
  if (succeeded) return RUNTIME_POLL_BASE_MS;
  return Math.min(Math.max(currentDelayMs, RUNTIME_POLL_BASE_MS) * 2, RUNTIME_POLL_MAX_MS);
}

export function RuntimeUpdateNotice({
  enabled,
  onOpenLocalModels,
  onRuntimeAvailableChange,
}: {
  enabled: boolean;
  onOpenLocalModels: () => void;
  onRuntimeAvailableChange?: (available: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const [runtime, setRuntime] = useState<QwenRuntimeStatus | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");
  const onAvailableRef = useRef(onRuntimeAvailableChange);
  onAvailableRef.current = onRuntimeAvailableChange;

  const refresh = useCallback(async () => {
    try {
      const next = await providersApi.qwenRuntime();
      onAvailableRef.current?.(next.available);
      setRuntime(next);
      return next;
    } catch {
      return null;
    }
  }, []);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    void providersApi.qwenRuntime()
      .then((next) => {
        if (!cancelled) {
          onAvailableRef.current?.(next.available);
          setRuntime(next);
        }
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [enabled]);

  const status = runtime?.installation.status;
  const installing = status === "downloading" || status === "verifying";

  useEffect(() => {
    if (!enabled || !installing) return;
    let cancelled = false;
    let timer: number | null = null;
    let inFlight = false;
    let delay = RUNTIME_POLL_BASE_MS;
    const clearTimer = () => {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
    };
    const schedule = (wait = delay) => {
      if (cancelled || document.hidden || timer !== null) return;
      timer = window.setTimeout(() => {
        timer = null;
        void poll();
      }, wait);
    };
    const poll = async () => {
      if (cancelled || document.hidden || inFlight) return;
      inFlight = true;
      let next: QwenRuntimeStatus | null = null;
      try {
        next = await refresh();
      } finally {
        inFlight = false;
      }
      if (cancelled || document.hidden) return;
      if (!next) {
        delay = nextRuntimePollDelay(delay, false);
        schedule(delay);
        return;
      }
      delay = nextRuntimePollDelay(delay, true);
      if (next.installation.status === "downloading" || next.installation.status === "verifying") {
        schedule(delay);
      }
    };
    const onVisibility = () => {
      if (document.hidden) {
        clearTimer();
      } else {
        clearTimer();
        void poll();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    schedule(delay);
    return () => {
      cancelled = true;
      clearTimer();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [enabled, installing, refresh]);

  const activeRuntime = enabled
    && !dismissed
    && runtime
    && !runtime.available
    && runtime.installation.update_available
    ? runtime
    : null;
  const presence = useAnimatedPresence(activeRuntime, NOTICE_CLOSE_MS);
  if (!presence.mounted || !presence.value) return null;

  const installation = presence.value.installation;
  const locale = i18n.resolvedLanguage ?? i18n.language;
  const errorText = actionError
    || (installation.error ? localizedError(installation.error, t, "errors.asr.download") : "");
  const percent = Math.min(100, Math.round(installation.progress * 100));

  const startUpdate = async () => {
    if (busy) return;
    setBusy(true);
    setActionError("");
    try {
      await providersApi.downloadQwenRuntime();
      await refresh();
    } catch (reason) {
      setActionError(localizedError(reason, t, "errors.asr.download"));
    } finally {
      setBusy(false);
    }
  };

  const cancelUpdate = async () => {
    if (busy) return;
    setBusy(true);
    setActionError("");
    try {
      await providersApi.cancelQwenRuntimeDownload();
      await refresh();
    } catch (reason) {
      setActionError(localizedError(reason, t, "errors.asr.download"));
    } finally {
      setBusy(false);
    }
  };

  const openModels = () => {
    setDismissed(true);
    onOpenLocalModels();
  };

  return (
    <aside
      className={`update-notice${presence.closing ? " closing" : ""}`}
      aria-labelledby="runtime-update-notice-title"
      aria-hidden={presence.closing || undefined}
      inert={presence.closing || undefined}
    >
      <div className="update-notice-icon" aria-hidden="true"><Download size={18} /></div>
      <div className="update-notice-copy">
        <div className="update-notice-header">
          <div className="update-notice-title-row">
            <strong id="runtime-update-notice-title">
              {t("updates.runtimeAvailableTitle")}
            </strong>
          </div>
          <div className="update-notice-meta">
            {installation.installed_version && (
              <span className="update-version-span">
                {installation.installed_version} → {installation.version}
              </span>
            )}
            <span>{formatBytes(installation.total_bytes, locale)}</span>
          </div>
        </div>

        {installing && (
          <div className="update-download-status" role="status">
            <span>{t(`settings.recognition.qwenStatus.${installation.status}`)}</span>
            <span className="update-download-metrics">
              {formatBytes(installation.downloaded_bytes, locale)} / {formatBytes(installation.total_bytes, locale)} · {percent}%
            </span>
            <div className="update-download-track">
              <i style={{ width: `${Math.max(2, percent)}%` }} />
            </div>
          </div>
        )}

        {errorText && (
          <InlineAlert tone="error" compact className="update-notice-error">
            {errorText}
          </InlineAlert>
        )}

        <div className="update-notice-actions">
          <button
            className="primary-button"
            type="button"
            disabled={busy}
            onClick={() => void (installing ? cancelUpdate() : startUpdate())}
          >
            {t(installing
              ? "common.cancel"
              : installation.status === "error" || errorText
                ? "common.retry"
                : "updates.runtimeUpdateNow")}
          </button>
          <button
            className="secondary-button"
            type="button"
            onClick={openModels}
          >
            {t("updates.openLocalModels")}
          </button>
          {!installing && (
            <button
              className="secondary-button"
              type="button"
              onClick={() => setDismissed(true)}
            >
              {t("updates.later")}
            </button>
          )}
        </div>
      </div>
      {!installing && (
        <button
          className="update-notice-close"
          type="button"
          aria-label={t("common.close")}
          onClick={() => setDismissed(true)}
        >
          <X size={16} />
        </button>
      )}
    </aside>
  );
}
