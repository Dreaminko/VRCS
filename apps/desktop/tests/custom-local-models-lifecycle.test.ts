import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type {
  CustomLocalModelView,
  GgufInspection,
  LocalLlamaModelsState,
} from "../src/settings/local-llama-api.ts";

interface VNode {
  type: unknown;
  props: Record<string, unknown>;
}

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

function flushMicrotasks(turns = 8): Promise<void> {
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

function expandTree(node: unknown): unknown {
  if (node == null || typeof node !== "object") return node;
  if (Array.isArray(node)) return node.map(expandTree);
  const vnode = node as VNode;
  if (typeof vnode.type === "function") {
    return expandTree((vnode.type as (props: Record<string, unknown>) => unknown)(vnode.props ?? {}));
  }
  const props = { ...(vnode.props ?? {}) };
  if ("children" in props) {
    props.children = expandTree(props.children);
  }
  return { type: vnode.type, props };
}

function findNodes(node: unknown, predicate: (vnode: VNode) => boolean, out: VNode[] = []): VNode[] {
  if (node == null || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const item of node) findNodes(item, predicate, out);
    return out;
  }
  const vnode = node as VNode;
  if (predicate(vnode)) out.push(vnode);
  if (vnode.props && "children" in vnode.props) {
    findNodes(vnode.props.children, predicate, out);
  }
  return out;
}

function hasClass(vnode: VNode, cls: string): boolean {
  const className = vnode.props?.className;
  return typeof className === "string" && className.split(/\s+/).includes(cls);
}

const sampleModel: CustomLocalModelView = {
  id: "custom-model-1",
  name: "Qwen3 8B",
  model_path: "/models/qwen3-8b-q4_k_m.gguf",
  shard_files: ["/models/qwen3-8b-q4_k_m.gguf"],
  mmproj_path: null,
  total_bytes: 5_000_000_000,
  metadata: {
    name: "Qwen3 8B",
    architecture: "qwen3",
    file_type: 15,
    quantization: "Q4_K_M",
    context_length: 32768,
    has_chat_template: true,
    detected_translation_protocol: "standard_chat",
    split_no: null,
    split_count: null,
    is_mmproj: false,
  },
  capabilities: ["text_generation", "text_translation"],
  options: {
    device: "auto",
    gpu_device: null,
    gpu_layers: -1,
    ctx_size: 4096,
    parallel: 1,
    threads: null,
    jinja: true,
    reasoning_format: "auto",
    request_timeout_ms: 60_000,
    idle_unload_seconds: 300,
    translation_protocol: "auto",
  },
  imported_at: "2026-12-20T00:00:00Z",
  status: "ready",
  effective_translation_protocol: "standard_chat",
};

function makeState(overrides?: {
  runtimeStatus?: LocalLlamaModelsState["runtime"]["status"];
  activeModelId?: string | null;
  runtimeAvailable?: boolean;
  installStatus?: LocalLlamaModelsState["runtime"]["installation"]["status"];
  installProgress?: number;
  models?: CustomLocalModelView[];
}): LocalLlamaModelsState {
  return {
    runtime: {
      status: overrides?.runtimeStatus ?? "not_loaded",
      active_model_id: overrides?.activeModelId ?? null,
      device: "gpu",
      device_name: "RTX 4090",
      fallback: null,
      runtime_available: overrides?.runtimeAvailable ?? true,
      gpu_devices: ["RTX 4090"],
      error: null,
      installation: {
        status: overrides?.installStatus ?? "installed",
        version: "1.0.0",
        installed_version: overrides?.installStatus === "installed" || !overrides?.installStatus ? "1.0.0" : null,
        progress: overrides?.installProgress ?? 1,
        downloaded_bytes: 100,
        total_bytes: 100,
        error: null,
        update_available: false,
      },
    },
    models: overrides?.models ?? [sampleModel],
  };
}

