import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import {
  SETTINGS_TARGETS,
  matchSettingsTargets,
} from "../src/search/settings-index.ts";
import {
  API_SETTINGS_TARGETS,
  GLOSSARY_SETTINGS_TARGETS,
  LEARNING_SETTINGS_TARGETS,
} from "../src/search/settings-catalog/api-learning.ts";
import { CATEGORY_SETTINGS_TARGETS } from "../src/search/settings-catalog/categories.ts";
import {
  AUDIO_SETTINGS_TARGETS,
  RECOGNITION_SETTINGS_TARGETS,
  TRANSLATION_SETTINGS_TARGETS,
  VISION_OCR_SETTINGS_TARGETS,
  VR_OVERLAY_SETTINGS_TARGETS,
} from "../src/search/settings-catalog/media-vision.ts";
import {
  CONNECTIONS_SETTINGS_TARGETS,
  SYSTEM_SETTINGS_TARGETS,
} from "../src/search/settings-catalog/system-connections.ts";
import {
  isAsyncDomainBusy,
  isAsyncDomainPending,
  isEmptyAsyncDomainLoading,
  type UseAsyncSearchDomainOptions,
  type UseAsyncSearchDomainResult,
} from "../src/search/useAsyncSearchDomain.ts";
import { DEFAULT_FEATURE_SETTINGS } from "../src/settings/feature-availability.ts";

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
};

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createManualTimers() {
  let nextId = 1;
  const scheduled = new Map<number, { callback: () => void; ms: number }>();
  const originalSetTimeout = globalThis.setTimeout;
  const originalClearTimeout = globalThis.clearTimeout;

  globalThis.setTimeout = ((callback: (...args: unknown[]) => void, ms?: number) => {
    const id = nextId++;
    scheduled.set(id, { callback: () => callback(), ms: ms ?? 0 });
    return id as unknown as ReturnType<typeof globalThis.setTimeout>;
  }) as typeof globalThis.setTimeout;

  globalThis.clearTimeout = ((handle?: ReturnType<typeof globalThis.setTimeout>) => {
    if (handle !== undefined) {
      scheduled.delete(handle as unknown as number);
    }
  }) as typeof globalThis.clearTimeout;

  return {
    pendingCount: () => scheduled.size,
    flushAll() {
      const entries = [...scheduled.entries()];
      scheduled.clear();
      for (const [, entry] of entries) {
        entry.callback();
      }
    },
    restore() {
      globalThis.setTimeout = originalSetTimeout;
      globalThis.clearTimeout = originalClearTimeout;
    },
  };
}

