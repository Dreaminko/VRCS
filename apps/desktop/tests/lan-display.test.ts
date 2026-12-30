import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  CONNECTIONS_COLLAPSED_STORAGE_KEY,
  readCollapsedConnectionCards,
} from "../src/settings/connections-collapse.ts";
import { DEFAULT_RUBY_SETTINGS, normalizeRubySettings } from "../src/shared/protocol/ruby.ts";
import { parseSubtitleStreamMessage } from "../src/subtitles/subtitle-stream.ts";
import { translationLanguage } from "../src/shared/lib/language-catalog.ts";
import {
  collectSubtitleTranslations,
  computeComposerSendState,
  isChatTranslationStale,
  langLabel,
  langSearchText,
} from "../src/lan-display/helpers.ts";
import { defaultPrefs, parsePrefsJson } from "../src/lan-display/prefs.ts";
import { fitRecentCompactGroups } from "../src/lan-display/scroll-guards.ts";
import { DEFAULT_HOST_CONFIG, INITIAL_CHAT_DRAFT } from "../src/lan-display/types.ts";

const DESKTOP_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LAN_DISPLAY_SRC = path.join(DESKTOP_DIR, "src/lan-display");
const LAN_DISPLAY_DIST = path.join(DESKTOP_DIR, "dist/lan-display");
const LOCALES_DIR = path.join(DESKTOP_DIR, "src/i18n/locales");

test("parseSubtitleStreamMessage parses lan_display_clients_updated frames and rejects invalid counts", () => {
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_display_clients_updated",
      connected_clients: 3,
    })),
    {
      type: "lan_display_clients_updated",
      connected_clients: 3,
    },
  );

  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_display_clients_updated",
      connected_clients: -1,
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_display_clients_updated",
      connected_clients: "2",
    })),
    null,
  );
});

test("normalizeRubySettings includes lan_display surface enabled by default and preserves explicit false", () => {
  assert.equal(DEFAULT_RUBY_SETTINGS.surfaces.lan_display, true);
  assert.equal(normalizeRubySettings(undefined).surfaces.lan_display, true);
  assert.equal(
    normalizeRubySettings({
      surfaces: {
        ...DEFAULT_RUBY_SETTINGS.surfaces,
        lan_display: false,
      },
    }).surfaces.lan_display,
    false,
  );
});

test("readCollapsedConnectionCards accepts lan_display card identifier", () => {
  const previousWindow = (globalThis as { window?: unknown }).window;
  const store = new Map<string, string>();
  (globalThis as { window?: unknown }).window = {
    localStorage: {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => {
        store.set(key, value);
      },
    },
  };
  try {
    store.set(CONNECTIONS_COLLAPSED_STORAGE_KEY, JSON.stringify(["lan_display", "invalid_id"]));
    assert.deepEqual([...readCollapsedConnectionCards()], ["lan_display"]);
  } finally {
    (globalThis as { window?: unknown }).window = previousWindow;
  }
});

test("LAN display prefs parsing clamps compact font size and falls back safely", () => {
  const parsed = parsePrefsJson(
    JSON.stringify({
      locale: "ja-JP",
      theme: "oled",
      scale: "xl",
      displayMode: "original_first",
      compactFontSize: 120,
      compactScrollMode: "scroll",
    }),
    "en-US",
  );
  assert.equal(parsed.locale, "ja-JP");
  assert.equal(parsed.theme, "oled");
  assert.equal(parsed.scale, "xl");
  assert.equal(parsed.displayMode, "original_first");
  assert.equal(parsed.compactFontSize, 64);
  assert.equal(parsed.compactScrollMode, "scroll");

  const fallback = parsePrefsJson("{invalid-json", "zh-TW");
  assert.equal(fallback.locale, "zh-Hant");
  assert.equal(fallback.theme, "dark");
});

test("LAN display helpers handle grouped translations, stale chatbox translations, and compact fit", () => {
  const prefs = defaultPrefs("en-US");
  const groupedSub = {
    id: 10,
    source: "speaker",
    text: "part 1",
    translations: [
      {
        target_language: "en",
        text: "Combined translation",
        source_group: { subtitle_ids: [10, 11] },
      },
    ],
  };
  assert.deepEqual(
    collectSubtitleTranslations(groupedSub, false, DEFAULT_HOST_CONFIG, prefs, new Map()),
    [],
  );
  const tailSub = { ...groupedSub, id: 11 };
  assert.equal(
    collectSubtitleTranslations(tailSub, false, DEFAULT_HOST_CONFIG, prefs, new Map()).length,
    1,
  );

  const staleDraft = {
    ...INITIAL_CHAT_DRAFT,
    original: "edited message",
    translation: "old translation",
    sendMode: "bilingual" as const,
    translationBasis: { original: "initial message", targetLanguage: "en" },
  };
  assert.equal(isChatTranslationStale(null, staleDraft), true);
  const sendState = computeComposerSendState(
    { osc_enabled: true },
    null,
    staleDraft,
  );
  assert.equal(sendState.translationPending, true);
  assert.equal(sendState.canSend, true);

  assert.equal(fitRecentCompactGroups([40, 50, 60], 130, 14), 2);
  assert.equal(fitRecentCompactGroups([200], 100, 14), 1);
});

