import assert from "node:assert/strict";
import test from "node:test";

import {
  conversationsFromCatalog,
  matchingConversationTitles,
  sortConversationsByUpdatedAt,
  type ConversationCatalog,
} from "../src/conversations/conversations.ts";

const TEST_LABELS = {
  untitled: "Untitled",
  newConversation: "New conversation",
};

function catalog(): ConversationCatalog {
  return {
    conversations: [
      {
        id: "conversation-1",
        started_at: "2026-08-16T00:00:00Z",
        ended_at: null,
        automatic_title: "Core automatic title",
        custom_title: null,
        icon: null,
        subtitle_count: 42,
        updated_at: "2026-08-16T00:00:01Z",
        active: true,
      },
      {
        id: "conversation-0",
        started_at: "2026-08-15T00:00:00Z",
        ended_at: "2026-08-15T01:00:00Z",
        automatic_title: null,
        custom_title: "Custom title",
        icon: "study",
        subtitle_count: 7,
        updated_at: "2026-08-15T01:00:00Z",
        active: false,
      },
    ],
  };
}

test("catalog summaries use only Core-owned metadata", () => {
  const conversations = conversationsFromCatalog(catalog(), TEST_LABELS);

  assert.equal(conversations[0]?.title, "Core automatic title");
  assert.equal(conversations[1]?.title, "Custom title");
  assert.equal("subtitles" in conversations[0], false);
});

test("empty catalog titles use localized active and historical labels", () => {
  const source = catalog();
  source.conversations[0].automatic_title = null;
  source.conversations[0].subtitle_count = 0;
  source.conversations[1].custom_title = null;
  const conversations = conversationsFromCatalog(source, {
    untitled: "Untitled",
    newConversation: "New conversation",
  });

  assert.equal(conversations[0]?.title, "New conversation");
  assert.equal(conversations[1]?.title, "Untitled");
});

test("sidebar counts come from catalog subtitle_count", () => {
  const conversations = conversationsFromCatalog(catalog(), TEST_LABELS);

  assert.equal(conversations[0]?.subtitleCount, 42);
  assert.equal(conversations[1]?.subtitleCount, 7);
});

test("summary titles survive failures and remain below custom titles", () => {
  const source = catalog();
  source.conversations[0].summary_title = "Interview practice";
  source.conversations[0].title_generation_status = "failed";
  source.conversations[0].title_generation_error_code = "conversations.title_timeout";
  source.conversations[0].icon = "star";
  source.conversations[1].summary_title = "Earlier summary";

  const summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].title, "Interview practice");
  assert.equal(summaries[0].titleStatus, "failed");
  assert.equal(summaries[0].titleError, "conversations.title_timeout");
  assert.equal(summaries[0].hasCustomTitle, false);
  assert.equal(summaries[0].customized, true);
  assert.equal(summaries[1].title, "Custom title");
  source.conversations[1].custom_title = null;
  assert.equal(conversationsFromCatalog(source, TEST_LABELS)[1].title, "Earlier summary");
});

test("old catalog entries default to idle and title searches preserve catalog order", () => {
  const source = catalog();
  const summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].titleStatus, "idle");
  assert.equal(summaries[0].summaryTitle, null);
  assert.equal(summaries[0].summaryIcon, null);
  assert.equal(summaries[0].titleError, null);
  assert.deepEqual(matchingConversationTitles(summaries, "  TITLE  ").map(item => item.id), ["conversation-1", "conversation-0"]);
  assert.deepEqual(matchingConversationTitles(summaries, " "), []);
  assert.deepEqual(matchingConversationTitles(summaries, "missing"), []);
  source.conversations[0].summary_title = "日语敬语练习";
  assert.equal(matchingConversationTitles(conversationsFromCatalog(source, TEST_LABELS), "敬语")[0]?.id, "conversation-1");
});

