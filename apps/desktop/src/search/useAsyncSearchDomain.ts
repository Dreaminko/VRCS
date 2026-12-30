import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";

export const DEFAULT_SEARCH_DELAY_MS = 200;

export type AsyncDomainLoadingSlice = {
  pending: boolean;
  loading: boolean;
};

export function isAsyncDomainBusy(domain: AsyncDomainLoadingSlice): boolean {
  return domain.pending || domain.loading;
}

export function isEmptyAsyncDomainLoading(
  visible: boolean,
  visibleCount: number,
  domain: AsyncDomainLoadingSlice,
): boolean {
  return visible && visibleCount === 0 && isAsyncDomainBusy(domain);
}

export function isAsyncDomainPending(
  enabled: boolean,
  active: boolean,
  scopeKey: string | null,
  settledKey: string | null,
): boolean {
  return enabled && active && settledKey !== scopeKey;
}

export type ExternalDomainRequest = {
  signal: AbortSignal;
  isCurrent: () => boolean;
  release: () => void;
};

export type UseAsyncSearchDomainOptions<TItem, TResult = TItem[]> = {
  enabled: boolean;
  active: boolean;
  scopeKey: string | null;
  emptyItems: TItem[];
  delayMs?: number;
  fetcher: (signal: AbortSignal) => Promise<TResult>;
  selectItems?: (result: TResult) => TItem[];
  onSuccess?: (result: TResult) => void;
  onError?: () => void;
  onReset?: () => void;
  onScopeChange?: () => void;
  onBeforeFetch?: () => void;
};

export type UseAsyncSearchDomainResult<TItem> = {
  items: TItem[];
  settledKey: string | null;
  loading: boolean;
  failed: boolean;
  pending: boolean;
  setItems: Dispatch<SetStateAction<TItem[]>>;
  retry: () => void;
  cancel: () => void;
  beginExternalRequest: () => ExternalDomainRequest;
};

type AsyncSearchDomainState<TItem> = {
  items: TItem[];
  settledKey: string | null;
  loading: boolean;
  failed: boolean;
};