test("LAN display language catalog lookup, localized labels, and multilingual search handle lowercase PLaMo codes", () => {
  assert.equal(translationLanguage("zh-hans")?.code, "zh-Hans");
  assert.equal(translationLanguage("ZH-HANT")?.code, "zh-Hant");
  assert.equal(translationLanguage("pt-br")?.code, "pt-BR");

  assert.equal(langLabel("zh-hans", "zh-CN"), langLabel("zh-Hans", "zh-CN"));
  assert.notEqual(langLabel("zh-hans", "zh-CN"), "zh-hans");
  assert.notEqual(langLabel("zh-hant", "en-US"), "zh-hant");
  assert.notEqual(langLabel("ja", "zh-CN"), "ja");
  assert.notEqual(langLabel("sw", "zh-CN"), "sw");
  assert.equal(langLabel("  ", "en-US"), "");

  const zhHansSearch = langSearchText("zh-hans", "en-US");
  assert.ok(zhHansSearch.includes("简体中文"));
  assert.ok(zhHansSearch.includes("Chinese (Simplified)"));
  assert.ok(zhHansSearch.includes("zh-Hans"));

  const swSearch = langSearchText("sw", "zh-CN");
  assert.ok(swSearch.includes("Swahili"));
  assert.ok(swSearch.includes("sw"));
});

test("LAN display language selectors, landscape dropdowns, and UI language switcher follow expected invariants", () => {
  const translationPanel = fs.readFileSync(
    path.join(LAN_DISPLAY_SRC, "components/TranslationPanel.tsx"),
    "utf8",
  );
  const chatboxComposer = fs.readFileSync(
    path.join(LAN_DISPLAY_SRC, "components/ChatboxComposer.tsx"),
    "utf8",
  );
  const viewSettings = fs.readFileSync(
    path.join(LAN_DISPLAY_SRC, "components/ViewSettingsPanel.tsx"),
    "utf8",
  );
  const lanI18n = fs.readFileSync(path.join(LAN_DISPLAY_SRC, "i18n.ts"), "utf8");

  assert.doesNotMatch(translationPanel, /description:\s*code/);
  assert.doesNotMatch(chatboxComposer, /description:\s*(?:code|prefTarget)/);
  assert.ok(chatboxComposer.includes("floating={!landscapeMode}"));
  assert.ok(viewSettings.includes('"简体中文"'));
  assert.ok(viewSettings.includes('"繁體中文"'));
  assert.ok(viewSettings.includes('"日本語"'));
  assert.ok(viewSettings.includes('"English"'));
  assert.equal(lanI18n.includes("LANG_NAMES"), false);
});

test("LAN display Vite entry, styles, locales, and built bundle uphold CSP, viewport, and 4-locale parity", () => {
  const html = fs.readFileSync(path.join(DESKTOP_DIR, "lan-display.html"), "utf8");
  const css = fs.readFileSync(path.join(LAN_DISPLAY_SRC, "lan-display.css"), "utf8");

  assert.equal(html.includes("user-scalable=no"), false);
  assert.equal(html.includes("maximum-scale=1"), false);
  assert.ok(css.includes(".composer-dock"));
  assert.ok(css.includes(".composer-pill-bar"));
  assert.ok(css.includes(".composer-details-popover"));
  assert.ok(css.includes(".is-landscape-mode"));
  assert.ok(css.includes(".compact-subtitle-stack"));
  assert.ok(css.includes(".compact-font-stepper"));
  assert.ok(css.includes("overflow-anchor: none;"));

  // Verify all 4 shared desktop locales define identical lanDisplay key sets
  const locales = ["en-US", "ja-JP", "zh-CN", "zh-Hant"];
  const keySets = locales.map((locale) => {
    const raw = JSON.parse(
      fs.readFileSync(path.join(LOCALES_DIR, `${locale}.json`), "utf8"),
    ) as { translation: { lanDisplay?: Record<string, string> } };
    assert.ok(raw.translation.lanDisplay, `lanDisplay namespace must exist in ${locale}.json`);
    return Object.keys(raw.translation.lanDisplay).sort();
  });
  assert.ok(keySets[0]!.length >= 100);
  for (let i = 1; i < locales.length; i += 1) {
    assert.deepEqual(keySets[i], keySets[0], `lanDisplay key mismatch for ${locales[i]}`);
  }

  // If built output exists, verify strict CSP and zero @tauri-apps runtime leakage
  if (fs.existsSync(path.join(LAN_DISPLAY_DIST, "index.html"))) {
    const builtHtml = fs.readFileSync(path.join(LAN_DISPLAY_DIST, "index.html"), "utf8");
    const builtJs = fs.readFileSync(path.join(LAN_DISPLAY_DIST, "assets/app.js"), "utf8");
    assert.equal(builtHtml.includes("<style"), false, "built index.html must not contain inline <style>");
    assert.equal(
      /<script(?![^>]*\bsrc=)/i.test(builtHtml),
      false,
      "built index.html must not contain inline <script>",
    );
    assert.equal(
      builtJs.includes("@tauri-apps/"),
      false,
      "built LAN display JS must not reference @tauri-apps/",
    );
  }
});
