import assert from "node:assert/strict";
import test from "node:test";

import {
  activeConversationId,
  applyConversationDeleted,
  applyConversationUpdated,
  catalogAfterRequest,
  conversationSwitchDirection,
  conversationViewKey,
  getCachedConversationPage,
  MAX_CACHED_CONVERSATION_ITEMS,
  MAX_CACHED_CONVERSATIONS,
  normalizeConversationTitle,
  reconcileCatalogAfterRequest,
  reconcileConversationCatalog,
  replaceCachedConversationItems,
  selectedConversationIdForCatalog,
  setCachedConversationPage,
  updateCachedConversationPage,
} from "../src/conversations/conversation-state.ts";
import type { ConversationCatalog } from "../src/conversations/conversations.ts";
import type { Subtitle } from "../src/subtitles/types.ts";

test("normalizes whitespace and limits custom titles to forty characters", () => {
  assert.equal(normalizeConversationTitle("  VRChat   study  "), "VRChat study");
  assert.equal(normalizeConversationTitle(`  ${"对".repeat(44)}  `).length, 40);
});

function catalog(activeId: string, ids: string[]): ConversationCatalog {
  return {
    conversations: ids.map((id) => ({
      id,
      started_at: `2026-08-16T00:00:0${ids.indexOf(id)}Z`,
      ended_at: id === activeId ? null : "2026-08-16T00:01:00Z",
      automatic_title: id,
      custom_title: null,
      icon: null,
      subtitle_count: 1,
      updated_at: "2026-08-16T00:01:00Z",
      active: id === activeId,
    })),
  };
}

test("catalog selection preserves an existing conversation", () => {
  const next = catalog("current", ["current", "history"]);
  assert.equal(activeConversationId(next), "current");
  assert.equal(selectedConversationIdForCatalog(next, "history"), "history");
});

test("catalog selection falls back to active when the selection disappears", () => {
  const next = catalog("replacement", ["replacement", "history"]);
  assert.equal(selectedConversationIdForCatalog(next, "deleted"), "replacement");
  assert.equal(selectedConversationIdForCatalog({ conversations: [] }, "deleted"), null);
});

test("a catalog event received during an HTTP request remains authoritative", () => {
  const response = catalog("http", ["http"]);
  const eventCatalog = catalog("websocket", ["websocket"]);
  assert.equal(catalogAfterRequest(response, 4, {
    sequence: 5,
    catalog: eventCatalog,
  }), eventCatalog);
  assert.equal(catalogAfterRequest(response, 5, {
    sequence: 5,
    catalog: eventCatalog,
  }), response);
});

function subtitle(id: number, text = `msg-${id}`): Subtitle {
  return {
    id,
    text,
    language: "en",
    started_at: null,
    ended_at: null,
    created_at: "2026-08-16T00:00:00Z",
    translations: [],
  };
}

test("conversation view keys distinguish latest and focused subtitle views", () => {
  assert.equal(conversationViewKey(null), null);
  assert.equal(conversationViewKey("conv-1"), "conv-1:latest");
  assert.equal(conversationViewKey("conv-1", 42), "conv-1:at:42");
});

test("conversation switch direction follows sidebar list order", () => {
  const ordered = ["conv-1", "conv-2", "conv-3"];
  assert.equal(conversationSwitchDirection(ordered, "conv-1", "conv-2"), "down");
  assert.equal(conversationSwitchDirection(ordered, "conv-3", "conv-1"), "up");
  assert.equal(conversationSwitchDirection(ordered, "conv-2", "conv-2"), "neutral");
  assert.equal(conversationSwitchDirection(ordered, null, "conv-2"), "neutral");
  assert.equal(conversationSwitchDirection(ordered, "conv-1", "missing"), "neutral");
});

test("LRU conversation page cache evicts oldest untouched entry and updates in place", () => {
  const cache = new Map();
  for (let i = 1; i <= MAX_CACHED_CONVERSATIONS; i += 1) {
    setCachedConversationPage(cache, `conv-${i}`, {
      items: [subtitle(i)],
      hasOlder: false,
      nextBeforeId: null,
    });
  }
  // Touch conv-1 so conv-2 becomes the oldest entry.
  assert.equal(getCachedConversationPage(cache, "conv-1")?.items[0]?.id, 1);

  setCachedConversationPage(cache, "conv-extra", {
    items: [subtitle(99)],
    hasOlder: true,
    nextBeforeId: 50,
  });

  assert.equal(cache.size, MAX_CACHED_CONVERSATIONS);
  assert.equal(getCachedConversationPage(cache, "conv-2"), undefined);
  assert.equal(getCachedConversationPage(cache, "conv-1")?.items[0]?.id, 1);

  updateCachedConversationPage(cache, "conv-extra", (items) => [subtitle(100), ...items]);
  assert.deepEqual(
    getCachedConversationPage(cache, "conv-extra")?.items.map((item) => item.id),
    [100, 99],
  );
});

