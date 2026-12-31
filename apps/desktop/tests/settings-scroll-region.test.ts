import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

test("WorkspaceFrame assigns a page-specific class alongside app-scroll-region", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "app", "components", "WorkspaceFrame.tsx"),
    "utf8",
  );
  assert.match(source, /className=\{`app-scroll-region app-scroll-region-\$\{page\}`\}/);
});

test("shell.css hides the scrollbar on the settings scroll region without changing live scrolling", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "shell.css"),
    "utf8",
  );

  const baseRule = source.match(/\.app-scroll-region\s*\{([^}]*)\}/);
  assert.ok(baseRule, "Expected base .app-scroll-region rule");
  assert.match(baseRule[1], /overflow-y:\s*auto;/);
  assert.match(baseRule[1], /scrollbar-gutter:\s*stable;/);
  assert.doesNotMatch(baseRule[1], /scrollbar-width:\s*none;/);

  const settingsRule = source.match(
    /\.app-scroll-region-settings,\s*\.app-scroll-region:has\(>\s*\.workspace-settings\)\s*\{([^}]*)\}/,
  );
  assert.ok(settingsRule, "Expected settings scroll region rule");
  assert.match(settingsRule[1], /scrollbar-gutter:\s*auto;/);
  assert.match(settingsRule[1], /scrollbar-width:\s*none;/);

  const settingsWebkitRule = source.match(
    /\.app-scroll-region-settings::-webkit-scrollbar,\s*\.app-scroll-region:has\(>\s*\.workspace-settings\)::-webkit-scrollbar\s*\{([^}]*)\}/,
  );
  assert.ok(settingsWebkitRule, "Expected settings webkit scrollbar hiding rule");
  assert.match(settingsWebkitRule[1], /display:\s*none;/);
});

test("live workspace keeps top and bottom capsules floating with exact measured clearances, synchronized push-up transitions, and history-only scroll anchoring", () => {
  const shellCss = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "shell.css"),
    "utf8",
  );
  const liveViewCss = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "live-view.css"),
    "utf8",
  );
  const bottomDockCss = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "bottom-dock.css"),
    "utf8",
  );

  const toolbarRule = shellCss.match(/^\.live-toolbar\s*\{([^}]*)\}/m);
  assert.ok(toolbarRule, "Expected .live-toolbar rule");
  assert.match(toolbarRule[1], /position:\s*absolute;/);
  assert.match(toolbarRule[1], /pointer-events:\s*none;/);
  assert.doesNotMatch(toolbarRule[1], /background:/);

  const chatboxSlotRule = shellCss.match(/^\.live-chatbox-slot\s*\{([^}]*)\}/m);
  assert.ok(chatboxSlotRule, "Expected .live-chatbox-slot rule");
  assert.match(chatboxSlotRule[1], /position:\s*absolute;/);
  assert.match(chatboxSlotRule[1], /pointer-events:\s*none;/);
  assert.doesNotMatch(chatboxSlotRule[1], /background:/);

  const workspaceLiveRule = shellCss.match(/^\.workspace-live\s*\{([^}]*)\}/m);
  assert.ok(workspaceLiveRule, "Expected .workspace-live rule");
  assert.match(workspaceLiveRule[1], /--live-bottom-clearance/);
  assert.match(workspaceLiveRule[1], /transition:\s*padding-bottom\s+130ms\s+var\(--motion-ease-exit\);/);
  assert.doesNotMatch(workspaceLiveRule[1], /clamp\(108px/);

  const liveRegionRule = shellCss.match(/^\.app-scroll-region-live\s*\{([^}]*)\}/m);
  assert.ok(liveRegionRule, "Expected .app-scroll-region-live rule");
  assert.match(liveRegionRule[1], /scroll-padding-top:\s*var\(--live-top-clearance/);
  assert.match(liveRegionRule[1], /scroll-padding-bottom:\s*var\(--live-bottom-clearance\)/);

  const historyAnchorRule = shellCss.match(
    /\.app-scroll-region-live\[data-following-live="false"\]:not\(:has\(\.conversation\[data-virtualized="true"\]\)\)\s*\{([^}]*)\}/,
  );
  assert.ok(historyAnchorRule, "Expected non-virtualized history scroll anchoring rule");
  assert.match(historyAnchorRule[1], /overflow-anchor:\s*auto;/);

  const virtualizedAnchorRule = liveViewCss.match(
    /\.conversation\[data-virtualized="true"\]\s*\{([^}]*)\}/,
  );
  assert.ok(virtualizedAnchorRule, "Expected virtualized conversation overflow-anchor exclusion rule");
  assert.match(virtualizedAnchorRule[1], /overflow-anchor:\s*none;/);
  assert.doesNotMatch(liveViewCss, /content-visibility:\s*auto;/);

  const spacerRule = liveViewCss.match(
    /\[data-virtual-spacer\],\s*\.streaming-message\s*\{([^}]*)\}/,
  );
  assert.ok(spacerRule, "Expected virtual spacer anchor exclusion rule");
  assert.match(spacerRule[1], /overflow-anchor:\s*none;/);
  assert.match(spacerRule[1], /transition:\s*none;/);

  const liftedReturnButtonRule = bottomDockCss.match(
    /\.app-shell\.live-shell:has\(\.live-chatbox-slot\s*>\s*\.chatbox-composer:not\(\.closing\)\)\s+\.live-scroll-to-bottom\s*\{([^}]*)\}/,
  );
  assert.ok(liftedReturnButtonRule, "Expected return-to-bottom button lift rule above .live-chatbox-slot");
  assert.match(liftedReturnButtonRule[1], /--live-chatbox-height/);

  const chatboxShellCss = readFileSync(
    join(desktopDirectory, "src", "styles", "chatbox", "shell.css"),
    "utf8",
  );
  const chatboxDetailsRule = chatboxShellCss.match(/^\.chatbox-details\s*\{([^}]*)\}/m);
  assert.ok(chatboxDetailsRule, "Expected .chatbox-details rule");
  assert.match(chatboxDetailsRule[1], /overflow-y:\s*auto;/);
  assert.match(chatboxDetailsRule[1], /scrollbar-width:\s*none;/);

  const chatboxDetailsWebkitRule = chatboxShellCss.match(
    /^\.chatbox-details::-webkit-scrollbar\s*\{([^}]*)\}/m,
  );
  assert.ok(chatboxDetailsWebkitRule, "Expected .chatbox-details webkit scrollbar hiding rule");
  assert.match(chatboxDetailsWebkitRule[1], /display:\s*none;/);
});
