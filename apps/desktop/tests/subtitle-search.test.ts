import assert from "node:assert/strict";
import test from "node:test";

import {
  buildSearchSnippet,
  extractPositiveSearchTerms,
  isSubtitleSearchable,
  mergeSubtitleSearchHits,
  subtitleSearchMatchRange,
  subtitleSearchMatchRanges,
} from "../src/subtitles/subtitle-search.ts";
import { matchSettingsTargets } from "../src/search/settings-index.ts";
import { DEFAULT_FEATURE_SETTINGS } from "../src/settings/feature-availability.ts";
import type { SubtitleSearchHit } from "../src/subtitles/types.ts";

function hit(id: number, text: string): SubtitleSearchHit {
  return {
    subtitle: {
      id,
      conversation_id: "conversation-1",
      text,
      language: "en",
      started_at: null,
      ended_at: null,
      created_at: `2026-08-22T00:00:${id.toString().padStart(2, "0")}Z`,
      translations: [],
    },
    matched_field: "original",
    matched_text: text,
  };
}

test("subtitle search accepts any non-empty query", () => {
  assert.equal(isSubtitleSearchable(""), false);
  assert.equal(isSubtitleSearchable("   "), false);
  assert.equal(isSubtitleSearchable("a"), true);
  assert.equal(isSubtitleSearchable("字"), true);
  assert.equal(isSubtitleSearchable("字幕"), true);
  assert.equal(isSubtitleSearchable("字幕検索"), true);
  assert.equal(isSubtitleSearchable("  abc  "), true);
});

test("search pagination preserves order and removes shifted duplicates", () => {
  const merged = mergeSubtitleSearchHits(
    [hit(3, "three"), hit(2, "two")],
    [hit(2, "updated but duplicate"), hit(1, "one")],
  );
  assert.deepEqual(merged.map((item) => item.subtitle.id), [3, 2, 1]);
  assert.equal(merged[1]?.matched_text, "two");
});

test("match highlighting is case insensitive and keeps source offsets", () => {
  assert.deepEqual(subtitleSearchMatchRange("Virtual Market", "market"), {
    start: 8,
    end: 14,
  });
  assert.equal(subtitleSearchMatchRange("Virtual Market", "missing"), null);
});

test("extractPositiveSearchTerms handles phrases and exclusions", () => {
  assert.deepEqual(
    extractPositiveSearchTerms('coffee "cozy shop" -noise -"loud bar"'),
    ["coffee", "cozy shop"],
  );
  assert.deepEqual(extractPositiveSearchTerms("-onlyexcluded"), []);
});

test("subtitleSearchMatchRanges finds and merges overlapping ranges", () => {
  assert.deepEqual(
    subtitleSearchMatchRanges("Coffee and coffee shop", "coffee"),
    [
      { start: 0, end: 6 },
      { start: 11, end: 17 },
    ],
  );
  assert.deepEqual(
    subtitleSearchMatchRanges("ababa", "aba bab"),
    [{ start: 0, end: 4 }],
  );
});

test("buildSearchSnippet centers around match with ellipses", () => {
  const longText = `${"a".repeat(60)}target${"b".repeat(60)}`;
  const snippet = buildSearchSnippet(longText, "target", 40);
  assert.equal(snippet.prefixEllipsis, true);
  assert.equal(snippet.suffixEllipsis, true);
  assert.ok(snippet.text.includes("target"));
});

test("matchSettingsTargets suggests concrete sub-settings and supports fuzzy tokens", () => {
  const dict: Record<string, string> = {
    "settings.categories.vision": "视觉",
    "settings.vrOcr.title": "OCR",
    "settings.ocr.enable": "启用 OCR",
    "settings.vrOcr.useVisionModel": "使用视觉模型",
    "settings.vrOcr.useVisionModelDescription": "使用多模态大语言模型直接完成 OCR 文本识别与翻译。",
    "settings.categories.api": "API 与模型",
    "settings.modelAssignments.models": "模型分配",
    "settings.modelAssignments.visionDefault": "默认视觉模型",
  };
  const t = (key: string) => dict[key] ?? key;

  const visionMatches = matchSettingsTargets("视觉模型", DEFAULT_FEATURE_SETTINGS, t);
  const ids = visionMatches.map((item) => item.id);
  assert.ok(ids.includes("ocr-use-vision-model"));
  assert.ok(ids.includes("api-vision-default"));

  const fuzzyMixed = matchSettingsTargets("ocr视觉", DEFAULT_FEATURE_SETTINGS, t);
  assert.equal(fuzzyMixed[0]?.id, "ocr-use-vision-model");

  const ocrDisabled = matchSettingsTargets("视觉模型", { ...DEFAULT_FEATURE_SETTINGS, ocr: false }, t);
  assert.ok(!ocrDisabled.some((item) => item.id === "ocr-use-vision-model"));
});
