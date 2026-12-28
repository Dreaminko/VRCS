import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { getCurrentHealth as getStoredHealth, publishHealth } from "./health-store";
import { runtimeApi } from "./runtime-api";
import {
  retryCore as retryCoreStartup,
  watchCoreStartup,
} from "./startup-api";
import type { Health } from "./types";
import type { PlatformState } from "./capabilities";
import type { ReportRuntimeError } from "./useRuntimeErrors";

export interface CoreHealthController {
  getCurrent: () => Health | null;
  replace: (health: Health | null) => void;
  patch: (update: (current: Health | null) => Health | null) => void;
  refreshQuietly: () => Promise<Health | null>;
}

function mergeCapabilities(
  current: PlatformState,
  patch: Partial<PlatformState>,
): PlatformState {
  const next: PlatformState = {
    core: patch.core !== undefined ? patch.core : current.core,
    desktop: patch.desktop !== undefined ? patch.desktop : current.desktop,
  };
  return JSON.stringify(next) === JSON.stringify(current) ? current : next;
}

export function useCoreRuntime({
  clearError,
  clearErrorFrom,
  reportError,
  reportMessage,
}: {
  clearError: () => void;
  clearErrorFrom: (source: string) => void;
  reportError: ReportRuntimeError;
  reportMessage: (source: string, message: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const tRef = useRef(t);
  tRef.current = t;
  const [coreConfigured, setCoreConfigured] = useState(false);
  const [startupState, setStartupState] = useState<"starting" | "ready" | "failed">("starting");
  const [startupAttempt, setStartupAttempt] = useState(0);
  const [capabilities, setCapabilities] = useState<PlatformState>({ core: null, desktop: null });

  const refreshCoreCapabilities = useCallback(async (isCancelled?: () => boolean): Promise<boolean> => {
    try {
      const core = await runtimeApi.capabilities();
      if (isCancelled?.()) return true;
      setCapabilities((current) => mergeCapabilities(current, { core }));
      return true;
    } catch (reason) {
      console.warn("Failed to refresh core capabilities", reason);
      return false;
    }
  }, []);

  const refreshDesktopCapabilities = useCallback(async (isCancelled?: () => boolean): Promise<boolean> => {
    try {
      const desktop = await runtimeApi.platformCapabilities();
      if (isCancelled?.()) return true;
      setCapabilities((current) => mergeCapabilities(current, { desktop }));
      return true;
    } catch (reason) {
      console.warn("Failed to refresh desktop capabilities", reason);
      return false;
    }
  }, []);

  const refreshCapabilities = useCallback(async () => {
    await Promise.allSettled([refreshCoreCapabilities(), refreshDesktopCapabilities()]);
  }, [refreshCoreCapabilities, refreshDesktopCapabilities]);

  const commitHealth = useCallback((next: Health | null) => {
    publishHealth(next);
  }, []);

  const replaceHealth = useCallback((next: Health | null) => {
    commitHealth(next);
  }, [commitHealth]);
  const patchHealth = useCallback((update: (current: Health | null) => Health | null) => {
    commitHealth(update(getStoredHealth()));
  }, [commitHealth]);
  const getCurrentHealth = useCallback(() => getStoredHealth(), []);
  const refreshHealthQuietly = useCallback(async () => {
    try {
      const next = await runtimeApi.health();
      commitHealth(next);
      return getStoredHealth();
    } catch {
      return null;
    }
  }, [commitHealth]);

  useEffect(() => {
    return watchCoreStartup({
      onState: (startup) => {
        setStartupState(startup.state);
        if (startup.state === "ready") {
          setCoreConfigured(true);
        } else if (startup.state === "failed") {
          reportMessage("core", tRef.current("errors.core.initialize"));
        }
      },
      onError: (reason) => {
        setStartupState("failed");
        reportError(reason, "errors.core.initialize", "core");
      },
    });
  }, [reportError, reportMessage, startupAttempt]);

  useEffect(() => {
    if (!coreConfigured) return;
    let cancelled = false;
    let coreRetryTimer: number | null = null;
    let desktopRetryTimer: number | null = null;
    let unlisten: UnlistenFn | null = null;

    const loadCore = async () => {
      coreRetryTimer = null;
      const ok = await refreshCoreCapabilities(() => cancelled);
      if (!cancelled && !ok) {
        coreRetryTimer = window.setTimeout(() => void loadCore(), 2500);
      }
    };

    const loadDesktop = async () => {
      desktopRetryTimer = null;
      const ok = await refreshDesktopCapabilities(() => cancelled);
      if (!cancelled && !ok) {
        desktopRetryTimer = window.setTimeout(() => void loadDesktop(), 2500);
      }
    };

    void loadCore();
    void loadDesktop();

    if (isTauri()) {
      void listen("desktop-shortcuts-changed", () => {
        void refreshDesktopCapabilities(() => cancelled);
      }).then((dispose) => {
        if (cancelled) dispose();
        else unlisten = dispose;
      }).catch((reason) => {
        console.warn("Failed to listen for desktop shortcut changes", reason);
      });
    }
    return () => {
      cancelled = true;
      if (coreRetryTimer !== null) window.clearTimeout(coreRetryTimer);
      if (desktopRetryTimer !== null) window.clearTimeout(desktopRetryTimer);
      unlisten?.();
    };
  }, [coreConfigured, refreshCoreCapabilities, refreshDesktopCapabilities]);

  useEffect(() => {
    if (!coreConfigured) return;
    let cancelled = false;
    let inFlight = false;
    let timer: number | null = null;
    const clearTimer = () => {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
    };
    const poll = async () => {
      if (inFlight) return;
      inFlight = true;
      clearTimer();
      const hidden = typeof document !== "undefined" && document.hidden;
      let interval = hidden ? 10000 : 2500;
      try {
        const next = await runtimeApi.health();
        if (cancelled) return;
        if (next.capture_requested && ["waiting_key", "acquiring_key", "retrying_key"].includes(next.player_audio?.phase ?? "")) interval = 250;
        commitHealth(next);
        clearErrorFrom("core");
      } catch (reason) {
        if (cancelled) return;
        if (getStoredHealth() === null) reportError(reason, "errors.core.connect", "core");
        else commitHealth(null);
      } finally {
        inFlight = false;
      }
      if (!cancelled) timer = window.setTimeout(() => void poll(), interval);
    };
    const onVisibilityChange = () => {
      if (!document.hidden && !cancelled) void poll();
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
  }, [clearErrorFrom, commitHealth, coreConfigured, reportError]);

  const uiLocale = i18n.resolvedLanguage ?? i18n.language;
  useEffect(() => {
    if (!coreConfigured || !uiLocale) return;
    void runtimeApi.setUiLanguage(uiLocale).catch(() => undefined);
  }, [coreConfigured, startupState, uiLocale]);

  const retry = useCallback(async () => {
    clearError();
    setCoreConfigured(false);
    setStartupState("starting");
    commitHealth(null);
    setCapabilities((current) => mergeCapabilities(current, { core: null, desktop: null }));
    try {
      await retryCoreStartup();
      setStartupAttempt((attempt) => attempt + 1);
    } catch (reason) {
      setStartupState("failed");
      reportError(reason, "errors.core.initialize", "core");
    }
  }, [clearError, commitHealth, reportError]);

  const healthController: CoreHealthController = useMemo(() => ({
    getCurrent: getCurrentHealth,
    replace: replaceHealth,
    patch: patchHealth,
    refreshQuietly: refreshHealthQuietly,
  }), [getCurrentHealth, patchHealth, refreshHealthQuietly, replaceHealth]);

  return {
    coreConfigured,
    ready: startupState === "ready",
    startupFailed: startupState === "failed",
    retry,
    health: healthController,
    capabilities,
    refreshCapabilities,
  };
}