test("summary_icon provides a non-customized semantic icon below manual icon", () => {
  const source = catalog();
  source.conversations[0].summary_title = "VRChat gaming";
  source.conversations[0].summary_icon = "game";
  source.conversations[0].title_generation_status = "failed";
  source.conversations[0].icon = null;

  let summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].icon, "game");
  assert.equal(summaries[0].summaryIcon, "game");
  assert.equal(summaries[0].customized, false);

  // Manual icon (including explicit "message") overrides summary_icon and marks customized.
  source.conversations[0].icon = "message";
  summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].icon, "message");
  assert.equal(summaries[0].summaryIcon, "game");
  assert.equal(summaries[0].customized, true);

  // Clearing manual icon falls back to summary_icon.
  source.conversations[0].icon = null;
  summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].icon, "game");
  assert.equal(summaries[0].customized, false);

  // Invalid summary_icon falls back to "message" with summaryIcon = null.
  source.conversations[0].summary_icon = "unsupported";
  summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].icon, "message");
  assert.equal(summaries[0].summaryIcon, null);
  assert.equal(summaries[0].customized, false);
});

test("sortConversationsByUpdatedAt sorts strictly by updatedAt descending without grouping active items first", () => {
  const source: ConversationCatalog = {
    conversations: [
      {
        id: "active-older",
        started_at: "2026-08-16T00:00:00Z",
        ended_at: null,
        automatic_title: "Active",
        custom_title: null,
        icon: null,
        subtitle_count: 1,
        updated_at: "2026-08-16T00:10:00Z",
        active: true,
      },
      {
        id: "past-newest",
        started_at: "2026-08-15T00:00:00Z",
        ended_at: "2026-08-16T01:00:00Z",
        automatic_title: "Newest update",
        custom_title: null,
        icon: null,
        subtitle_count: 5,
        updated_at: "2026-08-16T01:00:00Z",
        active: false,
      },
      {
        id: "tie-earlier-start",
        started_at: "2026-08-14T09:00:00Z",
        ended_at: "2026-08-14T10:00:00Z",
        automatic_title: "Tie A",
        custom_title: null,
        icon: null,
        subtitle_count: 2,
        updated_at: "2026-08-15T12:00:00Z",
        active: false,
      },
      {
        id: "tie-later-start",
        started_at: "2026-08-15T08:00:00Z",
        ended_at: "2026-08-15T12:00:00Z",
        automatic_title: "Tie B",
        custom_title: null,
        icon: null,
        subtitle_count: 3,
        updated_at: "2026-08-15T12:00:00Z",
        active: false,
      },
      {
        id: "invalid-updated-fallback",
        started_at: "2026-08-16T00:30:00Z",
        ended_at: "2026-08-16T00:31:00Z",
        automatic_title: "Fallback",
        custom_title: null,
        icon: null,
        subtitle_count: 1,
        updated_at: "",
        active: false,
      },
    ],
  };

  const summaries = conversationsFromCatalog(source, TEST_LABELS);
  const originalOrder = summaries.map((item) => item.id);
  const sorted = sortConversationsByUpdatedAt(summaries);

  assert.deepEqual(
    sorted.map((item) => item.id),
    [
      "past-newest",
      "invalid-updated-fallback",
      "active-older",
      "tie-later-start",
      "tie-earlier-start",
    ],
  );
  assert.deepEqual(summaries.map((item) => item.id), originalOrder);
});

test("conversation summary text and status fields map with idle defaults", () => {
  const source = catalog();
  source.conversations[0].summary_text = "Discussed VRChat weekend plans with Alice.";
  source.conversations[0].summary_generation_status = "ready";
  source.conversations[0].summary_generation_error_code = null;

  const summaries = conversationsFromCatalog(source, TEST_LABELS);
  assert.equal(summaries[0].summaryText, "Discussed VRChat weekend plans with Alice.");
  assert.equal(summaries[0].summaryStatus, "ready");
  assert.equal(summaries[0].summaryError, null);
  assert.equal(summaries[1].summaryText, null);
  assert.equal(summaries[1].summaryStatus, "idle");
  assert.equal(summaries[1].summaryError, null);
});

