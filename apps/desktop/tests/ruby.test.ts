import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import { extractSelectionPlainText } from "../src/shared/lib/selection-text.ts";
import {
  computeSubtitleRubyHint,
  DEFAULT_RUBY_SETTINGS,
  isSingleJaLanguageList,
  mayContainJapaneseRuby,
  normalizeRubySettings,
  shouldReserveRubyLine,
  stitchPrefixRubyAnnotation,
  type RubyAnnotation,
  type RubyAssetStatus,
  type RubyAssetsListResponse,
} from "../src/shared/protocol/ruby.ts";
import { compactFontMetrics } from "../src/shell/compact-layout.ts";
import { applyVrDashboardAction } from "../src/vr-dashboard/settings-actions.ts";
import type { Settings } from "../src/shared/protocol/settings.ts";

test("extractSelectionPlainText strips <rt> and <rp> nodes from cloned DOM Range", () => {
  const anchor = {};
  const root = { contains: (node: unknown) => node === anchor } as unknown as HTMLElement;
  const removedTags: string[] = [];
  const fakeFragment = {
    textContent: "申し込む",
    querySelectorAll: (selector: string) => {
      assert.equal(selector, "rt, rp");
      return [
        { remove: () => removedTags.push("rt") },
        { remove: () => removedTags.push("rp") },
      ];
    },
  };
  const fakeRange = {
    collapsed: false,
    cloneContents: () => fakeFragment,
  };
  const fakeSelection = {
    anchorNode: anchor,
    focusNode: anchor,
    rangeCount: 1,
    getRangeAt: () => fakeRange,
    toString: () => "申もうし込(こ)む",
  } as unknown as Selection;

  assert.equal(extractSelectionPlainText(fakeSelection, root), "申し込む");
  assert.deepEqual(removedTags, ["rt", "rp"]);

  const outsideRoot = { contains: () => false } as unknown as HTMLElement;
  assert.equal(extractSelectionPlainText(fakeSelection, outsideRoot), "");
});

test("normalizeRubySettings clamps font_scale and fills defaults", () => {
  assert.deepEqual(normalizeRubySettings(undefined), DEFAULT_RUBY_SETTINGS);
  assert.equal(normalizeRubySettings({ font_scale: 0.2 }).font_scale, 0.4);
  assert.equal(normalizeRubySettings({ font_scale: 0.95 }).font_scale, 0.8);
  assert.equal(
    normalizeRubySettings({
      enabled: true,
      languages: { ja: { enabled: true, script: "romaji_hepburn" } },
    }).languages.ja.script,
    "romaji_hepburn",
  );
});

test("mayContainJapaneseRuby and computeSubtitleRubyHint prevent non-Japanese requests", () => {
  assert.equal(mayContainJapaneseRuby("Hello world", "hiragana", "ja"), false);
  assert.equal(mayContainJapaneseRuby("こんにちは", "hiragana", "ja"), false);
  assert.equal(mayContainJapaneseRuby("こんにちは", "romaji_hepburn", "ja"), true);
  assert.equal(mayContainJapaneseRuby("漢字テスト", "hiragana", "zh-Hans"), false);
  assert.equal(mayContainJapaneseRuby("漢字テスト", "hiragana", "ja"), true);

  assert.equal(isSingleJaLanguageList(["ja"]), true);
  assert.equal(isSingleJaLanguageList(["zh-CN", "ja"]), false);

  assert.equal(computeSubtitleRubyHint("speaker", [], true, false), "ja");
  assert.equal(computeSubtitleRubyHint("microphone", [], true, false), null);
  assert.equal(
    computeSubtitleRubyHint("microphone", [{ source_language: "ja-JP" }], true, false),
    "ja",
  );
  assert.equal(
    computeSubtitleRubyHint("speaker", [{ source_language: "zh" }], true, false),
    null,
  );
});

test("compactFontMetrics expands line height only when Ruby is active on that side", () => {
  const baseline = compactFontMetrics(19);
  const withRuby = compactFontMetrics(19, { originalRuby: true, translationRuby: false });
  assert.ok(withRuby.originalLine > baseline.originalLine);
  assert.equal(withRuby.originalLine, withRuby.originalRubyLine);
  assert.equal(withRuby.translationLine, baseline.translationLine);

  const largeScale = compactFontMetrics(19, { originalRuby: true, rubyScale: 0.8 });
  assert.ok(largeScale.originalRubyLine > withRuby.originalRubyLine);
});

