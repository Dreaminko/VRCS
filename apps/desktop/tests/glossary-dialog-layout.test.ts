import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

test("glossary.css uses a scrollable flex column layout for .glossary-local-dialog body", () => {
  const source = readFileSync(
    join(desktopDirectory, "src", "styles", "settings", "glossary.css"),
    "utf8",
  );

  const dialogContentRule = source.match(
    /\.glossary-local-dialog\s+\.api-profile-editor-content\s*\{([^}]*)\}/,
  );
  assert.ok(dialogContentRule, "Expected .glossary-local-dialog .api-profile-editor-content rule");
  assert.match(dialogContentRule[1], /display:\s*flex;/);
  assert.match(dialogContentRule[1], /flex-direction:\s*column;/);
  assert.doesNotMatch(dialogContentRule[1], /grid-template-rows:/);
  assert.doesNotMatch(dialogContentRule[1], /overflow:\s*hidden;/);

  const directChildrenRule = source.match(
    /\.glossary-local-dialog\s+\.api-profile-editor-content\s*>\s*\*\s*\{([^}]*)\}/,
  );
  assert.ok(directChildrenRule, "Expected direct children flex rule for .glossary-local-dialog body");
  assert.match(directChildrenRule[1], /flex:\s*0\s+0\s+auto;/);

  const workspaceRule = source.match(
    /\.glossary-local-dialog\s+\.api-profile-editor-content\s*>\s*\.glossary-entry-workspace\s*\{([^}]*)\}/,
  );
  assert.ok(workspaceRule, "Expected .glossary-entry-workspace flex rule");
  assert.match(workspaceRule[1], /flex:\s*1\s+1\s+auto;/);
  assert.match(workspaceRule[1], /min-height:\s*min-content;/);

  const previewTableScrollRule = source.match(
    /\.glossary-local-dialog\s+\.api-profile-editor-content\s*>\s*\.glossary-entry-table-scroll\s*\{([^}]*)\}/,
  );
  assert.ok(previewTableScrollRule, "Expected direct .glossary-entry-table-scroll flex rule");
  assert.match(previewTableScrollRule[1], /flex:\s*1\s+1\s+auto;/);
  assert.match(previewTableScrollRule[1], /min-height:\s*0;/);

  const previewMaxHeightRule = source.match(
    /\.glossary-preview-table-scroll\s*\{([^}]*)\}/,
  );
  assert.ok(previewMaxHeightRule, "Expected .glossary-preview-table-scroll rule");
  assert.match(previewMaxHeightRule[1], /max-height:\s*440px;/);

  const compactMinHeightBlock = source.match(
    /@media\s*\(max-height:\s*719\.98px\)\s*,\s*\(max-width:\s*680px\)\s*\{([\s\S]*?)\n\}/,
  );
  assert.ok(compactMinHeightBlock, "Expected compact viewport media query for table scroll min-height");
  assert.match(
    compactMinHeightBlock[1],
    /\.glossary-entry-table-scroll\s*\{[^}]*min-height:\s*120px;/,
  );
});
