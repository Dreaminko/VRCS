import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { QwenModelRecord, QwenRuntimeStatus } from "../src/providers/types.ts";
import type { LocalLlamaModelsState } from "../src/settings/local-llama-api.ts";
import type { LocalTranslationStatus, Settings } from "../src/settings/types.ts";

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
    for (const child of node) findNodes(child, predicate, out);
    return out;
  }
  const vnode = node as VNode;
  if (predicate(vnode)) out.push(vnode);
  if (vnode.props && "children" in vnode.props) {
    findNodes(vnode.props.children, predicate, out);
  }
  return out;
}

function textContent(node: unknown): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textContent).join("");
  if (typeof node === "object" && "props" in node) {
    return textContent((node as VNode).props?.children);
  }
  return "";
}

function hasClass(vnode: VNode, className: string): boolean {
  const value = typeof vnode.props?.className === "string" ? vnode.props.className : "";
  return value.split(/\s+/).includes(className);
}

const sampleRuntime: QwenRuntimeStatus = {
  available: true,
  running: true,
  status: "ready",
  device: "cpu",
  device_name: null,
  fallback: null,
  gpu_devices: [],
  error: null,
  installation: {
    status: "installed",
    version: "b5000",
    installed_version: "b5000",
    update_available: false,
    progress: 1,
    downloaded_bytes: 1024,
    total_bytes: 1024,
    error: null,
  },
};

const sampleQwenModels: QwenModelRecord[] = [
  {
    id: "qwen3-asr-0.6b-q8_0",
    engine: "qwen_asr",
    repository: "Qwen/Qwen3-ASR-0.6B-GGUF",
    revision: "main",
    status: "installed",
    progress: 1,
    downloaded_bytes: 1024,
    total_bytes: 1024,
    error: null,
  },
];

const sampleCustomState: LocalLlamaModelsState = {
  runtime: {
    runtime_available: true,
    status: "not_loaded",
    active_model_id: null,
    device: "cpu",
    device_name: null,
    fallback: null,
    gpu_devices: [],
    error: null,
    installation: sampleRuntime.installation,
  },
  models: [],
};

const sampleTranslationStatus: LocalTranslationStatus = {
  model: {
    id: "plamo-3-translate-0.8b-q4_k_m",
    revision: "main",
    status: "not_downloaded",
    progress: 0,
    bytes: 512 * 1024 * 1024,
    sha256: "0".repeat(64),
    license: "PLaMo Community License",
    license_url: "https://example.com/license",
    downloaded_bytes: 0,
    total_bytes: 512 * 1024 * 1024,
    license_accepted: false,
    error: null,
  },
  runtime: {
    runtime_available: true,
    status: "not_loaded",
    model: "plamo-3-translate-0.8b-q4_k_m",
    device: "cpu",
    device_name: null,
    fallback: null,
    error: null,
  },
  license: {
    name: "PLaMo Community License",
    url: "https://example.com/license",
    attribution: "Attribution text",
  },
  languages: [],
};

