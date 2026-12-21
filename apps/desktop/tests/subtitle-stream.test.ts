import assert from "node:assert/strict";
import test from "node:test";

import {
  conversationSubtitlePage,
  isAbortError,
  isConversationRequestCurrent,
  MAX_SUBTITLE_HISTORY_ITEMS,
  MAX_SUBTITLE_HISTORY_TEXT_CHARS,
  mergeSubtitleHistory,
  parseSubtitleStreamMessage,
  reconcileSubtitleHistory,
  replaceSubtitleTranslations,
  upsertSubtitleHistory,
} from "../src/subtitles/subtitle-stream.ts";
import type { Subtitle } from "../src/subtitles/types.ts";

function subtitle(id: number, text: string): Subtitle {
  return {
    id,
    text,
    language: "ja",
    started_at: null,
    ended_at: null,
    created_at: `2026-08-11T00:00:${String(id).padStart(2, "0")}Z`,
    source: "speaker",
    translations: [],
  };
}

test("remote Chatbox subtitles preserve player identity, Unicode and whitespace without ASR events", () => {
  const message = { type: "subtitle", subtitle: { ...subtitle(31, "  Hello 🦊\n你好  "),
    source: "vrchat_chatbox", language: null, speaker: { id: "vrc:text-player", index: 3 } } };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(message)), message);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ type: "partial", source: "vrchat_chatbox",
    utterance_id: "text-is-not-asr", text: "hello", language: null })), null);
});

test("room markers are valid subtitles without speaker or translation", () => {
  const marker: Subtitle = {
    ...subtitle(40, "Cozy Cafe"),
    source: "world",
    language: null,
    speaker: null,
  };
  const message = { type: "subtitle", subtitle: marker };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(message)), message);
  assert.equal(upsertSubtitleHistory([], marker)[0]?.source, "world");
});

test("native stream carries cumulative conversation text separately from subtitle preview", () => {
  const event = {
    type: "live_translation_updated", source: "speaker", utterance_id: "preview-1",
    source_utterance_id: "source-1", language: "en", text: "tail", translation: "尾部",
    target_language: "zh-Hans",
    conversation_preview: { text: "full original ".repeat(30), translation: "完整译文".repeat(60) },
  };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(event)), event);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...event, source_utterance_id: 1 })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...event, conversation_preview: { text: "hello" } })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...event, conversation_preview: { text: "x".repeat(100_001), translation: "hi" } })), null);
});

test("conversation pages preserve the Core pagination cursor", () => {
  const page = conversationSubtitlePage({
    items: Array.from({ length: 100 }, (_, index) => subtitle(100 - index, `line ${index}`)),
    has_more: true,
    next_before_id: 1,
  });
  assert.equal(page.items.length, 100);
  assert.equal(page.hasOlder, true);
  assert.equal(page.nextBeforeId, 1);

  assert.deepEqual(conversationSubtitlePage({
    items: [subtitle(1, "last")],
    has_more: false,
    next_before_id: 1,
  }), {
    items: [subtitle(1, "last")],
    hasOlder: false,
    nextBeforeId: null,
  });
});

test("rapid switches invalidate requests from the previous conversation", () => {
  const request = { conversationId: "first", version: 4 };
  assert.equal(isConversationRequestCurrent(request, "first", 4), true);
  assert.equal(isConversationRequestCurrent(request, "second", 5), false);
  assert.equal(isConversationRequestCurrent(request, "first", 5), false);
});

test("streamed subtitles are inserted without rebuilding history", () => {
  const current = [subtitle(3, "three"), subtitle(1, "one")];
  assert.deepEqual(
    upsertSubtitleHistory(current, subtitle(2, "two")).map((item) => item.id),
    [3, 2, 1],
  );
  const replaced = upsertSubtitleHistory(current, subtitle(3, "updated"));
  assert.equal(replaced[0]?.text, "updated");
  assert.equal(replaced[1], current[1]);
});

test("a late history snapshot cannot erase a streamed subtitle", () => {
  assert.deepEqual(
    mergeSubtitleHistory([subtitle(2, "streamed")], [subtitle(1, "snapshot")])
      .map((item) => item.id),
    [2, 1],
  );
});

test("conversation pools keep a bounded window of the newest subtitles", () => {
  const expanded = mergeSubtitleHistory(
    [],
    Array.from(
      { length: MAX_SUBTITLE_HISTORY_ITEMS + 1 },
      (_, index) => subtitle(MAX_SUBTITLE_HISTORY_ITEMS + 1 - index, `line ${index}`),
    ),
  );
  assert.equal(expanded.length, MAX_SUBTITLE_HISTORY_ITEMS);
  assert.equal(expanded[0]?.id, MAX_SUBTITLE_HISTORY_ITEMS + 1);
  assert.equal(expanded.at(-1)?.id, 2);
});

