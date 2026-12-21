import { Check, Copy, KeyRound, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { subscribeCoreLanPairingPinUpdated } from "../core-client/useCoreEventStream";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { integrationsApi } from "./api";
import type { LanPairingPinStatus } from "./types";

const NOTICE_CLOSE_MS = 160;
const CLAIMED_DISMISS_MS = 2200;

interface ActivePinNotice {
  pin: string;
  expiresAtMs: number;
  totalSeconds: number;
  requesterLabel: string;
  requestEpoch: number;
  mode: "active" | "claimed";
}

function formatRequester(status: LanPairingPinStatus): string {
  const name = status.requester_name?.trim() ?? "";
  const addr = status.requester_addr?.trim() ?? "";
  if (name && addr && name !== addr) return `${name} (${addr})`;
  return name || addr;
}

function formatCountdown(seconds: number): string {
  const clamped = Math.max(0, Math.floor(seconds));
  const mins = Math.floor(clamped / 60);
  const secs = clamped % 60;
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function LanPairPinNotice({
  enabled,
  lanServerEnabled,
}: {
  enabled: boolean;
  lanServerEnabled: boolean;
}) {
  const { t } = useTranslation();
  const [notice, setNotice] = useState<ActivePinNotice | null>(null);
  const [remainingSeconds, setRemainingSeconds] = useState(0);
  const [copied, setCopied] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const epochRef = useRef(0);
  const noticeRef = useRef<ActivePinNotice | null>(null);
  const cancellingRef = useRef(false);
  const copyTimerRef = useRef<number | null>(null);

  noticeRef.current = notice;

  const clearCopyTimer = useCallback(() => {
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
  }, []);

  const showFromStatus = useCallback((status: LanPairingPinStatus) => {
    if (!status.active || !status.pin) return;
    clearCopyTimer();
    epochRef.current += 1;
    const expiresIn = Math.max(1, Math.ceil(status.expires_in_seconds));
    setCopied(false);
    setCancelling(false);
    cancellingRef.current = false;
    setActionError(null);
    setRemainingSeconds(expiresIn);
    setNotice({
      pin: status.pin,
      expiresAtMs: Date.now() + expiresIn * 1000,
      totalSeconds: expiresIn,
      requesterLabel: formatRequester(status),
      requestEpoch: epochRef.current,
      mode: "active",
    });
  }, [clearCopyTimer]);

  useEffect(() => () => {
    clearCopyTimer();
  }, [clearCopyTimer]);

  useEffect(() => {
    if (!enabled || !lanServerEnabled) {
      setActionError(null);
      setNotice(null);
      return;
    }
    let cancelled = false;
    void integrationsApi.lanServerPairPinStatus().then(
      (status) => {
        if (cancelled) return;
        if (status.active && status.pin && status.source === "remote") {
          showFromStatus(status);
        }
      },
      () => { /* non-fatal */ },
    );
    return () => {
      cancelled = true;
    };
  }, [enabled, lanServerEnabled, showFromStatus]);

  useEffect(() => {
    if (!enabled) return;
    return subscribeCoreLanPairingPinUpdated(({ status, reason }) => {
      if (reason === "requested" && status.active && status.pin) {
        showFromStatus(status);
        return;
      }
      if (reason === "claimed") {
        setActionError(null);
        setNotice((current) => {
          if (!current || current.mode !== "active") return current;
          return { ...current, mode: "claimed" };
        });
        return;
      }
      setActionError(null);
      setNotice(null);
    });
  }, [enabled, showFromStatus]);

  useEffect(() => {
    if (notice?.mode !== "claimed") return;
    const targetEpoch = notice.requestEpoch;
    const timer = window.setTimeout(() => {
      setNotice((current) => (current?.requestEpoch === targetEpoch ? null : current));
    }, CLAIMED_DISMISS_MS);
    return () => window.clearTimeout(timer);
  }, [notice?.mode, notice?.requestEpoch]);

  useEffect(() => {
    if (!notice || notice.mode !== "active") return;
    const syncRemaining = () => {
      const next = Math.max(0, Math.ceil((notice.expiresAtMs - Date.now()) / 1000));
      setRemainingSeconds(next);
      if (next <= 0) {
        setActionError(null);
        setNotice(null);
      }
    };
    syncRemaining();
    const timer = window.setInterval(syncRemaining, 500);
    return () => window.clearInterval(timer);
  }, [notice]);

  const copyPin = async (pin: string) => {
    const targetEpoch = noticeRef.current?.requestEpoch;
    setActionError(null);
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error("Clipboard API unavailable");
      }
      await navigator.clipboard.writeText(pin);
      if (noticeRef.current?.requestEpoch !== targetEpoch || noticeRef.current?.mode !== "active") {
        return;
      }
      setCopied(true);
      clearCopyTimer();
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, 2000);
    } catch {
      clearCopyTimer();
      setCopied(false);
      if (noticeRef.current?.requestEpoch === targetEpoch && noticeRef.current?.mode === "active") {
        setActionError(t("settings.system.lanServer.pinCopyFailed"));
      }
    }
  };

  const dismiss = async () => {
    const currentNotice = noticeRef.current;
    if (!currentNotice) return;
    if (currentNotice.mode === "claimed") {
      setActionError(null);
      setNotice(null);
      return;
    }
    if (cancellingRef.current) return;
    const targetEpoch = currentNotice.requestEpoch;
    cancellingRef.current = true;
    setCancelling(true);
    setActionError(null);
    try {
      await integrationsApi.cancelLanServerPairPin();
      setNotice((current) => (current?.requestEpoch === targetEpoch ? null : current));
    } catch {
      if (noticeRef.current?.requestEpoch === targetEpoch && noticeRef.current?.mode === "active") {
        setActionError(t("settings.system.lanServer.pinCancelFailed"));
      }
    } finally {
      cancellingRef.current = false;
      setCancelling(false);
    }
  };

  const presence = useAnimatedPresence(notice, NOTICE_CLOSE_MS);
  if (!presence.mounted || !presence.value) return null;

  const current = presence.value;
  const claimed = current.mode === "claimed";
  const formattedPin = `${current.pin.slice(0, 3)} ${current.pin.slice(3)}`;
  const expiring = remainingSeconds <= 15;
  const progressPercent = current.totalSeconds > 0
    ? Math.max(0, Math.min(100, (remainingSeconds / current.totalSeconds) * 100))
    : 0;

  return (
    <aside
      className={`lan-pair-pin-notice${claimed ? " is-claimed" : ""}${presence.closing ? " closing" : ""}`}
      role="status"
      aria-live="polite"
      aria-labelledby="lan-pair-pin-notice-title"
      aria-hidden={presence.closing || undefined}
      inert={presence.closing || undefined}
    >
      <div className="lan-pair-pin-notice-top">
        <div className="lan-pair-pin-notice-icon" aria-hidden="true">
          {claimed ? <Check size={17} /> : <KeyRound size={17} />}
        </div>
        <div className="lan-pair-pin-notice-header">
          <div className="lan-pair-pin-notice-title-row">
            <strong id="lan-pair-pin-notice-title">
              {t(claimed ? "settings.system.lanServer.pinNoticePairedTitle" : "settings.system.lanServer.pinNoticeTitle")}
            </strong>
            {!claimed && (
              <span className={`lan-pair-pin-notice-countdown${expiring ? " is-expiring" : ""}`}>
                {t("settings.system.lanServer.pinExpires", { time: formatCountdown(remainingSeconds) })}
              </span>
            )}
          </div>
          {current.requesterLabel && (
            <small className="lan-pair-pin-notice-meta">
              {t(
                claimed ? "settings.system.lanServer.pinNoticePairedDetail" : "settings.system.lanServer.pinNoticeFrom",
                { requester: current.requesterLabel },
              )}
            </small>
          )}
          {!current.requesterLabel && claimed && (
            <small className="lan-pair-pin-notice-meta">{t("settings.system.lanServer.pinNoticePairedFallback")}</small>
          )}
        </div>
        <button
          className="lan-pair-pin-notice-close"
          type="button"
          aria-label={t("common.close")}
          disabled={cancelling}
          onClick={() => void dismiss()}
        >
          <X size={15} aria-hidden="true" />
        </button>
      </div>

      {!claimed && (
        <>
          <div className="lan-pair-pin-notice-code-box">
            <code key={current.requestEpoch} className="lan-pair-pin-notice-code">
              {formattedPin}
            </code>
            <div className="lan-pair-pin-notice-track" aria-hidden="true">
              <i
                className={expiring ? "is-expiring" : undefined}
                style={{ width: `${progressPercent}%` }}
              />
            </div>
          </div>
          {actionError && (
            <InlineAlert tone="error" compact className="lan-pair-pin-notice-error">
              {actionError}
            </InlineAlert>
          )}
          <div className="lan-pair-pin-notice-actions">
            <button
              className="primary-button"
              type="button"
              onClick={() => void copyPin(current.pin)}
            >
              {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
              {t(copied ? "settings.system.lanServer.pinCopiedButton" : "settings.system.lanServer.copyPin")}
            </button>
            <button
              className="secondary-button"
              type="button"
              disabled={cancelling}
              onClick={() => void dismiss()}
            >
              {t("settings.system.lanServer.cancelPin")}
            </button>
          </div>
        </>
      )}
    </aside>
  );
}
