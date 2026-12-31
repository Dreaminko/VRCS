import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import type { LearningItem, LearningItemSummary } from "../src/learning/types.ts";
import type { learningApi } from "../src/learning/api.ts";

// Exercise hook state and deferred requests without a browser or extra dependencies.
async function inboxHarness(api: Partial<typeof learningApi>) {
  const slots: unknown[] = [];
  let index = 0;
  let changed = false;
  let effects: (() => void)[] = [];
  const hooks = {
    useState(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
      return [slots[slot], (value: unknown) => {
        const next = typeof value === "function" ? value(slots[slot]) : value;
        if (!Object.is(next, slots[slot])) changed = true;
        slots[slot] = next;
      }];
    },
    useRef(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = { current: initial };
      return slots[slot];
    },
    useMemo<T>(callback: () => T, deps: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
      if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
        slots[slot] = { deps, value: callback() };
      }
      return (slots[slot] as { value: T }).value;
    },
    useCallback<T>(callback: T, deps: unknown[]) {
      return hooks.useMemo(() => callback, deps);
    },
    useEffect(callback: () => void, deps: unknown[]) {
      hooks.useMemo(() => { effects.push(callback); }, deps);
    },
  };
  const key = `learningInboxTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: { hooks, api } });
  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/learning/hooks/useLearningInbox.ts", import.meta.url))],
    bundle: true, write: false, format: "esm", platform: "node",
    plugins: [{ name: "hook-boundaries", setup(builder) {
      builder.onResolve({ filter: /^(react|react-i18next)$|\/api$|app-utils$/ }, (args) => ({ path: args.path, namespace: "test" }));
      builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => ({ contents:
        args.path === "react" ? `export const {useState, useRef, useMemo, useCallback, useEffect} = globalThis.${key}.hooks;`
        : args.path === "react-i18next" ? 'const t = key => key; export const useTranslation = () => ({t});'
        : args.path.endsWith("api") ? `export const learningApi = globalThis.${key}.api;`
        : 'export const localizedError = error => String(error);',
      }));
    } }],
  });
  const { useLearningInbox } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/learning/hooks/useLearningInbox.ts");
  Reflect.deleteProperty(globalThis, key);
  let current!: ReturnType<typeof useLearningInbox>;
  let ready = false;
  let enabled = false;
  function flush(nextReady = ready, nextEnabled = nextReady) {
    ready = nextReady;
    enabled = nextEnabled;
    for (let pass = 0; pass < 20; pass++) {
      changed = false;
      index = 0;
      current = useLearningInbox(ready, enabled);
      const pending = effects;
      effects = [];
      pending.forEach((effect) => effect());
      if (!changed) return current;
    }
    throw new Error("Hook did not settle");
  }
  return { flush, get current() { return current; } };
}

function summary(id: number, status: LearningItem["status"] = "collected"): LearningItemSummary {
  return {
    id, kind: "sentence", status, source_text: "Text", working_text: "Text", selected_text: null,
    source_translation: null, source_language: "en",
    analysis_summary: null, has_analysis: false, has_draft: false,
    analysis_stale: false, draft_stale: false,
    anki_note_id: null, anki_sync_pending: false, created_at: "", updated_at: "",
  };
}

function item(id: number, status: LearningItem["status"] = "collected"): LearningItem {
  return {
    id, kind: "sentence", status, source_text: "Text", working_text: "Text", selected_text: null,
    source_translation: null, source_language: "en", source_subtitle_ids: [], dictionary_entries: [],
    analysis: null, draft: null, analysis_stale: false, draft_stale: false,
    anki_note_id: null, anki_sync_pending: false, created_at: "", updated_at: "",
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

test("a delayed item action preserves the user's current selection", async () => {
  const analysis = deferred<LearningItem>();
  const inbox = await inboxHarness({
    async learningItems() { return [summary(2), summary(1)]; },
    analyzeLearningItemStream() { return analysis.promise; },
  });
  inbox.flush();
  await inbox.current.reload();
  inbox.flush();
  inbox.current.setSelectedId(1);
  inbox.flush();
  const pending = inbox.current.analyze(1, {
    task_type: "sentence_analysis", profile_id: "profile", model: "model",
    explanation_language: "en", level: "beginner",
  });
  inbox.current.setSelectedId(2);
  inbox.flush();
  analysis.resolve(item(1, "analyzed"));
  await pending;
  inbox.flush();
  assert.equal(inbox.current.selectedId, 2);
  assert.equal(inbox.current.items.find((entry) => entry.id === 1)?.status, "analyzed");
  inbox.current.applyItem(item(1, "analyzed"));
  inbox.flush();
  assert.equal(inbox.current.selectedId, 1, "an explicit open still selects the item");
});

test("a delayed action uses the current status filter", async () => {
  const analysis = deferred<LearningItem>();
  const inbox = await inboxHarness({
    async learningItems(options) { return options?.status === "archived" ? [summary(2, "archived")] : [summary(1)]; },
    analyzeLearningItemStream() { return analysis.promise; },
  });
  inbox.flush();
  await inbox.current.reload();
  inbox.flush();
  const pending = inbox.current.analyze(1, {
    task_type: "sentence_analysis", profile_id: "profile", model: "model",
    explanation_language: "en", level: "beginner",
  });
  inbox.current.setStatusFilter("archived");
  inbox.flush();
  await inbox.current.reload();
  inbox.flush();
  analysis.resolve(item(1, "analyzed"));
  await pending;
  inbox.flush();
  assert.deepEqual(inbox.current.items.map((entry) => entry.id), [2]);
  assert.equal(inbox.current.selectedId, 2);
});

test("changing the filter invalidates a pending page immediately", async () => {
  const page = deferred<LearningItemSummary[]>();
  const inbox = await inboxHarness({ learningItems() { return page.promise; } });
  inbox.flush();
  const pending = inbox.current.reload();
  inbox.current.setStatusFilter("archived");
  inbox.flush();
  page.resolve([summary(1)]);
  await pending;
  inbox.flush();
  assert.deepEqual(inbox.current.items, []);
});

test("opening an old item does not move the server page cursor", async () => {
  const cursors: (number | undefined)[] = [];
  const inbox = await inboxHarness({
    async learningItems(options) {
      cursors.push(options?.beforeId);
      return cursors.length === 1
        ? Array.from({ length: 50 }, (_, index) => summary(100 - index))
        : Array.from({ length: 49 }, (_, index) => summary(50 - index));
    },
  });
  inbox.flush();
  await inbox.current.reload();
  inbox.flush();
  inbox.current.applyItem(item(1));
  inbox.flush();
  await inbox.current.loadMore();
  inbox.flush();
  assert.deepEqual(cursors, [undefined, 51]);
  assert.equal(inbox.current.items.length, 100);
  assert.equal(inbox.current.hasMore, false);
  await inbox.current.reload();
  assert.equal(cursors[2], undefined, "refresh starts from the first page");
});

test("opening a specific item after resetting the filter keeps it selected while loading", async () => {
  const page = deferred<LearningItemSummary[]>();
  const inbox = await inboxHarness({
    async learningItems() { return page.promise; },
    async learningItem(id) { return item(id); },
  });
  inbox.flush(true);
  page.resolve([summary(10, "exported")]);
  await Promise.resolve();
  inbox.flush(true);
  inbox.current.setStatusFilter("exported");
  inbox.flush(false);
  inbox.current.setStatusFilter("all");
  inbox.current.setSelectedId(42);
  inbox.flush(true);
  assert.equal(inbox.current.selectedId, 42);
  page.resolve([summary(50), summary(42)]);
  await Promise.resolve();
  inbox.flush(true);
  assert.equal(inbox.current.selectedId, 42);
});

test("leaving the page preserves cached items while canceling analysis clears busy without error", async () => {
  let loads = 0;
  const inbox = await inboxHarness({
    async learningItems() {
      loads += 1;
      return [summary(7)];
    },
    async learningItem(id) {
      return item(id);
    },
    analyzeLearningItemStream(_id, _input, _callbacks, signal) {
      return new Promise((_, reject) => {
        signal?.addEventListener("abort", () => {
          reject(Object.assign(new Error("Aborted"), { name: "AbortError" }));
        });
      });
    },
  });
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(loads, 1);
  inbox.flush(false, true);
  assert.equal(inbox.current.items.length, 1);
  inbox.flush(true, true);
  assert.equal(loads, 1);

  const pending = inbox.current.analyze(7, {
    task_type: "sentence_analysis", profile_id: "profile", model: "model",
    explanation_language: "en", level: "beginner",
  });
  inbox.flush(true, true);
  assert.equal(inbox.current.busyByItem[7], "analysis");
  inbox.current.cancelAnalysis(7);
  await pending;
  inbox.flush(true, true);
  assert.equal(inbox.current.busyByItem[7], undefined);
  assert.equal(inbox.current.getItemError(7), "");
});

test("fetches full detail on demand, caches revisits, and refreshes cache on mutation", async () => {
  const fetchedIds: number[] = [];
  const inbox = await inboxHarness({
    async learningItems() {
      return [
        { ...item(2), analysis_summary: null, has_analysis: false, has_draft: false },
        { ...item(1), analysis_summary: "Summary 1", has_analysis: true, has_draft: false },
      ];
    },
    async learningItem(id) {
      fetchedIds.push(id);
      return item(id, id === 1 ? "analyzed" : "collected");
    },
    async updateLearningItem(id, patch) {
      return { ...item(id, "collected"), working_text: patch.working_text ?? "Updated" };
    },
  });
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(inbox.current.selectedId, 2);
  assert.equal(inbox.current.selectedItem?.id, 2);
  assert.deepEqual(fetchedIds, [2]);

  inbox.current.setSelectedId(1);
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(inbox.current.selectedItem?.id, 1);
  assert.deepEqual(fetchedIds, [2, 1]);

  // Revisiting item 2 hits the detail cache without another network request.
  inbox.current.setSelectedId(2);
  inbox.flush(true, true);
  assert.equal(inbox.current.selectedItem?.id, 2);
  assert.deepEqual(fetchedIds, [2, 1]);

  // Mutating item 2 updates both the summary list and the cached detail.
  await inbox.current.updateWorkingText(2, "Edited text");
  inbox.flush(true, true);
  assert.equal(inbox.current.selectedItem?.working_text, "Edited text");
  assert.equal(inbox.current.items.find((entry) => entry.id === 2)?.working_text, "Edited text");
});

test("rapid selection switching aborts stale detail fetches and ignores late responses", async () => {
  const first = deferred<LearningItem>();
  const second = deferred<LearningItem>();
  const aborted: number[] = [];
  const inbox = await inboxHarness({
    async learningItems() {
      return [
        { ...item(2), analysis_summary: null, has_analysis: false, has_draft: false },
        { ...item(1), analysis_summary: null, has_analysis: false, has_draft: false },
      ];
    },
    learningItem(id, signal) {
      signal?.addEventListener("abort", () => aborted.push(id));
      return id === 2 ? first.promise : second.promise;
    },
  });
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(inbox.current.selectedId, 2);
  assert.equal(inbox.current.detailLoading, true);

  // Switch rapidly to item 1 before item 2 resolves.
  inbox.current.setSelectedId(1);
  inbox.flush(true, true);
  assert.deepEqual(aborted, [2]);

  // Late response for item 2 must be ignored.
  first.resolve(item(2, "analyzed"));
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(inbox.current.selectedId, 1);
  assert.equal(inbox.current.selectedItem, null);

  // Resolving item 1 populates the active detail pane.
  second.resolve(item(1, "card_draft"));
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal((inbox.current.selectedItem as LearningItem | null)?.id, 1);
  assert.equal(inbox.current.detailLoading, false);
});

test("detail fetch failure exposes error and retrySelectedItem recovers", async () => {
  let attempts = 0;
  const inbox = await inboxHarness({
    async learningItems() {
      return [summary(5)];
    },
    async learningItem(id) {
      attempts += 1;
      if (attempts === 1) throw new Error("network down");
      return item(id, "analyzed");
    },
  });
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.match(inbox.current.detailError, /network down/);
  assert.equal(inbox.current.selectedItem, null);

  inbox.current.retrySelectedItem();
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(inbox.current.detailError, "");
  assert.equal((inbox.current.selectedItem as LearningItem | null)?.id, 5);
  assert.equal(attempts, 2);
});

async function virtualWindowHarness() {
  const slots: unknown[] = [];
  let index = 0;
  let changed = false;
  let layoutEffects: { deps: unknown[] | undefined; cleanup?: () => void; callback: () => void | (() => void) }[] = [];
  let passiveEffects: { deps: unknown[] | undefined; cleanup?: () => void; callback: () => void | (() => void) }[] = [];
  const pendingLayout: number[] = [];
  const pendingPassive: number[] = [];
  let layoutSlot = 0;
  let passiveSlot = 0;

  const depsChanged = (prev: unknown[] | undefined, next: unknown[] | undefined) => {
    if (prev === undefined || next === undefined) return true;
    if (prev.length !== next.length) return true;
    return next.some((dep, i) => !Object.is(dep, prev[i]));
  };

  const hooks = {
    useState(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
      return [slots[slot], (value: unknown) => {
        const next = typeof value === "function" ? value(slots[slot]) : value;
        if (!Object.is(next, slots[slot])) changed = true;
        slots[slot] = next;
      }];
    },
    useReducer(reducer: (state: unknown, action: unknown) => unknown, initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = initial;
      return [slots[slot], (action: unknown) => {
        const next = reducer(slots[slot], action);
        if (!Object.is(next, slots[slot])) changed = true;
        slots[slot] = next;
      }];
    },
    useRef(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = { current: initial };
      return slots[slot];
    },
    useMemo<T>(callback: () => T, deps: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
      if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
        slots[slot] = { deps, value: callback() };
      }
      return (slots[slot] as { value: T }).value;
    },
    useCallback<T>(callback: T, deps: unknown[]) {
      return hooks.useMemo(() => callback, deps);
    },
    useLayoutEffect(callback: () => void | (() => void), deps?: unknown[]) {
      const slot = layoutSlot++;
      const prev = layoutEffects[slot];
      if (!prev || depsChanged(prev.deps, deps)) {
        layoutEffects[slot] = { deps, cleanup: prev?.cleanup, callback };
        pendingLayout.push(slot);
      }
    },
    useEffect(callback: () => void | (() => void), deps?: unknown[]) {
      const slot = passiveSlot++;
      const prev = passiveEffects[slot];
      if (!prev || depsChanged(prev.deps, deps)) {
        passiveEffects[slot] = { deps, cleanup: prev?.cleanup, callback };
        pendingPassive.push(slot);
      }
    },
  };

  const key = `learningInboxVirtualTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: { hooks } });
  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/hooks/use-virtual-list.ts", import.meta.url))],
    bundle: true, write: false, format: "esm", platform: "node",
    plugins: [{
      name: "react-hooks-mock",
      setup(builder) {
        builder.onResolve({ filter: /^(react|react-dom)$/ }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react-dom") {
            return { contents: "export const flushSync = (fn) => fn();" };
          }
          return {
            contents: `export const {useState, useReducer, useRef, useMemo, useCallback, useLayoutEffect, useEffect} = globalThis.${key}.hooks;`,
          };
        });
      },
    }],
  });
  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/shared/hooks/use-virtual-list.ts");
  Reflect.deleteProperty(globalThis, key);

  let current!: ReturnType<typeof mod.useVirtualList>;
  function flush(options: Parameters<typeof mod.useVirtualList>[0]) {
    for (let cycle = 0; cycle < 20; cycle++) {
      let settled = false;
      for (let syncPass = 0; syncPass < 20; syncPass++) {
        changed = false;
        index = 0;
        layoutSlot = 0;
        passiveSlot = 0;
        current = mod.useVirtualList(options);
        while (pendingLayout.length) {
          const slot = pendingLayout.shift()!;
          layoutEffects[slot].cleanup?.();
          const cleanup = layoutEffects[slot].callback();
          layoutEffects[slot].cleanup = typeof cleanup === "function" ? cleanup : undefined;
        }
        if (!changed) {
          settled = true;
          break;
        }
      }
      if (!settled) throw new Error("Virtual window layout effects did not settle");
      changed = false;
      while (pendingPassive.length) {
        const slot = pendingPassive.shift()!;
        passiveEffects[slot].cleanup?.();
        const cleanup = passiveEffects[slot].callback();
        passiveEffects[slot].cleanup = typeof cleanup === "function" ? cleanup : undefined;
      }
      if (!changed) return current;
    }
    throw new Error("Virtual window hook did not settle");
  }
  function unmount() {
    for (const entry of layoutEffects) entry?.cleanup?.();
    for (const entry of passiveEffects) entry?.cleanup?.();
    layoutEffects = [];
    passiveEffects = [];
  }
  return { mod, flush, unmount, get current() { return current; } };
}

