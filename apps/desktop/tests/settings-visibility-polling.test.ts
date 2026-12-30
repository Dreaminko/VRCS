import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { DatabaseStorageStats } from "../src/storage/types.ts";
import type { VrcxRuntimeStatus } from "../src/integrations/types.ts";
import type { Settings } from "../src/settings/types.ts";
import type { CredentialStatus } from "../src/shared/protocol/credentials.ts";

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
}

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function flushMicrotasks(turns = 6): Promise<void> {
  let chain = Promise.resolve();
  for (let i = 0; i < turns; i++) {
    chain = chain.then(() => undefined);
  }
  return chain;
}

interface FakeBrowserEnv {
  hidden: boolean;
  setHidden: (next: boolean) => void;
  advanceTimersBy: (ms: number) => Promise<void>;
  pendingTimerCount: () => number;
  visibilityListenerCount: () => number;
  restore: () => void;
}

function installFakeBrowserEnv(initialHidden = false): FakeBrowserEnv {
  const originalWindow = (globalThis as Record<string, unknown>).window;
  const originalDocument = (globalThis as Record<string, unknown>).document;

  let now = 0;
  let nextTimerId = 1;
  const timers = new Map<number, { due: number; fn: () => void }>();
  const visibilityListeners = new Set<() => void>();
  let hidden = initialHidden;

  const fakeWindow = {
    setTimeout(fn: () => void, delay = 0) {
      const id = nextTimerId++;
      timers.set(id, { due: now + delay, fn });
      return id;
    },
    clearTimeout(id: number) {
      timers.delete(id);
    },
    dispatchEvent() {
      return true;
    },
  };

  const fakeDocument = {
    get hidden() {
      return hidden;
    },
    addEventListener(type: string, listener: () => void) {
      if (type === "visibilitychange") visibilityListeners.add(listener);
    },
    removeEventListener(type: string, listener: () => void) {
      if (type === "visibilitychange") visibilityListeners.delete(listener);
    },
  };

  Object.assign(globalThis, {
    window: fakeWindow,
    document: fakeDocument,
  });

  return {
    get hidden() {
      return hidden;
    },
    setHidden(next: boolean) {
      hidden = next;
      for (const listener of Array.from(visibilityListeners)) {
        listener();
      }
    },
    async advanceTimersBy(ms: number) {
      const target = now + ms;
      while (true) {
        let nextId: number | null = null;
        let nextDue = Infinity;
        for (const [id, entry] of timers.entries()) {
          if (entry.due <= target && entry.due < nextDue) {
            nextDue = entry.due;
            nextId = id;
          }
        }
        if (nextId === null) break;
        const entry = timers.get(nextId)!;
        timers.delete(nextId);
        now = entry.due;
        entry.fn();
        await flushMicrotasks();
      }
      now = target;
    },
    pendingTimerCount() {
      return timers.size;
    },
    visibilityListenerCount() {
      return visibilityListeners.size;
    },
    restore() {
      timers.clear();
      visibilityListeners.clear();
      if (originalWindow === undefined) {
        Reflect.deleteProperty(globalThis, "window");
      } else {
        Object.assign(globalThis, { window: originalWindow });
      }
      if (originalDocument === undefined) {
        Reflect.deleteProperty(globalThis, "document");
      } else {
        Object.assign(globalThis, { document: originalDocument });
      }
    },
  };
}

function createHookRunner() {
  const slots: unknown[] = [];
  const cleanups = new Map<number, (() => void) | void>();
  let index = 0;
  let pendingEffects: Array<{ slot: number; callback: () => (() => void) | void }> = [];

  const hooks = {
    useState(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
      return [
        slots[slot],
        (value: unknown) => {
          slots[slot] = typeof value === "function" ? value(slots[slot]) : value;
        },
      ];
    },
    useRef(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = { current: initial };
      return slots[slot];
    },
    useMemo<T>(callback: () => T, deps?: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps?: unknown[]; value: T } | undefined;
      if (!previous || !deps || !previous.deps || deps.some((dep, i) => !Object.is(dep, previous.deps![i]))) {
        slots[slot] = { deps, value: callback() };
      }
      return (slots[slot] as { value: T }).value;
    },
    useCallback<T>(callback: T, deps: unknown[]) {
      return hooks.useMemo(() => callback, deps);
    },
    useEffect(callback: () => (() => void) | void, deps?: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps?: unknown[] } | undefined;
      const shouldRun =
        !previous || !deps || !previous.deps || deps.some((dep, i) => !Object.is(dep, previous.deps![i]));
      slots[slot] = { deps };
      if (shouldRun) {
        pendingEffects.push({ slot, callback });
      }
    },
  };

  return {
    hooks,
    render<T>(fn: () => T): T {
      index = 0;
      const output = fn();
      const effects = pendingEffects;
      pendingEffects = [];
      for (const { slot, callback } of effects) {
        cleanups.get(slot)?.();
        cleanups.set(slot, callback());
      }
      return output;
    },
    unmount() {
      for (const cleanup of cleanups.values()) {
        cleanup?.();
      }
      cleanups.clear();
    },
  };
}

