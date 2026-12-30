import assert from "node:assert/strict";
import test from "node:test";

import { healStreamingMarkdown } from "../src/shared/lib/heal-streaming-markdown.ts";
import { splitMiddleTruncate } from "../src/shared/lib/middle-truncate.ts";

test("splitMiddleTruncate preserves short strings untouched", () => {
  assert.deepEqual(splitMiddleTruncate("short/path.onnx"), {
    head: "short/path.onnx",
    tail: "",
  });
  assert.deepEqual(splitMiddleTruncate(""), {
    head: "",
    tail: "",
  });
});

test("splitMiddleTruncate keeps leaf filename, quantization suffix, or URL endpoint in tail", () => {
  const winPath = "C:\\Users\\VRPlayer\\AppData\\Local\\VRCS\\models\\Qwen2.5-7B-Q4_K_M.gguf";
  const winSplit = splitMiddleTruncate(winPath);
  assert.equal(winSplit.head + winSplit.tail, winPath);
  assert.equal(winSplit.tail, "Qwen2.5-7B-Q4_K_M.gguf");

  const repoId = "Qwen/Qwen2.5-14B-Instruct-GGUF@main-q4_k_m";
  const repoSplit = splitMiddleTruncate(repoId);
  assert.equal(repoSplit.head + repoSplit.tail, repoId);
  assert.equal(repoSplit.tail, "Qwen2.5-14B-Instruct-GGUF@main-q4_k_m".length <= 26
    ? "Qwen2.5-14B-Instruct-GGUF@main-q4_k_m"
    : repoSplit.tail);
  assert.ok(repoSplit.tail.endsWith("@main-q4_k_m"));

  const url = "http://192.168.50.128:18420/v1/chat/completions";
  const urlSplit = splitMiddleTruncate(url);
  assert.equal(urlSplit.head + urlSplit.tail, url);
  assert.equal(urlSplit.tail, "/completions");

  const hostPortUrl = "http://desktop-vr-host.local:18420";
  const hostPortSplit = splitMiddleTruncate(hostPortUrl);
  assert.equal(hostPortSplit.head + hostPortSplit.tail, hostPortUrl);
  assert.equal(hostPortSplit.tail, ":18420");
});

test("splitMiddleTruncate never splits UTF-16 surrogate pairs in long tokens", () => {
  const emojiToken = "prefix-segment-alpha-beta-gamma-🚀🌟🎉🔥🎧🎤✨";
  const parts = splitMiddleTruncate(emojiToken, { minLength: 10, tailChars: 7 });
  assert.equal(parts.head + parts.tail, emojiToken);
  assert.doesNotMatch(parts.head, /[\uD800-\uDBFF]$/);
  assert.doesNotMatch(parts.tail, /^[\uDC00-\uDFFF]/);
});

test("healStreamingMarkdown closes dangling fences, inline code, emphasis, and links without breaking lists", () => {
  assert.equal(healStreamingMarkdown(""), "");
  assert.equal(healStreamingMarkdown("完整文本 **加粗** 与 `代码`。"), "完整文本 **加粗** 与 `代码`。");

  // Unclosed code fence closes cleanly without mutating inner asterisks
  assert.equal(
    healStreamingMarkdown("示例：\n```ts\nconst x = a * b;"),
    "示例：\n```ts\nconst x = a * b;\n```",
  );

  // Unclosed inline code backticks
  assert.equal(healStreamingMarkdown("调用 `useSmoothStreamText"), "调用 `useSmoothStreamText`");
  assert.equal(healStreamingMarkdown("即将输入代码 `"), "即将输入代码 ");

  // Unclosed bold / italic / strikethrough & trailing bare markers
  assert.equal(healStreamingMarkdown("这是 **重要提示"), "这是 **重要提示**");
  assert.equal(healStreamingMarkdown("这是 **"), "这是 ");
  assert.equal(healStreamingMarkdown("这是 *斜体内容"), "这是 *斜体内容*");
  assert.equal(healStreamingMarkdown("这是 ~~旧方案"), "这是 ~~旧方案~~");

  // Unordered list bullets must NOT be mistaken for unclosed italics
  const listMarkdown = "要点：\n* 第一项内容\n* 第二项内容";
  assert.equal(healStreamingMarkdown(listMarkdown), listMarkdown);

  // Partial Markdown link URL
  assert.equal(
    healStreamingMarkdown("参考 [VibeDesign](https://vibedesign.tips/zh-hant"),
    "参考 [VibeDesign](https://vibedesign.tips/zh-hant)",
  );
});