test("conversation pools enforce a text budget", () => {
  const text = "x".repeat(100_000);
  const expanded = mergeSubtitleHistory(
    [],
    Array.from({ length: 100 }, (_, index) => subtitle(100 - index, text)),
  );
  assert.ok(expanded.length < 100);
  assert.ok(
    expanded.reduce((total, item) => total + item.text.length, 0)
      <= MAX_SUBTITLE_HISTORY_TEXT_CHARS,
  );
});

test("stream updates evict the oldest subtitle when the pool is full", () => {
  const current = Array.from(
    { length: MAX_SUBTITLE_HISTORY_ITEMS },
    (_, index) => subtitle(MAX_SUBTITLE_HISTORY_ITEMS - index, `line ${index}`),
  );
  const updated = upsertSubtitleHistory(
    current,
    subtitle(MAX_SUBTITLE_HISTORY_ITEMS + 1, "newest"),
  );
  assert.equal(updated.length, MAX_SUBTITLE_HISTORY_ITEMS);
  assert.equal(updated[0]?.id, MAX_SUBTITLE_HISTORY_ITEMS + 1);
  assert.equal(updated.at(-1)?.id, 2);
});

test("overlapping snapshots are deduplicated and keep the preferred version", () => {
  const merged = mergeSubtitleHistory(
    [subtitle(2, "new value")],
    [subtitle(2, "stale value"), subtitle(1, "older")],
  );
  assert.equal(merged.length, 2);
  assert.equal(merged[0]?.text, "new value");
});

test("a new stream event replaces the same subtitle from history", () => {
  const merged = mergeSubtitleHistory(
    [subtitle(2, "stream update")],
    [subtitle(2, "history value")],
  );
  assert.deepEqual(merged.map((item) => item.text), ["stream update"]);
});

test("a reconnect snapshot restores translations missed by the stream", () => {
  const live = {
    ...subtitle(2, "stream value"),
    translation_partial: {
      text: "translat",
      target_language: "en",
    },
  };
  const persisted = {
    ...subtitle(2, "snapshot value"),
    translations: [{
      text: "translated",
      source_language: "ja",
      target_language: "en",
      provider: "deepl" as const,
      model: null,
      created_at: "2026-08-11T00:01:00Z",
    }],
  };

  const [merged] = mergeSubtitleHistory([live], [persisted]);
  assert.equal(merged?.text, "stream value");
  assert.equal(merged?.translations[0]?.text, "translated");
  assert.equal(merged?.translation_partial, undefined);
});

test("translation reconciliation follows the database target-language identity", () => {
  const preferred = {
    ...subtitle(2, "stream value"),
    translations: [{
      text: "new provider value",
      source_language: "ja",
      target_language: "en",
      provider: "openai" as const,
      model: "gpt",
      created_at: "2026-08-11T00:02:00Z",
    }],
  };
  const fallback = {
    ...subtitle(2, "snapshot value"),
    translations: [{
      text: "old provider value",
      source_language: "ja",
      target_language: "en",
      provider: "deepl" as const,
      model: null,
      created_at: "2026-08-11T00:01:00Z",
    }],
  };

  const [merged] = mergeSubtitleHistory([preferred], [fallback]);
  assert.equal(merged?.translations.length, 1);
  assert.equal(merged?.translations[0]?.text, "new provider value");
});

test("complete conversation catalogs pass protocol validation", () => {
  const catalog = {
    conversations: [{
      id: "conversation-1",
      started_at: "2026-08-11T00:00:00Z",
      ended_at: null,
      automatic_title: "Authoritative title",
      custom_title: null,
      icon: null,
      subtitle_count: 101,
      updated_at: "2026-08-11T00:01:00Z",
      active: true,
    }],
  };
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_catalog",
      catalog,
    })),
    { type: "conversation_catalog", catalog },
  );
  const parse = (patch: Record<string, unknown>) => parseSubtitleStreamMessage(JSON.stringify({
    type: "conversation_catalog",
    catalog: { conversations: [{ ...catalog.conversations[0], ...patch }] },
  }));
  for (const status of ["idle", "pending", "running", "ready", "failed"]) {
    assert.ok(parse({
      summary_title: "Interview practice",
      summary_icon: "study",
      title_generation_status: status,
      title_generation_error_code: status === "failed" ? "conversations.title_timeout" : null,
    }));
  }
  assert.ok(parse({ summary_title: null, summary_icon: null }));
  for (const patch of [
    { summary_title: 1 }, { summary_title: {} },
    { summary_icon: 1 }, { summary_icon: {} },
    { title_generation_status: "unknown" }, { title_generation_status: null },
    { title_generation_error_code: false },
  ]) {
    assert.equal(parse(patch), null);
  }
});

