import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

test("settings/shell.css uses centered push-apart label expansion without exit layout jitter", () => {
  const css = readFileSync(
    join(desktopDirectory, "src", "styles", "settings", "shell.css"),
    "utf8",
  );

  const buttonRule = css.match(/^\.settings-tabbar button\s*\{([^}]*)\}/m);
  assert.ok(buttonRule, "Expected .settings-tabbar button rule");
  assert.match(buttonRule[1], /\bwidth:\s*var\(--settings-control-compact-height\);/);
  assert.match(buttonRule[1], /\bheight:\s*var\(--settings-control-compact-height\);/);
  assert.match(buttonRule[1], /\bjustify-content:\s*center;/);
  assert.match(buttonRule[1], /\bgap:\s*0;/);
  assert.match(buttonRule[1], /\bpadding:\s*0;/);
  assert.doesNotMatch(buttonRule[1], /\bwidth\s+\d+ms/, "Inactive button must not transition outer width");
  assert.doesNotMatch(buttonRule[1], /\bgap\s+\d+ms/, "Leaving active state must reset gap immediately without displacing the icon");
  assert.doesNotMatch(buttonRule[1], /\bpadding\s+\d+ms/, "Leaving active state must reset padding immediately");

  const activeRule = css.match(/^\.settings-tabbar button\.active\s*\{([^}]*)\}/m);
  assert.ok(activeRule, "Expected .settings-tabbar button.active rule");
  assert.match(activeRule[1], /\bwidth:\s*var\(--settings-tab-active-width,\s*auto\);/);
  assert.match(activeRule[1], /\bmin-width:\s*var\(--settings-tab-active-width,\s*126px\);/);
  assert.match(activeRule[1], /\bgap:\s*8px;/);
  assert.match(activeRule[1], /\bpadding-inline:\s*13px\s+15px;/);
  assert.match(activeRule[1], /\bgap\s+150ms\s+ease-out\b/);

  const labelRule = css.match(/^\.settings-tab-label\s*\{([^}]*)\}/m);
  assert.ok(labelRule, "Expected .settings-tab-label rule");
  assert.match(labelRule[1], /\bmax-width:\s*0;/);
  assert.doesNotMatch(labelRule[1], /\btransition:/, "Inactive label must collapse immediately on exit");

  const activeLabelRule = css.match(/^\.settings-tabbar button\.active \.settings-tab-label\s*\{([^}]*)\}/m);
  assert.ok(activeLabelRule, "Expected .settings-tabbar button.active .settings-tab-label rule");
  assert.match(activeLabelRule[1], /\bmax-width:\s*128px;/);
  assert.match(activeLabelRule[1], /max-width\s+150ms\s+ease-out/);
  assert.match(activeLabelRule[1], /opacity\s+120ms\s+ease-out/);
  assert.match(activeLabelRule[1], /transform\s+150ms\s+ease-out/);
});

test("SettingsTabBar precomputes --settings-tab-active-width so active pills do not bump width mid-animation", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "settings", "components", "SettingsTabBar.tsx"),
    "utf8",
  );

  assert.match(source, /--settings-tab-active-width/);
});