async function bundleWithMocks<T>(
  t: test.TestContext,
  entryUrl: URL,
  globals: Record<string, unknown>,
  extraResolver?: (args: { path: string }) => { contents: string } | null,
): Promise<T> {
  const key = `localGateTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: globals });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(entryUrl)],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "local-gate-test-mocks",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core|@tauri-apps\/plugin-dialog)$|\/providers\/api$|\/local-llama-api$|\/local-translation-api$|\/local-gpu$|\/useApiProfileCatalog$|ConfirmDialog$|Popconfirm$|CustomLocalModelDialog$|ModelDirectorySetting$|ManagedQwenSettings$|SettingsControls$/,
          },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (extraResolver) {
            const custom = extraResolver(args);
            if (custom) return custom;
          }
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useMemo, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k) => k; export const useTranslation = () => ({ t, i18n: { resolvedLanguage: 'en-US', language: 'en-US' } });" };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowRight = icon("ArrowRight");
                export const AudioLines = icon("AudioLines");
                export const Box = icon("Box");
                export const Cpu = icon("Cpu");
                export const Download = icon("Download");
                export const FlaskConical = icon("FlaskConical");
                export const FolderOpen = icon("FolderOpen");
                export const Image = icon("Image");
                export const Info = icon("Info");
                export const Languages = icon("Languages");
                export const LoaderCircle = icon("LoaderCircle");
                export const Pencil = icon("Pencil");
                export const Play = icon("Play");
                export const Plus = icon("Plus");
                export const RefreshCw = icon("RefreshCw");
                export const Square = icon("Square");
                export const Trash2 = icon("Trash2");
                export const TriangleAlert = icon("TriangleAlert");
                export const X = icon("X");
              `,
            };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: "export const invoke = async () => undefined; export const isTauri = () => false;" };
          }
          if (args.path === "@tauri-apps/plugin-dialog") {
            return { contents: "export const open = async () => null;" };
          }
          if (args.path.endsWith("/providers/api")) {
            return { contents: `export const providersApi = globalThis.${key}.providersApi ?? {};` };
          }
          if (args.path.endsWith("/local-llama-api")) {
            return {
              contents: `
                export const localLlamaApi = globalThis.${key}.localLlamaApi ?? {};
                export const refreshLocalLlamaModels = async () => undefined;
                export const splitLocalPath = (full) => ({ full, dir: "", file: full });
                export const isDedicatedTranslationProtocol = (protocol) => Boolean(protocol && protocol !== "standard_chat");
              `,
            };
          }
          if (args.path.endsWith("/local-translation-api")) {
            return { contents: `export const localTranslationApi = globalThis.${key}.localTranslationApi ?? {};` };
          }
          if (args.path.endsWith("/local-gpu")) {
            return {
              contents: `
                export const FOLLOW_GLOBAL_GPU_VALUE = "__follow_global__";
                export const loadLocalGpuInventory = async () => ({ vulkan: [], directml: [] });
                export const notifyLocalRuntimeAvailable = () => undefined;
                export const resetLocalGpuInventory = () => undefined;
                export const useLocalGpuInventory = () => ({ inventory: { vulkan: [], directml: [] }, loading: false, refresh: async () => undefined });
                export const buildGpuSelectOptions = () => [];
                export const localGpuBackendLabel = () => "GPU";
              `,
            };
          }
          if (args.path.endsWith("/useApiProfileCatalog")) {
            return { contents: "export const refreshApiProfileCatalog = async () => undefined;" };
          }
          return {
            contents: `
              export const ConfirmDialog = () => null;
              export const Popconfirm = () => null;
              export const CustomLocalModelDialog = () => null;
              export const ModelDirectorySetting = () => null;
              export const QwenRuntimePanel = () => null;
              export const Select = () => null;
            `,
          };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<T>;
}

test("LocalPanelStatusGate transitions between loading, error with retry, and ready", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());
  const { LocalPanelStatusGate } = await bundleWithMocks<
    typeof import("../src/settings/shared/LocalPanelStatusGate.tsx")
  >(t, new URL("../src/settings/shared/LocalPanelStatusGate.tsx", import.meta.url), {
    hooks: runner.hooks,
  });

  // Loading state
  const loadingTree = expandTree(
    LocalPanelStatusGate({
      ready: false,
      loading: true,
      error: "",
      checkingLabel: "Checking models...",
      onRetry: () => undefined,
      children: { type: "div", props: { className: "model-list" } } as unknown as React.ReactNode,
    }),
  );
  const pendingNodes = findNodes(loadingTree, (n) => hasClass(n, "model-list-pending"));
  assert.equal(pendingNodes.length, 1);
  assert.equal(pendingNodes[0].props.role, "status");
  assert.ok(hasClass(pendingNodes[0], "is-loading"), "pending state should have is-loading class when loading");
  assert.equal(textContent(pendingNodes[0]), "Checking models...");
  assert.equal(findNodes(loadingTree, (n) => hasClass(n, "model-list-error")).length, 0);

  // Error state
  let retries = 0;
  const errorTree = expandTree(
    LocalPanelStatusGate({
      ready: false,
      loading: false,
      error: "Core unreachable",
      checkingLabel: "Checking models...",
      disabled: false,
      onRetry: () => { retries += 1; },
      children: { type: "div", props: { className: "model-list" } } as unknown as React.ReactNode,
    }),
  );
  assert.equal(findNodes(errorTree, (n) => hasClass(n, "model-list-pending")).length, 0);
  const errorCards = findNodes(errorTree, (n) => hasClass(n, "model-list-error"));
  assert.equal(errorCards.length, 1);
  const alerts = findNodes(errorTree, (n) => hasClass(n, "inline-alert"));
  assert.equal(alerts.length, 1);
  assert.equal(alerts[0].props.role, "alert");
  assert.ok(textContent(alerts[0]).includes("Core unreachable"));
  const buttons = findNodes(errorTree, (n) => n.type === "button");
  assert.equal(buttons.length, 1);
  assert.equal(buttons[0].props.disabled, false);
  assert.ok(textContent(buttons[0]).includes("common.retry"));
  (buttons[0].props.onClick as () => void)();
  assert.equal(retries, 1);

  // Disabled retry button
  const disabledErrorTree = expandTree(
    LocalPanelStatusGate({
      ready: false,
      loading: false,
      error: "Core unreachable",
      checkingLabel: "Checking models...",
      disabled: true,
      onRetry: () => undefined,
      children: null,
    }),
  );
  const disabledButtons = findNodes(disabledErrorTree, (n) => n.type === "button");
  assert.equal(disabledButtons[0].props.disabled, true);

  // Ready state renders children
  const readyTree = expandTree(
    LocalPanelStatusGate({
      ready: true,
      loading: false,
      error: "Later refresh error",
      checkingLabel: "Checking models...",
      onRetry: () => undefined,
      children: { type: "div", props: { className: "model-list" } } as unknown as React.ReactNode,
    }),
  );
  assert.equal(findNodes(readyTree, (n) => hasClass(n, "model-list")).length, 1);
  assert.equal(findNodes(readyTree, (n) => hasClass(n, "model-list-error")).length, 0);
});