test("malformed conversation catalogs are rejected", () => {
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({
    type: "conversation_catalog",
    catalog: {
      conversations: [{ id: "conversation-1", subtitle_count: -1 }],
    },
  })), null);
});

test("aborted history requests are recognized without reporting an error", () => {
  const controller = new AbortController();
  controller.abort();
  assert.equal(isAbortError(controller.signal.reason), true);
  assert.equal(isAbortError(new Error("network failed")), false);
});

test("malformed stream payloads are ignored at the protocol boundary", () => {
  assert.equal(parseSubtitleStreamMessage("{"), null);
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({ type: "subtitle" })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "translation_completed",
      subtitle_id: 1,
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "partial",
      source: "__proto__",
      utterance_id: "1",
      text: "invalid source",
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "partial",
      source: "microphone",
      utterance_id: "1",
      text: "invalid language",
      language: {},
    })),
    null,
  );
});

test("valid stream payloads pass protocol validation", () => {
  const streamed = { ...subtitle(3, "valid"), conversation_id: "conversation-1" };
  const message = parseSubtitleStreamMessage(JSON.stringify({
    type: "subtitle",
    utterance_id: "utterance-3",
    subtitle: streamed,
  }));
  assert.deepEqual(message, {
    type: "subtitle",
    utterance_id: "utterance-3",
    subtitle: streamed,
  });
});

test("recognition lifecycle payloads pass protocol validation", () => {
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "recognition_cancelled",
      utterance_id: "utterance-3",
      source: "speaker",
      reason: "filtered",
    })),
    {
      type: "recognition_cancelled",
      utterance_id: "utterance-3",
      source: "speaker",
      reason: "filtered",
    },
  );
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({ type: "recognition_reset" })),
    { type: "recognition_reset" },
  );
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "recognition_reset",
      source: "speaker",
    })),
    { type: "recognition_reset", source: "speaker" },
  );
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "failed",
      utterance_id: "utterance-4",
      source: "microphone",
      code: "asr.cloud_error",
      detail: "failed",
    })),
    {
      type: "failed",
      utterance_id: "utterance-4",
      source: "microphone",
      code: "asr.cloud_error",
      detail: "failed",
    },
  );
});

test("malformed recognition lifecycle payloads are rejected", () => {
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({
    type: "recognition_cancelled",
    utterance_id: "utterance-3",
    source: "chatbox",
    reason: "filtered",
  })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({
    type: "recognition_reset",
    source: "chatbox",
  })), null);
});

test("arbitrary translation provider IDs pass protocol validation", () => {
  const translated = {
    ...subtitle(3, "valid"),
    translations: [{
      text: "translated",
      source_language: "ja",
      target_language: "en",
      provider: "groq",
      model: "deepseek-chat",
      created_at: "2026-08-11T00:02:00Z",
    }],
  };
  const message = parseSubtitleStreamMessage(JSON.stringify({
    type: "subtitle",
    subtitle: translated,
  }));
  assert.deepEqual(message, { type: "subtitle", subtitle: translated });
});

test("Chatbox messages pass subtitle stream validation", () => {
  const outgoing = { ...subtitle(4, "hello"), source: "chatbox" as const };
  const message = parseSubtitleStreamMessage(JSON.stringify({
    type: "subtitle",
    subtitle: outgoing,
  }));
  assert.deepEqual(message, { type: "subtitle", subtitle: outgoing });
});

test("microphone audio levels pass protocol validation", () => {
  const message = parseSubtitleStreamMessage(JSON.stringify({
    type: "audio_level",
    source: "microphone",
    rms_dbfs: -42.5,
    peak_dbfs: -31.2,
    speech: true,
  }));
  assert.deepEqual(message, {
    type: "audio_level",
    source: "microphone",
    rms_dbfs: -42.5,
    peak_dbfs: -31.2,
    speech: true,
  });
});

test("VRChat mute status events pass protocol validation", () => {
  const message = parseSubtitleStreamMessage(JSON.stringify({
    type: "vrchat_mute_status",
    status: {
      enabled: true,
      connection: "connected",
      muted: true,
      last_error: null,
    },
  }));
  assert.deepEqual(message, {
    type: "vrchat_mute_status",
    status: {
      enabled: true,
      connection: "connected",
      muted: true,
      last_error: null,
    },
  });
});