test("reconcileConversationCatalog and delta helpers preserve unchanged CoreConversation references", () => {
  const initial = catalog("conv-1", ["conv-1", "conv-2", "conv-3"]);

  // Full snapshot with identical contents returns exact same catalog reference.
  const cloned = catalog("conv-1", ["conv-1", "conv-2", "conv-3"]);
  assert.equal(reconcileConversationCatalog(initial, cloned), initial);

  // Delta update modifies only the changed row and keeps all other row references identical.
  const updatedRow = { ...initial.conversations[0], subtitle_count: 9, updated_at: "2026-08-16T00:05:00Z" };
  const afterUpdate = applyConversationUpdated(initial, updatedRow);
  assert.ok(afterUpdate !== null);
  assert.notEqual(afterUpdate, initial);
  assert.equal(afterUpdate.conversations[0], updatedRow);
  assert.equal(afterUpdate.conversations[1], initial.conversations[1]);
  assert.equal(afterUpdate.conversations[2], initial.conversations[2]);

  // Identical delta update is a no-op returning the same catalog reference.
  assert.equal(applyConversationUpdated(afterUpdate, { ...updatedRow }), afterUpdate);

  // Delta before initial snapshot returns null instead of creating a partial catalog.
  assert.equal(applyConversationUpdated(null, updatedRow), null);

  // Deletion removes only the deleted row and preserves remaining references.
  const afterDelete = applyConversationDeleted(afterUpdate, "conv-2");
  assert.ok(afterDelete !== null);
  assert.deepEqual(afterDelete.conversations.map((c) => c.id), ["conv-1", "conv-3"]);
  assert.equal(afterDelete.conversations[0], afterUpdate.conversations[0]);
  assert.equal(afterDelete.conversations[1], afterUpdate.conversations[2]);
  assert.equal(applyConversationDeleted(afterDelete, "missing"), afterDelete);
});

test("reconcileCatalogAfterRequest replays newer deltas so stale HTTP responses never overwrite them", () => {
  const httpResponse = catalog("conv-1", ["conv-1", "conv-2", "conv-3"]);
  const newerDelta = {
    ...httpResponse.conversations[0],
    subtitle_count: 12,
    updated_at: "2026-08-16T00:10:00Z",
  };
  const resolved = reconcileCatalogAfterRequest(httpResponse, 4, [
    {
      type: "conversation_updated",
      sequence: 4,
      conversation: { ...httpResponse.conversations[0], subtitle_count: 1 },
    },
    {
      type: "conversation_updated",
      sequence: 5,
      conversation: newerDelta,
    },
    {
      type: "conversation_deleted",
      sequence: 6,
      id: "conv-3",
    },
  ]);

  assert.deepEqual(resolved.conversations.map((c) => c.id), ["conv-1", "conv-2"]);
  assert.equal(resolved.conversations[0]?.subtitle_count, 12);

  // A newer full snapshot supersedes the HTTP response, and subsequent deltas apply on top of it.
  const newerSnapshot = catalog("conv-9", ["conv-9", "conv-1"]);
  const afterSnapshotAndDelta = reconcileCatalogAfterRequest(httpResponse, 4, [
    { type: "conversation_catalog", sequence: 5, catalog: newerSnapshot },
    {
      type: "conversation_updated",
      sequence: 6,
      conversation: { ...newerSnapshot.conversations[0], subtitle_count: 3 },
    },
  ]);
  assert.deepEqual(afterSnapshotAndDelta.conversations.map((c) => c.id), ["conv-9", "conv-1"]);
  assert.equal(afterSnapshotAndDelta.conversations[0]?.subtitle_count, 3);
});

test("cached conversation pages slice items to MAX_CACHED_CONVERSATION_ITEMS and preserve older pagination cursor", () => {
  assert.equal(MAX_CACHED_CONVERSATIONS, 4);
  assert.equal(MAX_CACHED_CONVERSATION_ITEMS, 100);

  const cache = new Map();
  // Newest-first list of 150 subtitles: ids 150 down to 1
  const items = Array.from({ length: 150 }, (_, idx) => subtitle(150 - idx));
  setCachedConversationPage(cache, "conv-large", {
    items,
    hasOlder: false,
    nextBeforeId: null,
  });

  const cached = getCachedConversationPage(cache, "conv-large");
  assert.ok(cached);
  assert.equal(cached.items.length, MAX_CACHED_CONVERSATION_ITEMS);
  assert.equal(cached.items[0]?.id, 150);
  assert.equal(cached.items.at(-1)?.id, 51);
  assert.equal(cached.hasOlder, true);
  assert.equal(cached.nextBeforeId, 51);

  // Replacing items with an oversized active pool also trims cached copy cleanly
  replaceCachedConversationItems(
    cache,
    "conv-large",
    Array.from({ length: 120 }, (_, idx) => subtitle(200 - idx)),
  );
  const replaced = getCachedConversationPage(cache, "conv-large");
  assert.equal(replaced?.items.length, MAX_CACHED_CONVERSATION_ITEMS);
  assert.equal(replaced?.items[0]?.id, 200);
  assert.equal(replaced?.nextBeforeId, 101);
});
