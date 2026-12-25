import assert from "node:assert/strict";
import test from "node:test";

import { ApiError } from "../src/core-client/api-error.ts";
import {
  applyLiveToolDone,
  applyLiveToolStart,
  buildCommandHistory,
  extractCommandAiError,
  readNavigatePageParams,
  readNavigateSettingsParams,
  readOpenConversationParams,
  readOpenLearningItemParams,
  readOpenSubtitleParams,
} from "../src/search/command-ai-types.ts";

test("readNavigatePageParams accepts only valid desktop pages", () => {
  assert.equal(readNavigatePageParams({ page: "live" }), "live");
  assert.equal(readNavigatePageParams({ page: "learning" }), "learning");
  assert.equal(readNavigatePageParams({ page: "automation" }), "automation");
  assert.equal(readNavigatePageParams({ page: "settings" }), "settings");
  assert.equal(readNavigatePageParams({ page: "unknown" }), null);
  assert.equal(readNavigatePageParams({}), null);
});

test("readNavigateSettingsParams parses category, optional api_tab, and trimmed highlight_text", () => {
  assert.deepEqual(
    readNavigateSettingsParams({
      category: "api",
      api_tab: "models",
      highlight_text: "  Text AI  ",
    }),
    {
      category: "api",
      apiTab: "models",
      highlightText: "Text AI",
    },
  );
  assert.deepEqual(
    readNavigateSettingsParams({
      category: "translation",
      api_tab: "invalid",
      highlight_text: "   ",
    }),
    {
      category: "translation",
      apiTab: undefined,
      highlightText: undefined,
    },
  );
  assert.equal(readNavigateSettingsParams({}), null);
});

test("extractCommandAiError preserves ApiError code and falls back cleanly for generic errors", () => {
  const apiErr = new ApiError({
    code: "command_ai.not_configured",
    detail: "Configure a default Text AI model",
    status: 422,
  });
  assert.deepEqual(extractCommandAiError(apiErr), {
    message: "Configure a default Text AI model",
    code: "command_ai.not_configured",
  });
  assert.deepEqual(extractCommandAiError(new Error("boom")), {
    message: "boom",
  });
  assert.deepEqual(extractCommandAiError("raw error"), {
    message: "raw error",
  });
});

test("readOpenConversationParams, readOpenSubtitleParams, and readOpenLearningItemParams validate IDs", () => {
  assert.equal(readOpenConversationParams({ conversation_id: "  conv-1  " }), "conv-1");
  assert.equal(readOpenConversationParams({ conversation_id: "   " }), null);
  assert.equal(readOpenConversationParams({}), null);

  assert.deepEqual(
    readOpenSubtitleParams({ conversation_id: "conv-1", subtitle_id: 42 }),
    { conversationId: "conv-1", subtitleId: 42 },
  );
  assert.equal(readOpenSubtitleParams({ conversation_id: "conv-1", subtitle_id: 0 }), null);
  assert.equal(readOpenSubtitleParams({ conversation_id: "conv-1", subtitle_id: 1.5 }), null);

  assert.equal(readOpenLearningItemParams({ item_id: 7 }), 7);
  assert.equal(readOpenLearningItemParams({ item_id: -1 }), null);
  assert.equal(readOpenLearningItemParams({}), null);
});

test("buildCommandHistory annotates executed/cancelled actions and trims to maxTurns", () => {
  const history = buildCommandHistory([
    { role: "user", content: "  总结刚才的对话  " },
    { role: "assistant", content: "刚才聊了抹茶拿铁。" },
    { role: "user", content: "存到学习列表" },
    {
      role: "assistant",
      content: "将保存词条",
      action: {
        kind: "create_learning_item",
        title: "保存学习词条",
        requires_confirmation: true,
        params: {},
      },
      actionStatus: "executed",
    },
    { role: "user", content: "发送到 Chatbox" },
    {
      role: "assistant",
      content: "将发送消息",
      action: {
        kind: "send_chatbox",
        title: "发送 Chatbox 消息",
        requires_confirmation: true,
        params: {},
      },
      actionStatus: "dismissed",
    },
    { role: "user", content: "   " },
  ], 4);

  assert.deepEqual(history, [
    { role: "user", content: "存到学习列表" },
    { role: "assistant", content: "将保存词条 [Executed: 保存学习词条]" },
    { role: "user", content: "发送到 Chatbox" },
    { role: "assistant", content: "将发送消息 [Cancelled: 发送 Chatbox 消息]" },
  ]);
});

test("applyLiveToolStart and applyLiveToolDone track streaming tool status transitions", () => {
  let tools = applyLiveToolStart([], { callId: "t1", tool: "list_conversations" });
  tools = applyLiveToolStart(tools, { callId: "t2", tool: "get_subtitles" });
  assert.deepEqual(tools, [
    { callId: "t1", tool: "list_conversations", status: "running", count: null },
    { callId: "t2", tool: "get_subtitles", status: "running", count: null },
  ]);

  tools = applyLiveToolDone(tools, { callId: "t1", tool: "list_conversations", ok: true, count: 5 });
  tools = applyLiveToolDone(tools, { callId: "t2", tool: "get_subtitles", ok: false, count: null });
  assert.deepEqual(tools, [
    { callId: "t1", tool: "list_conversations", status: "done", count: 5 },
    { callId: "t2", tool: "get_subtitles", status: "error", count: null },
  ]);
});