test("useLocalPanelStatus guards stale requests, deduplicates retry, and preserves data on refresh error", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());
  const { useLocalPanelStatus } = await bundleWithMocks<
    typeof import("../src/settings/shared/useLocalPanelStatus.ts")
  >(t, new URL("../src/settings/shared/useLocalPanelStatus.ts", import.meta.url), {
    hooks: runner.hooks,
  });

  const pendingQueue: Array<Deferred<string>> = [];
  let calls = 0;
  const fetcher = () => {
    calls += 1;
    const deferred = createDeferred<string>();
    pendingQueue.push(deferred);
    return deferred.promise;
  };

  const renderHook = () => runner.render(() =>
    useLocalPanelStatus<string>({
      fetcher,
      formatError: (reason) => `err:${reason instanceof Error ? reason.message : String(reason)}`,
    }),
  );

  let state = renderHook();
  assert.equal(state.loading, true);
  assert.equal(state.data, null);

  // Initial load fails
  const firstLoad = state.load();
  pendingQueue.shift()!.reject(new Error("offline"));
  assert.equal(await firstLoad, null);
  state = renderHook();
  assert.equal(state.loading, false);
  assert.equal(state.data, null);
  assert.equal(state.error, "err:offline");

  // Retry deduplicates while in flight
  const retryA = state.retry();
  const retryB = state.retry();
  assert.equal(calls, 2, "duplicate retry while in-flight must not start a second request");
  state = renderHook();
  assert.equal(state.loading, true);

  pendingQueue.shift()!.resolve("loaded-v1");
  assert.equal(await retryA, "loaded-v1");
  assert.equal(await retryB, "loaded-v1");
  state = renderHook();
  assert.equal(state.loading, false);
  assert.equal(state.data, "loaded-v1");
  assert.equal(state.error, "");

  // Stale request guard: older request finishes after newer request
  const older = state.load();
  const olderDeferred = pendingQueue.shift()!;
  const newer = state.load();
  const newerDeferred = pendingQueue.shift()!;
  newerDeferred.resolve("loaded-v2");
  await newer;
  olderDeferred.reject(new Error("stale-failure"));
  await older;
  state = renderHook();
  assert.equal(state.data, "loaded-v2");
  assert.equal(state.error, "");
  assert.equal(state.loading, false);

  // Post-load refresh failure preserves existing data
  const refresh = state.load();
  pendingQueue.shift()!.reject(new Error("transient"));
  await refresh;
  state = renderHook();
  assert.equal(state.data, "loaded-v2");
  assert.equal(state.error, "err:transient");
  assert.equal(state.loading, false);
});

