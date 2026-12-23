import assert from "node:assert/strict";
import test from "node:test";

import {
  conversationExportFileName,
  formatConversationAsJson,
  formatConversationAsTxt,
  resolveExportConversationTitle,
  resolveExportSpeakerLabel,
  type ConversationExportLabels,
  type ConversationExportPayload,
} from "../src/conversations/conversation-export.ts";

const TEST_LABELS: ConversationExportLabels = {
  untitled: "Untitled conversation",
  newConversation: "New conversation",
  microphoneMe: "You · microphone",
  speakerOther: "Others · system audio",
  chatboxTitle: "Send to Chatbox",
  speakerNumber: (number) => `Speaker ${number}`,
  trackNumber: (number) => `Track ${number}`,
  enteredWorld: (name) => `Entered world · ${name}`,
  metaStarted: "Started",
  metaEnded: "Ended",
  metaMessages: "Messages",
  metaSummary: "Summary",
};

function samplePayload(): ConversationExportPayload {
  return {
    conversation: {
      id: "conversation-abc",
      started_at: "2026-12-23T02:00:00Z",
      ended_at: "2026-12-23T02:15:00Z",
      automatic_title: "Hello everyone",
      summary_title: "Cafe Hangout",
      summary_icon: "coffee",
      summary_text: "Chatted with Alice at Cozy Cafe.",
      custom_title: null,
      icon: null,
      subtitle_count: 4,
      updated_at: "2026-12-23T02:15:00Z",
      active: false,
    },
    // Intentionally unsorted to verify chronological normalization.
    subtitles: [
      {
        id: 4,
        conversation_id: "conversation-abc",
        text: "See you tomorrow!",
        speaker: null,
        language: "en",
        started_at: 20.0,
        ended_at: 21.5,
        source: "microphone",
        created_at: "2026-12-23T02:10:00Z",
        translations: [
          {
            source_group: { subtitle_ids: [3, 4], text: "It was fun. See you tomorrow!" },
            text: "楽しかったです。また明日！",
            source_language: "en",
            target_language: "ja",
            provider: "openai",
            model: "gpt-4o-mini",
            created_at: "2026-12-23T02:10:01Z",
          },
        ],
      },
      {
        id: 1,
        conversation_id: "conversation-abc",
        text: "Cozy Cafe",
        speaker: null,
        language: null,
        started_at: null,
        ended_at: null,
        source: "world",
        created_at: "2026-12-23T02:00:05Z",
        translations: [],
      },
      {
        id: 3,
        conversation_id: "conversation-abc",
        text: "It was fun.",
        speaker: null,
        language: "en",
        started_at: 18.0,
        ended_at: 19.2,
        source: "microphone",
        created_at: "2026-12-23T02:09:50Z",
        translations: [
          {
            source_group: { subtitle_ids: [3, 4], text: "It was fun. See you tomorrow!" },
            text: "楽しかったです。また明日！",
            source_language: "en",
            target_language: "ja",
            provider: "openai",
            model: "gpt-4o-mini",
            created_at: "2026-12-23T02:10:01Z",
          },
        ],
      },
      {
        id: 2,
        conversation_id: "conversation-abc",
        text: "こんにちは！",
        speaker: {
          id: "vrc:1",
          index: 0,
          display_name: "Alice",
          user_id: "usr_11111111-1111-1111-1111-111111111111",
        },
        language: "ja",
        started_at: 1.0,
        ended_at: 2.5,
        source: "speaker",
        created_at: "2026-12-23T02:01:00Z",
        translations: [
          {
            text: "Hello!\nNice to meet you!",
            source_language: "ja",
            target_language: "en",
            provider: "openai",
            model: "gpt-4o-mini",
            created_at: "2026-12-23T02:01:01Z",
          },
        ],
      },
    ],
  };
}

test("conversationExportFileName sanitizes invalid characters and preserves extension", () => {
  assert.equal(conversationExportFileName("Cafe: Hangout?", "txt"), "Cafe- Hangout-.txt");
  assert.equal(conversationExportFileName("  ...  ", "json"), "conversation.json");
  const longName = conversationExportFileName("a".repeat(160), "txt");
  assert.ok(longName.endsWith(".txt"));
  assert.ok(longName.length <= 104);
});

test("resolveExportConversationTitle follows custom > summary > automatic > fallback", () => {
  const payload = samplePayload();
  assert.equal(resolveExportConversationTitle(payload.conversation, TEST_LABELS), "Cafe Hangout");
  payload.conversation.custom_title = "My Custom Title";
  assert.equal(resolveExportConversationTitle(payload.conversation, TEST_LABELS), "My Custom Title");
  payload.conversation.custom_title = null;
  payload.conversation.summary_title = null;
  assert.equal(resolveExportConversationTitle(payload.conversation, TEST_LABELS), "Hello everyone");
  payload.conversation.automatic_title = null;
  assert.equal(resolveExportConversationTitle(payload.conversation, TEST_LABELS), "Untitled conversation");
  payload.conversation.active = true;
  payload.conversation.subtitle_count = 0;
  assert.equal(resolveExportConversationTitle(payload.conversation, TEST_LABELS), "New conversation");
});

