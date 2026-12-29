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

const WEB_DIR = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../core/src/lan_display/web",
);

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

test("embedded LAN secondary display web assets provide inline Chatbox composer, accessible viewport, and 4-locale parity", () => {
  const html = fs.readFileSync(path.join(WEB_DIR, "index.html"), "utf8");
  const css = fs.readFileSync(path.join(WEB_DIR, "app.css"), "utf8");
  const js = fs.readFileSync(path.join(WEB_DIR, "app.js"), "utf8");

  assert.equal(html.includes("user-scalable=no"), false);
  assert.equal(html.includes("maximum-scale=1"), false);

  // Persistent inline Chatbox composer (no drawer trigger gate)
  assert.equal(js.includes("chatbox-dock-trigger"), false);
  assert.ok(js.includes('id="composer-input"'));
  assert.ok(js.includes('id="composer-details"'));
  assert.ok(js.includes("FOLLOW_TRANSLATION_VALUE"));
  assert.ok(js.includes("isChatTranslationStale"));
  assert.ok(css.includes(".composer-dock"));
  assert.ok(css.includes(".composer-pill-bar"));
  assert.ok(css.includes(".composer-details-popover"));

  // Custom floating dropdowns replace all native <select> menus
  assert.equal(js.includes("<select"), false);
  assert.ok(js.includes("renderCustomDropdown"));
  assert.ok(css.includes(".dropdown-menu"));

  // Landscape Fullscreen Compact Subtitles mode (Desktop CompactView parity)
  assert.ok(js.includes("setLandscapeMode"));
  assert.ok(js.includes("fitRecentCompactGroups"));
  assert.ok(css.includes(".is-landscape-mode"));
  assert.ok(css.includes(".compact-subtitle-stack"));
  assert.ok(css.includes(".compact-font-stepper"));

  // Keyed incremental DOM & grouped translation deduplication & language-gated Ruby
  assert.ok(js.includes("renderedBubbles"));
  assert.ok(js.includes("source_group"));
  assert.ok(js.includes("classifyExplicitRubyLanguage"));
  assert.ok(js.includes("stitchPrefixRubyAnnotation"));
  assert.ok(js.includes("/api/v1/subtitles?before_id="));
  assert.ok(js.includes('addEventListener("paste"'));

  // Scroll-follow guards avoid smooth-scroll self-unpinning and browser scroll anchoring
  assert.ok(js.includes("attachScrollFollowGuards"));
  assert.ok(js.includes("autoScrollStageToBottom"));
  assert.equal(js.includes('behavior: instant ? "auto" : "smooth"'), false);
  assert.ok(css.includes("overflow-anchor: none;"));

  // Verify 4 locales in app.js define identical translation key sets
  const i18nMatch = js.match(/const I18N = (\{[\s\S]*?\n  \});/);
  assert.ok(i18nMatch, "I18N object must exist in app.js");
  const i18nObj = Function(`"use strict"; return (${i18nMatch[1]});`)() as Record<string, Record<string, string>>;
  const locales = Object.keys(i18nObj).sort();
  assert.deepEqual(locales, ["en-US", "ja-JP", "zh-CN", "zh-Hant"]);
  const baseKeys = Object.keys(i18nObj["zh-CN"]!).sort();
  for (const locale of locales) {
    assert.deepEqual(Object.keys(i18nObj[locale]!).sort(), baseKeys, `locale key mismatch for ${locale}`);
  }
});
