import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import {
  applyDesktopOcrStatus, canRescanDesktopOcr, desktopOcrCopyText, desktopOcrProcessing, type DesktopOcrStatus,
} from "../src/ocr/status.ts";

const status: DesktopOcrStatus = {
  scan_id: 3, revision: 4, state: "translating", error: null, shortcut_error: null, timed_out: false,
  blocks: [{ source: { id: 1, text: "Hello", confidence: 0.9, polygon: [] }, translations: [
    { target_language: "zh-Hans", text: "translated", error_code: null },
    { target_language: "ja", text: null, error_code: "translation.timeout" },
  ] }],
};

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
    useCallback<T>(callback: T, deps: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps?: unknown[]; value: T } | undefined;
      if (!previous || !deps || !previous.deps || deps.some((dep, i) => !Object.is(dep, previous.deps![i]))) {
        slots[slot] = { deps, value: callback };
      }
      return (slots[slot] as { value: T }).value;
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

test("OCR snapshots cannot replace newer scan or revision events", () => {
  assert.equal(applyDesktopOcrStatus(status, { ...status, scan_id: 2, revision: 10 }), status);
  assert.equal(applyDesktopOcrStatus(status, { ...status, revision: 3 }), status);
  assert.equal(applyDesktopOcrStatus(status, { ...status, revision: 4, state: "recognizing" }), status);
  const completed = { ...status, revision: 5, state: "complete" as const };
  assert.equal(applyDesktopOcrStatus(status, completed), completed);
  const next = { ...status, scan_id: 4, revision: 0, blocks: [] };
  assert.equal(applyDesktopOcrStatus(status, next), next);
  assert.equal(applyDesktopOcrStatus(null, status), status);
});

test("copy includes source and completed translations without pending placeholders", () => {
  assert.equal(desktopOcrCopyText(status.blocks), "Hello\ntranslated");
  assert.equal(desktopOcrCopyText([]), "");
  assert.equal(desktopOcrCopyText([...status.blocks, { source: { id: 2, text: "Goodbye", confidence: 1, polygon: [] }, translations: [] }]), "Hello\ntranslated\n\nGoodbye");
});

test("OCR rescan is gated while loading, disabled, processing, or actively scanning", () => {
  assert.equal(desktopOcrProcessing(null), false);
  assert.equal(canRescanDesktopOcr(null), false);
  assert.equal(canRescanDesktopOcr({ ...status, state: "disabled" }), false);
  for (const state of ["capturing", "selecting", "recognizing", "translating"] as const) {
    assert.equal(desktopOcrProcessing({ ...status, state }), true, state);
    assert.equal(canRescanDesktopOcr({ ...status, state }), false, state);
  }
  for (const state of ["idle", "complete", "no_text", "partial_failure", "error"] as const) {
    assert.equal(desktopOcrProcessing({ ...status, state }), false, state);
    assert.equal(canRescanDesktopOcr({ ...status, state }), true, state);
    assert.equal(canRescanDesktopOcr({ ...status, state }, true), false, `${state} while scanning`);
  }
});

