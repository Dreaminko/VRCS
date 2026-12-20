import { Download, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../shared/app-utils";
import { providersApi } from "../providers/api";
import type { QwenRuntimeStatus } from "../providers/types";
import { formatBytes } from "../settings/settings-derived";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { InlineAlert } from "../shared/ui/InlineAlert";

const NOTICE_CLOSE_MS = 160;

export function RuntimeUpdateNotice({
  enabled,
  onOpenLocalModels,
}: {
  enabled: boolean;
  onOpenLocalModels: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [runtime, setRuntime] = useState<QwenRuntimeStatus | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");

  const refresh = useCallback(async () => {
    try {
      const next = await providersApi.qwenRuntime();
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
        if (!cancelled) setRuntime(next);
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
    const schedule = () => {
      if (cancelled || document.hidden || timer !== null) return;
      timer = window.setTimeout(() => {
        timer = null;
        void poll();
      }, 750);
    };
    const poll = async () => {
      if (cancelled || document.hidden) return;
      const next = await refresh();
      if (cancelled || !next) return;
      if (next.installation.status === "downloading" || next.installation.status === "verifying") {
        schedule();
      }
    };
    const onVisibility = () => {
      if (!document.hidden) void poll();
    };
    document.addEventListener("visibilitychange", onVisibility);
    schedule();
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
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
  const errorText = actionError || installation.error || "";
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