function makeInspection(overrides?: Partial<GgufInspection>): GgufInspection {
  return {
    model_path: "/models/first.gguf",
    mmproj_path: null,
    display_name: "First Model",
    total_bytes: 4_000_000_000,
    shard_files: ["/models/first.gguf"],
    metadata: {
      name: "First Model",
      architecture: "qwen3",
      file_type: 15,
      quantization: "Q4_K_M",
      context_length: 16384,
      has_chat_template: true,
      detected_translation_protocol: "standard_chat",
      split_no: null,
      split_count: null,
      is_mmproj: false,
    },
    mmproj_metadata: null,
    recommended_ctx_size: 8192,
    estimated_memory_bytes: 4_500_000_000,
    ...overrides,
  };
}

async function loadCustomLocalModelsPanel(
  t: test.TestContext,
  statusImpl: () => Promise<LocalLlamaModelsState>,
) {
  const runner = createHookRunner();
  const key = `customLlamaPanelTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      localLlamaApi: {
        status: statusImpl,
        loadModel: async () => makeState({ runtimeStatus: "loading", activeModelId: sampleModel.id }),
        unloadModel: async () => makeState({ runtimeStatus: "not_loaded" }),
        testModel: async () => ({ ok: true, latency_ms: 10, output_preview: "ok", device: "gpu", fallback: null }),
        deleteModel: async () => ({ deleted: true, state: makeState({ models: [] }) }),
      },
    },
  });
  t.after(() => {
    runner.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/local-llama/CustomLocalModelsPanel.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "custom-llama-panel-test-boundaries",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|local-llama-api$|\/local-gpu$|\/providers\/api$|useApiProfileCatalog$|CustomLocalModelDialog$|ConfirmDialog$|Popconfirm$|ErrorDetailDisclosure$/,
          },
          (args) => ({ path: args.path, namespace: "test" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useMemo, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          if (args.path.endsWith("/local-gpu")) {
            return { contents: "export const notifyLocalRuntimeAvailable = () => undefined;" };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = 'Fragment'; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k) => k; export const useTranslation = () => ({ t });" };
          }
          if (args.path === "lucide-react") {
            return {
              contents: "const Icon = () => null; export { Icon as AlertCircle, Icon as ArrowRight, Icon as Cpu, Icon as Download, Icon as FlaskConical, Icon as FolderOpen, Icon as Image, Icon as Info, Icon as LoaderCircle, Icon as Pencil, Icon as Play, Icon as Plus, Icon as RefreshCw, Icon as Square, Icon as Trash2, Icon as TriangleAlert, Icon as X };",
            };
          }
          if (args.path.endsWith("local-llama-api")) {
            return {
              contents: `
                export const localLlamaApi = globalThis.${key}.localLlamaApi;
                export const isDedicatedTranslationProtocol = (p) => Boolean(p && p !== "standard_chat");
                export const refreshLocalLlamaModels = async () => [];
                export const splitLocalPath = (raw) => ({ dir: "", file: raw, full: raw });
              `,
            };
          }
          if (args.path.endsWith("/providers/api")) {
            return {
              contents: "export const providersApi = { cancelQwenRuntimeDownload: async () => undefined, downloadQwenRuntime: async () => undefined };",
            };
          }
          if (args.path.endsWith("useApiProfileCatalog")) {
            return { contents: "export const refreshApiProfileCatalog = async () => [];" };
          }
          return {
            contents: "export const CustomLocalModelDialog = () => null; export const ConfirmDialog = () => null; export const Popconfirm = () => null; export const ErrorDetailDisclosure = () => null;",
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/local-llama/CustomLocalModelsPanel.tsx");

  return {
    CustomLocalModelsPanel: mod.CustomLocalModelsPanel,
    isCustomLocalModelsBusy: mod.isCustomLocalModelsBusy,
    runner,
  };
}

async function loadUseCustomLocalModelForm(
  t: test.TestContext,
  mocks: {
    inspect: (modelPath: string, mmprojPath?: string | null, signal?: AbortSignal) => Promise<GgufInspection>;
    openFileDialog?: (options: unknown) => Promise<string | string[] | null>;
    isTauri?: () => boolean;
  },
) {
  const runner = createHookRunner();
  const key = `customLlamaFormTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      isTauri: mocks.isTauri ?? (() => true),
      openFileDialog: mocks.openFileDialog ?? (async () => null),
      localLlamaApi: {
        inspect: mocks.inspect,
        importModel: async () => ({ model: sampleModel, state: makeState() }),
        updateModel: async () => ({ model: sampleModel, state: makeState() }),
      },
    },
  });
  t.after(() => {
    runner.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/local-llama/useCustomLocalModelForm.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "custom-llama-form-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react-i18next|@tauri-apps\/api\/core|@tauri-apps\/plugin-dialog)$|local-llama-api$/ },
          (args) => ({ path: args.path, namespace: "test" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useMemo, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k) => k; export const useTranslation = () => ({ t });" };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: `export const isTauri = () => globalThis.${key}.isTauri();` };
          }
          if (args.path === "@tauri-apps/plugin-dialog") {
            return { contents: `export const open = (opts) => globalThis.${key}.openFileDialog(opts);` };
          }
          if (args.path.endsWith("local-llama-api")) {
            return {
              contents: `
                export const localLlamaApi = globalThis.${key}.localLlamaApi;
                export const formatLocalPath = (raw) => raw.trim();
                export const isDedicatedTranslationProtocol = (p) => Boolean(p && p !== "standard_chat");
              `,
            };
          }
          return { contents: "" };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/local-llama/useCustomLocalModelForm.ts");

  return { useCustomLocalModelForm: mod.useCustomLocalModelForm, runner };
}

test("isCustomLocalModelsBusy identifies loading, downloading, and verifying states", async (t) => {
  const { isCustomLocalModelsBusy } = await loadCustomLocalModelsPanel(t, async () => makeState());
  assert.equal(isCustomLocalModelsBusy(null), false);
  assert.equal(isCustomLocalModelsBusy(makeState({ runtimeStatus: "not_loaded", installStatus: "installed" })), false);
  assert.equal(isCustomLocalModelsBusy(makeState({ runtimeStatus: "ready", installStatus: "installed" })), false);
  assert.equal(isCustomLocalModelsBusy(makeState({ runtimeStatus: "error", installStatus: "error" })), false);
  assert.equal(isCustomLocalModelsBusy(makeState({ runtimeStatus: "loading", installStatus: "installed" })), true);
  assert.equal(isCustomLocalModelsBusy(makeState({ runtimeStatus: "not_loaded", installStatus: "downloading" })), true);
  assert.equal(isCustomLocalModelsBusy(makeState({ runtimeStatus: "not_loaded", installStatus: "verifying" })), true);
});

test("CustomLocalModelsPanel polls recursively across multiple 900ms ticks while loading until ready and re-enables row actions", async (t) => {
  const env = installFakeBrowserEnv(false);
  t.after(() => env.restore());

  const responses: LocalLlamaModelsState[] = [
    makeState({ runtimeStatus: "loading", activeModelId: sampleModel.id }),
    makeState({ runtimeStatus: "loading", activeModelId: sampleModel.id }),
    makeState({ runtimeStatus: "loading", activeModelId: sampleModel.id }),
    makeState({ runtimeStatus: "ready", activeModelId: sampleModel.id }),
  ];
  let statusCalls = 0;

  const { CustomLocalModelsPanel, runner } = await loadCustomLocalModelsPanel(t, async () => {
    const next = responses[Math.min(statusCalls, responses.length - 1)];
    statusCalls += 1;
    return next;
  });

  const renderPanel = () => expandTree(
    runner.render(() => CustomLocalModelsPanel({ locale: "en-US", disabled: false })),
  );

  // Initial mount fetch returns loading
  renderPanel();
  await flushMicrotasks();
  let tree = renderPanel();
  assert.equal(statusCalls, 1);
  assert.equal(env.pendingTimerCount(), 1, "should schedule first 900ms poll when loading");
  assert.equal(findNodes(tree, (n) => hasClass(n, "is-loading")).length, 1, "loading badge should be shown");

  const getRowButtons = (tTree: unknown) => {
    const actionDiv = findNodes(tTree, (n) => hasClass(n, "model-row-action"))[0];
    return findNodes(actionDiv, (n) => n.type === "button");
  };
  assert.ok(
    getRowButtons(tree).every((btn) => btn.props.disabled === true),
    "Test, Load, Edit, and Delete buttons must be disabled while loading",
  );

  // Tick 1 at 900ms: still loading -> schedules another 900ms poll
  await env.advanceTimersBy(900);
  assert.equal(statusCalls, 2);
  assert.equal(env.pendingTimerCount(), 1, "must reschedule 900ms poll when still loading");

  // Tick 2 at 1800ms: still loading -> schedules another 900ms poll
  await env.advanceTimersBy(900);
  assert.equal(statusCalls, 3);
  assert.equal(env.pendingTimerCount(), 1, "must continue polling past second tick while still loading");

  // Tick 3 at 2700ms: transitions to ready -> stops scheduling
  await env.advanceTimersBy(900);
  assert.equal(statusCalls, 4);
  assert.equal(env.pendingTimerCount(), 0, "must stop polling once runtime becomes ready");

  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "is-loading")).length, 0, "loading badge must clear when ready");
  assert.ok(
    getRowButtons(tree).every((btn) => btn.props.disabled === false),
    "row action buttons (Test, Unload, Edit, Delete) must re-enable once ready",
  );
  assert.equal(env.visibilityListenerCount(), 0, "visibility listener must clean up when no longer busy");
});