test("useAsrModels exposes loading and retry recovery, clears qwenMessage on success, and preserves loaded state on later failure", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let modelsCalls = 0;
  let runtimeCalls = 0;
  let nextModels: Deferred<QwenModelRecord[]> | null = null;
  let nextRuntime: Deferred<QwenRuntimeStatus> | null = null;

  const { useAsrModels } = await bundleWithMocks<
    typeof import("../src/settings/hooks/useAsrModels.ts")
  >(t, new URL("../src/settings/hooks/useAsrModels.ts", import.meta.url), {
    hooks: runner.hooks,
    providersApi: {
      qwenModels: () => {
        modelsCalls += 1;
        return nextModels ? nextModels.promise : Promise.resolve(sampleQwenModels);
      },
      qwenRuntime: () => {
        runtimeCalls += 1;
        return nextRuntime ? nextRuntime.promise : Promise.resolve(sampleRuntime);
      },
      downloadQwenModel: async () => undefined,
      downloadQwenRuntime: async () => undefined,
      cancelQwenRuntimeDownload: async () => undefined,
      cancelQwenDownload: async () => undefined,
      verifyQwenModel: async () => undefined,
      deleteQwenModel: async () => undefined,
    },
  });

  const settings = {
    storage: { model_directory: "/models" },
    asr: { backend: "qwen_local_managed", active_profile_id: null, service_settings: {}, managed_qwen: { package_id: "qwen3-asr-0.6b-q8_0" } },
    vad: { silence_seconds: 0.5 },
  } as unknown as Settings;

  const onModelsChanged = async () => undefined;
  const draftController = {
    draft: settings,
    saveState: "idle",
    getCurrent: () => settings,
    applySettings: () => undefined,
  } as never;

  const renderAsr = (active = true) => runner.render(() =>
    useAsrModels({
      active,
      settings,
      onModelsChanged,
      draftController,
      apiProfiles: [],
      providerDefinitions: [],
    }),
  );

  // Initial mount fails
  nextModels = createDeferred<QwenModelRecord[]>();
  nextRuntime = createDeferred<QwenRuntimeStatus>();
  let asr = renderAsr(true);
  assert.equal(asr.qwenModelsLoading, true);
  assert.equal(modelsCalls, 1);
  assert.equal(runtimeCalls, 1);

  nextRuntime.reject(new Error("runtime down"));
  nextModels.resolve(sampleQwenModels);
  await flushMicrotasks();

  asr = renderAsr(true);
  assert.equal(asr.qwenModelsLoading, false);
  assert.equal(asr.qwenModelsReady, false);
  assert.ok(asr.qwenMessage.length > 0, "qwenMessage should record error");

  // Retry while in flight deduplicates and then recovers
  nextModels = createDeferred<QwenModelRecord[]>();
  nextRuntime = createDeferred<QwenRuntimeStatus>();
  const r1 = asr.retryQwenModels();
  const r2 = asr.retryQwenModels();
  assert.equal(modelsCalls, 2, "duplicate retryQwenModels while loading should not refetch");
  asr = renderAsr(true);
  assert.equal(asr.qwenModelsLoading, true);

  nextModels.resolve(sampleQwenModels);
  nextRuntime.resolve(sampleRuntime);
  await Promise.all([r1, r2]);
  await flushMicrotasks();

  asr = renderAsr(true);
  assert.equal(asr.qwenModelsLoading, false);
  assert.equal(asr.qwenModelsReady, true);
  assert.equal(asr.qwenMessage, "", "qwenMessage must clear on successful fetch");
  assert.equal(asr.qwenModels.length, 1);
  assert.equal(asr.qwenRuntime?.available, true);

  // Subsequent refresh failure preserves loaded models, runtime, and ready=true
  nextModels = createDeferred<QwenModelRecord[]>();
  nextRuntime = createDeferred<QwenRuntimeStatus>();
  const r3 = asr.retryQwenModels();
  nextModels.reject(new Error("temporary blip"));
  nextRuntime.resolve(sampleRuntime);
  await r3;
  await flushMicrotasks();

  asr = renderAsr(true);
  assert.equal(asr.qwenModelsLoading, false);
  assert.equal(asr.qwenModelsReady, true, "previously loaded state must stay ready on refresh failure");
  assert.equal(asr.qwenModels.length, 1);
  assert.equal(asr.qwenRuntime?.available, true);
  assert.ok(asr.qwenMessage.length > 0);
});

