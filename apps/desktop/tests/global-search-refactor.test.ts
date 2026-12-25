import assert from "node:assert/strict";
import test from "node:test";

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
  createAsyncSearchDomainController,
  isAsyncDomainBusy,
  isAsyncDomainPending,
  isEmptyAsyncDomainLoading,
  type AsyncSearchDomainTimers,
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

  const timers: AsyncSearchDomainTimers = {
    setTimeout(callback, ms) {
      const id = nextId++;
      scheduled.set(id, { callback, ms });
      return id as unknown as ReturnType<typeof globalThis.setTimeout>;
    },
    clearTimeout(handle) {
      scheduled.delete(handle as unknown as number);
    },
  };

  return {
    timers,
    pendingCount: () => scheduled.size,
    flushAll() {
      const entries = [...scheduled.entries()];
      scheduled.clear();
      for (const [, entry] of entries) {
        entry.callback();
      }
    },
  };
}

async function flushMicrotasks(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

test("useAsyncSearchDomain controller debounces, preserves stale items while refreshing, and settles cleanly", async () => {
  const emptyItems: string[] = [];
  const manual = createManualTimers();
  const requests: Array<{ scope: string; signal: AbortSignal; deferred: Deferred<string[]> }> = [];

  const controller = createAsyncSearchDomainController<string>({
    emptyItems,
    timers: manual.timers,
  });

  const syncScope = (scopeKey: string | null, enabled = scopeKey !== null, active = true) => {
    controller.sync({
      enabled,
      active,
      scopeKey,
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
  assert.equal(controller.getState().loading, false);
  assert.equal(isAsyncDomainPending(true, true, "a", controller.getState().settledKey), true);

  syncScope("ab");
  assert.equal(manual.pendingCount(), 1);
  assert.equal(requests.length, 0);

  manual.flushAll();
  assert.equal(requests.length, 1);
  assert.equal(requests[0]?.scope, "ab");
  assert.equal(controller.getState().loading, true);

  requests[0]!.deferred.resolve(["hit-1", "hit-2"]);
  await flushMicrotasks();

  assert.deepEqual(controller.getState().items, ["hit-1", "hit-2"]);
  assert.equal(controller.getState().loading, false);
  assert.equal(controller.getState().failed, false);
  assert.equal(controller.getState().settledKey, "ab");
  assert.equal(controller.getFetchKey(), "ab");
  assert.equal(isAsyncDomainPending(true, true, "ab", controller.getState().settledKey), false);

  // Switching to another query keeps old items mounted (stale-while-revalidate).
  syncScope("abc");
  assert.deepEqual(controller.getState().items, ["hit-1", "hit-2"]);
  assert.equal(controller.getState().loading, false);
  assert.equal(isAsyncDomainPending(true, true, "abc", controller.getState().settledKey), true);

  // Disabling resets items back to stable emptyItems reference.
  syncScope(null, false, true);
  assert.equal(controller.getState().items, emptyItems);
  assert.equal(controller.getState().settledKey, null);
  assert.equal(controller.getState().loading, false);
  assert.equal(controller.getState().failed, false);
});

test("useAsyncSearchDomain controller aborts and ignores stale responses and rejections", async () => {
  const manual = createManualTimers();
  const requests: Array<{ scope: string; signal: AbortSignal; deferred: Deferred<string[]> }> = [];

  const controller = createAsyncSearchDomainController<string>({
    emptyItems: [],
    timers: manual.timers,
  });

  const syncScope = (scopeKey: string) => {
    controller.sync({
      enabled: true,
      active: true,
      scopeKey,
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
  assert.deepEqual(controller.getState().items, ["fresh"]);
  assert.equal(controller.getState().settledKey, "second");

  // Late resolution of the aborted first request must not clobber state.
  requests[0]!.deferred.resolve(["stale"]);
  await flushMicrotasks();
  assert.deepEqual(controller.getState().items, ["fresh"]);
  assert.equal(controller.getState().settledKey, "second");
  assert.equal(controller.getState().failed, false);

  // Start a third request, cancel it, then reject it — failure must be ignored.
  syncScope("third");
  manual.flushAll();
  assert.equal(requests.length, 3);
  controller.cancel();
  assert.equal(requests[2]!.signal.aborted, true);
  requests[2]!.deferred.reject(new Error("network down"));
  await flushMicrotasks();
  assert.equal(controller.getState().failed, false);
  assert.deepEqual(controller.getState().items, ["fresh"]);
});

test("useAsyncSearchDomain controller skips fetch while inactive, deduplicates settled scopes, and retries immediately", async () => {
  const manual = createManualTimers();
  let fetchCount = 0;
  let shouldFail = true;

  const controller = createAsyncSearchDomainController<string>({
    emptyItems: [],
    timers: manual.timers,
  });

  const makeParams = (active: boolean) => ({
    enabled: true,
    active,
    scopeKey: "sakura",
    fetcher: async () => {
      fetchCount += 1;
      if (shouldFail) throw new Error("boom");
      return ["sakura-hit"];
    },
  });

  // Inactive tab does not schedule a fetch.
  controller.sync(makeParams(false));
  assert.equal(manual.pendingCount(), 0);
  assert.equal(fetchCount, 0);

  // Activating tab schedules debounced fetch, which fails and marks settledKey.
  controller.sync(makeParams(true));
  assert.equal(manual.pendingCount(), 1);
  manual.flushAll();
  await flushMicrotasks();

  assert.equal(fetchCount, 1);
  assert.equal(controller.getState().failed, true);
  assert.equal(controller.getState().loading, false);
  assert.equal(controller.getState().settledKey, "sakura");
  assert.equal(controller.getFetchKey(), null);

  // Retry runs immediately (no debounce) and clears failure on success.
  shouldFail = false;
  controller.retry(makeParams(true));
  assert.equal(manual.pendingCount(), 0);
  await flushMicrotasks();

  assert.equal(fetchCount, 2);
  assert.equal(controller.getState().failed, false);
  assert.deepEqual(controller.getState().items, ["sakura-hit"]);
  assert.equal(controller.getFetchKey(), "sakura");

  // Switching tab away and back does not re-fetch an already settled scope.
  controller.sync(makeParams(false));
  controller.sync(makeParams(true));
  assert.equal(manual.pendingCount(), 0);
  assert.equal(fetchCount, 2);
});

test("beginExternalRequest aborts and invalidates pagination when domain scope changes", () => {
  const manual = createManualTimers();
  const controller = createAsyncSearchDomainController<string>({
    emptyItems: [],
    timers: manual.timers,
  });

  const req = controller.beginExternalRequest();
  assert.equal(req.signal.aborted, false);
  assert.equal(req.isCurrent(), true);

  controller.sync({
    enabled: true,
    active: true,
    scopeKey: "new-query",
    fetcher: async () => [],
  });

  assert.equal(req.signal.aborted, true);
  assert.equal(req.isCurrent(), false);
});

test("shared async domain loading helpers compute busy and empty-loading flags consistently", () => {
  assert.equal(isAsyncDomainBusy({ pending: false, loading: false }), false);
  assert.equal(isAsyncDomainBusy({ pending: true, loading: false }), true);
  assert.equal(isAsyncDomainBusy({ pending: false, loading: true }), true);

  assert.equal(isEmptyAsyncDomainLoading(true, 0, { pending: true, loading: false }), true);
  assert.equal(isEmptyAsyncDomainLoading(true, 0, { pending: false, loading: true }), true);
  assert.equal(isEmptyAsyncDomainLoading(true, 2, { pending: false, loading: true }), false);
  assert.equal(isEmptyAsyncDomainLoading(false, 0, { pending: true, loading: true }), false);
});

test("grouped settings catalog aggregates all 90 targets across 11 categories with unique IDs", () => {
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

  assert.equal(SETTINGS_TARGETS.length, 90);
  assert.deepEqual(SETTINGS_TARGETS, expectedCombined);

  const uniqueIds = new Set(SETTINGS_TARGETS.map((target) => target.id));
  assert.equal(uniqueIds.size, 90);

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