test("CustomLocalModelsPanel updates runtime installation progress bar across multiple ticks until installed", async (t) => {
  const env = installFakeBrowserEnv(false);
  t.after(() => env.restore());

  const responses: LocalLlamaModelsState[] = [
    makeState({ runtimeAvailable: false, installStatus: "downloading", installProgress: 0.2 }),
    makeState({ runtimeAvailable: false, installStatus: "downloading", installProgress: 0.55 }),
    makeState({ runtimeAvailable: false, installStatus: "verifying", installProgress: 0.9 }),
    makeState({ runtimeAvailable: true, installStatus: "installed", installProgress: 1 }),
  ];
  let statusCalls = 0;

  const { CustomLocalModelsPanel, runner } = await loadCustomLocalModelsPanel(t, async () => {
    const next = responses[Math.min(statusCalls, responses.length - 1)];
    statusCalls += 1;
    return next;
  });

  const renderPanel = () => expandTree(
    runner.render(() => CustomLocalModelsPanel({ locale: "en-US", disabled: false, hideRuntimeRow: false })),
  );

  renderPanel();
  await flushMicrotasks();
  let tree = renderPanel();
  assert.equal(statusCalls, 1);
  assert.equal(findNodes(tree, (n) => n.props?.role === "progressbar")[0]?.props["aria-valuenow"], 20);

  await env.advanceTimersBy(900);
  tree = renderPanel();
  assert.equal(statusCalls, 2);
  assert.equal(findNodes(tree, (n) => n.props?.role === "progressbar")[0]?.props["aria-valuenow"], 55);

  await env.advanceTimersBy(900);
  tree = renderPanel();
  assert.equal(statusCalls, 3);
  assert.equal(findNodes(tree, (n) => n.props?.role === "progressbar")[0]?.props["aria-valuenow"], 90);

  await env.advanceTimersBy(900);
  tree = renderPanel();
  assert.equal(statusCalls, 4);
  assert.equal(findNodes(tree, (n) => n.props?.role === "progressbar").length, 0);
  assert.equal(env.pendingTimerCount(), 0);
});