test("shouldReserveRubyLine reserves Japanese lines on Frame 0 including kana starters while excluding Chinese and English", () => {
  assert.equal(shouldReserveRubyLine("えっと、こんにちは", "hiragana", "ja", null), true);
  assert.equal(shouldReserveRubyLine("えっと、こんにちは", "hiragana", "auto", "ja"), true);
  assert.equal(shouldReserveRubyLine("今日は", "hiragana", null, null), true);
  assert.equal(shouldReserveRubyLine("Hello world", "hiragana", null, "ja"), false);
  assert.equal(shouldReserveRubyLine("今天吃什么", "hiragana", "zh-CN", null), false);
});

test("stitchPrefixRubyAnnotation preserves resolved furigana across streaming growth and trailing ASR revisions", () => {
  const prev: RubyAnnotation = {
    language: "ja",
    script: "hiragana",
    has_ruby: true,
    runs: [
      { k: "ruby", b: "今日", r: "きょう" },
      { k: "plain", t: "は" },
      { k: "ruby", b: "食", r: "た" },
      { k: "plain", t: "べも" },
    ],
  };

  // Pure append
  const appended = stitchPrefixRubyAnnotation("今日は食べも", prev, "今日は食べもの");
  assert.deepEqual(appended?.runs, [
    { k: "ruby", b: "今日", r: "きょう" },
    { k: "plain", t: "は" },
    { k: "ruby", b: "食", r: "た" },
    { k: "plain", t: "べもの" },
  ]);

  // Trailing ASR syllable revision ("べも" -> "べ物を")
  const revised = stitchPrefixRubyAnnotation("今日は食べも", prev, "今日は食べ物を");
  assert.deepEqual(revised?.runs, [
    { k: "ruby", b: "今日", r: "きょう" },
    { k: "plain", t: "は" },
    { k: "ruby", b: "食", r: "た" },
    { k: "plain", t: "べ物を" },
  ]);

  // Unrelated new utterance does not leak stale furigana
  assert.equal(stitchPrefixRubyAnnotation("今日は食べも", prev, "明日は晴れ"), null);
});

test("applyVrDashboardAction toggles VR headset and panel Ruby surfaces", () => {
  const base = {
    features: { vr_overlay: true },
    ruby: DEFAULT_RUBY_SETTINGS,
  } as unknown as Settings;

  const afterHeadsetOn = applyVrDashboardAction(base, "toggle_headset_ruby");
  assert.equal(afterHeadsetOn.ruby?.enabled, true);
  assert.equal(afterHeadsetOn.ruby?.surfaces.vr_headset, true);
  assert.equal(afterHeadsetOn.ruby?.surfaces.vr_panel, true);

  const afterHeadsetOff = applyVrDashboardAction(afterHeadsetOn, "toggle_headset_ruby");
  assert.equal(afterHeadsetOff.ruby?.enabled, true);
  assert.equal(afterHeadsetOff.ruby?.surfaces.vr_headset, false);
  assert.equal(afterHeadsetOff.ruby?.surfaces.vr_panel, true);

  const afterWristOff = applyVrDashboardAction(afterHeadsetOff, "toggle_wrist_ruby");
  assert.equal(afterWristOff.ruby?.surfaces.vr_panel, false);
});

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

