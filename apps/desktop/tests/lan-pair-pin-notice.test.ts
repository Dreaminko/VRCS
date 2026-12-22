import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { LanPairingPinEvent, LanPairingPinStatus } from "../src/integrations/types.ts";

const desktopShellSource = readFileSync(new URL("../src/app/DesktopShell.tsx", import.meta.url), "utf8");
const lanNoticeSource = readFileSync(new URL("../src/integrations/LanPairPinNotice.tsx", import.meta.url), "utf8");
const lanNoticeCss = readFileSync(new URL("../src/styles/layout/lan-pair-pin-notice.css", import.meta.url), "utf8");
const updateNoticeCss = readFileSync(new URL("../src/styles/layout/update-notice.css", import.meta.url), "utf8");

type VNode = {
  type: unknown;
  props: Record<string, unknown>;
  children: unknown[];
};

function collectNodes(node: unknown, predicate: (node: VNode) => boolean, output: VNode[] = []): VNode[] {
  if (!node || typeof node !== "object") return output;
  if (Array.isArray(node)) {
    for (const item of node) collectNodes(item, predicate, output);
    return output;
  }
  const vnode = node as VNode;
  if (predicate(vnode)) output.push(vnode);
  if (Array.isArray(vnode.children)) {
    for (const child of vnode.children) collectNodes(child, predicate, output);
  } else if (vnode.props && "children" in vnode.props) {
    collectNodes(vnode.props.children, predicate, output);
  }
  return output;
}

function textContent(node: unknown): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (!node || typeof node !== "object") return "";
  if (Array.isArray(node)) return node.map(textContent).join("");
  const vnode = node as VNode;
  if (Array.isArray(vnode.children)) return vnode.children.map(textContent).join("");
  if (vnode.props && "children" in vnode.props) return textContent(vnode.props.children);
  return "";
}

function depsChanged(prev: unknown[] | undefined, next: unknown[] | undefined): boolean {
  if (!prev || !next || prev.length !== next.length) return true;
  return next.some((value, index) => !Object.is(value, prev[index]));
}

interface TimerRecord {
  id: number;
  kind: "timeout" | "interval";
  delay: number;
  callback: () => void;
  cleared: boolean;
}