test("CustomLocalModelsPanel backs off to 3000ms after transient poll failure without losing loaded model rows", async (t) => {
  const env = installFakeBrowserEnv(false);
  t.after(() => env.restore());

  let statusCalls = 0;
  const { CustomLocalModelsPanel, runner } = await loadCustomLocalModelsPanel(t, async () => {
    statusCalls += 1;
    if (statusCalls === 1) {
      return makeState({ runtimeStatus: "loading", activeModelId: sampleModel.id });
    }
    if (statusCalls === 2) {
      throw new Error("transient network glitch");
    }
    return makeState({ runtimeStatus: "ready", activeModelId: sampleModel.id });
  });

  const renderPanel = () => expandTree(
    runner.render(() => CustomLocalModelsPanel({ locale: "en-US", disabled: false })),
  );

  renderPanel();
  await flushMicrotasks();
  renderPanel();
  assert.equal(statusCalls, 1);

  // First scheduled poll at 900ms fails -> schedules 3000ms backoff
  await env.advanceTimersBy(900);
  assert.equal(statusCalls, 2);
  const treeAfterError = renderPanel();
  assert.equal(findNodes(treeAfterError, (n) => hasClass(n, "model-list")).length, 1, "loaded model rows must be preserved");
  assert.equal(findNodes(treeAfterError, (n) => hasClass(n, "model-row")).length, 1);

  // Should NOT retry after 900ms or 2999ms
  await env.advanceTimersBy(2_999);
  assert.equal(statusCalls, 2, "must back off to 3000ms on transient error");

  // Retries at 3000ms and recovers to ready
  await env.advanceTimersBy(1);
  assert.equal(statusCalls, 3, "must retry at 3000ms");
  assert.equal(env.pendingTimerCount(), 0);
  const treeRecovered = renderPanel();
  assert.equal(findNodes(treeRecovered, (n) => hasClass(n, "is-loading")).length, 0);
});

