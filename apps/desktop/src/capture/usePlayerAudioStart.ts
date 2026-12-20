import { useCallback, useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";

import { localizedError } from "../shared/app-utils";
import { runtimeApi } from "../core-client/runtime-api";
import { PLAYER_AUDIO_READING_MS, type PlayerAudioPreparation } from "./player-audio-vr";
export { PLAYER_AUDIO_READING_MS } from "./player-audio-vr";

type ElevationAction = "start_capture" | "start_network_capture" | "inspect_memory_compression" | "disable_memory_compression" | "enable_memory_compression";
export type CaptureResumeAction = "start_capture" | "start_network_capture";
export interface MemoryCompressionStatus {
  supported: boolean;
  elevated: boolean;
  enabled: boolean | null;
  restart_required: boolean;
}
type MemoryDialog = "manage" | "disable" | "enable" | null;

export function usePlayerAudioStart(options?: { os?: string; beforeMemoryChange: () => Promise<boolean> }) {
  const { t } = useTranslation();
  const optionsRef = useRef(options);
  optionsRef.current = options;
  const [notice, setNotice] = useState<{ requestId: number; openedAt: number } | null>(null);
  const sequence = useRef(0);
  const pending = useRef<{ requestId: number; openedAt: number; promise: Promise<boolean>; resolve: (value: boolean) => void } | null>(null);
  const preparingRef = useRef(false);
  const [preparation, setPreparation] = useState<PlayerAudioPreparation | null>(null);
  const [resumeAction, setResumeAction] = useState<CaptureResumeAction | null>(null);
  const resumeApproved = useRef<CaptureResumeAction | null>(null);
  const [memoryStatus, setMemoryStatus] = useState<MemoryCompressionStatus | null>(null);
  const [memoryDialog, setMemoryDialog] = useState<MemoryDialog>(null);
  const memoryChangeReturnDialog = useRef<"manage" | null>("manage");
  const [memoryError, setMemoryError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [changing, setChanging] = useState(false);
  const refreshPending = useRef<Promise<MemoryCompressionStatus> | null>(null);
  const changePending = useRef(false);

  const refreshMemory = useCallback((): Promise<MemoryCompressionStatus> => {
    if (refreshPending.current) return refreshPending.current;
    setRefreshing(true);
    setMemoryError(null);
    const request = (isTauri()
      ? invoke<MemoryCompressionStatus>("player_audio_memory_status")
      : Promise.resolve({ supported: false, elevated: false, enabled: null, restart_required: false }))
      .then((status) => { setMemoryStatus(status); return status; })
      .catch((error) => { setMemoryError(localizedError(error, t, "errors.operation")); throw error; })
      .finally(() => { refreshPending.current = null; setRefreshing(false); });
    refreshPending.current = request;
    return request;
  }, [t]);

  const elevate = useCallback(async (action: ElevationAction) => {
    if (!isTauri()) return true;
    const result = await invoke<"ready" | "relaunching" | "cancelled">("player_audio_ensure_privileges", { action });
    if (result === "cancelled") throw new Error(t("warnings.playerAudio.elevationCancelled"));
    return result === "ready";
  }, [t]);

  const runMemoryOperation = useCallback(async (operation: () => Promise<void>) => {
    if (changePending.current) return;
    changePending.current = true;
    setChanging(true);
    setMemoryError(null);
    try {
      await refreshPending.current?.catch(() => undefined);
      await operation();
    } catch (error) { setMemoryError(localizedError(error, t, "errors.operation")); }
    finally { changePending.current = false; setChanging(false); }
  }, [t]);

  const changeMemory = useCallback((enabled: boolean, resumed = false) => runMemoryOperation(async () => {
    if (!isTauri()) throw new Error(t("settings.audio.memory.desktopOnly"));
    if (!resumed && !await elevate(enabled ? "enable_memory_compression" : "disable_memory_compression")) return;
    if (optionsRef.current && !await optionsRef.current.beforeMemoryChange()) {
      throw new Error(t("settings.audio.memory.pauseFailed"));
    }
    const status = await invoke<MemoryCompressionStatus>("player_audio_set_memory_compression", { enabled });
    setMemoryStatus(status);
    setMemoryDialog(memoryChangeReturnDialog.current);
  }), [elevate, runMemoryOperation, t]);

  const authorizeMemory = useCallback(() => runMemoryOperation(async () => {
    if (await elevate("inspect_memory_compression")) await refreshMemory();
  }), [elevate, refreshMemory, runMemoryOperation]);

  useEffect(() => {
    let active = true;
    void refreshMemory().catch(() => undefined);
    if (isTauri()) void invoke<ElevationAction | null>("player_audio_pending_action").then(async (action) => {
      if (!active || !action) return;
      if (action === "start_capture" || action === "start_network_capture") {
        resumeApproved.current = action;
        setResumeAction(action);
      } else {
        const accepted = await invoke<ElevationAction | null>("player_audio_consume_action");
        if (accepted !== action) return;
        setMemoryDialog("manage");
        if (action === "inspect_memory_compression") await refreshMemory();
        else await changeMemory(action === "enable_memory_compression", true);
      }
    }).catch((error) => { if (active) setMemoryError(localizedError(error, t, "errors.operation")); });
    return () => { active = false; };
  }, [refreshMemory, changeMemory, t]);
  useEffect(() => () => { pending.current?.resolve(false); pending.current = null; }, []);

  const confirm = useCallback(() => {
    if (pending.current) return Promise.resolve(false);
    const openedAt = performance.now();
    let resolve!: (value: boolean) => void;
    const promise = new Promise<boolean>((done) => { resolve = done; });
    const requestId = ++sequence.current;
    pending.current = { requestId, openedAt, promise, resolve };
    setPreparation(null);
    setNotice({ requestId, openedAt });
    return promise;
  }, []);

  const decide = useCallback((accepted: boolean, requestId?: number) => {
    const request = pending.current;
    if (!request || (requestId !== undefined && requestId !== request.requestId)
      || (accepted && performance.now() - request.openedAt < PLAYER_AUDIO_READING_MS)) return;
    pending.current = null;
    setNotice(null);
    request.resolve(accepted);
  }, []);

  const checkMemoryBeforeStart = useCallback(async () => {
    if (!isTauri()) return true;
    // Linux and macOS have no Windows pagefile/MMAgent prerequisite; Core requests
    // the privileged helper only after a VRChat process is found.
    const os = optionsRef.current?.os ?? (await runtimeApi.platformCapabilities().catch((reason) => {
      console.warn("Failed to read platform capabilities before player audio start", reason);
      return null;
    }))?.os;
    if (os === "linux" || os === "macos") return true;
    setPreparation({ stage: "memory", detail: null });
    try {
      const status = await refreshMemory();
      if (status.supported && status.enabled === false && !status.restart_required) {
        setPreparation(null);
        return true;
      }
      const key = !status.supported ? "desktopOnly" : status.restart_required ? "restart" : status.enabled ? "enabled" : "unknown";
      setPreparation({ stage: "blocked", detail: t(`settings.audio.memory.${key}`) });
    } catch (error) { setPreparation({ stage: "failed", detail: localizedError(error, t, "errors.operation") }); }
    setMemoryDialog("manage");
    return false;
  }, [refreshMemory, t]);

  const ensurePrivileges = useCallback(async (action: CaptureResumeAction = "start_capture") => {
    setPreparation({ stage: "privileges", detail: null });
    try {
      if (!await elevate(action)) {
        setPreparation({ stage: "relaunching", detail: null });
        return false;
      }
      const ready = await checkMemoryBeforeStart();
      if (ready) setPreparation(null);
      return ready;
    } catch (error) {
      setPreparation({ stage: "failed", detail: localizedError(error, t, "errors.operation") });
      throw error;
    }
  }, [elevate, checkMemoryBeforeStart, t]);

  useEffect(() => {
    if (preparation?.stage !== "blocked" && preparation?.stage !== "failed") return;
    const timer = window.setTimeout(() => setPreparation(null), 10_000);
    return () => window.clearTimeout(timer);
  }, [preparation]);

  const prepare = useCallback(async (action: CaptureResumeAction = "start_capture") => {
    if (preparingRef.current) return false;
    preparingRef.current = true;
    try {
      if (resumeApproved.current !== null) {
        const expected = resumeApproved.current;
        resumeApproved.current = null;
        setResumeAction(null);
        const consumed = isTauri()
          ? await invoke<ElevationAction | null>("player_audio_consume_action").catch(() => null)
          : null;
        if (expected === action && consumed === action) {
          // Consumed only after Core and settings are ready, not during React's mount probe.
          return await checkMemoryBeforeStart();
        }
      }
      return await confirm() && await ensurePrivileges(action);
    } finally {
      preparingRef.current = false;
    }
  }, [confirm, ensurePrivileges, checkMemoryBeforeStart]);

  return { notice, preparation, decide, confirm, ensurePrivileges, prepare, resumeAction, resumeRequested: resumeAction !== null, memory: {
    status: memoryStatus, dialog: memoryDialog, error: memoryError, busy: refreshing || changing,
    changing, refresh: () => { void refreshMemory().catch(() => undefined); },
    open: () => { setMemoryDialog("manage"); void refreshMemory().catch(() => undefined); },
    close: () => { if (!changePending.current) setMemoryDialog(null); },
    requestChange: (enabled: boolean) => {
      memoryChangeReturnDialog.current = memoryDialog === "manage" ? "manage" : null;
      setMemoryError(null);
      setMemoryDialog(enabled ? "enable" : "disable");
    },
    cancelChange: () => { if (!changePending.current) setMemoryDialog(memoryChangeReturnDialog.current); },
    confirmChange: () => { if (memoryDialog === "enable" || memoryDialog === "disable") void changeMemory(memoryDialog === "enable"); },
    authorize: () => { void authorizeMemory(); },
  } };
}

export type PlayerAudioStart = ReturnType<typeof usePlayerAudioStart>;