test("useVirtualList skips virtualization at or below 40 items and virtualizes above 40", async () => {
  const harness = await virtualWindowHarness();
  const scrollListeners = new Set<() => void>();
  const listEl = {
    scrollTop: 0,
    clientHeight: 500,
    scrollHeight: 9120,
    ownerDocument: {
      defaultView: {
        setTimeout: globalThis.setTimeout.bind(globalThis),
        clearTimeout: globalThis.clearTimeout.bind(globalThis),
        requestAnimationFrame: (cb: FrameRequestCallback) => globalThis.setTimeout(() => cb(Date.now()), 0),
        cancelAnimationFrame: (id: number) => globalThis.clearTimeout(id),
      },
    },
    scrollTo({ top }: { top?: number }) {
      if (typeof top === "number") {
        this.scrollTop = top;
        for (const listener of scrollListeners) listener();
      }
    },
    addEventListener(type: string, listener: () => void) {
      if (type === "scroll") scrollListeners.add(listener);
    },
    removeEventListener(type: string, listener: () => void) {
      if (type === "scroll") scrollListeners.delete(listener);
    },
    getBoundingClientRect: () => ({ width: 320, height: 500, top: 0, left: 0, bottom: 500, right: 320 }),
  };
  const getScrollElement = () => listEl as unknown as HTMLDivElement;
  const estimateSize = () => 76;

  try {
    const fortyItems = Array.from({ length: 40 }, (_, i) => summary(i + 1));
    const small = harness.flush({
      count: fortyItems.length,
      getScrollElement,
      estimateSize,
      getItemKey: (i) => fortyItems[i].id,
      initialViewportHeight: 500,
    });
    assert.equal(small.virtualized, false);
    assert.equal(small.startIndex, 0);
    assert.equal(small.endIndex, 39);
    assert.equal(small.segments.length, 40);
    assert.equal(small.segments.every((segment) => segment.type === "item"), true);

    const largeItems = Array.from({ length: 120 }, (_, i) => summary(i + 1));
    const largeOpts = {
      count: largeItems.length,
      getScrollElement,
      estimateSize,
      getItemKey: (i: number) => largeItems[i].id,
      initialViewportHeight: 500,
    };
    const large = harness.flush(largeOpts);
    assert.equal(large.virtualized, true);
    assert.equal(large.startIndex, 0);
    assert.equal(large.totalHeight, 120 * 76);
    const mountedCount = large.segments.filter((segment) => segment.type === "item").length;
    assert.ok(mountedCount > 0 && mountedCount < 30, `expected bounded mounted count, got ${mountedCount}`);
    assert.equal(large.segments.at(-1)?.type, "spacer");

    // Scroll to an off-screen index and verify the window shifts to mount it.
    large.scrollToIndex(80, { align: "center" });
    const scrolled = harness.flush(largeOpts);
    assert.ok(scrolled.startIndex <= 80 && scrolled.endIndex >= 80, "index 80 should be mounted after scrollToIndex");
    assert.equal(scrolled.segments[0]?.type, "spacer");

    // Resetting scroll to 0 brings the window back to the top.
    listEl.scrollTop = 0;
    scrolled.syncScroll(0);
    const reset = harness.flush(largeOpts);
    assert.equal(reset.startIndex, 0);
    assert.equal(reset.topSpacerHeight, 0);
  } finally {
    harness.unmount();
  }
});

