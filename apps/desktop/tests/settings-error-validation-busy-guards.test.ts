import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import { ApiError } from "../src/shared/protocol/api-error.ts";
import type { QwenModelRecord, ProviderDefinition } from "../src/providers/types.ts";
import type { ApiProfileEditorDraft } from "../src/providers/api-profile-draft.ts";
import type { VrOcrModelStatus } from "../src/integrations/types.ts";
import type { GlossarySource, LocalTranslationStatus, Settings } from "../src/settings/types.ts";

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

function flushMicrotasks(turns = 10): Promise<void> {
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
    useEffectEvent<T extends (...args: never[]) => unknown>(callback: T): T {
      const ref = hooks.useRef(callback) as { current: T };
      ref.current = callback;
      return hooks.useCallback(((...args: never[]) => ref.current(...args)) as T, []);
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

function installMinimalDocument(t: test.TestContext) {
  const originalDocument = (globalThis as Record<string, unknown>).document;
  const originalWindow = (globalThis as Record<string, unknown>).window;
  Object.assign(globalThis, {
    document: {
      hidden: false,
      addEventListener() {},
      removeEventListener() {},
      body: { appendChild() {} },
      createElement() {
        return { href: "", download: "", click() {}, remove() {} };
      },
    },
    window: {
      setTimeout,
      clearTimeout,
    },
  });
  t.after(() => {
    if (originalDocument === undefined) Reflect.deleteProperty(globalThis, "document");
    else Object.assign(globalThis, { document: originalDocument });
    if (originalWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else Object.assign(globalThis, { window: originalWindow });
  });
}

async function bundleComponent<T>(
  t: test.TestContext,
  entryUrl: URL,
  globals: Record<string, unknown>,
  extraResolver?: (args: { path: string }) => { contents: string } | null,
): Promise<T> {
  const key = `settingsFixTest${Math.random().toString(36).slice(2)}`;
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
      name: "settings-fix-test-mocks",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core)$|\/core-client\/transport$|\/core-client\/capabilities$|\/core-client\/useCoreEventStream$|\/integrations\/api$|\/providers\/api$|\/providers\/useApiProfileCatalog$|\/local-translation-api$|\/local-gpu$|\/glossary\/api$|^\.\/api$|ConfirmDialog$|Popconfirm$|SettingsDisclosure$|SettingsControls$|use-confirm-action$|GlossaryDialogs$|ModelDirectorySetting$|ManagedQwenSettings$|MicrophoneLevelSetting$|OtherVoiceLevelSetting$|VrchatChatboxSettings$|VrchatRoomContextSettings$|PlayerAudioSettings$|OscInboundSettingsCard$|UniTextSettingsCard$|AnkiSettingsSection$|VrcxIntegrationSettingsCard$|LanServerSettingsCard$|LanDisplaySettingsCard$|ExternalApiSettingsCard$|McpSettingsCard$|ApiProfileEditor$|SettingsDialog$|AlibabaQuotaHelp$|ProviderIconBadge$|ApiCapabilitySelector$/,
          },
          (args) => {
            if (extraResolver?.(args)) return { path: args.path, namespace: "mock" };
            // Allow the actual component under test if it matches one of the suffix filters
            if (args.kind === "entry-point") return null;
            return { path: args.path, namespace: "mock" };
          },
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (extraResolver) {
            const custom = extraResolver(args);
            if (custom) return custom;
          }
          if (args.path === "react") {
            return {
              contents: `
                export const { useState, useRef, useMemo, useCallback, useEffect, useEffectEvent } = globalThis.${key}.hooks;
                export const useLayoutEffect = useEffect;
                export const useSyncExternalStore = (_sub, getSnap) => getSnap();
                export const createElement = (type, props, ...children) => ({ type, props: { ...props, children } });
                export const memo = (fn) => fn;
                export const useId = () => "test-id";
              `,
            };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `
                const customT = globalThis.${key}.t;
                const t = customT ?? ((k, opts) => (opts && opts.defaultValue ? opts.defaultValue : k));
                export const useTranslation = () => ({ t, i18n: { resolvedLanguage: "en-US", language: "en-US" } });
              `,
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowDown = icon("ArrowDown");
                export const ArrowRight = icon("ArrowRight");
                export const ArrowUp = icon("ArrowUp");
                export const AudioLines = icon("AudioLines");
                export const Check = icon("Check");
                export const ChevronDown = icon("ChevronDown");
                export const ChevronUp = icon("ChevronUp");
                export const ChevronsDownUp = icon("ChevronsDownUp");
                export const ChevronsUpDown = icon("ChevronsUpDown");
                export const Cloud = icon("Cloud");
                export const Copy = icon("Copy");
                export const Download = icon("Download");
                export const Eye = icon("Eye");
                export const FlaskConical = icon("FlaskConical");
                export const Info = icon("Info");
                export const KeyRound = icon("KeyRound");
                export const Languages = icon("Languages");
                export const Layers = icon("Layers");
                export const Link = icon("Link");
                export const Link2 = icon("Link2");
                export const Mic = icon("Mic");
                export const MonitorSmartphone = icon("MonitorSmartphone");
                export const Pencil = icon("Pencil");
                export const Plug = icon("Plug");
                export const Plus = icon("Plus");
                export const RadioTower = icon("RadioTower");
                export const RefreshCw = icon("RefreshCw");
                export const RotateCcw = icon("RotateCcw");
                export const Save = icon("Save");
                export const ScanText = icon("ScanText");
                export const Send = icon("Send");
                export const Server = icon("Server");
                export const ShieldCheck = icon("ShieldCheck");
                export const Sparkles = icon("Sparkles");
                export const Square = icon("Square");
                export const Trash2 = icon("Trash2");
                export const TriangleAlert = icon("TriangleAlert");
                export const Volume2 = icon("Volume2");
                export const Webhook = icon("Webhook");
                export const X = icon("X");
              `,
            };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: `export const invoke = globalThis.${key}.invoke ?? (async () => undefined); export const isTauri = globalThis.${key}.isTauri ?? (() => false);` };
          }
          if (args.path.endsWith("/core-client/transport")) {
            return { contents: `export const request = (...a) => globalThis.${key}.request(...a);` };
          }
          if (args.path.endsWith("/core-client/capabilities")) {
            return {
              contents: `
                export const CapabilityNotice = () => null;
                export const usePlatformCapabilities = () => ({
                  core: {
                    credentials: { supported: true, available: true },
                    audio: {
                      system_output: { supported: true, available: true },
                      application_output: { supported: true, available: true },
                      player_audio: { supported: true, available: true },
                      microphone: { supported: true, available: true },
                    },
                    chatbox: { network_receive: { supported: true, available: true } },
                  },
                });
              `,
            };
          }
          if (args.path.endsWith("/core-client/useCoreEventStream")) {
            return {
              contents: `
                export const subscribeCoreGlossaryStatusesUpdated = () => () => undefined;
                export const subscribeCoreLanDisplayClientsUpdated = () => () => undefined;
                export const subscribeCoreStreamResync = () => () => undefined;
              `,
            };
          }
          if (args.path.endsWith("/integrations/api")) {
            return { contents: `export const integrationsApi = globalThis.${key}.integrationsApi ?? {};` };
          }
          if (args.path.endsWith("/providers/api")) {
            return { contents: `export const providersApi = globalThis.${key}.providersApi ?? {};` };
          }
          if (args.path.endsWith("/providers/useApiProfileCatalog")) {
            return {
              contents: `
                export const useApiProfileCatalog = () => globalThis.${key}.catalogState();
                export const refreshApiProfileCatalog = (...a) => globalThis.${key}.refreshApiProfileCatalog(...a);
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
          if (args.path.endsWith("/glossary/api") || args.path === "./api") {
            return { contents: `export const glossaryApi = globalThis.${key}.glossaryApi ?? {};` };
          }
          if (args.path.endsWith("ConfirmDialog")) {
            return {
              contents: `export const ConfirmDialog = (props) => ({ type: "ConfirmDialog", props });`,
            };
          }
          if (args.path.endsWith("Popconfirm")) {
            return {
              contents: `export const Popconfirm = (props) => ({ type: "Popconfirm", props });`,
            };
          }
          if (args.path.endsWith("SettingsDisclosure")) {
            return {
              contents: `export const SettingsDisclosure = ({ open, children }) => (open ? children : null);`,
            };
          }
          if (args.path.endsWith("SettingsControls")) {
            return {
              contents: `
                export const PreferenceToggle = () => null;
                export const Select = () => null;
                export const NumericStepperInput = () => null;
                export const DeviceGroup = () => null;
              `,
            };
          }
          if (args.path.endsWith("use-confirm-action")) {
            return { contents: `export const useConfirmAction = () => ({ confirm: () => undefined, dialog: null });` };
          }
          return {
            contents: `
              export const ALIBABA_FREE_TIER_ERROR = "alibaba_free_tier";
              export const AlibabaQuotaHelp = () => null;
              export const ApiCapabilitySelector = () => null;
              export const ApiProfileEditor = () => null;
              export const API_CAPABILITY_ICONS = {};
              export const AnkiSettingsSection = () => null;
              export const DEFAULT_LAN_DISPLAY_SETTINGS = { enabled: false, host: "0.0.0.0", port: 8770, require_auth: true, allow_private_networks_only: true, show_partials: true, show_translation_partials: true, include_speaker: true, include_microphone: true, include_chatbox: true, history_limit: 100, permissions: { allow_chatbox_send: true, allow_translation_control: true } };
              export const DEFAULT_LAN_SERVER_SETTINGS = { enabled: false, host: "0.0.0.0", port: 8769, node_name: "", mdns_enabled: false, private_only: true, exports: {} };
              export const DEFAULT_MCP_SETTINGS = { enabled: false, host: "127.0.0.1", port: 8768, require_token: true, permissions: {} };
              export const DEFAULT_PLAYER_AUDIO = { enabled: false };
              export const ExternalApiSettingsCard = () => null;
              export const LanDisplaySettingsCard = () => null;
              export const LanServerSettingsCard = () => null;
              export const LocalGlossaryDialog = () => null;
              export const McpSettingsCard = () => null;
              export const MicrophoneLevelSetting = () => null;
              export const ModelDirectorySetting = () => null;
              export const OscInboundSettingsCard = () => null;
              export const OtherVoiceLevelSetting = () => null;
              export const PlayerAudioSettings = () => null;
              export const ProviderIconBadge = () => null;
              export const QwenRuntimePanel = () => null;
              export const SettingsDialog = () => null;
              export const SubscriptionGlossaryDialog = () => null;
              export const SubscriptionPreviewDialog = () => null;
              export const UniTextSettingsCard = () => null;
              export const VrchatChatboxSettings = () => null;
              export const VrchatRoomContextSettings = () => null;
              export const VrcxIntegrationSettingsCard = () => null;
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

test("Requirement 1: OcrModelManagerPanel hides loading on initial failure and Retry re-fetches /api/ocr/models without download()", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());
  installMinimalDocument(t);

  const calls: string[] = [];
  let pending: Deferred<VrOcrModelStatus> = createDeferred<VrOcrModelStatus>();
  const { OcrModelManagerPanel } = await bundleComponent<
    typeof import("../src/settings/ocr/OcrModelManagerPanel.tsx")
  >(t, new URL("../src/settings/ocr/OcrModelManagerPanel.tsx", import.meta.url), {
    hooks: runner.hooks,
    request: (path: string) => {
      calls.push(path);
      return pending.promise;
    },
  });

  const renderPanel = () => expandTree(
    runner.render(() => OcrModelManagerPanel({ locale: "en-US", disabled: false })),
  );

  // Initial mount: loading
  let tree = renderPanel();
  assert.deepEqual(calls, ["/api/ocr/models"]);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 1);

  // Initial fetch fails -> shows only error alert + Retry button, no common.loading
  pending.reject(new Error("backend unreachable"));
  await flushMicrotasks();
  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 1);
  assert.ok(!textContent(tree).includes("common.loading"), "must not render common.loading on error");

  // Click Retry -> re-fetches /api/ocr/models (not /download) and deduplicates rapid clicks
  pending = createDeferred<VrOcrModelStatus>();
  const retryBtn = findNodes(tree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(retryBtn, "Retry button must be present");
  (retryBtn.props.onClick as () => void)();
  (retryBtn.props.onClick as () => void)();
  assert.deepEqual(calls, ["/api/ocr/models", "/api/ocr/models"], "Retry must re-fetch status once without calling download()");

  pending.resolve({
    state: "ready",
    downloaded_bytes: 1024,
    total_bytes: 1024,
    error: null,
  } as VrOcrModelStatus);
  await flushMicrotasks();
  tree = renderPanel();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 0);
});

test("Requirement 2: ApiManagementSettingsSection renders catalog error with Retry and disables Add profile until providerDefinitions loads", async (t) => {
  installMinimalDocument(t);
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let catalog = {
    profiles: [] as unknown[],
    providerDefinitions: [] as ProviderDefinition[],
    loading: false,
    error: new Error("catalog offline") as unknown,
  };
  const refreshCalls: boolean[] = [];

  const { ApiManagementSettingsSection } = await bundleComponent<
    typeof import("../src/settings/sections/ApiManagementSettingsSection.tsx")
  >(t, new URL("../src/settings/sections/ApiManagementSettingsSection.tsx", import.meta.url), {
    hooks: runner.hooks,
    catalogState: () => catalog,
    refreshApiProfileCatalog: async (force = false) => {
      refreshCalls.push(force);
    },
    integrationsApi: {
      discoverLanServers: async () => [],
    },
  });

  const baseSettings = {
    translation: { mode: "disabled" },
    asr: { backend: "qwen_local_managed" },
    lan_server: { enabled: false },
  } as unknown as Settings;

  const renderSection = () => expandTree(
    runner.render(() =>
      ApiManagementSettingsSection({
        settings: baseSettings,
        onRefreshSettings: async () => undefined,
        onOpenRecognition: () => undefined,
      }),
    ),
  );

  // Catalog load failure: shows error + Retry, hides empty state, disables Add profile
  let tree = renderSection();
  const addButton = findNodes(tree, (n) => n.type === "button" && hasClass(n, "api-add-button"))[0];
  assert.equal(addButton.props.disabled, true, "Add profile must be disabled when providerDefinitions is empty");
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "api-profile-empty")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 1, "must not duplicate catalog error alert");

  const retryBtn = findNodes(tree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(retryBtn, "Retry button must be rendered on catalog error");
  (retryBtn.props.onClick as () => void)();
  assert.deepEqual(refreshCalls, [true], "Retry must call refreshApiProfileCatalog(true)");

  // Once providerDefinitions loads, Add profile becomes enabled
  catalog = {
    profiles: [],
    providerDefinitions: [{
      id: "openai",
      display_name: "OpenAI",
      category: "cloud_provider",
      connection: {
        base_url: { mode: "fixed", default: "https://api.openai.com/v1" },
        fields: [],
        auth_modes: ["bearer"],
        default_auth_mode: "bearer",
      },
      capabilities: {
        speech_to_text: false,
        text_translation: true,
        text_generation: true,
        image_understanding: false,
        requires_api_key: true,
      },
    } as unknown as ProviderDefinition],
    loading: false,
    error: null,
  };
  tree = renderSection();
  const enabledAddButton = findNodes(tree, (n) => n.type === "button" && hasClass(n, "api-add-button"))[0];
  assert.equal(enabledAddButton.props.disabled, false, "Add profile must be enabled once providerDefinitions loads");
});

test("Requirements 3 & 4: ExternalApiSettingsCard and McpSettingsCard show inline blur validation errors and token copy feedback", async (t) => {
  installMinimalDocument(t);
  const originalClipboard = navigator.clipboard;
  let clipboardImpl: (value: string) => Promise<void> = async () => undefined;
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: (value: string) => clipboardImpl(value) },
  });
  t.after(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: originalClipboard,
    });
  });

  // 1. ExternalApiSettingsCard
  const runnerExt = createHookRunner();
  t.after(() => runnerExt.unmount());
  const extPatches: unknown[] = [];
  const { ExternalApiSettingsCard } = await bundleComponent<
    typeof import("../src/settings/system/ExternalApiSettingsCard.tsx")
  >(t, new URL("../src/settings/system/ExternalApiSettingsCard.tsx", import.meta.url), {
    hooks: runnerExt.hooks,
    integrationsApi: {
      externalApiTokenStatus: async () => ({ configured: false, stored_configured: false, environment_override: false, storage_available: true, reason_code: null, source: "none" }),
      externalApiRuntimeStatus: async () => ({ state: "running", address: "127.0.0.1:8767", error: null }),
      saveExternalApiToken: async () => ({ configured: true, stored_configured: true, environment_override: false, storage_available: true, reason_code: null, source: "credential_manager" }),
      deleteExternalApiToken: async () => ({ configured: false, stored_configured: false, environment_override: false, storage_available: true, reason_code: null, source: "none" }),
    },
  });

  const renderExt = () => expandTree(
    runnerExt.render(() => ExternalApiSettingsCard({
      config: { enabled: true, host: "127.0.0.1", port: 8767, require_token: true },
      saveState: "idle",
      onChange: (patch) => extPatches.push(patch),
    })),
  );

  let extTree = renderExt();
  await flushMicrotasks();
  extTree = renderExt();

  const extInputs = findNodes(extTree, (n) => n.type === "input");
  const extHostInput = extInputs[0];
  const extPortInput = extInputs[1];
  (extHostInput.props.onBlur as (e: { currentTarget: { value: string } }) => void)({ currentTarget: { value: "   " } });
  (extPortInput.props.onBlur as (e: { currentTarget: { value: string } }) => void)({ currentTarget: { value: "70000" } });
  extTree = renderExt();
  assert.equal(extPatches.length, 0, "invalid host/port must not call onChange");
  const extAlerts = findNodes(extTree, (n) => hasClass(n, "inline-alert") && hasClass(n, "is-error") && n.props.role === "alert");
  assert.equal(extAlerts.length, 2, "must show both host and port inline validation errors");
  assert.ok(textContent(extAlerts[0]).includes("settings.system.externalApi.invalidHost"));
  assert.ok(textContent(extAlerts[1]).includes("settings.osc.invalidPort"));

  // Generate token then test copy success and failure
  const genBtn = findNodes(extTree, (n) => n.type === "button" && textContent(n).includes("settings.system.externalApi.generateToken"))[0];
  (genBtn.props.onClick as () => void)();
  await flushMicrotasks();
  extTree = renderExt();

  let copiedText = "";
  clipboardImpl = async (value) => { copiedText = value; };
  let copyBtn = findNodes(extTree, (n) => n.type === "button" && textContent(n).includes("settings.system.externalApi.copyToken"))[0];
  assert.ok(copyBtn, "copy token button must render after generating token");
  (copyBtn.props.onClick as () => void)();
  await flushMicrotasks();
  extTree = renderExt();
  assert.ok(copiedText.length > 0);
  const statusMsg = findNodes(extTree, (n) => n.type === "p" && hasClass(n, "external-api-feedback"))[0];
  assert.ok(textContent(statusMsg).includes("settings.system.externalApi.tokenCopied"));

  clipboardImpl = async () => { throw new Error("clipboard denied"); };
  copyBtn = findNodes(extTree, (n) => n.type === "button" && textContent(n).includes("settings.system.externalApi.copyToken"))[0];
  (copyBtn.props.onClick as () => void)();
  await flushMicrotasks();
  extTree = renderExt();
  const copyErrAlert = findNodes(extTree, (n) => hasClass(n, "inline-alert") && hasClass(n, "external-api-feedback"))[0];
  assert.ok(copyErrAlert, "clipboard failure must show InlineAlert");
  assert.ok(textContent(copyErrAlert).includes("settings.system.externalApi.tokenCopyFailed"));

  // 2. McpSettingsCard
  const runnerMcp = createHookRunner();
  t.after(() => runnerMcp.unmount());
  const mcpPatches: unknown[] = [];
  const { McpSettingsCard } = await bundleComponent<
    typeof import("../src/settings/system/McpSettingsCard.tsx")
  >(t, new URL("../src/settings/system/McpSettingsCard.tsx", import.meta.url), {
    hooks: runnerMcp.hooks,
    integrationsApi: {
      mcpTokenStatus: async () => ({ configured: false, stored_configured: false, environment_override: false, storage_available: true, reason_code: null, source: "none" }),
      mcpRuntimeStatus: async () => ({ state: "running", address: "127.0.0.1:8768", active_sessions: 0, active_tools: 1, error: null }),
      saveMcpToken: async () => ({ configured: true, stored_configured: true, environment_override: false, storage_available: true, reason_code: null, source: "credential_manager" }),
      deleteMcpToken: async () => ({ configured: false, stored_configured: false, environment_override: false, storage_available: true, reason_code: null, source: "none" }),
    },
  });

  const renderMcp = () => expandTree(
    runnerMcp.render(() => McpSettingsCard({
      config: {
        enabled: true,
        host: "127.0.0.1",
        port: 8768,
        require_token: true,
        permissions: { allow_read: true, allow_learning_write: true, allow_chatbox_send: false, allow_runtime_control: false, allow_settings_write: false },
      },
      serverPort: 8766,
      externalApiEnabled: false,
      externalApiPort: 8767,
      saveState: "idle",
      onChange: (patch) => mcpPatches.push(patch),
    })),
  );

  let mcpTree = renderMcp();
  await flushMicrotasks();
  mcpTree = renderMcp();

  const mcpHostInput = findNodes(mcpTree, (n) => n.type === "input")[0];
  (mcpHostInput.props.onBlur as (e: { currentTarget: { value: string } }) => void)({ currentTarget: { value: "" } });
  mcpTree = renderMcp();
  assert.equal(mcpPatches.length, 0);
  const mcpHostAlert = findNodes(mcpTree, (n) => hasClass(n, "inline-alert") && hasClass(n, "is-error") && n.props.role === "alert")[0];
  assert.ok(mcpHostAlert && textContent(mcpHostAlert).includes("settings.system.mcp.invalidHost"));

  const mcpGenBtn = findNodes(mcpTree, (n) => n.type === "button" && textContent(n).includes("settings.system.mcp.generateToken"))[0];
  (mcpGenBtn.props.onClick as () => void)();
  await flushMicrotasks();
  mcpTree = renderMcp();

  clipboardImpl = async () => undefined;
  let mcpCopyBtn = findNodes(mcpTree, (n) => n.type === "button" && textContent(n).includes("settings.system.mcp.copyToken"))[0];
  (mcpCopyBtn.props.onClick as () => void)();
  await flushMicrotasks();
  mcpTree = renderMcp();
  const mcpStatus = findNodes(mcpTree, (n) => n.type === "p" && hasClass(n, "external-api-feedback"))[0];
  assert.ok(textContent(mcpStatus).includes("settings.system.mcp.tokenCopied"));

  clipboardImpl = async () => { throw new Error("denied"); };
  mcpCopyBtn = findNodes(mcpTree, (n) => n.type === "button" && textContent(n).includes("settings.system.mcp.copyToken"))[0];
  (mcpCopyBtn.props.onClick as () => void)();
  await flushMicrotasks();
  mcpTree = renderMcp();
  const mcpErrAlert = findNodes(mcpTree, (n) => hasClass(n, "inline-alert") && hasClass(n, "external-api-feedback"))[0];
  assert.ok(mcpErrAlert && textContent(mcpErrAlert).includes("settings.system.mcp.tokenCopyFailed"));
});

test("Requirement 5: ApiProfileEditor preserves blank text for timeout_ms and numeric ConnectionField and blocks Save until valid", async (t) => {
  installMinimalDocument(t);
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  const { ApiProfileEditor } = await bundleComponent<
    typeof import("../src/settings/api/ApiProfileEditor.tsx")
  >(t, new URL("../src/settings/api/ApiProfileEditor.tsx", import.meta.url), {
    hooks: runner.hooks,
  });

  const definition: ProviderDefinition = {
    id: "custom_num",
    display_name: "Custom",
    category: "local_service",
    connection: {
      base_url: { mode: "fixed", default: "http://127.0.0.1:8080" },
      fields: [{ id: "concurrency", type: "number", min: 1, max: 16, required: true }],
      auth_modes: ["none"],
      default_auth_mode: "none",
      default_timeout_ms: 8000,
    },
    capabilities: {
      speech_to_text: false,
      text_translation: true,
      text_generation: false,
      image_understanding: false,
      requires_api_key: false,
    },
    services: [],
  } as unknown as ProviderDefinition;

  let draft: ApiProfileEditorDraft = {
    name: "Local",
    provider: "custom_num",
    enabled_capabilities: ["text_translation"],
    base_url: "http://127.0.0.1:8080",
    api_key: "",
    auth_mode: "none",
    timeout_ms: 8000,
    headers: [],
    fields: { concurrency: 4 },
  };

  const renderEditor = () => runner.render(() => expandTree(
    ApiProfileEditor({
      draft,
      saving: false,
      providerDefinitions: [definition],
      onChange: (next) => { draft = next; },
      onSave: () => undefined,
    }),
  ));

  let tree = renderEditor();
  const findTimeoutInput = (root: unknown) => {
    const label = findNodes(root, (n) => n.props?.["data-profile-field"] === "timeout_ms")[0];
    return findNodes(label, (n) => n.type === "input")[0];
  };
  const findConcurrencyInput = (root: unknown) => {
    const label = findNodes(root, (n) => n.props?.["data-profile-field"] === "concurrency")[0];
    return findNodes(label, (n) => n.type === "input")[0];
  };
  const findSaveButton = (root: unknown) =>
    findNodes(root, (n) => n.type === "button" && n.props?.type === "submit")[0];

  assert.equal(findSaveButton(tree).props.disabled, false);

  // Clear timeout_ms -> stays "" (not "0") and disables Save
  (findTimeoutInput(tree).props.onChange as (e: { target: { value: string } }) => void)({ target: { value: "" } });
  tree = renderEditor();
  assert.equal(findTimeoutInput(tree).props.value, "", "cleared timeout_ms must stay blank, not 0");
  assert.equal(findTimeoutInput(tree).props["aria-invalid"], true);
  assert.equal(findSaveButton(tree).props.disabled, true);

  // Restore valid timeout_ms -> Save re-enables
  (findTimeoutInput(tree).props.onChange as (e: { target: { value: string } }) => void)({ target: { value: "5000" } });
  tree = renderEditor();
  assert.equal(findTimeoutInput(tree).props.value, "5000");
  assert.equal(findSaveButton(tree).props.disabled, false);

  // Clear numeric ConnectionField -> stays "" (not "0") and disables Save
  (findConcurrencyInput(tree).props.onChange as (e: { target: { value: string } }) => void)({ target: { value: "" } });
  tree = renderEditor();
  assert.equal(findConcurrencyInput(tree).props.value, "", "cleared numeric ConnectionField must stay blank, not 0");
  assert.equal(findConcurrencyInput(tree).props["aria-invalid"], true);
  assert.equal(findSaveButton(tree).props.disabled, true);

  // Restore valid number -> Save re-enables
  (findConcurrencyInput(tree).props.onChange as (e: { target: { value: string } }) => void)({ target: { value: "8" } });
  tree = renderEditor();
  assert.equal(findConcurrencyInput(tree).props.value, "8");
  assert.equal(findSaveButton(tree).props.disabled, false);
});

test("Requirement 6: LocalTranslationPanel and GlossaryEditor keep ConfirmDialog open with busy=true until deletion settles", async (t) => {
  installMinimalDocument(t);

  // 1. LocalTranslationPanel
  const runnerTrans = createHookRunner();
  t.after(() => runnerTrans.unmount());
  const deleteDeferred = createDeferred<void>();
  const sampleStatus: LocalTranslationStatus = {
    model: {
      id: "plamo-3-translate-0.8b-q4_k_m",
      revision: "main",
      status: "installed",
      progress: 1,
      bytes: 1024,
      sha256: "0".repeat(64),
      license: "PLaMo",
      license_url: "https://example.com",
      downloaded_bytes: 1024,
      total_bytes: 1024,
      license_accepted: true,
      error: null,
    },
    runtime: {
      runtime_available: true,
      status: "ready",
      model: "plamo-3-translate-0.8b-q4_k_m",
      device: "cpu",
      device_name: null,
      fallback: null,
      error: null,
    },
    license: { name: "PLaMo", url: "https://example.com", attribution: "Attr" },
    languages: [],
  };

  const { LocalTranslationPanel } = await bundleComponent<
    typeof import("../src/settings/translation/LocalTranslationPanel.tsx")
  >(t, new URL("../src/settings/translation/LocalTranslationPanel.tsx", import.meta.url), {
    hooks: runnerTrans.hooks,
    localTranslationApi: {
      status: async () => sampleStatus,
      delete: () => deleteDeferred.promise,
      download: async () => undefined,
      cancel: async () => undefined,
    },
  });

  const renderTrans = () => expandTree(
    runnerTrans.render(() => LocalTranslationPanel({ locale: "en-US", disabled: false })),
  );
  let transTree = renderTrans();
  await flushMicrotasks();
  transTree = renderTrans();

  const deleteBtn = findNodes(transTree, (n) => n.type === "button" && hasClass(n, "model-delete-button"))[0];
  (deleteBtn.props.onClick as () => void)();
  transTree = renderTrans();

  let dialog = findNodes(transTree, (n) => n.type === "Popconfirm")[0];
  assert.equal(dialog.props.open, true);
  assert.equal(dialog.props.busy, false);

  const confirmPromise = (dialog.props.onConfirm as () => Promise<void>)();
  transTree = renderTrans();
  dialog = findNodes(transTree, (n) => n.type === "Popconfirm")[0];
  assert.equal(dialog.props.open, true, "Popconfirm must remain open while deletion is in flight");
  assert.equal(dialog.props.busy, true, "Popconfirm must have busy=true while deletion is in flight");

  deleteDeferred.resolve();
  await confirmPromise;
  await flushMicrotasks();
  transTree = renderTrans();
  dialog = findNodes(transTree, (n) => n.type === "Popconfirm")[0];
  assert.equal(dialog.props.open, false, "Popconfirm must close after deletion settles");

  // 2. GlossaryEditor
  const runnerGloss = createHookRunner();
  t.after(() => runnerGloss.unmount());
  let pendingAfterSave: (() => void) | undefined;
  const sources: GlossarySource[] = [
    { id: "g1", type: "local", name: "Terms", enabled: true },
  ];
  const { GlossaryEditor } = await bundleComponent<
    typeof import("../src/settings/glossary/GlossaryEditor.tsx")
  >(t, new URL("../src/settings/glossary/GlossaryEditor.tsx", import.meta.url), {
    hooks: runnerGloss.hooks,
    glossaryApi: {
      glossaryStatuses: async () => [],
      glossaryEntries: async () => ({ entries: [] }),
    },
  });

  const renderGloss = () => expandTree(
    runnerGloss.render(() => GlossaryEditor({
      sources,
      disabled: false,
      onChange: (_next, afterSave) => {
        pendingAfterSave = afterSave;
      },
    })),
  );
  let glossTree = renderGloss();
  await flushMicrotasks();
  glossTree = renderGloss();

  const glossDeleteBtn = findNodes(glossTree, (n) => n.type === "button" && textContent(n).includes("common.delete"))[0];
  (glossDeleteBtn.props.onClick as (e: { currentTarget: null }) => void)({ currentTarget: null });
  glossTree = renderGloss();

  let glossDialog = findNodes(glossTree, (n) => n.type === "Popconfirm")[0];
  assert.equal(glossDialog.props.open, true);
  assert.equal(glossDialog.props.busy, false);

  const removePromise = (glossDialog.props.onConfirm as () => Promise<void>)();
  glossTree = renderGloss();
  glossDialog = findNodes(glossTree, (n) => n.type === "Popconfirm")[0];
  assert.equal(glossDialog.props.open, true, "Glossary Popconfirm must stay open until persistSources settles");
  assert.equal(glossDialog.props.busy, true, "Glossary Popconfirm must show busy=true while removing");

  pendingAfterSave?.();
  await removePromise;
  await flushMicrotasks();
  glossTree = renderGloss();
  glossDialog = findNodes(glossTree, (n) => n.type === "Popconfirm")[0];
  assert.equal(glossDialog.props.open, false);
});

test("Requirement 7: Busy guards block repeated clicks on GlossaryEditor Edit/Export/Preview, ModelManagerPanel Download/Cancel, and CaptureSettingsSection Rescan", async (t) => {
  installMinimalDocument(t);

  // 1. GlossaryEditor Edit, Export, Preview
  const runnerGloss = createHookRunner();
  t.after(() => runnerGloss.unmount());
  const entryCalls: string[] = [];
  const entryDeferreds = new Map<string, Deferred<{ entries: unknown[]; omitted?: unknown[] }>>();
  const sources: GlossarySource[] = [
    { id: "loc1", type: "local", name: "Local 1", enabled: true },
    { id: "sub1", type: "subscription", url: "https://example.com/g.json", display_name: "Sub 1", enabled: true },
  ];
  const { GlossaryEditor } = await bundleComponent<
    typeof import("../src/settings/glossary/GlossaryEditor.tsx")
  >(t, new URL("../src/settings/glossary/GlossaryEditor.tsx", import.meta.url), {
    hooks: runnerGloss.hooks,
    glossaryApi: {
      glossaryStatuses: async () => [],
      glossaryEntries: (id: string) => {
        entryCalls.push(id);
        const d = createDeferred<{ entries: unknown[]; omitted?: unknown[] }>();
        entryDeferreds.set(`${id}:${entryCalls.length}`, d);
        return d.promise;
      },
    },
  });

  const renderGloss = () => expandTree(
    runnerGloss.render(() => GlossaryEditor({
      sources,
      disabled: false,
      onChange: () => undefined,
    })),
  );
  let glossTree = renderGloss();

  const editBtn = () => findNodes(glossTree, (n) => n.type === "button" && textContent(n).includes("common.edit"))[0];
  const exportBtn = () => findNodes(glossTree, (n) => n.type === "button" && textContent(n).includes("settings.glossary.exportGlossary"))[0];
  const previewBtn = () => findNodes(glossTree, (n) => n.type === "button" && textContent(n).includes("settings.glossary.preview"))[0];

  (editBtn().props.onClick as (e: { currentTarget: null }) => void)({ currentTarget: null });
  (editBtn().props.onClick as (e: { currentTarget: null }) => void)({ currentTarget: null });
  glossTree = renderGloss();
  assert.equal(editBtn().props.disabled, true, "Edit button must disable while loading entries");
  assert.equal(entryCalls.filter((id) => id === "loc1").length, 1);

  (exportBtn().props.onClick as () => void)();
  (exportBtn().props.onClick as () => void)();
  glossTree = renderGloss();
  assert.equal(exportBtn().props.disabled, true, "Export button must disable while exporting");
  assert.equal(entryCalls.filter((id) => id === "loc1").length, 2);

  (previewBtn().props.onClick as (e: { currentTarget: null }) => void)({ currentTarget: null });
  (previewBtn().props.onClick as (e: { currentTarget: null }) => void)({ currentTarget: null });
  glossTree = renderGloss();
  assert.equal(previewBtn().props.disabled, true, "Preview button must disable while loading preview");
  assert.equal(entryCalls.filter((id) => id === "sub1").length, 1);

  for (const d of entryDeferreds.values()) d.resolve({ entries: [] });
  await flushMicrotasks();
  glossTree = renderGloss();
  assert.equal(editBtn().props.disabled, false);
  assert.equal(exportBtn().props.disabled, false);
  assert.equal(previewBtn().props.disabled, false);

  // 2. ModelManagerPanel Download & Cancel
  const runnerModels = createHookRunner();
  t.after(() => runnerModels.unmount());
  let downloadCalls = 0;
  let cancelCalls = 0;
  const downloadDeferred = createDeferred<void>();
  const cancelDeferred = createDeferred<void>();
  const models: QwenModelRecord[] = [
    { id: "m-dl", engine: "qwen_asr", repository: "r", revision: "main", status: "not_downloaded", progress: 0, downloaded_bytes: 0, total_bytes: 100, error: null },
    { id: "m-busy", engine: "qwen_asr", repository: "r", revision: "main", status: "downloading", progress: 0.5, downloaded_bytes: 50, total_bytes: 100, error: null },
  ];
  const { ModelManagerPanel } = await bundleComponent<
    typeof import("../src/settings/recognition/ModelManagerPanel.tsx")
  >(t, new URL("../src/settings/recognition/ModelManagerPanel.tsx", import.meta.url), {
    hooks: runnerModels.hooks,
  });

  const renderModels = () => expandTree(
    runnerModels.render(() => ModelManagerPanel({
      locale: "en-US",
      disabled: false,
      qwen: {
        models,
        ready: true,
        loading: false,
        message: "",
        selectedId: null,
        onDownload: async () => { downloadCalls += 1; await downloadDeferred.promise; },
        onCancel: async () => { cancelCalls += 1; await cancelDeferred.promise; },
        onRemove: async () => undefined,
      },
      directoryText: "/models",
      saveState: "idle",
      onSetDirectoryText: () => undefined,
      onUpdateDirectory: () => undefined,
      onChooseDirectory: async () => undefined,
    })),
  );
  let modelsTree = renderModels();
  const dlBtn = () => findNodes(modelsTree, (n) => n.type === "button" && hasClass(n, "model-download-button"))[0];
  const cancelBtn = () => findNodes(modelsTree, (n) => n.type === "button" && textContent(n).includes("common.cancel"))[0];

  (dlBtn().props.onClick as () => void)();
  (dlBtn().props.onClick as () => void)();
  (cancelBtn().props.onClick as () => void)();
  (cancelBtn().props.onClick as () => void)();
  modelsTree = renderModels();
  assert.equal(downloadCalls, 1, "repeated download clicks must be blocked");
  assert.equal(cancelCalls, 1, "repeated cancel clicks must be blocked");
  assert.equal(dlBtn().props.disabled, true);
  assert.equal(cancelBtn().props.disabled, true);

  downloadDeferred.resolve();
  cancelDeferred.resolve();
  await flushMicrotasks();
  modelsTree = renderModels();
  assert.equal(dlBtn().props.disabled, false);
  assert.equal(cancelBtn().props.disabled, false);

  // 3. CaptureSettingsSection Rescan
  const runnerCapture = createHookRunner();
  t.after(() => runnerCapture.unmount());
  let refreshCalls = 0;
  const refreshDeferred = createDeferred<void>();
  const { CaptureSettingsSection } = await bundleComponent<
    typeof import("../src/settings/sections/CaptureSettingsSection.tsx")
  >(t, new URL("../src/settings/sections/CaptureSettingsSection.tsx", import.meta.url), {
    hooks: runnerCapture.hooks,
  });

  const captureDraft = {
    audio: {
      output: { mode: "system", device_id: null, trigger_threshold_dbfs: -45, player_audio: { enabled: false } },
      microphone: { mode: "default", device_id: null, trigger_threshold_dbfs: -45 },
    },
    translation: { mode: "disabled", speaker_targets: [], microphone_targets: [] },
  } as unknown as Settings;

  const renderCapture = () => expandTree(
    runnerCapture.render(() => CaptureSettingsSection({
      draft: captureDraft,
      devices: [],
      devicesReady: true,
      deviceErrors: [],
      outputDevices: [],
      microphoneDevices: [],
      microphoneRunning: false,
      transcriptionRunning: false,
      microphoneTestRunning: false,
      saveState: "idle",
      onRefresh: async () => { refreshCalls += 1; await refreshDeferred.promise; },
      applySettings: () => undefined,
      onStartMicrophoneTest: async () => undefined,
      onStopMicrophoneTest: async () => undefined,
    })),
  );
  let captureTree = renderCapture();
  const rescanBtn = () => findNodes(captureTree, (n) => n.type === "button" && textContent(n).includes("settings.audio.rescan"))[0];
  (rescanBtn().props.onClick as () => void)();
  (rescanBtn().props.onClick as () => void)();
  captureTree = renderCapture();
  assert.equal(refreshCalls, 1, "repeated Rescan clicks must be blocked while in flight");
  assert.equal(rescanBtn().props.disabled, true);

  refreshDeferred.resolve();
  await flushMicrotasks();
  captureTree = renderCapture();
  assert.equal(rescanBtn().props.disabled, false);
});

test("Requirement 8: ConnectionSettingsSection passes OSC test error reason through localizedError", async (t) => {
  installMinimalDocument(t);
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let nextError: unknown = new ApiError({
    code: "osc.send_failed",
    detail: "UDP port 9000 unreachable",
    status: 502,
  });

  const { ConnectionSettingsSection } = await bundleComponent<
    typeof import("../src/settings/sections/ConnectionSettingsSection.tsx")
  >(t, new URL("../src/settings/sections/ConnectionSettingsSection.tsx", import.meta.url), {
    hooks: runner.hooks,
    t: (key: string, opts?: Record<string, unknown>) => {
      if (key === "errors.osc.send_failed") return "OSC send failed";
      if (key === "errors.audio.diagnostic_detail") return `Detail: ${opts?.detail}`;
      if (opts && "defaultValue" in opts) return String(opts.defaultValue);
      return key;
    },
  });

  const draft = {
    osc: {
      enabled: true,
      port: 9000,
      mute_sync_enabled: true,
      preserve_original_text: true,
      translation_strategy: "preferred_only",
    },
    unitext: { enabled: false, port: 9000 },
    external_api: { enabled: false, host: "127.0.0.1", port: 8767, require_token: true },
    vrcx: { enabled: false, port: 22500 },
    server: { host: "127.0.0.1", port: 8766 },
    features: { anki: false, vrcx: false, external_api: false, mcp: false, lan_server: false, lan_display: false },
  } as unknown as Settings;

  const renderSection = () => expandTree(
    runner.render(() => ConnectionSettingsSection({
      draft,
      features: draft.features,
      saveState: "idle",
      applySettings: () => undefined,
      onTest: async () => { throw nextError; },
      anki: {
        status: null,
        busy: false,
        message: "",
        portText: "8765",
        portError: "",
        deckNames: [],
        modelOptions: [],
        frontFieldOptions: [],
        backFieldOptions: [],
        onLoadStatus: async () => undefined,
        onSetPortText: () => undefined,
        onCommitPort: () => undefined,
        onUpdate: () => undefined,
      },
    })),
  );

  let tree = renderSection();
  const testBtn = () => findNodes(tree, (n) => n.type === "button" && textContent(n).includes("settings.osc.test"))[0];
  (testBtn().props.onClick as () => void)();
  await flushMicrotasks();
  tree = renderSection();
  assert.ok(textContent(tree).includes("OSC send failed"), "must display localized error message for known ApiError code");

  // Unknown code with detail displays the detail string
  nextError = { code: "osc.custom_unmapped", detail: "UDP port 9000 unreachable" };
  (testBtn().props.onClick as () => void)();
  await flushMicrotasks();
  tree = renderSection();
  assert.ok(textContent(tree).includes("UDP port 9000 unreachable"), "must display error detail when code is unmapped");

  // Unknown error without message falls back to settings.osc.testFailed
  nextError = null;
  (testBtn().props.onClick as () => void)();
  await flushMicrotasks();
  tree = renderSection();
  assert.ok(textContent(tree).includes("settings.osc.testFailed"), "unknown error must fall back to settings.osc.testFailed");
});
