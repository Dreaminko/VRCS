import assert from "node:assert/strict";
import test from "node:test";

import {
  areBooleanMapsEqual,
  buildCommittedEnabledMap,
  partitionFeatureItems,
} from "../src/settings/feature-order.ts";
import {
  CONNECTIONS_COLLAPSED_STORAGE_KEY,
  readCollapsedConnectionCards,
  saveCollapsedConnectionCards,
} from "../src/settings/connections-collapse.ts";

test("partitionFeatureItems places enabled features first while preserving canonical order", () => {
  const result = partitionFeatureItems([
    { id: "osc", enabled: false },
    { id: "osc_inbound", enabled: false },
    { id: "unitext", enabled: true },
    { id: "anki", enabled: false },
    { id: "vrcx", enabled: true },
    { id: "external_api", enabled: false },
    { id: "mcp", enabled: false },
    { id: "lan_server", enabled: true },
  ]);

  assert.deepEqual(result.orderedIds, [
    "unitext",
    "vrcx",
    "lan_server",
    "osc",
    "osc_inbound",
    "anki",
    "external_api",
    "mcp",
  ]);
  assert.equal(result.enabledCount, 3);
  assert.equal(result.disabledCount, 5);
});

test("partitionFeatureItems preserves canonical order when all items are enabled, all are disabled, or empty", () => {
  const allEnabled = partitionFeatureItems([
    { id: "osc", enabled: true },
    { id: "vrcx", enabled: true },
  ]);
  assert.deepEqual(allEnabled.orderedIds, ["osc", "vrcx"]);
  assert.equal(allEnabled.enabledCount, 2);
  assert.equal(allEnabled.disabledCount, 0);

  const allDisabled = partitionFeatureItems([
    { id: "osc", enabled: false },
    { id: "vrcx", enabled: false },
  ]);
  assert.deepEqual(allDisabled.orderedIds, ["osc", "vrcx"]);
  assert.equal(allDisabled.enabledCount, 0);
  assert.equal(allDisabled.disabledCount, 2);

  const empty = partitionFeatureItems([]);
  assert.deepEqual(empty.orderedIds, []);
  assert.equal(empty.enabledCount, 0);
  assert.equal(empty.disabledCount, 0);
});

test("partitionFeatureItems respects committed grace-period state and falls back for new items", () => {
  const committed = new Map<string, boolean>([
    ["osc", true],
    ["vrcx", false],
  ]);
  const result = partitionFeatureItems(
    [
      { id: "osc", enabled: false }, // still held in enabled zone during grace period
      { id: "vrcx", enabled: false },
      { id: "lan_server", enabled: true }, // newly added item falls back to live enabled
    ],
    committed,
  );

  assert.deepEqual(result.orderedIds, ["osc", "lan_server", "vrcx"]);
  assert.equal(result.enabledCount, 2);
  assert.equal(result.disabledCount, 1);
});

test("buildCommittedEnabledMap and areBooleanMapsEqual compare placement snapshots accurately", () => {
  const mapA = buildCommittedEnabledMap([
    { id: "osc", enabled: true },
    { id: "vrcx", enabled: false },
  ]);
  const mapB = new Map([
    ["osc", true],
    ["vrcx", false],
  ]);
  const mapC = new Map([
    ["osc", false],
    ["vrcx", false],
  ]);

  assert.equal(areBooleanMapsEqual(mapA, mapB), true);
  assert.equal(areBooleanMapsEqual(mapA, mapC), false);
});

test("connection collapse persistence saves valid IDs and filters invalid storage entries", () => {
  const storage = new Map<string, string>();
  const originalWindow = globalThis.window;
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      localStorage: {
        getItem: (key: string) => storage.get(key) ?? null,
        setItem: (key: string, value: string) => { storage.set(key, value); },
      },
    },
  });
  try {
    assert.deepEqual([...readCollapsedConnectionCards()], []);
    saveCollapsedConnectionCards(new Set(["osc", "vrcx"]));
    assert.deepEqual([...readCollapsedConnectionCards()], ["osc", "vrcx"]);

    storage.set(CONNECTIONS_COLLAPSED_STORAGE_KEY, JSON.stringify(["lan_server", "unknown_card", 42]));
    assert.deepEqual([...readCollapsedConnectionCards()], ["lan_server"]);

    storage.set(CONNECTIONS_COLLAPSED_STORAGE_KEY, "{invalid-json");
    assert.deepEqual([...readCollapsedConnectionCards()], []);
  } finally {
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: originalWindow,
    });
  }
});