test("useVirtualList updates cached heights via measureElement and ResizeObserver for variable rows", async () => {
  const observedEntries: Array<{ observer: MockResizeObserver; element: unknown }> = [];
  const originalResizeObserver = globalThis.ResizeObserver;
  class MockResizeObserver {
    callback: ResizeObserverCallback;
    constructor(callback: ResizeObserverCallback) {
      this.callback = callback;
    }
    observe(element: Element) {
      observedEntries.push({ observer: this, element });
    }
    unobserve() {}
    disconnect() {}
  }
  globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;

  const harness = await virtualWindowHarness();
  try {
    const items = Array.from({ length: 60 }, (_, i) => summary(i + 1));
    const listEl = {
      scrollTop: 0,
      clientHeight: 500,
      scrollHeight: 4560,
      ownerDocument: {
        defaultView: {
          ResizeObserver: MockResizeObserver,
          setTimeout: globalThis.setTimeout.bind(globalThis),
          clearTimeout: globalThis.clearTimeout.bind(globalThis),
          requestAnimationFrame: (cb: FrameRequestCallback) => globalThis.setTimeout(() => cb(Date.now()), 0),
          cancelAnimationFrame: (id: number) => globalThis.clearTimeout(id),
        },
      },
      scrollTo({ top }: { top?: number }) {
        if (typeof top === "number") this.scrollTop = top;
      },
      addEventListener() {},
      removeEventListener() {},
      getBoundingClientRect: () => ({ width: 320, height: 500, top: 0, left: 0, bottom: 500, right: 320 }),
    };
    const opts = {
      count: items.length,
      getScrollElement: () => listEl as unknown as HTMLDivElement,
      estimateSize: () => 76,
      getItemKey: (i: number) => items[i].id,
      initialViewportHeight: 500,
    };

    const initial = harness.flush(opts);
    const mountedIndices = initial.segments
      .filter((segment): segment is { type: "item"; index: number } => segment.type === "item")
      .map((segment) => segment.index);
    const rowHeights = new Map<number, number>(mountedIndices.map((idx) => [idx, idx % 2 === 0 ? 54 : 76]));
    const rowElements = mountedIndices.map((idx) => ({
      isConnected: true,
      getAttribute: (name: string) => (name === "data-index" ? String(idx) : null),
      offsetHeight: 0,
      getBoundingClientRect: () => ({ height: rowHeights.get(idx) ?? 76 }),
    }));
    for (const el of rowElements) {
      initial.measureElement(el as unknown as HTMLElement);
    }

    const measured = harness.flush(opts);
    const measuredSum = mountedIndices.reduce((sum, idx) => sum + (rowHeights.get(idx) ?? 76), 0);
    const unmeasuredSum = (60 - mountedIndices.length) * 76;
    assert.equal(measured.totalHeight, measuredSum + unmeasuredSum);

    // Simulate ResizeObserver reporting row 1 shrinking from 76px to 52px.
    const row1 = rowElements[1];
    const rowObserverEntry = observedEntries.find((entry) => entry.element === row1);
    assert.ok(rowObserverEntry, "expected ResizeObserver to observe mounted row element");
    rowHeights.set(1, 52);
    rowObserverEntry.observer.callback(
      [{ target: row1 as unknown as Element, borderBoxSize: [{ blockSize: 52, inlineSize: 280 }] } as unknown as ResizeObserverEntry],
      rowObserverEntry.observer as unknown as ResizeObserver,
    );
    const updated = harness.flush(opts);
    assert.equal(updated.totalHeight, measured.totalHeight - (76 - 52));
  } finally {
    harness.unmount();
    globalThis.ResizeObserver = originalResizeObserver;
  }
});