test("CustomLocalModelsPanel pauses polling when document is hidden and resumes immediately on visible without overlap", async (t) => {
  const env = installFakeBrowserEnv(false);
  t.after(() => env.restore());

  let statusCalls = 0;
  let pending: Deferred<LocalLlamaModelsState> | null = null;
  const loadingState = makeState({ runtimeStatus: "loading", activeModelId: sampleModel.id });
  const readyState = makeState({ runtimeStatus: "ready", activeModelId: sampleModel.id });

  const { CustomLocalModelsPanel, runner } = await loadCustomLocalModelsPanel(t, () => {
    statusCalls += 1;
    if (pending) return pending.promise;
    return Promise.resolve(loadingState);
  });

  const renderPanel = () => runner.render(() => CustomLocalModelsPanel({ locale: "en-US", disabled: false }));

  renderPanel();
  await flushMicrotasks();
  renderPanel();
  assert.equal(statusCalls, 1);
  assert.equal(env.pendingTimerCount(), 1);

  // Hide document -> cancels timer and zero polls fire while hidden
  env.setHidden(true);
  assert.equal(env.pendingTimerCount(), 0, "hiding document must pause scheduled timer");
  await env.advanceTimersBy(10_000);
  assert.equal(statusCalls, 1, "no polls should run while document is hidden");

  // Become visible -> immediate poll; rapid toggles while in-flight do not overlap
  pending = createDeferred<LocalLlamaModelsState>();
  env.setHidden(false);
  assert.equal(statusCalls, 2, "becoming visible must trigger immediate poll");
  env.setHidden(true);
  env.setHidden(false);
  env.setHidden(true);
  env.setHidden(false);
  assert.equal(statusCalls, 2, "rapid visibility toggles must not start overlapping polls");

  const resolved = pending;
  pending = null;
  resolved.resolve(readyState);
  await flushMicrotasks();
  renderPanel();
  assert.equal(env.pendingTimerCount(), 0);
  assert.equal(env.visibilityListenerCount(), 0);
});

