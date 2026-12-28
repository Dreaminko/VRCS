import assert from "node:assert/strict";
import test from "node:test";

import {
  CONNECTIONS_COLLAPSED_STORAGE_KEY,
  readCollapsedConnectionCards,
} from "../src/settings/connections-collapse.ts";
import { DEFAULT_RUBY_SETTINGS, normalizeRubySettings } from "../src/shared/protocol/ruby.ts";
import { parseSubtitleStreamMessage } from "../src/subtitles/subtitle-stream.ts";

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