export function useAsyncSearchDomain<TItem, TResult = TItem[]>({
  enabled,
  active,
  scopeKey,
  emptyItems,
  delayMs = DEFAULT_SEARCH_DELAY_MS,
  fetcher,
  selectItems,
  onSuccess,
  onError,
  onReset,
  onScopeChange,
  onBeforeFetch,
}: UseAsyncSearchDomainOptions<TItem, TResult>): UseAsyncSearchDomainResult<TItem> {
  const [state, setState] = useState<AsyncSearchDomainState<TItem>>(() => ({
    items: emptyItems,
    settledKey: null,
    loading: false,
    failed: false,
  }));

  const fetchKeyRef = useRef<string | null>(null);
  const versionRef = useRef(0);
  const abortControllerRef = useRef<AbortController | null>(null);
  const timerRef = useRef<ReturnType<typeof globalThis.setTimeout> | null>(null);

  const latestRef = useRef({
    enabled,
    active,
    scopeKey,
    emptyItems,
    delayMs,
    fetcher,
    selectItems,
    onSuccess,
    onError,
    onReset,
    onScopeChange,
    onBeforeFetch,
  });
  latestRef.current = {
    enabled,
    active,
    scopeKey,
    emptyItems,
    delayMs,
    fetcher,
    selectItems,
    onSuccess,
    onError,
    onReset,
    onScopeChange,
    onBeforeFetch,
  };

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      globalThis.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const abortActive = useCallback(() => {
    abortControllerRef.current?.abort();
    abortControllerRef.current = null;
  }, []);

  const cancel = useCallback(() => {
    clearTimer();
    abortActive();
    versionRef.current += 1;
  }, [abortActive, clearTimer]);

  const runFetch = useCallback((targetScopeKey: string) => {
    clearTimer();
    abortActive();
    const requestController = new AbortController();
    abortControllerRef.current = requestController;
    const requestVersion = ++versionRef.current;

    const current = latestRef.current;
    current.onBeforeFetch?.();
    setState((prev) => (prev.loading && !prev.failed ? prev : { ...prev, loading: true, failed: false }));

    const select = current.selectItems ?? ((result: TResult) => result as unknown as TItem[]);

    void current.fetcher(requestController.signal)
      .then((result) => {
        if (requestController.signal.aborted || requestVersion !== versionRef.current) return;
        fetchKeyRef.current = targetScopeKey;
        latestRef.current.onSuccess?.(result);
        const nextItems = select(result);
        setState((prev) => (prev.items === nextItems ? prev : { ...prev, items: nextItems }));
      })
      .catch(() => {
        if (requestController.signal.aborted || requestVersion !== versionRef.current) return;
        latestRef.current.onError?.();
        setState((prev) => {
          const nextItems = latestRef.current.emptyItems;
          if (prev.failed && prev.items === nextItems) return prev;
          return { ...prev, items: nextItems, failed: true };
        });
      })
      .finally(() => {
        if (requestVersion === versionRef.current) {
          if (abortControllerRef.current === requestController) {
            abortControllerRef.current = null;
          }
          setState((prev) => (
            prev.settledKey === targetScopeKey && !prev.loading
              ? prev
              : { ...prev, settledKey: targetScopeKey, loading: false }
          ));
        }
      });
  }, [abortActive, clearTimer]);

  useEffect(() => {
    cancel();

    if (!enabled || scopeKey === null) {
      fetchKeyRef.current = null;
      latestRef.current.onReset?.();
      setState((prev) => {
        const nextItems = prev.items.length ? latestRef.current.emptyItems : prev.items;
        if (
          prev.items === nextItems
          && prev.settledKey === null
          && !prev.loading
          && !prev.failed
        ) {
          return prev;
        }
        return {
          items: nextItems,
          settledKey: null,
          loading: false,
          failed: false,
        };
      });
      return () => {
        cancel();
      };
    }

    const scopeChanged = fetchKeyRef.current !== scopeKey;
    if (scopeChanged) {
      fetchKeyRef.current = null;
      latestRef.current.onScopeChange?.();
    }

    const clearInactiveStaleState = !active && scopeChanged;
    setState((prev) => {
      const nextItems = clearInactiveStaleState && prev.items.length
        ? latestRef.current.emptyItems
        : prev.items;
      const nextSettledKey = clearInactiveStaleState ? null : prev.settledKey;
      const nextFailed = scopeChanged ? false : prev.failed;
      if (
        prev.items === nextItems
        && prev.settledKey === nextSettledKey
        && !prev.loading
        && prev.failed === nextFailed
      ) {
        return prev;
      }
      return {
        items: nextItems,
        settledKey: nextSettledKey,
        loading: false,
        failed: nextFailed,
      };
    });

    const shouldFetch = active && fetchKeyRef.current !== scopeKey;
    if (shouldFetch) {
      const scheduledVersion = versionRef.current;
      timerRef.current = globalThis.setTimeout(() => {
        timerRef.current = null;
        if (scheduledVersion !== versionRef.current) return;
        runFetch(scopeKey);
      }, delayMs);
    }

    return () => {
      cancel();
    };
  }, [active, cancel, delayMs, enabled, runFetch, scopeKey]);

  const retry = useCallback(() => {
    const current = latestRef.current;
    if (!current.enabled || current.scopeKey === null) return;
    fetchKeyRef.current = null;
    setState((prev) => (prev.settledKey === null ? prev : { ...prev, settledKey: null }));
    runFetch(current.scopeKey);
  }, [runFetch]);

  const beginExternalRequest = useCallback((): ExternalDomainRequest => {
    clearTimer();
    abortActive();
    const requestController = new AbortController();
    abortControllerRef.current = requestController;
    const requestVersion = ++versionRef.current;

    return {
      signal: requestController.signal,
      isCurrent: () => !requestController.signal.aborted && requestVersion === versionRef.current,
      release: () => {
        if (abortControllerRef.current === requestController) {
          abortControllerRef.current = null;
        }
      },
    };
  }, [abortActive, clearTimer]);

  const setItems = useCallback<Dispatch<SetStateAction<TItem[]>>>((updater) => {
    setState((prev) => {
      const nextItems = typeof updater === "function"
        ? (updater as (current: TItem[]) => TItem[])(prev.items)
        : updater;
      return prev.items === nextItems ? prev : { ...prev, items: nextItems };
    });
  }, []);

  const pending = isAsyncDomainPending(enabled, active, scopeKey, state.settledKey);

  return {
    items: state.items,
    settledKey: state.settledKey,
    loading: state.loading,
    failed: state.failed,
    pending,
    setItems,
    retry,
    cancel,
    beginExternalRequest,
  };
}
