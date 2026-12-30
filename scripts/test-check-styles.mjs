import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { validateStyles } from "./check-styles.mjs";

function withTempWorkspace(files, callback) {
  const root = mkdtempSync(join(tmpdir(), "vrcs-check-styles-"));
  try {
    for (const [relPath, content] of Object.entries(files)) {
      const fullPath = join(root, relPath);
      mkdirSync(dirname(fullPath), { recursive: true });
      writeFileSync(fullPath, content, "utf8");
    }
    callback(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test("passes on the repository stylesheets", () => {
  const result = validateStyles();
  assert.deepEqual(result.errors, []);
  assert.ok(result.fileCount > 0);
});

test("allows token definitions in base.css :root blocks and flags literals outside them", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/styles/base.css": `
:root {
  --surface: #ffffff;
  --shadow-subtle: 0 1px 3px rgba(0, 0, 0, 0.055);
}
:root[data-theme="dark"] {
  --surface: #2f343e;
  --surface-subtle: #353b47;
}
:root[data-theme="oled"] {
  --surface: #0e1116;
}
#root {
  background: var(--surface);
}
button:focus-visible {
  outline: 3px solid rgba(116, 214, 255, 0.58);
}
`,
    },
    (root) => {
      const result = validateStyles(root);
      assert.equal(result.errors.length, 1);
      assert.match(result.errors[0], /base\.css:17/);
      assert.match(result.errors[0], /rgba\(116, 214, 255, 0\.58\)/);
    },
  );
});

test("flags raw hex, rgba(), and literal-color box-shadow rules in component stylesheets", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/styles/base.css": `:root { --surface: #ffffff; }\n`,
      "apps/desktop/src/styles/components/example.css": `
.card {
  color: #ffffff;
  background: rgba(116, 214, 255, 0.2);
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.12);
}
`,
    },
    (root) => {
      const result = validateStyles(root);
      assert.equal(result.errors.length, 3);
      assert.match(result.errors[0], /Raw color literal.*example\.css:3.*#ffffff/);
      assert.match(result.errors[1], /Raw color literal.*example\.css:4.*rgba\(116, 214, 255, 0\.2\)/);
      assert.match(result.errors[2], /Literal-color box-shadow.*example\.css:5.*rgba\(0, 0, 0, 0\.12\)/);
    },
  );
});

test("permits documented allowlist entries while still rejecting unapproved rules in the same file", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/styles/base.css": `:root { --surface: #ffffff; }\n`,
      "apps/desktop/src/styles/layout/shell.css": `
.window-chrome[data-platform="macos"] .window-actions .window-close { background: #ff5f57; }
.window-chrome .window-actions button { color: #ffffff; }
`,
      "apps/desktop/src/styles/compact.css": `
.compact-root-transparent .compact-content p { color: #ffffff; }
.compact-root-transparent .compact-status.running i { box-shadow: 0 0 0 3px rgba(116, 214, 255, 0.22); }
.compact-actions .compact-capture-button { color: #ffffff; }
`,
    },
    (root) => {
      const result = validateStyles(root);
      assert.equal(result.allowlistedCount, 2);
      assert.equal(result.errors.length, 3);
      assert.match(result.errors[0], /compact\.css:3.*rgba\(116, 214, 255, 0\.22\)/);
      assert.match(result.errors[1], /compact\.css:4.*#ffffff/);
      assert.match(result.errors[2], /shell\.css:3.*#ffffff/);
    },
  );
});

test("allows --z-* tokens and local stacking z-index values while flagging raw global z-index literals", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/styles/base.css": `:root {\n  --z-dock: 40;\n  --z-modal: 800;\n}\n`,
      "apps/desktop/src/styles/components/layers.css": `
.local-layer { z-index: 2; }
.negative-layer { z-index: -1; }
.token-layer { z-index: var(--z-modal); }
.calc-layer { z-index: calc(var(--z-dock) - 1); }
.raw-overlay { z-index: 90; }
.raw-modal { z-index: 1600; }
`,
    },
    (root) => {
      const result = validateStyles(root);
      assert.equal(result.errors.length, 2);
      assert.match(result.errors[0], /Raw global z-index literal.*layers\.css:6.*"90"/);
      assert.match(result.errors[1], /Raw global z-index literal.*layers\.css:7.*"1600"/);
    },
  );
});
