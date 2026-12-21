import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import i18next from "i18next";
import en from "../src/i18n/locales/en-US.json" with { type: "json" };
import type { QwenRuntimeStatus } from "../src/providers/types.ts";
import { texturePoint } from "../src/vr-preview/coordinates.ts";
import { previewQueue } from "../src/vr-preview/queue.ts";

interface ElementNode {
  type: unknown;
  props?: Record<string, unknown>;
}

function findNode(node: unknown, predicate: (el: ElementNode) => boolean): ElementNode | null {
  if (!node || typeof node !== "object") return null;
  if (Array.isArray(node)) {
    for (const item of node) {
      const found = findNode(item, predicate);
      if (found) return found;
    }
    return null;
  }
  const el = node as ElementNode;
  if (predicate(el)) return el;
  const children = el.props?.children;
  return children !== undefined ? findNode(children, predicate) : null;
}

function flushMicrotasks(turns = 8): Promise<void> {
  let chain = Promise.resolve();
  for (let i = 0; i < turns; i++) chain = chain.then(() => undefined);
  return chain;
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

function installFakeBrowserEnv(initialHidden = false) {
  const originalWindow = (globalThis as Record<string, unknown>).window;
  const originalDocument = (globalThis as Record<string, unknown>).document;
  let now = 0;
  let nextTimerId = 1;
  let hidden = initialHidden;
  const timeouts = new Map<number, { due: number; delay: number; fn: () => void }>();
  const intervals = new Set<number>();
  const visibilityListeners = new Set<() => void>();
  const blurListeners = new Set<() => void>();
  const scheduledDelays: number[] = [];

  const fakeWindow = {
    setTimeout(fn: () => void, delay = 0) {
      const id = nextTimerId++;
      scheduledDelays.push(delay);
      timeouts.set(id, { due: now + delay, delay, fn });
      return id;
    },
    clearTimeout(id: number) {
      timeouts.delete(id);
    },
    setInterval(_fn: () => void, _delay = 0) {
      const id = nextTimerId++;
      intervals.add(id);
      return id;
    },
    clearInterval(id: number) {
      intervals.delete(id);
    },
    addEventListener(type: string, listener: () => void) {
      if (type === "blur") blurListeners.add(listener);
    },
    removeEventListener(type: string, listener: () => void) {
      if (type === "blur") blurListeners.delete(listener);
    },
  };

  const fakeDocument = {
    title: "",
    documentElement: { dataset: {} as Record<string, string> },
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

  Object.assign(globalThis, { window: fakeWindow, document: fakeDocument });

  return {
    scheduledDelays,
    setHidden(next: boolean) {
      hidden = next;
      for (const listener of Array.from(visibilityListeners)) listener();
    },
    async advanceTimersBy(ms: number) {
      const target = now + ms;
      while (true) {
        let nextId: number | null = null;
        let nextDue = Infinity;
        for (const [id, entry] of timeouts.entries()) {
          if (entry.due <= target && entry.due < nextDue) {
            nextDue = entry.due;
            nextId = id;
          }
        }
        if (nextId === null) break;
        const entry = timeouts.get(nextId)!;
        timeouts.delete(nextId);
        now = entry.due;
        entry.fn();
        await flushMicrotasks();
      }
      now = target;
    },
    pendingTimeoutCount: () => timeouts.size,
    activeIntervalCount: () => intervals.size,
    visibilityListenerCount: () => visibilityListeners.size,
    blurListenerCount: () => blurListeners.size,
    restore() {
      timeouts.clear();
      intervals.clear();
      visibilityListeners.clear();
      blurListeners.clear();
      if (originalWindow === undefined) Reflect.deleteProperty(globalThis, "window");
      else Object.assign(globalThis, { window: originalWindow });
      if (originalDocument === undefined) Reflect.deleteProperty(globalThis, "document");
      else Object.assign(globalThis, { document: originalDocument });
    },
  };
}

test("preview queue coalesces motion while preserving Down and Up order", async () => {
  const calls: number[] = [];
  let release!: () => void;
  const first = new Promise<void>((resolve) => { release = resolve; });
  const queue = previewQueue(async (op) => {
    const value = (op.input as { buttons: number }).buttons;
    calls.push(value);
    if (calls.length === 1) await first;
  });
  const push = (buttons: number) => queue.push({ type: "pointer", input: { buttons, panel:0,generation:1,revision:1 } });
  push(0); push(0); push(0); push(1); push(1); push(0);
  release(); await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls,[0,0,1,0]);
  queue.close();
});

test("cancellation discards pending presses before changing panels", async () => {
  const calls: string[] = [];
  let release!: () => void;
  const first = new Promise<void>((resolve) => { release = resolve; });
  const queue = previewQueue(async (op) => { calls.push(op.type); if (calls.length === 1) await first; });
  queue.push({type:"refresh"});
  queue.push({type:"pointer",input:{buttons:1}});
  queue.push({type:"pointer",input:{buttons:0}});
  queue.push({type:"cancel"});
  queue.push({type:"select",panel:2});
  release(); await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(calls,["refresh","cancel","select"]);
  queue.close();
});

test("equal-scale preview maps texture coordinates and rejects letterboxing", () => {
  const box = { width: 1000, height: 500 };
  const texture = { width: 768, height: 768 };
  assert.deepEqual(texturePoint(250, 0, box, texture), [0, 0]);
  assert.deepEqual(texturePoint(500, 250, box, texture), [0.5, 0.5]);
  assert.equal(texturePoint(249, 250, box, texture), null);
  assert.equal(texturePoint(750, 250, box, texture), null);
  assert.equal(texturePoint(500, 250, { width: 0, height: 0 }, texture), null);
  assert.equal(texturePoint(Number.NaN, 1, box, texture), null);
});

test("Preview maps wide menu and portrait subtitle surfaces at equal scale", () => {
  const box = { width: 800, height: 600 };
  assert.deepEqual(texturePoint(400, 300, box, { width: 1024, height: 256 }), [0.5, 0.5]);
  assert.equal(texturePoint(400, 199, box, { width: 1024, height: 256 }), null);
  assert.deepEqual(texturePoint(400, 300, box, { width: 1024, height: 1360 }), [0.5, 0.5]);
  assert.equal(texturePoint(100, 300, box, { width: 1024, height: 1360 }), null);
});

test("preview queue coalesces consecutive scroll deltas", async () => {
  const deltas: number[] = [];
  let release!: () => void;
  const first = new Promise<void>((resolve) => { release = resolve; });
  const queue = previewQueue(async (op) => {
    deltas.push(Number(op.delta ?? 0));
    if (deltas.length === 1) await first;
  });
  queue.push({ type: "scroll", delta: 0.1 });
  queue.push({ type: "scroll", delta: 0.25 });
  queue.push({ type: "scroll", delta: 0.15 });
  release();
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(deltas, [0.1, 0.4]);
  queue.close();
});

test("preview.css stacks layout to one column and wraps header at 860px", () => {
  const css = readFileSync(new URL("../src/vr-preview/preview.css", import.meta.url), "utf8");
  const mediaMatch = css.match(/@media\s*\(max-width:\s*860px\)\s*\{((?:[^{}]|\{[^{}]*\})*)\}/);
  assert.ok(mediaMatch, "preview.css must define a @media (max-width: 860px) rule");
  assert.match(mediaMatch[1], /\.vr-preview-layout\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/);
  assert.match(mediaMatch[1], /\.vr-preview-header\s*\{[^}]*flex-wrap:\s*wrap/);
});

test("VrPreview localizes open failure, retries cleanly without leaking timers, and recovers", async (t) => {
  const env = installFakeBrowserEnv(false);
  const runner = createHookRunner();
  const instance = i18next.createInstance();
  await instance.init({ lng: "en-US", resources: { "en-US": { translation: en.translation } } });

  const key = `vrPreviewTest${Math.random().toString(36).slice(2)}`;
  let openCalls = 0;
  const sampleInfo = {
    session: 42,
    live: false,
    panels: ["wrist_menu"],
    panel: 0,
    scene: "normal",
    generation: 1,
    revision: 1,
    dark: true,
    fail_save: false,
    tracking: true,
    mode: "wrist",
    follow_view: false,
    edit_mode: false,
    dragging: false,
    busy: false,
    pose: null,
    last_action: "Ready",
    frame_id: 0,
    width: 0,
    height: 0,
    has_pointer: false,
    pointer: null,
    menu_pointer: false,
    can_scroll: false,
    closed: false,
    menu_items: ["wrist", "headset"],
    menu_opacity: 0.9,
    menu_openxr_settings: false,
  };

  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      t: instance.t.bind(instance),
      invoke: async (cmd: string) => {
        if (cmd === "vr_preview_open") {
          openCalls += 1;
          if (openCalls === 1) throw "raw backend gpu init panic";
          return sampleInfo;
        }
        return sampleInfo;
      },
    },
  });

  t.after(() => {
    runner.unmount();
    env.restore();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/vr-preview/VrPreview.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "vr-preview-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core)$|\.css$|DropdownField$/ },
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
            return { contents: `export const useTranslation = () => ({ t: globalThis.${key}.t });` };
          }
          if (args.path === "lucide-react") {
            return { contents: "const Icon = () => null; export { Icon as Hand, Icon as Layers3, Icon as RotateCcw, Icon as StepForward };" };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: `export const invoke = (...args) => globalThis.${key}.invoke(...args);` };
          }
          if (args.path.endsWith("DropdownField")) {
            return { contents: "export const DropdownField = () => null;" };
          }
          return { contents: "" };
        });
      },
    }],
  });

  const { VrPreview } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/vr-preview/VrPreview.tsx");

  runner.render(() => VrPreview());
  await flushMicrotasks();
  const failedTree = runner.render(() => VrPreview());

  assert.equal(openCalls, 1);
  assert.equal(env.activeIntervalCount(), 2, "two preview intervals active on initial mount");

  const outputText = findNode(failedTree, (el) => el.type === "output");
  assert.equal(outputText?.props?.children, en.translation.vrPreview.errors.failed);
  const retryButton = findNode(
    failedTree,
    (el) => el.type === "button" && String(el.props?.className ?? "").includes("vr-preview-retry"),
  );
  assert.ok(retryButton, "VrPreview must render a Retry button when vr_preview_open fails");
  assert.equal(retryButton.props?.children, en.translation.common.retry);

  (retryButton.props?.onClick as () => void)();
  runner.render(() => VrPreview());
  await flushMicrotasks();
  const recoveredTree = runner.render(() => VrPreview());

  assert.equal(openCalls, 2);
  assert.equal(env.activeIntervalCount(), 2, "previous intervals must be cleared before retry");
  assert.equal(env.visibilityListenerCount(), 1);
  assert.equal(env.blurListenerCount(), 1);
  assert.equal(
    findNode(recoveredTree, (el) => el.type === "button" && String(el.props?.className ?? "").includes("vr-preview-retry")),
    null,
    "Retry button should disappear after recovery",
  );
  const recoveredOutput = findNode(recoveredTree, (el) => el.type === "output");
  assert.equal(recoveredOutput?.props?.children, "Ready");

  runner.unmount();
  assert.equal(env.activeIntervalCount(), 0);
  assert.equal(env.visibilityListenerCount(), 0);
  assert.equal(env.blurListenerCount(), 0);
});

