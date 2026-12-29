import { LoaderCircle, RotateCcw, Undo2, X } from "lucide-react";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FocusEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { useAnimatedPresence } from "../hooks/use-animated-presence";

export const UNDO_TOAST_DURATION_MS = 6000;
const TOAST_EXIT_MS = 160;

export interface UndoToastOptions {
  message: string;
  undoLabel?: string;
  durationMs?: number;
  onUndo: () => void | Promise<void>;
}

interface ActiveUndoToast extends UndoToastOptions {
  id: number;
  durationMs: number;
}

export interface UndoToastContextValue {
  showUndoToast: (options: UndoToastOptions) => void;
  dismissUndoToast: () => void;
}

const NOOP_CONTEXT: UndoToastContextValue = {
  showUndoToast: () => {},
  dismissUndoToast: () => {},
};

const UndoToastContext = createContext<UndoToastContextValue>(NOOP_CONTEXT);

export function useUndoToast(): UndoToastContextValue {
  return useContext(UndoToastContext);
}

export function UndoToastProvider({ children }: { children: ReactNode }) {
  const [toast, setToast] = useState<ActiveUndoToast | null>(null);
  const nextIdRef = useRef(0);

  const dismissUndoToast = useCallback(() => {
    setToast(null);
  }, []);

  const showUndoToast = useCallback((options: UndoToastOptions) => {
    nextIdRef.current += 1;
    setToast({
      ...options,
      id: nextIdRef.current,
      durationMs: options.durationMs ?? UNDO_TOAST_DURATION_MS,
    });
  }, []);

  const contextValue = useMemo<UndoToastContextValue>(() => ({
    showUndoToast,
    dismissUndoToast,
  }), [showUndoToast, dismissUndoToast]);

  return (
    <UndoToastContext value={contextValue}>
      {children}
      <UndoToast toast={toast} onDismiss={dismissUndoToast} />
    </UndoToastContext>
  );
}

function UndoToast({
  toast,
  onDismiss,
}: {
  toast: ActiveUndoToast | null;
  onDismiss: () => void;
}) {
  const { t } = useTranslation();
  const presence = useAnimatedPresence(toast, TOAST_EXIT_MS);
  const [paused, setPaused] = useState(false);
  const [undoing, setUndoing] = useState(false);
  const [undoError, setUndoError] = useState<string | null>(null);
  const hoveredRef = useRef(false);
  const focusedRef = useRef(false);
  const remainingMsRef = useRef(UNDO_TOAST_DURATION_MS);
  const startedAtRef = useRef<number | null>(null);
  const timerRef = useRef<number | null>(null);
  const undoingRef = useRef(false);
  const activeToastIdRef = useRef<number | null>(null);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const syncPaused = useCallback(() => {
    setPaused(hoveredRef.current || focusedRef.current);
  }, []);

  // Reset countdown whenever a new toast appears or is dismissed.
  useEffect(() => {
    clearTimer();
    activeToastIdRef.current = toast?.id ?? null;
    undoingRef.current = false;
    setUndoing(false);
    setUndoError(null);
    if (!toast) {
      startedAtRef.current = null;
      hoveredRef.current = false;
      focusedRef.current = false;
      setPaused(false);
      return;
    }
    remainingMsRef.current = toast.durationMs;
    startedAtRef.current = null;
  }, [clearTimer, toast]);

  const timerPaused = paused || undoing || undoError !== null;

  // Run or pause the auto-dismiss timer based on hover/focus, pending undo, or error state.
  useEffect(() => {
    clearTimer();
    if (!toast) return;
    if (timerPaused) {
      if (startedAtRef.current !== null) {
        const elapsed = Date.now() - startedAtRef.current;
        remainingMsRef.current = Math.max(0, remainingMsRef.current - elapsed);
        startedAtRef.current = null;
      }
      return;
    }
    const remaining = remainingMsRef.current;
    if (remaining <= 0) {
      onDismiss();
      return;
    }
    startedAtRef.current = Date.now();
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      startedAtRef.current = null;
      onDismiss();
    }, remaining);
    return clearTimer;
  }, [clearTimer, onDismiss, timerPaused, toast]);

  const handleMouseEnter = () => {
    hoveredRef.current = true;
    syncPaused();
  };

  const handleMouseLeave = () => {
    hoveredRef.current = false;
    syncPaused();
  };

  const handleFocus = () => {
    focusedRef.current = true;
    syncPaused();
  };

  const handleBlur = (event: FocusEvent<HTMLDivElement>) => {
    if (event.currentTarget.contains(event.relatedTarget as Node | null)) return;
    focusedRef.current = false;
    syncPaused();
  };

  const handleUndo = () => {
    if (!toast || undoingRef.current) return;
    const toastId = toast.id;
    const callback = toast.onUndo;
    undoingRef.current = true;
    clearTimer();
    setUndoError(null);

    const handleFailure = (reason: unknown) => {
      if (activeToastIdRef.current !== toastId) return;
      const message = reason instanceof Error ? reason.message : String(reason ?? "");
      setUndoError(message.trim() || t("automation.toast.undoFailed"));
      undoingRef.current = false;
      setUndoing(false);
    };

    try {
      const result = callback();
      if (result && typeof (result as PromiseLike<void>).then === "function") {
        setUndoing(true);
        void Promise.resolve(result).then(
          () => {
            if (activeToastIdRef.current !== toastId) return;
            undoingRef.current = false;
            setUndoing(false);
            onDismiss();
          },
          handleFailure,
        );
        return;
      }
      undoingRef.current = false;
      if (activeToastIdRef.current === toastId) {
        onDismiss();
      }
    } catch (reason) {
      handleFailure(reason);
    }
  };

  const renderedToast = toast ?? presence.value;

  if (typeof document === "undefined") return null;

  return createPortal(
    <div
      className="undo-toast-viewport"
      role="status"
      aria-live="polite"
      aria-atomic="true"
    >
      {presence.mounted && renderedToast && (
        <div
          key={renderedToast.id}
          className={[
            "undo-toast",
            presence.closing ? "closing" : "",
            undoError ? "is-error" : "",
          ].filter(Boolean).join(" ")}
          data-paused={timerPaused || undefined}
          onMouseEnter={handleMouseEnter}
          onMouseLeave={handleMouseLeave}
          onFocus={handleFocus}
          onBlur={handleBlur}
        >
          <div className="undo-toast-content">
            <span className="undo-toast-message">{renderedToast.message}</span>
            {undoError && (
              <span className="undo-toast-error" role="alert">
                {undoError}
              </span>
            )}
          </div>
          <div className="undo-toast-actions">
            <button
              type="button"
              className="undo-toast-action"
              disabled={presence.closing || undoing}
              aria-busy={undoing || undefined}
              onClick={handleUndo}
            >
              {undoing ? (
                <LoaderCircle size={14} className="spinning" aria-hidden="true" />
              ) : undoError ? (
                <RotateCcw size={14} aria-hidden="true" />
              ) : (
                <Undo2 size={14} aria-hidden="true" />
              )}
              {undoError ? t("common.retry") : (renderedToast.undoLabel ?? t("common.undo"))}
            </button>
            <button
              type="button"
              className="undo-toast-dismiss"
              aria-label={t("common.close")}
              disabled={presence.closing}
              onClick={onDismiss}
            >
              <X size={14} aria-hidden="true" />
            </button>
          </div>
        </div>
      )}
    </div>,
    document.body,
  );
}
