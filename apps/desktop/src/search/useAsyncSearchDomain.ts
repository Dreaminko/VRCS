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

export type AsyncSearchDomainSnapshot<TItem> = {
  items: TItem[];
  settledKey: string | null;
  loading: boolean;
  failed: boolean;
};

export type ExternalDomainRequest = {
  signal: AbortSignal;
  isCurrent: () => boolean;
  release: () => void;
};

export type AsyncSearchDomainSyncParams<TItem, TResult = TItem[]> = {
  enabled: boolean;
  active: boolean;
  scopeKey: string | null;
  delayMs?: number;
  fetcher: (signal: AbortSignal) => Promise<TResult>;
  selectItems?: (result: TResult) => TItem[];
  onSuccess?: (result: TResult) => void;
  onReset?: () => void;
  onScopeChange?: () => void;
  onBeforeFetch?: () => void;
};

export type AsyncSearchDomainTimers = {
  setTimeout: (callback: () => void, ms: number) => ReturnType<typeof globalThis.setTimeout>;
  clearTimeout: (handle: ReturnType<typeof globalThis.setTimeout>) => void;
};

const DEFAULT_TIMERS: AsyncSearchDomainTimers = {
  setTimeout: (callback, ms) => globalThis.setTimeout(callback, ms),
  clearTimeout: (handle) => globalThis.clearTimeout(handle),
};

export type AsyncSearchDomainController<TItem, TResult = TItem[]> = {
  getState: () => AsyncSearchDomainSnapshot<TItem>;
  getFetchKey: () => string | null;
  sync: (params: AsyncSearchDomainSyncParams<TItem, TResult>) => void;
  retry: (params: AsyncSearchDomainSyncParams<TItem, TResult>) => void;
  cancel: () => void;
  beginExternalRequest: () => ExternalDomainRequest;
  setItems: (updater: TItem[] | ((current: TItem[]) => TItem[])) => void;
};

export function createAsyncSearchDomainController<TItem, TResult = TItem[]>({
  emptyItems,
  onChange,
  timers = DEFAULT_TIMERS,
}: {
  emptyItems: TItem[];
  onChange?: (state: AsyncSearchDomainSnapshot<TItem>) => void;
  timers?: AsyncSearchDomainTimers;
}): AsyncSearchDomainController<TItem, TResult> {
  let state: AsyncSearchDomainSnapshot<TItem> = {
    items: emptyItems,
    settledKey: null,
    loading: false,
    failed: false,
  };
  let fetchKey: string | null = null;
  let version = 0;
  let controller: AbortController | null = null;
  let timer: ReturnType<typeof globalThis.setTimeout> | null = null;

  const emit = (next: AsyncSearchDomainSnapshot<TItem>) => {
    if (
      next.items === state.items
      && next.settledKey === state.settledKey
      && next.loading === state.loading
      && next.failed === state.failed
    ) {
      return;
    }
    state = next;
    onChange?.(state);
  };

  const patch = (partial: Partial<AsyncSearchDomainSnapshot<TItem>>) => {
    emit({ ...state, ...partial });
  };

  const clearTimer = () => {
    if (timer !== null) {
      timers.clearTimeout(timer);
      timer = null;
    }
  };

  const abortController = () => {
    controller?.abort();
    controller = null;
  };

  const cancel = () => {
    clearTimer();
    abortController();
    version += 1;
  };

  const runFetch = (params: AsyncSearchDomainSyncParams<TItem, TResult>, scopeKey: string) => {
    clearTimer();
    abortController();
    const requestController = new AbortController();
    controller = requestController;
    const requestVersion = ++version;

    params.onBeforeFetch?.();
    patch({ loading: true, failed: false });

    const selectItems = params.selectItems ?? ((result: TResult) => result as unknown as TItem[]);

    void params.fetcher(requestController.signal)
      .then((result) => {
        if (requestController.signal.aborted || requestVersion !== version) return;
        fetchKey = scopeKey;
        params.onSuccess?.(result);
        patch({ items: selectItems(result) });
      })
      .catch(() => {
        if (requestController.signal.aborted || requestVersion !== version) return;
        patch({ failed: true });
      })
      .finally(() => {
        if (requestVersion === version) {
          if (controller === requestController) {
            controller = null;
          }
          patch({ settledKey: scopeKey, loading: false });
        }
      });
  };

  const sync = (params: AsyncSearchDomainSyncParams<TItem, TResult>) => {
    cancel();

    if (!params.enabled || params.scopeKey === null) {
      fetchKey = null;
      params.onReset?.();
      emit({
        items: state.items.length ? emptyItems : state.items,
        settledKey: null,
        loading: false,
        failed: false,
      });
      return;
    }

    const scopeKey = params.scopeKey;
    if (fetchKey !== scopeKey) {
      fetchKey = null;
      params.onScopeChange?.();
    }

    patch({ loading: false });

    const shouldFetch = params.active && fetchKey !== scopeKey;
    if (!shouldFetch) return;

    const scheduledVersion = version;
    const delayMs = params.delayMs ?? DEFAULT_SEARCH_DELAY_MS;
    timer = timers.setTimeout(() => {
      timer = null;
      if (scheduledVersion !== version) return;
      runFetch(params, scopeKey);
    }, delayMs);
  };

  const retry = (params: AsyncSearchDomainSyncParams<TItem, TResult>) => {
    if (!params.enabled || params.scopeKey === null) return;
    fetchKey = null;
    patch({ settledKey: null });
    runFetch(params, params.scopeKey);
  };

  const beginExternalRequest = (): ExternalDomainRequest => {
    clearTimer();
    abortController();
    const requestController = new AbortController();
    controller = requestController;
    const requestVersion = ++version;

    return {
      signal: requestController.signal,
      isCurrent: () => !requestController.signal.aborted && requestVersion === version,
      release: () => {
        if (controller === requestController) {
          controller = null;
        }
      },
    };
  };

  const setItems = (updater: TItem[] | ((current: TItem[]) => TItem[])) => {
    const nextItems = typeof updater === "function"
      ? (updater as (current: TItem[]) => TItem[])(state.items)
      : updater;
    patch({ items: nextItems });
  };

  return {
    getState: () => state,
    getFetchKey: () => fetchKey,
    sync,
    retry,
    cancel,
    beginExternalRequest,
    setItems,
  };
}