test("conversationsFromCatalog structurally shares unchanged ConversationSummary references", () => {
  const initialCatalog = catalog();
  const initialSummaries = conversationsFromCatalog(initialCatalog, TEST_LABELS);

  // Re-mapping an identical catalog reuses the exact array and item references.
  const unchanged = conversationsFromCatalog(catalog(), TEST_LABELS, initialSummaries);
  assert.equal(unchanged, initialSummaries);

  // Updating only conversation-1 allocates a new summary for conversation-1 while reusing conversation-0.
  const nextCatalog = catalog();
  nextCatalog.conversations[0].subtitle_count = 43;
  nextCatalog.conversations[0].updated_at = "2026-08-16T00:02:00Z";
  const updatedSummaries = conversationsFromCatalog(nextCatalog, TEST_LABELS, initialSummaries);
  assert.notEqual(updatedSummaries, initialSummaries);
  assert.notEqual(updatedSummaries[0], initialSummaries[0]);
  assert.equal(updatedSummaries[0]?.subtitleCount, 43);
  assert.equal(updatedSummaries[1], initialSummaries[1]);
});

test("sortConversationsByUpdatedAt reuses order incrementally when sort keys are unchanged or one item updates", () => {
  const source: ConversationCatalog = {
    conversations: [
      {
        id: "conv-a",
        started_at: "2026-08-16T00:00:00Z",
        ended_at: null,
        automatic_title: "Active",
        custom_title: null,
        icon: null,
        subtitle_count: 1,
        updated_at: "2026-08-16T00:10:00Z",
        active: true,
      },
      {
        id: "conv-b",
        started_at: "2026-08-15T00:00:00Z",
        ended_at: "2026-08-15T01:00:00Z",
        automatic_title: "Older",
        custom_title: null,
        icon: null,
        subtitle_count: 2,
        updated_at: "2026-08-15T01:00:00Z",
        active: false,
      },
      {
        id: "conv-c",
        started_at: "2026-08-14T00:00:00Z",
        ended_at: "2026-08-14T01:00:00Z",
        automatic_title: "Oldest",
        custom_title: null,
        icon: null,
        subtitle_count: 3,
        updated_at: "2026-08-14T01:00:00Z",
        active: false,
      },
    ],
  };

  const first = conversationsFromCatalog(source, TEST_LABELS);
  const sorted1 = sortConversationsByUpdatedAt(first);
  assert.deepEqual(sorted1.map((c) => c.id), ["conv-a", "conv-b", "conv-c"]);

  // Identical array returns same sorted reference.
  assert.equal(sortConversationsByUpdatedAt(first, sorted1), sorted1);

  // Title update with unchanged timestamps preserves order and unchanged item references.
  const titleUpdated = conversationsFromCatalog(
    {
      conversations: [
        source.conversations[0],
        { ...source.conversations[1], summary_title: "Generated" },
        source.conversations[2],
      ],
    },
    TEST_LABELS,
    first,
  );
  const sorted2 = sortConversationsByUpdatedAt(titleUpdated, sorted1);
  assert.deepEqual(sorted2.map((c) => c.id), ["conv-a", "conv-b", "conv-c"]);
  assert.equal(sorted2[0], sorted1[0]);
  assert.equal(sorted2[2], sorted1[2]);

  // Single item's updatedAt moves it to the top accurately.
  const bumped = conversationsFromCatalog(
    {
      conversations: [
        source.conversations[0],
        { ...source.conversations[1], summary_title: "Generated" },
        { ...source.conversations[2], updated_at: "2026-08-16T00:20:00Z" },
      ],
    },
    TEST_LABELS,
    titleUpdated,
  );
  const sorted3 = sortConversationsByUpdatedAt(bumped, sorted2);
  assert.deepEqual(sorted3.map((c) => c.id), ["conv-c", "conv-a", "conv-b"]);

  // Single item deletion removes only that item while preserving remaining order.
  const afterDelete = bumped.filter((c) => c.id !== "conv-a");
  const sorted4 = sortConversationsByUpdatedAt(afterDelete, sorted3);
  assert.deepEqual(sorted4.map((c) => c.id), ["conv-c", "conv-b"]);
});
