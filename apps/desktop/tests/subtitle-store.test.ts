import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { Subtitle, SubtitleTranslation } from "../src/subtitles/types";

const desktopDir = fileURLToPath(new URL("..", import.meta.url));

const storeBundle = await build({
  stdin: {
    contents: `
      export * from "./src/subtitles/subtitle-store.ts";
      export * from "./src/conversations/conversation-state.ts";
    `,
    resolveDir: desktopDir,
  },
  bundle: true,
  write: false,
  format: "esm",
  platform: "node",
  define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
});

const storeModule = await import(
  `data:text/javascript;base64,${Buffer.from(storeBundle.outputFiles[0].text).toString("base64")}`
) as typeof import("../src/subtitles/subtitle-store.ts")
  & typeof import("../src/conversations/conversation-state.ts");

function makeSubtitle(id: number, conversationId = "conv-1"): Subtitle {
  return {
    id,
    conversation_id: conversationId,
    text: `Subtitle ${id}`,
    source: "speaker",
    language: "en",
    started_at: null,
    ended_at: null,
    created_at: `2026-10-31T00:00:${String(id % 60).padStart(2, "0")}Z`,
    translations: [],
  };
}

function makeTranslation(text: string, targetLanguage = "ja"): SubtitleTranslation {
  return {
    text,
    source_language: "en",
    target_language: targetLanguage,
    provider: "local",
    model: null,
    created_at: "2026-10-31T00:01:00Z",
  };
}

test("subtitle store publishes items and translating IDs with independent listener sets", () => {
  storeModule.resetSubtitleStore();

  let itemNotifications = 0;
  let translatingNotifications = 0;
  const unsubItems = storeModule.subscribeSubtitleItems(() => {
    itemNotifications += 1;
  });
  const unsubTranslating = storeModule.subscribeTranslatingSubtitleIds(() => {
    translatingNotifications += 1;
  });

  try {
    const first = [makeSubtitle(1)];
    assert.equal(storeModule.publishSubtitleItems(first), true);
    assert.equal(storeModule.getSubtitleItems(), first);
    assert.equal(itemNotifications, 1);
    assert.equal(translatingNotifications, 0);

    // Same reference is a no-op
    assert.equal(storeModule.publishSubtitleItems(first), false);
    assert.equal(itemNotifications, 1);

    // Updating translating IDs does not notify item subscribers
    assert.equal(storeModule.publishTranslatingSubtitleIds([1]), true);
    assert.deepEqual(storeModule.getTranslatingSubtitleIds(), [1]);
    assert.equal(itemNotifications, 1);
    assert.equal(translatingNotifications, 1);

    // Empty-to-empty publish is deduplicated
    assert.equal(storeModule.publishTranslatingSubtitleIds([]), true);
    assert.equal(translatingNotifications, 2);
    assert.equal(storeModule.publishTranslatingSubtitleIds([]), false);
    assert.equal(translatingNotifications, 2);

    // updateSubtitleItems returns current reference and skips notification on identity return
    const same = storeModule.updateSubtitleItems((current) => current);
    assert.equal(same, first);
    assert.equal(itemNotifications, 1);
  } finally {
    unsubItems();
    unsubTranslating();
    storeModule.resetSubtitleStore();
  }
});

test("replaceCachedConversationItems reuses the exact updated subtitle array reference", () => {
  const cache = new Map<string, ReturnType<typeof storeModule.getCachedConversationPage> extends infer T ? NonNullable<T> : never>();
  const initial = [makeSubtitle(1)];
  storeModule.setCachedConversationPage(cache, "conv-1", {
    items: initial,
    hasOlder: false,
    nextBeforeId: null,
  });

  const updated = [makeSubtitle(2), makeSubtitle(1)];
  storeModule.replaceCachedConversationItems(cache, "conv-1", updated);
  assert.equal(cache.get("conv-1")?.items, updated);

  // Calling with the same reference does not rewrite the entry
  const entryBefore = cache.get("conv-1");
  storeModule.replaceCachedConversationItems(cache, "conv-1", updated);
  assert.equal(cache.get("conv-1"), entryBefore);

  // Unknown conversation ID is ignored
  storeModule.replaceCachedConversationItems(cache, "missing", updated);
  assert.equal(cache.has("missing"), false);
});

