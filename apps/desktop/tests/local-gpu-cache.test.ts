import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { GpuInventory } from "../src/settings/local-gpu.ts";

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
}

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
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
    useCallback<T>(callback: T) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = callback;
      return slots[slot] as T;
    },
    useEffect(callback: () => (() => void) | void, deps?: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps?: unknown[] } | undefined;
      const shouldRun =
        !previous || !deps || !previous.deps || deps.some((dep, i) => !Object.is(dep, previous.deps![i]));
      slots[slot] = { deps };
      if (shouldRun) pendingEffects.push({ slot, callback });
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
      for (const cleanup of cleanups.values()) cleanup?.();
      cleanups.clear();
    },
  };
}

function flushMicrotasks(turns = 6): Promise<void> {
  let chain = Promise.resolve();
  for (let i = 0; i < turns; i++) chain = chain.then(() => undefined);
  return chain;
}

test("local-gpu distinguishes unprobed vs probed 0-GPU, syncs runtime readiness across remounts, and guards concurrent races", async (t) => {
  const key = `__vrcsLocalGpuTest_${Date.now()}_${Math.random().toString(36).slice(2)}`;
  const requests: string[] = [];
  const metalGpu: GpuInventory = {
    vulkan: [{
      id: "MTL0",
      backend: "metal",
      index: 0,
      name: "Apple M4",
      kind: "integrated",
      vram_total_mib: 12124,
      vram_free_mib: 12123,
      raw_label: "MTL0: Apple M4 (12124 MiB, 12123 MiB free)",
    }],
    directml: [],
    vulkan_probed: true,
  };
  let responder: (path: string) => Promise<GpuInventory> = async () => ({
    vulkan: [],
    directml: [],
    vulkan_probed: false,
  });

  const runnerA = createHookRunner();
  const runnerB = createHookRunner();
  let activeHooks = runnerA.hooks;

  (globalThis as Record<string, unknown>)[key] = {
    hooks: {
      useState: (initial: unknown) => activeHooks.useState(initial),
      useCallback: <T>(cb: T) => activeHooks.useCallback(cb),
      useEffect: (cb: () => (() => void) | void, deps?: unknown[]) => activeHooks.useEffect(cb, deps),
    },
    request: (path: string) => {
      requests.push(path);
      return responder(path);
    },
  };
  t.after(() => {
    runnerA.unmount();
    runnerB.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/local-gpu.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "local-gpu-test-mocks",
      setup(builder) {
        builder.onResolve({ filter: /^react$|\/core-client\/transport$/ }, (args) => ({
          path: args.path,
          namespace: "mock",
        }));
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          return { contents: `export const request = (...a) => globalThis.${key}.request(...a);` };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/local-gpu.ts");

  // 1. Before runtime is installed (vulkan_probed: false), provisional empty result is not locked in.
  activeHooks = runnerA.hooks;
  runnerA.render(() => mod.useLocalGpuInventory());
  activeHooks = runnerB.hooks;
  runnerB.render(() => mod.useLocalGpuInventory());
  await flushMicrotasks();
  assert.deepEqual(requests, ["/api/local-models/gpus"]);

  // 2. Even if notifyLocalRuntimeAvailable(true) is first called after remount (without seeing false first),
  // it detects the unprobed cache and refreshes all subscribers.
  responder = async () => metalGpu;
  mod.notifyLocalRuntimeAvailable(true);
  await flushMicrotasks();
  assert.deepEqual(requests, ["/api/local-models/gpus", "/api/local-models/gpus?refresh=true"]);

  activeHooks = runnerA.hooks;
  const stateA = runnerA.render(() => mod.useLocalGpuInventory());
  activeHooks = runnerB.hooks;
  const stateB = runnerB.render(() => mod.useLocalGpuInventory());
  assert.equal(stateA.inventory.vulkan[0]?.id, "MTL0");
  assert.equal(stateB.inventory.vulkan[0]?.id, "MTL0");
  assert.equal(stateA.loading, false);
  assert.equal(stateB.loading, false);

  // Calling notifyLocalRuntimeAvailable(true) again when already probed does not spam requests.
  mod.notifyLocalRuntimeAvailable(true);
  await flushMicrotasks();
  assert.equal(requests.length, 2);

  // 3. CPU-only / DirectML-only machine (vulkan: [], vulkan_probed: true) hits cache cleanly without re-fetching.
  mod.resetLocalGpuInventory();
  requests.length = 0;
  responder = async () => ({ vulkan: [], directml: [], vulkan_probed: true });
  await mod.loadLocalGpuInventory(false);
  await mod.loadLocalGpuInventory(false);
  assert.deepEqual(requests, ["/api/local-models/gpus"]);
  activeHooks = runnerA.hooks;
  assert.equal(runnerA.render(() => mod.useLocalGpuInventory()).loading, false);

  // 4. Superseded request race: older slow refresh=false must not overwrite newer refresh=true or flip loading early.
  mod.resetLocalGpuInventory();
  requests.length = 0;
  const slowInitial = createDeferred<GpuInventory>();
  const fastRefresh = createDeferred<GpuInventory>();
  responder = (path) => (path.includes("refresh=true") ? fastRefresh.promise : slowInitial.promise);

  const p1 = mod.loadLocalGpuInventory(false);
  const p2 = mod.loadLocalGpuInventory(true);
  slowInitial.resolve({ vulkan: [], directml: [], vulkan_probed: false });
  await flushMicrotasks();

  // While p2 is still in flight, loading remains true and stale empty response is ignored.
  activeHooks = runnerA.hooks;
  assert.equal(runnerA.render(() => mod.useLocalGpuInventory()).loading, true);

  fastRefresh.resolve(metalGpu);
  const [r1, r2] = await Promise.all([p1, p2]);
  assert.equal(r1.vulkan[0]?.id, "MTL0");
  assert.equal(r2.vulkan[0]?.id, "MTL0");
  activeHooks = runnerA.hooks;
  const settled = runnerA.render(() => mod.useLocalGpuInventory());
  assert.equal(settled.loading, false);
  assert.equal(settled.inventory.vulkan[0]?.id, "MTL0");
});