test("CustomLocalModelsPanel recovers from initial status failure via Retry and avoids duplicate error alerts", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let statusCalls = 0;
  let pending: Deferred<LocalLlamaModelsState> | null = null;
  const { CustomLocalModelsPanel } = await bundleWithMocks<
    typeof import("../src/settings/local-llama/CustomLocalModelsPanel.tsx")
  >(t, new URL("../src/settings/local-llama/CustomLocalModelsPanel.tsx", import.meta.url), {
    hooks: runner.hooks,
    localLlamaApi: {
      status: () => {
        statusCalls += 1;
        return pending ? pending.promise : Promise.resolve(sampleCustomState);
      },
      unloadModel: async () => sampleCustomState,
      loadModel: async () => sampleCustomState,
      testModel: async () => ({ latency_ms: 10, device: "cpu", device_name: null, output_preview: "OK" }),
      deleteModel: async () => ({ state: sampleCustomState }),
    },
  });

  const renderPanel = () => expandTree(
    runner.render(() => CustomLocalModelsPanel({ locale: "en-US", disabled: false })),
  );

  // Initial mount: loading
  pending = createDeferred<LocalLlamaModelsState>();
  let tree = renderPanel();
  assert.equal(statusCalls, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 1);

  // Initial load rejects: spinner hides, single error alert + Retry button
  pending.reject(new Error("llama core down"));
  await flushMicrotasks();
  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 1, "must not duplicate error alert");

  // Click Retry -> loading spinner returns, duplicate click ignored, resolves to .model-list
  pending = createDeferred<LocalLlamaModelsState>();
  const retryButton = findNodes(tree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(retryButton, "Retry button must be present");
  (retryButton.props.onClick as () => void)();
  (retryButton.props.onClick as () => void)();
  assert.equal(statusCalls, 2, "duplicate retry clicks while loading must not fire duplicate requests");

  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending") && hasClass(n, "is-loading")).length, 1);

  pending.resolve(sampleCustomState);
  await flushMicrotasks();
  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 0);
});

test("LocalTranslationPanel recovers from initial status failure via Retry and avoids duplicate error alerts", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let statusCalls = 0;
  let pending: Deferred<LocalTranslationStatus> | null = null;
  const { LocalTranslationPanel } = await bundleWithMocks<
    typeof import("../src/settings/translation/LocalTranslationPanel.tsx")
  >(t, new URL("../src/settings/translation/LocalTranslationPanel.tsx", import.meta.url), {
    hooks: runner.hooks,
    localTranslationApi: {
      status: () => {
        statusCalls += 1;
        return pending ? pending.promise : Promise.resolve(sampleTranslationStatus);
      },
      download: async () => undefined,
      cancel: async () => undefined,
      delete: async () => undefined,
    },
  });

  const renderPanel = () => expandTree(
    runner.render(() => LocalTranslationPanel({ locale: "en-US", disabled: false })),
  );

  pending = createDeferred<LocalTranslationStatus>();
  let tree = renderPanel();
  assert.equal(statusCalls, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 1);

  pending.reject(new Error("translation core down"));
  await flushMicrotasks();
  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 1, "must not duplicate error alert");

  pending = createDeferred<LocalTranslationStatus>();
  const retryButton = findNodes(tree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(retryButton, "Retry button must be present");
  (retryButton.props.onClick as () => void)();
  (retryButton.props.onClick as () => void)();
  assert.equal(statusCalls, 2);

  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending") && hasClass(n, "is-loading")).length, 1);

  pending.resolve(sampleTranslationStatus);
  await flushMicrotasks();
  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 0);
});

