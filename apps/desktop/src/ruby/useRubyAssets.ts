import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../shared/app-utils";
import type { RubyAssetStatus } from "../shared/protocol/ruby";
import {
  cancelRubyAssetDownload,
  deleteRubyAsset,
  downloadRubyAsset,
  getRubyAssets,
  JA_SUDACHI_ASSET_ID,
} from "./ruby-api";
import { invalidateRubyAnnotationCache } from "./ruby-store";

export function useRubyAssets(active = true) {
  const { t } = useTranslation();
  const onPollFailed = useEffectEvent((reason: unknown) => {
    setError(localizedError(reason, t, "settings.ruby.assetFailed"));
  });
  const [asset, setAsset] = useState<RubyAssetStatus | null>(null);
  const [loading, setLoading] = useState(active);
  const stateRef = useRef<RubyAssetStatus["state"] | undefined>(undefined);
  stateRef.current = asset?.state;
  const [busy, setBusy] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [error, setError] = useState("");
  const schedulePollRef = useRef<(delayMs: number) => void>(() => undefined);
  const cancelPollRef = useRef<() => void>(() => undefined);
  const pollRef = useRef<() => Promise<RubyAssetStatus | null>>(async () => null);
  const inFlightPollRef = useRef<Promise<RubyAssetStatus | null> | null>(null);

  useEffect(() => {
    if (!active) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let controller: AbortController | null = null;

    const cancelPoll = () => {
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      controller?.abort();
      controller = null;
      inFlightPollRef.current = null;
    };

    const schedule = (delayMs: number) => {
      if (disposed || timer !== undefined || document.hidden) return;
      timer = setTimeout(() => {
        timer = undefined;
        void poll();
      }, delayMs);
    };

    const poll = async (): Promise<RubyAssetStatus | null> => {
      if (disposed || document.hidden) return null;
      cancelPoll();
      setLoading(true);
      const nextController = new AbortController();
      controller = nextController;
      const task = (async (): Promise<RubyAssetStatus | null> => {
        try {
          const response = await getRubyAssets(nextController.signal);
          if (disposed || nextController.signal.aborted) return null;
          const next = response.assets.find((item) => item.id === JA_SUDACHI_ASSET_ID)
            ?? response.assets[0]
            ?? null;
          const prev = stateRef.current;
          stateRef.current = next?.state;
          setAsset(next);
          setError("");
          setLoading(false);
          if (prev && prev !== next?.state && (next?.state === "ready" || next?.state === "missing")) {
            invalidateRubyAnnotationCache();
          }
          if (next?.state === "downloading") schedule(1_000);
          return next;
        } catch (reason) {
          if (disposed || nextController.signal.aborted) return null;
          onPollFailed(reason);
          setLoading(false);
          if (stateRef.current === "downloading") schedule(3_000);
          return null;
        } finally {
          if (controller === nextController) {
            inFlightPollRef.current = null;
          }
        }
      })();
      inFlightPollRef.current = task;
      return task;
    };

    schedulePollRef.current = schedule;
    cancelPollRef.current = cancelPoll;
    pollRef.current = poll;
    const onVisibility = () => {
      if (!document.hidden && (stateRef.current === undefined || stateRef.current === "downloading")) {
        void poll();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    void poll();
    return () => {
      disposed = true;
      schedulePollRef.current = () => undefined;
      cancelPollRef.current = () => undefined;
      pollRef.current = async () => null;
      cancelPoll();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [active]);

  const retry = useCallback(async (): Promise<RubyAssetStatus | null> => {
    if (inFlightPollRef.current) return inFlightPollRef.current;
    return pollRef.current();
  }, []);

  const download = async () => {
    if (busy) return false;
    cancelPollRef.current();
    setBusy(true);
    setError("");
    try {
      const next = await downloadRubyAsset(JA_SUDACHI_ASSET_ID);
      stateRef.current = next.state;
      setAsset(next);
      if (next.state === "ready") invalidateRubyAnnotationCache();
      if (next.state === "downloading") schedulePollRef.current(1_000);
      return true;
    } catch (reason) {
      setError(localizedError(reason, t, "settings.ruby.assetFailed"));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const cancel = async () => {
    if (cancelling) return false;
    cancelPollRef.current();
    setCancelling(true);
    setError("");
    try {
      const next = await cancelRubyAssetDownload(JA_SUDACHI_ASSET_ID);
      stateRef.current = next.state;
      setAsset(next);
      if (next.state === "downloading") schedulePollRef.current(1_000);
      return true;
    } catch (reason) {
      setError(localizedError(reason, t, "settings.ruby.assetFailed"));
      if (stateRef.current === "downloading") schedulePollRef.current(3_000);
      return false;
    } finally {
      setCancelling(false);
    }
  };

  const remove = async () => {
    if (removing) return false;
    cancelPollRef.current();
    setRemoving(true);
    setError("");
    try {
      const next = await deleteRubyAsset(JA_SUDACHI_ASSET_ID);
      stateRef.current = next.state;
      setAsset(next);
      invalidateRubyAnnotationCache();
      return true;
    } catch (reason) {
      setError(localizedError(reason, t, "settings.ruby.assetDeleteFailed"));
      return false;
    } finally {
      setRemoving(false);
    }
  };

  return {
    asset,
    loading,
    busy,
    cancelling,
    removing,
    error,
    retry,
    download,
    cancel,
    remove,
  };
}
