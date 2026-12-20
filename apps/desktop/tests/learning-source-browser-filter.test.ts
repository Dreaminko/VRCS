import assert from "node:assert/strict";
import { performance } from "node:perf_hooks";
import test from "node:test";

import {
  buildSubtitleSearchRecords,
  filterSubtitleSearchRecords,
} from "../src/learning/source-browser-filter.ts";
import type { Subtitle } from "../src/subtitles/types.ts";

function makeFixture(count: number, nowMs: number): Subtitle[] {
  const languages = ["ja", "en", "zh", "ko"];
  const sources: Array<Subtitle["source"]> = ["speaker", "microphone", "chatbox", "vrchat_chatbox"];
  return Array.from({ length: count }, (_, index) => {
    const ageMs = index < 100
      ? index * 60_000
      : index < 250
        ? 2 * 86_400_000 + index * 60_000
        : 10 * 86_400_000 + index * 60_000;
    return {
      id: index + 1,
      conversation_id: "conv-bench",
      text: `Subtitle line ${index + 1} with VRChat vocabulary item_${index % 25} and conversational context.`,
      source: sources[index % sources.length],
      language: languages[index % languages.length],
      created_at: new Date(nowMs - ageMs).toISOString(),
      started_at: null,
      ended_at: null,
      translations: [
        {
          text: `Translated sentence ${index + 1} matching phrase_${index % 40}`,
          source_language: languages[index % languages.length],
          target_language: "en",
          provider: "local",
          model: null,
          created_at: new Date(nowMs - ageMs).toISOString(),
        },
      ],
    };
  });
}

function naiveFilterSubtitles(
  subtitles: readonly Subtitle[],
  { language, source, range, query, now }: {
    language: string;
    source: string;
    range: string;
    query: string;
    now: number;
  },
): Subtitle[] {
  const todayStart = new Date(now);
  todayStart.setHours(0, 0, 0, 0);
  const todayStartMs = todayStart.getTime();
  const normalizedQuery = query.trim().toLocaleLowerCase();
  return subtitles.filter((subtitle) => {
    if (subtitle.id === null) return false;
    if (language !== "all" && subtitle.language !== language) return false;
    if (source !== "all" && (subtitle.source ?? "speaker") !== source) return false;
    if (range === "today" && new Date(subtitle.created_at).getTime() < todayStartMs) return false;
    if (range === "week" && now - new Date(subtitle.created_at).getTime() > 604_800_000) return false;
    if (normalizedQuery) {
      const searchable = [subtitle.text, ...subtitle.translations.map((translation) => translation.text)]
        .join("\n")
        .toLocaleLowerCase();
      if (!searchable.includes(normalizedQuery)) return false;
    }
    return true;
  });
}

test("precomputed subtitle search records match naive filtering across all filter dimensions", () => {
  const now = Date.UTC(2026, 10, 15, 18, 0, 0);
  const subtitles: Subtitle[] = [
    ...makeFixture(40, now),
    {
      id: null,
      conversation_id: "conv-bench",
      text: "Ephemeral item should be skipped",
      source: "speaker",
      language: "en",
      created_at: new Date(now).toISOString(),
      started_at: null,
      ended_at: null,
      translations: [],
    },
  ];
  const records = buildSubtitleSearchRecords(subtitles);
  assert.equal(records.length, 40);

  const cases = [
    { language: "all", source: "all", range: "all", query: "" },
    { language: "ja", source: "all", range: "all", query: "" },
    { language: "all", source: "microphone", range: "today", query: "" },
    { language: "all", source: "all", range: "week", query: "PHRASE_3" },
    { language: "en", source: "microphone", range: "all", query: "ITEM_1" },
    { language: "all", source: "all", range: "all", query: "  nonexistent  " },
  ];

  for (const criteria of cases) {
    const expected = naiveFilterSubtitles(subtitles, { ...criteria, now }).map((item) => item.id);
    const actual = filterSubtitleSearchRecords(records, { ...criteria, now }).map((item) => item.id);
    assert.deepEqual(actual, expected, `mismatch for criteria ${JSON.stringify(criteria)}`);
  }
});

test("precomputed search index outperforms naive per-keystroke filtering on a 400-subtitle fixture", () => {
  const now = Date.UTC(2026, 10, 15, 18, 0, 0);
  const subtitles = makeFixture(400, now);
  const records = buildSubtitleSearchRecords(subtitles);
  const keystrokes = ["v", "vr", "vrc", "vrch", "vrcha", "vrchat", "phrase_1", "phrase_12", "item_5", ""];
  const iterations = 25;

  // Warmup
  for (const query of keystrokes) {
    naiveFilterSubtitles(subtitles, { language: "all", source: "all", range: "week", query, now });
    filterSubtitleSearchRecords(records, { language: "all", source: "all", range: "week", query, now });
  }

  let naiveTotalMatches = 0;
  const naiveStart = performance.now();
  for (let iter = 0; iter < iterations; iter += 1) {
    for (const query of keystrokes) {
      naiveTotalMatches += naiveFilterSubtitles(subtitles, {
        language: "all",
        source: "all",
        range: "week",
        query,
        now,
      }).length;
    }
  }
  const naiveMs = performance.now() - naiveStart;

  let indexedTotalMatches = 0;
  const indexedStart = performance.now();
  for (let iter = 0; iter < iterations; iter += 1) {
    for (const query of keystrokes) {
      indexedTotalMatches += filterSubtitleSearchRecords(records, {
        language: "all",
        source: "all",
        range: "week",
        query,
        now,
      }).length;
    }
  }
  const indexedMs = performance.now() - indexedStart;

  assert.equal(indexedTotalMatches, naiveTotalMatches);
  assert.ok(
    indexedMs < naiveMs,
    `expected precomputed filter (${indexedMs.toFixed(2)}ms) to be faster than naive filter (${naiveMs.toFixed(2)}ms)`,
  );
});
