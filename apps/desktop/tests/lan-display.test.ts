import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createInstance } from "i18next";

import {
  CONNECTIONS_COLLAPSED_STORAGE_KEY,
  readCollapsedConnectionCards,
} from "../src/settings/connections-collapse.ts";
import { DEFAULT_RUBY_SETTINGS, normalizeRubySettings } from "../src/shared/protocol/ruby.ts";
import { parseSubtitleStreamMessage } from "../src/subtitles/subtitle-stream.ts";
import { translationLanguage } from "../src/shared/lib/language-catalog.ts";
import { apiRequestJson, resolveLanApiError } from "../src/lan-display/api.ts";
import {
  buildInitialTransDraft,
  collectSubtitleTranslations,
  computeComposerSendState,
  isChatTranslationStale,
  isTransDraftDirty,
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

test("apiRequestJson classifies ok, empty ok, parse, plain-text HTTP 500/502/503/429, structured JSON errors, and network failures", async () => {
  const originalFetch = globalThis.fetch;
  let capturedInit: RequestInit | undefined;

  try {
    // 1. JSON ok + companion headers/credentials preservation
    globalThis.fetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
      capturedInit = init;
      return new Response(JSON.stringify({ ok: true, count: 2 }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }) as typeof fetch;

    const okRes = await apiRequestJson<{ ok: boolean; count: number }>("/api/v1/test", {
      method: "POST",
      body: "{}",
    });
    assert.equal(okRes.kind, "ok");
    if (okRes.kind === "ok") {
      assert.equal(okRes.status, 200);
      assert.deepEqual(okRes.data, { ok: true, count: 2 });
    }
    assert.equal(capturedInit?.credentials, "same-origin");
    assert.equal((capturedInit?.headers as Record<string, string>)["X-VRCS-Companion"], "1");

    // 2. Empty 204 ok
    globalThis.fetch = (async () => new Response(null, { status: 204 })) as typeof fetch;
    const emptyRes = await apiRequestJson("/api/v1/chatbox/clear-unitext", {
      method: "POST",
      body: "{}",
    });
    assert.equal(emptyRes.kind, "ok");
    if (emptyRes.kind === "ok") {
      assert.equal(emptyRes.status, 204);
      assert.deepEqual(emptyRes.data, {});
    }

    // 3. Plain-text HTTP 500 / 502 / 503 / 429 must be classified as "http", never "network"
    for (const status of [500, 502, 503, 429]) {
      globalThis.fetch = (async () =>
        new Response("Bad Gateway plain text", {
          status,
          headers: { "content-type": "text/plain" },
        })) as typeof fetch;
      const errRes = await apiRequestJson("/api/v1/chatbox/send", { method: "POST", body: "{}" });
      assert.equal(errRes.kind, "http", `status ${status} should classify as http`);
      if (errRes.kind === "http") {
        assert.equal(errRes.status, status);
        assert.equal(errRes.code, null);
        assert.equal(errRes.detail, null);
        assert.equal(errRes.rawBody, "Bad Gateway plain text");
      }
    }

    // 4. Structured JSON HTTP error with code and detail
    globalThis.fetch = (async () =>
      new Response(
        JSON.stringify({ code: "settings.stale", detail: "Settings updated on desktop" }),
        { status: 409, headers: { "content-type": "application/json" } },
      )) as typeof fetch;
    const conflictRes = await apiRequestJson("/api/v1/translation-settings", {
      method: "PATCH",
      body: "{}",
    });
    assert.equal(conflictRes.kind, "http");
    if (conflictRes.kind === "http") {
      assert.equal(conflictRes.status, 409);
      assert.equal(conflictRes.code, "settings.stale");
      assert.equal(conflictRes.detail, "Settings updated on desktop");
    }

    // 5. Malformed JSON on HTTP 200 classifies as "parse"
    globalThis.fetch = (async () =>
      new Response("{not-valid-json", { status: 200 })) as typeof fetch;
    const parseRes = await apiRequestJson("/api/v1/subtitles");
    assert.equal(parseRes.kind, "parse");
    if (parseRes.kind === "parse") {
      assert.equal(parseRes.status, 200);
    }

    // 6. Rejected fetch classifies as "network"
    globalThis.fetch = (async () => {
      throw new TypeError("Failed to fetch");
    }) as typeof fetch;
    const netRes = await apiRequestJson("/api/v1/subtitles");
    assert.equal(netRes.kind, "network");
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("resolveLanApiError localizes structured codes, plain-text HTTP errors, and network failures across all 4 locales", async () => {
  const locales = ["en-US", "ja-JP", "zh-CN", "zh-Hant"] as const;
  const requiredNewKeys = [
    "sendFailed",
    "saveSettingsFailed",
    "switchSessionFailed",
    "settingsStaleReloaded",
    "loadOlderFailed",
    "clearUnitextFailed",
    "wakeLockFailed",
    "unsavedChanges",
    "unsavedConfirmClose",
    "unsavedConfirmSwitch",
    "discardChangesBtn",
    "keepEditingBtn",
  ] as const;

  const resources = Object.fromEntries(
    locales.map((locale) => {
      const doc = JSON.parse(
        fs.readFileSync(path.join(LOCALES_DIR, `${locale}.json`), "utf8"),
      ) as { translation: { lanDisplay: Record<string, string> } };
      for (const key of requiredNewKeys) {
        assert.ok(
          typeof doc.translation.lanDisplay[key] === "string" &&
            doc.translation.lanDisplay[key]!.trim().length > 0,
          `${locale}: lanDisplay.${key} must be a non-empty string`,
        );
      }
      return [locale, { translation: doc.translation }];
    }),
  );

  const i18n = createInstance();
  await i18n.init({
    resources,
    lng: "en-US",
    fallbackLng: "en-US",
    interpolation: { escapeValue: false },
  });

  for (const locale of locales) {
    await i18n.changeLanguage(locale);
    const t = i18n.t.bind(i18n);

    // Plain-text HTTP 500 maps to localized fallback, NOT disconnected
    const http500 = resolveLanApiError(
      { kind: "http", status: 500, code: null, detail: null, rawBody: "Internal Server Error" },
      t,
      "lanDisplay.sendFailed",
    );
    assert.equal(http500, t("lanDisplay.sendFailed"));
    assert.notEqual(http500, t("lanDisplay.disconnected"));

    // Structured settings.stale maps to localized settingsStaleReloaded even if English detail is present
    const stale = resolveLanApiError(
      {
        kind: "http",
        status: 409,
        code: "settings.stale",
        detail: "Settings updated on desktop",
        rawBody: "",
      },
      t,
      "lanDisplay.saveSettingsFailed",
    );
    assert.equal(stale, t("lanDisplay.settingsStaleReloaded"));

    // Explicit detail on unmapped HTTP error is preserved
    const detailErr = resolveLanApiError(
      { kind: "http", status: 400, code: "validation.bad_input", detail: "Custom detail", rawBody: "" },
      t,
      "lanDisplay.saveSettingsFailed",
    );
    assert.equal(detailErr, "Custom detail");

    // Network error maps to disconnected
    const netErr = resolveLanApiError(
      { kind: "network", error: new TypeError("offline") },
      t,
      "lanDisplay.sendFailed",
    );
    assert.equal(netErr, t("lanDisplay.disconnected"));

    // Parse error maps to localized fallback, NOT disconnected
    const parseErr = resolveLanApiError(
      { kind: "parse", status: 200, rawBody: "<html>", error: new SyntaxError("bad json") },
      t,
      "lanDisplay.loadOlderFailed",
    );
    assert.equal(parseErr, t("lanDisplay.loadOlderFailed"));
  }

  // Ensure no hardcoded English error fallbacks remain in LanDisplayApp.tsx
  const appSource = fs.readFileSync(path.join(LAN_DISPLAY_SRC, "LanDisplayApp.tsx"), "utf8");
  for (const forbidden of [
    '"Send failed"',
    '"Failed"',
    '"Settings updated on desktop; reloaded"',
    '"Failed to save settings"',
  ]) {
    assert.equal(
      appSource.includes(forbidden),
      false,
      `LanDisplayApp.tsx must not contain hardcoded English fallback ${forbidden}`,
    );
  }
});

test("isTransDraftDirty detects changes across mode, targets, OSC switches, and preset name", () => {
  const snapshot = {
    translation_mode: "automatic" as const,
    speaker_targets: [
      { target_language: "ja", use_default_model: true, backend: "api", profile_id: null, model: "" },
    ],
    microphone_targets: [
      { target_language: "en", use_default_model: true, backend: "api", profile_id: null, model: "" },
    ],
    osc: { enabled: true, preserve_original_text: false },
    unitext: { feature_enabled: true, enabled: false },
  };
  const baseline = buildInitialTransDraft(snapshot);
  const copy = buildInitialTransDraft(snapshot);

  assert.equal(isTransDraftDirty(copy, baseline), false);
  assert.equal(isTransDraftDirty({ ...copy, translation_mode: "manual" }, baseline), true);
  assert.equal(isTransDraftDirty({ ...copy, osc_enabled: false }, baseline), true);
  assert.equal(isTransDraftDirty({ ...copy, osc_preserve_original: true }, baseline), true);
  assert.equal(isTransDraftDirty({ ...copy, unitext_enabled: true }, baseline), true);
  assert.equal(isTransDraftDirty({ ...copy, new_preset_name: "VR Room" }, baseline), true);
  assert.equal(
    isTransDraftDirty(
      {
        ...copy,
        speaker_targets: [{ ...copy.speaker_targets[0]!, target_language: "ko" }],
      },
      baseline,
    ),
    true,
  );
  assert.equal(
    isTransDraftDirty(
      {
        ...copy,
        microphone_targets: [
          ...copy.microphone_targets,
          { target_language: "zh-Hans", use_default_model: true, backend: "api" },
        ],
      },
      baseline,
    ),
    true,
  );
});
