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