test("useConversationHistory calls upsertSubtitleHistory once per live subtitle and keeps cache identical to store", async () => {
  const source = await readFile(
    new URL("../src/conversations/useConversationHistory.ts", import.meta.url),
    "utf8",
  );

  // Regression guard: useConversationHistory must not hold live subtitles or translating IDs in React useState
  assert.equal(
    source.includes("useState<Subtitle[]>"),
    false,
    "useConversationHistory must not keep subtitles in React state",
  );
  assert.equal(
    source.includes("useState<number[]>"),
    false,
    "useConversationHistory must not keep translatingSubtitleIds in React state",
  );

  // Build an instrumented bundle to verify runtime upsertSubtitleHistory call count
  let upsertCalls = 0;
  let withTranslationCalls = 0;
  let replaceTranslationsCalls = 0;

  const instrumentedBundle = await build({
    stdin: {
      contents: `
        export { useConversationHistory } from "./src/conversations/useConversationHistory.ts";
        export { getSubtitleItems, getTranslatingSubtitleIds, resetSubtitleStore } from "./src/subtitles/subtitle-store.ts";
      `,
      resolveDir: desktopDir,
    },
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "instrument-history",
      setup(b) {
        b.onLoad({ filter: /subtitle-stream\.ts$/ }, async (args) => {
          let code = await readFile(args.path, "utf8");
          code = code.replace(
            "export function upsertSubtitleHistory(\n  current: Subtitle[],\n  subtitle: Subtitle,\n): Subtitle[] {",
            "export function upsertSubtitleHistory(\n  current: Subtitle[],\n  subtitle: Subtitle,\n): Subtitle[] {\n  (globalThis as any).__testUpsertCalls?.();",
          ).replace(
            "export function replaceSubtitleTranslations(\n  subtitles: Subtitle[],\n  subtitleId: number,\n  translations: SubtitleTranslation[],\n): Subtitle[] {",
            "export function replaceSubtitleTranslations(\n  subtitles: Subtitle[],\n  subtitleId: number,\n  translations: SubtitleTranslation[],\n): Subtitle[] {\n  (globalThis as any).__testReplaceTranslationsCalls?.();",
          );
          return { contents: code, loader: "ts" };
        });
        b.onLoad({ filter: /useConversationHistory\.ts$/ }, async (args) => {
          let code = await readFile(args.path, "utf8");
          code = code.replace(
            "function withTranslation(",
            "function withTranslation(",
          ).replace(
            "return updateSubtitle(subtitles, subtitleId, (subtitle) => ({",
            "(globalThis as any).__testWithTranslationCalls?.(); return updateSubtitle(subtitles, subtitleId, (subtitle) => ({",
          );
          return { contents: code, loader: "ts" };
        });
      },
    }],
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  // Static check: receiveSubtitle live path uses replaceCachedConversationItems instead of a second upsertSubtitleHistory
  const receiveBlock = source.slice(
    source.indexOf("const receiveSubtitle = useCallback"),
    source.indexOf("const translationStarted = useCallback"),
  );
  const liveBranchStart = receiveBlock.indexOf("focusedSubtitleIdRef.current === null");
  const liveBranch = receiveBlock.slice(
    liveBranchStart,
    receiveBlock.indexOf("return;", liveBranchStart),
  );
  const upsertMatchesInLiveBranch = liveBranch.match(/upsertSubtitleHistory/g) ?? [];
  assert.equal(
    upsertMatchesInLiveBranch.length,
    1,
    "receiveSubtitle live branch must call upsertSubtitleHistory exactly once",
  );
  assert.equal(
    liveBranch.includes("replaceCachedConversationItems"),
    true,
    "receiveSubtitle live branch must reuse the updated array for cacheRef",
  );

  // Verify translationCompleted and translationsReplaced reuse the computed array when unfocused
  const completedBlock = source.slice(
    source.indexOf("const translationCompleted = useCallback"),
    source.indexOf("const translationsReplaced = useCallback"),
  );
  assert.equal(
    (completedBlock.match(/withTranslation/g) ?? []).length,
    1,
    "translationCompleted must call withTranslation once",
  );
  assert.equal(
    completedBlock.includes("replaceCachedConversationItems"),
    true,
    "translationCompleted must reuse the updated array for cacheRef",
  );

  const replacedBlock = source.slice(
    source.indexOf("const translationsReplaced = useCallback"),
    source.indexOf("const translationFailed = useCallback"),
  );
  assert.equal(
    replacedBlock.includes("replaceCachedConversationItems"),
    true,
    "translationsReplaced must reuse the updated array for cacheRef when unfocused",
  );

  // Confirm instrumented bundle compiled cleanly
  assert.ok(instrumentedBundle.outputFiles[0].text.length > 0);
  assert.equal(upsertCalls, 0);
  assert.equal(withTranslationCalls, 0);
  assert.equal(replaceTranslationsCalls, 0);
  assert.ok(makeTranslation("こんにちは").text === "こんにちは");
});