test("useVirtualList prefers offsetHeight over transformed bounding rects and keeps pinned indices mounted", async () => {
  const originalResizeObserver = globalThis.ResizeObserver;
  class NoopResizeObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  globalThis.ResizeObserver = NoopResizeObserver as unknown as typeof ResizeObserver;

  const harness = await virtualWindowHarness();
  try {
    const items = Array.from({ length: 80 }, (_, i) => summary(i + 1));
    const listEl = {
      scrollTop: 0,
      clientHeight: 500,
      scrollHeight: 6080,
      ownerDocument: {
        defaultView: {
          ResizeObserver: NoopResizeObserver,
          setTimeout: globalThis.setTimeout.bind(globalThis),
          clearTimeout: globalThis.clearTimeout.bind(globalThis),
          requestAnimationFrame: (cb: FrameRequestCallback) => globalThis.setTimeout(() => cb(Date.now()), 0),
          cancelAnimationFrame: (id: number) => globalThis.clearTimeout(id),
        },
      },
      scrollTo({ top }: { top?: number }) {
        if (typeof top === "number") this.scrollTop = top;
      },
      addEventListener() {},
      removeEventListener() {},
      getBoundingClientRect: () => ({ width: 320, height: 500, top: 0, left: 0, bottom: 500, right: 320 }),
    };
    const opts = {
      count: items.length,
      getScrollElement: () => listEl as unknown as HTMLDivElement,
      estimateSize: () => 76,
      getItemKey: (i: number) => items[i].id,
      pinnedIndices: [75],
      initialViewportHeight: 500,
    };

    const initial = harness.flush(opts);
    const mountedIndices = initial.segments
      .filter((segment): segment is { type: "item"; index: number } => segment.type === "item")
      .map((segment) => segment.index);
    assert.ok(mountedIndices.includes(75), "expected pinned index 75 to stay mounted outside viewport");

    // Simulate a scale(0.992) ancestor transform where getBoundingClientRect().height is shrunken
    // relative to the true CSS layout offsetHeight.
    for (const idx of mountedIndices) {
      initial.measureElement({
        isConnected: true,
        getAttribute: (name: string) => (name === "data-index" ? String(idx) : null),
        offsetHeight: 92,
        getBoundingClientRect: () => ({ height: 91.26 }),
      } as unknown as HTMLElement);
    }

    const measured = harness.flush(opts);
    assert.equal(
      measured.totalHeight,
      mountedIndices.length * 92 + (items.length - mountedIndices.length) * 76,
      "initial measurement should use untransformed offsetHeight rather than scaled bounding rect",
    );
  } finally {
    harness.unmount();
    globalThis.ResizeObserver = originalResizeObserver;
  }
});

