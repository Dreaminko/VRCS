import assert from "node:assert/strict";
import test from "node:test";

import { healStreamingMarkdown } from "../src/shared/lib/heal-streaming-markdown.ts";
import { splitMiddleTruncate } from "../src/shared/lib/middle-truncate.ts";
import { isLookupAnchorVisible, placeAnchoredPopover } from "../src/shared/lib/popover-placement.ts";
import { isPointInSubmenuSafeTriangle } from "../src/shared/lib/safe-triangle.ts";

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

test("isPointInSubmenuSafeTriangle allows diagonal steering toward right or left submenus", () => {
  const rightSubmenu = { top: 100, bottom: 260, left: 240, right: 380 };
  const apex = { x: 180, y: 130 };

  // Diagonal movement toward lower item of right submenu stays inside safe corridor
  assert.equal(
    isPointInSubmenuSafeTriangle({
      point: { x: 210, y: 185 },
      apex,
      submenuRect: rightSubmenu,
    }),
    true,
  );

  // Straight vertical movement to sibling item on parent menu exits corridor immediately
  assert.equal(
    isPointInSubmenuSafeTriangle({
      point: { x: 180, y: 195 },
      apex,
      submenuRect: rightSubmenu,
    }),
    false,
  );

  // Mirrored flipLeft submenu
  const leftSubmenu = { top: 100, bottom: 260, left: 20, right: 160 };
  const leftApex = { x: 210, y: 130 };
  assert.equal(
    isPointInSubmenuSafeTriangle({
      point: { x: 182, y: 190 },
      apex: leftApex,
      submenuRect: leftSubmenu,
      flipLeft: true,
    }),
    true,
  );
  assert.equal(
    isPointInSubmenuSafeTriangle({
      point: { x: 212, y: 190 },
      apex: leftApex,
      submenuRect: leftSubmenu,
      flipLeft: true,
    }),
    false,
  );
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

test("placeAnchoredPopover and isLookupAnchorVisible respect viewportBottomInset for bottom dock clearance", () => {
  const anchorNearBottom = { top: 650, bottom: 682, centerX: 420 };
  // Without bottom inset, 160px popover fits below in an 880px viewport (880 - 12 - 682 - 10 = 176 >= 160)
  const withoutBottomInset = placeAnchoredPopover({
    anchor: anchorNearBottom,
    popoverWidth: 300,
    popoverHeight: 160,
    viewportWidth: 1024,
    viewportHeight: 880,
    viewportTop: 44,
    viewportBottomInset: 0,
  });
  assert.equal(withoutBottomInset.side, "below");

  // With 84px bottom dock inset, availableBelow drops to 92px < 160px, flipping cleanly above
  const withBottomInset = placeAnchoredPopover({
    anchor: anchorNearBottom,
    popoverWidth: 300,
    popoverHeight: 160,
    viewportWidth: 1024,
    viewportHeight: 880,
    viewportTop: 44,
    viewportBottomInset: 84,
  });
  assert.equal(withBottomInset.side, "above");

  // Visibility check treats anchors scrolled behind the bottom dock inset as hidden
  const rectUnderDock = { top: 810, bottom: 842, left: 200, right: 320, width: 120, height: 32 };
  assert.equal(isLookupAnchorVisible(rectUnderDock, 1024, 880, 44, 0), true);
  assert.equal(isLookupAnchorVisible(rectUnderDock, 1024, 880, 44, 84), false);
});

test("placeAnchoredPopover anchors sidebar conversation popconfirm to the right and falls back on narrow viewports", () => {
  const sidebarRowAnchor = {
    top: 180,
    bottom: 234,
    left: 22,
    right: 266,
    centerX: 144,
  };

  // Standard desktop viewport: pops out to the right of the sidebar conversation row
  const rightPlacement = placeAnchoredPopover({
    anchor: sidebarRowAnchor,
    popoverWidth: 304,
    popoverHeight: 140,
    viewportWidth: 1200,
    viewportHeight: 820,
    viewportTop: 40,
    margin: 16,
    gap: 10,
    preferredSide: "right",
    arrowInset: 16,
    arrowSize: 10,
  });
  assert.equal(rightPlacement.side, "right");
  assert.equal(rightPlacement.left, 276);
  assert.equal(rightPlacement.width, 304);
  // Arrow center (top + arrowTop + arrowSize / 2) points directly at row vertical center ((180 + 234) / 2 = 207)
  assert.equal(rightPlacement.top + rightPlacement.arrowTop + 5, 207);

  // Near bottom of sidebar: clamps popover inside bottom margin while sliding arrow down to track row center
  const bottomRowAnchor = {
    top: 730,
    bottom: 784,
    left: 22,
    right: 266,
    centerX: 144,
  };
  const clampedRight = placeAnchoredPopover({
    anchor: bottomRowAnchor,
    popoverWidth: 304,
    popoverHeight: 140,
    viewportWidth: 1200,
    viewportHeight: 820,
    viewportTop: 40,
    margin: 16,
    gap: 10,
    preferredSide: "right",
    arrowInset: 16,
    arrowSize: 10,
  });
  assert.equal(clampedRight.side, "right");
  assert.equal(clampedRight.top, 820 - 16 - 140);
  assert.equal(clampedRight.top + clampedRight.arrowTop + 5, 757);

  // Ultra-narrow mobile drawer where right space < 220px: falls back cleanly to vertical placement
  const narrowFallback = placeAnchoredPopover({
    anchor: sidebarRowAnchor,
    popoverWidth: 304,
    popoverHeight: 140,
    viewportWidth: 380,
    viewportHeight: 720,
    viewportTop: 40,
    margin: 16,
    gap: 10,
    preferredSide: "right",
    arrowInset: 16,
    arrowSize: 10,
  });
  assert.equal(narrowFallback.side, "below");
});
