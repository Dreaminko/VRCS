import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { Health } from "../src/core-client/types.ts";
import type { DictionaryEntry } from "../src/dictionary/types.ts";
import {
  dictEntryKey,
  tabCountLabel,
  type TabCountSearchSlice,
} from "../src/search/useGlobalSearchNavigation.ts";

async function loadTsxModule<T>(relativePath: string): Promise<T> {
  const bundle = await build({
    entryPoints: [fileURLToPath(new URL(relativePath, import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "helper-test-stubs",
      setup(builder) {
        builder.onResolve({ filter: /^(react|react\/jsx-runtime|react-dom|react-i18next|lucide-react)$/ }, (args) => ({
          path: args.path,
          namespace: "stub-pkg",
        }));
        builder.onResolve({ filter: /(\.css|\?raw)$/ }, (args) => ({
          path: args.path,
          namespace: "stub-asset",
        }));
        builder.onResolve({ filter: /\/(LearningWorkspace|AutomationWorkspace|SettingsPanel|ChatboxComposer|UpdateDetailsDialog)$/ }, (args) => ({
          path: args.path,
          namespace: "stub-lazy",
        }));
        builder.onLoad({ filter: /.*/, namespace: "stub-pkg" }, (args) => {
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = Symbol('Fragment'); export const jsx = () => null; export const jsxs = () => null;" };
          }
          if (args.path === "react") {
            return {
              contents: "export const lazy = (fn) => fn; export const useCallback = (fn) => fn; export const useEffect = () => {}; export const useLayoutEffect = () => {}; export const useRef = (v) => ({ current: v }); export const useSyncExternalStore = () => null; export default {};",
            };
          }
          if (args.path === "react-i18next") {
            return { contents: "export const useTranslation = () => ({ t: (k) => k });" };
          }
          return { contents: "export const LoaderCircle = () => null; export default {};" };
        });
        builder.onLoad({ filter: /.*/, namespace: "stub-asset" }, () => ({
          contents: "export default '';",
        }));
        builder.onLoad({ filter: /.*/, namespace: "stub-lazy" }, () => ({
          contents: "export const LearningWorkspace = () => null; export const AutomationWorkspace = () => null; export const SettingsPanel = () => null; export const ChatboxComposer = () => null; export const UpdateDetailsDialog = () => null;",
        }));
      },
    }],
  });
  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0]!.text).toString("base64")}`
  ) as Promise<T>;
}

test("dictEntryKey produces distinct keys across dictionary, term, reading, and index", () => {
  const entryA: DictionaryEntry = {
    term: "食べる",
    reading: "たべる",
    definition: "to eat",
    dictionary: "JMdict",
    language: "ja",
  };
  const entryB: DictionaryEntry = {
    term: "食べる",
    reading: undefined,
    definition: "to eat",
    dictionary: undefined,
    language: "ja",
  };

  assert.equal(dictEntryKey(entryA, 0), "JMdict:食べる:たべる:0");
  assert.equal(dictEntryKey(entryA, 1), "JMdict:食べる:たべる:1");
  assert.equal(dictEntryKey(entryB, 2), ":食べる::2");
});

test("tabCountLabel formats counts per tab and respects subtitleHasMore and hasQuery", () => {
  const baseSearch: TabCountSearchSlice = {
    subtitleItems: [{ subtitle: {} as never, matched_field: "original", matched_text: "a" }],
    subtitleHasMore: false,
    conversationResults: [{ id: "c1" } as never, { id: "c2" } as never],
    learningItems: [{ id: 1 } as never],
    dictionaryItems: [{ term: "a", definition: "b" } as never],
    hasQuery: true,
    settingsResults: [{ id: "s1" } as never],
    quickActionResults: [{ id: "newConversation", titleKey: "k", keywords: [] }],
  };

  assert.equal(tabCountLabel("all", baseSearch), null);
  assert.equal(tabCountLabel("subtitles", baseSearch), "1");
  assert.equal(tabCountLabel("subtitles", { ...baseSearch, subtitleHasMore: true }), "1+");
  assert.equal(tabCountLabel("subtitles", { ...baseSearch, subtitleItems: [] }), null);
  assert.equal(tabCountLabel("conversations", baseSearch), "2");
  assert.equal(tabCountLabel("conversations", { ...baseSearch, conversationResults: [] }), null);
  assert.equal(tabCountLabel("learning", baseSearch), "1");
  assert.equal(tabCountLabel("dictionary", baseSearch), "1");
  assert.equal(tabCountLabel("settings", baseSearch), "2");
  assert.equal(tabCountLabel("settings", { ...baseSearch, hasQuery: false }), null);
  assert.equal(tabCountLabel("settings", { ...baseSearch, settingsResults: [], quickActionResults: [] }), null);
});

test("groupNoteLines groups titled sections, leading bullets, and varied bullet markers", async () => {
  const { groupNoteLines } = await loadTsxModule<typeof import("../src/learning/components/EditableStructuredBlocks.tsx")>(
    "../src/learning/components/EditableStructuredBlocks.tsx",
  );

  assert.deepEqual(groupNoteLines([]), []);

  assert.deepEqual(
    groupNoteLines([
      "- leading bullet",
      "Grammar",
      "* point one",
      "• point two",
      "Usage",
      "- example",
    ]),
    [
      { title: null, items: ["leading bullet"] },
      { title: "Grammar", items: ["point one", "point two"] },
      { title: "Usage", items: ["example"] },
    ],
  );
});

test("settingsHealthKey ignores volatile player arrays and detects other health changes", async () => {
  const { settingsHealthKey, isSettingsHealthEqual } = await loadTsxModule<
    typeof import("../src/app/desktop-shell-pages.tsx")
  >("../src/app/desktop-shell-pages.tsx");

  assert.equal(settingsHealthKey(null), null);
  assert.equal(isSettingsHealthEqual(null, null), true);

  const healthA = {
    status: "ok",
    asr_status: "ready",
    capture_requested: false,
    network_players: [{ id: "p1", name: "Alice" }],
    player_audio: { enabled: true, players: [{ id: "p1" }] },
    network_capture: { enabled: false, players: [{ id: "p2" }] },
  } as unknown as Health;

  const healthB = {
    status: "ok",
    asr_status: "ready",
    capture_requested: false,
    network_players: [{ id: "p3", name: "Bob" }],
    player_audio: { enabled: true, players: [] },
    network_capture: { enabled: false, players: [{ id: "p9" }] },
  } as unknown as Health;

  const healthC = {
    ...healthA,
    capture_requested: true,
  } as unknown as Health;

  assert.equal(isSettingsHealthEqual(healthA, healthB), true);
  assert.equal(isSettingsHealthEqual(healthA, healthC), false);
  assert.notEqual(settingsHealthKey(healthA), settingsHealthKey(healthC));
});
