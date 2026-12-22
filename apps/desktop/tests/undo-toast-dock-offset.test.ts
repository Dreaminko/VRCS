import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

test("base.css defines shared vertical spacing tokens for bottom-dock clearance", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "styles", "base.css"),
    "utf8",
  );

  assert.match(source, /--bottom-dock-inset:\s*24px;/);
  assert.match(source, /--bottom-dock-height:\s*60px;/);
  assert.match(source, /--bottom-dock-gap:\s*12px;/);
  assert.match(
    source,
    /--bottom-dock-clearance:\s*calc\(var\(--bottom-dock-inset\)\s*\+\s*var\(--bottom-dock-height\)\s*\+\s*var\(--bottom-dock-gap\)\);/,
  );
});

test("bottom-dock.css uses shared vertical spacing tokens for .bottom-dock and .live-scroll-to-bottom", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "bottom-dock.css"),
    "utf8",
  );

  const dockRule = source.match(/^\.bottom-dock\s*\{([^}]*)\}/m);
  assert.ok(dockRule, "Expected .bottom-dock rule");
  assert.match(dockRule[1], /z-index:\s*var\(--z-dock\);/);
  assert.match(dockRule[1], /bottom:\s*var\(--bottom-dock-inset\);/);
  assert.match(dockRule[1], /height:\s*var\(--bottom-dock-height\);/);

  const scrollRule = source.match(/^\.live-scroll-to-bottom\s*\{([^}]*)\}/m);
  assert.ok(scrollRule, "Expected .live-scroll-to-bottom rule");
  assert.match(scrollRule[1], /bottom:\s*var\(--bottom-dock-clearance\);/);
});

test("undo-toast.css offsets .undo-toast-viewport above .bottom-dock only when dock is visible and no modal backdrop is mounted", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "styles", "components", "undo-toast.css"),
    "utf8",
  );

  const viewportRule = source.match(/\.undo-toast-viewport\s*\{([^}]*)\}/);
  assert.ok(viewportRule, "Expected base .undo-toast-viewport rule");
  assert.match(viewportRule[1], /z-index:\s*calc\(var\(--z-modal-menu\)\s*\+\s*10\);/);
  assert.match(viewportRule[1], /bottom:\s*var\(--bottom-dock-inset\);/);
  assert.match(viewportRule[1], /pointer-events:\s*none;/);

  const dockAwareRule = source.match(
    /body:has\(\.app-shell:not\(\[hidden\]\)\s+\.bottom-dock\):not\(:has\(\.api-profile-dialog-backdrop,\s*\.warning-dialog-backdrop\)\)\s*>\s*\.undo-toast-viewport\s*\{([^}]*)\}/,
  );
  assert.ok(dockAwareRule, "Expected dock-aware .undo-toast-viewport offset rule");
  assert.match(dockAwareRule[1], /bottom:\s*var\(--bottom-dock-clearance\);/);
});
