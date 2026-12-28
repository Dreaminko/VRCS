import test from "node:test";
import assert from "node:assert/strict";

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