async function mountLanPairPinNotice(
  t: test.TestContext,
  options: {
    strictMode?: boolean;
    cancelImpl?: () => Promise<void>;
    clipboardWriteImpl?: (text: string) => Promise<void>;
  } = {},
) {
  const strictMode = options.strictMode ?? false;
  const key = `lanPinNoticeTest${Math.random().toString(36).slice(2)}`;

  let nextTimerId = 1;
  const timers = new Map<number, TimerRecord>();
  let inStateUpdater = false;
  let timersCreatedInUpdater = 0;

  const prevWindow = globalThis.window;
  const prevNavigator = Object.getOwnPropertyDescriptor(globalThis, "navigator");

  const fakeWindow = {
    setTimeout(callback: () => void, delay = 0) {
      if (inStateUpdater) timersCreatedInUpdater += 1;
      const id = nextTimerId++;
      timers.set(id, { id, kind: "timeout", delay, callback, cleared: false });
      return id;
    },
    clearTimeout(id: number) {
      const record = timers.get(id);
      if (record) {
        record.cleared = true;
        timers.delete(id);
      }
    },
    setInterval(callback: () => void, delay = 0) {
      const id = nextTimerId++;
      timers.set(id, { id, kind: "interval", delay, callback, cleared: false });
      return id;
    },
    clearInterval(id: number) {
      const record = timers.get(id);
      if (record) {
        record.cleared = true;
        timers.delete(id);
      }
    },
  };

  let clipboardWriteImpl = options.clipboardWriteImpl ?? (async () => undefined);
  let cancelImpl = options.cancelImpl ?? (async () => undefined);
  let cancelCalls = 0;
  let subscriber: ((event: LanPairingPinEvent) => void) | null = null;

  Object.defineProperty(globalThis, "window", { value: fakeWindow, configurable: true, writable: true });
  Object.defineProperty(globalThis, "navigator", {
    value: {
      clipboard: {
        writeText: (text: string) => clipboardWriteImpl(text),
      },
    },
    configurable: true,
    writable: true,
  });

  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
    if (prevWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else Object.defineProperty(globalThis, "window", { value: prevWindow, configurable: true, writable: true });
    if (prevNavigator) Object.defineProperty(globalThis, "navigator", prevNavigator);
    else Reflect.deleteProperty(globalThis, "navigator");
  });

  const states: unknown[] = [];
  const refs: Array<{ current: unknown }> = [];
  const callbacks: Array<{ fn: unknown; deps?: unknown[] }> = [];
  const effects: Array<{ fn: () => void | (() => void); deps?: unknown[]; cleanup?: () => void; pending: boolean }> = [];
  let stateCursor = 0;
  let refCursor = 0;
  let callbackCursor = 0;
  let effectCursor = 0;

  let currentProps = { enabled: true, lanServerEnabled: true };
  let lastTree: unknown = null;
  let componentFn: ((props: { enabled: boolean; lanServerEnabled: boolean }) => unknown) | null = null;

  const hooks = {
    useState<T>(initial: T | (() => T)) {
      const index = stateCursor++;
      if (!(index in states)) {
        states[index] = typeof initial === "function" ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((current: T) => T)) => {
        if (typeof next === "function") {
          const updater = next as (current: T) => T;
          const current = states[index] as T;
          inStateUpdater = true;
          try {
            if (strictMode) {
              updater(current);
            }
            states[index] = updater(current);
          } finally {
            inStateUpdater = false;
          }
        } else {
          states[index] = next;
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

  const jsx = (type: unknown, props: Record<string, unknown> | null): VNode => {
    const resolvedProps = props ?? {};
    const children = resolvedProps.children === undefined
      ? []
      : Array.isArray(resolvedProps.children)
        ? resolvedProps.children
        : [resolvedProps.children];
    return { type, props: resolvedProps, children };
  };

  const InlineAlertStub = ({ tone, compact, className, children }: Record<string, unknown>) =>
    jsx("inline-alert", { tone, compact, className, children });

  Object.assign(globalThis, {
    [key]: {
      hooks,
      jsx,
      InlineAlertStub,
      subscribe: (listener: (event: LanPairingPinEvent) => void) => {
        subscriber = listener;
        return () => {
          if (subscriber === listener) subscriber = null;
        };
      },
      api: {
        lanServerPairPinStatus: async (): Promise<LanPairingPinStatus> => ({
          active: false,
          pin: null,
          expires_in_seconds: 0,
        }),
        cancelLanServerPairPin: async () => {
          cancelCalls += 1;
          await cancelImpl();
        },
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/integrations/LanPairPinNotice.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "lan-pair-pin-notice-stubs",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/useCoreEventStream$|\/use-animated-presence$|\/InlineAlert$|\/api$/ },
          (args) => ({ path: args.path, namespace: "test" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useCallback, useEffect } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = "fragment";` };
          }
          if (args.path === "react-i18next") {
            return { contents: "export const useTranslation = () => ({ t: (k) => k });" };
          }
          if (args.path === "lucide-react") {
            return {
              contents: [
                'export const Check = () => null;',
                'export const Copy = () => null;',
                'export const KeyRound = () => null;',
                'export const X = () => null;',
              ].join("\n"),
            };
          }
          if (args.path.endsWith("useCoreEventStream")) {
            return { contents: `export const subscribeCoreLanPairingPinUpdated = globalThis.${key}.subscribe;` };
          }
          if (args.path.endsWith("use-animated-presence")) {
            return {
              contents: "export const useAnimatedPresence = (value) => ({ mounted: Boolean(value), closing: false, value });",
            };
          }
          if (args.path.endsWith("InlineAlert")) {
            return { contents: `export const InlineAlert = globalThis.${key}.InlineAlertStub;` };
          }
          if (args.path.endsWith("/api")) {
            return { contents: `export const integrationsApi = globalThis.${key}.api;` };
          }
          return { contents: "" };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/integrations/LanPairPinNotice.tsx");
  componentFn = mod.LanPairPinNotice as unknown as (props: { enabled: boolean; lanServerEnabled: boolean }) => unknown;

  function render() {
    stateCursor = 0;
    refCursor = 0;
    callbackCursor = 0;
    effectCursor = 0;
    lastTree = componentFn!(currentProps);
    for (const effect of effects) {
      if (!effect.pending) continue;
      effect.pending = false;
      effect.cleanup?.();
      const firstCleanup = effect.fn();
      if (strictMode) {
        if (typeof firstCleanup === "function") firstCleanup();
        const secondCleanup = effect.fn();
        effect.cleanup = typeof secondCleanup === "function" ? secondCleanup : undefined;
      } else {
        effect.cleanup = typeof firstCleanup === "function" ? firstCleanup : undefined;
      }
    }
    return lastTree;
  }

  render();

  return {
    render,
    getTree: () => lastTree,
    emitEvent: (event: LanPairingPinEvent) => {
      assert.ok(subscriber, "LanPairPinNotice should subscribe to core LAN pairing PIN events");
      subscriber(event);
      render();
    },
    setCancelImpl: (impl: () => Promise<void>) => {
      cancelImpl = impl;
    },
    setClipboardWriteImpl: (impl: (text: string) => Promise<void>) => {
      clipboardWriteImpl = impl;
    },
    getCancelCalls: () => cancelCalls,
    getTimers: () => [...timers.values()],
    getTimersCreatedInUpdater: () => timersCreatedInUpdater,
    findButtonByText: (needle: string) => {
      const buttons = collectNodes(lastTree, (node) => node.type === "button");
      return buttons.find((button) => textContent(button).includes(needle)) ?? null;
    },
    findCloseButton: () => {
      const buttons = collectNodes(lastTree, (node) => node.type === "button");
      return buttons.find((button) => button.props.className === "lan-pair-pin-notice-close") ?? null;
    },
    findInlineAlerts: () => collectNodes(lastTree, (node) => node.type === InlineAlertStub),
  };
}

test("DesktopShell mounts all notices inside a shared .desktop-notice-stack without portal overlap", () => {
  assert.match(
    desktopShellSource,
    /<div className="desktop-notice-stack">[\s\S]*?<LanPairPinNotice[\s\S]*?<UpdateNotice[\s\S]*?<RuntimeUpdateNotice[\s\S]*?<\/div>/,
  );
  assert.doesNotMatch(lanNoticeSource, /\bcreatePortal\b/);

  assert.match(
    updateNoticeCss,
    /\.desktop-notice-stack\s*\{[\s\S]*?position:\s*fixed;[\s\S]*?z-index:\s*var\(--z-notice\);[\s\S]*?pointer-events:\s*none;/,
  );
  assert.match(updateNoticeCss, /\.update-notice\s*\{[\s\S]*?pointer-events:\s*auto;/);
  assert.doesNotMatch(updateNoticeCss, /\.update-notice\s*\{[^}]*position:\s*fixed;/);

  assert.match(lanNoticeCss, /\.lan-pair-pin-notice\s*\{[\s\S]*?pointer-events:\s*auto;/);
  assert.doesNotMatch(lanNoticeCss, /\.lan-pair-pin-notice\s*\{[^}]*position:\s*fixed;/);
  assert.doesNotMatch(lanNoticeCss, /--z-modal-menu/);

  assert.match(
    lanNoticeCss,
    /\.lan-pair-pin-notice-actions\s*\{[\s\S]*?display:\s*flex;[\s\S]*?flex-wrap:\s*wrap;/,
  );
  assert.match(
    lanNoticeCss,
    /\.lan-pair-pin-notice-actions\s*:is\(\.primary-button,\s*\.secondary-button\)\s*\{[\s\S]*?white-space:\s*normal;/,
  );
  assert.match(
    lanNoticeCss,
    /\.lan-pair-pin-notice-actions\s*:is\(\.primary-button,\s*\.secondary-button\)\s+svg\s*\{[\s\S]*?flex-shrink:\s*0;/,
  );
});

test("LanPairPinNotice awaits cancellation, guards concurrent clicks, and surfaces cancel errors inline", async (t) => {
  let rejectCancel!: (error: Error) => void;
  const harness = await mountLanPairPinNotice(t, {
    cancelImpl: () => new Promise<void>((_, reject) => {
      rejectCancel = reject;
    }),
  });

  harness.emitEvent({
    reason: "requested",
    status: {
      active: true,
      pin: "123456",
      expires_in_seconds: 120,
      source: "remote",
      requester_name: "Quest",
      requester_addr: "192.168.1.42",
    },
  });

  const cancelButton = harness.findButtonByText("settings.system.lanServer.cancelPin");
  const closeButton = harness.findCloseButton();
  assert.ok(cancelButton, "Expected cancel button");
  assert.ok(closeButton, "Expected close button");

  // Trigger two concurrent dismiss clicks while cancelLanServerPairPin is still pending.
  (cancelButton.props.onClick as () => void)();
  (closeButton.props.onClick as () => void)();
  harness.render();

  assert.equal(harness.getCancelCalls(), 1, "Concurrent dismiss clicks must only invoke cancel once");
  assert.ok(harness.getTree(), "Notice must stay mounted while cancellation is pending");

  // Reject cancellation and confirm the notice stays visible with an inline error.
  rejectCancel(new Error("RPC failed"));
  await new Promise((resolve) => setImmediate(resolve));
  harness.render();

  assert.ok(harness.getTree(), "Notice must remain visible when cancellation fails");
  const alerts = harness.findInlineAlerts();
  assert.equal(alerts.length, 1, "Expected inline error alert on cancel failure");
  assert.equal(textContent(alerts[0]), "settings.system.lanServer.pinCancelFailed");

  // Retrying cancellation once the backend succeeds clears the notice.
  harness.setCancelImpl(async () => undefined);
  const retryCancel = harness.findButtonByText("settings.system.lanServer.cancelPin");
  assert.ok(retryCancel);
  (retryCancel.props.onClick as () => void)();
  await new Promise((resolve) => setImmediate(resolve));
  harness.render();

  assert.equal(harness.getCancelCalls(), 2);
  assert.equal(harness.getTree(), null, "Notice should clear after cancellation resolves");
});

test("LanPairPinNotice surfaces clipboard failures inline and recovers with concise copied label", async (t) => {
  const harness = await mountLanPairPinNotice(t, {
    clipboardWriteImpl: async () => {
      throw new Error("Clipboard denied");
    },
  });

  harness.emitEvent({
    reason: "requested",
    status: {
      active: true,
      pin: "654321",
      expires_in_seconds: 90,
      source: "remote",
    },
  });

  const copyButton = harness.findButtonByText("settings.system.lanServer.copyPin");
  assert.ok(copyButton, "Expected copy PIN button");

  (copyButton.props.onClick as () => void)();
  await new Promise((resolve) => setImmediate(resolve));
  harness.render();

  const alerts = harness.findInlineAlerts();
  assert.equal(alerts.length, 1, "Expected inline error alert on clipboard failure");
  assert.equal(textContent(alerts[0]), "settings.system.lanServer.pinCopyFailed");
  assert.ok(
    harness.findButtonByText("settings.system.lanServer.copyPin"),
    "Button label should stay copyPin after clipboard failure",
  );

  // Retry once clipboard succeeds: error clears and concise copied label renders.
  let copiedText = "";
  harness.setClipboardWriteImpl(async (text) => {
    copiedText = text;
  });
  const retryCopy = harness.findButtonByText("settings.system.lanServer.copyPin");
  assert.ok(retryCopy);
  (retryCopy.props.onClick as () => void)();
  await new Promise((resolve) => setImmediate(resolve));
  harness.render();

  assert.equal(copiedText, "654321");
  assert.equal(harness.findInlineAlerts().length, 0, "Inline alert should clear on successful copy");
  assert.ok(
    harness.findButtonByText("settings.system.lanServer.pinCopiedButton"),
    "Copied button should use concise pinCopiedButton key",
  );
});

test("LanPairPinNotice schedules claimed auto-dismiss in a pure useEffect under StrictMode and dismisses locally without cancel RPC", async (t) => {
  const harness = await mountLanPairPinNotice(t, {
    strictMode: true,
    clipboardWriteImpl: async () => {
      throw new Error("Clipboard denied");
    },
  });

  harness.emitEvent({
    reason: "requested",
    status: {
      active: true,
      pin: "987654",
      expires_in_seconds: 120,
      source: "remote",
      requester_name: "Deck",
    },
  });

  // Trigger an inline error first to verify claiming clears it.
  const copyButton = harness.findButtonByText("settings.system.lanServer.copyPin");
  assert.ok(copyButton);
  (copyButton.props.onClick as () => void)();
  await new Promise((resolve) => setImmediate(resolve));
  harness.render();
  assert.equal(harness.findInlineAlerts().length, 1);

  // Transition to claimed under StrictMode (double updater + double effect with cleanup).
  harness.emitEvent({
    reason: "claimed",
    status: {
      active: false,
      pin: null,
      expires_in_seconds: 0,
    },
  });

  assert.equal(
    harness.getTimersCreatedInUpdater(),
    0,
    "State updater for claimed event must remain pure and never schedule timers",
  );
  assert.equal(harness.findInlineAlerts().length, 0, "Claimed transition should clear inline errors");

  const claimedTimers = harness.getTimers().filter((timer) => timer.kind === "timeout" && timer.delay === 2200);
  assert.equal(claimedTimers.length, 1, "StrictMode cleanup should leave exactly one 2200ms auto-dismiss timer");

  // Firing the single claimed timeout clears the notice.
  claimedTimers[0].callback();
  harness.render();
  assert.equal(harness.getTree(), null, "Claimed notice should auto-dismiss after timeout");

  // Re-open, transition to claimed, and verify manual close dismisses immediately without cancel RPC.
  harness.emitEvent({
    reason: "requested",
    status: {
      active: true,
      pin: "112233",
      expires_in_seconds: 120,
      source: "remote",
    },
  });
  harness.emitEvent({
    reason: "claimed",
    status: {
      active: false,
      pin: null,
      expires_in_seconds: 0,
    },
  });

  const closeButton = harness.findCloseButton();
  assert.ok(closeButton, "Claimed notice should still allow manual close");
  (closeButton.props.onClick as () => void)();
  harness.render();

  assert.equal(harness.getTree(), null, "Claimed notice should dismiss immediately");
  assert.equal(harness.getCancelCalls(), 0, "Dismissing a claimed notice must not call cancelLanServerPairPin");
});
