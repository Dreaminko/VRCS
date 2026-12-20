import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createInstance } from "i18next";

import {
  QUICK_ACTIONS,
  SETTINGS_TARGETS,
  matchQuickActions,
  matchSettingsTargets,
} from "../src/search/settings-index.ts";
import { DEFAULT_FEATURE_SETTINGS } from "../src/settings/feature-availability.ts";

type JsonObject = Record<string, unknown>;

const LOCALES = ["en-US", "ja-JP", "zh-CN", "zh-Hant"] as const;

function loadLocale(locale: string): JsonObject {
  return JSON.parse(
    readFileSync(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), "utf8"),
  ) as JsonObject;
}

async function createTranslator(locale: (typeof LOCALES)[number]): Promise<(key: string) => string> {
  const i18n = createInstance();
  await i18n.init({
    resources: Object.fromEntries(LOCALES.map((name) => [name, {
      translation: loadLocale(name).translation as JsonObject,
    }])),
    lng: locale,
    fallbackLng: "en-US",
    interpolation: { escapeValue: false },
  });
  return (key: string) => i18n.t(key);
}

test("all four locales define non-empty search keywords for every settings target and quick action", async () => {
  for (const locale of LOCALES) {
    const t = await createTranslator(locale);

    for (const target of SETTINGS_TARGETS) {
      assert.equal(target.keywordsKey, `globalSearch.settingsKeywords.${target.id}`);
      const value = t(target.keywordsKey);
      assert.ok(
        value && value.trim().length > 0 && value !== target.keywordsKey,
        `${locale}: missing or empty keywordsKey ${target.keywordsKey}`,
      );
      const tokens = value.split(/[,，、]/).map((token) => token.trim()).filter(Boolean);
      assert.ok(
        tokens.length > 0,
        `${locale}: ${target.keywordsKey} must yield at least one non-empty keyword token`,
      );
    }

    for (const action of QUICK_ACTIONS) {
      assert.equal(action.keywordsKey, `globalSearch.quickActionKeywords.${action.id}`);
      const value = t(action.keywordsKey);
      assert.ok(
        value && value.trim().length > 0 && value !== action.keywordsKey,
        `${locale}: missing or empty keywordsKey ${action.keywordsKey}`,
      );
      const tokens = value.split(/[,，、]/).map((token) => token.trim()).filter(Boolean);
      assert.ok(
        tokens.length > 0,
        `${locale}: ${action.keywordsKey} must yield at least one non-empty keyword token`,
      );
    }
  }
});

