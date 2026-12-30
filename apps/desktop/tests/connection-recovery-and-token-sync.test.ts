import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type {
  ExternalApiRuntimeStatus,
  McpRuntimeStatus,
  McpSettings,
  OscInboundSettings,
  UniTextSettings,
} from "../src/integrations/types.ts";
import type { CredentialStatus } from "../src/shared/protocol/credentials.ts";

interface VNode {
  type: unknown;
  props: Record<string, unknown>;
}

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
}

const LOCALES = ["en-US", "ja-JP", "zh-CN", "zh-Hant"] as const;

type JsonObject = Record<string, unknown>;

function loadLocaleTranslation(locale: string): JsonObject {
  return (JSON.parse(
    readFileSync(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), "utf8"),
  ) as { translation: JsonObject }).translation;
}

function makeTranslator(locale: string) {
  const translation = loadLocaleTranslation(locale);
  return (key: string, params?: Record<string, unknown>): string => {
    let current: unknown = translation;
    for (const segment of key.split(".")) {
      if (!current || typeof current !== "object" || !(segment in current)) return key;
      current = (current as JsonObject)[segment];
    }
    if (typeof current !== "string") return key;
    if (!params) return current;
    return current.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(params[name] ?? ""));
  };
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

function flushMicrotasks(turns = 12): Promise<void> {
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
    useLayoutEffect(callback: () => (() => void) | void, deps?: unknown[]) {
      hooks.useEffect(callback, deps);
    },
    useId() {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = `test-id-${slot}`;
      return slots[slot] as string;
    },
    useReducer(reducer: (state: unknown, action: unknown) => unknown, initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = initial;
      return [slots[slot], (action: unknown) => {
        slots[slot] = reducer(slots[slot], action);
      }];
    },
    useSyncExternalStore<T>(_subscribe: unknown, getSnapshot: () => T) {
      return getSnapshot();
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

function isVNode(value: unknown): value is VNode {
  return Boolean(value && typeof value === "object" && "type" in value && "props" in value);
}

function expandTree(node: unknown, skipComponents: Set<string> = new Set()): unknown {
  if (node == null || typeof node !== "object") return node;
  if (Array.isArray(node)) return node.map((item) => expandTree(item, skipComponents));
  const vnode = node as VNode;
  if (typeof vnode.type === "function") {
    const fn = vnode.type as { name?: string } & ((props: Record<string, unknown>) => unknown);
    if (fn.name && skipComponents.has(fn.name)) {
      const props = { ...(vnode.props ?? {}) };
      if ("children" in props) {
        props.children = expandTree(props.children, skipComponents);
      }
      return { type: fn.name, props };
    }
    return expandTree(fn(vnode.props ?? {}), skipComponents);
  }
  const props = { ...(vnode.props ?? {}) };
  if ("children" in props) {
    props.children = expandTree(props.children, skipComponents);
  }
  return { type: vnode.type, props };
}

function findNodes(tree: unknown, predicate: (node: VNode) => boolean): VNode[] {
  const results: VNode[] = [];
  const visit = (node: unknown) => {
    if (node == null || typeof node !== "object") return;
    if (Array.isArray(node)) {
      for (const item of node) visit(item);
      return;
    }
    if (!isVNode(node)) return;
    if (predicate(node)) results.push(node);
    visit(node.props?.children);
  };
  visit(tree);
  return results;
}

function collectText(node: unknown): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(collectText).join("");
  if (isVNode(node)) return collectText(node.props?.children);
  return "";
}

async function bundleCardModule<TModule>(
  t: test.TestContext,
  entryRelativePath: string,
  options: {
    locale?: string;
    integrationsApi?: Record<string, unknown>;
    confirmMode?: "auto" | "manual";
  } = {},
) {
  const key = `cardTest${Math.random().toString(36).slice(2)}`;
  const runner = createHookRunner();
  const translate = makeTranslator(options.locale ?? "en-US");
  let lastConfirmRequest: { onConfirm?: () => void | Promise<void> } | null = null;

  const reactShim = {
    Fragment: ({ children }: { children?: unknown }) => children ?? null,
    createElement(type: unknown, props: Record<string, unknown> | null, ...children: unknown[]) {
      const nextProps: Record<string, unknown> = { ...(props ?? {}) };
      if (children.length === 1) nextProps.children = children[0];
      else if (children.length > 1) nextProps.children = children;
      return { type, props: nextProps };
    },
    ...runner.hooks,
  };

  const jsxShim = {
    Fragment: reactShim.Fragment,
    jsx(type: unknown, props: Record<string, unknown>) {
      return { type, props };
    },
    jsxs(type: unknown, props: Record<string, unknown>) {
      return { type, props };
    },
  };

  const confirmAction = {
    dialog: null,
    confirm(request: { onConfirm?: () => void | Promise<void> }) {
      lastConfirmRequest = request;
      if ((options.confirmMode ?? "auto") === "auto") {
        void request.onConfirm?.();
      }
    },
  };

  Object.assign(globalThis, {
    [key]: {
      react: reactShim,
      jsx: jsxShim,
      t: translate,
      integrationsApi: options.integrationsApi ?? {},
      confirmAction,
    },
  });
  t.after(() => {
    runner.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL(entryRelativePath, import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "card-recovery-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core|@floating-ui\/react)$/ },
          (args) => ({ path: args.path, namespace: "test-boundary" }),
        );
        builder.onResolve({ filter: /\/integrations\/api$/ }, () => ({
          path: "integrations-api",
          namespace: "test-boundary",
        }));
        builder.onResolve({ filter: /\/core-client\/health-store$/ }, () => ({
          path: "health-store",
          namespace: "test-boundary",
        }));
        builder.onResolve({ filter: /\/shared\/hooks\/use-confirm-action$/ }, () => ({
          path: "confirm-action",
          namespace: "test-boundary",
        }));
        builder.onResolve({ filter: /\/components\/SettingsDisclosure$/ }, () => ({
          path: "settings-disclosure",
          namespace: "test-boundary",
        }));
        builder.onLoad({ filter: /.*/, namespace: "test-boundary" }, (args) => {
          if (args.path === "@floating-ui/react") {
            return {
              contents: `
                const noop = () => ({});
                export const arrow = noop;
                export const autoUpdate = () => () => {};
                export const flip = noop;
                export const hide = noop;
                export const offset = noop;
                export const shift = noop;
                export const size = noop;
                export const safePolygon = noop;
                export const FloatingFocusManager = ({ children }) => children;
                export const useDismiss = noop;
                export const useHover = noop;
                export const useInteractions = () => ({ getReferenceProps: (p = {}) => p, getFloatingProps: (p = {}) => p });
                export const useFloating = () => ({ refs: { setReference: () => {}, setFloating: () => {} }, context: {}, x: 0, y: 0, strategy: "fixed", placement: "bottom", isPositioned: false, middlewareData: {}, update: () => {} });
              `,
            };
          }
          if (args.path === "react") {
            return {
              contents: `
                const r = globalThis.${key}.react;
                export const {
                  Fragment, createElement, useCallback, useEffect, useId,
                  useLayoutEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore,
                } = r;
                export default r;
              `,
            };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const { Fragment, jsx, jsxs } = globalThis.${key}.jsx;` };
          }
          if (args.path === "react-i18next") {
            return { contents: `export const useTranslation = () => ({ t: globalThis.${key}.t });` };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const Icon = () => null;
                export const AlertCircle = Icon;
                export const AlertTriangle = Icon;
                export const ArrowRight = Icon;
                export const Check = Icon;
                export const ChevronDown = Icon;
                export const ChevronRight = Icon;
                export const ChevronUp = Icon;
                export const Copy = Icon;
                export const ExternalLink = Icon;
                export const Info = Icon;
                export const KeyRound = Icon;
                export const LoaderCircle = Icon;
                export const Plug = Icon;
                export const RefreshCw = Icon;
                export const Save = Icon;
                export const Search = Icon;
                export const Send = Icon;
                export const Trash2 = Icon;
                export const TriangleAlert = Icon;
                export const Webhook = Icon;
                export const X = Icon;
              `,
            };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: `export const invoke = async () => undefined; export const isTauri = () => false;` };
          }
          if (args.path === "integrations-api") {
            return { contents: `export const integrationsApi = globalThis.${key}.integrationsApi;` };
          }
          if (args.path === "health-store") {
            return { contents: `export const useHealthSelector = () => undefined;` };
          }
          if (args.path === "confirm-action") {
            return { contents: `export const useConfirmAction = () => globalThis.${key}.confirmAction;` };
          }
          if (args.path === "settings-disclosure") {
            return {
              contents: `
                export function SettingsDisclosure({ open, children }) {
                  return globalThis.${key}.react.createElement("settings-disclosure", { open }, open ? children : null);
                }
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
  ) as TModule;

  return {
    mod,
    runner,
    translate,
    getLastConfirmRequest: () => lastConfirmRequest,
  };
}

test("OscInboundSettingsCard pins recovery disclosure during edits, deduplicates port error, and hides runtime status while recovering", async (t) => {
  const { mod, runner, translate } = await bundleCardModule<
    typeof import("../src/settings/sections/OscInboundSettingsCard.tsx")
  >(t, "../src/settings/sections/OscInboundSettingsCard.tsx");

  let config: OscInboundSettings = {
    enabled: false,
    port: 9000,
    intercept_chatbox_input: true,
    forward_unmatched: true,
  };
  const patches: Array<Partial<OscInboundSettings>> = [];

  const renderCard = () => expandTree(
    runner.render(() => mod.OscInboundSettingsCard({
      config,
      oscEnabled: true,
      oscPort: 9000,
      unitextEnabled: false,
      unitextPort: 9000,
      onChange: (patch) => {
        patches.push(patch);
        config = { ...config, ...patch };
      },
    })),
  );

  // Initial disabled state: disclosure is closed
  let tree = renderCard();
  let disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, false);

  // Clicking enable with conflicting port opens disclosure with ONE inline error and hides runtime status
  const enableSwitch = findNodes(
    tree,
    (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === translate("settings.oscInbound.enable"),
  )[0];
  (enableSwitch.props.onClick as () => void)();

  tree = renderCard();
  assert.deepEqual(patches, []);
  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true);
  assert.equal(
    findNodes(tree, (n) => n.type === "div" && String(n.props.className ?? "").includes("osc-connection")).length,
    0,
    "Runtime status banner must stay hidden while open only for recovery",
  );
  const errors = findNodes(tree, (n) => n.type === "small" && String(n.props.className ?? "").includes("error"));
  assert.equal(errors.length, 1, "Expected only one inline port error below the input");
  assert.equal(errors[0].props.id, "osc-inbound-port-help");
  assert.equal(collectText(errors[0]), translate("settings.oscInbound.portConflictOsc"));

  // Typing clears portError while keeping SettingsDisclosure open and runtime status hidden
  const portInput = findNodes(tree, (n) => n.type === "input")[0];
  assert.equal(portInput.props["aria-describedby"], "osc-inbound-port-help");
  (portInput.props.onChange as (event: { target: { value: string } }) => void)({ target: { value: "9005" } });

  tree = renderCard();
  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true, "Disclosure must stay open after typing clears portError");
  assert.equal(
    findNodes(tree, (n) => n.type === "small" && String(n.props.className ?? "").includes("error")).length,
    0,
  );
  assert.equal(
    findNodes(tree, (n) => n.type === "div" && String(n.props.className ?? "").includes("osc-connection")).length,
    0,
    "Runtime status banner must remain hidden during recovery after clearing portError",
  );

  // Committing valid port keeps disclosure open so user can toggle OSC Inbound on
  const updatedInput = findNodes(tree, (n) => n.type === "input")[0];
  (updatedInput.props.onBlur as () => void)();
  tree = renderCard();
  assert.deepEqual(patches, [{ port: 9005 }]);
  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true);

  // Explicitly collapsing recovery closes the disclosure
  const collapseButton = findNodes(
    tree,
    (n) => n.type === "button" && n.props["aria-expanded"] === true,
  )[0];
  assert.ok(collapseButton, "Expected collapse button to dismiss recovery");
  (collapseButton.props.onClick as (event: { stopPropagation: () => void }) => void)({ stopPropagation: () => {} });

  tree = renderCard();
  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, false);
});

test("UniTextSettingsCard shares port 9001 validation between toggle and commitPort, deduplicates errors, and pins recovery", async (t) => {
  const { mod, runner, translate } = await bundleCardModule<
    typeof import("../src/settings/sections/UniTextSettingsCard.tsx")
  >(t, "../src/settings/sections/UniTextSettingsCard.tsx");

  const config: UniTextSettings = {
    enabled: false,
    tier: "auto",
    port: 9000,
    interval_ms: 140,
    clear_after_seconds: 15,
    include_microphone: true,
    include_speaker: true,
    preserve_original_text: true,
    show_player_id: true,
    mute_sync_enabled: true,
  };
  const patches: Array<Partial<UniTextSettings>> = [];

  const renderCard = () => expandTree(
    runner.render(() => mod.UniTextSettingsCard({
      config,
      runtime: undefined,
      saveState: "idle",
      oscInboundEnabled: true,
      oscInboundPort: 9001,
      onChange: (patch) => {
        patches.push(patch);
      },
    })),
  );

  let tree = renderCard();
  const enableSwitch = findNodes(
    tree,
    (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === translate("settings.unitext.enable"),
  )[0];
  (enableSwitch.props.onClick as () => void)();

  // Toggle rejects oscInboundPort === 9001, opens disclosure with single inline error and no runtime banner
  tree = renderCard();
  assert.deepEqual(patches, []);
  let disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true);
  assert.equal(
    findNodes(tree, (n) => n.type === "div" && String(n.props.className ?? "").includes("osc-connection")).length,
    0,
  );
  let errors = findNodes(tree, (n) => n.type === "small" && String(n.props.className ?? "").includes("error"));
  assert.equal(errors.length, 1);
  assert.equal(errors[0].props.id, "unitext-port-help");
  assert.equal(collectText(errors[0]), translate("settings.oscInbound.portConflictUniText"));

  // Typing clears portError while keeping disclosure open
  const portInput = findNodes(tree, (n) => n.type === "input" && n.props.value === "9000")[0];
  (portInput.props.onChange as (event: { target: { value: string } }) => void)({ target: { value: "9005" } });
  tree = renderCard();
  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true);

  // Committing 9005 while oscInboundPort === 9001 still rejects with the same conflict error
  const editedInput = findNodes(tree, (n) => n.type === "input" && n.props.value === "9005")[0];
  (editedInput.props.onBlur as () => void)();
  tree = renderCard();
  assert.deepEqual(patches, [], "commitPort must not report success when OSC Inbound is active on port 9001");
  errors = findNodes(tree, (n) => n.type === "small" && String(n.props.className ?? "").includes("error"));
  assert.equal(errors.length, 1);
  assert.equal(errors[0].props.id, "unitext-port-help");
  assert.equal(collectText(errors[0]), translate("settings.oscInbound.portConflictUniText"));
});

test("McpSettingsCard keeps recovery disclosure open while generating token, refreshes runtime status on delete, and alerts on snippet copy error", async (t) => {
  const saveDeferred = createDeferred<CredentialStatus>();
  let runtimeStatusCalls = 0;
  let nextRuntimeStatus: () => Promise<McpRuntimeStatus> = async () => ({
    state: "running",
    address: "127.0.0.1:8768",
    active_sessions: 1,
    active_tools: 4,
    error: null,
  });
  let tokenStatusCalls = 0;

  const integrationsApi = {
    mcpTokenStatus: async (): Promise<CredentialStatus> => {
      tokenStatusCalls += 1;
      throw new Error("keychain unavailable");
    },
    saveMcpToken: async () => saveDeferred.promise,
    deleteMcpToken: async (): Promise<CredentialStatus> => ({
      configured: false,
      stored_configured: false,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: null,
    }),
    mcpRuntimeStatus: async () => {
      runtimeStatusCalls += 1;
      return nextRuntimeStatus();
    },
  };

  const { mod, runner, translate } = await bundleCardModule<
    typeof import("../src/settings/system/McpSettingsCard.tsx")
  >(t, "../src/settings/system/McpSettingsCard.tsx", { integrationsApi });

  let config: McpSettings = { ...mod.DEFAULT_MCP_SETTINGS, enabled: false, require_token: true };
  const renderCard = () => expandTree(
    runner.render(() => mod.McpSettingsCard({
      config,
      serverPort: 8765,
      externalApiEnabled: false,
      externalApiPort: 8767,
      saveState: "idle",
      onChange: (patch) => {
        config = { ...config, ...patch };
      },
    })),
  );

  // Initial mount
  let tree = renderCard();
  await flushMicrotasks();
  tree = renderCard();
  assert.ok(tokenStatusCalls >= 1);

  // Enabling while token lookup fails opens recovery disclosure and hides runtime status
  const enableSwitch = findNodes(
    tree,
    (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === translate("settings.system.mcp.enabled"),
  )[0];
  (enableSwitch.props.onClick as () => void)();
  await flushMicrotasks();
  tree = renderCard();

  let disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true);
  assert.equal(
    findNodes(tree, (n) => n.type === "div" && String(n.props.className ?? "").includes("osc-connection")).length,
    0,
  );

  // Clicking Generate token clears tokenMessageError before save finishes, yet disclosure MUST stay open
  const generateButton = findNodes(
    tree,
    (n) => n.type === "button" && collectText(n).includes(translate("settings.system.mcp.generateToken")),
  )[0];
  assert.ok(generateButton, "Expected Generate token button inside open recovery disclosure");
  (generateButton.props.onClick as (event?: { currentTarget?: unknown }) => void)({});
  tree = renderCard();
  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true, "Disclosure must not collapse mid-save");

  // Resolve save: disclosure stays open and renders generatedToken, Copy button, and saved confirmation
  saveDeferred.resolve({
    configured: true,
    stored_configured: true,
    environment_override: false,
    storage_available: true,
    reason_code: null,
    source: "credential_manager",
  });
  await flushMicrotasks();
  tree = renderCard();

  disclosure = findNodes(tree, (n) => n.type === "settings-disclosure")[0];
  assert.equal(disclosure.props.open, true, "Disclosure must stay open after save to display generated token");
  const generatedBlock = findNodes(
    tree,
    (n) => n.type === "div" && n.props.className === "external-api-generated-token",
  )[0];
  assert.ok(generatedBlock, "Expected generated token block");
  assert.ok(collectText(generatedBlock).includes(translate("settings.system.mcp.copyToken")));
  assert.ok(collectText(tree).includes(translate("settings.system.mcp.tokenSaved")));

  // Enable MCP, then delete token and verify runtime status refreshes
  config = { ...config, enabled: true };
  tree = renderCard();
  const callsBeforeDelete = runtimeStatusCalls;
  nextRuntimeStatus = async () => ({
    state: "failed",
    address: "127.0.0.1:8768",
    active_sessions: 0,
    active_tools: 0,
    error: "token missing",
  });

  const deleteButton = findNodes(
    tree,
    (n) => n.type === "button" && collectText(n).includes(translate("settings.system.mcp.deleteToken")),
  )[0];
  assert.ok(deleteButton, "Expected Delete token button");
  (deleteButton.props.onClick as (event?: { currentTarget?: unknown }) => void)({});
  await flushMicrotasks();
  tree = renderCard();

  assert.equal(runtimeStatusCalls, callsBeforeDelete + 1, "Deleting MCP token must refresh mcpRuntimeStatus");
  assert.ok(collectText(tree).includes(translate("settings.system.mcp.runtime.failed")));

  // Verify clipboard rejection shows InlineAlert error
  const originalNavigator = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", {
    configurable: true,
    value: {
      clipboard: {
        writeText: async () => { throw new Error("clipboard denied"); },
      },
    },
  });
  t.after(() => {
    if (originalNavigator) Object.defineProperty(globalThis, "navigator", originalNavigator);
    else Reflect.deleteProperty(globalThis, "navigator");
  });

  const copyHttpButton = findNodes(
    tree,
    (n) => n.type === "button" && collectText(n).includes(translate("settings.system.mcp.copyHttpSnippet")),
  )[0];
  assert.ok(copyHttpButton, "Expected Copy HTTP config button");
  (copyHttpButton.props.onClick as () => void)();
  await flushMicrotasks();
  tree = renderCard();

  const alertNode = findNodes(
    tree,
    (n) => n.type === "div" && n.props.role === "alert" && collectText(n).includes(translate("settings.system.mcp.snippetCopyFailed")),
  )[0];
  assert.ok(alertNode, "Expected compact error InlineAlert when snippet copy fails");
});

test("McpSettingsCard snippetCopyFailed localization exists and is non-empty across all four locales", () => {
  for (const locale of LOCALES) {
    const t = makeTranslator(locale);
    const value = t("settings.system.mcp.snippetCopyFailed");
    assert.notEqual(value, "settings.system.mcp.snippetCopyFailed", `${locale}: missing snippetCopyFailed`);
    assert.ok(value.trim().length > 0, `${locale}: empty snippetCopyFailed`);
  }
});

test("ExternalApiSettingsCard refreshes runtime status after token deletion and surfaces fetch failure", async (t) => {
  let runtimeStatusCalls = 0;
  let runtimeImpl: () => Promise<ExternalApiRuntimeStatus> = async () => ({
    state: "running",
    address: "127.0.0.1:8767",
    error: null,
  });

  const integrationsApi = {
    externalApiTokenStatus: async (): Promise<CredentialStatus> => ({
      configured: true,
      stored_configured: true,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: "credential_manager",
    }),
    saveExternalApiToken: async (): Promise<CredentialStatus> => ({
      configured: true,
      stored_configured: true,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: "credential_manager",
    }),
    deleteExternalApiToken: async (): Promise<CredentialStatus> => ({
      configured: false,
      stored_configured: false,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: null,
    }),
    externalApiRuntimeStatus: async () => {
      runtimeStatusCalls += 1;
      return runtimeImpl();
    },
  };

  const { mod, runner, translate } = await bundleCardModule<
    typeof import("../src/settings/system/ExternalApiSettingsCard.tsx")
  >(t, "../src/settings/system/ExternalApiSettingsCard.tsx", { integrationsApi });

  const renderCard = () => expandTree(
    runner.render(() => mod.ExternalApiSettingsCard({
      config: { enabled: true, host: "127.0.0.1", port: 8767, require_token: true },
      saveState: "idle",
      onChange: () => {},
    })),
  );

  let tree = renderCard();
  await flushMicrotasks();
  tree = renderCard();

  const callsBeforeDelete = runtimeStatusCalls;
  runtimeImpl = async () => { throw new Error("runtime status failed"); };

  const deleteButton = findNodes(
    tree,
    (n) => n.type === "button" && collectText(n).includes(translate("settings.system.externalApi.deleteToken")),
  )[0];
  assert.ok(deleteButton, "Expected Delete token button");
  (deleteButton.props.onClick as (event?: { currentTarget?: unknown }) => void)({});
  await flushMicrotasks();
  tree = renderCard();

  assert.equal(runtimeStatusCalls, callsBeforeDelete + 1, "Deleting External API token must refresh externalApiRuntimeStatus");
  assert.ok(
    collectText(tree).includes(translate("settings.system.externalApi.statusLoadFailed")),
    "Failed runtime status refresh after delete must set runtimeStatusError",
  );
});