function createFakeTimerEnv(initialHidden = false) {
  const originalSetTimeout = globalThis.setTimeout;
  const originalClearTimeout = globalThis.clearTimeout;
  const originalDocument = (globalThis as Record<string, unknown>).document;

  let now = 0;
  let nextTimerId = 1;
  const timers = new Map<number, { due: number; fn: () => void }>();
  const visibilityListeners = new Set<() => void>();
  let hidden = initialHidden;

  Object.assign(globalThis, {
    setTimeout(fn: () => void, delay = 0) {
      const id = nextTimerId++;
      timers.set(id, { due: now + delay, fn });
      return id as unknown as ReturnType<typeof setTimeout>;
    },
    clearTimeout(id: ReturnType<typeof setTimeout>) {
      timers.delete(id as unknown as number);
    },
    document: {
      get hidden() {
        return hidden;
      },
      addEventListener(type: string, listener: () => void) {
        if (type === "visibilitychange") visibilityListeners.add(listener);
      },
      removeEventListener(type: string, listener: () => void) {
        if (type === "visibilitychange") visibilityListeners.delete(listener);
      },
    },
  });

  return {
    setHidden(next: boolean) {
      hidden = next;
    },
    pendingTimerDelays() {
      return [...timers.values()].map((entry) => entry.due - now);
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
    restore() {
      timers.clear();
      visibilityListeners.clear();
      Object.assign(globalThis, {
        setTimeout: originalSetTimeout,
        clearTimeout: originalClearTimeout,
      });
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
    useEffectEvent<T extends (...args: never[]) => unknown>(callback: T): T {
      const ref = hooks.useRef(callback) as { current: T };
      ref.current = callback;
      return ((...args: Parameters<T>) => ref.current(...args)) as T;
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

function makeRubyAsset(overrides: Partial<RubyAssetStatus> = {}): RubyAssetStatus {
  return {
    id: "ja-sudachi",
    language: "ja",
    state: "downloading",
    downloaded_bytes: 25 * 1024 * 1024,
    total_bytes: 100 * 1024 * 1024,
    disk_bytes: 0,
    error: null,
    ...overrides,
  };
}

async function bundleRubyModule<T>(
  t: test.TestContext,
  entryUrl: URL,
  globals: Record<string, unknown>,
): Promise<T> {
  const key = `rubyTest${Math.random().toString(36).slice(2)}`;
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
      name: "ruby-test-mocks",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/ruby-api$|\/ruby-store$|\/RubyText$|SettingsControls$|Popconfirm$|ErrorDetailDisclosure$/,
          },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useState, useRef, useMemo, useCallback, useEffect, useEffectEvent } = globalThis.${key}.hooks;`,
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
                const t = (k, opts) => opts && typeof opts === "object" && "name" in opts ? k + ":" + opts.name : k;
                export const useTranslation = () => ({ t, i18n: { resolvedLanguage: "en-US", language: "en-US" } });
              `,
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowRight = icon("ArrowRight");
                export const BookOpenText = icon("BookOpenText");
                export const Download = icon("Download");
                export const Info = icon("Info");
                export const RefreshCw = icon("RefreshCw");
                export const Trash2 = icon("Trash2");
                export const TriangleAlert = icon("TriangleAlert");
                export const X = icon("X");
              `,
            };
          }
          if (args.path.endsWith("/ruby-api")) {
            return {
              contents: `
                export const JA_SUDACHI_ASSET_ID = "ja-sudachi";
                export const getRubyAssets = (...args) => globalThis.${key}.rubyApi.getRubyAssets(...args);
                export const downloadRubyAsset = (...args) => globalThis.${key}.rubyApi.downloadRubyAsset(...args);
                export const cancelRubyAssetDownload = (...args) => globalThis.${key}.rubyApi.cancelRubyAssetDownload(...args);
                export const deleteRubyAsset = (...args) => globalThis.${key}.rubyApi.deleteRubyAsset(...args);
              `,
            };
          }
          if (args.path.endsWith("/ruby-store")) {
            return {
              contents: `export const invalidateRubyAnnotationCache = () => globalThis.${key}.onInvalidateCache?.();`,
            };
          }
          if (args.path.endsWith("/RubyText")) {
            return { contents: "export const RubyText = () => null;" };
          }
          if (args.path.endsWith("SettingsControls")) {
            return {
              contents: `
                export const PreferenceToggle = () => null;
                export const RangeField = () => null;
                export const Select = () => null;
              `,
            };
          }
          if (args.path.endsWith("Popconfirm")) {
            return {
              contents: `export const Popconfirm = (props) => ({ type: "Popconfirm", props });`,
            };
          }
          return { contents: "export const ErrorDetailDisclosure = () => null;" };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<T>;
}

test("useRubyAssets reschedules 3s polling when cancel rejects while downloading", async (t) => {
  const env = createFakeTimerEnv(false);
  const runner = createHookRunner();
  t.after(() => {
    runner.unmount();
    env.restore();
  });

  let pollCount = 0;
  const responses: RubyAssetsListResponse[] = [
    { assets: [makeRubyAsset({ downloaded_bytes: 25 * 1024 * 1024 })] },
    { assets: [makeRubyAsset({ downloaded_bytes: 60 * 1024 * 1024 })] },
  ];

  const { useRubyAssets } = await bundleRubyModule<
    typeof import("../src/ruby/useRubyAssets.ts")
  >(t, new URL("../src/ruby/useRubyAssets.ts", import.meta.url), {
    hooks: runner.hooks,
    rubyApi: {
      getRubyAssets: async () => {
        const next = responses[Math.min(pollCount, responses.length - 1)];
        pollCount += 1;
        return next;
      },
      downloadRubyAsset: async () => makeRubyAsset(),
      cancelRubyAssetDownload: async () => {
        throw new Error("cancel failed");
      },
      deleteRubyAsset: async () => makeRubyAsset({ state: "missing" }),
    },
  });

  let state = runner.render(() => useRubyAssets(true));
  await flushMicrotasks();
  state = runner.render(() => useRubyAssets(true));
  assert.equal(pollCount, 1);
  assert.equal(state.asset?.downloaded_bytes, 25 * 1024 * 1024);
  assert.deepEqual(env.pendingTimerDelays(), [1_000]);

  const ok = await state.cancel();
  assert.equal(ok, false);
  state = runner.render(() => useRubyAssets(true));
  assert.ok(state.error.length > 0, "failed cancel should record localized error");
  assert.deepEqual(env.pendingTimerDelays(), [3_000], "failed cancel while downloading must reschedule 3s poll");

  await env.advanceTimersBy(3_000);
  state = runner.render(() => useRubyAssets(true));
  assert.equal(pollCount, 2, "polling must resume without visibilitychange");
  assert.equal(state.asset?.downloaded_bytes, 60 * 1024 * 1024);
});

test("useRubyAssets reschedules 1s polling when cancel returns downloading and skips polling while hidden", async (t) => {
  const env = createFakeTimerEnv(false);
  const runner = createHookRunner();
  t.after(() => {
    runner.unmount();
    env.restore();
  });

  let pollCount = 0;
  const responses: RubyAssetsListResponse[] = [
    { assets: [makeRubyAsset({ downloaded_bytes: 20 * 1024 * 1024 })] },
    { assets: [makeRubyAsset({ downloaded_bytes: 80 * 1024 * 1024 })] },
  ];

  const { useRubyAssets } = await bundleRubyModule<
    typeof import("../src/ruby/useRubyAssets.ts")
  >(t, new URL("../src/ruby/useRubyAssets.ts", import.meta.url), {
    hooks: runner.hooks,
    rubyApi: {
      getRubyAssets: async () => {
        const next = responses[Math.min(pollCount, responses.length - 1)];
        pollCount += 1;
        return next;
      },
      downloadRubyAsset: async () => makeRubyAsset(),
      cancelRubyAssetDownload: async () =>
        makeRubyAsset({ state: "downloading", downloaded_bytes: 35 * 1024 * 1024 }),
      deleteRubyAsset: async () => makeRubyAsset({ state: "missing" }),
    },
  });

  let state = runner.render(() => useRubyAssets(true));
  await flushMicrotasks();
  state = runner.render(() => useRubyAssets(true));
  assert.equal(pollCount, 1);

  const ok = await state.cancel();
  assert.equal(ok, true);
  state = runner.render(() => useRubyAssets(true));
  assert.equal(state.asset?.downloaded_bytes, 35 * 1024 * 1024);
  assert.deepEqual(env.pendingTimerDelays(), [1_000], "cancel returning downloading must reschedule 1s poll");

  await env.advanceTimersBy(1_000);
  state = runner.render(() => useRubyAssets(true));
  assert.equal(pollCount, 2, "polling must update progress after 1s without visibilitychange");
  assert.equal(state.asset?.downloaded_bytes, 80 * 1024 * 1024);

  // When document is hidden, cancel returning downloading must not schedule a timer.
  env.setHidden(true);
  await state.cancel();
  assert.deepEqual(env.pendingTimerDelays(), [], "must not schedule polling timer while document is hidden");
});

test("RubySettingsCard shows LocalPanelStatusGate loading, error with Retry, and recovers to RubyDictionaryRow", async (t) => {
  const env = createFakeTimerEnv(false);
  const runner = createHookRunner();
  t.after(() => {
    runner.unmount();
    env.restore();
  });

  let calls = 0;
  let pending: Deferred<RubyAssetsListResponse> | null = null;
  const { RubySettingsCard } = await bundleRubyModule<
    typeof import("../src/settings/ruby/RubySettingsCard.tsx")
  >(t, new URL("../src/settings/ruby/RubySettingsCard.tsx", import.meta.url), {
    hooks: runner.hooks,
    rubyApi: {
      getRubyAssets: () => {
        calls += 1;
        return pending!.promise;
      },
      downloadRubyAsset: async () => makeRubyAsset(),
      cancelRubyAssetDownload: async () => makeRubyAsset({ state: "missing" }),
      deleteRubyAsset: async () => makeRubyAsset({ state: "missing" }),
    },
  });

  const renderCard = () =>
    expandTree(
      runner.render(() =>
        RubySettingsCard({
          ruby: DEFAULT_RUBY_SETTINGS,
          features: {
            lan_display: false,
            vr_overlay: false,
            anki: false,
          } as never,
          locale: "en-US",
          disabled: false,
          onChange: () => undefined,
        }),
      ),
    );

  // Pending on mount -> LocalPanelStatusGate loading state with role="status"
  pending = createDeferred<RubyAssetsListResponse>();
  let tree = renderCard();
  assert.equal(calls, 1);
  const pendingNodes = findNodes(tree, (n) => hasClass(n, "model-list-pending"));
  assert.equal(pendingNodes.length, 1);
  assert.equal(pendingNodes[0].props.role, "status");
  assert.ok(hasClass(pendingNodes[0], "is-loading"));

  // Initial fetch fails -> inline error alert + Retry button
  pending.reject(new Error("core unavailable"));
  await flushMicrotasks();
  tree = renderCard();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-pending")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 1);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 1);

  const retryButton = findNodes(tree, (n) => n.type === "button" && textContent(n).includes("common.retry"))[0];
  assert.ok(retryButton, "Retry button should be rendered on error");

  // Retry succeeds -> renders RubyDictionaryRow with settings.ruby.confirmDelete in Popconfirm
  pending = createDeferred<RubyAssetsListResponse>();
  (retryButton.props.onClick as () => void)();
  assert.equal(calls, 2);
  pending.resolve({ assets: [makeRubyAsset({ state: "ready", disk_bytes: 50 * 1024 * 1024 })] });
  await flushMicrotasks();
  tree = renderCard();
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-list-error")).length, 0);
  assert.equal(findNodes(tree, (n) => hasClass(n, "model-row")).length, 1);
  const popconfirms = findNodes(tree, (n) => n.type === "Popconfirm");
  assert.equal(popconfirms.length, 1);
  assert.equal(popconfirms[0].props.message, "settings.ruby.confirmDelete:SudachiDict-core");
});

test("all four desktop locales define settings.ruby.confirmDelete with dictionary copy", () => {
  const expectedPatterns: Record<string, RegExp> = {
    "en-US": /dictionary/i,
    "ja-JP": /辞書/,
    "zh-CN": /词典/,
    "zh-Hant": /詞典/,
  };

  for (const [locale, pattern] of Object.entries(expectedPatterns)) {
    const json = JSON.parse(
      readFileSync(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), "utf8"),
    ) as { translation: { settings: { ruby: { confirmDelete?: string }; recognition: { confirmDelete?: string } } } };
    const value = json.translation.settings.ruby.confirmDelete;
    assert.ok(value, `${locale} must define settings.ruby.confirmDelete`);
    assert.ok(value.includes("{{name}}"), `${locale} settings.ruby.confirmDelete must interpolate {{name}}`);
    assert.match(value, pattern, `${locale} settings.ruby.confirmDelete must use dictionary wording`);
    assert.ok(
      json.translation.settings.recognition.confirmDelete?.includes("{{name}}"),
      `${locale} settings.recognition.confirmDelete must remain intact`,
    );
  }
});

test("RubyText short-circuits before calling useRubyAnnotation for disabled surfaces, overrides, and non-eligible text", async (t) => {
  const key = `rubyGateTest${Math.random().toString(36).slice(2)}`;
  let annotationCalls = 0;
  let config = {
    ...DEFAULT_RUBY_SETTINGS,
    enabled: false,
  };
  let annotationResult: RubyAnnotation | null = {
    language: "ja",
    script: "hiragana",
    has_ruby: true,
    runs: [{ k: "ruby", b: "今日", r: "きょう" }, { k: "plain", t: "は" }],
  };

  Object.assign(globalThis, {
    [key]: {
      getConfig: () => config,
      mayContainJapaneseRuby,
      shouldReserveRubyLine,
      onUseRubyAnnotation: () => {
        annotationCalls += 1;
        return annotationResult;
      },
    },
  });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/ruby/RubyText.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "ruby-text-gate-mocks",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime)$|\/ruby-store$/ },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return { contents: "export const memo = (fn) => fn;" };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;",
            };
          }
          return {
            contents: `
              export const mayContainJapaneseRuby = (...args) => globalThis.${key}.mayContainJapaneseRuby(...args);
              export const shouldReserveRubyLine = (...args) => globalThis.${key}.shouldReserveRubyLine(...args);
              export const useRubyConfig = () => globalThis.${key}.getConfig();
              export const useRubyAnnotation = () => globalThis.${key}.onUseRubyAnnotation();
            `,
          };
        });
      },
    }],
  });

  const { RubyText } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/ruby/RubyText.tsx");

  // 1. Disabled surface returns raw string without mounting RubyAnnotatedText / useRubyAnnotation
  assert.equal(expandTree(RubyText({ text: "今日は", language: "ja" })), "今日は");
  assert.equal(annotationCalls, 0);

  // 2. Enabled surface: non-Japanese text and pure kana in hiragana mode skip useRubyAnnotation
  config = { ...DEFAULT_RUBY_SETTINGS, enabled: true };
  assert.equal(expandTree(RubyText({ text: "Hello world", language: "en" })), "Hello world");
  assert.equal(expandTree(RubyText({ text: "今天吃什么", language: "zh-CN" })), "今天吃什么");
  const reservedKana = expandTree(RubyText({ text: "えっと、こんにちは", language: "ja" })) as VNode;
  assert.ok(hasClass(reservedKana, "vrcs-ruby-reserved"));
  assert.equal(annotationCalls, 0);

  // 3. overrideReading renders inline <ruby> directly without calling useRubyAnnotation
  const overrideTree = expandTree(
    RubyText({ text: "今日", language: "ja", overrideReading: "きょう" }),
  );
  assert.equal(findNodes(overrideTree, (n) => n.type === "rt").length, 1);
  assert.equal(annotationCalls, 0);

  // 4. Eligible Kanji Japanese text mounts RubyAnnotatedText and invokes useRubyAnnotation
  const annotatedTree = expandTree(RubyText({ text: "今日は", language: "ja" }));
  assert.equal(annotationCalls, 1);
  assert.equal(findNodes(annotatedTree, (n) => n.type === "ruby").length, 1);
});

test("ruby-store prunes LRU cache to background watermark and clears cache when Ruby is disabled", async (t) => {
  const key = `rubyStoreCacheTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      annotateRubyBatch: async (items: Array<{ text: string }>) => ({
        revision: 1,
        dictionary_ready: true,
        results: items.map((item) => ({
          language: "ja",
          script: "hiragana" as const,
          has_ruby: true,
          runs: [{ k: "ruby" as const, b: item.text, r: "かな" }],
        })),
      }),
    },
  });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/ruby/ruby-store.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "ruby-store-cache-mocks",
      setup(builder) {
        builder.onResolve(
          { filter: /^react$|\/transport\.ts$|\/startup-api\.ts$|\/ruby-api\.ts$/ },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `
                export const useCallback = (fn) => fn;
                export const useEffect = () => {};
                export const useRef = (v) => ({ current: v });
                export const useState = (v) => [v, () => {}];
                export const useSyncExternalStore = (_sub, getSnapshot) => getSnapshot();
              `,
            };
          }
          if (args.path.endsWith("/transport.ts")) {
            return { contents: "export const request = async () => ({});" };
          }
          if (args.path.endsWith("/startup-api.ts")) {
            return { contents: "export const registerCoreResetCallback = () => {};" };
          }
          return {
            contents: `export const annotateRubyBatch = (...args) => globalThis.${key}.annotateRubyBatch(...args);`,
          };
        });
      },
    }],
  });

  const store = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/ruby/ruby-store.ts");

  store.syncRubyConfig({ enabled: true, languages: { ja: { enabled: true, script: "hiragana" } } });
  await Promise.all(
    Array.from({ length: 10 }, (_, idx) =>
      store.requestRubyAnnotation(`hiragana\0ja\0\0単語${idx}`, { text: `単語${idx}`, language: "ja" }, false),
    ),
  );
  assert.equal(store.getRubyAnnotationCacheSize(), 10);

  // Touch 単語0 so it moves to MRU position before pruning to 3 entries
  await store.requestRubyAnnotation("hiragana\0ja\0\0単語0", { text: "単語0", language: "ja" }, false);
  store.pruneRubyAnnotationCache(3);
  assert.equal(store.getRubyAnnotationCacheSize(), 3);

  // Turning Ruby off releases the remaining cached annotations immediately
  store.syncRubyConfig({ enabled: false });
  assert.equal(store.getRubyAnnotationCacheSize(), 0);
});
