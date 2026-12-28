import * as React from "react";

export type StoreListener = () => void;
export type EqualityFn<T> = (previous: T, next: T) => boolean;

export interface SubscribableStore<T> {
  getSnapshot: () => T;
  subscribe: (listener: StoreListener) => () => void;
  getServerSnapshot?: () => T;
}

export interface ExternalStore<T> extends SubscribableStore<T> {
  get: () => T;
  publish: (next: T) => boolean;
  update: (updater: (current: T) => T) => T;
  reset: () => boolean;
}

export interface CreateExternalStoreOptions<T> {
  isEqual?: EqualityFn<T>;
  normalize?: (next: T) => T;
  onSubscribersChange?: (count: number) => void;
}

export interface KeyedListenerRegistry<Key> {
  subscribe: (key: Key, listener: StoreListener) => () => void;
  notify: (key: Key) => void;
  notifyAll: () => void;
}

const noopSubscribe = (): (() => void) => () => undefined;

function resolveInitialState<T>(initialState: T | (() => T)): T {
  return typeof initialState === "function" ? (initialState as () => T)() : initialState;
}

export function createExternalStore<T>(
  initialState: T | (() => T),
  options?: CreateExternalStoreOptions<T>,
): ExternalStore<T> {
  const isEqual = options?.isEqual ?? Object.is;
  const normalize = options?.normalize;
  const onSubscribersChange = options?.onSubscribersChange;
  const listeners = new Set<StoreListener>();

  const normalizeValue = (value: T): T => (normalize ? normalize(value) : value);
  let current = normalizeValue(resolveInitialState(initialState));

  const get = (): T => current;

  const publish = (next: T): boolean => {
    const normalized = normalizeValue(next);
    if (isEqual(current, normalized)) return false;
    current = normalized;
    for (const listener of listeners) listener();
    return true;
  };

  const update = (updater: (value: T) => T): T => {
    publish(updater(current));
    return current;
  };

  const subscribe = (listener: StoreListener): (() => void) => {
    const had = listeners.has(listener);
    listeners.add(listener);
    if (!had) onSubscribersChange?.(listeners.size);
    return () => {
      if (listeners.delete(listener)) {
        onSubscribersChange?.(listeners.size);
      }
    };
  };

  const reset = (): boolean => publish(resolveInitialState(initialState));

  return {
    get,
    getSnapshot: get,
    publish,
    update,
    subscribe,
    reset,
  };
}

export function createKeyedListenerRegistry<Key>(): KeyedListenerRegistry<Key> {
  const listenersByKey = new Map<Key, Set<StoreListener>>();

  return {
    subscribe(key: Key, listener: StoreListener): () => void {
      let listeners = listenersByKey.get(key);
      if (!listeners) {
        listeners = new Set<StoreListener>();
        listenersByKey.set(key, listeners);
      }
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) listenersByKey.delete(key);
      };
    },
    notify(key: Key): void {
      const listeners = listenersByKey.get(key);
      if (!listeners) return;
      for (const listener of listeners) listener();
    },
    notifyAll(): void {
      for (const listeners of listenersByKey.values()) {
        for (const listener of listeners) listener();
      }
    },
  };
}

export function shallowEqual<T>(previous: T, next: T): boolean {
  if (Object.is(previous, next)) return true;
  if (
    typeof previous !== "object"
    || previous === null
    || typeof next !== "object"
    || next === null
  ) {
    return false;
  }

  if (Array.isArray(previous) || Array.isArray(next)) {
    if (!Array.isArray(previous) || !Array.isArray(next)) return false;
    if (previous.length !== next.length) return false;
    for (let index = 0; index < previous.length; index += 1) {
      if (!Object.is(previous[index], next[index])) return false;
    }
    return true;
  }

  const prevRecord = previous as Record<string, unknown>;
  const nextRecord = next as Record<string, unknown>;
  const prevKeys = Object.keys(prevRecord);
  const nextKeys = Object.keys(nextRecord);
  if (prevKeys.length !== nextKeys.length) return false;
  for (const key of prevKeys) {
    if (!Object.prototype.hasOwnProperty.call(nextRecord, key)) return false;
    if (!Object.is(prevRecord[key], nextRecord[key])) return false;
  }
  return true;
}

export interface UseStoreValueOptions<T> {
  enabled?: boolean;
  disabledValue?: () => T;
}

export function useStoreValue<T>(
  store: SubscribableStore<T>,
  options?: UseStoreValueOptions<T>,
): T {
  const enabled = options?.enabled ?? true;
  const disabledValueRef = React.useRef(options?.disabledValue);
  disabledValueRef.current = options?.disabledValue;

  const getSnapshot = React.useCallback(() => {
    if (!enabled && disabledValueRef.current) {
      return disabledValueRef.current();
    }
    return store.getSnapshot();
  }, [enabled, store]);

  const getServerSnapshot = React.useCallback(() => {
    if (!enabled && disabledValueRef.current) {
      return disabledValueRef.current();
    }
    return store.getServerSnapshot ? store.getServerSnapshot() : store.getSnapshot();
  }, [enabled, store]);

  return React.useSyncExternalStore(
    enabled ? store.subscribe : noopSubscribe,
    getSnapshot,
    getServerSnapshot,
  );
}

export interface UseStoreSelectorOptions<State, Selected> {
  isEqual?: EqualityFn<Selected>;
  enabled?: boolean;
  disabledState?: () => State;
}

export function useStoreSelector<State, Selected>(
  store: SubscribableStore<State>,
  selector: (state: State) => Selected,
  options?: UseStoreSelectorOptions<State, Selected>,
): Selected {
  const enabled = options?.enabled ?? true;
  const isEqual = options?.isEqual ?? Object.is;
  const selectorRef = React.useRef(selector);
  const isEqualRef = React.useRef(isEqual);
  const disabledStateRef = React.useRef(options?.disabledState);
  selectorRef.current = selector;
  isEqualRef.current = isEqual;
  disabledStateRef.current = options?.disabledState;

  const cacheRef = React.useRef<{
    hasValue: boolean;
    state: State;
    selector: (state: State) => Selected;
    value: Selected;
  }>({
    hasValue: false,
    state: undefined as State,
    selector,
    value: undefined as Selected,
  });

  const getSnapshot = React.useCallback(() => {
    const state = !enabled && disabledStateRef.current
      ? disabledStateRef.current()
      : store.getSnapshot();
    const currentSelector = selectorRef.current;
    const cached = cacheRef.current;
    if (cached.hasValue && Object.is(cached.state, state) && cached.selector === currentSelector) {
      return cached.value;
    }
    const next = currentSelector(state);
    if (cached.hasValue && isEqualRef.current(cached.value, next)) {
      cached.state = state;
      cached.selector = currentSelector;
      return cached.value;
    }
    cacheRef.current = {
      hasValue: true,
      state,
      selector: currentSelector,
      value: next,
    };
    return next;
  }, [enabled, store]);

  return React.useSyncExternalStore(
    enabled ? store.subscribe : noopSubscribe,
    getSnapshot,
    getSnapshot,
  );
}
