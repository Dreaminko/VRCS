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

test("health-store structural comparators ignore volatile player arrays and detect meaningful changes", async () => {
  const { samePlayerAudioSummary, sameLanguageSession } = await loadTsxModule<
    typeof import("../src/core-client/health-store.ts")
  >("../src/core-client/health-store.ts");

  assert.equal(samePlayerAudioSummary(undefined, undefined), true);
  assert.equal(samePlayerAudioSummary(null, null), true);

  const playerAudioA = {
    phase: "running",
    active_players: 2,
    detail: null,
    players: [{ speaker: { id: "p1", index: 0 }, distance_m: 1.5 }],
  } as unknown as NonNullable<Health["player_audio"]>;

  const playerAudioB = {
    phase: "running",
    active_players: 2,
    detail: null,
    players: [{ speaker: { id: "p9", index: 3 }, distance_m: 4.2 }],
  } as unknown as NonNullable<Health["player_audio"]>;

  const playerAudioC = {
    ...playerAudioA,
    phase: "waiting_key",
  } as unknown as NonNullable<Health["player_audio"]>;

  assert.equal(samePlayerAudioSummary(playerAudioA, playerAudioB), true);
  assert.equal(samePlayerAudioSummary(playerAudioA, playerAudioC), false);

  const sessionA = {
    kind: "preset",
    preset_id: "ja-en",
    preset_name: "JA-EN",
    osc_translation_strategy: "preferred_only",
    speaker_recognition_languages: ["ja"],
    microphone_recognition_languages: ["en"],
    translation: { mode: "enabled", speaker_targets: [], microphone_targets: [] },
  } as unknown as Health["language_session"];

  const sessionB = structuredClone(sessionA);
  const sessionC = { ...structuredClone(sessionA), preset_id: "ko-en" } as unknown as Health["language_session"];

  assert.equal(sameLanguageSession(sessionA, sessionB), true);
  assert.equal(sameLanguageSession(sessionA, sessionC), false);
});