test("useCustomLocalModelForm aborts and ignores late inspect responses/errors when user edits modelPath, mmprojPath, or clears mmproj", async (t) => {
  const pendingCalls: Array<{
    modelPath: string;
    mmprojPath?: string | null;
    signal?: AbortSignal;
    deferred: Deferred<GgufInspection>;
  }> = [];

  const { useCustomLocalModelForm, runner } = await loadUseCustomLocalModelForm(t, {
    inspect: (modelPath, mmprojPath, signal) => {
      const deferred = createDeferred<GgufInspection>();
      pendingCalls.push({ modelPath, mmprojPath, signal, deferred });
      return deferred.promise;
    },
  });

  const renderForm = () => runner.render(() => useCustomLocalModelForm({
    open: true,
    initial: null,
    onClose: () => undefined,
    onSaved: () => undefined,
  }));

  let form = renderForm();
  form.setModelPath("/models/old.gguf");
  form = renderForm();

  // 1. Edit modelPath during inspection
  const inspect1 = form.runInspect("/models/old.gguf", "", true);
  form = renderForm();
  assert.equal(form.inspecting, true);
  const call1 = pendingCalls[0];
  assert.equal(call1.signal?.aborted, false);

  form.setModelPath("/models/user-edited.gguf");
  form = renderForm();
  assert.equal(call1.signal?.aborted, true, "editing modelPath must abort in-flight inspection");
  assert.equal(form.inspecting, false, "editing modelPath must clear inspecting");

  call1.deferred.resolve(makeInspection({
    model_path: "/models/old.gguf",
    display_name: "Stale Model",
    recommended_ctx_size: 16384,
  }));
  await inspect1;
  form = renderForm();
  assert.equal(form.modelPath, "/models/user-edited.gguf", "late inspect response must not overwrite modelPath");
  assert.equal(form.name, "", "late inspect response must not overwrite name");
  assert.equal(form.inspection, null, "late inspect response must not set inspection");
  assert.equal(form.options.ctx_size, 4096, "late inspect response must not overwrite ctx_size");

  // 2. Edit mmprojPath during inspection (with late rejection)
  const inspect2 = form.runInspect("/models/user-edited.gguf", "/models/mm1.gguf", false);
  form = renderForm();
  assert.equal(form.inspecting, true);
  const call2 = pendingCalls[1];

  form.handleMmprojChange("/models/mm2.gguf");
  form = renderForm();
  assert.equal(call2.signal?.aborted, true, "editing mmprojPath must abort in-flight inspection");
  assert.equal(form.inspecting, false);

  call2.deferred.reject(new Error("late failure"));
  await inspect2;
  form = renderForm();
  assert.equal(form.mmprojPath, "/models/mm2.gguf");
  assert.equal(form.inspectError, "", "late rejection after edit must not set inspectError");

  // 3. Clear mmproj during inspection
  const inspect3 = form.runInspect("/models/user-edited.gguf", "/models/mm2.gguf", false);
  form = renderForm();
  assert.equal(form.inspecting, true);
  const call3 = pendingCalls[2];

  form.clearMmproj();
  form = renderForm();
  assert.equal(call3.signal?.aborted, true, "clearing mmproj must abort in-flight inspection");
  assert.equal(form.inspecting, false);
  assert.equal(form.mmprojPath, "");

  call3.deferred.resolve(makeInspection({
    model_path: "/models/user-edited.gguf",
    mmproj_path: "/models/mm2.gguf",
  }));
  await inspect3;
  form = renderForm();
  assert.equal(form.mmprojPath, "", "late response after clearMmproj must not restore mmprojPath");
  assert.equal(form.capabilities.includes("image_understanding"), false);
});