test("invalid VRChat mute states are rejected", () => {
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({
    type: "vrchat_mute_status",
    status: {
      enabled: true,
      connection: "connected",
      muted: "yes",
      last_error: null,
    },
  })), null);
});

test("out-of-range microphone levels are rejected", () => {
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({
    type: "audio_level",
    source: "microphone",
    rms_dbfs: -81,
    peak_dbfs: -31.2,
    speech: false,
  })), null);
});

test("native bilingual snapshots require both text fields and a source", () => {
  const snapshot = { type: "live_translation_updated", utterance_id: "native-1", source: "speaker", text: "", language: null, translation: "你好", target_language: "zh-Hans" };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(snapshot)), snapshot);
  const completed = { ...snapshot, completed_original: "Complete original." };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(completed)), completed);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...completed, completed_original: 42 })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...snapshot, translation: 42 })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...snapshot, source: "invalid" })), null);
});

test("shared source context survives protocol validation and history reconciliation", () => {
  const translation = {
    text: "Combined", source_language: "en", target_language: "zh-Hans", provider: "openai",
    model: null, created_at: "2026-01-01T00:00:00Z", source_group: { subtitle_ids: [1, 2], text: "Hello. Next." },
  };
  const event = { type: "translation_completed", subtitle_id: 1, translation };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(event)), event);
  const invalid = { ...event, translation: { ...translation, source_group: { subtitle_ids: ["1"], text: "Hello" } } };
  assert.equal(parseSubtitleStreamMessage(JSON.stringify(invalid)), null);
});

test("speaker identities survive live previews and history messages", () => {
  const speaker = { id: "vrc:track-0", index: 0, display_name: "玩家 <VRC>", user_id: "usr_00000000-0000-4000-8000-000000000007" };
  const update = { type: "speaker_updated", speaker };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(update)), update);
  for (const user_id of [null, undefined]) {
    const optional = { ...update, speaker: { id:"qwen-session-0", index:0, user_id } };
    assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(optional)), JSON.parse(JSON.stringify(optional)));
  }
  for (const user_id of [123, "Player", "usr_test", "avtr_00000000-0000-4000-8000-000000000007"]) {
    assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...update, speaker: { ...speaker, user_id } })), null);
  }
  for (const display_name of [123, "bad\nname", "x".repeat(129)]) {
    assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...update, speaker: { ...speaker, display_name } })), null);
  }
  const item = { ...subtitle(1, "Hello"), speaker };
  const history = parseSubtitleStreamMessage(JSON.stringify({ type: "subtitle", subtitle: item }));
  assert.equal(history?.type, "subtitle");
  if (history?.type === "subtitle") assert.deepEqual(history.subtitle.speaker, speaker);
  const live = {
    type: "live_translation_updated", utterance_id: "live-1", source: "speaker",
    text: "Hello", language: "en", translation: "你好", target_language: "zh-Hans", speaker,
  };
  const preview = parseSubtitleStreamMessage(JSON.stringify(live));
  assert.deepEqual(preview, live);
  for (const invalid of [{ index: -1, id: "x" }, { index: 1.5, id: "x" }, { index: "1", id: "x" }]) {
    assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...live, speaker: invalid })), null);
  }
});

test("translations_replaced replaces existing translations across languages and clears partial", () => {
  const replacement = {
    text: "你好世界",
    source_language: "en",
    target_language: "zh-Hans",
    provider: "openai" as const,
    model: "gpt",
    created_at: "2026-08-11T00:02:00Z",
  };
  const validEvent = {
    type: "translations_replaced",
    subtitle_id: 2,
    translations: [replacement],
  };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(validEvent)), validEvent);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...validEvent, subtitle_id: 0 })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...validEvent, translations: "bad" })), null);
  assert.equal(parseSubtitleStreamMessage(JSON.stringify({ ...validEvent, translations: [{ text: "bad" }] })), null);

  const existing = [
    {
      ...subtitle(2, "Hello world"),
      translations: [{
        text: "こんにちは世界",
        source_language: "en",
        target_language: "ja",
        provider: "deepl" as const,
        model: null,
        created_at: "2026-08-11T00:01:00Z",
      }],
      translation_partial: { text: "partial", target_language: "zh-Hans" },
    },
    {
      ...subtitle(1, "Other line"),
      translations: [{
        text: "其他行",
        source_language: "en",
        target_language: "zh-Hans",
        provider: "deepl" as const,
        model: null,
        created_at: "2026-08-11T00:00:30Z",
      }],
    },
  ];
  const updated = replaceSubtitleTranslations(existing, 2, [replacement]);
  assert.deepEqual(updated[0]?.translations, [replacement]);
  assert.equal(updated[0]?.translation_partial, undefined);
  assert.equal(updated[1], existing[1]);
});

