import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { request } from "../../core-client/transport";
import type { VrOcrModelStatus } from "../../integrations/types";
import { localizedError } from "../../shared/app-utils";

export function useOcrModels() {
  const { t } = useTranslation();
  const onPollFailed = useEffectEvent((reason: unknown) => {
    setError(localizedError(reason, t, "settings.vrOcr.modelFailed"));
  });
  const [models, setModels] = useState<VrOcrModelStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const stateRef = useRef<VrOcrModelStatus["state"] | undefined>(undefined);
  stateRef.current = models?.state;
  const [busy, setBusy] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [error, setError] = useState("");
  const schedulePollRef = useRef<(delayMs: number) => void>(() => undefined);
  const cancelPollRef = useRef<() => void>(() => undefined);
  const pollRef = useRef<() => Promise<VrOcrModelStatus | null>>(async () => null);
  const inFlightPollRef = useRef<Promise<VrOcrModelStatus | null> | null>(null);

  useEffect(() => {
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

    const poll = async (): Promise<VrOcrModelStatus | null> => {
      if (disposed || document.hidden) return null;
      cancelPoll();
      setLoading(true);
      const nextController = new AbortController();
      controller = nextController;
      const task = (async (): Promise<VrOcrModelStatus | null> => {
        try {
          const next = await request<VrOcrModelStatus>("/api/ocr/models", { signal: nextController.signal });
          if (disposed || nextController.signal.aborted) return null;
          stateRef.current = next.state;
          setModels(next);
          setError("");
          setLoading(false);
          if (next.state === "downloading") schedule(1_000);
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
  }, []);

  const retry = useCallback(async (): Promise<VrOcrModelStatus | null> => {
    if (inFlightPollRef.current) return inFlightPollRef.current;
    return pollRef.current();
  }, []);

  const download = async () => {
    if (busy) return false;
    cancelPollRef.current();
    setBusy(true);
    setError("");
    try {
      const next = await request<VrOcrModelStatus>("/api/ocr/models/download", { method: "POST" });
      stateRef.current = next.state;
      setModels(next);
      if (next.state === "downloading") schedulePollRef.current(1_000);
      return true;
    } catch (reason) {
      setError(localizedError(reason, t, "settings.vrOcr.modelFailed"));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (removing) return false;
    cancelPollRef.current();
    setRemoving(true);
    setError("");
    try {
      const next = await request<VrOcrModelStatus>("/api/ocr/models", { method: "DELETE" });
      stateRef.current = next.state;
      setModels(next);
      return true;
    } catch (reason) {
      setError(localizedError(reason, t, "settings.vrOcr.modelDeleteFailed"));
      return false;
    } finally {
      setRemoving(false);
    }
  };

  return {
    models,
    loading,
    busy,
    removing,
    error,
    retry,
    download,
    remove,
  };
}