test("resolveExportSpeakerLabel handles all subtitle sources consistently", () => {
  assert.equal(
    resolveExportSpeakerLabel(
      {
        id: 1,
        text: "Cozy Cafe",
        language: null,
        started_at: null,
        ended_at: null,
        created_at: "2026-12-23T02:00:00Z",
        source: "world",
        translations: [],
      },
      { labels: TEST_LABELS },
    ),
    null,
  );
  assert.equal(
    resolveExportSpeakerLabel(
      {
        id: 2,
        text: "Hi",
        language: "en",
        started_at: null,
        ended_at: null,
        created_at: "2026-12-23T02:00:00Z",
        source: "microphone",
        translations: [],
      },
      { playerName: "Dreaminko", labels: TEST_LABELS },
    ),
    "Dreaminko",
  );
  assert.equal(
    resolveExportSpeakerLabel(
      {
        id: 3,
        text: "Hi",
        language: "en",
        started_at: null,
        ended_at: null,
        created_at: "2026-12-23T02:00:00Z",
        source: "speaker",
        speaker: { id: "vrc:42", index: 2, display_name: null, user_id: null },
        translations: [],
      },
      { labels: TEST_LABELS },
    ),
    "Others · system audio (Track 3)",
  );
  assert.equal(
    resolveExportSpeakerLabel(
      {
        id: 4,
        text: "Chatbox hi",
        language: "en",
        started_at: null,
        ended_at: null,
        created_at: "2026-12-23T02:00:00Z",
        source: "vrchat_chatbox",
        speaker: { id: "chatbox:1", index: 1, display_name: null, user_id: null },
        translations: [],
      },
      { labels: TEST_LABELS },
    ),
    "Speaker 2",
  );
});

test("formatConversationAsTxt outputs chronological readable text and deduplicates grouped translations", () => {
  const txt = formatConversationAsTxt(samplePayload(), {
    locale: "en-US",
    timeFormat: "24h",
    playerName: "Dreaminko",
    labels: TEST_LABELS,
  });

  assert.ok(txt.startsWith("# Cafe Hangout\n"));
  assert.ok(txt.includes("Messages: 3\n"));
  assert.ok(txt.includes("Summary:\nChatted with Alice at Cozy Cafe.\n"));
  assert.ok(txt.includes("--- Entered world · Cozy Cafe ---"));
  assert.ok(txt.includes("Alice:\nこんにちは！\n  [en] Hello!\n  Nice to meet you!"));

  const worldIdx = txt.indexOf("Entered world · Cozy Cafe");
  const aliceIdx = txt.indexOf("Alice:");
  const firstMineIdx = txt.indexOf("It was fun.");
  const secondMineIdx = txt.indexOf("See you tomorrow!");
  assert.ok(worldIdx < aliceIdx && aliceIdx < firstMineIdx && firstMineIdx < secondMineIdx);

  // Grouped translation appears only once (attached to the final subtitle in the source_group).
  const groupedOccurrences = txt.split("楽しかったです。また明日！").length - 1;
  assert.equal(groupedOccurrences, 1);
  assert.ok(txt.endsWith("\n"));
});

test("formatConversationAsJson outputs structured lossless JSON", () => {
  const jsonText = formatConversationAsJson(samplePayload(), {
    locale: "en-US",
    timeFormat: "24h",
    playerName: "Dreaminko",
    exportedAt: "2026-12-23T03:00:00.000Z",
    labels: TEST_LABELS,
  });

  const parsed = JSON.parse(jsonText);
  assert.equal(parsed.schema_version, 1);
  assert.equal(parsed.exported_at, "2026-12-23T03:00:00.000Z");
  assert.equal(parsed.conversation.id, "conversation-abc");
  assert.equal(parsed.conversation.title, "Cafe Hangout");
  assert.equal(parsed.conversation.summary, "Chatted with Alice at Cozy Cafe.");
  assert.equal(parsed.conversation.icon, "coffee");
  assert.deepEqual(
    parsed.messages.map((message: { id: number }) => message.id),
    [1, 2, 3, 4],
  );
  assert.equal(parsed.messages[0].type, "world");
  assert.equal(parsed.messages[0].speaker_label, null);
  assert.equal(parsed.messages[1].type, "subtitle");
  assert.equal(parsed.messages[1].speaker_label, "Alice");
  assert.equal(parsed.messages[1].speaker.user_id, "usr_11111111-1111-1111-1111-111111111111");
  assert.equal(parsed.messages[2].speaker_label, "Dreaminko");
  assert.deepEqual(parsed.messages[3].translations[0].source_group, {
    subtitle_ids: [3, 4],
    text: "It was fun. See you tomorrow!",
  });
});
