import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type {
  AutomationContext,
  AutomationInput,
  AutomationListResponse,
  AutomationRule,
  AutomationRunRecord,
  AutomationUndoInfo,
} from "../src/automation/types.ts";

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
    useEffectEvent<T extends (...args: never[]) => unknown>(callback: T): T {
      const ref = hooks.useRef(callback) as { current: T };
      ref.current = callback;
      return hooks.useCallback(((...args: never[]) => ref.current(...args)) as T, []);
    },
    useId() {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = `test-id-${slot}`;
      return slots[slot] as string;
    },
    useSyncExternalStore<T>(_subscribe: unknown, getSnapshot: () => T) {
      return getSnapshot();
    },
    createContext<T>(defaultValue: T) {
      const ctx = Object.assign(
        ({ value, children }: { value: T; children?: unknown }) => {
          ctx._value = value;
          return children;
        },
        {
          _value: defaultValue,
          Provider: ({ value, children }: { value: T; children?: unknown }) => {
            ctx._value = value;
            return children;
          },
        },
      );
      return ctx;
    },
    useContext<T>(ctx: { _value: T }) {
      return ctx._value;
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

function makeRule(id: string, name: string, sortOrder: number, enabled = true): AutomationRule {
  return {
    id,
    name,
    icon: "workflow",
    color: "blue",
    enabled,
    sort_order: sortOrder,
    created_at: "2026-01-01T00:00:00Z",
    updated_at: "2026-01-01T00:00:00Z",
    definition: {
      format_version: 1,
      trigger: {
        type: "condition.matched",
        cooldown_ms: 1500,
        stop_propagation_on_match: false,
        combinator: "all",
        conditions: [],
      },
      blocks: [],
      flows: [],
    },
  };
}

const MOCK_CONTEXT = {
  world_name: "Test World",
  world_region: "jp",
  member_count: 2,
  member_names: ["Alice", "Bob"],
  muted: false,
} as unknown as AutomationContext;

function makeRun(id: string, status: AutomationRunRecord["status"] = "succeeded"): AutomationRunRecord {
  return {
    id,
    automation_id: "rule-1",
    trigger_type: "condition.matched",
    started_at: "2026-01-01T00:00:00Z",
    finished_at: "2026-01-01T00:00:01Z",
    status,
    dry_run: false,
    trace: [],
    context: MOCK_CONTEXT,
    error: null,
  };
}

function installDomEnv(t: test.TestContext) {
  const originalDocument = (globalThis as Record<string, unknown>).document;
  const originalWindow = (globalThis as Record<string, unknown>).window;
  let nextTimerId = 1;
  const timers = new Map<number, { fn: () => void; delay: number }>();

  const fakeWindow = {
    setTimeout(fn: () => void, delay = 0) {
      const id = nextTimerId++;
      timers.set(id, { fn, delay });
      return id;
    },
    clearTimeout(id: number) {
      timers.delete(id);
    },
    matchMedia() {
      return { matches: true };
    },
    addEventListener() {},
    removeEventListener() {},
    innerWidth: 1280,
    innerHeight: 800,
  };

  Object.assign(globalThis, {
    document: {
      hidden: false,
      body: { tagName: "BODY" },
      addEventListener() {},
      removeEventListener() {},
    },
    window: fakeWindow,
  });

  t.after(() => {
    if (originalDocument === undefined) Reflect.deleteProperty(globalThis, "document");
    else Object.assign(globalThis, { document: originalDocument });
    if (originalWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else Object.assign(globalThis, { window: originalWindow });
  });

  return {
    timers,
    fireAllTimers() {
      const entries = [...timers.entries()];
      timers.clear();
      for (const [, entry] of entries) {
        entry.fn();
      }
    },
  };
}

async function bundleModule<T>(
  t: test.TestContext,
  entryUrl: URL,
  globals: Record<string, unknown>,
  extraMocks?: Record<string, string>,
): Promise<T> {
  const key = `autoTest${Math.random().toString(36).slice(2)}`;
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
      name: "automation-test-mocks",
      setup(builder) {
        builder.onResolve({ filter: /.*/ }, (args) => {
          if (args.path === "react") return { path: "react", namespace: "mock" };
          if (args.path === "react/jsx-runtime") return { path: "react/jsx-runtime", namespace: "mock" };
          if (args.path === "react-dom") return { path: "react-dom", namespace: "mock" };
          if (args.path === "react-i18next") return { path: "react-i18next", namespace: "mock" };
          if (args.path === "lucide-react") return { path: "lucide-react", namespace: "mock" };
          if (extraMocks && args.path in extraMocks) {
            return { path: args.path, namespace: "extra-mock" };
          }
          return null;
        });

        builder.onLoad({ filter: /.*/, namespace: "extra-mock" }, (args) => ({
          contents: (extraMocks?.[args.path] ?? "").replaceAll("__G__", `globalThis.${key}`),
          loader: "js",
        }));

        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          const g = `globalThis.${key}`;
          if (args.path === "react") {
            return {
              contents: `
                const h = ${g}.hooks;
                export const useState = (...a) => h.useState(...a);
                export const useRef = (...a) => h.useRef(...a);
                export const useMemo = (...a) => h.useMemo(...a);
                export const useCallback = (...a) => h.useCallback(...a);
                export const useEffect = (...a) => h.useEffect(...a);
                export const useLayoutEffect = (...a) => h.useLayoutEffect(...a);
                export const useEffectEvent = (...a) => h.useEffectEvent(...a);
                export const useId = (...a) => h.useId(...a);
                export const useSyncExternalStore = (...a) => h.useSyncExternalStore(...a);
                export const createContext = (...a) => h.createContext(...a);
                export const useContext = (...a) => h.useContext(...a);
                export const Fragment = ({ children }) => children;
                export default { useState, useRef, useMemo, useCallback, useEffect, useLayoutEffect, useEffectEvent, useId, useSyncExternalStore, createContext, useContext, Fragment };
              `,
              loader: "js",
            };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: `
                export const Fragment = ({ children }) => children;
                export function jsx(type, props) { return { type, props: props ?? {} }; }
                export function jsxs(type, props) { return { type, props: props ?? {} }; }
              `,
              loader: "js",
            };
          }
          if (args.path === "react-dom") {
            return {
              contents: `
                export function createPortal(children) { return children; }
                export function flushSync(fn) { return fn(); }
              `,
              loader: "js",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `
                export function useTranslation() {
                  return { t: (k, params) => params ? k + ":" + JSON.stringify(params) : k };
                }
              `,
              loader: "js",
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "icon:" + name, props: props ?? {} });
                export const Activity = icon("Activity");
                export const ArrowDown = icon("ArrowDown");
                export const ArrowLeft = icon("ArrowLeft");
                export const ArrowLeftRight = icon("ArrowLeftRight");
                export const ArrowRight = icon("ArrowRight");
                export const ArrowUp = icon("ArrowUp");
                export const AudioLines = icon("AudioLines");
                export const Bell = icon("Bell");
                export const BellRing = icon("BellRing");
                export const Blocks = icon("Blocks");
                export const BookOpenText = icon("BookOpenText");
                export const Bot = icon("Bot");
                export const Calendar = icon("Calendar");
                export const Check = icon("Check");
                export const ChevronDown = icon("ChevronDown");
                export const ChevronUp = icon("ChevronUp");
                export const Clock = icon("Clock");
                export const Copy = icon("Copy");
                export const EyeOff = icon("EyeOff");
                export const FlaskConical = icon("FlaskConical");
                export const GitBranch = icon("GitBranch");
                export const Globe = icon("Globe");
                export const GripVertical = icon("GripVertical");
                export const Hand = icon("Hand");
                export const History = icon("History");
                export const Info = icon("Info");
                export const Languages = icon("Languages");
                export const Layers3 = icon("Layers3");
                export const LayoutGrid = icon("LayoutGrid");
                export const ListFilter = icon("ListFilter");
                export const LoaderCircle = icon("LoaderCircle");
                export const LogOut = icon("LogOut");
                export const MapPin = icon("MapPin");
                export const MessageSquarePlus = icon("MessageSquarePlus");
                export const MessageSquareText = icon("MessageSquareText");
                export const Mic = icon("Mic");
                export const MicOff = icon("MicOff");
                export const Minus = icon("Minus");
                export const Monitor = icon("Monitor");
                export const OctagonX = icon("OctagonX");
                export const PanelRightClose = icon("PanelRightClose");
                export const PanelRightOpen = icon("PanelRightOpen");
                export const Pause = icon("Pause");
                export const Play = icon("Play");
                export const Plus = icon("Plus");
                export const Radio = icon("Radio");
                export const Redo2 = icon("Redo2");
                export const RefreshCw = icon("RefreshCw");
                export const RotateCcw = icon("RotateCcw");
                export const Save = icon("Save");
                export const Search = icon("Search");
                export const Shield = icon("Shield");
                export const Sliders = icon("Sliders");
                export const SlidersHorizontal = icon("SlidersHorizontal");
                export const Timer = icon("Timer");
                export const Trash2 = icon("Trash2");
                export const TriangleAlert = icon("TriangleAlert");
                export const Undo2 = icon("Undo2");
                export const Users = icon("Users");
                export const Workflow = icon("Workflow");
                export const X = icon("X");
                export const Zap = icon("Zap");
              `,
              loader: "js",
            };
          }
          return null;
        });
      },
    }],
  });

  const code = bundle.outputFiles[0].text;
  const dataUrl = `data:text/javascript;base64,${Buffer.from(code).toString("base64")}`;
  return import(dataUrl) as Promise<T>;
}

test("useAutomationWorkspace records errors on mutations, exposes clearError/reportError, and rolls back reorderRules", async (t) => {
  const runner = createHookRunner();
  const ruleA = makeRule("a", "Rule A", 0, true);
  const ruleB = makeRule("b", "Rule B", 1, true);
  const undoInfo: AutomationUndoInfo = { automation_name: "Rule A", created_at: "2026-01-01T00:00:00Z" };

  let failReorder = true;
  let failCreate = true;
  let failUpdate = true;
  let failToggle = true;
  let failDelete = true;
  let failPaused = true;
  let failRun = true;
  let failUndo = true;

  const automationApi = {
    async list(): Promise<AutomationListResponse> {
      return { automations: [ruleA, ruleB], paused: false, undo: undoInfo, context: MOCK_CONTEXT };
    },
    async create(input: AutomationInput) {
      if (failCreate) throw new Error("create failed");
      return makeRule("c", input.name, 2);
    },
    async update() {
      if (failUpdate) throw new Error("update failed");
      return ruleA;
    },
    async setEnabled() {
      if (failToggle) throw new Error("toggle failed");
      return { ok: true, enabled: false };
    },
    async delete() {
      if (failDelete) throw new Error("delete failed");
      return { ok: true };
    },
    async reorder() {
      if (failReorder) throw new Error("reorder failed");
      return { ok: true };
    },
    async setPaused() {
      if (failPaused) throw new Error("pause failed");
      return { paused: true };
    },
    async runNow() {
      if (failRun) throw new Error("run failed");
      return { run: makeRun("r1"), undo: undoInfo };
    },
    async undo() {
      if (failUndo) throw new Error("undo failed");
      return { undone: true, automation_name: "Rule A" };
    },
    async test() {
      return makeRun("r1");
    },
    async runs() {
      return [];
    },
  };

  const mod = await bundleModule<{ useAutomationWorkspace: (active: boolean) => Record<string, unknown> }>(
    t,
    new URL("../src/automation/useAutomationWorkspace.ts", import.meta.url),
    { hooks: runner.hooks, automationApi },
    {
      "./api": "export const automationApi = __G__.automationApi;",
      "../core-client/useCoreEventStream": "export const subscribeCoreAutomationExecuted = () => () => {};",
    },
  );

  let ws = runner.render(() => mod.useAutomationWorkspace(true));
  await flushMicrotasks();
  ws = runner.render(() => mod.useAutomationWorkspace(true));

  assert.equal((ws.rules as AutomationRule[]).length, 2);
  assert.equal(ws.error, null);

  // reorderRules optimistic update + rollback on rejection
  await assert.rejects(() => (ws.reorderRules as (ids: string[]) => Promise<void>)(["b", "a"]), /reorder failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "reorder failed");
  assert.deepEqual(
    (ws.rules as AutomationRule[]).map((r) => [r.id, r.sort_order]),
    [["a", 0], ["b", 1]],
  );

  // clearError clears error
  (ws.clearError as () => void)();
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, null);

  // toggleRule rolls back enabled and stores error
  await assert.rejects(() => (ws.toggleRule as (id: string, enabled: boolean) => Promise<void>)("a", false), /toggle failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "toggle failed");
  assert.equal((ws.rules as AutomationRule[])[0].enabled, true);

  // createRule, updateRule, deleteRule, togglePaused, runRuleNow, undoLast all record error
  await assert.rejects(() => (ws.createRule as (input: AutomationInput) => Promise<unknown>)({ name: "x", icon: "workflow", color: "blue", enabled: true, definition: ruleA.definition }), /create failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "create failed");

  await assert.rejects(() => (ws.updateRule as (id: string, input: AutomationInput) => Promise<unknown>)("a", { name: "x", icon: "workflow", color: "blue", enabled: true, definition: ruleA.definition }), /update failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "update failed");

  await assert.rejects(() => (ws.deleteRule as (id: string) => Promise<void>)("a"), /delete failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "delete failed");

  await assert.rejects(() => (ws.togglePaused as (p: boolean) => Promise<void>)(true), /pause failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "pause failed");

  await assert.rejects(() => (ws.runRuleNow as (id: string) => Promise<unknown>)("a"), /run failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "run failed");

  await assert.rejects(() => (ws.undoLast as () => Promise<unknown>)(), /undo failed/);
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "undo failed");

  // reportError sets external error and clearError clears it
  (ws.reportError as (reason: unknown) => void)(new Error("wrist sync failed"));
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, "wrist sync failed");

  (ws.clearError as () => void)();
  ws = runner.render(() => mod.useAutomationWorkspace(true));
  assert.equal(ws.error, null);

  failReorder = false;
  failCreate = false;
  failUpdate = false;
  failToggle = false;
  failDelete = false;
  failPaused = false;
  failRun = false;
  failUndo = false;
});

test("UndoToast preserves sync onUndo, pauses timer while async onUndo runs, and shows retry/close on rejection", async (t) => {
  const dom = installDomEnv(t);
  const runner = createHookRunner();

  const mod = await bundleModule<{
    UndoToastProvider: (props: { children: unknown }) => VNode;
    useUndoToast: () => { showUndoToast: (opts: { message: string; undoLabel?: string; onUndo: () => void | Promise<void> }) => void };
  }>(
    t,
    new URL("../src/shared/ui/UndoToast.tsx", import.meta.url),
    { hooks: runner.hooks },
    {
      "../hooks/use-animated-presence": `
        export function useAnimatedPresence(value) {
          return { mounted: Boolean(value), closing: false, value };
        }
      `,
    },
  );

  let api!: { showUndoToast: (opts: { message: string; undoLabel?: string; onUndo: () => void | Promise<void> }) => void };
  function Harness() {
    api = mod.useUndoToast();
    return null;
  }

  const renderTree = () => runner.render(() => expandTree(mod.UndoToastProvider({ children: { type: Harness, props: {} } })));

  // 1. Synchronous onUndo dismisses immediately
  renderTree();
  let syncCalled = 0;
  api.showUndoToast({
    message: "Deleted item",
    onUndo: () => {
      syncCalled += 1;
    },
  });
  let tree = renderTree();
  let actionBtn = findNodes(tree, (n) => hasClass(n, "undo-toast-action"))[0];
  assert.ok(actionBtn);
  (actionBtn.props.onClick as () => void)();
  assert.equal(syncCalled, 1);
  tree = renderTree();
  assert.equal(findNodes(tree, (n) => hasClass(n, "undo-toast")).length, 0);

  // 2. Async onUndo: pauses auto-dismiss, disables Undo while pending, keeps toast on reject with Retry/Close
  let attempt = 0;
  const firstAttempt = createDeferred<void>();
  const secondAttempt = createDeferred<void>();
  api.showUndoToast({
    message: "Deleted automation",
    onUndo: () => {
      attempt += 1;
      return attempt === 1 ? firstAttempt.promise : secondAttempt.promise;
    },
  });

  tree = renderTree();
  assert.equal(dom.timers.size, 1, "auto-dismiss timer starts when toast mounts");
  actionBtn = findNodes(tree, (n) => hasClass(n, "undo-toast-action"))[0];
  (actionBtn.props.onClick as () => void)();

  // While pending: toast stays mounted, timer is paused/cleared, button is disabled and aria-busy
  tree = renderTree();
  assert.equal(findNodes(tree, (n) => hasClass(n, "undo-toast")).length, 1);
  assert.equal(dom.timers.size, 0, "auto-dismiss timer pauses while async undo is pending");
  actionBtn = findNodes(tree, (n) => hasClass(n, "undo-toast-action"))[0];
  assert.equal(actionBtn.props.disabled, true);
  assert.equal(actionBtn.props["aria-busy"], true);

  // Reject first attempt -> toast stays mounted with inline error and Retry button
  firstAttempt.reject(new Error("Core offline"));
  await flushMicrotasks();
  tree = renderTree();

  const toastNode = findNodes(tree, (n) => hasClass(n, "undo-toast"))[0];
  assert.ok(toastNode);
  assert.equal(hasClass(toastNode, "is-error"), true);
  assert.equal(dom.timers.size, 0, "auto-dismiss timer stays paused on undo error");

  const errorNode = findNodes(tree, (n) => hasClass(n, "undo-toast-error"))[0];
  assert.ok(errorNode);
  assert.equal(textContent(errorNode), "Core offline");

  actionBtn = findNodes(tree, (n) => hasClass(n, "undo-toast-action"))[0];
  assert.equal(actionBtn.props.disabled, false);
  assert.ok(textContent(actionBtn).includes("common.retry"));

  // Retry succeeds -> dismisses toast
  (actionBtn.props.onClick as () => void)();
  tree = renderTree();
  assert.equal(attempt, 2);
  secondAttempt.resolve();
  await flushMicrotasks();
  tree = renderTree();
  assert.equal(findNodes(tree, (n) => hasClass(n, "undo-toast")).length, 0);
});

test("AutomationToastBridge surfaces automationApi.undo rejections and undone=false via UndoToast", async (t) => {
  installDomEnv(t);
  const runner = createHookRunner();
  let capturedListener: ((event: unknown) => void) | null = null;
  let capturedToast: { onUndo: () => void | Promise<void> } | null = null;
  let undoImpl: () => Promise<{ undone: boolean; automation_name: string | null }> = async () => {
    throw new Error("undo endpoint 500");
  };

  const mod = await bundleModule<{ AutomationToastBridge: (props: { enabled: boolean }) => null }>(
    t,
    new URL("../src/automation/AutomationToastBridge.tsx", import.meta.url),
    {
      hooks: runner.hooks,
      subscribe(fn: (event: unknown) => void) {
        capturedListener = fn;
        return () => {};
      },
      showUndoToast(opts: { onUndo: () => void | Promise<void> }) {
        capturedToast = opts;
      },
      automationApi: {
        undo: () => undoImpl(),
      },
    },
    {
      "../core-client/useCoreEventStream": "export const subscribeCoreAutomationExecuted = (fn) => __G__.subscribe(fn);",
      "../shared/ui/UndoToast": "export const useUndoToast = () => ({ showUndoToast: __G__.showUndoToast });",
      "./api": "export const automationApi = __G__.automationApi;",
      "../shared/system-notifications": `
        export const useSystemNotificationPreferences = () => ({});
        export const planAutomationNotifications = () => ({
          inAppToast: { message: "Automation ran", undoAvailable: true },
          systemNotifications: [],
        });
        export const sendSystemNotification = async () => {};
      `,
    },
  );

  runner.render(() => mod.AutomationToastBridge({ enabled: true }));
  const listener = capturedListener as ((event: unknown) => void) | null;
  assert.ok(listener);

  listener({ automation_name: "Demo" });
  const toast = capturedToast as { onUndo: () => void | Promise<void> } | null;
  assert.ok(toast);

  // Rejecting automationApi.undo propagates cleanly to UndoToast's promise handler
  await assert.rejects(() => Promise.resolve(toast.onUndo()), /undo endpoint 500/);

  // Returning undone=false throws localized fallback error
  undoImpl = async () => ({ undone: false, automation_name: null });
  await assert.rejects(() => Promise.resolve(toast.onUndo()), /automation\.toast\.undoFailed/);
});

test("AutomationWorkspace shows dismissible InlineAlert, guards rapid double-clicks, and recovers on failed delete", async (t) => {
  const dom = installDomEnv(t);
  const runner = createHookRunner();
  const ruleA = makeRule("a", "Rule A", 0);
  const ruleB = makeRule("b", "Rule B", 1);

  const createDeferred1 = createDeferred<AutomationRule>();
  const deleteDeferred1 = createDeferred<{ ok: boolean }>();
  const wristDeferred1 = createDeferred<void>();

  let createCalls = 0;
  let deleteCalls = 0;
  let wristCalls = 0;
  let shownToast: { onUndo: () => void | Promise<void> } | null = null;

  const automationApi = {
    async list(): Promise<AutomationListResponse> {
      return { automations: [ruleA, ruleB], paused: false, undo: null, context: MOCK_CONTEXT };
    },
    create() {
      createCalls += 1;
      return createDeferred1.promise;
    },
    async update() {
      return ruleA;
    },
    async setEnabled() {
      return { ok: true, enabled: true };
    },
    delete() {
      deleteCalls += 1;
      return deleteDeferred1.promise;
    },
    async reorder() {
      return { ok: true };
    },
    async setPaused() {
      return { paused: true };
    },
    async runNow() {
      return { run: makeRun("r1"), undo: null };
    },
    async undo() {
      return { undone: true, automation_name: null };
    },
    async test() {
      return makeRun("r1");
    },
    async runs() {
      return [];
    },
  };

  const mod = await bundleModule<{
    AutomationWorkspace: (props: {
      active: boolean;
      presets: [];
      vrOverlayEnabled: boolean;
      wristMenuItems: string[];
      onUpdateWristMenuItems: (items: string[]) => Promise<void>;
    }) => VNode;
  }>(
    t,
    new URL("../src/automation/components/AutomationWorkspace.tsx", import.meta.url),
    {
      hooks: runner.hooks,
      automationApi,
      showUndoToast(opts: { onUndo: () => void | Promise<void> }) {
        shownToast = opts;
      },
    },
    {
      "./api": "export const automationApi = __G__.automationApi;",
      "../api": "export const automationApi = __G__.automationApi;",
      "../core-client/useCoreEventStream": "export const subscribeCoreAutomationExecuted = () => () => {};",
      "../../core-client/useCoreEventStream": "export const subscribeCoreAutomationExecuted = () => () => {};",
      "../../core-client/health-store": `
        export const sameLanguageSession = () => true;
        export const useHealthSelector = () => null;
      `,
      "../../shared/ui/UndoToast": "export const useUndoToast = () => ({ showUndoToast: __G__.showUndoToast });",
      "./AutomationEditor": `
        export const AutomationEditor = () => ({ type: "div", props: { className: "mock-editor" } });
        export const renderAutomationIcon = () => null;
      `,
    },
  );

  const onUpdateWristMenuItems = () => {
    wristCalls += 1;
    return wristDeferred1.promise;
  };

  const renderWorkspace = () =>
    expandTree(
      runner.render(() =>
        mod.AutomationWorkspace({
          active: true,
          presets: [],
          vrOverlayEnabled: true,
          wristMenuItems: ["wrist", "automation:a"],
          onUpdateWristMenuItems,
        }),
      ),
    );

  renderWorkspace();
  await flushMicrotasks();
  let tree = renderWorkspace();

  // Rapid double-click on New dispatches only one createRule call
  const newBtn = findNodes(tree, (n) => n.type === "button" && textContent(n).includes("automation.actions.new"))[0];
  assert.ok(newBtn);
  (newBtn.props.onClick as () => void)();
  (newBtn.props.onClick as () => void)();
  assert.equal(createCalls, 1);

  // Reject create -> dismissible InlineAlert appears
  createDeferred1.reject(new Error("create boom"));
  await flushMicrotasks();
  tree = renderWorkspace();

  let alert = findNodes(tree, (n) => hasClass(n, "inline-alert"))[0];
  assert.ok(alert);
  assert.ok(textContent(alert).includes("create boom"));

  // Dismiss alert via close button
  const closeBtn = findNodes(alert, (n) => hasClass(n, "inline-alert-close"))[0];
  assert.ok(closeBtn);
  (closeBtn.props.onClick as () => void)();
  tree = renderWorkspace();
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 0);

  // Rapid double-click on Delete during scheduleRemove exit window + in-flight delete dispatches only one deleteRule call
  let deleteBtns = findNodes(tree, (n) => n.type === "button" && n.props["aria-label"] === "common.delete");
  assert.equal(deleteBtns.length, 2);
  (deleteBtns[0].props.onClick as () => void)();
  (deleteBtns[0].props.onClick as () => void)();
  assert.equal(deleteCalls, 0, "delete waits for scheduleRemove exit timer");

  tree = renderWorkspace();
  deleteBtns = findNodes(tree, (n) => n.type === "button" && n.props["aria-label"] === "common.delete");
  assert.equal(deleteBtns[0].props.disabled, true);

  // Fire scheduleRemove timer -> dispatches exactly one delete call, and clicking again while in-flight is ignored
  dom.fireAllTimers();
  assert.equal(deleteCalls, 1);
  (deleteBtns[0].props.onClick as () => void)();
  assert.equal(deleteCalls, 1);

  tree = renderWorkspace();
  deleteBtns = findNodes(tree, (n) => n.type === "button" && n.props["aria-label"] === "common.delete");
  assert.equal(deleteBtns[0].props.disabled, true, "delete button stays disabled while async delete is in flight");

  deleteDeferred1.reject(new Error("delete boom"));
  await flushMicrotasks();
  tree = renderWorkspace();

  alert = findNodes(tree, (n) => hasClass(n, "inline-alert"))[0];
  assert.ok(alert);
  assert.ok(textContent(alert).includes("delete boom"));
  deleteBtns = findNodes(tree, (n) => n.type === "button" && n.props["aria-label"] === "common.delete");
  assert.equal(deleteBtns.length, 2, "failed delete preserves the card");
  assert.equal(deleteBtns[0].props.disabled, false, "failed delete re-enables the delete button");
  assert.equal(shownToast, null);

  // Wrist-pin toggle failure surfaces in dismissible InlineAlert
  const wristBtns = findNodes(
    tree,
    (n) => n.type === "button" && n.props["aria-label"] === "automation.vrMenu.removeTooltip",
  );
  assert.equal(wristBtns.length, 1);
  (wristBtns[0].props.onClick as () => void)();
  (wristBtns[0].props.onClick as () => void)();
  assert.equal(wristCalls, 1);

  wristDeferred1.reject(new Error("wrist boom"));
  await flushMicrotasks();
  tree = renderWorkspace();
  alert = findNodes(tree, (n) => hasClass(n, "inline-alert"))[0];
  assert.ok(alert);
  assert.ok(textContent(alert).includes("wrist boom"));
});

test("AutomationEditor history drawer renders loading, error with retry, preserves runs on refresh failure, and empty state only after empty success", async (t) => {
  installDomEnv(t);
  const runner = createHookRunner();
  const rule = makeRule("rule-1", "Rule 1", 0);

  let loadCalls = 0;
  let currentDeferred = createDeferred<AutomationRunRecord[]>();

  const mod = await bundleModule<{
    AutomationEditor: (props: Record<string, unknown>) => VNode;
  }>(
    t,
    new URL("../src/automation/components/AutomationEditor.tsx", import.meta.url),
    { hooks: runner.hooks },
    {
      "../../shared/hooks/use-animated-list": `
        export const useAnimatedList = () => ({
          bindContainerRef: () => {},
          bindItemRef: () => () => {},
          isRemoving: () => false,
          scheduleRemove: (_k, fn) => fn(),
          clearPendingRemovals: () => {},
        });
      `,
      "../../shared/hooks/use-animated-presence": `
        export const useAnimatedPresence = (open) => ({ mounted: Boolean(open), closing: false, value: open });
      `,
      "../../shared/hooks/use-confirm-action": "export const useConfirmAction = () => async () => true;",
      "../../shared/hooks/use-dismissible-layer": "export const useDismissibleLayer = () => {};",
      "../../shared/hooks/use-scroll-edges": "export const useScrollEdges = () => ({ update: () => {} });",
      "../../shared/ui/UndoToast": "export const useUndoToast = () => ({ showUndoToast: () => {}, dismissUndoToast: () => {} });",
      "../../shared/ui/DropdownField": "export const DropdownField = () => null;",
      "../../shared/ui/LanguagePicker": "export const LanguagePicker = () => null;",
      "../../shared/ui/SegmentedToggleGroup": "export const SegmentedToggleGroup = () => null;",
      "../../shared/ui/UniTextIcon": "export const UniTextIcon = () => null;",
      "./AutomationAiChat": "export const AutomationAiChat = () => null;",
    },
  );

  const renderEditor = () =>
    expandTree(
      runner.render(() =>
        mod.AutomationEditor({
          rule,
          presets: [],
          liveContext: null,
          onBack: () => {},
          onSave: async () => rule,
          onRunNow: async () => makeRun("r1"),
          onTest: async () => makeRun("r1"),
          onLoadRuns: () => {
            loadCalls += 1;
            return currentDeferred.promise;
          },
        }),
      ),
    );

  let tree = renderEditor();

  // Open history drawer
  const historyBtn = findNodes(
    tree,
    (n) => n.type === "button" && n.props["data-tooltip"] === "automation.actions.history",
  )[0];
  assert.ok(historyBtn);
  (historyBtn.props.onClick as () => void)();
  tree = renderEditor();

  // 1. Loading state (no empty flash)
  assert.equal(loadCalls, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-loading")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-empty")).length, 0);

  // 2. Fetch rejects -> InlineAlert with Retry, still no empty state
  currentDeferred.reject(new Error("history load failed"));
  await flushMicrotasks();
  tree = renderEditor();

  let alert = findNodes(tree, (n) => hasClass(n, "automation-history-alert"))[0];
  assert.ok(alert);
  assert.ok(textContent(alert).includes("history load failed"));
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-empty")).length, 0);

  // 3. Click Retry -> succeeds with empty list -> shows automation.history.empty
  currentDeferred = createDeferred<AutomationRunRecord[]>();
  const retryBtn = findNodes(alert, (n) => hasClass(n, "inline-alert-action"))[0];
  assert.ok(retryBtn);
  assert.ok(textContent(retryBtn).includes("common.retry"));
  (retryBtn.props.onClick as () => void)();
  tree = renderEditor();
  assert.equal(loadCalls, 2);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-loading")).length, 1);

  currentDeferred.resolve([]);
  await flushMicrotasks();
  tree = renderEditor();
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-empty")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-alert")).length, 0);

  // 4. Load non-empty runs, then manual refresh fails -> keeps prior runs and shows error alert above list
  currentDeferred = createDeferred<AutomationRunRecord[]>();
  let refreshBtn = findNodes(
    tree,
    (n) => n.type === "button" && n.props["aria-label"] === "common.refresh",
  )[0];
  assert.ok(refreshBtn);
  (refreshBtn.props.onClick as () => void)();
  currentDeferred.resolve([makeRun("run-1")]);
  await flushMicrotasks();
  tree = renderEditor();
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-item")).length, 1);

  currentDeferred = createDeferred<AutomationRunRecord[]>();
  refreshBtn = findNodes(
    tree,
    (n) => n.type === "button" && n.props["aria-label"] === "common.refresh",
  )[0];
  (refreshBtn.props.onClick as () => void)();
  currentDeferred.reject(new Error("transient refresh error"));
  await flushMicrotasks();
  tree = renderEditor();

  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-history-item")).length, 1, "existing runs stay visible");
  alert = findNodes(tree, (n) => hasClass(n, "automation-history-alert"))[0];
  assert.ok(alert);
  assert.ok(textContent(alert).includes("transient refresh error"));
});

test("AutomationWorkspace avoids EmptyState flash while loading, preserves cached state on remount, and keeps outer surface static", async (t) => {
  installDomEnv(t);
  const ruleA = makeRule("a", "Rule A", 0, true);
  const ruleB = makeRule("b", "Rule B", 1, false);
  const undoInfo: AutomationUndoInfo = { automation_name: "Rule A", created_at: "2026-01-01T00:00:00Z" };

  let currentRunner = createHookRunner();
  let listCalls = 0;
  let listDeferred = createDeferred<AutomationListResponse>();

  const automationApi = {
    list() {
      listCalls += 1;
      return listDeferred.promise;
    },
    async create() {
      return ruleA;
    },
    async update() {
      return ruleA;
    },
    async setEnabled() {
      return { ok: true, enabled: true };
    },
    async delete() {
      return { ok: true };
    },
    async reorder() {
      return { ok: true };
    },
    async setPaused() {
      return { paused: false };
    },
    async runNow() {
      return { run: makeRun("r1"), undo: null };
    },
    async undo() {
      return { undone: true, automation_name: null };
    },
    async test() {
      return makeRun("r1");
    },
    async runs() {
      return [];
    },
  };

  const mod = await bundleModule<{
    AutomationWorkspace: (props: { active: boolean; presets: [] }) => VNode;
  }>(
    t,
    new URL("../src/automation/components/AutomationWorkspace.tsx", import.meta.url),
    {
      hooks: new Proxy(
        {},
        {
          get(_target, prop) {
            return (currentRunner.hooks as Record<PropertyKey, unknown>)[prop];
          },
        },
      ),
      automationApi,
    },
    {
      "./api": "export const automationApi = __G__.automationApi;",
      "../api": "export const automationApi = __G__.automationApi;",
      "../core-client/useCoreEventStream": "export const subscribeCoreAutomationExecuted = () => () => {};",
      "../../core-client/useCoreEventStream": "export const subscribeCoreAutomationExecuted = () => () => {};",
      "../../core-client/health-store": `
        export const sameLanguageSession = () => true;
        export const useHealthSelector = () => null;
      `,
      "../../shared/ui/UndoToast": "export const useUndoToast = () => ({ showUndoToast: () => {} });",
      "./AutomationEditor": `
        export const AutomationEditor = () => ({ type: "div", props: { className: "mock-editor" } });
        export const renderAutomationIcon = () => null;
      `,
    },
  );

  const renderWorkspace = () =>
    expandTree(
      currentRunner.render(() =>
        mod.AutomationWorkspace({
          active: true,
          presets: [],
        }),
      ),
    );

  // 1. Cold load before automationApi.list() resolves: no EmptyState flash, static outer surface
  let tree = renderWorkspace();
  assert.equal(listCalls, 1);
  const surface = findNodes(tree, (n) => hasClass(n, "automation-surface"))[0];
  assert.ok(surface, "outer .automation-surface renders");
  assert.equal(hasClass(surface, "automation-view-enter"), false, "outer .automation-surface must stay static");
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-empty-state")).length, 0, "no EmptyState flash while loading");
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-loading-state")).length, 1, "loading state renders during cold load");
  assert.equal(findNodes(tree, (n) => hasClass(n, "status-chip")).length, 0, "count chip waits for initial load");

  // 2. Initial load error: InlineAlert renders, still no misleading EmptyState
  listDeferred.reject(new Error("initial list failed"));
  await flushMicrotasks();
  tree = renderWorkspace();
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-empty-state")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-loading-state")).length, 0);

  // 3. Refresh succeeds with empty list -> EmptyState renders
  listDeferred = createDeferred<AutomationListResponse>();
  const refreshBtn = findNodes(tree, (n) => n.type === "button" && n.props["aria-label"] === "common.refresh")[0];
  assert.ok(refreshBtn);
  (refreshBtn.props.onClick as () => void)();
  listDeferred.resolve({ automations: [], paused: false, undo: null, context: MOCK_CONTEXT });
  await flushMicrotasks();
  tree = renderWorkspace();
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-empty-state")).length, 1);
  assert.equal(textContent(findNodes(tree, (n) => hasClass(n, "status-chip"))[0]), "0");

  // 4. Refresh populates rules + undo + context, then unmount & remount (page switch)
  listDeferred = createDeferred<AutomationListResponse>();
  const refreshBtn2 = findNodes(tree, (n) => n.type === "button" && n.props["aria-label"] === "common.refresh")[0];
  (refreshBtn2.props.onClick as () => void)();
  listDeferred.resolve({ automations: [ruleA, ruleB], paused: true, undo: undoInfo, context: MOCK_CONTEXT });
  await flushMicrotasks();
  tree = renderWorkspace();
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-shortcut-card")).length, 2);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-undo-btn")).length, 1);

  // Simulate switching away to another page and returning (full unmount + remount with pending background refresh)
  currentRunner.unmount();
  currentRunner = createHookRunner();
  listDeferred = createDeferred<AutomationListResponse>();

  tree = renderWorkspace();
  assert.equal(listCalls, 4, "background refresh triggered on remount");
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-empty-state")).length, 0, "no EmptyState flash on remount");
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-loading-state")).length, 0, "no loading flash on cached remount");
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-shortcut-card")).length, 2, "cached rules render on frame 1");
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-undo-btn")).length, 1, "cached undo button renders on frame 1");
  assert.equal(textContent(findNodes(tree, (n) => hasClass(n, "status-chip"))[0]), "2");
  assert.ok(textContent(tree).includes("Test World"), "cached context world name renders on frame 1");

  // Background refresh resolves cleanly
  listDeferred.resolve({ automations: [ruleA], paused: false, undo: null, context: MOCK_CONTEXT });
  await flushMicrotasks();
  tree = renderWorkspace();
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-shortcut-card")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "automation-undo-btn")).length, 0);
});
