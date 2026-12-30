import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

import { isImeComposingEvent } from "../src/shared/lib/ime.ts";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

function readDesktopSource(relativePath: string): string {
  return readFileSync(join(desktopDirectory, "src", relativePath), "utf8");
}

test("isImeComposingEvent detects DOM and React synthetic IME composition events", () => {
  assert.equal(isImeComposingEvent({ key: "Enter", isComposing: true, keyCode: 13 }), true);
  assert.equal(isImeComposingEvent({ key: "Escape", isComposing: true, keyCode: 27 }), true);
  assert.equal(
    isImeComposingEvent({
      key: "Enter",
      keyCode: 13,
      nativeEvent: { key: "Enter", isComposing: true, keyCode: 13 },
    }),
    true,
  );
  assert.equal(isImeComposingEvent({ key: "Enter", isComposing: false, keyCode: 229 }), true);
  assert.equal(
    isImeComposingEvent({
      key: "Enter",
      keyCode: 13,
      nativeEvent: { key: "Enter", isComposing: false, keyCode: 229 },
    }),
    true,
  );
  assert.equal(isImeComposingEvent({ key: "Process", isComposing: false, keyCode: 0 }), true);
  assert.equal(
    isImeComposingEvent({
      key: "Unidentified",
      keyCode: 0,
      nativeEvent: { key: "Process", isComposing: false, keyCode: 0 },
    }),
    true,
  );
});

test("isImeComposingEvent returns false for non-composing keyboard events and nullish values", () => {
  for (const event of [
    { key: "Enter", isComposing: false, keyCode: 13 },
    { key: "Escape", isComposing: false, keyCode: 27 },
    { key: "ArrowDown", isComposing: false, keyCode: 40 },
    { key: "ArrowUp", isComposing: false, keyCode: 38 },
    { key: "Tab", isComposing: false, keyCode: 9 },
    {
      key: "Enter",
      keyCode: 13,
      nativeEvent: { key: "Enter", isComposing: false, keyCode: 13 },
    },
    {},
    null,
    undefined,
  ]) {
    assert.equal(isImeComposingEvent(event), false);
  }
});

test("shared IME helper has no React runtime dependencies", () => {
  const source = readDesktopSource("shared/lib/ime.ts");
  assert.doesNotMatch(source, /from\s+["']react["']/);
});

test("all guarded text-input and overlay handlers use isImeComposingEvent", () => {
  const guardedFiles: ReadonlyArray<{ path: string; minCalls: number }> = [
    { path: "search/useGlobalSearchNavigation.ts", minCalls: 1 },
    { path: "search/GlobalSearchPopover.tsx", minCalls: 1 },
    { path: "shared/ui/DropdownField.tsx", minCalls: 5 },
    { path: "shared/ui/ModalDialog.tsx", minCalls: 1 },
    { path: "shared/hooks/use-dismissible-layer.ts", minCalls: 1 },
    { path: "shared/hooks/use-floating-layer.ts", minCalls: 1 },
    { path: "shared/ui/SelectionPopoverSurface.tsx", minCalls: 1 },
    { path: "conversations/ConversationSidebarItems.tsx", minCalls: 1 },
    { path: "learning/components/FillBlankBuilder.tsx", minCalls: 1 },
    { path: "learning/components/LearningItemDetail.tsx", minCalls: 1 },
    { path: "learning/components/LearningInbox.tsx", minCalls: 1 },
    { path: "learning/components/LearningSourceBrowser.tsx", minCalls: 1 },
    { path: "learning/components/EditableStructuredBlocks.tsx", minCalls: 1 },
    { path: "settings/recognition/ModelDirectorySetting.tsx", minCalls: 1 },
    { path: "settings/sections/SystemSettingsSection.tsx", minCalls: 1 },
    { path: "settings/sections/ConnectionSettingsSection.tsx", minCalls: 1 },
    { path: "settings/system/LanServerSettingsCard.tsx", minCalls: 1 },
    { path: "onboarding/steps/WelcomeStep.tsx", minCalls: 1 },
    { path: "selection/SelectionAiPopover.tsx", minCalls: 1 },
    { path: "shared/ui/NumericStepper.tsx", minCalls: 1 },
    { path: "chatbox/ChatboxComposer.tsx", minCalls: 2 },
    { path: "vision/status.ts", minCalls: 1 },
    { path: "vision/VisionWindow.tsx", minCalls: 1 },
    { path: "automation/components/AutomationAiChat.tsx", minCalls: 1 },
    { path: "automation/components/AutomationEditor.tsx", minCalls: 1 },
  ];

  for (const { path, minCalls } of guardedFiles) {
    const source = readDesktopSource(path);
    assert.match(
      source,
      /import\s*\{[^}]*\bisImeComposingEvent\b[^}]*\}\s*from\s*["'][^"']*shared\/lib\/ime(?:\.ts)?["']|import\s*\{[^}]*\bisImeComposingEvent\b[^}]*\}\s*from\s*["']\.\.\/lib\/ime(?:\.ts)?["']/,
      `${path} must import isImeComposingEvent from shared/lib/ime`,
    );

    const callMatches = source.match(/\bisImeComposingEvent\s*\(/g) ?? [];
    assert.ok(
      callMatches.length >= minCalls,
      `${path} must call isImeComposingEvent at least ${minCalls} time(s), found ${callMatches.length}`,
    );

    assert.doesNotMatch(
      source,
      /\.isComposing\b|\bkeyCode\s*[!=]==\s*229\b/,
      `${path} must use isImeComposingEvent instead of ad-hoc isComposing/keyCode 229 checks`,
    );
  }
});

test("DropdownField capture handlers stop propagation before returning on IME composition", () => {
  const source = readDesktopSource("shared/ui/DropdownField.tsx");
  const captureBlocks = Array.from(
    source.matchAll(/onKeyDownCapture=\{\(event\)\s*=>\s*\{([\s\S]*?)\}\}/g),
  );
  assert.equal(captureBlocks.length, 2, "Expected two onKeyDownCapture handlers in DropdownField.tsx");
  for (const match of captureBlocks) {
    const body = match[1];
    const stopIdx = body.indexOf("event.stopPropagation()");
    const imeIdx = body.indexOf("isImeComposingEvent(event)");
    const preventIdx = body.indexOf("event.preventDefault()");
    assert.ok(stopIdx >= 0, "Capture handler must call event.stopPropagation()");
    assert.ok(imeIdx > stopIdx, "Capture handler must check isImeComposingEvent(event) after stopPropagation()");
    assert.ok(preventIdx > imeIdx, "Capture handler must only preventDefault() after IME guard passes");
  }
});

test("VisionWindow preserves composing.current tracking alongside isImeComposingEvent", () => {
  const source = readDesktopSource("vision/VisionWindow.tsx");
  assert.match(source, /onCompositionStart=\{\(\)\s*=>\s*\{\s*composing\.current\s*=\s*true;\s*\}\}/);
  assert.match(source, /onCompositionEnd=\{\(\)\s*=>\s*\{\s*composing\.current\s*=\s*false;\s*\}\}/);
  assert.match(source, /!isImeComposingEvent\(event\)\s*&&\s*!composing\.current/);
});