const sampleStats: DatabaseStorageStats = {
  used_bytes: 128 * 1024,
  allocated_bytes: 512 * 1024,
  reclaimable_bytes: 16 * 1024,
  max_bytes: 256 * 1024 * 1024,
  over_limit: false,
};

const sampleVrcxStatus: VrcxRuntimeStatus = {
  state: "connected",
  app_version: "1.0.0",
  protocol: 1,
  world_name: "Test World",
  member_count: 4,
  last_updated_at: "2026-12-19T00:00:00Z",
  error: null,
};

const sampleTokenStatus: CredentialStatus = {
  configured: true,
  stored_configured: true,
  environment_override: false,
  storage_available: true,
  reason_code: null,
  source: "credential_manager",
};

async function loadStorageSettingsSection(
  t: test.TestContext,
  storageStatsImpl: () => Promise<DatabaseStorageStats>,
) {
  const runner = createHookRunner();
  const key = `storagePollTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      storageApi: {
        storageStats: storageStatsImpl,
        clearSubtitleHistory: async () => sampleStats,
      },
    },
  });
  t.after(() => {
    runner.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/sections/StorageSettingsSection.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "storage-poll-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/storage\/api$|ConfirmDialog$|InlineAlert$/ },
          (args) => ({ path: args.path, namespace: "test" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useMemo, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = 'Fragment'; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k) => k; export const useTranslation = () => ({ t });" };
          }
          if (args.path === "lucide-react") {
            return { contents: "const Icon = () => null; export { Icon as ChevronDown, Icon as ChevronUp, Icon as Database, Icon as HardDrive, Icon as RefreshCw, Icon as Trash2 };" };
          }
          if (args.path.endsWith("/storage/api")) {
            return { contents: `export const storageApi = globalThis.${key}.storageApi;` };
          }
          return { contents: "export const ConfirmDialog = () => null; export const InlineAlert = () => null;" };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/sections/StorageSettingsSection.tsx");

  return { StorageSettingsSection: mod.StorageSettingsSection, runner };
}

async function loadVrcxSettingsCard(
  t: test.TestContext,
  runtimeStatusImpl: () => Promise<VrcxRuntimeStatus>,
) {
  const runner = createHookRunner();
  const key = `vrcxPollTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      integrationsApi: {
        vrcxTokenStatus: async () => sampleTokenStatus,
        vrcxRuntimeStatus: runtimeStatusImpl,
        saveVrcxToken: async () => sampleTokenStatus,
        deleteVrcxToken: async () => sampleTokenStatus,
        testVrcx: async () => sampleVrcxStatus,
      },
    },
  });
  t.after(() => {
    runner.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/system/VrcxIntegrationSettingsCard.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "vrcx-poll-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core)$|\/integrations\/api$|SettingsControls$|SettingsDisclosure$|ConfirmDialog$|Popconfirm$|InlineAlert$/ },
          (args) => ({ path: args.path, namespace: "test" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useMemo, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = 'Fragment'; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k) => k; export const useTranslation = () => ({ t });" };
          }
          if (args.path === "lucide-react") {
            return { contents: "const Icon = () => null; export { Icon as ChevronDown, Icon as ExternalLink, Icon as KeyRound, Icon as RadioTower, Icon as RefreshCw, Icon as Save, Icon as Trash2 };" };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: "export const invoke = async () => undefined; export const isTauri = () => false;" };
          }
          if (args.path.endsWith("/integrations/api")) {
            return { contents: `export const integrationsApi = globalThis.${key}.integrationsApi;` };
          }
          return { contents: "export const PreferenceToggle = () => null; export const SettingsDisclosure = () => null; export const ConfirmDialog = () => null; export const Popconfirm = () => null; export const InlineAlert = () => null;" };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/system/VrcxIntegrationSettingsCard.tsx");

  return { VrcxIntegrationSettingsCard: mod.VrcxIntegrationSettingsCard, runner };
}

