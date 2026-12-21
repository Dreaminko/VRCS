import { Check, Copy, KeyRound, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { subscribeCoreLanPairingPinUpdated } from "../core-client/useCoreEventStream";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { integrationsApi } from "./api";
import type { LanPairingPinStatus } from "./types";

const NOTICE_CLOSE_MS = 160;
const CLAIMED_DISMISS_MS = 2200;

interface ActivePinNotice {
  pin: string;
  expiresAtMs: number;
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
  const epochRef = useRef(0);
  const claimedTimerRef = useRef<number | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  const clearClaimedTimer = useCallback(() => {
    if (claimedTimerRef.current !== null) {
      window.clearTimeout(claimedTimerRef.current);
      claimedTimerRef.current = null;
    }
  }, []);

  const clearCopyTimer = useCallback(() => {
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
  }, []);

  const showFromStatus = useCallback((status: LanPairingPinStatus) => {
    if (!status.active || !status.pin) return;
    clearClaimedTimer();
    epochRef.current += 1;
    const expiresIn = Math.max(1, Math.ceil(status.expires_in_seconds));
    setCopied(false);
    setCancelling(false);
    setRemainingSeconds(expiresIn);
    setNotice({
      pin: status.pin,
      expiresAtMs: Date.now() + expiresIn * 1000,
      requesterLabel: formatRequester(status),
      requestEpoch: epochRef.current,
      mode: "active",
    });
  }, [clearClaimedTimer]);

  useEffect(() => () => {
    clearClaimedTimer();
    clearCopyTimer();
  }, [clearClaimedTimer, clearCopyTimer]);

  useEffect(() => {
    if (!enabled || !lanServerEnabled) {
      clearClaimedTimer();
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
  }, [clearClaimedTimer, enabled, lanServerEnabled, showFromStatus]);

  useEffect(() => {
    if (!enabled) return;
    return subscribeCoreLanPairingPinUpdated(({ status, reason }) => {
      if (reason === "requested" && status.active && status.pin) {
        showFromStatus(status);
        return;
      }
      if (reason === "claimed") {
        setNotice((current) => {
          if (!current || current.mode !== "active") return current;
          clearClaimedTimer();
          claimedTimerRef.current = window.setTimeout(() => {
            claimedTimerRef.current = null;
            setNotice(null);
          }, CLAIMED_DISMISS_MS);
          return { ...current, mode: "claimed" };
        });
        return;
      }
      clearClaimedTimer();
      setNotice(null);
    });
  }, [clearClaimedTimer, enabled, showFromStatus]);

  useEffect(() => {
    if (!notice || notice.mode !== "active") return;
    const syncRemaining = () => {
      const next = Math.max(0, Math.ceil((notice.expiresAtMs - Date.now()) / 1000));
      setRemainingSeconds(next);
      if (next <= 0) {
        setNotice(null);
      }
    };
    syncRemaining();
    const timer = window.setInterval(syncRemaining, 500);
    return () => window.clearInterval(timer);
  }, [notice]);

  const copyPin = async (pin: string) => {
    try {
      await navigator.clipboard.writeText(pin);
      setCopied(true);
      clearCopyTimer();
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, 2000);
    } catch {
      setCopied(false);
    }
  };

  const dismiss = async () => {
    if (!notice) return;
    clearClaimedTimer();
    if (notice.mode === "claimed") {
      setNotice(null);
      return;
    }
    setCancelling(true);
    setNotice(null);
    try {
      await integrationsApi.cancelLanServerPairPin();
    } catch {
      // Already dismissed locally; Core will expire or replace the PIN.
    } finally {
      setCancelling(false);
    }
  };

  const presence = useAnimatedPresence(notice, NOTICE_CLOSE_MS);
  if (typeof document === "undefined" || !presence.mounted || !presence.value) return null;

  const current = presence.value;
  const claimed = current.mode === "claimed";
  const formattedPin = `${current.pin.slice(0, 3)} ${current.pin.slice(3)}`;

  return createPortal(
    <aside
      className={`lan-pair-pin-notice${claimed ? " is-claimed" : ""}${presence.closing ? " closing" : ""}`}
      role="status"
      aria-live="polite"
      aria-labelledby="lan-pair-pin-notice-title"
      aria-hidden={presence.closing || undefined}
      inert={presence.closing || undefined}
    >
      <div className="lan-pair-pin-notice-icon" aria-hidden="true">
        {claimed ? <Check size={18} /> : <KeyRound size={18} />}
      </div>
      <div className="lan-pair-pin-notice-body">
        <div className="lan-pair-pin-notice-header">
          <strong id="lan-pair-pin-notice-title">
            {t(claimed ? "settings.system.lanServer.pinNoticePairedTitle" : "settings.system.lanServer.pinNoticeTitle")}
          </strong>
          {current.requesterLabel && (
            <small>
              {t(
                claimed ? "settings.system.lanServer.pinNoticePairedDetail" : "settings.system.lanServer.pinNoticeFrom",
                { requester: current.requesterLabel },
              )}
            </small>
          )}
          {!current.requesterLabel && claimed && (
            <small>{t("settings.system.lanServer.pinNoticePairedFallback")}</small>
          )}
        </div>

        {!claimed && (
          <>
            <div className="lan-pair-pin-notice-code-box">
              <code key={current.requestEpoch} className="lan-pair-pin-notice-code">
                {formattedPin}
              </code>
              <span className="lan-pair-pin-notice-countdown">
                {t("settings.system.lanServer.pinExpires", { time: formatCountdown(remainingSeconds) })}
              </span>
            </div>
            <p className="lan-pair-pin-notice-hint">
              {t("settings.system.lanServer.pinNoticeHint")}
            </p>
            <div className="lan-pair-pin-notice-actions">
              <button
                className="primary-button"
                type="button"
                onClick={() => void copyPin(current.pin)}
              >
                {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
                {t(copied ? "settings.system.lanServer.pinCopied" : "settings.system.lanServer.copyPin")}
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
      </div>
      <button
        className="lan-pair-pin-notice-close"
        type="button"
        aria-label={t("common.close")}
        disabled={cancelling}
        onClick={() => void dismiss()}
      >
        <X size={16} aria-hidden="true" />
      </button>
    </aside>,
    document.body,
  );
}