test("reconcileSubtitleHistory replaces stale local translations with server truth", () => {
  const staleLocal = [
    {
      ...subtitle(2, "Hello world"),
      translations: [{
        text: "こんにちは世界",
        source_language: "en",
        target_language: "ja",
        provider: "deepl" as const,
        model: null,
        created_at: "2026-08-11T00:01:00Z",
      }],
      translation_partial: { text: "partial-zh", target_language: "zh-Hans" },
    },
    {
      ...subtitle(3, "New live line"),
      translations: [{
        text: "实时新句",
        source_language: "en",
        target_language: "zh-Hans",
        provider: "openai" as const,
        model: "gpt",
        created_at: "2026-08-11T00:03:00Z",
      }],
    },
  ];
  const serverItems = [
    {
      ...subtitle(2, "Hello world"),
      translations: [{
        text: "你好世界",
        source_language: "en",
        target_language: "zh-Hans",
        provider: "openai" as const,
        model: "gpt",
        created_at: "2026-08-11T00:02:00Z",
      }],
    },
    {
      ...subtitle(1, "Older line"),
      translations: [],
    },
  ];

  const reconciled = reconcileSubtitleHistory(serverItems, staleLocal);
  assert.deepEqual(reconciled.map((item) => item.id), [3, 2, 1]);
  assert.deepEqual(reconciled[1]?.translations, serverItems[0]?.translations);
  assert.equal(reconciled[1]?.translation_partial, undefined);
});

test("conversation_updated and conversation_deleted frames validate strictly", () => {
  const validConversation = {
    id: "conversation-42",
    started_at: "2026-08-16T00:00:00Z",
    ended_at: null,
    automatic_title: "Hello world",
    summary_title: "Greeting",
    summary_icon: "message",
    title_generation_status: "ready",
    title_generation_error_code: null,
    summary_text: "A brief greeting.",
    summary_generation_status: "ready",
    summary_generation_error_code: null,
    custom_title: null,
    icon: null,
    subtitle_count: 5,
    updated_at: "2026-08-16T00:01:00Z",
    active: true,
  };
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_updated",
      conversation: validConversation,
    })),
    {
      type: "conversation_updated",
      conversation: validConversation,
    },
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_updated",
      conversation: { ...validConversation, subtitle_count: -1 },
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_updated",
      conversation: { ...validConversation, summary_generation_status: "unknown" },
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_updated",
      conversation: null,
    })),
    null,
  );

  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_deleted",
      id: "conversation-42",
    })),
    {
      type: "conversation_deleted",
      id: "conversation-42",
    },
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_deleted",
      id: "",
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "conversation_deleted",
      id: 123,
    })),
    null,
  );
});

test("LAN pairing PIN events parse strictly for active and inactive states", () => {
  const activeEvent = {
    type: "lan_pairing_pin_updated",
    reason: "requested",
    status: {
      active: true,
      pin: "482910",
      expires_in_seconds: 120,
      source: "remote",
      requester_name: "VR Laptop",
      requester_addr: "192.168.1.42",
    },
  };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(activeEvent)), activeEvent);

  const inactiveEvent = {
    type: "lan_pairing_pin_updated",
    reason: "claimed",
    status: {
      active: false,
      pin: null,
      expires_in_seconds: 0,
      source: null,
      requester_name: null,
      requester_addr: null,
    },
  };
  assert.deepEqual(parseSubtitleStreamMessage(JSON.stringify(inactiveEvent)), inactiveEvent);

  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      ...activeEvent,
      reason: "invalid",
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      ...activeEvent,
      status: { ...activeEvent.status, expires_in_seconds: -1 },
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      ...activeEvent,
      status: { ...activeEvent.status, source: "unknown" },
    })),
    null,
  );
});

test("LAN active requests events parse strictly as non-negative safe integers", () => {
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_active_requests_updated",
      active_requests: 0,
    })),
    { type: "lan_active_requests_updated", active_requests: 0 },
  );
  assert.deepEqual(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_active_requests_updated",
      active_requests: 3,
    })),
    { type: "lan_active_requests_updated", active_requests: 3 },
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_active_requests_updated",
      active_requests: -1,
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_active_requests_updated",
      active_requests: 1.5,
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_active_requests_updated",
      active_requests: "1",
    })),
    null,
  );
  assert.equal(
    parseSubtitleStreamMessage(JSON.stringify({
      type: "lan_active_requests_updated",
    })),
    null,
  );
});
