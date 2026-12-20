import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { initializeCoreTransport } from "./transport";

export const CORE_STARTUP_CHANGED_EVENT = "core-startup-changed";
const FALLBACK_POLL_INTERVAL_MS = 1000;

const resetCallbacks = new Set<() => void>();

export function registerCoreResetCallback(callback: () => void): () => void {
  resetCallbacks.add(callback);
  return () => {
    resetCallbacks.delete(callback);
  };
}

function notifyCoreReset(): void {
  resetCallbacks.forEach((callback) => callback());
}

export interface CoreStartup {
  state: "starting" | "ready" | "failed";
  error: string | null;
}

export async function initializeCoreApi(): Promise<void> {
  notifyCoreReset();
  await initializeCoreTransport();
}

export async function coreStartup(): Promise<CoreStartup> {
  if (!isTauri()) return { state: "ready", error: null };
  return invoke<CoreStartup>("core_startup");
}

export async function retryCore(): Promise<void> {
  if (!isTauri()) return;
  await invoke("retry_core");
  notifyCoreReset();
}

export interface WatchCoreStartupDeps {
  isTauri?: () => boolean;
  listen?: (
    event: string,
    handler: (event: { payload: CoreStartup }) => void,
  ) => Promise<UnlistenFn>;
  initializeCoreApi?: () => Promise<void>;
  coreStartup?: () => Promise<CoreStartup>;
  setTimeout?: (callback: () => void, delay: number) => number;
  clearTimeout?: (id: number) => void;
}

/**
 * Watches desktop Core startup using Tauri push events when available, falling back
 * to low-frequency polling only if event subscription is unavailable.
 */
export function watchCoreStartup(
  handlers: {
    onState: (startup: CoreStartup) => void;
    onError: (reason: unknown) => void;
  },
  deps: WatchCoreStartupDeps = {},
): () => void {
  const checkTauri = deps.isTauri ?? isTauri;
  const subscribe = deps.listen ?? listen<CoreStartup>;
  const initApi = deps.initializeCoreApi ?? initializeCoreApi;
  const readStartup = deps.coreStartup ?? coreStartup;
  const schedule = deps.setTimeout ?? ((cb, delay) => window.setTimeout(cb, delay));
  const cancelSchedule = deps.clearTimeout ?? ((id) => window.clearTimeout(id));

  let cancelled = false;
  let settled = false;
  let listening = false;
  let timer: number | null = null;
  let unlisten: UnlistenFn | null = null;

  const stop = () => {
    if (timer !== null) {
      cancelSchedule(timer);
      timer = null;
    }
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  };

  const apply = (startup: CoreStartup): boolean => {
    if (cancelled || settled) return true;
    handlers.onState(startup);
    if (startup.state === "ready" || startup.state === "failed") {
      settled = true;
      stop();
      return true;
    }
    return false;
  };

  const pollOnce = async () => {
    try {
      const startup = await readStartup();
      if (apply(startup) || listening) return;
      timer = schedule(() => void pollOnce(), FALLBACK_POLL_INTERVAL_MS);
    } catch (reason) {
      if (!cancelled && !settled) {
        settled = true;
        stop();
        handlers.onError(reason);
      }
    }
  };

  const start = async () => {
    if (checkTauri()) {
      try {
        const dispose = await subscribe(CORE_STARTUP_CHANGED_EVENT, (event) => {
          apply(event.payload);
        });
        if (cancelled || settled) {
          dispose();
          return;
        }
        unlisten = dispose;
        listening = true;
      } catch {
        listening = false;
      }
    }
    try {
      await initApi();
      if (cancelled || settled) return;
      await pollOnce();
    } catch (reason) {
      if (!cancelled && !settled) {
        settled = true;
        stop();
        handlers.onError(reason);
      }
    }
  };

  void start();

  return () => {
    cancelled = true;
    stop();
  };
}