test("useVirtualList compensates height deltas above the viewport when reading history without interfering when pinned to bottom", async () => {
  const observedEntries: Array<{ observer: MockResizeObserver; element: unknown }> = [];
  const originalResizeObserver = globalThis.ResizeObserver;
  class MockResizeObserver {
    callback: ResizeObserverCallback;
    constructor(callback: ResizeObserverCallback) {
      this.callback = callback;
    }
    observe(element: Element) {
      observedEntries.push({ observer: this, element });
    }
    unobserve() {}
    disconnect() {}
  }
  globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;

  const harness = await virtualWindowHarness();
  try {
    let items = Array.from({ length: 100 }, (_, i) => summary(i + 1));
    const scrollListeners = new Set<() => void>();
    const listEl = {
      scrollTop: 0,
      clientHeight: 500,
      scrollHeight: 7600,
      ownerDocument: {
        defaultView: {
          ResizeObserver: MockResizeObserver,
          setTimeout: globalThis.setTimeout.bind(globalThis),
          clearTimeout: globalThis.clearTimeout.bind(globalThis),
          requestAnimationFrame: (cb: FrameRequestCallback) => globalThis.setTimeout(() => cb(Date.now()), 0),
          cancelAnimationFrame: (id: number) => globalThis.clearTimeout(id),
        },
      },
      scrollTo(arg: number | { top?: number }) {
        const top = typeof arg === "number" ? arg : arg?.top;
        if (typeof top === "number") {
          this.scrollTop = top;
          for (const listener of scrollListeners) listener();
        }
      },
      addEventListener(type: string, listener: () => void) {
        if (type === "scroll") scrollListeners.add(listener);
      },
      removeEventListener(type: string, listener: () => void) {
        if (type === "scroll") scrollListeners.delete(listener);
      },
      getBoundingClientRect: () => ({ width: 320, height: 500, top: 0, left: 0, bottom: 500, right: 320 }),
    };

    const makeOpts = (anchorBottom: boolean, onStickToBottom?: () => void) => ({
      count: items.length,
      getScrollElement: () => listEl as unknown as HTMLDivElement,
      estimateSize: () => 76,
      getItemKey: (i: number) => items[i].id,
      anchorBottom,
      onStickToBottom,
      initialViewportHeight: 500,
    });

    // Scroll into the middle of the list while reading history (!anchorBottom).
    // Row 20 starts at 20 * 76 = 1520, ends at 1596. Set scrollTop = 1550 so row 20 straddles the top fold,
    // and row 18 (1368..1444) is completely above the viewport.
    let state = harness.flush(makeOpts(false));
    listEl.scrollTop = 1550;
    state.syncScroll(1550);
    state = harness.flush(makeOpts(false));

    // First measurement of row 20 (straddling top fold: item.start=1520 < 1550 < item.end=1596) growing +44px
    const row20El = {
      isConnected: true,
      getAttribute: (name: string) => (name === "data-index" ? "20" : null),
      offsetHeight: 120,
      getBoundingClientRect: () => ({ height: 120 }),
    };
    state.measureElement(row20El as unknown as HTMLElement);
    state = harness.flush(makeOpts(false));
    assert.equal(listEl.scrollTop, 1550 + 44, "first-measured item straddling top fold should compensate scrollTop");

    // Re-measurement of row 20 (still straddling top fold after scrollTop=1594: start=1520 < 1594 < end=1640)
    // growing another +30px should NOT drag the viewport down.
    const row20Observer = observedEntries.find((entry) => entry.element === row20El);
    assert.ok(row20Observer, "expected ResizeObserver on row 20");
    row20El.offsetHeight = 150;
    row20Observer.observer.callback(
      [{ target: row20El as unknown as Element, borderBoxSize: [{ blockSize: 150, inlineSize: 280 }] } as unknown as ResizeObserverEntry],
      row20Observer.observer as unknown as ResizeObserver,
    );
    state = harness.flush(makeOpts(false));
    assert.equal(listEl.scrollTop, 1594, "re-measured item straddling top fold must not shift scrollTop");

    // First measurement of row 18 (completely above viewport) growing +50px should compensate scrollTop.
    const row18El = {
      isConnected: true,
      getAttribute: (name: string) => (name === "data-index" ? "18" : null),
      offsetHeight: 126,
      getBoundingClientRect: () => ({ height: 126 }),
    };
    state.measureElement(row18El as unknown as HTMLElement);
    state = harness.flush(makeOpts(false));
    assert.equal(listEl.scrollTop, 1594 + 50, "item completely above viewport should compensate scrollTop");

    // Simulate active user scrolling (native scroll event sets virtualizer.isScrolling = true
    // without a programmatic scrollState). Mounting a newly visible row above the viewport must
    // still measure and compensate scrollTop synchronously BEFORE ResizeObserver fires so
    // flow-layout spacers never paint a 1-frame jump/snap-back jitter.
    listEl.scrollTop = 1500;
    for (const listener of scrollListeners) listener();
    state = harness.flush(makeOpts(false));
    const row17El = {
      isConnected: true,
      getAttribute: (name: string) => (name === "data-index" ? "17" : null),
      offsetHeight: 136,
      getBoundingClientRect: () => ({ height: 136 }),
    };
    state.measureElement(row17El as unknown as HTMLElement);
    assert.equal(
      listEl.scrollTop,
      1500 + (136 - 76),
      "measureElement must synchronously compensate scrollTop while actively scrolling before ResizeObserver fires",
    );
    state = harness.flush(makeOpts(false));

    // Prepending 10 older items while reading history should shift scrollTop by 10 * 76 = 760px.
    const scrollTopBeforePrepend = listEl.scrollTop;
    const prepended = Array.from({ length: 10 }, (_, i) => summary(1000 + i));
    items = [...prepended, ...items];
    state = harness.flush(makeOpts(false));
    assert.equal(
      listEl.scrollTop,
      scrollTopBeforePrepend + 10 * 76,
      "prepending older items should shift scrollTop to keep the reading anchor stable",
    );

    // When pinned to bottom (anchorBottom=true), measuring an item above the viewport must NOT
    // interfere via shouldAdjustScrollPositionOnItemSizeChange; onStickToBottom stays in charge.
    let stickCalls = 0;
    const onStick = () => {
      stickCalls += 1;
      listEl.scrollTop = 7000;
    };
    state = harness.flush(makeOpts(true, onStick));
    assert.ok(stickCalls >= 1, "anchorBottom should invoke onStickToBottom");
    const bottomScrollTop = listEl.scrollTop;
    const row19El = {
      isConnected: true,
      getAttribute: (name: string) => (name === "data-index" ? "29" : null),
      offsetHeight: 140,
      getBoundingClientRect: () => ({ height: 140 }),
    };
    state.measureElement(row19El as unknown as HTMLElement);
    harness.flush(makeOpts(true, onStick));
    assert.equal(listEl.scrollTop, bottomScrollTop, "anchorBottom must not apply upward-reading scroll compensation");
  } finally {
    harness.unmount();
    globalThis.ResizeObserver = originalResizeObserver;
  }
});