test("StorageSettingsSection pauses polling while hidden, refreshes once on visible, and prevents overlapping in-flight requests", async (t) => {
  const env = installFakeBrowserEnv(false);
  t.after(() => env.restore());

  let pollCalls = 0;
  let pending: Deferred<DatabaseStorageStats> | null = null;
  const { StorageSettingsSection, runner } = await loadStorageSettingsSection(t, () => {
    pollCalls += 1;
    if (pending) return pending.promise;
    return Promise.resolve(sampleStats);
  });

  const draft = {
    storage: { subtitle_history_max_bytes: 256 * 1024 * 1024 },
  } as Settings;

  runner.render(() =>
    StorageSettingsSection({
      locale: "en-US",
      draft,
      applySettings: () => {},
    }),
  );
  await flushMicrotasks();
  assert.equal(pollCalls, 1, "initial visible mount should fetch stats once");
  assert.equal(env.pendingTimerCount(), 1, "5s poll timer should be scheduled while visible");

  // Hide document -> timer cleared and zero polls fire over 60 seconds.
  env.setHidden(true);
  assert.equal(env.pendingTimerCount(), 0, "hiding document must cancel pending timer");
  await env.advanceTimersBy(60_000);
  assert.equal(pollCalls, 1, "zero storageStats requests should fire while hidden");

  // Rapid visibilitychange toggles while request is in flight must not overlap.
  pending = createDeferred<DatabaseStorageStats>();
  env.setHidden(false);
  assert.equal(pollCalls, 2, "becoming visible should trigger immediate refresh");
  env.setHidden(true);
  env.setHidden(false);
  env.setHidden(true);
  env.setHidden(false);
  assert.equal(pollCalls, 2, "rapid visibilitychange events must not issue overlapping requests");

  const resolved = pending;
  pending = null;
  resolved.resolve(sampleStats);
  await flushMicrotasks();
  assert.equal(env.pendingTimerCount(), 1, "normal 5s timer should resume after visible refresh completes");

  await env.advanceTimersBy(5_000);
  assert.equal(pollCalls, 3, "resumed 5s timer should poll once after 5s while visible");

  runner.unmount();
  assert.equal(env.pendingTimerCount(), 0);
  assert.equal(env.visibilityListenerCount(), 0);
});

test("StorageSettingsSection does not poll when mounted while already hidden", async (t) => {
  const env = installFakeBrowserEnv(true);
  t.after(() => env.restore());

  let pollCalls = 0;
  const { StorageSettingsSection, runner } = await loadStorageSettingsSection(t, async () => {
    pollCalls += 1;
    return sampleStats;
  });

  const draft = {
    storage: { subtitle_history_max_bytes: 256 * 1024 * 1024 },
  } as Settings;

  runner.render(() =>
    StorageSettingsSection({
      locale: "en-US",
      draft,
      applySettings: () => {},
    }),
  );
  await flushMicrotasks();
  await env.advanceTimersBy(30_000);
  assert.equal(pollCalls, 0, "mounted-while-hidden StorageSettingsSection must not poll");

  env.setHidden(false);
  await flushMicrotasks();
  assert.equal(pollCalls, 1, "transitioning to visible must fetch stats immediately");

  runner.unmount();
  assert.equal(env.pendingTimerCount(), 0);
  assert.equal(env.visibilityListenerCount(), 0);
});

test("VrcxIntegrationSettingsCard pauses 3s polling while hidden, refreshes on visible, and prevents overlapping requests", async (t) => {
  const env = installFakeBrowserEnv(false);
  t.after(() => env.restore());

  let runtimeCalls = 0;
  let pending: Deferred<VrcxRuntimeStatus> | null = null;
  const { VrcxIntegrationSettingsCard, runner } = await loadVrcxSettingsCard(t, () => {
    runtimeCalls += 1;
    if (pending) return pending.promise;
    return Promise.resolve(sampleVrcxStatus);
  });

  const config: Settings["vrcx"] = {
    enabled: true,
    port: 9002,
    include_in_llm_context: true,
    include_in_asr_context: false,
  };

  runner.render(() =>
    VrcxIntegrationSettingsCard({
      config,
      saveState: "idle",
      onChange: () => {},
    }),
  );
  await flushMicrotasks();
  assert.equal(runtimeCalls, 1, "initial mount should fetch runtime status once");
  assert.equal(env.pendingTimerCount(), 1, "3s timer should be scheduled when enabled and visible");

  // Hide document -> timer cleared and zero background polls fire over 60 seconds.
  env.setHidden(true);
  assert.equal(env.pendingTimerCount(), 0, "hiding document must cancel pending 3s timer");
  await env.advanceTimersBy(60_000);
  assert.equal(runtimeCalls, 1, "zero VRCX runtime polls should fire while hidden");

  // Becoming visible triggers one immediate refresh; rapid toggles do not overlap.
  pending = createDeferred<VrcxRuntimeStatus>();
  env.setHidden(false);
  assert.equal(runtimeCalls, 2, "becoming visible should trigger immediate VRCX status refresh");
  env.setHidden(true);
  env.setHidden(false);
  env.setHidden(true);
  env.setHidden(false);
  assert.equal(runtimeCalls, 2, "rapid visibilitychange events must not issue overlapping VRCX requests");

  const resolved = pending;
  pending = null;
  resolved.resolve(sampleVrcxStatus);
  await flushMicrotasks();
  assert.equal(env.pendingTimerCount(), 1, "3s timer should resume when visible");

  await env.advanceTimersBy(3_000);
  assert.equal(runtimeCalls, 3, "resumed 3s timer should poll once after 3s while visible");

  runner.unmount();
  assert.equal(env.pendingTimerCount(), 0);
  assert.equal(env.visibilityListenerCount(), 0);
});