test("OcrWindow retries failed initial load, cleans up prior listener, and enables actions on recovery", async (t) => {
  const originalWindow = (globalThis as Record<string, unknown>).window;
  const originalDocument = (globalThis as Record<string, unknown>).document;
  Object.assign(globalThis, {
    window: { addEventListener() {}, removeEventListener() {} },
    document: { title: "" },
  });

  const runner = createHookRunner();
  const key = `ocrRetryTest${Math.random().toString(36).slice(2)}`;
  let listenCount = 0;
  let unlistenCount = 0;
  let statusCalls = 0;
  const readyStatus: DesktopOcrStatus = { ...status, revision: 5, state: "complete" };

  Object.assign(globalThis, {
    [key]: {
      hooks: runner.hooks,
      api: {
        closeDesktopOcr: async () => undefined,
        scanDesktopOcr: async () => undefined,
        listenDesktopOcrStatus: async () => {
          listenCount += 1;
          return () => { unlistenCount += 1; };
        },
        getDesktopOcrStatus: async () => {
          statusCalls += 1;
          if (statusCalls === 1) throw new Error("ipc unavailable");
          return readyStatus;
        },
      },
    },
  });

  t.after(() => {
    runner.unmount();
    Reflect.deleteProperty(globalThis, key);
    if (originalWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else Object.assign(globalThis, { window: originalWindow });
    if (originalDocument === undefined) Reflect.deleteProperty(globalThis, "document");
    else Object.assign(globalThis, { document: originalDocument });
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/ocr/OcrWindow.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "ocr-window-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core)$|\.\/api$|\.css$|useAppTheme$|RubyText$|ruby-store$/ },
          (args) => ({ path: args.path, namespace: "test" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useCallback, useEffect } = globalThis.${key}.hooks; export const memo = (c) => c;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = 'Fragment'; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k) => k; export const useTranslation = () => ({ t, i18n: { resolvedLanguage: 'en-US' } });" };
          }
          if (args.path === "lucide-react") {
            return { contents: "const Icon = () => null; export { Icon as Check, Icon as Copy, Icon as LoaderCircle, Icon as RefreshCw, Icon as TriangleAlert, Icon as X };" };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: "export const isTauri = () => false; export const invoke = async () => undefined; export class Resource {}" };
          }
          if (args.path === "./api") {
            return { contents: `export const { closeDesktopOcr, getDesktopOcrStatus, listenDesktopOcrStatus, scanDesktopOcr } = globalThis.${key}.api;` };
          }
          if (args.path.endsWith("useAppTheme")) {
            return { contents: "export const useAppTheme = () => undefined;" };
          }
          if (args.path.endsWith("RubyText")) {
            return { contents: "export const RubyText = ({ text }) => text;" };
          }
          if (args.path.endsWith("ruby-store")) {
            return { contents: "export const ensureStandaloneRubyConfigLoaded = () => undefined;" };
          }
          return { contents: "" };
        });
      },
    }],
  });

  const { OcrWindow } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/ocr/OcrWindow.tsx");

  runner.render(() => OcrWindow());
  await flushMicrotasks();
  const failedTree = runner.render(() => OcrWindow());

  assert.equal(listenCount, 1);
  assert.equal(unlistenCount, 0);
  const retryButton = findNode(
    failedTree,
    (el) => el.type === "button" && el.props?.className === "error-banner-action",
  );
  assert.ok(retryButton, "OcrWindow should render a Retry button on load failure");
  assert.equal(retryButton.props?.children, "common.retry");

  const copyBefore = findNode(
    failedTree,
    (el) => el.type === "button" && el.props?.["aria-label"] === "ocrWindow.copy",
  );
  const rescanBefore = findNode(
    failedTree,
    (el) => el.type === "button" && el.props?.["aria-label"] === "ocrWindow.rescan",
  );
  assert.equal(copyBefore?.props?.disabled, true);
  assert.equal(rescanBefore?.props?.disabled, true);

  (retryButton.props?.onClick as () => void)();
  runner.render(() => OcrWindow());
  await flushMicrotasks();
  const recoveredTree = runner.render(() => OcrWindow());

  assert.equal(unlistenCount, 1, "previous listener must be cleaned up before retry");
  assert.equal(listenCount, 2, "retry must re-subscribe to OCR status");
  assert.equal(statusCalls, 2, "retry must re-fetch OCR status");
  assert.equal(
    findNode(recoveredTree, (el) => el.type === "button" && el.props?.className === "error-banner-action"),
    null,
    "Retry button should clear after successful recovery",
  );

  const copyAfter = findNode(
    recoveredTree,
    (el) => el.type === "button" && el.props?.["aria-label"] === "ocrWindow.copy",
  );
  const rescanAfter = findNode(
    recoveredTree,
    (el) => el.type === "button" && el.props?.["aria-label"] === "ocrWindow.rescan",
  );
  assert.equal(copyAfter?.props?.disabled, false);
  assert.equal(rescanAfter?.props?.disabled, false);
});
