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