test("useCustomLocalModelForm aborts and ignores late inspect responses when dialog closes, reopens, or unmounts", async (t) => {
  const pendingCalls: Array<{
    signal?: AbortSignal;
    deferred: Deferred<GgufInspection>;
  }> = [];

  const { useCustomLocalModelForm, runner } = await loadUseCustomLocalModelForm(t, {
    inspect: (_modelPath, _mmprojPath, signal) => {
      const deferred = createDeferred<GgufInspection>();
      pendingCalls.push({ signal, deferred });
      return deferred.promise;
    },
  });

  let open = true;
  let initial: CustomLocalModelView | null = null;
  const renderForm = () => runner.render(() => useCustomLocalModelForm({
    open,
    initial,
    onClose: () => undefined,
    onSaved: () => undefined,
  }));

  let form = renderForm();
  const inspectWhileOpen = form.runInspect("/models/a.gguf", "", true);
  form = renderForm();
  assert.equal(form.inspecting, true);
  const call1 = pendingCalls[0];

  // Close dialog while inspection is in flight
  open = false;
  renderForm();
  form = renderForm();
  assert.equal(call1.signal?.aborted, true, "closing dialog must abort in-flight inspection");
  assert.equal(form.inspecting, false, "closing dialog must reset inspecting");

  // Reopen dialog with an existing model before old request resolves
  open = true;
  initial = sampleModel;
  renderForm();
  form = renderForm();
  assert.equal(form.name, sampleModel.name);
  assert.equal(form.modelPath, sampleModel.model_path);

  call1.deferred.resolve(makeInspection({
    model_path: "/models/a.gguf",
    display_name: "Stale Closed Dialog Model",
    recommended_ctx_size: 32768,
  }));
  await inspectWhileOpen;
  form = renderForm();
  assert.equal(form.name, sampleModel.name, "late response from closed dialog must not mutate reopened form");
  assert.equal(form.modelPath, sampleModel.model_path);
  assert.equal(form.options.ctx_size, sampleModel.options.ctx_size);
  assert.equal(form.inspecting, false);

  // Unmount during inspection
  const inspectBeforeUnmount = form.runInspect(sampleModel.model_path, "", false);
  form = renderForm();
  const call2 = pendingCalls[1];
  assert.equal(call2.signal?.aborted, false);
  runner.unmount();
  assert.equal(call2.signal?.aborted, true, "unmounting must abort active inspection");
  call2.deferred.reject(new Error("after unmount"));
  await inspectBeforeUnmount;
});

test("useCustomLocalModelForm overlapping inspections apply only the latest active request", async (t) => {
  const pendingCalls: Array<{
    signal?: AbortSignal;
    deferred: Deferred<GgufInspection>;
  }> = [];

  const { useCustomLocalModelForm, runner } = await loadUseCustomLocalModelForm(t, {
    inspect: (_modelPath, _mmprojPath, signal) => {
      const deferred = createDeferred<GgufInspection>();
      pendingCalls.push({ signal, deferred });
      return deferred.promise;
    },
  });

  const renderForm = () => runner.render(() => useCustomLocalModelForm({
    open: true,
    initial: null,
    onClose: () => undefined,
    onSaved: () => undefined,
  }));

  let form = renderForm();
  const firstPromise = form.runInspect("/models/first.gguf", "", true);
  form = renderForm();
  assert.equal(form.inspecting, true);
  const firstCall = pendingCalls[0];

  // Start second inspection before first finishes
  const secondPromise = form.runInspect("/models/second.gguf", "/models/mmproj.gguf", true);
  form = renderForm();
  const secondCall = pendingCalls[1];
  assert.equal(firstCall.signal?.aborted, true, "starting a newer inspection must abort the previous one");
  assert.equal(secondCall.signal?.aborted, false);
  assert.equal(form.inspecting, true);

  // First resolves late while second is still in flight -> must NOT clear inspecting or mutate state
  firstCall.deferred.resolve(makeInspection({
    model_path: "/models/first.gguf",
    display_name: "First Stale",
    recommended_ctx_size: 2048,
  }));
  await firstPromise;
  form = renderForm();
  assert.equal(form.inspecting, true, "stale first request finally must not clear inspecting while second is active");
  assert.equal(form.inspection, null);
  assert.equal(form.name, "");

  // Second resolves -> updates all fields and clears inspecting
  secondCall.deferred.resolve(makeInspection({
    model_path: "/models/second.gguf",
    mmproj_path: "/models/mmproj.gguf",
    display_name: "Second Latest",
    recommended_ctx_size: 16384,
  }));
  await secondPromise;
  form = renderForm();
  assert.equal(form.inspecting, false);
  assert.equal(form.modelPath, "/models/second.gguf");
  assert.equal(form.mmprojPath, "/models/mmproj.gguf");
  assert.equal(form.name, "Second Latest");
  assert.equal(form.options.ctx_size, 16384);
  assert.equal(form.inspection?.display_name, "Second Latest");
  assert.deepEqual(form.capabilities, ["text_generation", "text_translation", "image_understanding"]);
  assert.equal(form.inspectError, "");
});