test("matchSettingsTargets and matchQuickActions support Japanese queries", async () => {
  const t = await createTranslator("ja-JP");

  const fontMatches = matchSettingsTargets("フォント", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(fontMatches.some((item) => item.id === "sys-font"));

  const micMatches = matchSettingsTargets("マイク", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(micMatches.some((item) => item.id === "audio-own-voice"));

  const gpuMatches = matchSettingsTargets("グラフィックボード", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(gpuMatches.some((item) => item.id === "api-local-gpu"));

  const propMatches = matchSettingsTargets("アバター", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(propMatches.some((item) => item.id === "conn-unitext"));

  const mcpMatches = matchSettingsTargets("サーバー", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(mcpMatches.some((item) => item.id === "conn-mcp"));

  assert.ok(matchQuickActions("新規", t).some((item) => item.id === "newConversation"));
  assert.ok(matchQuickActions("送信", t).some((item) => item.id === "toggleChatbox"));
  assert.ok(matchQuickActions("コンパクト", t).some((item) => item.id === "enterCompact"));
});

test("matchSettingsTargets and matchQuickActions support Traditional Chinese queries", async () => {
  const t = await createTranslator("zh-Hant");

  const fontMatches = matchSettingsTargets("字體", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(fontMatches.some((item) => item.id === "sys-font"));

  const trayMatches = matchSettingsTargets("系統匣", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(trayMatches.some((item) => item.id === "sys-tray"));

  const micMatches = matchSettingsTargets("麥克風", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(micMatches.some((item) => item.id === "audio-own-voice"));

  const gpuMatches = matchSettingsTargets("顯示卡", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(gpuMatches.some((item) => item.id === "api-local-gpu"));

  const unitextMatches = matchSettingsTargets("虛擬化身", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(unitextMatches.some((item) => item.id === "conn-unitext"));

  const mcpMatches = matchSettingsTargets("伺服器", DEFAULT_FEATURE_SETTINGS, t);
  assert.ok(mcpMatches.some((item) => item.id === "conn-mcp"));

  assert.ok(matchQuickActions("工作階段", t).some((item) => item.id === "newConversation"));
  assert.ok(matchQuickActions("傳送", t).some((item) => item.id === "toggleChatbox"));
  assert.ok(matchQuickActions("精簡", t).some((item) => item.id === "enterCompact"));
});

test("matchSettingsTargets and matchQuickActions continue to match English and Simplified Chinese queries", async () => {
  const enT = await createTranslator("en-US");
  assert.ok(matchSettingsTargets("typeface", DEFAULT_FEATURE_SETTINGS, enT).some((item) => item.id === "sys-font"));
  assert.ok(matchSettingsTargets("flashcard", DEFAULT_FEATURE_SETTINGS, enT).some((item) => item.id === "conn-anki"));
  assert.ok(matchQuickActions("floating", enT).some((item) => item.id === "enterCompact"));

  const zhT = await createTranslator("zh-CN");
  assert.ok(matchSettingsTargets("系统托盘", DEFAULT_FEATURE_SETTINGS, zhT).some((item) => item.id === "sys-tray"));
  assert.ok(matchSettingsTargets("道具", DEFAULT_FEATURE_SETTINGS, zhT).some((item) => item.id === "conn-unitext"));
  assert.ok(matchSettingsTargets("服务器", DEFAULT_FEATURE_SETTINGS, zhT).some((item) => item.id === "conn-mcp"));
  assert.ok(matchQuickActions("悬浮", zhT).some((item) => item.id === "enterCompact"));
});

test("handles full-width comma delimiters, empty segments, and raw-key test stubs safely", () => {
  const rawKeyStub = (key: string) => key;
  // Raw keywordsKey strings must be filtered out so they do not match arbitrary queries.
  assert.equal(matchSettingsTargets("settingskeywords", DEFAULT_FEATURE_SETTINGS, rawKeyStub).length, 0);
  assert.equal(matchQuickActions("quickactionkeywords", rawKeyStub).length, 0);
  // Language-neutral technical keywords still match with a minimal stub.
  assert.ok(matchSettingsTargets("unitext", DEFAULT_FEATURE_SETTINGS, rawKeyStub).some((item) => item.id === "conn-unitext"));
  assert.ok(matchSettingsTargets("mcp", DEFAULT_FEATURE_SETTINGS, rawKeyStub).some((item) => item.id === "conn-mcp"));
  assert.ok(matchQuickActions("osc", rawKeyStub).some((item) => item.id === "toggleChatbox"));

  // Full-width commas and stray delimiters must split cleanly without empty-string matches.
  const delimiterStub = (key: string) => {
    if (key === "globalSearch.settingsKeywords.sys-font") return "，書体、 、カスタム書体,,";
    if (key === "globalSearch.quickActionKeywords.enterCompact") return "、ミニ表示， ,";
    return "";
  };
  assert.ok(matchSettingsTargets("書体", DEFAULT_FEATURE_SETTINGS, delimiterStub).some((item) => item.id === "sys-font"));
  assert.ok(matchSettingsTargets("カスタム書体", DEFAULT_FEATURE_SETTINGS, delimiterStub).some((item) => item.id === "sys-font"));
  assert.equal(matchSettingsTargets("unrelated-query-xyz", DEFAULT_FEATURE_SETTINGS, delimiterStub).length, 0);
  assert.ok(matchQuickActions("ミニ表示", delimiterStub).some((item) => item.id === "enterCompact"));
  assert.equal(matchQuickActions("unrelated-query-xyz", delimiterStub).length, 0);
});
