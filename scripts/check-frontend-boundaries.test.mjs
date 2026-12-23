import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import {
  ALLOWED_TIER_2_CYCLE_MODULES,
  validateFrontendBoundaries,
} from "./check-frontend-boundaries.mjs";

function withTempWorkspace(files, callback) {
  const root = mkdtempSync(join(tmpdir(), "vrcs-check-boundaries-"));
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

test("passes on the repository with only the documented 4-module Tier-2 baseline cycle", () => {
  const result = validateFrontendBoundaries();
  assert.deepEqual(result.errors, []);
  assert.equal(result.fileCycleCount, 0);
  assert.ok(result.fileCount > 0);
  assert.deepEqual(result.moduleSccs, [[...ALLOWED_TIER_2_CYCLE_MODULES]]);
});

test("flags upward layer violations and protected-layer module cycles", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/shared/a.ts": `import { b } from "../settings/b";\nexport const a = b;\n`,
      "apps/desktop/src/settings/b.ts": `export const b = 1;\n`,
      "apps/desktop/src/settings/c.ts": `import { a } from "../shared/a";\nexport const c = a;\n`,
    },
    (root) => {
      const result = validateFrontendBoundaries(root, { allowedTier2CycleModules: [] });
      assert.equal(result.errors.length, 2);
      assert.match(result.errors[0], /Layer violation:.*shared\/a\.ts.*Tier 0.*settings\/b\.ts.*Tier 2/);
      assert.match(result.errors[1], /Protected layer module cycle involving \[shared\]: settings, shared/);
    },
  );
});

test("flags file-level import cycles", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/settings/a.ts": `import { b } from "./b";\nexport const a = b;\n`,
      "apps/desktop/src/settings/b.ts": `import { a } from "./a";\nexport const b = a;\n`,
    },
    (root) => {
      const result = validateFrontendBoundaries(root, { allowedTier2CycleModules: [] });
      assert.equal(result.fileCycleCount, 1);
      assert.equal(result.errors.length, 1);
      assert.match(result.errors[0], /File-level import cycle \(2 files\)/);
    },
  );
});

test("flags new Tier-2 module cycles outside the allowlist", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/dictionary/a.ts": `import { b } from "../selection/b";\nexport const a = b;\n`,
      "apps/desktop/src/selection/b.ts": `export const b = 1;\n`,
      "apps/desktop/src/selection/c.ts": `import { a } from "../dictionary/a";\nexport const c = a;\n`,
    },
    (root) => {
      const result = validateFrontendBoundaries(root, { allowedTier2CycleModules: [] });
      assert.equal(result.errors.length, 1);
      assert.match(result.errors[0], /Disallowed Tier-2 module cycle \(2 modules\): dictionary, selection/);
    },
  );
});

test("flags allowlist expansion when an extra Tier-2 module joins the baseline cycle", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/capture/a.ts": `import { b } from "../conversations/b";\nexport const a = b;\n`,
      "apps/desktop/src/conversations/b.ts": `export const b = 1;\n`,
      "apps/desktop/src/conversations/c.ts": `import { d } from "../learning/d";\nexport const c = d;\n`,
      "apps/desktop/src/learning/d.ts": `export const d = 1;\n`,
      "apps/desktop/src/learning/e.ts": `import { f } from "../subtitles/f";\nexport const e = f;\n`,
      "apps/desktop/src/subtitles/f.ts": `export const f = 1;\n`,
      "apps/desktop/src/subtitles/g.ts": `import { h } from "../settings/h";\nexport const g = h;\n`,
      "apps/desktop/src/settings/h.ts": `export const h = 1;\n`,
      "apps/desktop/src/settings/i.ts": `import { a } from "../capture/a";\nexport const i = a;\n`,
    },
    (root) => {
      const result = validateFrontendBoundaries(root);
      assert.equal(result.errors.length, 1);
      assert.match(
        result.errors[0],
        /Tier-2 module cycle expanded beyond allowlist \(extra: settings\): capture, conversations, learning, settings, subtitles/,
      );
    },
  );
});

test("flags stale allowlist entries when a baseline module leaves the cycle", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/conversations/a.ts": `import { b } from "../learning/b";\nexport const a = b;\n`,
      "apps/desktop/src/learning/b.ts": `export const b = 1;\n`,
      "apps/desktop/src/learning/c.ts": `import { d } from "../subtitles/d";\nexport const c = d;\n`,
      "apps/desktop/src/subtitles/d.ts": `export const d = 1;\n`,
      "apps/desktop/src/subtitles/e.ts": `import { a } from "../conversations/a";\nexport const e = a;\n`,
      "apps/desktop/src/capture/solo.ts": `export const solo = 1;\n`,
    },
    (root) => {
      const result = validateFrontendBoundaries(root);
      assert.equal(result.errors.length, 1);
      assert.match(
        result.errors[0],
        /Stale Tier-2 cycle allowlist entries no longer in a cycle: capture/,
      );
    },
  );
});

test("passes on a clean Tier-2 DAG with an empty allowlist", () => {
  withTempWorkspace(
    {
      "apps/desktop/src/shared/types.ts": `export interface SharedConfig { enabled: boolean }\n`,
      "apps/desktop/src/dictionary/a.ts": `import type { SharedConfig } from "../shared/types";\nexport const a: SharedConfig = { enabled: true };\n`,
      "apps/desktop/src/selection/b.ts": `import { a } from "../dictionary/a";\nexport const b = a;\n`,
    },
    (root) => {
      const result = validateFrontendBoundaries(root, { allowedTier2CycleModules: [] });
      assert.deepEqual(result.errors, []);
      assert.deepEqual(result.moduleSccs, []);
    },
  );
});
