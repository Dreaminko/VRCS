import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";

import { formatSettingsDiffChanges } from "../src/search/settings-diff-format.ts";

function makeTranslator(localeFile: string) {
  const raw = JSON.parse(
    readFileSync(join(import.meta.dirname, "../src/i18n/locales", localeFile), "utf8"),
  ) as { translation: Record<string, unknown> };
  return (key: string): string => {
    let cursor: unknown = raw.translation;
    for (const part of key.split(".")) {
      if (cursor && typeof cursor === "object" && part in (cursor as Record<string, unknown>)) {
        cursor = (cursor as Record<string, unknown>)[part];
      } else {
        return key;
      }
    }
    return typeof cursor === "string" ? cursor : key;
  };
}

test("expands object array diffs to only changed leaf fields with localized labels and language names", () => {
  const t = makeTranslator("zh-CN.json");
  const rows = formatSettingsDiffChanges(
    [
      {
        path: "translation.speaker_targets",
        before: [
          {
            backend: "api",
            model: "Index-Translate-35B-A3B",
            profile_id: "managed-index",
            target_language: "en",
            thinking_enabled: false,
          },
        ],
        after: [
          {
            backend: "api",
            model: "Index-Translate-35B-A3B",
            profile_id: "managed-index",
            target_language: "zh-Hans",
            thinking_enabled: false,
          },
        ],
      },
    ],
    "zh-CN",
    t,
  );

  assert.equal(rows.length, 1);
  assert.equal(rows[0]!.rawPath, "translation.speaker_targets[0].target_language");
  assert.equal(rows[0]!.label, "对方语音翻译目标语言");
  assert.equal(rows[0]!.kind, "changed");
  assert.equal(rows[0]!.before, "英语");
  assert.equal(rows[0]!.after, "简体中文");
});

test("formats added and removed array targets, primitive language arrays, enums, booleans, and units", () => {
  const t = makeTranslator("zh-CN.json");
  const rows = formatSettingsDiffChanges(
    [
      {
        path: "translation.mode",
        before: "manual",
        after: "automatic",
      },
      {
        path: "osc.enabled",
        before: false,
        after: true,
      },
      {
        path: "vad.silence_seconds",
        before: 0.6,
        after: 1.2,
      },
      {
        path: "asr.speaker_languages",
        before: ["ja"],
        after: ["ja", "en"],
      },
      {
        path: "translation.microphone_targets",
        before: [{ target_language: "en", model: "gpt-4o-mini" }],
        after: [
          { target_language: "en", model: "gpt-4o-mini" },
          { target_language: "ja", model: "gpt-4o-mini" },
        ],
      },
    ],
    "zh-CN",
    t,
  );

  assert.equal(rows.length, 5);
  assert.deepEqual(
    rows.map((r) => ({ label: r.label, kind: r.kind, before: r.before, after: r.after })),
    [
      { label: "翻译模式", kind: "changed", before: "手动翻译", after: "自动翻译" },
      { label: "VRChat OSC 发送", kind: "changed", before: "关闭", after: "开启" },
      { label: "静音断句时长", kind: "changed", before: "0.6 s", after: "1.2 s" },
      { label: "对方语音识别语言", kind: "changed", before: "日语", after: "日语、英语" },
      { label: "麦克风翻译目标 #2", kind: "added", before: undefined, after: "日语 (gpt-4o-mini)" },
    ],
  );
});