test("LearningInbox keeps handleSelectItem and filter options stable across itemEdits updates", async () => {
  const slots: unknown[] = [];
  let index = 0;
  const hooks = {
    memo<T>(component: T) { return component; },
    useState(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
      return [slots[slot], (value: unknown) => {
        slots[slot] = typeof value === "function" ? value(slots[slot]) : value;
      }];
    },
    useReducer(reducer: (state: unknown, action: unknown) => unknown, initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = initial;
      return [slots[slot], (action: unknown) => {
        slots[slot] = reducer(slots[slot], action);
      }];
    },
    useRef(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = { current: initial };
      return slots[slot];
    },
    useMemo<T>(callback: () => T, deps: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
      if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
        slots[slot] = { deps, value: callback() };
      }
      return (slots[slot] as { value: T }).value;
    },
    useCallback<T>(callback: T, deps: unknown[]) {
      return hooks.useMemo(() => callback, deps);
    },
    useEffect() {},
    useLayoutEffect() {},
  };

  const capturedRows: Array<{ onSelect: (id: number) => void; item: LearningItemSummary }> = [];
  const capturedKindOptions: unknown[] = [];
  const DropdownStub = () => null;
  const key = `learningInboxMemoTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks,
      DropdownStub,
      jsx(type: unknown, props: Record<string, unknown>) {
        if (type === DropdownStub) {
          capturedKindOptions.push(props.options);
        } else if (
          typeof type === "function"
          && typeof props.onSelect === "function"
          && props.item
          && typeof props.item === "object"
          && "working_text" in props.item
        ) {
          capturedRows.push({
            onSelect: props.onSelect as (id: number) => void,
            item: props.item as LearningItemSummary,
          });
        }
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/learning/components/LearningInbox.tsx", import.meta.url))],
    bundle: true, write: false, format: "esm", platform: "node", jsx: "automatic",
    plugins: [{
      name: "inbox-component-boundaries",
      setup(builder) {
        builder.onResolve({
          filter: /^(react|react-dom|react\/jsx-runtime|react-i18next|lucide-react)$|\/DropdownField$|\/EmptyState$|\/InlineAlert$|\/LearningItemDetail$|\/LearningSettingsDialog$|\/useTimeFormat$|\/app-utils$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const {memo, useState, useReducer, useRef, useMemo, useCallback, useEffect, useLayoutEffect} = globalThis.${key}.hooks;` };
          }
          if (args.path === "react-dom") {
            return { contents: "export const flushSync = (fn) => fn();" };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          if (args.path === "react-i18next") {
            return { contents: 'const t = key => key; export const useTranslation = () => ({ t });' };
          }
          if (args.path === "lucide-react") {
            return { contents: 'export const BookOpenText = () => null; export const RefreshCw = () => null; export const Search = () => null; export const Settings = () => null; export const X = () => null;' };
          }
          if (args.path.endsWith("DropdownField")) {
            return { contents: `export const DropdownField = globalThis.${key}.DropdownStub;` };
          }
          return {
            contents: [
              "export const EmptyState = () => null;",
              "export const InlineAlert = () => null;",
              "export const LearningItemDetail = () => null;",
              "export const LearningSettingsDialog = () => null;",
              'export const useTimeFormat = () => ({ timeFormatPreference: "24h" });',
              'export const timestamp = () => "";',
            ].join("\n"),
          };
        });
      },
    }],
  });

  const { LearningInbox } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/learning/components/LearningInbox.tsx");
  Reflect.deleteProperty(globalThis, key);

  const items = [summary(1), summary(2), summary(3)];
  const setSelectedId = () => {};
  const setStatusFilter = () => {};
  const setKindFilter = () => {};
  const setSearchQuery = () => {};
  const onDetailOpen = () => {};
  const baseWorkspace = {
    items,
    selectedId: 1,
    selectedItem: item(1),
    setSelectedId,
    statusFilter: "all" as const,
    setStatusFilter,
    kindFilter: "all" as const,
    setKindFilter,
    searchQuery: "",
    setSearchQuery,
    loading: false,
    loadingMore: false,
    hasMore: false,
    loadMore: async () => {},
    error: "",
    clearError: () => {},
    detailError: "",
    retrySelectedItem: () => {},
    locale: "en-US",
  };

  // Render 1 with empty itemEdits
  index = 0;
  capturedRows.length = 0;
  capturedKindOptions.length = 0;
  LearningInbox({
    workspace: { ...baseWorkspace, itemEdits: {} } as never,
    ankiEnabled: false,
    ankiAvailable: false,
    onOpenAiSettings: () => {},
    detailOpen: true,
    onDetailOpen,
    visible: true,
    onOpenMaterials: () => {},
  });
  const firstOnSelect = capturedRows[0]?.onSelect;
  const firstKindOptions = capturedKindOptions[0];
  assert.equal(capturedRows.length, 3);
  assert.equal(typeof firstOnSelect, "function");

  // Render 2 with updated itemEdits (simulating a typing keystroke in detail view)
  index = 0;
  capturedRows.length = 0;
  capturedKindOptions.length = 0;
  LearningInbox({
    workspace: { ...baseWorkspace, itemEdits: { 1: { workingText: "Edited text" } } } as never,
    ankiEnabled: false,
    ankiAvailable: false,
    onOpenAiSettings: () => {},
    detailOpen: true,
    onDetailOpen,
    visible: true,
    onOpenMaterials: () => {},
  });
  const secondOnSelect = capturedRows[0]?.onSelect;
  const secondKindOptions = capturedKindOptions[0];
  assert.equal(secondOnSelect, firstOnSelect, "handleSelectItem must stay referentially stable across itemEdits changes");
  assert.equal(secondKindOptions, firstKindOptions, "kindOptions must stay referentially stable when t does not change");
});