test("LlamaRuntimePanel and ModelManagerPanel render loading, single error+retry, and preserve loaded list on later error", async (t) => {
  const runnerA = createHookRunner();
  const runnerB = createHookRunner();
  t.after(() => {
    runnerA.unmount();
    runnerB.unmount();
  });

  const { LlamaRuntimePanel } = await bundleWithMocks<
    typeof import("../src/settings/local-llama/LlamaRuntimePanel.tsx")
  >(t, new URL("../src/settings/local-llama/LlamaRuntimePanel.tsx", import.meta.url), {
    hooks: runnerA.hooks,
  });
  const { ModelManagerPanel } = await bundleWithMocks<
    typeof import("../src/settings/recognition/ModelManagerPanel.tsx")
  >(t, new URL("../src/settings/recognition/ModelManagerPanel.tsx", import.meta.url), {
    hooks: runnerB.hooks,
  });

  // LlamaRuntimePanel: error -> retry -> loaded -> post-load error
  let runtimeRetries = 0;
  const llamaErrorTree = expandTree(
    runnerA.render(() =>
      LlamaRuntimePanel({
        runtime: null,
        loading: false,
        error: "Runtime unreachable",
        onRetry: () => { runtimeRetries += 1; },
        locale: "en-US",
        disabled: false,
        onDownload: async () => undefined,
        onCancelDownload: async () => undefined,
      }),
    ),
  );
  assert.equal(findNodes(llamaErrorTree, (n) => hasClass(n, "model-list-pending")).length, 0);
  assert.equal(findNodes(llamaErrorTree, (n) => hasClass(n, "inline-alert")).length, 1);
  const llamaRetryBtn = findNodes(llamaErrorTree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(llamaRetryBtn);
  (llamaRetryBtn.props.onClick as () => void)();
  assert.equal(runtimeRetries, 1);

  const llamaLoadedWithErrorTree = expandTree(
    runnerA.render(() =>
      LlamaRuntimePanel({
        runtime: sampleRuntime,
        loading: false,
        error: "Background refresh failed",
        onRetry: () => undefined,
        locale: "en-US",
        disabled: false,
        onDownload: async () => undefined,
        onCancelDownload: async () => undefined,
      }),
    ),
  );
  assert.equal(findNodes(llamaLoadedWithErrorTree, (n) => hasClass(n, "model-list")).length, 1);
  assert.equal(findNodes(llamaLoadedWithErrorTree, (n) => hasClass(n, "inline-alert")).length, 1);

  // ModelManagerPanel: error (single alert) -> loading -> loaded with post-load error
  let modelRetries = 0;
  const modelErrorTree = expandTree(
    runnerB.render(() =>
      ModelManagerPanel({
        locale: "en-US",
        disabled: false,
        qwen: {
          models: [],
          ready: false,
          loading: false,
          message: "Qwen status failed",
          selectedId: null,
          onRetry: () => { modelRetries += 1; },
          onDownload: async () => undefined,
          onCancel: async () => undefined,
          onRemove: async () => undefined,
        },
        directoryText: "/models",
        saveState: "idle",
        onSetDirectoryText: () => undefined,
        onUpdateDirectory: () => undefined,
        onChooseDirectory: async () => undefined,
      }),
    ),
  );
  assert.equal(findNodes(modelErrorTree, (n) => hasClass(n, "model-list-pending")).length, 0);
  assert.equal(findNodes(modelErrorTree, (n) => hasClass(n, "inline-alert")).length, 1, "must not render duplicate bottom alert");
  const modelRetryBtn = findNodes(modelErrorTree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(modelRetryBtn);
  (modelRetryBtn.props.onClick as () => void)();
  assert.equal(modelRetries, 1);

  const modelLoadedWithErrorTree = expandTree(
    runnerB.render(() =>
      ModelManagerPanel({
        locale: "en-US",
        disabled: false,
        qwen: {
          models: sampleQwenModels,
          ready: true,
          loading: false,
          message: "Refresh failed",
          selectedId: "qwen3-asr-0.6b-q8_0",
          onRetry: () => undefined,
          onDownload: async () => undefined,
          onCancel: async () => undefined,
          onRemove: async () => undefined,
        },
        directoryText: "/models",
        saveState: "idle",
        onSetDirectoryText: () => undefined,
        onUpdateDirectory: () => undefined,
        onChooseDirectory: async () => undefined,
      }),
    ),
  );
  assert.equal(findNodes(modelLoadedWithErrorTree, (n) => hasClass(n, "model-list")).length, 1);
  assert.equal(findNodes(modelLoadedWithErrorTree, (n) => hasClass(n, "inline-alert")).length, 1);
});
