import assert from "node:assert/strict";
import test from "node:test";

import {
  clearRecentSearchItems,
  loadRecentSearchItems,
  recordRecentSearchItem,
  restoreRecentSearchItems,
  type RecentSearchItem,
} from "../src/search/recent-items.ts";

function installMemoryLocalStorage() {
  const store = new Map<string, string>();
  const localStorage = {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => {
      store.set(key, value);
    },
    removeItem: (key: string) => {
      store.delete(key);
    },
    clear: () => {
      store.clear();
    },
  };
  const previousWindow = (globalThis as { window?: unknown }).window;
  (globalThis as { window?: unknown }).window = { localStorage };
  return {
    store,
    restore: () => {
      if (previousWindow === undefined) {
        delete (globalThis as { window?: unknown }).window;
      } else {
        (globalThis as { window?: unknown }).window = previousWindow;
      }
    },
  };
}

function convItem(id: string): RecentSearchItem {
  return {
    key: `conv:${id}`,
    kind: "conversation",
    conversationId: id,
    title: `Conversation ${id}`,
  };
}

test("restoreRecentSearchItems writes cleared items back to localStorage and deduplicates newly added items", () => {
  const env = installMemoryLocalStorage();
  try {
    let items: RecentSearchItem[] = [];
    items = recordRecentSearchItem(items, convItem("1"));
    items = recordRecentSearchItem(items, convItem("2"));
    items = recordRecentSearchItem(items, convItem("3"));
    assert.deepEqual(items.map((item) => item.key), ["conv:3", "conv:2", "conv:1"]);

    const snapshot = items.slice();
    const cleared = clearRecentSearchItems();
    assert.deepEqual(cleared, []);
    assert.deepEqual(loadRecentSearchItems(), []);

    // User opens a new item (conv:4) and re-opens an old item (conv:2) before clicking Undo.
    let current = recordRecentSearchItem(cleared, convItem("2"));
    current = recordRecentSearchItem(current, convItem("4"));

    const restored = restoreRecentSearchItems(current, snapshot);
    assert.deepEqual(
      restored.map((item) => item.key),
      ["conv:4", "conv:2", "conv:3", "conv:1"],
    );
    assert.deepEqual(
      loadRecentSearchItems().map((item) => item.key),
      ["conv:4", "conv:2", "conv:3", "conv:1"],
    );
  } finally {
    env.restore();
  }
});

test("restoreRecentSearchItems caps merged items at six entries", () => {
  const env = installMemoryLocalStorage();
  try {
    const current = [convItem("new1"), convItem("new2")];
    const snapshot = [
      convItem("old1"),
      convItem("old2"),
      convItem("old3"),
      convItem("old4"),
      convItem("old5"),
    ];
    const restored = restoreRecentSearchItems(current, snapshot);
    assert.equal(restored.length, 6);
    assert.deepEqual(
      restored.map((item) => item.key),
      ["conv:new1", "conv:new2", "conv:old1", "conv:old2", "conv:old3", "conv:old4"],
    );
    assert.equal(loadRecentSearchItems().length, 6);
  } finally {
    env.restore();
  }
});