test("leaving Learning page releases cached full details and trims extra pages while preserving first-page summaries", async () => {
  let listLoads = 0;
  const detailFetches: number[] = [];
  const inbox = await inboxHarness({
    async learningItems(options) {
      listLoads += 1;
      const start = options?.beforeId ? options.beforeId - 1 : 120;
      return Array.from({ length: 50 }, (_, i) => summary(start - i));
    },
    async learningItem(id) {
      detailFetches.push(id);
      return item(id, "analyzed");
    },
  });

  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(listLoads, 1);
  assert.equal(inbox.current.items.length, 50);
  assert.equal((inbox.current.selectedItem as LearningItem | null)?.id, 120);

  await inbox.current.loadMore();
  inbox.flush(true, true);
  assert.equal(inbox.current.items.length, 100);

  // Leave Learning page (active=false, enabled=true): full detail cache cleared & summaries trimmed to 50.
  inbox.flush(false, true);
  assert.equal(inbox.current.selectedItem, null);
  assert.equal(inbox.current.items.length, 50);
  assert.equal(inbox.current.hasMore, true);

  // Return to Learning page: summary list is reused without reload, active item detail is re-fetched.
  inbox.flush(true, true);
  await Promise.resolve();
  inbox.flush(true, true);
  assert.equal(listLoads, 2);
  assert.equal((inbox.current.selectedItem as LearningItem | null)?.id, 120);
  assert.deepEqual(detailFetches, [120, 120]);
});