test("useCustomLocalModelForm pickFile ignores selection or error returned after dialog closes or reopens", async (t) => {
  let inspectCalls = 0;
  let dialogDeferred = createDeferred<string | null>();

  const { useCustomLocalModelForm, runner } = await loadUseCustomLocalModelForm(t, {
    inspect: async () => {
      inspectCalls += 1;
      return makeInspection();
    },
    openFileDialog: () => dialogDeferred.promise,
    isTauri: () => true,
  });

  let open = true;
  const renderForm = () => runner.render(() => useCustomLocalModelForm({
    open,
    initial: null,
    onClose: () => undefined,
    onSaved: () => undefined,
  }));

  let form = renderForm();
  const pick1 = form.pickFile("model");

  // Close dialog before OS file picker returns
  open = false;
  form = renderForm();

  dialogDeferred.resolve("/models/late-picked.gguf");
  await pick1;
  form = renderForm();
  assert.equal(form.modelPath, "", "selection after dialog close must not update modelPath");
  assert.equal(inspectCalls, 0, "selection after dialog close must not start inspection");

  // Reopen, start pick, close and reopen before picker resolves -> stale session must be ignored
  open = true;
  form = renderForm();
  dialogDeferred = createDeferred<string | null>();
  const pick2 = form.pickFile("mmproj");

  open = false;
  renderForm();
  open = true;
  form = renderForm();

  dialogDeferred.resolve("/models/late-mmproj.gguf");
  await pick2;
  form = renderForm();
  assert.equal(form.mmprojPath, "", "selection from prior dialog session must not update reopened form");
  assert.equal(inspectCalls, 0);

  // Error returned after dialog closes must not set saveError
  dialogDeferred = createDeferred<string | null>();
  const pick3 = form.pickFile("model");
  open = false;
  renderForm();
  dialogDeferred.reject(new Error("picker cancelled late"));
  await pick3;
  form = renderForm();
  assert.equal(form.saveError, "", "picker error after close must not set saveError");
});

test("localLlamaApi.inspect forwards AbortSignal into transport request fetch", async (t) => {
  const originalWindow = (globalThis as Record<string, unknown>).window;
  const originalFetch = globalThis.fetch;

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/local-llama-api.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    define: {
      "import.meta.env": "{}",
    },
    plugins: [{
      name: "local-llama-api-signal-test",
      setup(builder) {
        builder.onResolve({ filter: /^(react|@tauri-apps\/api\/core)$/ }, (args) => ({
          path: args.path,
          namespace: "test",
        }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: "export const useEffect = () => {}; export const useSyncExternalStore = (_s, g) => g();" };
          }
          return { contents: "export const invoke = async () => undefined; export const isTauri = () => false;" };
        });
      },
    }],
  });

  const { localLlamaApi } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/local-llama-api.ts");

  let capturedSignal: AbortSignal | undefined;
  Object.assign(globalThis, {
    window: {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
    },
    fetch: async (_input: unknown, init?: RequestInit) => {
      capturedSignal = init?.signal ?? undefined;
      return new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => {
          reject(init.signal?.reason ?? new DOMException("Aborted", "AbortError"));
        }, { once: true });
      });
    },
  });

  t.after(() => {
    if (originalWindow === undefined) {
      Reflect.deleteProperty(globalThis, "window");
    } else {
      Object.assign(globalThis, { window: originalWindow });
    }
    globalThis.fetch = originalFetch;
  });

  const controller = new AbortController();
  const pending = localLlamaApi.inspect("/models/test.gguf", null, controller.signal);
  assert.ok(capturedSignal, "transport fetch must receive an AbortSignal");
  assert.equal(capturedSignal.aborted, false);

  controller.abort(new DOMException("Cancelled by user", "AbortError"));
  assert.equal(capturedSignal.aborted, true, "aborting caller controller must abort forwarded fetch signal");
  await assert.rejects(pending, /Cancelled by user|AbortError/);
});