export type UseAsyncSearchDomainOptions<TItem, TResult = TItem[]> = {
  enabled: boolean;
  active: boolean;
  scopeKey: string | null;
  emptyItems: TItem[];
  delayMs?: number;
  fetcher: (signal: AbortSignal) => Promise<TResult>;
  selectItems?: (result: TResult) => TItem[];
  onSuccess?: (result: TResult) => void;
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

export function useAsyncSearchDomain<TItem, TResult = TItem[]>({
  enabled,
  active,
  scopeKey,
  emptyItems,
  delayMs = DEFAULT_SEARCH_DELAY_MS,
  fetcher,
  selectItems,
  onSuccess,
  onReset,
  onScopeChange,
  onBeforeFetch,
}: UseAsyncSearchDomainOptions<TItem, TResult>): UseAsyncSearchDomainResult<TItem> {
  const [snapshot, setSnapshot] = useState<AsyncSearchDomainSnapshot<TItem>>(() => ({
    items: emptyItems,
    settledKey: null,
    loading: false,
    failed: false,
  }));

  const controllerRef = useRef<AsyncSearchDomainController<TItem, TResult> | null>(null);
  if (controllerRef.current === null) {
    controllerRef.current = createAsyncSearchDomainController<TItem, TResult>({
      emptyItems,
      onChange: setSnapshot,
    });
  }

  const latestRef = useRef({
    enabled,
    active,
    scopeKey,
    delayMs,
    fetcher,
    selectItems,
    onSuccess,
    onReset,
    onScopeChange,
    onBeforeFetch,
  });
  latestRef.current = {
    enabled,
    active,
    scopeKey,
    delayMs,
    fetcher,
    selectItems,
    onSuccess,
    onReset,
    onScopeChange,
    onBeforeFetch,
  };

  useEffect(() => {
    const domainController = controllerRef.current!;
    const current = latestRef.current;
    domainController.sync({
      enabled,
      active,
      scopeKey,
      delayMs,
      fetcher: current.fetcher,
      selectItems: current.selectItems,
      onSuccess: current.onSuccess,
      onReset: current.onReset,
      onScopeChange: current.onScopeChange,
      onBeforeFetch: current.onBeforeFetch,
    });
    return () => {
      domainController.cancel();
    };
  }, [active, delayMs, enabled, scopeKey]);

  const retry = useCallback(() => {
    const current = latestRef.current;
    controllerRef.current!.retry({
      enabled: current.enabled,
      active: current.active,
      scopeKey: current.scopeKey,
      delayMs: current.delayMs,
      fetcher: current.fetcher,
      selectItems: current.selectItems,
      onSuccess: current.onSuccess,
      onReset: current.onReset,
      onScopeChange: current.onScopeChange,
      onBeforeFetch: current.onBeforeFetch,
    });
  }, []);

  const cancel = useCallback(() => {
    controllerRef.current!.cancel();
  }, []);

  const beginExternalRequest = useCallback(
    () => controllerRef.current!.beginExternalRequest(),
    [],
  );

  const setItems = useCallback<Dispatch<SetStateAction<TItem[]>>>((updater) => {
    controllerRef.current!.setItems(updater);
  }, []);

  const pending = isAsyncDomainPending(enabled, active, scopeKey, snapshot.settledKey);

  return {
    items: snapshot.items,
    settledKey: snapshot.settledKey,
    loading: snapshot.loading,
    failed: snapshot.failed,
    pending,
    setItems,
    retry,
    cancel,
    beginExternalRequest,
  };
}