async function flushMicrotasks(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

function depsChanged(prev: unknown[] | undefined, next: unknown[] | undefined): boolean {
  if (!prev || !next || prev.length !== next.length) return true;
  for (let i = 0; i < prev.length; i += 1) {
    if (!Object.is(prev[i], next[i])) return true;
  }
  return false;
}

async function createAsyncDomainHarness<TItem, TResult = TItem[]>() {
  const key = `__asyncDomainTest_${Math.random().toString(36).slice(2)}`;
  const states: unknown[] = [];
  const refs: Array<{ current: unknown }> = [];
  const callbacks: Array<{ fn: unknown; deps?: unknown[] }> = [];
  const effects: Array<{ fn: () => void | (() => void); deps?: unknown[]; cleanup?: () => void; pending: boolean }> = [];
  let stateCursor = 0;
  let refCursor = 0;
  let callbackCursor = 0;
  let effectCursor = 0;
  let lastOptions: UseAsyncSearchDomainOptions<TItem, TResult> | null = null;
  let lastResult!: UseAsyncSearchDomainResult<TItem>;
  let rerenderScheduled = false;

  const hooks = {
    useState<T>(initial: T | (() => T)) {
      const index = stateCursor++;
      if (!(index in states)) {
        states[index] = typeof initial === "function" ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((current: T) => T)) => {
        const prev = states[index] as T;
        const resolved = typeof next === "function" ? (next as (current: T) => T)(prev) : next;
        if (!Object.is(prev, resolved)) {
          states[index] = resolved;
          if (!rerenderScheduled && lastOptions) {
            rerenderScheduled = true;
            render(lastOptions);
          }
        }
      };
      return [states[index] as T, setState] as const;
    },
    useRef<T>(initial: T) {
      const index = refCursor++;
      if (!(index in refs)) refs[index] = { current: initial };
      return refs[index] as { current: T };
    },
    useCallback<T>(fn: T, deps?: unknown[]) {
      const index = callbackCursor++;
      const prev = callbacks[index];
      if (!prev || depsChanged(prev.deps, deps)) {
        callbacks[index] = { fn, deps };
      }
      return callbacks[index].fn as T;
    },
    useEffect(fn: () => void | (() => void), deps?: unknown[]) {
      const index = effectCursor++;
      const prev = effects[index];
      if (!prev) {
        effects[index] = { fn, deps, pending: true };
      } else if (depsChanged(prev.deps, deps)) {
        prev.fn = fn;
        prev.deps = deps;
        prev.pending = true;
      }
    },
  };

  Object.assign(globalThis, { [key]: { hooks } });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/search/useAsyncSearchDomain.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "async-search-domain-react-stub",
      setup(builder) {
        builder.onResolve({ filter: /^react$/ }, (args) => ({ path: args.path, namespace: "test-react" }));
        builder.onLoad({ filter: /.*/, namespace: "test-react" }, () => ({
          contents: `export const { useState, useRef, useCallback, useEffect } = globalThis.${key}.hooks;`,
        }));
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0]!.text).toString("base64")}`
  ) as typeof import("../src/search/useAsyncSearchDomain.ts");

  const runPendingEffects = () => {
    for (const effect of effects) {
      if (!effect.pending) continue;
      effect.pending = false;
      effect.cleanup?.();
      effect.cleanup = effect.fn() || undefined;
    }
  };

  const render = (options: UseAsyncSearchDomainOptions<TItem, TResult>) => {
    lastOptions = options;
    rerenderScheduled = true;
    try {
      stateCursor = 0;
      refCursor = 0;
      callbackCursor = 0;
      effectCursor = 0;
      lastResult = mod.useAsyncSearchDomain(options);
    } finally {
      rerenderScheduled = false;
    }
    runPendingEffects();
    return lastResult;
  };

  const unmount = () => {
    for (const effect of effects) {
      effect.cleanup?.();
      effect.cleanup = undefined;
    }
    delete (globalThis as Record<string, unknown>)[key];
  };

  return {
    render,
    current: () => lastResult,
    unmount,
  };
}

test("useAsyncSearchDomain debounces, preserves stale items while refreshing, and settles cleanly", async () => {
  const emptyItems: string[] = [];
  const manual = createManualTimers();
  const requests: Array<{ scope: string; signal: AbortSignal; deferred: Deferred<string[]> }> = [];
  const harness = await createAsyncDomainHarness<string>();

  try {
    const syncScope = (scopeKey: string | null, enabled = scopeKey !== null, active = true) => {
      harness.render({
        enabled,
        active,
        scopeKey,
        emptyItems,
        delayMs: 200,
        fetcher: (signal) => {
          const deferred = createDeferred<string[]>();
          requests.push({ scope: scopeKey ?? "", signal, deferred });
          return deferred.promise;
        },
      });
    };

    // Rapid typing coalesces debounce timers so only the latest scope fetches.
    syncScope("a");
    assert.equal(manual.pendingCount(), 1);
    assert.equal(harness.current().loading, false);
    assert.equal(harness.current().pending, true);

    syncScope("ab");
    assert.equal(manual.pendingCount(), 1);
    assert.equal(requests.length, 0);

    manual.flushAll();
    assert.equal(requests.length, 1);
    assert.equal(requests[0]?.scope, "ab");
    assert.equal(harness.current().loading, true);

    requests[0]!.deferred.resolve(["hit-1", "hit-2"]);
    await flushMicrotasks();

    assert.deepEqual(harness.current().items, ["hit-1", "hit-2"]);
    assert.equal(harness.current().loading, false);
    assert.equal(harness.current().failed, false);
    assert.equal(harness.current().settledKey, "ab");
    assert.equal(harness.current().pending, false);

    // Switching to another query keeps old items mounted (stale-while-revalidate).
    syncScope("abc");
    assert.deepEqual(harness.current().items, ["hit-1", "hit-2"]);
    assert.equal(harness.current().loading, false);
    assert.equal(harness.current().pending, true);

    // Disabling resets items back to stable emptyItems reference.
    syncScope(null, false, true);
    assert.equal(harness.current().items, emptyItems);
    assert.equal(harness.current().settledKey, null);
    assert.equal(harness.current().loading, false);
    assert.equal(harness.current().failed, false);
  } finally {
    harness.unmount();
    manual.restore();
  }
});

test("useAsyncSearchDomain aborts and ignores stale responses and rejections", async () => {
  const manual = createManualTimers();
  const requests: Array<{ scope: string; signal: AbortSignal; deferred: Deferred<string[]> }> = [];
  const harness = await createAsyncDomainHarness<string>();

  try {
    const syncScope = (scopeKey: string) => {
      harness.render({
        enabled: true,
        active: true,
        scopeKey,
        emptyItems: [],
        fetcher: (signal) => {
          const deferred = createDeferred<string[]>();
          requests.push({ scope: scopeKey, signal, deferred });
          return deferred.promise;
        },
      });
    };

    syncScope("first");
    manual.flushAll();
    assert.equal(requests.length, 1);

    // Supersede with a second request before the first resolves.
    syncScope("second");
    assert.equal(requests[0]!.signal.aborted, true);
    manual.flushAll();
    assert.equal(requests.length, 2);

    // Resolve the second request first.
    requests[1]!.deferred.resolve(["fresh"]);
    await flushMicrotasks();
    assert.deepEqual(harness.current().items, ["fresh"]);
    assert.equal(harness.current().settledKey, "second");

    // Late resolution of the aborted first request must not clobber state.
    requests[0]!.deferred.resolve(["stale"]);
    await flushMicrotasks();
    assert.deepEqual(harness.current().items, ["fresh"]);
    assert.equal(harness.current().settledKey, "second");
    assert.equal(harness.current().failed, false);

    // Start a third request, cancel it, then reject it — failure must be ignored.
    syncScope("third");
    manual.flushAll();
    assert.equal(requests.length, 3);
    harness.current().cancel();
    assert.equal(requests[2]!.signal.aborted, true);
    requests[2]!.deferred.reject(new Error("network down"));
    await flushMicrotasks();
    assert.equal(harness.current().failed, false);
    assert.deepEqual(harness.current().items, ["fresh"]);
  } finally {
    harness.unmount();
    manual.restore();
  }
});

test("useAsyncSearchDomain skips fetch while inactive, deduplicates settled scopes, and retries immediately", async () => {
  const manual = createManualTimers();
  let fetchCount = 0;
  let shouldFail = true;
  const harness = await createAsyncDomainHarness<string>();

  try {
    const makeParams = (active: boolean): UseAsyncSearchDomainOptions<string> => ({
      enabled: true,
      active,
      scopeKey: "sakura",
      emptyItems: [],
      fetcher: async () => {
        fetchCount += 1;
        if (shouldFail) throw new Error("boom");
        return ["sakura-hit"];
      },
    });

    // Inactive tab does not schedule a fetch.
    harness.render(makeParams(false));
    assert.equal(manual.pendingCount(), 0);
    assert.equal(fetchCount, 0);

    // Activating tab schedules debounced fetch, which fails and marks settledKey.
    harness.render(makeParams(true));
    assert.equal(manual.pendingCount(), 1);
    manual.flushAll();
    await flushMicrotasks();

    assert.equal(fetchCount, 1);
    assert.equal(harness.current().failed, true);
    assert.equal(harness.current().loading, false);
    assert.equal(harness.current().settledKey, "sakura");

    // Retry runs immediately (no debounce) and clears failure on success.
    shouldFail = false;
    harness.current().retry();
    assert.equal(manual.pendingCount(), 0);
    await flushMicrotasks();

    assert.equal(fetchCount, 2);
    assert.equal(harness.current().failed, false);
    assert.deepEqual(harness.current().items, ["sakura-hit"]);

    // Switching tab away and back does not re-fetch an already settled scope.
    harness.render(makeParams(false));
    harness.render(makeParams(true));
    assert.equal(manual.pendingCount(), 0);
    assert.equal(fetchCount, 2);
  } finally {
    harness.unmount();
    manual.restore();
  }
});

test("beginExternalRequest aborts and invalidates pagination when domain scope changes", async () => {
  const manual = createManualTimers();
  const harness = await createAsyncDomainHarness<string>();

  try {
    harness.render({
      enabled: true,
      active: true,
      scopeKey: "initial-query",
      emptyItems: [],
      fetcher: async () => [],
    });

    const req = harness.current().beginExternalRequest();
    assert.equal(req.signal.aborted, false);
    assert.equal(req.isCurrent(), true);

    harness.render({
      enabled: true,
      active: true,
      scopeKey: "new-query",
      emptyItems: [],
      fetcher: async () => [],
    });

    assert.equal(req.signal.aborted, true);
    assert.equal(req.isCurrent(), false);
  } finally {
    harness.unmount();
    manual.restore();
  }
});

test("useAsyncSearchDomain clears stale items on failure, invokes onError, and clears failed state on scope change", async () => {
  const emptyItems: string[] = [];
  const manual = createManualTimers();
  const requests: Array<{ scope: string; signal: AbortSignal; deferred: Deferred<string[]> }> = [];
  let errorCount = 0;
  let beforeFetchCount = 0;
  let scopeChangeCount = 0;
  const harness = await createAsyncDomainHarness<string>();

  try {
    const syncScope = (scopeKey: string, active = true) => {
      harness.render({
        enabled: true,
        active,
        scopeKey,
        emptyItems,
        delayMs: 200,
        fetcher: (signal) => {
          const deferred = createDeferred<string[]>();
          requests.push({ scope: scopeKey, signal, deferred });
          return deferred.promise;
        },
        onError: () => {
          errorCount += 1;
        },
        onBeforeFetch: () => {
          beforeFetchCount += 1;
        },
        onScopeChange: () => {
          scopeChangeCount += 1;
        },
      });
    };

    // Initial query succeeds and populates items.
    syncScope("first");
    manual.flushAll();
    requests[0]!.deferred.resolve(["first-hit"]);
    await flushMicrotasks();

    assert.deepEqual(harness.current().items, ["first-hit"]);
    assert.equal(harness.current().failed, false);
    assert.equal(errorCount, 0);

    // Changing scope while active keeps stale-while-revalidate items during debounce.
    syncScope("second");
    assert.deepEqual(harness.current().items, ["first-hit"]);
    assert.equal(harness.current().pending, true);
    assert.equal(harness.current().failed, false);

    // Failing the fetch clears stale items back to emptyItems and invokes onError.
    manual.flushAll();
    requests[1]!.deferred.reject(new Error("search failed"));
    await flushMicrotasks();

    assert.equal(harness.current().items, emptyItems);
    assert.equal(harness.current().failed, true);
    assert.equal(harness.current().loading, false);
    assert.equal(harness.current().settledKey, "second");
    assert.equal(errorCount, 1);

    // Retry transitions cleanly from failed to loading/pending without stale items.
    const beforeFetchPrior = beforeFetchCount;
    harness.current().retry();
    assert.equal(beforeFetchCount, beforeFetchPrior + 1);
    assert.equal(harness.current().failed, false);
    assert.equal(harness.current().loading, true);
    assert.equal(harness.current().pending, true);
    assert.equal(harness.current().settledKey, null);
    assert.equal(harness.current().items, emptyItems);

    // Fail the retry as well so failed is true again.
    requests[2]!.deferred.reject(new Error("still failing"));
    await flushMicrotasks();
    assert.equal(harness.current().failed, true);
    assert.equal(errorCount, 2);

    // Changing scope clears failed immediately even before the debounce timer fires.
    const scopeChangesPrior = scopeChangeCount;
    syncScope("third");
    assert.equal(scopeChangeCount, scopeChangesPrior + 1);
    assert.equal(harness.current().failed, false);
    assert.equal(harness.current().pending, true);
    assert.equal(harness.current().items, emptyItems);

    // Cancelling an in-flight request before rejection must not invoke onError.
    manual.flushAll();
    harness.current().cancel();
    requests[3]!.deferred.reject(new Error("aborted"));
    await flushMicrotasks();
    assert.equal(errorCount, 2);
    assert.equal(harness.current().failed, false);
  } finally {
    harness.unmount();
    manual.restore();
  }
});

test("useAsyncSearchDomain clears stale items and settledKey on inactive scope changes and mid-debounce tab switches", async () => {
  const emptyItems: string[] = [];
  const manual = createManualTimers();
  const requests: Array<{ scope: string; signal: AbortSignal; deferred: Deferred<string[]> }> = [];
  const harness = await createAsyncDomainHarness<string>();

  try {
    const syncScope = (scopeKey: string, active: boolean) => {
      harness.render({
        enabled: true,
        active,
        scopeKey,
        emptyItems,
        delayMs: 200,
        fetcher: (signal) => {
          const deferred = createDeferred<string[]>();
          requests.push({ scope: scopeKey, signal, deferred });
          return deferred.promise;
        },
      });
    };

    // Settle initial query on active tab.
    syncScope("alpha", true);
    manual.flushAll();
    requests[0]!.deferred.resolve(["alpha-hit"]);
    await flushMicrotasks();
    assert.deepEqual(harness.current().items, ["alpha-hit"]);
    assert.equal(harness.current().settledKey, "alpha");

    // Switching away with the same scope keeps settled items intact.
    syncScope("alpha", false);
    assert.deepEqual(harness.current().items, ["alpha-hit"]);
    assert.equal(harness.current().settledKey, "alpha");

    // Changing scope while inactive clears stale items and settledKey immediately.
    syncScope("beta", false);
    assert.equal(harness.current().items, emptyItems);
    assert.equal(harness.current().settledKey, null);
    assert.equal(manual.pendingCount(), 0);

    // Returning to the tab starts in empty-loading (pending) state and fetches the new scope.
    syncScope("beta", true);
    assert.equal(harness.current().items, emptyItems);
    assert.equal(harness.current().pending, true);
    assert.equal(manual.pendingCount(), 1);
    manual.flushAll();
    requests[1]!.deferred.resolve(["beta-hit"]);
    await flushMicrotasks();
    assert.deepEqual(harness.current().items, ["beta-hit"]);
    assert.equal(harness.current().settledKey, "beta");

    // Change scope while active (stale-while-revalidate during debounce), then switch away mid-debounce.
    syncScope("gamma", true);
    assert.deepEqual(harness.current().items, ["beta-hit"]);
    assert.equal(harness.current().pending, true);
    assert.equal(manual.pendingCount(), 1);

    syncScope("gamma", false);
    assert.equal(harness.current().items, emptyItems);
    assert.equal(harness.current().settledKey, null);
    assert.equal(manual.pendingCount(), 0);

    // Returning to the tab shows empty-loading state instead of prior-query items.
    syncScope("gamma", true);
    assert.equal(harness.current().items, emptyItems);
    assert.equal(harness.current().pending, true);
    assert.equal(
      isEmptyAsyncDomainLoading(true, harness.current().items.length, harness.current()),
      true,
    );
  } finally {
    harness.unmount();
    manual.restore();
  }
});

test("shared async domain loading helpers compute busy and empty-loading flags consistently", () => {
  assert.equal(isAsyncDomainBusy({ pending: false, loading: false }), false);
  assert.equal(isAsyncDomainBusy({ pending: true, loading: false }), true);
  assert.equal(isAsyncDomainBusy({ pending: false, loading: true }), true);

  assert.equal(isEmptyAsyncDomainLoading(true, 0, { pending: true, loading: false }), true);
  assert.equal(isEmptyAsyncDomainLoading(true, 0, { pending: false, loading: true }), true);
  assert.equal(isEmptyAsyncDomainLoading(true, 2, { pending: false, loading: true }), false);
  assert.equal(isEmptyAsyncDomainLoading(false, 0, { pending: true, loading: true }), false);
  assert.equal(isAsyncDomainPending(true, true, "a", null), true);
  assert.equal(isAsyncDomainPending(true, true, "a", "a"), false);
});

test("grouped settings catalog aggregates all 93 targets across 11 categories with unique IDs", () => {
  const expectedCombined = [
    ...CATEGORY_SETTINGS_TARGETS,
    ...VISION_OCR_SETTINGS_TARGETS,
    ...API_SETTINGS_TARGETS,
    ...SYSTEM_SETTINGS_TARGETS,
    ...AUDIO_SETTINGS_TARGETS,
    ...RECOGNITION_SETTINGS_TARGETS,
    ...TRANSLATION_SETTINGS_TARGETS,
    ...VR_OVERLAY_SETTINGS_TARGETS,
    ...GLOSSARY_SETTINGS_TARGETS,
    ...LEARNING_SETTINGS_TARGETS,
    ...CONNECTIONS_SETTINGS_TARGETS,
  ];

  assert.equal(SETTINGS_TARGETS.length, 93);
  assert.deepEqual(SETTINGS_TARGETS, expectedCombined);

  const uniqueIds = new Set(SETTINGS_TARGETS.map((target) => target.id));
  assert.equal(uniqueIds.size, 93);

  const categories = new Set(SETTINGS_TARGETS.map((target) => target.category));
  assert.equal(categories.size, 11);
  assert.equal(CATEGORY_SETTINGS_TARGETS.length, 11);

  // Empty query returns only the 11 non-detail top-level category targets.
  const topLevel = matchSettingsTargets("", DEFAULT_FEATURE_SETTINGS, (key) => key);
  assert.deepEqual(
    topLevel.map((target) => target.id),
    CATEGORY_SETTINGS_TARGETS.map((target) => target.id),
  );
});
