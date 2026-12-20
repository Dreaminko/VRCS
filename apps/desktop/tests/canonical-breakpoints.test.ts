import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const CANONICAL_WIDTH_BREAKPOINTS = new Set([860, 680, 480]);
const stylesDirectory = join(dirname(fileURLToPath(import.meta.url)), "..", "src", "styles");

function collectCssFiles(directory: string, output: string[] = []): string[] {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const fullPath = join(directory, entry.name);
    if (entry.isDirectory()) {
      collectCssFiles(fullPath, output);
    } else if (entry.name.endsWith(".css")) {
      output.push(fullPath);
    }
  }
  return output;
}

test("desktop stylesheets under apps/desktop/src/styles/ only use canonical 860px, 680px, and 480px width breakpoints", () => {
  const files = collectCssFiles(stylesDirectory).sort();
  assert.ok(files.length > 0, "Expected CSS files under apps/desktop/src/styles/");

  const violations: string[] = [];
  const widthMediaPattern = /@media[^{]*\b(?:max|min)-width\s*:\s*(\d+(?:\.\d+)?)px/gi;

  for (const file of files) {
    const source = readFileSync(file, "utf8");
    const rel = relative(stylesDirectory, file).replaceAll("\\", "/");
    let match: RegExpExecArray | null;
    while ((match = widthMediaPattern.exec(source)) !== null) {
      const value = Number(match[1]);
      if (!CANONICAL_WIDTH_BREAKPOINTS.has(value)) {
        violations.push(`${rel}: ${match[0]}`);
      }
    }
  }

  assert.deepEqual(
    violations,
    [],
    `Found non-canonical desktop width breakpoints:\n${violations.join("\n")}`,
  );
});

test("responsive.css documents canonical 860px, 680px, and 480px width tiers", () => {
  const responsiveCss = readFileSync(join(stylesDirectory, "responsive.css"), "utf8");
  assert.match(responsiveCss, /860px/);
  assert.match(responsiveCss, /680px/);
  assert.match(responsiveCss, /480px/);
});

test("bottom-dock.css caps max-width without horizontal overflow clipping", () => {
  const bottomDockCss = readFileSync(join(stylesDirectory, "layout", "bottom-dock.css"), "utf8");
  assert.match(bottomDockCss, /max-width:\s*calc\(100vw - 24px\)/);
  assert.doesNotMatch(bottomDockCss, /overflow-x:\s*(?:auto|hidden|scroll)/);
});

test("mobile-layout.css resets --dock-sidebar-offset for both sidebar-open and sidebar-collapsed", () => {
  const mobileLayoutCss = readFileSync(join(stylesDirectory, "responsive", "mobile-layout.css"), "utf8");
  assert.match(mobileLayoutCss, /\.app-shell\.live-shell\.sidebar-open/);
  assert.match(mobileLayoutCss, /\.app-shell\.live-shell\.sidebar-collapsed/);
});

test("model-assignments.css guards local GPU and translation device grids", () => {
  const modelAssignmentsCss = readFileSync(join(stylesDirectory, "settings", "model-assignments.css"), "utf8");
  assert.match(modelAssignmentsCss, /repeat\(auto-fit,\s*minmax\(min\(220px,\s*100%\),\s*1fr\)\)/);
});
