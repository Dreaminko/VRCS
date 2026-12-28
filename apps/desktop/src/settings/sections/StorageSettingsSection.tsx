import { useCallback, useEffect, useRef, useState } from "react";
import { Database, HardDrive, RefreshCw, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import { ConfirmDialog } from "../../shared/ui/ConfirmDialog";
import { useBusyMinWidth } from "../../shared/hooks/use-busy-min-width";
import { storageApi } from "../../storage/api";
import { localizedError } from "../../shared/app-utils";
import type { Settings } from "../types";
import type { DatabaseStorageStats } from "../../storage/types";
import { formatBytes } from "../settings-derived";
import type { ApplySettings } from "../settings-types";
import { InlineAlert } from "../../shared/ui/InlineAlert";

const MEBIBYTE = 1024 * 1024;
const MIN_QUOTA_MIB = 10;
const MAX_QUOTA_MIB = 10 * 1024;

export function StorageSettingsSection({
  locale,
  draft,
  applySettings,
}: {
  locale: string;
  draft: Settings;
  applySettings: ApplySettings;
}) {
  const { t } = useTranslation();
  const [stats, setStats] = useState<DatabaseStorageStats | null>(null);
  const [quotaText, setQuotaText] = useState(() => String(
    Math.round(draft.storage.subtitle_history_max_bytes / MEBIBYTE),
  ));
  const [busy, setBusy] = useState<"refresh" | "clear" | null>(null);
  const clearButtonLock = useBusyMinWidth(busy === "clear");
  const [message, setMessage] = useState("");
  const [messageError, setMessageError] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const statsErrorRef = useRef(false);

  useEffect(() => {
    setQuotaText(String(Math.round(draft.storage.subtitle_history_max_bytes / MEBIBYTE)));
  }, [draft.storage.subtitle_history_max_bytes]);

  const loadStats = useCallback(async (
    showBusy = false,
    isCancelled: () => boolean = () => false,
  ) => {
    if (showBusy) setBusy("refresh");
    try {
      const next = await storageApi.storageStats();
      if (isCancelled()) return;
      setStats(next);
      if (showBusy || statsErrorRef.current) {
        setMessage("");
        setMessageError(false);
      }
      statsErrorRef.current = false;
    } catch (reason) {
      if (!isCancelled()) {
        statsErrorRef.current = true;
        setMessageError(true);
        setMessage(localizedError(reason, t, "errors.storage.stats_failed"));
      }
    } finally {
      if (showBusy && !isCancelled()) setBusy(null);
    }
  }, [t]);

  useEffect(() => {
    let cancelled = false;
    let inFlight = false;
    let timer: number | null = null;
    const isHidden = () => typeof document !== "undefined" && document.hidden;
    const clearTimer = () => {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
    };
    const scheduleNext = () => {
      if (!cancelled && !isHidden()) {
        timer = window.setTimeout(() => void poll(), 5_000);
      }
    };
    const poll = async () => {
      if (cancelled || inFlight || isHidden()) return;
      inFlight = true;
      clearTimer();
      try {
        await loadStats(false, () => cancelled);
      } finally {
        inFlight = false;
      }
      scheduleNext();
    };
    const onVisibilityChange = () => {
      if (cancelled) return;
      if (isHidden()) {
        clearTimer();
      } else {
        void poll();
      }
    };
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibilityChange);
    }
    void poll();
    return () => {
      cancelled = true;
      clearTimer();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibilityChange);
      }
    };
  }, [loadStats]);

  const commitQuota = () => {
    const value = Number.parseInt(quotaText, 10);
    if (!Number.isInteger(value) || value < MIN_QUOTA_MIB || value > MAX_QUOTA_MIB) {
      statsErrorRef.current = false;
      setMessageError(true);
      setMessage(t("settings.storage.quotaInvalid", {
        min: MIN_QUOTA_MIB,
        max: new Intl.NumberFormat(locale).format(MAX_QUOTA_MIB),
      }));
      return;
    }
    const maxBytes = value * MEBIBYTE;
    if (maxBytes === draft.storage.subtitle_history_max_bytes) return;
    applySettings(
      (current) => ({
        ...current,
        storage: { ...current.storage, subtitle_history_max_bytes: maxBytes },
      }),
      () => {
        void loadStats();
        window.dispatchEvent(new Event("vrcs:subtitle-history-refresh"));
      },
      () => setQuotaText(String(Math.round(draft.storage.subtitle_history_max_bytes / MEBIBYTE))),
    );
  };

  const clearHistory = async () => {
    if (busy === "clear") return;
    setBusy("clear");
    statsErrorRef.current = false;
    setMessage("");
    setMessageError(false);
    try {
      setStats(await storageApi.clearSubtitleHistory());
      setMessage(t("settings.storage.clearComplete"));
      window.dispatchEvent(new Event("vrcs:subtitle-history-refresh"));
    } catch (reason) {
      setMessageError(true);
      setMessage(localizedError(reason, t, "errors.storage.clear_failed"));
    } finally {
      setBusy(null);
      setConfirmClear(false);
    }
  };

  const usagePercent = stats && stats.max_bytes > 0
    ? Math.min(100, (stats.used_bytes / stats.max_bytes) * 100)
    : 0;

  return (
    <section className="system-settings-group storage-section" aria-labelledby="system-storage-title">
      <div className="section-heading">
        <div><HardDrive size={18} /><h3 id="system-storage-title">{t("settings.storage.title")}</h3></div>
      </div>

      <div className="storage-usage-card">
        <div className="storage-usage-heading">
          <span className="storage-heading-icon" aria-hidden="true"><Database size={18} /></span>
          <div>
            <strong>{t("settings.storage.databaseUsage")}</strong>
          </div>
          <button className="secondary-button storage-refresh-button" type="button" disabled={busy !== null} onClick={() => void loadStats(true)}>
            <RefreshCw size={15} className={busy === "refresh" ? "spinning" : ""} />
            {t("common.refresh")}
          </button>
        </div>
        <div className="storage-meter" role="progressbar" aria-label={t("settings.storage.databaseUsage")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(usagePercent)}>
          <span style={{ transform: `scaleX(${usagePercent / 100})` }} />
        </div>
        <div className="storage-usage-summary">
          <strong>{stats ? formatBytes(stats.used_bytes, locale) : t("common.loading")}</strong>
          <span>{stats ? t("settings.storage.ofQuota", { quota: formatBytes(stats.max_bytes, locale) }) : ""}</span>
        </div>
        {stats && (
          <div className="storage-stat-grid">
            <div><span>{t("settings.storage.allocated")}</span><strong>{formatBytes(stats.allocated_bytes, locale)}</strong></div>
            <div><span>{t("settings.storage.reclaimable")}</span><strong>{formatBytes(stats.reclaimable_bytes, locale)}</strong></div>
          </div>
        )}
        {stats?.over_limit && (
          <InlineAlert tone="warning" compact role="status" className="storage-over-limit">
            {t("settings.storage.overLimit")}
          </InlineAlert>
        )}
      </div>

      <div className="storage-setting-row">
        <div>
          <strong>{t("settings.storage.quota")}</strong>
        </div>
        <label className="storage-quota-input">
          <span>{t("settings.storage.quota")}</span>
          <span>
            <input
              type="number"
              min={MIN_QUOTA_MIB}
              max={MAX_QUOTA_MIB}
              step={10}
              value={quotaText}
              onChange={(event) => setQuotaText(event.target.value)}
              onBlur={commitQuota}
              onKeyDown={(event) => {
                if (event.key === "Enter") event.currentTarget.blur();
              }}
            />
            <em>MiB</em>
          </span>
        </label>
      </div>

      <div className="storage-clear-row">
        <div>
          <strong>{t("settings.storage.clearHistory")}</strong>
        </div>
        <button
          ref={clearButtonLock.ref}
          style={clearButtonLock.minWidthStyle}
          className="secondary-button storage-clear-button"
          type="button"
          disabled={busy !== null}
          onClick={() => setConfirmClear(true)}
        >
          <Trash2 size={15} />
          {busy === "clear" ? t("settings.storage.clearing") : t("settings.storage.clearAction")}
        </button>
      </div>

      <ConfirmDialog
        open={confirmClear}
        title={t("settings.storage.clearHistory")}
        message={t("settings.storage.clearConfirm")}
        confirmLabel={t("settings.storage.clearAction")}
        busy={busy === "clear"}
        busyLabel={t("settings.storage.clearing")}
        icon={<Trash2 size={16} />}
        onClose={() => setConfirmClear(false)}
        onConfirm={clearHistory}
      />
      {message && (
        messageError ? (
          <InlineAlert tone="error" compact className="storage-feedback is-error">
            {message}
          </InlineAlert>
        ) : (
          <p className="storage-feedback" role="status">{message}</p>
        )
      )}
    </section>
  );
}
