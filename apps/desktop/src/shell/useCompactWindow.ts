import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { NATIVE_APP } from "../shared/app-environment";
import { runtimeApi } from "../core-client/runtime-api";
import {
  applyInterfaceScale,
  DEFAULT_INTERFACE_SCALE,
  readInterfaceScale,
} from "../shared/interface-scale";
import { normalizeCompactFontSize } from "./compact-layout";
import {
  clampCompactWindowHeight,
  compactWindowConstraints,
  COMPACT_WINDOW_SIZE,
  compactWindowSize,
  fitCompactWindowPosition,
  readCompactAlwaysOnTop,
  readCompactDisplayMode,
  readCompactFontSize,
  readCompactLockShortcut,
  readCompactWindowPosition,
  writeCompactAlwaysOnTop,
  writeCompactDisplayMode,
  writeCompactFontSize,
  writeCompactWindowPosition,
  type CompactDisplayMode,
  type CompactPanelState,
  type CompactWindowPosition,
} from "./compact-mode";

export function useCompactWindow({
  alwaysOnTopAvailable,
  desktopOs,
  clearErrorFrom,
  reportError,
}: {
  alwaysOnTopAvailable?: boolean;
  desktopOs?: string;
  clearErrorFrom: (source: string) => void;
  reportError: (reason: unknown, fallbackKey: string, source?: string) => void;
}) {
  const [compact, setCompact] = useState(false);
  const [locked, setLocked] = useState(false);
  const [lockShortcut, setLockShortcut] = useState<string | null>(null);
  const lockedRef = useRef(false);
  const lockListenerRef = useRef<UnlistenFn | null>(null);
  const [displayMode, setDisplayMode] = useState<CompactDisplayMode>(() => readCompactDisplayMode());
  const toggleDisplayMode = useCallback(() => {
    setDisplayMode((previous) => {
      const next: CompactDisplayMode = previous === "fixed" ? "scroll" : "fixed";
      writeCompactDisplayMode(next);
      return next;
    });
  }, []);
  const [fontSize, setFontSizeState] = useState(readCompactFontSize);
  const setFontSize = useCallback((size: number) => {
    const next = normalizeCompactFontSize(size);
    setFontSizeState(next);
    writeCompactFontSize(next);
  }, []);
  const [alwaysOnTop, setAlwaysOnTop] = useState<boolean>(() => readCompactAlwaysOnTop());
  const alwaysOnTopEnabledRef = useRef(alwaysOnTop);
  alwaysOnTopEnabledRef.current = alwaysOnTop;
  const [transparentBackground, setTransparentBackground] = useState(false);
  const [backgroundOpacity, setBackgroundOpacity] = useState(100);
  const toggleCompactBackground = useCallback(() => {
    setTransparentBackground((previous) => !previous);
  }, []);
  const [height, setHeight] = useState<number>(COMPACT_WINDOW_SIZE.height);
  const alwaysOnTopRef = useRef(alwaysOnTopAvailable);
  alwaysOnTopRef.current = alwaysOnTopAvailable;
  const topmostTaskRef = useRef<Promise<void> | null>(null);
  const topmostPendingRef = useRef(false);
  const lockTaskRef = useRef<Promise<void> | null>(null);
  const lockPendingRef = useRef(false);
  const compactModeRef = useRef(false);
  const modeTaskRef = useRef<Promise<boolean>>(Promise.resolve(true));
  const preCompactWindowRef = useRef<{
    width: number;
    height: number;
    position?: CompactWindowPosition;
    maximized: boolean;
  } | null>(null);
  // null means a native adjustment was interrupted or only partially applied.
  const panelStateRef = useRef<CompactPanelState | null>(false);
  const requestedPanelStateRef = useRef<CompactPanelState>(false);
  const panelTaskRef = useRef<{ promise: Promise<void>; running: boolean } | null>(null);
  const userHeightRef = useRef<number>(COMPACT_WINDOW_SIZE.height);
  const autoCaptionHeightRef = useRef<number | null>(null);
  const heightRef = useRef<number>(COMPACT_WINDOW_SIZE.height);
  const nativeHeightRef = useRef<number>(COMPACT_WINDOW_SIZE.height);

  const startLockShortcut = useCallback(async () => {
    let unlisten: UnlistenFn | undefined;
    try {
      const os = desktopOs ?? (await runtimeApi.platformCapabilities())?.os;
      if (os !== "windows" && os !== "macos") return;
      const shortcut = readCompactLockShortcut();
      unlisten = await listen<{ locked: boolean; error?: string }>("compact-lock-changed", ({ payload }) => {
        lockedRef.current = payload.locked;
        setLocked(payload.locked);
        if (payload.error) reportError(payload.error, "errors.window.compactLock", "compactLock");
        else clearErrorFrom("compactLock");
      });
      await invoke("configure_compact_lock", { shortcut });
      lockListenerRef.current = unlisten;
      setLockShortcut(shortcut);
      clearErrorFrom("compactLock");
    } catch (reason) {
      unlisten?.();
      reportError(reason, "errors.window.compactLockShortcut", "compactLock");
    }
  }, [clearErrorFrom, desktopOs, reportError]);

  const stopLockShortcut = useCallback(async () => {
    if (!lockListenerRef.current) {
      clearErrorFrom("compactLock");
      return;
    }
    await invoke("configure_compact_lock", { shortcut: null });
    lockListenerRef.current();
    lockListenerRef.current = null;
    lockedRef.current = false;
    setLocked(false);
    setLockShortcut(null);
    clearErrorFrom("compactLock");
  }, [clearErrorFrom]);

  const rememberUserResize = useCallback((nativeHeight: number) => {
    // Apply only the user's delta, not temporary composer space or capped height.
    const nextHeight = clampCompactWindowHeight(heightRef.current + nativeHeight - nativeHeightRef.current);
    userHeightRef.current = nextHeight;
    autoCaptionHeightRef.current = null;
    heightRef.current = nextHeight;
    nativeHeightRef.current = nativeHeight;
    setHeight(nextHeight);
  }, []);

  useEffect(() => {
    if (!NATIVE_APP || !compact) return;

    let disposed = false;
    let stopPositionTracking: UnlistenFn | undefined;
    let positionSaveTimer: number | null = null;
    let pendingPosition: CompactWindowPosition | null = null;
    void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
      if (disposed) return;
      const appWindow = getCurrentWindow();
      const unlisten = await appWindow.onMoved(({ payload }) => {
        if (disposed || !compactModeRef.current || lockedRef.current) return;
        pendingPosition = payload;
        if (positionSaveTimer !== null) window.clearTimeout(positionSaveTimer);
        positionSaveTimer = window.setTimeout(() => {
          positionSaveTimer = null;
          const next = pendingPosition;
          pendingPosition = null;
          if (!next || disposed || !compactModeRef.current || lockedRef.current) return;
          void appWindow.isMinimized().then((minimized) => {
            if (!minimized && !disposed && compactModeRef.current && !lockedRef.current) {
              writeCompactWindowPosition(next);
            }
          }).catch(() => undefined);
        }, 150);
      });
      if (disposed) unlisten();
      else stopPositionTracking = unlisten;
    }).catch((reason) => console.warn("Could not track compact window position", reason));
    let heightReadId = 0;
    const syncHeight = async () => {
      const task = panelTaskRef.current;
      const panelState = panelStateRef.current;
      if (!compactModeRef.current || lockedRef.current || panelState === true || panelState === null || task?.running) return;
      const readId = ++heightReadId;
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const appWindow = getCurrentWindow();
        const [innerSize, scaleFactor] = await Promise.all([
          appWindow.innerSize(),
          appWindow.scaleFactor(),
        ]);
        // Read native geometry for delayed resize events, and discard reads
        // that overlap a panel adjustment, even if that task already finished.
        if (disposed || readId !== heightReadId || !compactModeRef.current || lockedRef.current || panelStateRef.current !== panelState
          || task !== panelTaskRef.current || task?.running) return;
        rememberUserResize(innerSize.toLogical(scaleFactor).height);
      } catch (reason) {
        if (!disposed && compactModeRef.current) {
          reportError(reason, "errors.window.compactResize", "window");
        }
      }
    };
    let resizeFrame: number | null = null;
    const onResize = () => {
      if (resizeFrame !== null) return;
      resizeFrame = window.requestAnimationFrame(() => {
        resizeFrame = null;
        void syncHeight();
      });
    };
    void syncHeight();
    window.addEventListener("resize", onResize);
    return () => {
      disposed = true;
      stopPositionTracking?.();
      pendingPosition = null;
      if (positionSaveTimer !== null) window.clearTimeout(positionSaveTimer);
      if (resizeFrame !== null) window.cancelAnimationFrame(resizeFrame);
      window.removeEventListener("resize", onResize);
    };
  }, [compact, rememberUserResize, reportError]);

  const resizeCompactWindow = useCallback((panelState: CompactPanelState): Promise<void> => {
    if (!compactModeRef.current) return Promise.resolve();
    requestedPanelStateRef.current = panelState;
    if (lockedRef.current) return Promise.resolve();
    const currentTask = panelTaskRef.current;
    if (currentTask?.running) return currentTask.promise;
    const atTarget = (target: CompactPanelState) => panelStateRef.current === target
      && nativeHeightRef.current === compactWindowSize(target, 0, heightRef.current).height;
    if (atTarget(panelState)) return Promise.resolve();
    if (!NATIVE_APP) {
      panelStateRef.current = panelState;
      nativeHeightRef.current = compactWindowSize(panelState, 0, heightRef.current).height;
      return Promise.resolve();
    }

    // Mark the task before the first asynchronous read so resize events cannot
    // save the panel's height as the subtitle's restore height.
    const task = { promise: Promise.resolve(), running: true };
    panelTaskRef.current = task;
    task.promise = (async () => {
      let failure: { reason: unknown } | undefined;
      try {
        for (let attempt = 0; attempt < 4 && compactModeRef.current && !lockedRef.current; attempt += 1) {
          const target = requestedPanelStateRef.current;
          if (atTarget(target)) break;
          try {
            const syncUserHeight = panelStateRef.current !== true && panelStateRef.current !== null;
            const previousNativeHeight = nativeHeightRef.current;
            panelStateRef.current = null;
            const result = await invoke<{ width: number; height: number; baseHeight: number } | null>(
              "resize_compact_window",
              {
                args: {
                  baseHeight: heightRef.current,
                  chatboxHeight: typeof target === "number" ? target : 0,
                  overlayOpen: target === true,
                  syncUserHeight,
                  previousNativeHeight,
                },
              },
            );
            if (!compactModeRef.current) break;
            // The native hotkey can lock the window before its event reaches this webview.
            if (!result) break;
            if (syncUserHeight && result.baseHeight !== heightRef.current) {
              userHeightRef.current = result.baseHeight;
              autoCaptionHeightRef.current = null;
              heightRef.current = result.baseHeight;
              setHeight(result.baseHeight);
            }
            panelStateRef.current = target;
            nativeHeightRef.current = result.height;
          } catch (reason) {
            failure = { reason };
            // Process a newer target after failure, but never retry indefinitely.
            if (requestedPanelStateRef.current === target) break;
          }
        }
        if (failure) throw failure.reason;
      } finally {
        task.running = false;
      }
    })();
    return task.promise;
  }, []);

  useEffect(() => {
    if (!compact || locked) return;
    void resizeCompactWindow(requestedPanelStateRef.current).catch((reason) => {
      reportError(reason, "errors.window.compactResize", "window");
    });
  }, [compact, locked, reportError, resizeCompactWindow]);

  const ensureCaptionHeight = useCallback(async (minimum: number) => {
    if (!compactModeRef.current || lockedRef.current || requestedPanelStateRef.current === true) return;
    let target: number;
    if (minimum <= 0) {
      if (autoCaptionHeightRef.current === null) return;
      autoCaptionHeightRef.current = null;
      target = userHeightRef.current;
    } else {
      const clamped = clampCompactWindowHeight(minimum);
      autoCaptionHeightRef.current = clamped;
      target = Math.max(userHeightRef.current, clamped);
    }
    if (target === heightRef.current) return;
    heightRef.current = target;
    setHeight(target);
    try {
      await resizeCompactWindow(requestedPanelStateRef.current);
    } catch (reason) {
      reportError(reason, "errors.window.compactResize", "window");
    }
  }, [reportError, resizeCompactWindow]);

  const resolveCanTopmost = useCallback(async () => (
    alwaysOnTopRef.current
    ?? (await runtimeApi.platformCapabilities())?.always_on_top.available
    ?? false
  ), []);

  const setCompactMode = useCallback((
    next: boolean,
    onExitCompact: () => void = () => undefined,
  ): Promise<boolean> => {
    const run = async (): Promise<boolean> => {
      if (compactModeRef.current === next) return true;
      const previousMode = compactModeRef.current;
      const hadLockShortcut = lockListenerRef.current !== null;
      compactModeRef.current = next;
      try {
        if (!next) {
          // Stop new panel work immediately and let any issued native call finish
          // before restoring the main window. Its caller reports panel failures.
          await panelTaskRef.current?.promise.catch(() => undefined);
          await lockTaskRef.current?.catch(() => undefined);
          await stopLockShortcut();
        }
        await topmostTaskRef.current?.catch(() => undefined);
        if (!NATIVE_APP) {
          panelStateRef.current = false;
          requestedPanelStateRef.current = false;
          nativeHeightRef.current = heightRef.current;
          if (!next) onExitCompact();
          await applyInterfaceScale(next ? DEFAULT_INTERFACE_SCALE : readInterfaceScale());
          setCompact(next);
          clearErrorFrom("window");
          return true;
        }

        const { availableMonitors, currentMonitor, getCurrentWindow, LogicalSize, PhysicalPosition } = await import(
          "@tauri-apps/api/window"
        );
        const appWindow = getCurrentWindow();
        const canTopmost = await resolveCanTopmost();
        if (next) {
          try {
            const maximized = await appWindow.isMaximized().catch(() => false);
            if (maximized) {
              await appWindow.unmaximize().catch((reason) => console.warn("Failed to unmaximize compact window", reason));
            }
            const [innerSize, outerPosition, scaleFactor] = await Promise.all([
              appWindow.innerSize(),
              appWindow.outerPosition().catch(() => null),
              appWindow.scaleFactor(),
            ]);
            const logicalSize = innerSize.toLogical(scaleFactor);
            preCompactWindowRef.current = {
              width: Math.max(860, Math.round(logicalSize.width)),
              height: Math.max(620, Math.round(logicalSize.height)),
              position: outerPosition ?? undefined,
              maximized,
            };
          } catch {
            preCompactWindowRef.current = null;
          }
          if (canTopmost) {
            await invoke("set_compact_window_topmost", { enabled: alwaysOnTopEnabledRef.current });
          }
          panelStateRef.current = false;
          requestedPanelStateRef.current = false;
          const compactSize = compactWindowSize(
            false,
            COMPACT_WINDOW_SIZE.width,
            heightRef.current,
          );
          await appWindow.setSizeConstraints(compactWindowConstraints(false));
          await appWindow.setSize(new LogicalSize(compactSize.width, compactSize.height));
          nativeHeightRef.current = compactSize.height;
          await appWindow.setResizable(true);
          const savedPosition = readCompactWindowPosition();
          if (savedPosition) {
            try {
              const [monitors, outerSize, currentScale] = await Promise.all([
                availableMonitors(), appWindow.outerSize(), appWindow.scaleFactor(),
              ]);
              const savedMonitor = monitors.find(({ position, size }) =>
                savedPosition.x >= position.x && savedPosition.x < position.x + size.width
                && savedPosition.y >= position.y && savedPosition.y < position.y + size.height);
              const targetMonitor = savedMonitor ?? await currentMonitor();
              if (targetMonitor) {
                const scale = targetMonitor.scaleFactor / currentScale;
                const target = fitCompactWindowPosition(
                  savedMonitor ? savedPosition : await appWindow.outerPosition(),
                  { width: outerSize.width * scale, height: outerSize.height * scale },
                  targetMonitor.workArea,
                );
                await appWindow.setPosition(new PhysicalPosition(target.x, target.y));
              }
            } catch (reason) {
              console.warn("Could not restore compact window position", reason);
            }
          }
          setHeight(compactSize.height);
        } else {
          const [minimized, position] = await Promise.all([
            appWindow.isMinimized().catch(() => false),
            appWindow.outerPosition().catch(() => null),
          ]);
          if (!minimized && position) writeCompactWindowPosition(position);
          const saved = preCompactWindowRef.current;
          preCompactWindowRef.current = null;
          autoCaptionHeightRef.current = null;
          heightRef.current = userHeightRef.current;
          if (canTopmost) await invoke("set_compact_window_topmost", { enabled: false });
          await appWindow.setResizable(true);
          await appWindow.setSizeConstraints({ minWidth: 860, minHeight: 620 });
          if (saved?.position) {
            await appWindow.setPosition(new PhysicalPosition(saved.position.x, saved.position.y)).catch((reason) =>
              console.warn("Failed to restore compact window position", reason),
            );
          }
          await appWindow.setSize(new LogicalSize(saved?.width ?? 1180, saved?.height ?? 760));
          if (saved?.maximized) {
            await appWindow.maximize().catch((reason) =>
              console.warn("Failed to restore compact window maximization", reason),
            );
          }
          panelStateRef.current = false;
          onExitCompact();
        }

        await appWindow.setShadow(!next);
        await applyInterfaceScale(next ? DEFAULT_INTERFACE_SCALE : readInterfaceScale());
        setCompact(next);
        clearErrorFrom("window");
        if (next) await startLockShortcut();
        return true;
      } catch (reason) {
        compactModeRef.current = previousMode;
        if (hadLockShortcut && !lockListenerRef.current) await startLockShortcut();
        void applyInterfaceScale(previousMode ? DEFAULT_INTERFACE_SCALE : readInterfaceScale());
        reportError(
          reason,
          "errors.window.compactToggle",
          "window",
        );
        return false;
      }
    };
    const queued = modeTaskRef.current.then(run, run);
    modeTaskRef.current = queued;
    return queued;
  }, [clearErrorFrom, reportError, resolveCanTopmost, startLockShortcut, stopLockShortcut]);

  const toggleAlwaysOnTop = useCallback(async (): Promise<boolean> => {
    if (topmostPendingRef.current) return false;
    const next = !alwaysOnTopEnabledRef.current;
    if (!NATIVE_APP) {
      alwaysOnTopEnabledRef.current = next;
      setAlwaysOnTop(next);
      writeCompactAlwaysOnTop(next);
      clearErrorFrom("window");
      return true;
    }

    topmostPendingRef.current = true;
    let applied = false;
    let task: Promise<void> | null = null;
    task = (async () => {
      try {
        const canTopmost = await resolveCanTopmost();
        if (!canTopmost || !compactModeRef.current) return;
        await invoke("set_compact_window_topmost", { enabled: next });
        alwaysOnTopEnabledRef.current = next;
        setAlwaysOnTop(next);
        writeCompactAlwaysOnTop(next);
        clearErrorFrom("window");
        applied = true;
      } catch (reason) {
        reportError(
          reason,
          "errors.window.alwaysOnTop",
          "window",
        );
      } finally {
        topmostPendingRef.current = false;
        if (topmostTaskRef.current === task) topmostTaskRef.current = null;
      }
    })();
    topmostTaskRef.current = task;
    await task;
    return applied;
  }, [clearErrorFrom, reportError, resolveCanTopmost]);

  const toggleLock = useCallback(async (): Promise<boolean> => {
    if (lockPendingRef.current || !compactModeRef.current || !lockListenerRef.current) return false;
    const next = !lockedRef.current;
    lockPendingRef.current = true;
    let applied = false;
    let task: Promise<void> | null = null;
    task = (async () => {
      try {
        if (!compactModeRef.current || !lockListenerRef.current) return;
        await invoke("set_compact_lock", { locked: next });
        clearErrorFrom("compactLock");
        applied = true;
      } catch (reason) {
        if (compactModeRef.current && lockListenerRef.current) {
          reportError(reason, "errors.window.compactLock", "compactLock");
        }
      } finally {
        lockPendingRef.current = false;
        if (lockTaskRef.current === task) lockTaskRef.current = null;
      }
    })();
    lockTaskRef.current = task;
    await task;
    return applied;
  }, [clearErrorFrom, reportError]);

  const enterCompact = useCallback(
    () => setCompactMode(true),
    [setCompactMode],
  );
  const exitCompact = useCallback(
    (onExitCompact?: () => void) => setCompactMode(false, onExitCompact),
    [setCompactMode],
  );

  const startCompactResize = useCallback(async () => {
    if (!NATIVE_APP) return;
    try {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      await getCurrentWindow().startResizeDragging("SouthEast");
    } catch (reason) {
      reportError(reason, "errors.window.compactResize", "window");
    }
  }, [reportError]);

  const closeWindow = useCallback(async () => {
    if (!NATIVE_APP) {
      setCompact(false);
      return;
    }
    try {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      await getCurrentWindow().close();
    } catch (reason) {
      console.warn("Could not close compact window", reason);
    }
  }, []);

  return useMemo(() => ({
    compact,
    locked,
    lockShortcut,
    toggleLock,
    displayMode,
    toggleDisplayMode,
    fontSize,
    setFontSize,
    alwaysOnTop,
    alwaysOnTopAvailable,
    toggleAlwaysOnTop,
    transparentBackground,
    backgroundOpacity,
    setBackgroundOpacity,
    toggleCompactBackground,
    height,
    resizeCompactWindow,
    ensureCaptionHeight,
    enterCompact,
    exitCompact,
    closeWindow,
    startCompactResize,
  }), [
    alwaysOnTop,
    alwaysOnTopAvailable,
    backgroundOpacity,
    closeWindow,
    compact,
    displayMode,
    ensureCaptionHeight,
    enterCompact,
    exitCompact,
    fontSize,
    height,
    locked,
    lockShortcut,
    resizeCompactWindow,
    setFontSize,
    startCompactResize,
    toggleAlwaysOnTop,
    toggleCompactBackground,
    toggleDisplayMode,
    toggleLock,
    transparentBackground,
  ]);
}