test("RuntimeUpdateNotice backs off on transient refresh errors, resets on success, pauses while hidden, and localizes errors", async (t) => {
  const env = installFakeBrowserEnv(false);
  const runner = createHookRunner();
  const instance = i18next.createInstance();
  await instance.init({ lng: "en-US", resources: { "en-US": { translation: en.translation } } });

  const makeRuntime = (
    status: QwenRuntimeStatus["installation"]["status"],
    error: string | null = null,
  ): QwenRuntimeStatus => ({
    available: false,
    running: false,
    status: "not_loaded",
    error: null,
    device: null,
    fallback: null,
    gpu_devices: [],
    installation: {
      status,
      version: "2.0.0",
      installed_version: "1.0.0",
      update_available: true,
      progress: 0.4,
      downloaded_bytes: 400,
      total_bytes: 1000,
      error,
    },
  });

  const responses: Array<QwenRuntimeStatus | Error> = [
    makeRuntime("downloading"),
    new Error("transient 1"),
    new Error("transient 2"),
    makeRuntime("downloading"),
    makeRuntime("error", "raw backend socket reset"),
  ];
  let callIndex = 0;

  const key = `runtimeNoticeTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      t: instance.t.bind(instance),
      providersApi: {
        qwenRuntime: async () => {
          const item = responses[Math.min(callIndex, responses.length - 1)];
          callIndex += 1;
          if (item instanceof Error) throw item;
          return item;
        },
        downloadQwenRuntime: async () => undefined,
        cancelQwenRuntimeDownload: async () => undefined,
      },
    },
  });

  t.after(() => {
    runner.unmount();
    env.restore();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/updates/RuntimeUpdateNotice.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "runtime-notice-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/providers\/api$|use-animated-presence$|InlineAlert$/ },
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
            return { contents: `export const useTranslation = () => ({ t: globalThis.${key}.t, i18n: { resolvedLanguage: 'en-US', language: 'en-US' } });` };
          }
          if (args.path === "lucide-react") {
            return { contents: "const Icon = () => null; export { Icon as Download, Icon as X };" };
          }
          if (args.path.endsWith("/providers/api")) {
            return { contents: `export const providersApi = globalThis.${key}.providersApi;` };
          }
          if (args.path.endsWith("use-animated-presence")) {
            return { contents: "export const useAnimatedPresence = (value) => ({ mounted: Boolean(value), closing: false, value });" };
          }
          return { contents: "export const InlineAlert = ({ children }) => ({ type: 'InlineAlert', props: { children } });" };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/updates/RuntimeUpdateNotice.tsx");

  assert.equal(mod.nextRuntimePollDelay(750, false), 1500);
  assert.equal(mod.nextRuntimePollDelay(1500, false), 3000);
  assert.equal(mod.nextRuntimePollDelay(mod.RUNTIME_POLL_MAX_MS, false), mod.RUNTIME_POLL_MAX_MS);
  assert.equal(mod.nextRuntimePollDelay(mod.RUNTIME_POLL_MAX_MS, true), mod.RUNTIME_POLL_BASE_MS);

  runner.render(() => mod.RuntimeUpdateNotice({ enabled: true, onOpenLocalModels: () => {} }));
  await flushMicrotasks();
  // Second render starts the polling effect now that runtime.installation.status === "downloading".
  runner.render(() => mod.RuntimeUpdateNotice({ enabled: true, onOpenLocalModels: () => {} }));
  assert.deepEqual(env.scheduledDelays, [750]);

  // First poll fails -> reschedules at 1500ms instead of stopping.
  await env.advanceTimersBy(750);
  assert.deepEqual(env.scheduledDelays, [750, 1500]);

  // Second poll fails -> reschedules at 3000ms.
  await env.advanceTimersBy(1500);
  assert.deepEqual(env.scheduledDelays, [750, 1500, 3000]);

  // Hide document -> cancels pending backoff timer and does not poll while hidden.
  env.setHidden(true);
  assert.equal(env.pendingTimeoutCount(), 0);
  await env.advanceTimersBy(30_000);
  assert.equal(callIndex, 3);

  // Become visible -> polls immediately, succeeds with "downloading", resets delay to 750ms.
  env.setHidden(false);
  await flushMicrotasks();
  assert.equal(callIndex, 4);
  assert.deepEqual(env.scheduledDelays, [750, 1500, 3000, 750]);

  // Next poll returns status "error" -> stops polling and renders localized error instead of raw string.
  await env.advanceTimersBy(750);
  assert.equal(callIndex, 5);
  assert.equal(env.pendingTimeoutCount(), 0);

  const errorTree = runner.render(() => mod.RuntimeUpdateNotice({ enabled: true, onOpenLocalModels: () => {} }));
  const alertNode = findNode(errorTree, (el) => el.props?.className === "update-notice-error");
  assert.equal(alertNode?.props?.children, en.translation.errors.asr.download);
});
